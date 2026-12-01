//! Budgets with thresholds and soft/hard enforcement (CO-01, OB-01, OB-02).
//!
//! A budget caps spend for one scope over a period:
//!
//! * scopes: everything, one app, one provider (CO-01), **every session**
//!   ("max $5 per session") or **one project** (OB-01). Sessions and projects
//!   are identified like the RT-05 routing conditions: the request's session
//!   id and the app's active project profile id (`proxy_request_logs.session_id`
//!   / `project_id`);
//! * periods: local day, local calendar week with a configurable first day,
//!   local month, or a rolling window of N hours (OB-02).
//!
//! Crossing a threshold (50/80/100% by default) records one
//! `budget_threshold` activity event per budget, threshold and period (and
//! session, for session budgets). At 100% the budget's action applies to
//! proxied requests:
//!
//! * `notify`: nothing beyond the event;
//! * `throttle`: requests for the scope are spaced [`THROTTLE_INTERVAL`] apart;
//! * `block`: requests fail with a protocol-shaped "budget exceeded" error
//!   naming the budget (provider-level budgets reuse the FEAT-02
//!   `PROVIDER_LIMIT_EXCEEDED` path so failover can skip the provider).
//!
//! OB-06: a budget may opt in to pricing unpriced usage (rows stored at cost 0
//! with tokens because the model has no price) at a fallback rate per million
//! tokens, so unknown models do not slip under the cap.

use super::{load_json, local_midnight_ts, save_json};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::sql_helpers::fresh_input_sql;
use crate::services::usage_stats::{effective_usage_log_filter, folded_app_type_sql};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const BUDGETS_KEY: &str = "usage_budgets";
const ALERT_STATE_KEY: &str = "usage_budget_alert_state";

/// Minimum spacing between requests of a throttled scope.
pub const THROTTLE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

/// Longest rolling window (31 days).
pub const MAX_ROLLING_HOURS: u32 = 24 * 31;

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
    /// Every session on its own (optionally of one app).
    Session,
    /// One project (optionally of one app).
    Project,
}

impl BudgetScope {
    /// Scopes that depend on the request rather than on the provider.
    pub fn is_request_scope(self) -> bool {
        matches!(self, Self::Session | Self::Project)
    }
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
    /// Local calendar week starting on [`Budget::week_start`].
    Weekly,
    Monthly,
    /// The last [`Budget::rolling_hours`] hours.
    Rolling,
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
    /// App id for `app` and `provider` scopes; optional app filter for
    /// `session` and `project` scopes.
    #[serde(default)]
    pub app: Option<String>,
    /// Provider id for the `provider` scope.
    #[serde(default)]
    pub provider_id: Option<String>,
    /// Project (profile) id for the `project` scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub project_id: Option<String>,
    pub period: BudgetPeriod,
    /// First day of a weekly period: 0 = Monday … 6 = Sunday (default Monday).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub week_start: Option<u8>,
    /// Window length of a rolling period in hours (e.g. 5 or 168).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub rolling_hours: Option<u32>,
    pub amount_usd: f64,
    /// Percentages (1..=1000) that raise an activity event when crossed.
    #[serde(default = "default_thresholds")]
    pub thresholds: Vec<u32>,
    pub action: BudgetAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// OB-06: price unpriced usage at this rate (USD per million tokens).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub unpriced_usd_per_mtok: Option<f64>,
}

fn has_text(v: &Option<String>) -> bool {
    v.as_deref().is_some_and(|s| !s.trim().is_empty())
}

