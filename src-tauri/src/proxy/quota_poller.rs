//! Background quota and balance polling (CCS-1307).
//!
//! Coding-plan and subscription quotas used to reach the router only when
//! the UI queried them, so with the window closed an exhausted plan was
//! never noticed. While the proxy runs, this poller queries every provider
//! whose usage query is a coding plan, an official subscription or a
//! prepaid balance (`usageScript.templateType`) through the vendor sources
//! of `services::{coding_plan, subscription, balance}`:
//!
//! - quotas go to [`QuotaRegistry::report`]: a tier at 100 % demotes the
//!   provider until its reset;
//! - balances go to [`QuotaRegistry::record_balance`]: a balance under the
//!   app policy's `balanceThresholds` entry demotes or blocks the provider,
//!   and crossing below it emits one `low-balance` event.
//!
//! Each provider is polled at its own interval (`autoQueryInterval`
//! minutes, else a per-family default) and skipped while idle: not routed
//! to within [`IDLE_AFTER`] — unless it is currently demoted or below its
//! threshold, so it is restored once it recovers.

use crate::app_config::AppType;
use crate::provider::{Provider, UsageResult};
use crate::proxy::provider_router::ProviderRouter;
use crate::proxy::routing::quota::QuotaRegistry;
use crate::services::subscription::SubscriptionQuota;
use futures::future::BoxFuture;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// How often the poller looks for due providers.
pub const TICK: Duration = Duration::from_secs(30);
/// A provider not routed to for this long is idle and not polled.
pub const IDLE_AFTER: Duration = Duration::from_secs(30 * 60);
/// Default interval of coding-plan and subscription quotas.
pub const QUOTA_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Default interval of prepaid balances.
pub const BALANCE_INTERVAL: Duration = Duration::from_secs(10 * 60);

const TEMPLATE_TOKEN_PLAN: &str = "token_plan";
const TEMPLATE_SUBSCRIPTION: &str = "official_subscription";
const TEMPLATE_BALANCE: &str = "balance";

/// What a provider's usage query reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollKind {
    CodingPlan,
    Subscription,
    Balance,
}

impl PollKind {
    /// The kind of `provider`'s usage query, if it is one the poller runs.
    pub fn of(provider: &Provider) -> Option<Self> {
        let script = provider.meta.as_ref()?.usage_script.as_ref()?;
        match script.template_type.as_deref()? {
            TEMPLATE_TOKEN_PLAN => Some(Self::CodingPlan),
            TEMPLATE_SUBSCRIPTION if script.enabled => Some(Self::Subscription),
            TEMPLATE_BALANCE => Some(Self::Balance),
            _ => None,
        }
    }

    fn default_interval(self) -> Duration {
        match self {
            Self::CodingPlan | Self::Subscription => QUOTA_INTERVAL,
            Self::Balance => BALANCE_INTERVAL,
        }
    }
}

/// Polling interval of `provider`: its `autoQueryInterval` (minutes, at
/// least one), else the family default.
pub fn interval_of(provider: &Provider, kind: PollKind) -> Duration {
    provider
        .meta
        .as_ref()
        .and_then(|m| m.usage_script.as_ref())
        .and_then(|s| s.auto_query_interval)
        .filter(|m| *m > 0)
        .map(|m| Duration::from_secs(m.max(1) * 60))
        .unwrap_or_else(|| kind.default_interval())
}

/// A poll result.
pub enum Fetched {
    Quota(SubscriptionQuota),
    Balance(UsageResult),
}

/// Queries one provider's quota or balance; `None` on a transient failure.
pub trait QuotaFetcher: Send + Sync {
    fn fetch<'a>(
        &'a self,
        app: &'a AppType,
        provider: &'a Provider,
        kind: PollKind,
    ) -> BoxFuture<'a, Option<Fetched>>;
}

/// The vendor sources of `services::{coding_plan, subscription, balance}`.
pub struct LiveFetcher;

impl QuotaFetcher for LiveFetcher {
    fn fetch<'a>(
        &'a self,
        app: &'a AppType,
        provider: &'a Provider,
        kind: PollKind,
    ) -> BoxFuture<'a, Option<Fetched>> {
        Box::pin(async move {
            let script = provider.meta.as_ref()?.usage_script.as_ref();
            let result = match kind {
                PollKind::CodingPlan => {
                    let (base_url, api_key) = crate::services::coding_plan::resolve_credentials(
                        app,
                        Some(provider),
                        script,
                    );
                    crate::services::coding_plan::get_coding_plan_quota(
                        &base_url,
                        &api_key,
                        script.and_then(|s| s.access_key_id.as_deref()),
                        script.and_then(|s| s.secret_access_key.as_deref()),
                        script.and_then(|s| s.coding_plan_provider.as_deref()),
                        script.and_then(|s| s.team_organization_id.as_deref()),
                        script.and_then(|s| s.team_project_id.as_deref()),
                    )
                    .await
                    .map(Fetched::Quota)
                }
                PollKind::Subscription => {
                    crate::services::subscription::get_subscription_quota(app.as_str())
                        .await
                        .map(Fetched::Quota)
                }
                PollKind::Balance => {
                    let (base_url, api_key) = provider.resolve_usage_credentials(app);
                    crate::services::balance::get_balance(&base_url, &api_key)
                        .await
                        .map(Fetched::Balance)
                }
            };
            match result {
                Ok(fetched) => Some(fetched),
                Err(e) => {
                    log::debug!("[Quota] polling {} failed: {e}", provider.id);
                    None
                }
            }
        })
    }
}

