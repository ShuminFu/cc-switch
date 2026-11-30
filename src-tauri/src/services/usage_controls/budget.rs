//! Budgets with thresholds and soft/hard enforcement (CO-01).
//!
//! A budget caps spend for one scope (everything, one app, or one provider)
//! over a local day or month. Crossing a threshold (50/80/100% by default)
//! records one `budget_threshold` activity event per budget, threshold and
//! period. At 100% the budget's action applies to proxied requests:
//!
//! * `notify`: nothing beyond the event;
//! * `throttle`: requests for the scope are spaced [`THROTTLE_INTERVAL`] apart;
//! * `block`: requests fail with the existing `PROVIDER_LIMIT_EXCEEDED` error
//!   (the same path as FEAT-02 per-provider limits).

use super::{load_json, local_midnight_ts, save_json};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::usage_stats::{effective_usage_log_filter, folded_app_type_sql};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const BUDGETS_KEY: &str = "usage_budgets";
const ALERT_STATE_KEY: &str = "usage_budget_alert_state";

/// Minimum spacing between requests of a throttled scope.
pub const THROTTLE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BudgetScope {
    Global,
    App,
    Provider,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BudgetPeriod {
    Daily,
    Monthly,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BudgetAction {
    Notify,
    Throttle,
    Block,
}

fn default_thresholds() -> Vec<u32> {
    vec![50, 80, 100]
}

fn default_true() -> bool {
    true
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    pub id: String,
    pub name: String,
    pub scope: BudgetScope,
    /// App id for `app` and `provider` scopes.
    #[serde(default)]
    pub app: Option<String>,
    /// Provider id for the `provider` scope.
    #[serde(default)]
    pub provider_id: Option<String>,
    pub period: BudgetPeriod,
    pub amount_usd: f64,
    /// Percentages (1..=1000) that raise an activity event when crossed.
    #[serde(default = "default_thresholds")]
    pub thresholds: Vec<u32>,
    pub action: BudgetAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Budget {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "budget id and name are required".into(),
            ));
        }
        if !self.amount_usd.is_finite() || self.amount_usd <= 0.0 {
            return Err(AppError::InvalidInput(
                "budget amount must be a positive number".into(),
            ));
        }
        if self.thresholds.iter().any(|t| *t == 0 || *t > 1000) {
            return Err(AppError::InvalidInput(
                "budget thresholds must be between 1 and 1000".into(),
            ));
        }
        let has = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
        match self.scope {
            BudgetScope::Global => Ok(()),
            BudgetScope::App if has(&self.app) => Ok(()),
            BudgetScope::Provider if has(&self.app) && has(&self.provider_id) => Ok(()),
            _ => Err(AppError::InvalidInput(
                "budget scope needs an app (and a provider for provider budgets)".into(),
            )),
        }
    }

    /// Whether this budget covers requests of `app` sent to `provider_id`.
    pub fn applies_to(&self, app: &str, provider_id: &str) -> bool {
        let fold = |a: &str| if a == "claude-desktop" { "claude" } else { a }.to_string();
        match self.scope {
            BudgetScope::Global => true,
            BudgetScope::App => self.app.as_deref().map(fold) == Some(fold(app)),
            BudgetScope::Provider => {
                self.app.as_deref() == Some(app) && self.provider_id.as_deref() == Some(provider_id)
            }
        }
    }
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetStatus {
    pub budget: Budget,
    pub spent_usd: f64,
    pub remaining_usd: f64,
    /// Spent / amount × 100.
    pub percent: f64,
    /// `YYYY-MM-DD` (daily) or `YYYY-MM` (monthly).
    pub period_key: String,
    pub exceeded: bool,
}

/// Local bounds of the period containing `now`:
/// `(start_ts, end_ts, first_day, day_after_last, key)`.
pub(crate) fn period_bounds<Tz: TimeZone>(
    period: BudgetPeriod,
    now: &DateTime<Tz>,
) -> (i64, i64, NaiveDate, NaiveDate, String) {
    let tz = now.timezone();
    let today = now.date_naive();
    let (first, next, key) = match period {
        BudgetPeriod::Daily => (
            today,
            today.succ_opt().unwrap_or(today),
            today.format("%Y-%m-%d").to_string(),
        ),
        BudgetPeriod::Monthly => {
            let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
            (
                first,
                next_month_first(first),
                today.format("%Y-%m").to_string(),
            )
        }
    };
    (
        local_midnight_ts(&tz, first),
        local_midnight_ts(&tz, next),
        first,
        next,
        key,
    )
}