fn fold_app(a: &str) -> &str {
    if a == "claude-desktop" {
        "claude"
    } else {
        a
    }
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
        if self.week_start.is_some_and(|d| d > 6) {
            return Err(AppError::InvalidInput(
                "week start must be 0 (Monday) to 6 (Sunday)".into(),
            ));
        }
        if self.period == BudgetPeriod::Rolling
            && !self
                .rolling_hours
                .is_some_and(|h| (1..=MAX_ROLLING_HOURS).contains(&h))
        {
            return Err(AppError::InvalidInput(format!(
                "rolling budgets need a window of 1 to {MAX_ROLLING_HOURS} hours"
            )));
        }
        if self
            .unpriced_usd_per_mtok
            .is_some_and(|r| !r.is_finite() || r < 0.0)
        {
            return Err(AppError::InvalidInput(
                "the fallback price must be a non-negative number".into(),
            ));
        }
        match self.scope {
            BudgetScope::Global | BudgetScope::Session => Ok(()),
            BudgetScope::App if has_text(&self.app) => Ok(()),
            BudgetScope::Provider if has_text(&self.app) && has_text(&self.provider_id) => Ok(()),
            BudgetScope::Project if has_text(&self.project_id) => Ok(()),
            BudgetScope::Project => Err(AppError::InvalidInput(
                "project budgets need a project".into(),
            )),
            _ => Err(AppError::InvalidInput(
                "budget scope needs an app (and a provider for provider budgets)".into(),
            )),
        }
    }

    fn app_matches(&self, app: &str) -> bool {
        self.app
            .as_deref()
            .filter(|a| !a.trim().is_empty())
            .is_none_or(|a| fold_app(a) == fold_app(app))
    }

    /// Whether this provider-level budget covers requests of `app` sent to
    /// `provider_id`. Session and project budgets depend on the request and
    /// are checked by [`request_enforcement`] instead.
    pub fn applies_to(&self, app: &str, provider_id: &str) -> bool {
        match self.scope {
            BudgetScope::Global => true,
            BudgetScope::App => self.app.as_deref().map(fold_app) == Some(fold_app(app)),
            BudgetScope::Provider => {
                self.app.as_deref() == Some(app) && self.provider_id.as_deref() == Some(provider_id)
            }
            BudgetScope::Session | BudgetScope::Project => false,
        }
    }

    /// Whether this budget covers a request described by `req`.
    pub fn covers(&self, req: &RequestScope<'_>) -> bool {
        match self.scope {
            BudgetScope::Session => req.session_id.is_some() && self.app_matches(req.app),
            BudgetScope::Project => {
                req.project_id.is_some()
                    && req.project_id == self.project_id.as_deref()
                    && self.app_matches(req.app)
            }
            _ => req.provider_id.is_some_and(|p| self.applies_to(req.app, p)),
        }
    }
}

/// What identifies a request for budgets (OB-01).
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestScope<'a> {
    pub app: &'a str,
    pub provider_id: Option<&'a str>,
    pub session_id: Option<&'a str>,
    pub project_id: Option<&'a str>,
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
    /// `YYYY-MM-DD` (daily), `week-YYYY-MM-DD` (weekly, first day),
    /// `YYYY-MM` (monthly) or `rolling-<N>h`.
    pub period_key: String,
    pub exceeded: bool,
    /// Session budgets: the session measured (the latest one in the period
    /// unless a request named one). `None` for other scopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub session_id: Option<String>,
}

/// Bounds of one budget period: detail rows in `[start_ts, end_ts)`,
/// rollup days in `[first_day, day_after_last)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub start_ts: i64,
    pub end_ts: i64,
    pub first_day: NaiveDate,
    pub day_after_last: NaiveDate,
    pub key: String,
}

/// Local bounds of the daily / monthly period containing `now`:
/// `(start_ts, end_ts, first_day, day_after_last, key)`.
#[cfg(test)]
pub(crate) fn period_bounds<Tz: TimeZone>(
    period: BudgetPeriod,
    now: &DateTime<Tz>,
) -> (i64, i64, NaiveDate, NaiveDate, String) {
    let w = window(period, None, None, now);
    (w.start_ts, w.end_ts, w.first_day, w.day_after_last, w.key)
}

/// The period of `budget` containing `now`.
pub fn budget_window<Tz: TimeZone>(budget: &Budget, now: &DateTime<Tz>) -> Window {
    window(budget.period, budget.week_start, budget.rolling_hours, now)
}

