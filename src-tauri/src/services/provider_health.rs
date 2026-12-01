//! Provider health dashboard (CCS-728): one providers × apps snapshot.
//!
//! The dashboard is one query: every provider of every app with its breaker
//! state and open reason (live, from the running proxy), its persisted health
//! record, and 24 h request statistics from `proxy_request_logs` (p50/p95
//! latency, time to first token, error rate, an hourly sparkline). The UI
//! fetches it with a single IPC call and refreshes it on the
//! `provider-health-changed` / `proxy-state-changed` events, so nothing polls
//! per row (`budget-alert` refreshes it too).
//!
//! Each row also carries the routing state of the provider, read through the
//! router's accessors: a rate-limit cooldown from a 429 / `retry-after`
//! (CCS-704), a quota demotion until the quota resets (CCS-714) and its
//! spend against its daily / monthly budget (CCS-701). App and global
//! budgets apply to every provider of their scope, so they are returned
//! once, in [`ProviderHealthDashboard::shared_budgets`]. While the proxy is
//! stopped there are no live cooldowns; quota demotions (process-wide) and
//! budget spend (seeded from the request log) are still shown.

use std::collections::HashMap;
use std::sync::Arc;

use serde::Serialize;

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::proxy::circuit_breaker::{CircuitBreakerStats, CircuitState, OpenReason};
use crate::proxy::routing::budget::{
    self, BudgetAction, BudgetLimits, BudgetScope, BudgetUsage, SpendCounters,
};
use crate::proxy::routing::cooldown::{CooldownKind, CooldownView};
use crate::proxy::routing::quota::QuotaExhaustion;
use crate::proxy::routing::{RoutingSnapshot, SnapshotStore};
use crate::proxy::types::ProviderHealth;
use crate::store::AppState;

/// Statistics window.
pub const WINDOW_SECS: i64 = 24 * 60 * 60;
/// Sparkline buckets over the window (one per hour).
pub const SPARKLINE_BUCKETS: usize = 24;

/// Breaker state as the dashboard shows it. `Unknown` means no live breaker:
/// the proxy is off or the provider has not served a request since it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DashboardBreakerState {
    Closed,
    HalfOpen,
    Open,
    Unknown,
}

impl From<CircuitState> for DashboardBreakerState {
    fn from(state: CircuitState) -> Self {
        match state {
            CircuitState::Closed => Self::Closed,
            CircuitState::HalfOpen => Self::HalfOpen,
            CircuitState::Open => Self::Open,
        }
    }
}

/// One sparkline bucket (oldest first).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SparkBucket {
    pub requests: u32,
    pub errors: u32,
    /// Median latency of the bucket's requests.
    pub p50_latency_ms: Option<u64>,
}

/// 24 h request statistics of one provider.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LatencySummary {
    pub requests: u32,
    pub errors: u32,
    /// `errors / requests`, `None` without requests.
    pub error_rate: Option<f64>,
    pub p50_latency_ms: Option<u64>,
    pub p95_latency_ms: Option<u64>,
    /// Median time to first token of streamed requests.
    pub ttft_p50_ms: Option<u64>,
    pub ttft_p95_ms: Option<u64>,
    pub sparkline: Vec<SparkBucket>,
}

/// One proxied request, as read from the request log.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RequestSample {
    /// Unix seconds.
    pub created_at: i64,
    pub latency_ms: u64,
    pub first_token_ms: Option<u64>,
    pub ok: bool,
}

/// One row of the table: a provider of one app.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProviderHealthRow {
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: String,
    pub is_current: bool,
    /// Upstream base URL, for the bulk endpoint speed test.
    pub base_url: Option<String>,
    pub state: DashboardBreakerState,
    pub open_reason: Option<OpenReason>,
    pub next_retry_in_secs: Option<u64>,
    /// Persisted health record (written on breaker transitions).
    pub is_healthy: bool,
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
    pub last_failure_at: Option<String>,
    pub stats: LatencySummary,
    /// Active rate-limit cooldown (skipped until it ends, CCS-704).
    pub cooldown: Option<CooldownView>,
    /// Active quota demotion (tried last until the reset, CCS-714).
    pub quota_demotion: Option<CooldownView>,
    /// The provider's own budget, when it has a daily or monthly limit.
    pub budget: Option<RowBudget>,
}

/// A provider's budget: spend vs. limit per configured period (CCS-701).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RowBudget {
    /// What the router does once a period is used up.
    pub action: BudgetAction,
    pub usage: Vec<BudgetUsage>,
}