pub(crate) fn next_month_first(first: NaiveDate) -> NaiveDate {
    if first.month() == 12 {
        NaiveDate::from_ymd_opt(first.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(first.year(), first.month() + 1, 1)
    }
    .unwrap_or(first)
}

/// Spend filter: everything, one (folded) app, or one provider of one app.
#[derive(Debug, Clone, Copy, Default)]
pub struct SpendScope<'a> {
    pub app: Option<&'a str>,
    pub provider_id: Option<&'a str>,
}

impl<'a> SpendScope<'a> {
    pub fn of(budget: &'a Budget) -> Self {
        match budget.scope {
            BudgetScope::Global => Self::default(),
            BudgetScope::App => Self {
                app: budget.app.as_deref(),
                provider_id: None,
            },
            BudgetScope::Provider => Self {
                app: budget.app.as_deref(),
                provider_id: budget.provider_id.as_deref(),
            },
        }
    }
}

/// Spend in USD for `[start_ts, end_ts)` (detail rows) plus rollup days in
/// `[first_day, day_after_last)`. Uses the dashboard's effective-row filter so
/// session-log duplicates of proxied requests are not double counted.
pub(crate) fn spend_between(
    db: &Database,
    scope: SpendScope<'_>,
    start_ts: i64,
    end_ts: i64,
    first_day: NaiveDate,
    day_after_last: NaiveDate,
) -> Result<f64, AppError> {
    let conn = lock_conn!(db.conn);
    let mut detail = vec![
        effective_usage_log_filter("l"),
        "l.created_at >= ?".to_string(),
        "l.created_at < ?".to_string(),
    ];
    let mut rollup = vec!["r.date >= ?".to_string(), "r.date < ?".to_string()];
    let mut detail_params: Vec<Box<dyn rusqlite::ToSql>> =
        vec![Box::new(start_ts), Box::new(end_ts)];
    let mut rollup_params: Vec<Box<dyn rusqlite::ToSql>> = vec![
        Box::new(first_day.format("%Y-%m-%d").to_string()),
        Box::new(day_after_last.format("%Y-%m-%d").to_string()),
    ];
    match (scope.app, scope.provider_id) {
        (Some(app), Some(provider)) => {
            for (conds, params, alias) in [
                (&mut detail, &mut detail_params, "l"),
                (&mut rollup, &mut rollup_params, "r"),
            ] {
                conds.push(format!("{alias}.app_type = ? AND {alias}.provider_id = ?"));
                params.push(Box::new(app.to_string()));
                params.push(Box::new(provider.to_string()));
            }
        }
        (Some(app), None) => {
            for (conds, params, alias) in [
                (&mut detail, &mut detail_params, "l"),
                (&mut rollup, &mut rollup_params, "r"),
            ] {
                conds.push(format!(
                    "{} = ?",
                    folded_app_type_sql(&format!("{alias}.app_type"))
                ));
                params.push(Box::new(app.to_string()));
            }
        }
        _ => {}
    }
    let sql = format!(
        "SELECT COALESCE(SUM(c), 0) FROM (
            SELECT CAST(l.total_cost_usd AS REAL) AS c FROM proxy_request_logs l
             WHERE {}
            UNION ALL
            SELECT CAST(r.total_cost_usd AS REAL) FROM usage_daily_rollups r WHERE {}
        )",
        detail.join(" AND "),
        rollup.join(" AND ")
    );
    detail_params.extend(rollup_params);
    let refs: Vec<&dyn rusqlite::ToSql> = detail_params.iter().map(|p| p.as_ref()).collect();
    conn.query_row(&sql, refs.as_slice(), |row| row.get::<_, f64>(0))
        .map_err(|e| AppError::Database(e.to_string()))
}

pub fn list_budgets(db: &Database) -> Vec<Budget> {
    load_json(db, BUDGETS_KEY)
}