/// Period containing `now`. Calendar periods start at local midnight (DST
/// aware, see [`local_midnight_ts`]); a rolling window is exactly
/// `hours × 3600` seconds long whatever the clock does.
pub fn window<Tz: TimeZone>(
    period: BudgetPeriod,
    week_start: Option<u8>,
    rolling_hours: Option<u32>,
    now: &DateTime<Tz>,
) -> Window {
    let tz = now.timezone();
    let today = now.date_naive();
    let calendar = |first: NaiveDate, next: NaiveDate, key: String| Window {
        start_ts: local_midnight_ts(&tz, first),
        end_ts: local_midnight_ts(&tz, next),
        first_day: first,
        day_after_last: next,
        key,
    };
    match period {
        BudgetPeriod::Daily => calendar(
            today,
            today.succ_opt().unwrap_or(today),
            today.format("%Y-%m-%d").to_string(),
        ),
        BudgetPeriod::Weekly => {
            let start = u32::from(week_start.unwrap_or(0).min(6));
            let back = (today.weekday().num_days_from_monday() + 7 - start) % 7;
            let first = today - Duration::days(i64::from(back));
            calendar(
                first,
                first + Duration::days(7),
                format!("week-{}", first.format("%Y-%m-%d")),
            )
        }
        BudgetPeriod::Monthly => {
            let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
            calendar(
                first,
                next_month_first(first),
                today.format("%Y-%m").to_string(),
            )
        }
        BudgetPeriod::Rolling => {
            let hours = rolling_hours.unwrap_or(5).clamp(1, MAX_ROLLING_HOURS);
            let end_ts = now.timestamp() + 1;
            let start_ts = end_ts - i64::from(hours) * 3600;
            // Rollups are whole local days: only days entirely inside the
            // window count (in practice rollups only exist for old days).
            let start_day = tz
                .timestamp_opt(start_ts, 0)
                .single()
                .map(|d| d.date_naive())
                .unwrap_or(today);
            let first = start_day.succ_opt().unwrap_or(start_day);
            let last = today.max(first);
            Window {
                start_ts,
                end_ts,
                first_day: first,
                day_after_last: last,
                key: format!("rolling-{hours}h"),
            }
        }
    }
}

pub(crate) fn next_month_first(first: NaiveDate) -> NaiveDate {
    if first.month() == 12 {
        NaiveDate::from_ymd_opt(first.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(first.year(), first.month() + 1, 1)
    }
    .unwrap_or(first)
}

/// Spend filter: everything, one (folded) app, one provider of one app, one
/// session or one project; optionally pricing unpriced rows (OB-06).
#[derive(Debug, Clone, Copy, Default)]
pub struct SpendScope<'a> {
    pub app: Option<&'a str>,
    pub provider_id: Option<&'a str>,
    pub session_id: Option<&'a str>,
    pub project_id: Option<&'a str>,
    pub unpriced_usd_per_mtok: Option<f64>,
}

impl<'a> SpendScope<'a> {
    pub fn of(budget: &'a Budget) -> Self {
        let app = budget.app.as_deref().filter(|a| !a.trim().is_empty());
        let base = Self {
            unpriced_usd_per_mtok: budget.unpriced_usd_per_mtok.filter(|r| *r > 0.0),
            ..Self::default()
        };
        match budget.scope {
            BudgetScope::Global => base,
            BudgetScope::App => Self { app, ..base },
            BudgetScope::Provider => Self {
                app,
                provider_id: budget.provider_id.as_deref(),
                ..base
            },
            BudgetScope::Session => Self { app, ..base },
            BudgetScope::Project => Self {
                app,
                project_id: budget.project_id.as_deref(),
                ..base
            },
        }
    }
}

/// SQL for the cost of a row, plus unpriced tokens at `rate` (OB-06):
/// a row is unpriced when it has tokens but cost 0 and is neither a response
/// cache hit nor from a free (multiplier 0) provider.
fn row_cost_sql(alias: &str, rate: Option<f64>, detail: bool) -> String {
    let cost = format!("CAST({alias}.total_cost_usd AS REAL)");
    let Some(rate) = rate else {
        return cost;
    };
    let tokens = format!(
        "({} + {alias}.output_tokens + {alias}.cache_read_tokens + {alias}.cache_creation_tokens)",
        fresh_input_sql(alias)
    );
    let extra = if detail {
        format!(
            " AND COALESCE({alias}.request_tag, '') <> 'cache_hit' \
             AND CAST({alias}.cost_multiplier AS REAL) <> 0"
        )
    } else {
        String::new()
    };
    format!(
        "({cost} + CASE WHEN {cost} <= 0 AND {tokens} > 0{extra} \
         THEN {tokens} * {rate:.12} / 1000000.0 ELSE 0 END)"
    )
}

/// Spend in USD for `[start_ts, end_ts)` (detail rows) plus rollup days in
/// `[first_day, day_after_last)`. Uses the dashboard's effective-row filter so
/// session-log duplicates of proxied requests are not double counted.
/// Session spend only counts detail rows (rollups carry no session).
pub(crate) fn spend_between(
    db: &Database,
    scope: SpendScope<'_>,
    start_ts: i64,
    end_ts: i64,
    first_day: NaiveDate,
    day_after_last: NaiveDate,
) -> Result<f64, AppError> {
    let conn = lock_conn!(db.conn);
    spend_between_on_conn(&conn, scope, start_ts, end_ts, first_day, day_after_last)
}

