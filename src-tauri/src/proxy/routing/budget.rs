//! Spend budgets enforced by the router (CCS-701).
//!
//! In-memory spend counters per provider, per app and globally, for the
//! current local day and month. They are seeded from the request log at
//! start (so they survive restarts) and updated by the batched usage writer
//! after every priced row (the one usage path, CCS-505).
//!
//! When a provider reaches 100 % of its daily or monthly limit
//! (`limitDailyUsd` / `limitMonthlyUsd`), its budget action decides:
//! *block* (skip it, fail the request if nothing else is left), *fail over*
//! (try it only after every provider within budget) or *warn* (route as
//! usual). App and global budgets apply to every provider of the app. 80 %
//! and 100 % crossings emit one `budget-alert` event per period.

use crate::proxy::kinds::BreakerKey;
use chrono::{Datelike, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// What the router does with a provider whose budget is used up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum BudgetAction {
    /// Never route to it while over budget.
    Block,
    /// Try it only after every provider within budget.
    #[default]
    Failover,
    /// Route as usual; only alert.
    Warn,
}

/// Daily / monthly USD limits.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BudgetLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub daily_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub monthly_usd: Option<f64>,
}

impl BudgetLimits {
    pub fn new(daily_usd: Option<f64>, monthly_usd: Option<f64>) -> Self {
        Self {
            daily_usd: daily_usd.filter(|v| *v > 0.0),
            monthly_usd: monthly_usd.filter(|v| *v > 0.0),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.daily_usd.filter(|v| *v > 0.0).is_none()
            && self.monthly_usd.filter(|v| *v > 0.0).is_none()
    }
}

/// Which counter a budget belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum BudgetScope {
    Provider { app: String, provider_id: String },
    App { app: String },
    Global,
}

impl BudgetScope {
    pub fn label(&self) -> String {
        match self {
            Self::Provider { provider_id, .. } => format!("provider {provider_id}"),
            Self::App { app } => format!("app {app}"),
            Self::Global => "global".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum BudgetPeriod {
    Daily,
    Monthly,
}

/// Spent vs. limit of one scope and period.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BudgetUsage {
    pub scope: BudgetScope,
    pub period: BudgetPeriod,
    pub spent_usd: f64,
    pub limit_usd: f64,
    pub percent: f64,
}

impl BudgetUsage {
    pub fn exhausted(&self) -> bool {
        self.spent_usd >= self.limit_usd
    }
}

/// Payload of the `budget-alert` event.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BudgetAlert {
    pub usage: BudgetUsage,
    /// 80 or 100.
    pub threshold: u8,
}

#[derive(Debug)]
struct Period<K: std::hash::Hash + Eq> {
    day: HashMap<K, f64>,
    month: HashMap<K, f64>,
}

impl<K: std::hash::Hash + Eq> Default for Period<K> {
    fn default() -> Self {
        Self {
            day: HashMap::new(),
            month: HashMap::new(),
        }
    }
}

impl<K: std::hash::Hash + Eq + Clone> Period<K> {
    fn add(&mut self, key: &K, cost: f64) {
        *self.day.entry(key.clone()).or_default() += cost;
        *self.month.entry(key.clone()).or_default() += cost;
    }

    fn get(&self, key: &K, period: BudgetPeriod) -> f64 {
        match period {
            BudgetPeriod::Daily => self.day.get(key).copied().unwrap_or(0.0),
            BudgetPeriod::Monthly => self.month.get(key).copied().unwrap_or(0.0),
        }
    }
}

#[derive(Debug)]
struct State {
    day: NaiveDate,
    month: (i32, u32),
    providers: Period<BreakerKey>,
    apps: Period<String>,
    global: Period<()>,
    /// (scope, period, threshold) already alerted in the current period.
    alerted: HashSet<(BudgetScope, BudgetPeriod, u8)>,
}

impl State {
    fn new(today: NaiveDate) -> Self {
        Self {
            day: today,
            month: (today.year(), today.month()),
            providers: Period::default(),
            apps: Period::default(),
            global: Period::default(),
            alerted: HashSet::new(),
        }
    }