/// Routing state of one app's providers, by provider id.
#[derive(Debug, Clone, Default)]
pub struct AppRoutingState {
    pub cooldowns: HashMap<String, CooldownView>,
    pub quotas: HashMap<String, CooldownView>,
    pub budgets: HashMap<String, RowBudget>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProviderHealthDashboard {
    pub proxy_running: bool,
    /// Unix seconds the snapshot was taken at.
    pub generated_at: i64,
    pub window_secs: i64,
    pub rows: Vec<ProviderHealthRow>,
    /// App and global budgets with a limit (they apply to every provider
    /// of their scope): app scopes in table order, global last.
    pub shared_budgets: Vec<BudgetUsage>,
}

/// Splits an app's active cooldowns (the router's list, which already folds
/// in subscription quotas) into rate-limit cooldowns and quota demotions,
/// and adds the process-wide quota demotions it does not list (a provider
/// that is both rate-limited and out of quota). Expired entries are dropped.
pub fn split_cooldowns(
    cooldowns: Vec<CooldownView>,
    quotas: Vec<QuotaExhaustion>,
    now_epoch_ms: i64,
) -> (HashMap<String, CooldownView>, HashMap<String, CooldownView>) {
    let mut rate_limited = HashMap::new();
    let mut demoted = HashMap::new();
    for view in cooldowns {
        if view.until_epoch_ms <= now_epoch_ms {
            continue;
        }
        let target = match view.kind {
            CooldownKind::RateLimited => &mut rate_limited,
            CooldownKind::QuotaExhausted => &mut demoted,
        };
        target.insert(view.provider_id.clone(), view);
    }
    for quota in quotas {
        if quota.until_epoch_ms <= now_epoch_ms || demoted.contains_key(&quota.provider_id) {
            continue;
        }
        let remaining_ms = (quota.until_epoch_ms - now_epoch_ms) as u64;
        demoted.insert(
            quota.provider_id.clone(),
            CooldownView {
                provider_id: quota.provider_id,
                kind: CooldownKind::QuotaExhausted,
                remaining_secs: remaining_ms.div_ceil(1000),
                until_epoch_ms: quota.until_epoch_ms,
                source: format!("subscription {}", quota.source),
            },
        );
    }
    (rate_limited, demoted)
}

/// Budgets of an app's providers that have a daily or monthly limit.
pub fn provider_budgets(
    app: &str,
    providers: &indexmap::IndexMap<String, crate::provider::Provider>,
    budget_of: impl Fn(&crate::provider::Provider) -> (BudgetLimits, BudgetAction),
    spend: &SpendCounters,
    today: chrono::NaiveDate,
) -> HashMap<String, RowBudget> {
    providers
        .iter()
        .filter_map(|(id, provider)| {
            let (limits, action) = budget_of(provider);
            let usage = spend.usage(
                &BudgetScope::Provider {
                    app: app.to_string(),
                    provider_id: id.clone(),
                },
                &limits,
                today,
            );
            (!usage.is_empty()).then(|| (id.clone(), RowBudget { action, usage }))
        })
        .collect()
}

/// Nearest-rank percentile of an ascending slice.
pub fn percentile(sorted: &[u64], p: f64) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    Some(sorted[rank.clamp(1, sorted.len()) - 1])
}

/// Aggregates the samples of one provider over `[now - WINDOW_SECS, now]`.
pub fn summarize(samples: &[RequestSample], now: i64) -> LatencySummary {
    let start = now - WINDOW_SECS;
    let bucket_secs = WINDOW_SECS / SPARKLINE_BUCKETS as i64;
    let mut latencies = Vec::new();
    let mut ttfts = Vec::new();
    let mut bucket_latencies: Vec<Vec<u64>> = vec![Vec::new(); SPARKLINE_BUCKETS];
    let mut sparkline = vec![SparkBucket::default(); SPARKLINE_BUCKETS];
    let mut errors = 0u32;

    for sample in samples {
        if sample.created_at < start || sample.created_at > now {
            continue;
        }
        let index =
            (((sample.created_at - start) / bucket_secs) as usize).min(SPARKLINE_BUCKETS - 1);
        let bucket = &mut sparkline[index];
        bucket.requests += 1;
        if sample.ok {
            latencies.push(sample.latency_ms);
            bucket_latencies[index].push(sample.latency_ms);
            if let Some(ttft) = sample.first_token_ms {
                ttfts.push(ttft);
            }
        } else {
            errors += 1;
            bucket.errors += 1;
        }
    }

    for (bucket, values) in sparkline.iter_mut().zip(bucket_latencies.iter_mut()) {
        values.sort_unstable();
        bucket.p50_latency_ms = percentile(values, 50.0);
    }
    latencies.sort_unstable();
    ttfts.sort_unstable();
    let requests: u32 = sparkline.iter().map(|b| b.requests).sum();

    LatencySummary {
        requests,
        errors,
        error_rate: (requests > 0).then(|| f64::from(errors) / f64::from(requests)),
        p50_latency_ms: percentile(&latencies, 50.0),
        p95_latency_ms: percentile(&latencies, 95.0),
        ttft_p50_ms: percentile(&ttfts, 50.0),
        ttft_p95_ms: percentile(&ttfts, 95.0),
        sparkline,
    }
}