pub(crate) fn spend_between_on_conn(
    conn: &rusqlite::Connection,
    scope: SpendScope<'_>,
    start_ts: i64,
    end_ts: i64,
    first_day: NaiveDate,
    day_after_last: NaiveDate,
) -> Result<f64, AppError> {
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
    if let Some(session) = scope.session_id {
        detail.push("l.session_id = ?".to_string());
        detail_params.push(Box::new(session.to_string()));
        rollup.push("0".to_string());
    }
    if let Some(project) = scope.project_id {
        for (conds, params, alias) in [
            (&mut detail, &mut detail_params, "l"),
            (&mut rollup, &mut rollup_params, "r"),
        ] {
            conds.push(format!("{alias}.project_id = ?"));
            params.push(Box::new(project.to_string()));
        }
    }
    let rate = scope.unpriced_usd_per_mtok;
    let sql = format!(
        "SELECT COALESCE(SUM(c), 0) FROM (
            SELECT {} AS c FROM proxy_request_logs l
             WHERE {}
            UNION ALL
            SELECT {} FROM usage_daily_rollups r WHERE {}
        )",
        row_cost_sql("l", rate, true),
        detail.join(" AND "),
        row_cost_sql("r", rate, false),
        rollup.join(" AND ")
    );
    detail_params.extend(rollup_params);
    let refs: Vec<&dyn rusqlite::ToSql> = detail_params.iter().map(|p| p.as_ref()).collect();
    conn.query_row(&sql, refs.as_slice(), |row| row.get::<_, f64>(0))
        .map_err(|e| AppError::Database(e.to_string()))
}

/// The session with the latest request in `[start_ts, end_ts)` (optionally
/// of one folded app): what a session budget shows when no request names one.
fn latest_session(
    conn: &rusqlite::Connection,
    app: Option<&str>,
    start_ts: i64,
    end_ts: i64,
) -> Option<String> {
    let mut sql = String::from(
        "SELECT session_id FROM proxy_request_logs
          WHERE session_id IS NOT NULL AND session_id <> ''
            AND created_at >= ?1 AND created_at < ?2",
    );
    if app.is_some() {
        sql.push_str(&format!(" AND {} = ?3", folded_app_type_sql("app_type")));
    }
    sql.push_str(" ORDER BY created_at DESC LIMIT 1");
    let result = match app {
        Some(app) => conn.query_row(&sql, rusqlite::params![start_ts, end_ts, app], |r| {
            r.get::<_, String>(0)
        }),
        None => conn.query_row(&sql, rusqlite::params![start_ts, end_ts], |r| {
            r.get::<_, String>(0)
        }),
    };
    result.optional().ok().flatten()
}

pub fn list_budgets(db: &Database) -> Vec<Budget> {
    load_json(db, BUDGETS_KEY)
}

/// Replace the budget list. Budgets locked by a team policy (CL-02) must be
/// kept unchanged; used by the UI and the local API.
pub fn save_budgets(db: &Database, budgets: &[Budget]) -> Result<(), AppError> {
    crate::services::team_bundle::policy::check_budgets(db, budgets)?;
    store_budgets(db, budgets)
}

/// Validate and store the budget list without the policy check (installing
/// a team policy).
pub(crate) fn store_budgets(db: &Database, budgets: &[Budget]) -> Result<(), AppError> {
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

/// Status of `budget` now. Session budgets measure the latest session.
pub fn status_of<Tz: TimeZone>(
    db: &Database,
    budget: &Budget,
    now: &DateTime<Tz>,
) -> Result<BudgetStatus, AppError> {
    let conn = lock_conn!(db.conn);
    status_on_conn(&conn, budget, now, None)
}

/// Status of `budget` now; a session budget measures `session_id` when
/// given, else the latest session.
pub fn status_on_conn<Tz: TimeZone>(
    conn: &rusqlite::Connection,
    budget: &Budget,
    now: &DateTime<Tz>,
    session_id: Option<&str>,
) -> Result<BudgetStatus, AppError> {
    let w = budget_window(budget, now);
    let mut scope = SpendScope::of(budget);
    let mut session = None;
    if budget.scope == BudgetScope::Session {
        session = match session_id {
            Some(s) => Some(s.to_string()),
            None => latest_session(conn, scope.app, w.start_ts, w.end_ts),
        };
    }
    let spent = match (budget.scope, session.as_deref()) {
        (BudgetScope::Session, None) => 0.0,
        (_, s) => {
            scope.session_id = s;
            spend_between_on_conn(
                conn,
                scope,
                w.start_ts,
                w.end_ts,
                w.first_day,
                w.day_after_last,
            )?
        }
    };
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
        period_key: w.key,
        exceeded: spent >= budget.amount_usd,
        session_id: session,
    })
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct AlertState {
    period: String,
    fired: Vec<u32>,
}