    /// Resets the counters whose period ended.
    fn roll(&mut self, today: NaiveDate) {
        if (today.year(), today.month()) != self.month {
            *self = Self::new(today);
            return;
        }
        if today != self.day {
            self.day = today;
            self.providers.day.clear();
            self.apps.day.clear();
            self.global.day.clear();
            self.alerted.retain(|(_, p, _)| *p != BudgetPeriod::Daily);
        }
    }

    fn spent(&self, scope: &BudgetScope, period: BudgetPeriod) -> f64 {
        match scope {
            BudgetScope::Provider { app, provider_id } => self
                .providers
                .get(&BreakerKey::new(app, provider_id), period),
            BudgetScope::App { app } => self.apps.get(app, period),
            BudgetScope::Global => self.global.get(&(), period),
        }
    }
}

/// Live spend counters.
pub struct SpendCounters {
    state: Mutex<State>,
}

impl Default for SpendCounters {
    fn default() -> Self {
        Self {
            state: Mutex::new(State::new(Local::now().date_naive())),
        }
    }
}

/// Seed rows: (app, provider id, spent today, spent this month).
pub type SeedRow = (String, String, f64, f64);

impl SpendCounters {
    fn lock(&self, today: NaiveDate) -> std::sync::MutexGuard<'_, State> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.roll(today);
        state
    }

    /// Replaces the counters with spend read from the request log.
    pub fn seed(&self, rows: &[SeedRow], today: NaiveDate) {
        let mut state = self.lock(today);
        let alerted = std::mem::take(&mut state.alerted);
        *state = State::new(today);
        state.alerted = alerted;
        for (app, provider, day, month) in rows {
            let key = BreakerKey::new(app, provider);
            *state.providers.day.entry(key.clone()).or_default() += day;
            *state.providers.month.entry(key).or_default() += month;
            *state.apps.day.entry(app.clone()).or_default() += day;
            *state.apps.month.entry(app.clone()).or_default() += month;
            *state.global.day.entry(()).or_default() += day;
            *state.global.month.entry(()).or_default() += month;
        }
    }

    /// Adds the cost of one stored request.
    pub fn add(&self, app: &str, provider: &str, cost: f64, today: NaiveDate) {
        if !(cost.is_finite() && cost > 0.0) {
            return;
        }
        let mut state = self.lock(today);
        state.providers.add(&BreakerKey::new(app, provider), cost);
        state.apps.add(&app.to_string(), cost);
        state.global.add(&(), cost);
    }

    pub fn spent(&self, scope: &BudgetScope, period: BudgetPeriod, today: NaiveDate) -> f64 {
        self.lock(today).spent(scope, period)
    }

    /// Usage of `scope` against `limits` (one entry per configured period).
    pub fn usage(
        &self,
        scope: &BudgetScope,
        limits: &BudgetLimits,
        today: NaiveDate,
    ) -> Vec<BudgetUsage> {
        let state = self.lock(today);
        [
            (BudgetPeriod::Daily, limits.daily_usd),
            (BudgetPeriod::Monthly, limits.monthly_usd),
        ]
        .into_iter()
        .filter_map(|(period, limit)| {
            let limit = limit.filter(|l| *l > 0.0)?;
            let spent = state.spent(scope, period);
            Some(BudgetUsage {
                scope: scope.clone(),
                period,
                spent_usd: spent,
                limit_usd: limit,
                percent: spent / limit * 100.0,
            })
        })
        .collect()
    }

    /// 80 % / 100 % crossings of `usages` not alerted yet this period.
    pub fn take_alerts(&self, usages: &[BudgetUsage], today: NaiveDate) -> Vec<BudgetAlert> {
        let mut state = self.lock(today);
        let mut out = Vec::new();
        for usage in usages {
            for threshold in [100u8, 80] {
                if usage.percent >= threshold as f64 {
                    let key = (usage.scope.clone(), usage.period, threshold);
                    if state.alerted.insert(key) {
                        out.push(BudgetAlert {
                            usage: usage.clone(),
                            threshold,
                        });
                    }
                    break;
                }
            }
        }
        out
    }

