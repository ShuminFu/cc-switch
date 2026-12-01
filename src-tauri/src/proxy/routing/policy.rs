//! The user's routing policy (CCS-701…706, CCS-705 limits).
//!
//! Stored as one JSON document in the `settings` table (key
//! [`POLICY_SETTING_KEY`]), so it travels with database backups and sync and
//! needs no schema migration; the routing snapshot (CCS-512) carries the
//! parsed form, and saving it bumps the snapshot generation through the
//! update hook.

use super::budget::{BudgetAction, BudgetLimits};
use super::limits::ProviderLimits;
use super::retry_policy::RetryPolicy;
use super::rules::{ModelAlias, RoutingRule};
use super::shadow::TrafficShare;
use super::strategy::Strategy;
use crate::database::Database;
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const POLICY_SETTING_KEY: &str = "routing_policy";

/// Budget of one provider (overrides `limitDailyUsd` / `limitMonthlyUsd` in
/// the provider's meta when set).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProviderBudget {
    #[serde(default, flatten)]
    pub limits: BudgetLimits,
    #[serde(default)]
    pub action: BudgetAction,
}

/// What a prepaid balance below its threshold does (CCS-1307).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum BalanceAction {
    /// Tried last.
    #[default]
    Demote,
    /// Not used until the balance is back above the threshold.
    Block,
}

/// "Balance below X → demote or block" of one provider (CCS-1307). The
/// amount is in the currency the provider's balance query reports.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BalanceThreshold {
    pub min_balance: f64,
    #[serde(default)]
    pub action: BalanceAction,
}

/// Routing policy of one app.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AppPolicy {
    /// Spend limit of the whole app.
    #[serde(default)]
    pub budget: BudgetLimits,
    /// What an exhausted app budget does: `block` rejects requests, anything
    /// else only alerts.
    #[serde(default = "warn_action")]
    pub budget_action: BudgetAction,
    /// Per-provider budgets and actions, by provider id.
    #[serde(default)]
    pub provider_budgets: BTreeMap<String, ProviderBudget>,
    /// How candidates are ordered (CCS-703).
    #[serde(default)]
    pub strategy: Strategy,
    /// Weights for `weighted_round_robin`, by provider id (default 1).
    #[serde(default)]
    pub weights: BTreeMap<String, u32>,
    /// Ordered model routing rules (CCS-702); the first match wins.
    #[serde(default)]
    pub rules: Vec<RoutingRule>,
    /// Client model aliases, applied before rules (CCS-702).
    #[serde(default)]
    pub aliases: Vec<ModelAlias>,
    /// Retry policy (CCS-706).
    #[serde(default)]
    pub retry: RetryPolicy,
    /// Concurrency and RPM / TPM limits, by provider id (CCS-705).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub provider_limits: BTreeMap<String, ProviderLimits>,
    /// Shares of non-streaming requests mirrored to candidates (CCS-712).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub shadow: Vec<TrafficShare>,
    /// Whether a mirror's 429 or exhausted-quota headers cool the candidate
    /// down for live traffic too (CCS-1010); off by default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub shadow_cools_candidate: bool,
    /// Shares of live traffic routed to a candidate first (CCS-712).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub split: Vec<TrafficShare>,
    /// Prepaid-balance thresholds, by provider id (CCS-1307).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub balance_thresholds: BTreeMap<String, BalanceThreshold>,
}

