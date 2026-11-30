//! Subscription and coding-plan quotas in routing (CCS-714).
//!
//! Coding-plan and subscription quotas are fetched by the usage queries
//! (`get_coding_plan_quota`, `get_subscription_quota`) when the UI or the
//! tray refreshes them. Each successful result is reported here: a tier at
//! 100 % utilization with a future `resetsAt` marks the provider as
//! exhausted until then, and the router demotes it (tries it last) until the
//! reset — after which it is restored automatically. The registry is
//! process-wide so it survives proxy restarts within the app session.
//!
//! Upstream rate-limit headers on successful responses (CCS-507) feed the
//! same demotion through the router's cooldown registry
//! (`*-remaining: 0` + reset), see `ProviderRouter::observe_quota_headers`.

use crate::proxy::kinds::BreakerKey;
use crate::services::subscription::SubscriptionQuota;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// A tier at or above this utilization (percent) is exhausted.
pub const EXHAUSTED_PERCENT: f64 = 100.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaExhaustion {
    pub provider_id: String,
    /// Epoch ms of the latest reset among the exhausted tiers.
    pub until_epoch_ms: i64,
    /// e.g. `five_hour 100%`.
    pub source: String,
}

#[derive(Default)]
pub struct QuotaRegistry {
    entries: Mutex<HashMap<BreakerKey, QuotaExhaustion>>,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The exhaustion a quota result describes, if any: tiers at ≥ 100 % whose
/// reset is in the future (latest reset wins).
pub fn exhaustion_of(quota: &SubscriptionQuota, now_epoch_ms: i64) -> Option<(i64, String)> {
    if !quota.success {
        return None;
    }
    quota
        .tiers
        .iter()
        .filter(|tier| tier.utilization >= EXHAUSTED_PERCENT)
        .filter_map(|tier| {
            let reset = tier.resets_at.as_deref()?;
            let at = chrono::DateTime::parse_from_rfc3339(reset.trim())
                .ok()?
                .timestamp_millis();
            (at > now_epoch_ms).then(|| (at, format!("{} {:.0}%", tier.name, tier.utilization)))
        })
        .max_by_key(|(at, _)| *at)
}

impl QuotaRegistry {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<BreakerKey, QuotaExhaustion>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Records a fresh quota result of `provider` (clears a previous
    /// exhaustion when the quota has room again).
    pub fn report(&self, app: &str, provider: &str, quota: &SubscriptionQuota) {
        let key = BreakerKey::new(app, provider);
        match exhaustion_of(quota, now_ms()) {
            Some((until, source)) => {
                log::info!("[Quota] {key} exhausted until {until} ({source}): demoted");
                self.lock().insert(
                    key,
                    QuotaExhaustion {
                        provider_id: provider.to_string(),
                        until_epoch_ms: until,
                        source,
                    },
                );
                crate::ui_events::emit_provider_health_changed();
            }
            None if quota.success && self.lock().remove(&key).is_some() => {
                crate::ui_events::emit_provider_health_changed();
            }
            None => {}
        }
    }

    /// The active exhaustion of `provider` (expired ones are dropped: the
    /// provider is restored after the reset).
    pub fn active(&self, app: &str, provider: &str) -> Option<QuotaExhaustion> {
        let key = BreakerKey::new(app, provider);
        let mut entries = self.lock();
        match entries.get(&key) {
            Some(e) if e.until_epoch_ms > now_ms() => Some(e.clone()),
            Some(_) => {
                entries.remove(&key);
                None
            }
            None => None,
        }
    }

    /// Forgets an exhaustion (manual "end now").
    pub fn clear(&self, app: &str, provider: &str) {
        self.lock().remove(&BreakerKey::new(app, provider));
    }

    pub fn list(&self, app: &str) -> Vec<QuotaExhaustion> {
        let keys: Vec<BreakerKey> = self
            .lock()
            .keys()
            .filter(|k| k.app == app)
            .cloned()
            .collect();
        keys.iter()
            .filter_map(|k| self.active(&k.app, &k.provider))
            .collect()
    }

    #[cfg(test)]
    pub fn insert_for_test(&self, app: &str, provider: &str, until_epoch_ms: i64) {
        self.lock().insert(
            BreakerKey::new(app, provider),
            QuotaExhaustion {
                provider_id: provider.to_string(),
                until_epoch_ms,
                source: "test 100%".into(),
            },
        );
    }

    #[cfg(test)]
    pub fn clear_for_test(&self) {
        self.lock().clear();
    }
}

/// The process-wide registry.
pub fn global() -> &'static QuotaRegistry {
    static REGISTRY: OnceLock<QuotaRegistry> = OnceLock::new();
    REGISTRY.get_or_init(QuotaRegistry::default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::subscription::{CredentialStatus, QuotaTier};

    fn quota(tiers: Vec<(f64, Option<&str>)>) -> SubscriptionQuota {
        SubscriptionQuota {
            tool: "claude".into(),
            credential_status: CredentialStatus::Valid,
            credential_message: None,
            success: true,
            tiers: tiers
                .into_iter()
                .enumerate()
                .map(|(i, (utilization, resets_at))| QuotaTier {
                    name: format!("tier{i}"),
                    utilization,
                    resets_at: resets_at.map(str::to_string),
                    used_value_usd: None,
                    max_value_usd: None,
                })
                .collect(),
            extra_usage: None,
            error: None,
            queried_at: None,
        }
    }

    #[test]
    fn exhausted_tier_with_future_reset_demotes_until_then() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        let q = quota(vec![
            (55.0, Some("2026-01-01T05:00:00Z")),
            (100.0, Some("2026-01-01T02:00:00Z")),
            (100.0, Some("2025-12-31T23:00:00Z")),
        ]);
        let (until, source) = exhaustion_of(&q, now).unwrap();
        assert_eq!(until, now + 2 * 3_600_000);
        assert_eq!(source, "tier1 100%");
        assert!(exhaustion_of(&quota(vec![(99.0, Some("2026-01-01T02:00:00Z"))]), now).is_none());
        assert!(exhaustion_of(&quota(vec![(100.0, None)]), now).is_none());
    }

    #[test]
    fn report_records_and_clears_and_expires() {
        let reg = QuotaRegistry::default();
        let future = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        reg.report("claude", "a", &quota(vec![(100.0, Some(&future))]));
        assert!(reg.active("claude", "a").is_some());
        assert_eq!(reg.list("claude").len(), 1);
        reg.report("claude", "a", &quota(vec![(10.0, Some(&future))]));
        assert!(reg.active("claude", "a").is_none(), "room again → restored");
        reg.insert_for_test("claude", "b", now_ms() - 1);
        assert!(
            reg.active("claude", "b").is_none(),
            "reset passed → restored"
        );
    }
}