    /// Drops a deleted provider's counters and alert marks (CCS-1003). Its
    /// past spend stays in the app and global totals.
    pub fn forget(&self, app: &str, provider: &str) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let key = BreakerKey::new(app, provider);
        state.providers.day.remove(&key);
        state.providers.month.remove(&key);
        state.alerted.retain(|(scope, _, _)| {
            !matches!(scope, BudgetScope::Provider { app: a, provider_id } if a == app && provider_id == provider)
        });
    }

    /// Whether any counter or alert mark still names `provider`.
    #[cfg(test)]
    pub fn mentions(&self, provider: &str) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state
            .providers
            .day
            .keys()
            .chain(state.providers.month.keys())
            .any(|k| k.provider == provider)
            || state.alerted.iter().any(|(scope, _, _)| {
                matches!(scope, BudgetScope::Provider { provider_id, .. } if provider_id == provider)
            })
    }
}

/// Today in local time (budgets follow the user's calendar, like the
/// dashboard's "today").
pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// Local midnight of `today` and the first of its month, as epoch seconds.
pub fn period_starts(today: NaiveDate) -> (i64, i64) {
    let to_epoch = |d: NaiveDate| {
        d.and_hms_opt(0, 0, 0)
            .and_then(|t| t.and_local_timezone(Local).earliest())
            .map(|t| t.timestamp())
            .unwrap_or(0)
    };
    let month_start = today.with_day(1).unwrap_or(today);
    (to_epoch(today), to_epoch(month_start))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn provider(id: &str) -> BudgetScope {
        BudgetScope::Provider {
            app: "claude".into(),
            provider_id: id.into(),
        }
    }

    #[test]
    fn counters_roll_over_with_the_calendar() {
        let c = SpendCounters::default();
        let day1 = d(2026, 3, 30);
        c.add("claude", "a", 2.0, day1);
        c.add("claude", "a", 1.0, day1);
        assert_eq!(c.spent(&provider("a"), BudgetPeriod::Daily, day1), 3.0);
        let day2 = d(2026, 3, 31);
        assert_eq!(c.spent(&provider("a"), BudgetPeriod::Daily, day2), 0.0);
        assert_eq!(c.spent(&provider("a"), BudgetPeriod::Monthly, day2), 3.0);
        assert_eq!(
            c.spent(
                &BudgetScope::App {
                    app: "claude".into()
                },
                BudgetPeriod::Monthly,
                day2
            ),
            3.0
        );
        let next_month = d(2026, 4, 1);
        assert_eq!(
            c.spent(&provider("a"), BudgetPeriod::Monthly, next_month),
            0.0
        );
    }

    #[test]
    fn alerts_fire_once_per_threshold_and_period() {
        let c = SpendCounters::default();
        let day = d(2026, 5, 2);
        let limits = BudgetLimits::new(Some(10.0), None);
        c.add("claude", "a", 8.5, day);
        let alerts = c.take_alerts(&c.usage(&provider("a"), &limits, day), day);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].threshold, 80);
        assert!(c
            .take_alerts(&c.usage(&provider("a"), &limits, day), day)
            .is_empty());
        c.add("claude", "a", 2.0, day);
        let alerts = c.take_alerts(&c.usage(&provider("a"), &limits, day), day);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].threshold, 100);
        assert!(c.usage(&provider("a"), &limits, day)[0].exhausted());
    }

    #[test]
    fn scope_serializes_for_the_frontend() {
        assert_eq!(
            serde_json::to_value(provider("a")).unwrap(),
            serde_json::json!({"kind": "provider", "app": "claude", "providerId": "a"})
        );
        assert_eq!(
            serde_json::to_value(BudgetAction::Failover).unwrap(),
            serde_json::json!("failover")
        );
    }

    #[test]
    fn seed_replaces_counters() {
        let c = SpendCounters::default();
        let day = d(2026, 5, 2);
        c.add("claude", "a", 1.0, day);
        c.seed(&[("claude".into(), "a".into(), 4.0, 9.0)], day);
        assert_eq!(c.spent(&provider("a"), BudgetPeriod::Daily, day), 4.0);
        assert_eq!(
            c.spent(&BudgetScope::Global, BudgetPeriod::Monthly, day),
            9.0
        );
    }
}