fn warn_action() -> BudgetAction {
    BudgetAction::Warn
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RoutingPolicy {
    /// Spend limit across every app.
    #[serde(default)]
    pub global_budget: BudgetLimits,
    #[serde(default = "warn_action")]
    pub global_budget_action: BudgetAction,
    /// Per-app policy, by app id (`claude`, `codex`, …).
    #[serde(default)]
    pub apps: BTreeMap<String, AppPolicy>,
}

impl RoutingPolicy {
    /// The policy of `app` (defaults when none is configured).
    pub fn app(&self, app: &str) -> std::borrow::Cow<'_, AppPolicy> {
        match self.apps.get(app) {
            Some(policy) => std::borrow::Cow::Borrowed(policy),
            None => std::borrow::Cow::Owned(AppPolicy {
                budget_action: BudgetAction::Warn,
                ..Default::default()
            }),
        }
    }

    /// Rejects values the router cannot apply.
    pub fn validate(&self) -> Result<(), String> {
        let check = |limits: &BudgetLimits, what: &str| -> Result<(), String> {
            for v in [limits.daily_usd, limits.monthly_usd].into_iter().flatten() {
                if !v.is_finite() || v < 0.0 {
                    return Err(format!("{what}: budget must be a positive amount"));
                }
            }
            Ok(())
        };
        check(&self.global_budget, "global")?;
        for (app, policy) in &self.apps {
            check(&policy.budget, app)?;
            super::rules::validate(&policy.rules, &policy.aliases)
                .map_err(|e| format!("{app}: {e}"))?;
            policy
                .retry
                .validate()
                .map_err(|e| format!("{app}: retry policy: {e}"))?;
            for (id, budget) in &policy.provider_budgets {
                check(&budget.limits, &format!("{app}/{id}"))?;
            }
            super::shadow::validate_shares(&policy.shadow, &format!("{app}: shadow"))?;
            super::shadow::validate_shares(&policy.split, &format!("{app}: split"))?;
            for (id, limits) in &policy.provider_limits {
                limits.validate().map_err(|e| format!("{app}/{id}: {e}"))?;
            }
            for (id, threshold) in &policy.balance_thresholds {
                if !threshold.min_balance.is_finite() || threshold.min_balance < 0.0 {
                    return Err(format!(
                        "{app}/{id}: balance threshold must be a positive amount"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Reads the stored policy; an unparseable document is reported and
    /// replaced by defaults (it is never overwritten implicitly).
    pub fn load(db: &Database) -> Self {
        match db.get_setting(POLICY_SETTING_KEY) {
            Ok(Some(raw)) => serde_json::from_str(&raw).unwrap_or_else(|e| {
                log::warn!("[Routing] routing_policy 解析失败，使用默认策略: {e}");
                Self::default()
            }),
            Ok(None) => Self::default(),
            Err(e) => {
                log::warn!("[Routing] 读取 routing_policy 失败: {e}");
                Self::default()
            }
        }
    }

    pub fn save(&self, db: &Database) -> Result<(), AppError> {
        self.validate().map_err(AppError::Message)?;
        let raw = serde_json::to_string(self)
            .map_err(|e| AppError::Message(format!("serialize routing policy: {e}")))?;
        db.set_setting(POLICY_SETTING_KEY, &raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults() {
        let db = Database::memory().unwrap();
        assert_eq!(RoutingPolicy::load(&db), RoutingPolicy::default());
        let mut policy = RoutingPolicy {
            global_budget: BudgetLimits::new(Some(5.0), None),
            ..Default::default()
        };
        policy.apps.insert(
            "claude".into(),
            AppPolicy {
                budget_action: BudgetAction::Block,
                provider_budgets: [(
                    "a".to_string(),
                    ProviderBudget {
                        limits: BudgetLimits::new(Some(1.0), Some(10.0)),
                        action: BudgetAction::Block,
                    },
                )]
                .into(),
                ..Default::default()
            },
        );
        policy.save(&db).unwrap();
        assert_eq!(RoutingPolicy::load(&db), policy);
        assert_eq!(
            RoutingPolicy::default().app("codex").budget_action,
            BudgetAction::Warn
        );
        let bad = RoutingPolicy {
            global_budget: BudgetLimits {
                daily_usd: Some(-1.0),
                monthly_usd: None,
            },
            ..Default::default()
        };
        assert!(bad.save(&db).is_err());
    }

    #[test]
    fn unknown_fields_and_bad_json_fall_back_to_defaults() {
        let db = Database::memory().unwrap();
        db.set_setting(POLICY_SETTING_KEY, "{not json").unwrap();
        assert_eq!(RoutingPolicy::load(&db), RoutingPolicy::default());
        db.set_setting(
            POLICY_SETTING_KEY,
            r#"{"globalBudget":{"dailyUsd":3},"future":true}"#,
        )
        .unwrap();
        assert_eq!(RoutingPolicy::load(&db).global_budget.daily_usd, Some(3.0));
    }
}