/// Proxied requests since `since`, grouped by `(app_type, provider_id)`.
/// Imported session usage (`data_source` other than the proxy) has no
/// latency and is left out.
pub fn load_samples(
    db: &Database,
    since: i64,
) -> Result<HashMap<(String, String), Vec<RequestSample>>, AppError> {
    // CCS-1013: dashboard reads use the read pool, not the writer's connection.
    let conn = db.read_conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT app_type, provider_id, created_at, latency_ms, first_token_ms, status_code
             FROM proxy_request_logs
             WHERE created_at >= ?1 AND COALESCE(data_source, 'proxy') = 'proxy'",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([since], |row| {
            let status: i64 = row.get(5)?;
            Ok((
                (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
                RequestSample {
                    created_at: row.get(2)?,
                    latency_ms: row.get::<_, i64>(3)?.max(0) as u64,
                    first_token_ms: row.get::<_, Option<i64>>(4)?.map(|v| v.max(0) as u64),
                    ok: (200..400).contains(&status),
                },
            ))
        })
        .map_err(|e| AppError::Database(e.to_string()))?;
    let mut out: HashMap<(String, String), Vec<RequestSample>> = HashMap::new();
    for row in rows {
        let (key, sample) = row.map_err(|e| AppError::Database(e.to_string()))?;
        out.entry(key).or_default().push(sample);
    }
    Ok(out)
}

/// Every persisted health record, keyed by `(app_type, provider_id)`.
pub fn load_health_records(
    db: &Database,
) -> Result<HashMap<(String, String), ProviderHealth>, AppError> {
    let conn = db.read_conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT provider_id, app_type, is_healthy, consecutive_failures,
                    last_success_at, last_failure_at, last_error, updated_at
             FROM provider_health",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ProviderHealth {
                provider_id: row.get(0)?,
                app_type: row.get(1)?,
                is_healthy: row.get::<_, i64>(2)? != 0,
                consecutive_failures: row.get::<_, i64>(3)? as u32,
                last_success_at: row.get(4)?,
                last_failure_at: row.get(5)?,
                last_error: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })
        .map_err(|e| AppError::Database(e.to_string()))?;
    let mut out = HashMap::new();
    for row in rows {
        let health = row.map_err(|e| AppError::Database(e.to_string()))?;
        out.insert(
            (health.app_type.clone(), health.provider_id.clone()),
            health,
        );
    }
    Ok(out)
}