/// When each provider was last routed to (epoch ms), by (app, provider).
fn last_used() -> &'static Mutex<HashMap<(String, String), i64>> {
    static USED: OnceLock<Mutex<HashMap<(String, String), i64>>> = OnceLock::new();
    USED.get_or_init(Default::default)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Notes that a request was routed to `provider` (from the routing
/// decision).
pub fn mark_used(app: &str, provider: &str) {
    let mut used = last_used().lock().unwrap_or_else(|e| e.into_inner());
    used.insert((app.to_string(), provider.to_string()), now_ms());
}

fn recently_used(app: &str, provider: &str, now: i64) -> bool {
    last_used()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(app.to_string(), provider.to_string()))
        .is_some_and(|at| now - at < IDLE_AFTER.as_millis() as i64)
}

/// Payload of the `low-balance` event.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LowBalanceAlert {
    pub app: String,
    pub provider_id: String,
    pub provider_name: String,
    pub remaining: f64,
    pub unit: Option<String>,
    pub threshold: f64,
    pub action: crate::proxy::routing::policy::BalanceAction,
}

/// Poll state: when each provider was last polled, and which ones are
/// below their balance threshold (for one alert per crossing).
#[derive(Default)]
pub struct QuotaPoller {
    polled: Mutex<HashMap<(String, String), i64>>,
    low: Mutex<HashSet<(String, String)>>,
}

impl QuotaPoller {
    /// Polls the providers that are due; returns how many were polled.
    pub async fn tick(
        &self,
        router: &ProviderRouter,
        fetcher: &dyn QuotaFetcher,
        quotas: &QuotaRegistry,
    ) -> usize {
        let Ok(snapshot) = router.snapshot().await else {
            return 0;
        };
        let now = now_ms();
        let mut due: Vec<(AppType, Provider, PollKind)> = Vec::new();
        for app in AppType::all() {
            let routing = snapshot.app(app.as_str());
            for provider in routing.providers.values() {
                let Some(kind) = PollKind::of(provider) else {
                    continue;
                };
                let key = (app.as_str().to_string(), provider.id.clone());
                let last = self
                    .polled
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&key)
                    .copied();
                if last.is_some_and(|at| now - at < interval_of(provider, kind).as_millis() as i64)
                {
                    continue;
                }
                let held_back = quotas.active(&key.0, &key.1).is_some()
                    || self
                        .low
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .contains(&key);
                if !recently_used(&key.0, &key.1, now) && !held_back {
                    continue;
                }
                due.push((app.clone(), provider.clone(), kind));
            }
        }
        let polled = due.len();
        for (app, provider, kind) in due {
            let key = (app.as_str().to_string(), provider.id.clone());
            self.polled
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key.clone(), now);
            match fetcher.fetch(&app, &provider, kind).await {
                Some(Fetched::Quota(q)) => quotas.report(&key.0, &key.1, &q),
                Some(Fetched::Balance(result))
                    if quotas.record_balance(&key.0, &key.1, &result).is_some() =>
                {
                    self.check_balance(&snapshot, &app, &provider, quotas)
                }
                Some(Fetched::Balance(_)) | None => {}
            }
        }
        polled
    }

    /// Emits a `low-balance` alert when `provider` just went below its
    /// threshold; refreshes the UI when it crossed either way.
    fn check_balance(
        &self,
        snapshot: &crate::proxy::routing::RoutingSnapshot,
        app: &AppType,
        provider: &Provider,
        quotas: &QuotaRegistry,
    ) {
        let key = (app.as_str().to_string(), provider.id.clone());
        let low = crate::proxy::provider_router::balance_low(snapshot, &key.0, provider, quotas);
        let mut flagged = self.low.lock().unwrap_or_else(|e| e.into_inner());
        match low {
            Some((reading, threshold)) if flagged.insert(key.clone()) => {
                log::warn!(
                    "[Quota] {}/{} balance {} below {}: {:?}",
                    key.0,
                    provider.name,
                    reading.remaining,
                    threshold.min_balance,
                    threshold.action
                );
                crate::ui_events::emit_low_balance(&LowBalanceAlert {
                    app: key.0.clone(),
                    provider_id: provider.id.clone(),
                    provider_name: provider.name.clone(),
                    remaining: reading.remaining,
                    unit: reading.unit,
                    threshold: threshold.min_balance,
                    action: threshold.action,
                });
                crate::ui_events::emit_provider_health_changed();
            }
            None if flagged.remove(&key) => crate::ui_events::emit_provider_health_changed(),
            _ => {}
        }
    }
}