/// Key under which thresholds fire once: the period, plus the session for
/// session budgets (a new session re-arms them).
fn alert_key(status: &BudgetStatus) -> String {
    match &status.session_id {
        Some(s) => format!("{}:{s}", status.period_key),
        None => status.period_key.clone(),
    }
}

/// Highest threshold newly crossed by `status` (all lower ones are marked
/// as fired too, so a jump from 0 to 100% yields a single event). Rolling
/// windows re-arm a threshold once spend falls back below it.
fn newly_crossed(state: &mut AlertState, status: &BudgetStatus) -> Option<u32> {
    let key = alert_key(status);
    if state.period != key {
        *state = AlertState {
            period: key,
            fired: Vec::new(),
        };
    }
    if status.budget.period == BudgetPeriod::Rolling {
        state
            .fired
            .retain(|t| status.percent + 1e-9 >= f64::from(*t));
    }
    let mut crossed: Option<u32> = None;
    let mut thresholds = status.budget.thresholds.clone();
    thresholds.sort_unstable();
    for t in thresholds {
        if status.percent + 1e-9 >= f64::from(t) && !state.fired.contains(&t) {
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
                    "sessionId": status.session_id,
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

fn enforce(out: &mut Enforcement, budget: &Budget, exceeded: bool) {
    if !exceeded {
        return;
    }
    match budget.action {
        BudgetAction::Block => out.blocked_by.push(budget.name.clone()),
        BudgetAction::Throttle => out.throttle = true,
        BudgetAction::Notify => {}
    }
}

/// Enforcement of provider-level budgets (global / app / provider) for a
/// request of `app` to `provider_id` right now.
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
        let exceeded = status_of(db, &budget, &now)?.exceeded;
        enforce(&mut out, &budget, exceeded);
    }
    Ok(out)
}

/// OB-01: enforcement of session and project budgets for a request of `app`
/// in `session_id` with the active project `project_id`. Without such
/// budgets the database is only read for the budget list.
pub fn request_enforcement(
    db: &Database,
    app: &str,
    session_id: Option<&str>,
    project_id: Option<&str>,
) -> Result<Enforcement, AppError> {
    let budgets: Vec<Budget> = list_budgets(db)
        .into_iter()
        .filter(|b| b.enabled && b.action != BudgetAction::Notify && b.scope.is_request_scope())
        .collect();
    let mut out = Enforcement::default();
    if budgets.is_empty() {
        return Ok(out);
    }
    let req = RequestScope {
        app,
        provider_id: None,
        session_id,
        project_id,
    };
    let now = Local::now();
    let conn = lock_conn!(db.conn);
    for budget in budgets.iter().filter(|b| b.covers(&req)) {
        let exceeded = status_on_conn(&conn, budget, &now, session_id)?.exceeded;
        enforce(&mut out, budget, exceeded);
    }
    Ok(out)
}

/// Every enabled budget covering `req`, with its status for that request
/// (session budgets measure `req.session_id`), sorted by percent descending.
pub fn statuses_for_request<Tz: TimeZone>(
    conn: &rusqlite::Connection,
    budgets: &[Budget],
    req: &RequestScope<'_>,
    now: &DateTime<Tz>,
) -> Result<Vec<BudgetStatus>, AppError> {
    let mut out = Vec::new();
    for budget in budgets.iter().filter(|b| b.enabled && b.covers(req)) {
        out.push(status_on_conn(conn, budget, now, req.session_id)?);
    }
    out.sort_by(|a, b| b.percent.total_cmp(&a.percent));
    Ok(out)
}

/// One tray line per enabled budget (at most [`TRAY_MAX`]): global budgets
/// first, then the rest in list order.
pub fn tray_summary(db: &Database) -> Vec<BudgetStatus> {
    let mut budgets: Vec<Budget> = list_budgets(db).into_iter().filter(|b| b.enabled).collect();
    budgets.sort_by_key(|b| b.scope != BudgetScope::Global);
    let now = Local::now();
    budgets
        .iter()
        .take(TRAY_MAX)
        .filter_map(|b| status_of(db, b, &now).ok())
        .collect()
}

/// Budgets listed in the tray menu.
pub const TRAY_MAX: usize = 5;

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
#[path = "budget_tests.rs"]
mod tests;