/// Builds the rows of one app from already-loaded data (pure; tested).
#[allow(clippy::too_many_arguments)]
pub fn build_app_rows(
    app: &AppType,
    providers: &indexmap::IndexMap<String, crate::provider::Provider>,
    current_id: Option<&str>,
    breakers: &HashMap<String, CircuitBreakerStats>,
    health: &HashMap<(String, String), ProviderHealth>,
    samples: &HashMap<(String, String), Vec<RequestSample>>,
    routing: &AppRoutingState,
    now: i64,
) -> Vec<ProviderHealthRow> {
    let app_str = app.as_str();
    let adapter = crate::proxy::providers::get_adapter(app);
    let mut sorted: Vec<_> = providers.iter().collect();
    sorted.sort_by_key(|(_, p)| p.sort_index.unwrap_or(usize::MAX));
    sorted
        .into_iter()
        .map(|(id, provider)| {
            let key = (app_str.to_string(), id.clone());
            let breaker = breakers.get(id);
            let record = health.get(&key);
            ProviderHealthRow {
                app_type: app_str.to_string(),
                provider_id: id.clone(),
                provider_name: provider.name.clone(),
                is_current: current_id == Some(id.as_str()),
                base_url: adapter
                    .extract_base_url(provider)
                    .ok()
                    .filter(|url| !url.trim().is_empty()),
                state: breaker
                    .map(|s| s.state.into())
                    .unwrap_or(DashboardBreakerState::Unknown),
                open_reason: breaker
                    .filter(|s| s.state == CircuitState::Open)
                    .and_then(|s| s.open_reason),
                next_retry_in_secs: breaker.and_then(|s| s.next_retry_in_secs),
                is_healthy: record.map(|h| h.is_healthy).unwrap_or(true),
                consecutive_failures: record.map(|h| h.consecutive_failures).unwrap_or(0),
                last_error: record.and_then(|h| h.last_error.clone()),
                last_failure_at: record.and_then(|h| h.last_failure_at.clone()),
                stats: summarize(samples.get(&key).map(Vec::as_slice).unwrap_or(&[]), now),
                cooldown: routing.cooldowns.get(id).cloned(),
                quota_demotion: routing.quotas.get(id).cloned(),
                budget: routing.budgets.get(id).cloned(),
            }
        })
        .collect()
}

/// The routing snapshot and spend counters: the running proxy's live ones,
/// or, while it is stopped, rebuilt from the database and the request log
/// (as `get_budget_status` does).
async fn routing_sources(
    state: &AppState,
    router: Option<&crate::proxy::provider_router::ProviderRouter>,
) -> Result<(Arc<RoutingSnapshot>, Arc<SpendCounters>), AppError> {
    if let Some(router) = router {
        return Ok((router.snapshot().await?, router.spend_counters().await));
    }
    let db = state.db.clone();
    let snapshot = SnapshotStore::new(db.clone()).load().await?;
    let today = budget::today();
    let (rows, batch) =
        tokio::task::spawn_blocking(move || crate::proxy::provider_router::seed_rows(&db, today))
            .await
            .map_err(|e| AppError::Message(e.to_string()))?;
    let spend = SpendCounters::default();
    spend.seed(&rows, today, batch);
    Ok((snapshot, Arc::new(spend)))
}

/// The whole dashboard in one call.
pub async fn build_dashboard(state: &AppState) -> Result<ProviderHealthDashboard, AppError> {
    let now = chrono::Utc::now().timestamp();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let today = budget::today();
    let proxy_running = state.proxy_service.is_running().await;
    let health = load_health_records(&state.db)?;
    let samples = load_samples(&state.db, now - WINDOW_SECS)?;
    let router = state.proxy_service.provider_router().await;
    let (snapshot, spend) = routing_sources(state, router.as_deref()).await?;
    let quota_registry = crate::proxy::routing::quota::global();

    let mut rows = Vec::new();
    let mut shared_budgets = Vec::new();
    for app in AppType::all() {
        let providers = state.db.get_all_providers(app.as_str())?;
        if providers.is_empty() {
            continue;
        }
        let app_str = app.as_str();
        let current = crate::settings::get_effective_current_provider(&state.db, &app)?;
        let breakers: HashMap<String, CircuitBreakerStats> = state
            .proxy_service
            .list_circuit_breaker_stats(app_str)
            .await
            .into_iter()
            .collect();
        let (cooldowns, quotas) = split_cooldowns(
            router
                .as_ref()
                .map(|r| r.list_cooldowns(app_str))
                .unwrap_or_default(),
            quota_registry.list(app_str),
            now_ms,
        );
        let routing = AppRoutingState {
            cooldowns,
            quotas,
            budgets: provider_budgets(
                app_str,
                &providers,
                |p| crate::proxy::provider_router::provider_budget(&snapshot, app_str, p),
                &spend,
                today,
            ),
        };
        shared_budgets.extend(spend.usage(
            &BudgetScope::App {
                app: app_str.to_string(),
            },
            &snapshot.policy.app(app_str).budget,
            today,
        ));
        rows.extend(build_app_rows(
            &app,
            &providers,
            current.as_deref(),
            &breakers,
            &health,
            &samples,
            &routing,
            now,
        ));
    }
    shared_budgets.extend(spend.usage(&BudgetScope::Global, &snapshot.policy.global_budget, today));

    Ok(ProviderHealthDashboard {
        proxy_running,
        generated_at: now,
        window_secs: WINDOW_SECS,
        rows,
        shared_budgets,
    })
}

#[cfg(test)]
mod tests;