/// Starts polling for the proxy's router; stops when the task is aborted
/// (proxy stop).
pub fn spawn(router: Arc<ProviderRouter>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let poller = QuotaPoller::default();
        let mut ticks = tokio::time::interval(TICK);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            poller
                .tick(&router, &LiveFetcher, router.quota_registry())
                .await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::provider::{ProviderMeta, UsageData, UsageScript};
    use crate::proxy::provider_router::RouteRequest;
    use crate::proxy::routing::decision::NoteAction;
    use crate::proxy::routing::policy::{
        AppPolicy, BalanceAction, BalanceThreshold, RoutingPolicy,
    };
    use crate::services::subscription::{CredentialStatus, QuotaTier};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn provider(id: &str, template: Option<&str>) -> Provider {
        let mut p = Provider::with_id(
            id.to_string(),
            id.to_uppercase(),
            json!({"env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:9", "ANTHROPIC_AUTH_TOKEN": "k"}}),
            None,
        );
        if let Some(template) = template {
            p.meta = Some(ProviderMeta {
                usage_script: Some(UsageScript {
                    enabled: true,
                    template_type: Some(template.to_string()),
                    ..serde_json::from_value(json!({"enabled": true, "language": "js", "code": ""}))
                        .unwrap()
                }),
                ..Default::default()
            });
        }
        p
    }

    /// Answers every poll with a fixed result and counts the polls.
    struct Fake {
        result: Box<dyn Fn() -> Fetched + Send + Sync>,
        polls: AtomicUsize,
    }

    impl QuotaFetcher for Fake {
        fn fetch<'a>(
            &'a self,
            _app: &'a AppType,
            _provider: &'a Provider,
            _kind: PollKind,
        ) -> BoxFuture<'a, Option<Fetched>> {
            self.polls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Some((self.result)()) })
        }
    }

    fn full_plan() -> Fetched {
        Fetched::Quota(SubscriptionQuota {
            tool: "claude".into(),
            credential_status: CredentialStatus::Valid,
            credential_message: None,
            success: true,
            tiers: vec![QuotaTier {
                name: "five_hour".into(),
                utilization: 100.0,
                resets_at: Some((chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339()),
                used_value_usd: None,
                max_value_usd: None,
            }],
            extra_usage: None,
            error: None,
            queried_at: None,
        })
    }

    fn balance(remaining: f64) -> Fetched {
        Fetched::Balance(UsageResult {
            success: true,
            data: Some(vec![UsageData {
                plan_name: None,
                extra: None,
                is_valid: Some(true),
                invalid_message: None,
                total: None,
                used: None,
                remaining: Some(remaining),
                unit: Some("USD".into()),
            }]),
            error: None,
        })
    }

    async fn router_with(providers: &[Provider], policy: AppPolicy) -> ProviderRouter {
        let db = Arc::new(Database::memory().unwrap());
        for (i, p) in providers.iter().enumerate() {
            let mut p = p.clone();
            p.sort_index = Some(i);
            db.save_provider("claude", &p).unwrap();
            db.add_to_failover_queue("claude", &p.id).unwrap();
        }
        db.set_current_provider("claude", &providers[0].id).unwrap();
        let mut routing = RoutingPolicy::default();
        routing.apps.insert("claude".into(), policy);
        routing.save(&db).unwrap();
        let mut cfg = db.get_proxy_config_for_app("claude").await.unwrap();
        cfg.auto_failover_enabled = true;
        db.update_proxy_config_for_app(cfg).await.unwrap();
        ProviderRouter::new(db)
    }

    async fn order(
        router: &ProviderRouter,
    ) -> (
        Vec<String>,
        crate::proxy::routing::decision::RoutingDecision,
    ) {
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        (
            selection.providers.iter().map(|p| p.id.clone()).collect(),
            selection.decision,
        )
    }

    /// CCS-1307 AC: with no window open, the poller notices a coding plan at
    /// 100 % on its first tick and the provider is demoted; an idle provider
    /// is not polled.
    #[tokio::test]
    async fn exhausted_plan_demotes_within_one_poll() {
        let plan = provider("poll-plan-a", Some(TEMPLATE_TOKEN_PLAN));
        let other = provider("poll-plan-b", None);
        let router = router_with(&[plan.clone(), other], AppPolicy::default())
            .await
            .with_quotas_for_test(Box::leak(Box::new(QuotaRegistry::default())));
        let fake = Fake {
            result: Box::new(full_plan),
            polls: AtomicUsize::new(0),
        };
        let poller = QuotaPoller::default();

        // Idle: never routed to, so not polled.
        assert_eq!(
            poller.tick(&router, &fake, router.quota_registry()).await,
            0
        );
        assert_eq!(order(&router).await.0[0], "poll-plan-a");

        mark_used("claude", "poll-plan-a");
        assert_eq!(
            poller.tick(&router, &fake, router.quota_registry()).await,
            1
        );
        let (ids, decision) = order(&router).await;
        assert_eq!(ids, vec!["poll-plan-b", "poll-plan-a"]);
        assert!(decision
            .notes
            .iter()
            .any(|n| n.provider_id == "poll-plan-a" && n.action == NoteAction::Demoted));
        // Not due again before its interval.
        assert_eq!(
            poller.tick(&router, &fake, router.quota_registry()).await,
            0
        );
        assert_eq!(fake.polls.load(Ordering::SeqCst), 1);
    }

    /// CCS-1307 AC: a balance under the threshold demotes the provider (or
    /// blocks it), alerts once, and restores it once the balance recovers.
    #[tokio::test]
    async fn low_balance_demotes_or_blocks() {
        let prepaid = provider("poll-bal-a", Some(TEMPLATE_BALANCE));
        let other = provider("poll-bal-b", None);
        let threshold = |action| AppPolicy {
            balance_thresholds: [(
                "poll-bal-a".to_string(),
                BalanceThreshold {
                    min_balance: 5.0,
                    action,
                },
            )]
            .into(),
            ..Default::default()
        };
        let router = router_with(
            &[prepaid.clone(), other.clone()],
            threshold(BalanceAction::Demote),
        )
        .await
        .with_quotas_for_test(Box::leak(Box::new(QuotaRegistry::default())));
        let remaining = Arc::new(std::sync::Mutex::new(1.0));
        let r = remaining.clone();
        let fake = Fake {
            result: Box::new(move || balance(*r.lock().unwrap())),
            polls: AtomicUsize::new(0),
        };
        let poller = QuotaPoller::default();
        mark_used("claude", "poll-bal-a");
        assert_eq!(
            poller.tick(&router, &fake, router.quota_registry()).await,
            1
        );
        let (ids, decision) = order(&router).await;
        assert_eq!(ids, vec!["poll-bal-b", "poll-bal-a"]);
        let note = decision
            .notes
            .iter()
            .find(|n| n.provider_id == "poll-bal-a")
            .unwrap();
        assert_eq!(note.action, NoteAction::Demoted);
        assert!(
            note.reason.contains("balance 1.00USD below 5.00USD"),
            "{}",
            note.reason
        );
        assert!(poller
            .low
            .lock()
            .unwrap()
            .contains(&("claude".to_string(), "poll-bal-a".to_string())));

        // Block: the provider is skipped.
        let mut policy = RoutingPolicy::load(&router_db(&router));
        policy
            .apps
            .insert("claude".into(), threshold(BalanceAction::Block));
        policy.save(&router_db(&router)).unwrap();
        let (ids, _) = order(&router).await;
        assert_eq!(ids, vec!["poll-bal-b"]);

        // Topped up: restored on the next poll, even though it was not used
        // meanwhile.
        *remaining.lock().unwrap() = 50.0;
        poller.polled.lock().unwrap().clear();
        last_used()
            .lock()
            .unwrap()
            .remove(&("claude".to_string(), "poll-bal-a".to_string()));
        assert_eq!(
            poller.tick(&router, &fake, router.quota_registry()).await,
            1
        );
        assert_eq!(order(&router).await.0, vec!["poll-bal-a", "poll-bal-b"]);
        assert!(poller.low.lock().unwrap().is_empty());
    }

    fn router_db(router: &ProviderRouter) -> Arc<Database> {
        router.database()
    }

    #[test]
    fn intervals_and_kinds() {
        let mut p = provider("k", Some(TEMPLATE_BALANCE));
        assert_eq!(PollKind::of(&p), Some(PollKind::Balance));
        assert_eq!(interval_of(&p, PollKind::Balance), BALANCE_INTERVAL);
        p.meta
            .as_mut()
            .unwrap()
            .usage_script
            .as_mut()
            .unwrap()
            .auto_query_interval = Some(2);
        assert_eq!(interval_of(&p, PollKind::Balance), Duration::from_secs(120));
        let mut s = provider("s", Some(TEMPLATE_SUBSCRIPTION));
        s.meta
            .as_mut()
            .unwrap()
            .usage_script
            .as_mut()
            .unwrap()
            .enabled = false;
        assert_eq!(PollKind::of(&s), None);
        assert_eq!(PollKind::of(&provider("n", None)), None);
    }
}