pub fn save_budgets(db: &Database, budgets: &[Budget]) -> Result<(), AppError> {
    let mut seen = std::collections::HashSet::new();
    for b in budgets {
        b.validate()?;
        if !seen.insert(b.id.as_str()) {
            return Err(AppError::InvalidInput(format!(
                "duplicate budget id {}",
                b.id
            )));
        }
    }
    save_json(db, BUDGETS_KEY, &budgets)
}

pub fn status_of<Tz: TimeZone>(
    db: &Database,
    budget: &Budget,
    now: &DateTime<Tz>,
) -> Result<BudgetStatus, AppError> {
    let (start, end, first, next, key) = period_bounds(budget.period, now);
    let spent = spend_between(db, SpendScope::of(budget), start, end, first, next)?;
    let percent = if budget.amount_usd > 0.0 {
        spent / budget.amount_usd * 100.0
    } else {
        0.0
    };
    Ok(BudgetStatus {
        budget: budget.clone(),
        spent_usd: spent,
        remaining_usd: (budget.amount_usd - spent).max(0.0),
        percent,
        period_key: key,
        exceeded: spent >= budget.amount_usd,
    })
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct AlertState {
    period: String,
    fired: Vec<u32>,
}

/// Highest threshold newly crossed by `status` (all lower ones are marked
/// as fired too, so a jump from 0 to 100% yields a single event).
fn newly_crossed(state: &mut AlertState, status: &BudgetStatus) -> Option<u32> {
    if state.period != status.period_key {
        *state = AlertState {
            period: status.period_key.clone(),
            fired: Vec::new(),
        };
    }
    let mut crossed: Option<u32> = None;
    let mut thresholds = status.budget.thresholds.clone();
    thresholds.sort_unstable();
    for t in thresholds {
        if status.percent + 1e-9 >= t as f64 && !state.fired.contains(&t) {
            state.fired.push(t);
            crossed = Some(t);
        }
    }
    crossed
}

/// Record a `budget_threshold` activity event for every budget that crossed
/// a new threshold in its current period. Returns `(budget id, threshold)`.
pub fn check_thresholds<Tz: TimeZone>(
    db: &Database,
    now: DateTime<Tz>,
) -> Result<Vec<(String, u32)>, AppError> {
    let budgets: Vec<Budget> = list_budgets(db).into_iter().filter(|b| b.enabled).collect();
    if budgets.is_empty() {
        return Ok(Vec::new());
    }
    let mut state: HashMap<String, AlertState> = load_json(db, ALERT_STATE_KEY);
    state.retain(|id, _| budgets.iter().any(|b| &b.id == id));
    let mut fired = Vec::new();
    for budget in &budgets {
        let status = status_of(db, budget, &now)?;
        let entry = state.entry(budget.id.clone()).or_default();
        if let Some(threshold) = newly_crossed(entry, &status) {
            fired.push((budget.id.clone(), threshold));
            crate::services::activity::record(
                db,
                crate::services::activity::ActivityKind::BudgetThreshold,
                budget.app.as_deref(),
                serde_json::json!({
                    "budgetId": budget.id,
                    "budgetName": budget.name,
                    "threshold": threshold,
                    "percent": (status.percent * 10.0).round() / 10.0,
                    "spentUsd": format!("{:.2}", status.spent_usd),
                    "amountUsd": format!("{:.2}", budget.amount_usd),
                    "period": status.period_key,
                    "action": budget.action,
                }),
            );
        }
    }
    save_json(db, ALERT_STATE_KEY, &state)?;
    Ok(fired)
}

/// What exceeded budgets mean for one request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Enforcement {
    /// Names of exceeded `block` budgets covering the request.
    pub blocked_by: Vec<String>,
    /// Whether an exceeded `throttle` budget covers the request.
    pub throttle: bool,
}

/// Enforcement for a request of `app` to `provider_id` right now.
pub fn enforcement_for(
    db: &Database,
    app: &str,
    provider_id: &str,
) -> Result<Enforcement, AppError> {
    let now = Local::now();
    let mut out = Enforcement::default();
    for budget in list_budgets(db) {
        if !budget.enabled
            || budget.action == BudgetAction::Notify
            || !budget.applies_to(app, provider_id)
        {
            continue;
        }
        if status_of(db, &budget, &now)?.exceeded {
            match budget.action {
                BudgetAction::Block => out.blocked_by.push(budget.name.clone()),
                BudgetAction::Throttle => out.throttle = true,
                BudgetAction::Notify => {}
            }
        }
    }
    Ok(out)
}

/// One-line summary for the tray menu: the first enabled global budget (or
/// the first enabled budget). `None` when no budget is configured.
pub fn tray_summary(db: &Database) -> Option<(f64, f64, BudgetPeriod)> {
    let budgets: Vec<Budget> = list_budgets(db).into_iter().filter(|b| b.enabled).collect();
    let pick = budgets
        .iter()
        .find(|b| b.scope == BudgetScope::Global)
        .or_else(|| budgets.first())?;
    let status = status_of(db, pick, &Local::now()).ok()?;
    Some((status.remaining_usd, pick.amount_usd, pick.period))
}

/// Throttle gate: returns how long a request of `key` must wait so that
/// requests are at least `interval` apart, and reserves its slot.
pub fn reserve_throttle_slot(
    slots: &std::sync::Mutex<HashMap<String, std::time::Instant>>,
    key: &str,
    interval: std::time::Duration,
    now: std::time::Instant,
) -> std::time::Duration {
    let Ok(mut map) = slots.lock() else {
        return std::time::Duration::ZERO;
    };
    let next = map.get(key).copied().unwrap_or(now).max(now);
    map.insert(key.to_string(), next + interval);
    next - now
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::activity::ActivityKind;

    fn budget(id: &str, scope: BudgetScope, amount: f64, action: BudgetAction) -> Budget {
        Budget {
            id: id.into(),
            name: format!("budget {id}"),
            scope,
            app: (scope != BudgetScope::Global).then(|| "claude".to_string()),
            provider_id: (scope == BudgetScope::Provider).then(|| "p1".to_string()),
            period: BudgetPeriod::Monthly,
            amount_usd: amount,
            thresholds: default_thresholds(),
            action,
            enabled: true,
        }
    }

    pub(crate) fn insert_log(
        db: &Database,
        id: &str,
        app: &str,
        provider: &str,
        cost: f64,
        ts: i64,
    ) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                total_cost_usd, latency_ms, status_code, created_at)
             VALUES (?1, ?2, ?3, 'm', ?4, 10, 200, ?5)",
            rusqlite::params![id, provider, app, cost.to_string(), ts],
        )
        .unwrap();
    }

    fn threshold_events(db: &Database) -> usize {
        db.list_activity(100)
            .unwrap()
            .iter()
            .filter(|e| e.kind == ActivityKind::BudgetThreshold.as_str())
            .count()
    }

    #[test]
    fn validation_rejects_bad_budgets() {
        let mut b = budget("a", BudgetScope::App, 10.0, BudgetAction::Notify);
        assert!(b.validate().is_ok());
        b.amount_usd = 0.0;
        assert!(b.validate().is_err());
        let mut b = budget("a", BudgetScope::Provider, 10.0, BudgetAction::Notify);
        b.provider_id = None;
        assert!(b.validate().is_err());
        let mut b = budget("a", BudgetScope::Global, 10.0, BudgetAction::Notify);
        b.thresholds = vec![0];
        assert!(b.validate().is_err());
    }

    #[test]
    fn spend_respects_scope_and_period() {
        let db = Database::memory().unwrap();
        let now = Local::now();
        let ts = now.timestamp();
        insert_log(&db, "a", "claude", "p1", 1.0, ts);
        insert_log(&db, "b", "claude", "p2", 2.0, ts);
        insert_log(&db, "c", "codex", "p1", 4.0, ts);
        insert_log(&db, "d", "claude-desktop", "p9", 8.0, ts);
        // Last year: outside every current period.
        insert_log(&db, "old", "claude", "p1", 100.0, ts - 400 * 86400);

        let global = budget("g", BudgetScope::Global, 100.0, BudgetAction::Notify);
        assert!((status_of(&db, &global, &now).unwrap().spent_usd - 15.0).abs() < 1e-9);
        let app = budget("a", BudgetScope::App, 100.0, BudgetAction::Notify);
        // claude-desktop folds into claude, like the dashboard.
        assert!((status_of(&db, &app, &now).unwrap().spent_usd - 11.0).abs() < 1e-9);
        let provider = budget("p", BudgetScope::Provider, 100.0, BudgetAction::Notify);
        assert!((status_of(&db, &provider, &now).unwrap().spent_usd - 1.0).abs() < 1e-9);
    }

    #[test]
    fn crossing_a_threshold_records_one_event_per_period() {
        let db = Database::memory().unwrap();
        save_budgets(
            &db,
            &[budget("g", BudgetScope::Global, 10.0, BudgetAction::Notify)],
        )
        .unwrap();
        let now = Local::now();
        insert_log(&db, "a", "claude", "p1", 6.0, now.timestamp());

        assert_eq!(check_thresholds(&db, now).unwrap(), vec![("g".into(), 50)]);
        // Same period, nothing new crossed: no further event.
        assert!(check_thresholds(&db, now).unwrap().is_empty());
        assert_eq!(threshold_events(&db), 1);

        // Jumping past 80 and 100 at once yields a single (highest) event.
        insert_log(&db, "b", "claude", "p1", 5.0, now.timestamp());
        assert_eq!(check_thresholds(&db, now).unwrap(), vec![("g".into(), 100)]);
        assert!(check_thresholds(&db, now).unwrap().is_empty());
        assert_eq!(threshold_events(&db), 2);
    }

    #[test]
    fn new_period_resets_fired_thresholds() {
        let mut state = AlertState::default();
        let mut status = BudgetStatus {
            budget: budget("g", BudgetScope::Global, 10.0, BudgetAction::Notify),
            spent_usd: 6.0,
            remaining_usd: 4.0,
            percent: 60.0,
            period_key: "2026-10".into(),
            exceeded: false,
        };
        assert_eq!(newly_crossed(&mut state, &status), Some(50));
        assert_eq!(newly_crossed(&mut state, &status), None);
        status.period_key = "2026-11".into();
        assert_eq!(newly_crossed(&mut state, &status), Some(50));
    }

    #[test]
    fn enforcement_blocks_and_throttles_only_exceeded_matching_budgets() {
        let db = Database::memory().unwrap();
        let ts = Local::now().timestamp();
        insert_log(&db, "a", "claude", "p1", 12.0, ts);
        save_budgets(
            &db,
            &[
                budget("block", BudgetScope::Provider, 10.0, BudgetAction::Block),
                budget("thr", BudgetScope::App, 10.0, BudgetAction::Throttle),
                budget("big", BudgetScope::Global, 1000.0, BudgetAction::Block),
                budget("note", BudgetScope::Global, 1.0, BudgetAction::Notify),
            ],
        )
        .unwrap();

        let e = enforcement_for(&db, "claude", "p1").unwrap();
        assert_eq!(e.blocked_by, vec!["budget block".to_string()]);
        assert!(e.throttle);
        let e = enforcement_for(&db, "claude", "p2").unwrap();
        assert!(e.blocked_by.is_empty());
        assert!(e.throttle);
        assert_eq!(
            enforcement_for(&db, "codex", "p1").unwrap(),
            Enforcement::default()
        );
    }

    #[test]
    fn throttle_slots_space_requests() {
        let slots = std::sync::Mutex::new(HashMap::new());
        let t0 = std::time::Instant::now();
        let i = std::time::Duration::from_secs(5);
        assert_eq!(
            reserve_throttle_slot(&slots, "k", i, t0),
            std::time::Duration::ZERO
        );
        assert_eq!(reserve_throttle_slot(&slots, "k", i, t0), i);
        assert_eq!(reserve_throttle_slot(&slots, "k", i, t0), i * 2);
        assert_eq!(
            reserve_throttle_slot(&slots, "other", i, t0),
            std::time::Duration::ZERO
        );
    }

    #[test]
    fn monthly_bounds_cover_the_whole_month() {
        let now = Local.with_ymd_and_hms(2026, 12, 15, 12, 0, 0).unwrap();
        let (_, _, first, next, key) = period_bounds(BudgetPeriod::Monthly, &now);
        assert_eq!(first, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert_eq!(next, NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
        assert_eq!(key, "2026-12");
    }
}
