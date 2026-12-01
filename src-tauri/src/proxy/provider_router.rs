//! 供应商路由器模块
//!
//! 负责选择和管理代理目标供应商，实现智能故障转移

use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::circuit_breaker::{AllowResult, CircuitBreaker, CircuitBreakerConfig};
use crate::proxy::kinds::BreakerKey;
use crate::proxy::routing::budget::{
    self, BudgetAction, BudgetLimits, BudgetScope, BudgetUsage, SpendCounters,
};
use crate::proxy::routing::cooldown::{self, CooldownKind, CooldownRegistry, CooldownView};
use crate::proxy::routing::decision::{NoteAction, RoutingDecision};
use crate::proxy::routing::limits::LimitRegistry;
use crate::proxy::routing::policy::BalanceAction;
use crate::proxy::routing::strategy::{
    self, CacheHitTracker, LatencyTracker, RoundRobin, Strategy,
};
use crate::proxy::routing::{RoutingSnapshot, SnapshotStore};
use crate::proxy::usage::writer::{DbWriter, HealthWrite, OnWritten};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// A provider that keeps succeeding has its `provider_health` row refreshed
/// at most this often (CCS-514); transitions are written immediately.
const HEALTHY_REFRESH_INTERVAL: Duration = Duration::from_secs(300);

/// Last health state written to the database for one breaker key.
#[derive(Clone, Copy)]
struct WrittenHealth {
    healthy_streak: bool,
    written_at: Instant,
}

/// 供应商路由器
pub struct ProviderRouter {
    /// 数据库连接（构建快照、写入线程与预算计数播种用）
    db: Arc<Database>,
    /// 熔断器管理器（按 app + provider 区分）
    circuit_breakers: Arc<RwLock<HashMap<BreakerKey, Arc<CircuitBreaker>>>>,
    /// Last health write per breaker key; successes after a success are not
    /// written again until [`HEALTHY_REFRESH_INTERVAL`] (CCS-514).
    written_health: std::sync::Mutex<HashMap<BreakerKey, WrittenHealth>>,
    /// Number of `provider_health` writes issued (observability / tests).
    health_writes: AtomicU64,
    /// Routing snapshot: providers, queues, configs (CCS-512).
    snapshots: SnapshotStore,
    /// Batched writer for usage and health rows (CCS-512).
    writer: DbWriter,
    /// Rate-limit cooldowns and exhausted quotas (CCS-704, CCS-714).
    cooldowns: CooldownRegistry,
    /// Live spend counters for budgets (CCS-701).
    spend: Arc<SpendCounters>,
    /// Counters seeded from the request log (once per router).
    spend_seeded: tokio::sync::OnceCell<()>,
    /// Weighted round robin state (CCS-703).
    round_robin: RoundRobin,
    /// Latency EWMAs per provider for `least_latency` (CCS-703, CCS-1008).
    latency: Arc<LatencyTracker>,
    /// Observed prompt-cache hit ratio per provider for `least_cost`
    /// (CCS-1213).
    cache_hits: Arc<CacheHitTracker>,
    /// Exhausted subscription / coding-plan quotas (CCS-714).
    quotas: &'static crate::proxy::routing::quota::QuotaRegistry,
    /// Last upstream rate-limit headers per provider (CCS-714).
    rate_limit_headers: std::sync::Mutex<HashMap<BreakerKey, RateLimitSnapshot>>,
    /// Per-provider concurrency and RPM / TPM state (CCS-705).
    limits: Arc<LimitRegistry>,
}

/// Rate-limit headers last seen on a provider's response (CCS-507/714).
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RateLimitSnapshot {
    pub provider_id: String,
    pub observed_at: i64,
    pub headers: Vec<(String, String)>,
}

fn is_rate_limit_header(name: &str) -> bool {
    name.starts_with("anthropic-ratelimit-")
        || name.starts_with("x-ratelimit-")
        || name == "retry-after"
        || name == "retry-after-ms"
}

/// Limits and action of one provider's budget: the routing policy's entry,
/// else `limitDailyUsd` / `limitMonthlyUsd` from the provider meta.
pub fn provider_budget(
    snapshot: &RoutingSnapshot,
    app: &str,
    provider: &Provider,
) -> (BudgetLimits, BudgetAction) {
    let policy = snapshot.policy.app(app);
    let configured = policy.provider_budgets.get(&provider.id);
    let action = configured.map(|b| b.action).unwrap_or_default();
    let limits = match configured {
        Some(b) if !b.limits.is_empty() => b.limits.clone(),
        _ => {
            let meta = provider.meta.as_ref();
            let to_f64 = |d: Option<rust_decimal::Decimal>| {
                d.and_then(|d| rust_decimal::prelude::ToPrimitive::to_f64(&d))
            };
            BudgetLimits::new(
                to_f64(meta.and_then(|m| m.daily_limit_usd())),
                to_f64(meta.and_then(|m| m.monthly_limit_usd())),
            )
        }
    };
    (limits, action)
}

/// The balance reading of `provider` and its threshold, when the reading is
/// under the threshold of `app`'s policy (CCS-1307).
pub(crate) fn balance_low(
    snapshot: &RoutingSnapshot,
    app: &str,
    provider: &Provider,
    quotas: &crate::proxy::routing::quota::QuotaRegistry,
) -> Option<(
    crate::proxy::routing::quota::BalanceReading,
    crate::proxy::routing::policy::BalanceThreshold,
)> {
    let policy = snapshot.policy.app(app);
    let threshold = policy.balance_thresholds.get(&provider.id)?;
    let reading = quotas.balance(app, &provider.id)?;
    (reading.remaining < threshold.min_balance).then(|| (reading, threshold.clone()))
}

/// Whether any budget applies to a request of `app` over `candidates`.
fn has_budget(snapshot: &RoutingSnapshot, app: &str, candidates: &[Provider]) -> bool {
    !snapshot.policy.global_budget.is_empty()
        || !snapshot.policy.app(app).budget.is_empty()
        || candidates
            .iter()
            .any(|p| !provider_budget(snapshot, app, p).0.is_empty())
}

/// Estimated USD cost of `request` on `provider` (its mapped model, or the
/// model a rule forces), priced like usage (CCS-1213); 0 when unknown.
fn estimate_cost(
    snapshot: &RoutingSnapshot,
    app: &str,
    provider: &Provider,
    request: &RouteRequest,
    forced_model: Option<&str>,
) -> f64 {
    let model = match forced_model {
        Some(model) => model.to_string(),
        None => crate::proxy::model_mapper::ModelMapping::from_provider(provider)
            .map_model(&request.model),
    };
    let Some(pricing) = snapshot.prices.resolve(&model) else {
        return 0.0;
    };
    let (multiplier, _) = snapshot.app(app).pricing_for(&provider.id);
    crate::proxy::usage::calculator::expected_request_cost(
        pricing,
        request.context_tokens,
        request.output_tokens,
        0.0,
        multiplier,
    )
}

/// The 429 of an exhausted budget (CCS-1011): `retry-after` is the time
/// until its period resets and `x-cc-switch-budget` names it.
fn budget_unavailable(app: &str, usage: &BudgetUsage, decision: &RoutingDecision) -> SelectError {
    let reason = format!(
        "{} {} exhausted",
        usage.scope.label(),
        describe_usage(usage)
    );
    log::warn!("[{app}] [Budget] {reason}: request blocked");
    SelectError::Unavailable {
        status: 429,
        message: format!("Spend budget exhausted: {reason}"),
        retry_after_secs: Some(budget::secs_until_reset(usage.period, chrono::Local::now())),
        budget_scope: Some(usage.scope.label()),
        decision: Box::new(decision.clone()),
    }
}

fn describe_usage(usage: &BudgetUsage) -> String {
    let period = match usage.period {
        budget::BudgetPeriod::Daily => "daily",
        budget::BudgetPeriod::Monthly => "monthly",
    };
    format!(
        "{period} budget ${:.2}/${:.2} ({:.0}%)",
        usage.spent_usd, usage.limit_usd, usage.percent
    )
}

/// What the router knows about a request when it picks providers.
#[derive(Debug, Clone, Default)]
pub struct RouteRequest {
    /// Model the client asked for.
    pub model: String,
    /// Client-provided session id (sticky sessions); empty when the proxy
    /// generated one.
    pub session_id: String,
    /// Request features for routing rules (CCS-702).
    pub has_images: bool,
    pub has_tools: bool,
    pub context_tokens: u64,
    /// Completion tokens the request may produce (its `max_tokens`, else a
    /// default), for cost estimates (CCS-1213).
    pub output_tokens: u64,
    /// Whether the client asked for a streaming answer (`least_latency`
    /// keeps separate samples, CCS-1008).
    pub streaming: bool,
    /// Evaluation time for rule time windows (local); `None` = now.
    pub now: Option<chrono::NaiveDateTime>,
    /// Routing preview: do not advance round-robin state.
    pub dry_run: bool,
}

impl RouteRequest {
    /// Routing inputs of a request body (model, images, tools, size).
    pub fn from_body(model: &str, session_id: &str, body: &serde_json::Value) -> Self {
        let f = crate::proxy::routing::rules::features_of(model, body);
        Self {
            model: model.to_string(),
            session_id: session_id.to_string(),
            has_images: f.has_images,
            has_tools: f.has_tools,
            context_tokens: f.context_tokens,
            output_tokens: crate::proxy::routing::rules::output_token_estimate(body),
            streaming: body
                .get("stream")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            now: None,
            dry_run: false,
        }
    }
}

/// Providers to try, in order, and why.
#[derive(Debug, Clone)]
pub struct Selection {
    pub providers: Vec<Provider>,
    pub decision: RoutingDecision,
    /// Model an alias rewrote the request model to (sent through provider
    /// model mapping like a client model).
    pub alias_model: Option<String>,
    /// Outbound model a rule forces (after provider model mapping).
    pub model_override: Option<String>,
    /// Upstream API format a rule forces (Claude-app providers).
    pub api_format: Option<crate::proxy::kinds::ApiFormat>,
    /// Limit-queue priority a rule sets (CCS-1314).
    pub priority: crate::proxy::routing::limits::RequestPriority,
    /// Estimated cost of the request on the first provider (USD; 0 when
    /// its model has no price), for admission (CCS-1007).
    pub estimated_cost_usd: f64,
    /// The estimate reserved against the router budgets (CCS-1007); held
    /// until the request's usage was added, released on drop.
    pub reservation: Option<Arc<budget::Reservation>>,
}

/// Why no provider could be selected.
#[derive(Debug)]
pub enum SelectError {
    NoProviders,
    AllCircuitOpen,
    /// Every candidate is excluded by policy (cooldown, budget …); the
    /// request is answered locally with `status`.
    Unavailable {
        status: u16,
        message: String,
        retry_after_secs: Option<u64>,
        /// The exhausted budget (`x-cc-switch-budget`, CCS-1011).
        budget_scope: Option<String>,
        decision: Box<RoutingDecision>,
    },
    Internal(AppError),
}

impl From<SelectError> for AppError {
    fn from(e: SelectError) -> Self {
        match e {
            SelectError::NoProviders => AppError::NoProvidersConfigured,
            SelectError::AllCircuitOpen => AppError::AllProvidersCircuitOpen,
            SelectError::Unavailable { message, .. } => AppError::Message(message),
            SelectError::Internal(e) => e,
        }
    }
}

fn provider_label(provider: &Provider) -> String {
    if provider.name.is_empty() {
        provider.id.clone()
    } else {
        provider.name.clone()
    }
}

/// Drops candidates whose outbound model lacks a capability the request
/// needs (CCS-713); keeps them all, with a note, when none would remain.
fn filter_by_capability(
    candidates: Vec<Provider>,
    routing: &crate::proxy::routing::snapshot::AppRouting,
    client_model: &str,
    forced_model: Option<&str>,
    needs: &crate::proxy::routing::capability::Requirements,
    decision: &mut RoutingDecision,
) -> Vec<Provider> {
    if needs.is_trivial() {
        return candidates;
    }
    let verdicts: Vec<Option<String>> = candidates
        .iter()
        .map(|p| {
            crate::proxy::routing::capability::check_with(
                p,
                client_model,
                forced_model,
                needs,
                routing.declares_capabilities(&p.id),
            )
        })
        .collect();
    if verdicts.iter().all(Option::is_none) {
        return candidates;
    }
    if verdicts.iter().all(Option::is_some) {
        decision.note(
            "*",
            "capabilities",
            NoteAction::Noted,
            "no candidate has every required capability; trying them anyway",
        );
        return candidates;
    }
    candidates
        .into_iter()
        .zip(verdicts)
        .filter_map(|(provider, verdict)| match verdict {
            Some(reason) => {
                decision.note(
                    &provider.id,
                    &provider_label(&provider),
                    NoteAction::Skipped,
                    reason,
                );
                None
            }
            None => Some(provider),
        })
        .collect()
}

impl ProviderRouter {
    /// 创建新的供应商路由器
    pub fn new(db: Arc<Database>) -> Self {
        // CCS-1316: capabilities learned in earlier sessions.
        crate::model_capabilities::load_learned(&db);
        Self {
            snapshots: SnapshotStore::new(db.clone()),
            writer: DbWriter::spawn(db.clone()),
            cooldowns: CooldownRegistry::default(),
            spend: Arc::new(SpendCounters::default()),
            spend_seeded: tokio::sync::OnceCell::new(),
            round_robin: RoundRobin::default(),
            latency: Arc::new(LatencyTracker::default()),
            cache_hits: Arc::new(CacheHitTracker::default()),
            quotas: crate::proxy::routing::quota::global(),
            rate_limit_headers: Default::default(),
            limits: Arc::new(LimitRegistry::default()),
            db,
            circuit_breakers: Arc::new(RwLock::new(HashMap::new())),
            written_health: std::sync::Mutex::new(HashMap::new()),
            health_writes: AtomicU64::new(0),
        }
    }

    /// The current routing snapshot (CCS-512): no database call while warm.
    pub async fn snapshot(&self) -> Result<Arc<RoutingSnapshot>, AppError> {
        self.snapshots.load().await
    }

    /// The snapshot store, for fault injection in tests (CCS-1006).
    #[cfg(test)]
    pub(crate) fn snapshot_store(&self) -> &SnapshotStore {
        &self.snapshots
    }

    /// The batched database writer (CCS-512).
    pub(crate) fn writer(&self) -> &DbWriter {
        &self.writer
    }

    /// Exhausted quotas and prepaid balances (CCS-714, CCS-1307).
    pub(crate) fn quota_registry(&self) -> &'static crate::proxy::routing::quota::QuotaRegistry {
        self.quotas
    }

    /// The router with its own quota registry (tests).
    #[cfg(test)]
    pub(crate) fn with_quotas_for_test(
        mut self,
        quotas: &'static crate::proxy::routing::quota::QuotaRegistry,
    ) -> Self {
        self.quotas = quotas;
        self
    }

    /// The router's database (tests).
    #[cfg(test)]
    pub(crate) fn database(&self) -> Arc<Database> {
        self.db.clone()
    }

    /// Concurrency and RPM / TPM limit state (CCS-705).
    pub fn limits(&self) -> &Arc<LimitRegistry> {
        &self.limits
    }

    /// Hook run by the writer after a usage row is stored: feeds the spend
    /// counters and emits budget alerts at 80 % / 100 % (CCS-701).
    pub(crate) fn on_usage_written(&self, snapshot: Arc<RoutingSnapshot>) -> Option<OnWritten> {
        let spend = self.spend.clone();
        let latency = self.latency.clone();
        let cache_hits = self.cache_hits.clone();
        let limits = self.limits.clone();
        // The request's trace id ties the reported usage to the TPM charge
        // estimated when its attempt started (CCS-705).
        let trace_id = crate::proxy::trace::current();
        Some(Box::new(move |log| {
            if let Some(trace_id) = &trace_id {
                let u = &log.usage;
                let actual = u64::from(u.input_tokens)
                    + u64::from(u.output_tokens)
                    + u64::from(u.cache_read_tokens)
                    + u64::from(u.cache_creation_tokens);
                if actual > 0 {
                    limits.correct(
                        &BreakerKey::new(&log.app_type, &log.provider_id),
                        trace_id,
                        actual,
                    );
                    // CCS-1308: the inbound key's TPM was charged with the
                    // body size / 4 at ingress; replace it too.
                    if let Some(key_id) = &log.inbound_key_id {
                        limits.correct(
                            &crate::proxy::routing::limits::inbound_key_slot(key_id),
                            trace_id,
                            actual,
                        );
                    }
                }
            }
            // CCS-703 / CCS-1008: TTFT of streaming answers and the total
            // latency of non-streaming ones feed separate `least_latency`
            // samples.
            if (200..300).contains(&log.status_code) {
                let ms = if log.is_streaming {
                    log.first_token_ms.unwrap_or(log.latency_ms)
                } else {
                    log.latency_ms
                };
                latency.record(&log.app_type, &log.provider_id, log.is_streaming, ms);
                // CCS-1213: the provider's prompt-cache hit ratio.
                let u = &log.usage;
                let fresh =
                    crate::proxy::usage::calculator::InputTokenSemantics::for_app(&log.app_type)
                        .billable_input(u);
                let cached = u64::from(u.cache_read_tokens);
                let prompt = u64::from(fresh) + cached + u64::from(u.cache_creation_tokens);
                cache_hits.record(&log.app_type, &log.provider_id, cached, prompt);
            }
            let Some(cost) = log
                .cost
                .as_ref()
                .and_then(|c| rust_decimal::prelude::ToPrimitive::to_f64(&c.total_cost))
            else {
                return;
            };
            let today = budget::today();
            spend.add(&log.app_type, &log.provider_id, cost, today);
            let routing = snapshot.app(&log.app_type);
            let mut usages = Vec::new();
            if let Some(provider) = routing.providers.get(&log.provider_id) {
                let (limits, _) = provider_budget(&snapshot, &log.app_type, provider);
                usages.extend(spend.usage(
                    &BudgetScope::Provider {
                        app: log.app_type.clone(),
                        provider_id: log.provider_id.clone(),
                    },
                    &limits,
                    today,
                ));
            }
            usages.extend(spend.usage(
                &BudgetScope::App {
                    app: log.app_type.clone(),
                },
                &snapshot.policy.app(&log.app_type).budget,
                today,
            ));
            usages.extend(spend.usage(&BudgetScope::Global, &snapshot.policy.global_budget, today));
            for alert in spend.take_alerts(&usages, today) {
                log::warn!(
                    "[Budget] {} reached {}% of its {}",
                    alert.usage.scope.label(),
                    alert.threshold,
                    describe_usage(&alert.usage)
                );
                crate::ui_events::emit_budget_alert(&alert);
            }
        }))
    }

    /// The live spend counters, seeded from the request log on first use
    /// (so they survive restarts, CCS-701).
    pub async fn spend_counters(&self) -> Arc<SpendCounters> {
        self.spend_seeded
            .get_or_init(|| async {
                let db = self.db.clone();
                let today = budget::today();
                match tokio::task::spawn_blocking(move || seed_rows(&db, today)).await {
                    Ok((rows, batch)) => self.spend.seed(&rows, today, batch),
                    Err(e) => log::warn!("[Budget] 读取历史花费失败: {e}"),
                }
            })
            .await;
        self.spend.clone()
    }

    /// The database behind this router.
    #[allow(dead_code)]
    pub(crate) fn db(&self) -> &Arc<Database> {
        &self.db
    }

    /// Number of `provider_health` writes issued since start.
    #[cfg(test)]
    pub fn health_write_count(&self) -> u64 {
        self.health_writes.load(Ordering::Relaxed)
    }

    /// Whether a result must be written to `provider_health`: every failure
    /// (the failure count changes) and the first success after a failure;
    /// a success streak only refreshes its row every [`HEALTHY_REFRESH_INTERVAL`].
    fn health_write_needed(&self, key: &BreakerKey, success: bool) -> bool {
        let mut written = self
            .written_health
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if success {
            if let Some(last) = written.get(key) {
                if last.healthy_streak
                    && now.duration_since(last.written_at) < HEALTHY_REFRESH_INTERVAL
                {
                    return false;
                }
            }
        }
        written.insert(
            key.clone(),
            WrittenHealth {
                healthy_streak: success,
                written_at: now,
            },
        );
        true
    }

    /// 选择可用的供应商（支持故障转移）
    ///
    /// 返回按优先级排序的可用供应商列表：
    /// - 故障转移关闭时：仅返回当前供应商
    /// - 故障转移开启时：仅使用故障转移队列，按队列顺序依次尝试（P1 → P2 → ...）
    pub async fn select_providers(&self, app_type: &str) -> Result<Vec<Provider>, AppError> {
        self.select(app_type, &RouteRequest::default())
            .await
            .map(|s| s.providers)
            .map_err(AppError::from)
    }

    /// Picks the providers to try for one request and records why (CCS-704
    /// and the later routing policies): base candidates (failover queue or
    /// current provider) → circuit breakers → cooldowns.
    pub async fn select(
        &self,
        app_type: &str,
        request: &RouteRequest,
    ) -> Result<Selection, SelectError> {
        // CCS-512: everything comes from the routing snapshot.
        let snapshot = self.snapshot().await.map_err(SelectError::Internal)?;
        let routing = snapshot.app(app_type);
        let auto_failover_enabled = routing.config.auto_failover_enabled;
        let mut decision = RoutingDecision::new(app_type);
        let app_policy = snapshot.policy.app(app_type);

        // 0. Aliases and routing rules (CCS-702).
        let mut effective = request.clone();
        let alias_model = crate::proxy::routing::rules::resolve_alias(
            &app_policy.aliases,
            &request.model,
        )
        .map(|alias| {
            decision.model_rewrite = Some(format!("alias {} → {}", request.model, alias.model));
            alias.model.clone()
        });
        if let Some(model) = &alias_model {
            effective.model = model.clone();
        }
        let features = crate::proxy::routing::rules::RequestFeatures {
            model: effective.model.clone(),
            has_images: request.has_images,
            has_tools: request.has_tools,
            context_tokens: request.context_tokens,
        };
        let now = request
            .now
            .unwrap_or_else(|| chrono::Local::now().naive_local());
        let matched = crate::proxy::routing::rules::first_match_with(
            &app_policy.rules,
            &features,
            &now,
            &snapshot.rule_patterns,
        );
        let mut model_override = None;
        let mut api_format = None;
        let mut priority = crate::proxy::routing::limits::RequestPriority::Normal;
        let mut rule_providers: Option<Vec<Provider>> = None;
        let mut strategy_choice = (app_policy.strategy, "app".to_string());
        if let Some((index, rule)) = matched {
            let mut effects = Vec::new();
            if !rule.providers.is_empty() {
                let mut listed = Vec::new();
                for id in &rule.providers {
                    match routing.providers.get(id) {
                        Some(p) => listed.push(p.clone()),
                        None => effects.push(format!("unknown provider {id} ignored")),
                    }
                }
                effects.push(format!(
                    "providers {}",
                    listed
                        .iter()
                        .map(provider_label)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                rule_providers = Some(listed);
            }
            if let Some(model) = rule
                .model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
            {
                effects.push(format!("model {model}"));
                model_override = Some(model.to_string());
                effective.model = model.to_string();
            }
            if let Some(format) = rule.api_format {
                effects.push(format!("api format {format}"));
                api_format = Some(format);
            }
            if let Some(strategy) = rule.strategy {
                strategy_choice = (strategy, format!("rule{index}"));
            }
            if let Some(p) = rule.priority {
                if p != priority {
                    effects.push(format!(
                        "{} priority",
                        serde_json::json!(p).as_str().unwrap_or("")
                    ));
                }
                priority = p;
            }
            let label = crate::proxy::routing::rules::rule_label(index, rule);
            decision.rule = Some(if effects.is_empty() {
                label
            } else {
                format!("{label} ({})", effects.join("; "))
            });
        }
        let use_breakers = auto_failover_enabled || rule_providers.is_some();
        let rule_routed = rule_providers.is_some();

        // 1. Base candidates.
        let base: Vec<Provider> = if let Some(listed) = rule_providers {
            listed
        } else if auto_failover_enabled {
            // 故障转移开启：仅按队列顺序依次尝试（P1 → P2 → ...）
            routing
                .queue
                .iter()
                .filter_map(|id| routing.providers.get(id).cloned())
                .collect()
        } else {
            // 故障转移关闭：仅使用当前供应商，跳过熔断器检查
            routing
                .current_provider_id(app_type)
                .and_then(|id| routing.providers.get(&id).cloned())
                .into_iter()
                .collect()
        };
        if base.is_empty() {
            log::warn!("[{app_type}] [FO-005] 未配置供应商");
            return Err(SelectError::NoProviders);
        }

        // 2. Circuit breakers (failover mode and rule provider sets).
        let mut candidates = Vec::with_capacity(base.len());
        if use_breakers {
            for provider in base {
                let breaker = self
                    .get_or_create_circuit_breaker(BreakerKey::new(app_type, &provider.id))
                    .await;
                if breaker.is_available().await {
                    candidates.push(provider);
                } else {
                    decision.note(
                        &provider.id,
                        &provider_label(&provider),
                        NoteAction::Skipped,
                        "circuit breaker open",
                    );
                }
            }
            if candidates.is_empty() {
                log::warn!("[{app_type}] [FO-004] 所有供应商均已熔断");
                return Err(SelectError::AllCircuitOpen);
            }
        } else {
            candidates = base;
        }

        // 2b. Model capabilities (CCS-713): skip providers whose outbound
        //     model cannot serve the request.
        let needs = crate::proxy::routing::capability::Requirements {
            images: request.has_images,
            tools: request.has_tools,
            context_tokens: request.context_tokens,
        };
        let candidates = filter_by_capability(
            candidates,
            &routing,
            &effective.model,
            model_override.as_deref(),
            &needs,
            &mut decision,
        );

        // 3. Load-balancing strategy (CCS-703); failover walks this order.
        let mut candidates = self.order_by_strategy(
            app_type,
            &snapshot,
            strategy_choice.0,
            &strategy_choice.1,
            candidates,
            &effective,
            &mut decision,
        );

        // 3a. Live A/B split (CCS-712): a share of the traffic goes to a
        //     candidate first; the usual order stays behind it. Not for
        //     rule-routed requests or previews.
        if !rule_routed && !request.dry_run && !app_policy.split.is_empty() {
            if let Some(share) = crate::proxy::routing::shadow::pick(
                &app_policy.split,
                crate::proxy::routing::shadow::roll(),
            ) {
                if let Some(provider) = routing.providers.get(&share.provider_id) {
                    let listed = candidates.iter().position(|p| p.id == provider.id);
                    let eligible = listed.is_some()
                        || (crate::proxy::routing::capability::check_with(
                            provider,
                            &effective.model,
                            model_override.as_deref(),
                            &needs,
                            routing.declares_capabilities(&provider.id),
                        )
                        .is_none()
                            && (!use_breakers
                                || self
                                    .get_or_create_circuit_breaker(BreakerKey::new(
                                        app_type,
                                        &provider.id,
                                    ))
                                    .await
                                    .is_available()
                                    .await));
                    if eligible {
                        let chosen = match listed {
                            Some(i) => candidates.remove(i),
                            None => provider.clone(),
                        };
                        decision.note(
                            &chosen.id,
                            &provider_label(&chosen),
                            NoteAction::Noted,
                            format!("live split {}% of traffic", share.percent),
                        );
                        candidates.insert(0, chosen);
                    }
                }
            }
        }

        // 3b. Cooldowns (CCS-704): rate-limited providers are skipped until
        //    their reset, exhausted quotas are tried last (CCS-714).
        let mut ready = Vec::with_capacity(candidates.len());
        let mut demoted = Vec::new();
        let mut shortest_wait: Option<u64> = None;
        for provider in candidates {
            let key = BreakerKey::new(app_type, &provider.id);
            match self.cooldowns.get(&key) {
                Some(view) if view.kind == CooldownKind::RateLimited => {
                    shortest_wait = Some(
                        shortest_wait.map_or(view.remaining_secs, |w| w.min(view.remaining_secs)),
                    );
                    decision.note(
                        &provider.id,
                        &provider_label(&provider),
                        NoteAction::Skipped,
                        format!("cooldown {}s ({})", view.remaining_secs, view.source),
                    );
                }
                Some(view) => {
                    decision.note(
                        &provider.id,
                        &provider_label(&provider),
                        NoteAction::Demoted,
                        format!(
                            "quota exhausted for {}s ({})",
                            view.remaining_secs, view.source
                        ),
                    );
                    demoted.push(provider);
                }
                None => match self.quotas.active(app_type, &provider.id) {
                    // CCS-714: subscription / coding plan used up → tried last
                    // until its reset, restored after.
                    Some(exhausted) => {
                        let secs = ((exhausted.until_epoch_ms
                            - chrono::Utc::now().timestamp_millis())
                            / 1000)
                            .max(0);
                        decision.note(
                            &provider.id,
                            &provider_label(&provider),
                            NoteAction::Demoted,
                            format!(
                                "subscription quota exhausted for {secs}s ({})",
                                exhausted.source
                            ),
                        );
                        demoted.push(provider);
                    }
                    // CCS-1307: a prepaid balance under its threshold.
                    None => match balance_low(&snapshot, app_type, &provider, self.quotas) {
                        Some((reading, threshold)) => {
                            let unit = reading.unit.as_deref().unwrap_or("");
                            let reason = format!(
                                "balance {:.2}{unit} below {:.2}{unit}",
                                reading.remaining, threshold.min_balance
                            );
                            let label = provider_label(&provider);
                            match threshold.action {
                                BalanceAction::Block => {
                                    decision.note(&provider.id, &label, NoteAction::Skipped, reason)
                                }
                                BalanceAction::Demote => {
                                    decision.note(
                                        &provider.id,
                                        &label,
                                        NoteAction::Demoted,
                                        reason,
                                    );
                                    demoted.push(provider);
                                }
                            }
                        }
                        None => ready.push(provider),
                    },
                },
            }
        }
        ready.extend(demoted);

        // 4. Budgets (CCS-701), then admission: the estimated cost is
        //    reserved against them (CCS-1007).
        let mut ready = self
            .apply_budgets(app_type, &snapshot, ready, &mut decision)
            .await?;
        let reservation = if request.dry_run {
            None
        } else {
            self.admit(
                app_type,
                &snapshot,
                &mut ready,
                request,
                model_override.as_deref(),
                &mut decision,
            )
            .await?
        };
        let estimated_cost_usd = ready
            .first()
            .map(|p| estimate_cost(&snapshot, app_type, p, request, model_override.as_deref()))
            .unwrap_or(0.0);

        if ready.is_empty() {
            let wait = shortest_wait.unwrap_or(1).max(1);
            let message =
                format!("All providers for {app_type} are rate limited; retry in {wait}s");
            log::warn!("[{app_type}] [FO-006] {message}");
            return Err(SelectError::Unavailable {
                status: 429,
                message,
                retry_after_secs: Some(wait),
                budget_scope: None,
                decision: Box::new(decision),
            });
        }

        decision.order = ready.iter().map(|p| p.id.clone()).collect();
        Ok(Selection {
            providers: ready,
            decision,
            alias_model,
            model_override,
            api_format,
            priority,
            estimated_cost_usd,
            reservation: reservation.map(Arc::new),
        })
    }

    /// Orders `candidates` by `strategy` (stable for ties) and records it.
    #[allow(clippy::too_many_arguments)]
    fn order_by_strategy(
        &self,
        app_type: &str,
        snapshot: &RoutingSnapshot,
        strategy: Strategy,
        scope: &str,
        candidates: Vec<Provider>,
        request: &RouteRequest,
        decision: &mut RoutingDecision,
    ) -> Vec<Provider> {
        if candidates.len() <= 1 || strategy == Strategy::Priority {
            return candidates;
        }
        let ids: Vec<&str> = candidates.iter().map(|p| p.id.as_str()).collect();
        let (order, detail): (Vec<usize>, String) = match strategy {
            Strategy::Priority => unreachable!(),
            Strategy::WeightedRoundRobin => {
                let weights = &snapshot.policy.app(app_type).weights;
                let weight = |id: &str| weights.get(id).copied().unwrap_or(1);
                let scope = format!("{app_type}:{scope}");
                let first = if request.dry_run {
                    self.round_robin.peek(&scope, &ids, weight)
                } else {
                    self.round_robin.pick(&scope, &ids, weight)
                };
                (
                    strategy::first_then_rest(ids.len(), first),
                    format!("weight {}", weights.get(ids[first]).copied().unwrap_or(1)),
                )
            }
            Strategy::LeastLatency => {
                let values: Vec<Option<f64>> = ids
                    .iter()
                    .map(|id| self.latency.get(app_type, id, request.streaming))
                    .collect();
                let mut order = strategy::ascending_order(&values, true);
                // CCS-1008: now and then the least recently measured
                // candidate goes first, so one slow sample is not final.
                let explored = (!request.dry_run && self.latency.should_explore())
                    .then(|| {
                        (0..ids.len()).min_by_key(|i| {
                            self.latency
                                .sampled_at(app_type, ids[*i], request.streaming)
                        })
                    })
                    .flatten();
                let detail = match explored {
                    Some(i) => {
                        order = strategy::first_then_rest(ids.len(), i);
                        "exploring the least recently measured provider".to_string()
                    }
                    None => {
                        let what = if request.streaming { "TTFT" } else { "latency" };
                        match values[order[0]] {
                            Some(ms) => format!("{what} EWMA {ms:.0}ms"),
                            None => "no latency sample yet".to_string(),
                        }
                    }
                };
                (order, detail)
            }
            Strategy::LeastCost => {
                let routing = snapshot.app(app_type);
                let input_tokens = request.context_tokens.max(1);
                let values: Vec<Option<f64>> = candidates
                    .iter()
                    .map(|p| {
                        let model = crate::proxy::model_mapper::ModelMapping::from_provider(p)
                            .map_model(&request.model);
                        let (multiplier, _) = routing.pricing_for(&p.id);
                        let pricing = snapshot.prices.resolve(&model)?;
                        Some(crate::proxy::usage::calculator::expected_request_cost(
                            pricing,
                            input_tokens,
                            request.output_tokens,
                            self.cache_hits.get(app_type, &p.id).unwrap_or(0.0),
                            multiplier,
                        ))
                    })
                    .collect();
                let order = strategy::ascending_order(&values, false);
                let detail = match values[order[0]] {
                    Some(cost) => format!("~${cost:.4} per request"),
                    None => "no price known".to_string(),
                };
                (order, detail)
            }
            Strategy::StickySession => {
                if request.session_id.is_empty() {
                    decision.strategy =
                        Some("sticky_session (no client session id: priority order)".into());
                    return candidates;
                }
                (
                    strategy::sticky_order(&request.session_id, &ids),
                    "session hash".to_string(),
                )
            }
        };
        let first_name = provider_label(&candidates[order[0]]);
        decision.strategy = Some(format!(
            "{} picked {first_name} ({detail})",
            strategy.as_str()
        ));
        let mut slots: Vec<Option<Provider>> = candidates.into_iter().map(Some).collect();
        order.into_iter().filter_map(|i| slots[i].take()).collect()
    }

    /// Global, app and provider budgets: a blocking global/app budget rejects
    /// the request; an exhausted provider is skipped (*block*), tried last
    /// (*fail over*) or only noted (*warn*). Reservations of requests in
    /// flight count as spent (CCS-1007).
    async fn apply_budgets(
        &self,
        app_type: &str,
        snapshot: &RoutingSnapshot,
        candidates: Vec<Provider>,
        decision: &mut RoutingDecision,
    ) -> Result<Vec<Provider>, SelectError> {
        if !has_budget(snapshot, app_type, &candidates) {
            return Ok(candidates);
        }
        let app_policy = snapshot.policy.app(app_type);
        let spend = self.spend_counters().await;
        let today = budget::today();

        for (scope, limits, action) in [
            (
                BudgetScope::Global,
                &snapshot.policy.global_budget,
                snapshot.policy.global_budget_action,
            ),
            (
                BudgetScope::App {
                    app: app_type.to_string(),
                },
                &app_policy.budget,
                app_policy.budget_action,
            ),
        ] {
            if let Some(usage) = spend
                .committed_usage(&scope, limits, today)
                .into_iter()
                .find(BudgetUsage::exhausted)
            {
                if action == BudgetAction::Block {
                    return Err(budget_unavailable(app_type, &usage, decision));
                }
                let reason = format!("{} {} exhausted", scope.label(), describe_usage(&usage));
                decision.note("*", &scope.label(), NoteAction::Noted, reason);
            }
        }

        let mut within = Vec::with_capacity(candidates.len());
        let mut over = Vec::new();
        let mut first_blocked: Option<BudgetUsage> = None;
        for provider in candidates {
            let (limits, action) = provider_budget(snapshot, app_type, &provider);
            let scope = BudgetScope::Provider {
                app: app_type.to_string(),
                provider_id: provider.id.clone(),
            };
            let Some(usage) = spend
                .committed_usage(&scope, &limits, today)
                .into_iter()
                .find(BudgetUsage::exhausted)
            else {
                within.push(provider);
                continue;
            };
            let label = provider_label(&provider);
            match action {
                BudgetAction::Block => {
                    decision.note(
                        &provider.id,
                        &label,
                        NoteAction::Skipped,
                        format!("{} exhausted (block)", describe_usage(&usage)),
                    );
                    first_blocked.get_or_insert(usage);
                }
                BudgetAction::Failover => {
                    decision.note(
                        &provider.id,
                        &label,
                        NoteAction::Demoted,
                        format!("{} exhausted (fail over)", describe_usage(&usage)),
                    );
                    over.push(provider);
                }
                BudgetAction::Warn => {
                    decision.note(
                        &provider.id,
                        &label,
                        NoteAction::Noted,
                        format!("{} exhausted (warn only)", describe_usage(&usage)),
                    );
                    within.push(provider);
                }
            }
        }
        within.extend(over);
        match first_blocked {
            Some(usage) if within.is_empty() => Err(budget_unavailable(app_type, &usage, decision)),
            _ => Ok(within),
        }
    }

    /// Reserves the request's estimated cost on the first provider against
    /// the blocking budgets, under the counters' lock (CCS-1007). A
    /// provider whose blocking budget the reservation would cross is
    /// skipped like an exhausted one; a crossed global or app budget
    /// rejects the request.
    async fn admit(
        &self,
        app_type: &str,
        snapshot: &RoutingSnapshot,
        ready: &mut Vec<Provider>,
        request: &RouteRequest,
        forced_model: Option<&str>,
        decision: &mut RoutingDecision,
    ) -> Result<Option<budget::Reservation>, SelectError> {
        if ready.is_empty() || !has_budget(snapshot, app_type, ready) {
            return Ok(None);
        }
        let app_policy = snapshot.policy.app(app_type);
        let mut shared = Vec::new();
        if snapshot.policy.global_budget_action == BudgetAction::Block
            && !snapshot.policy.global_budget.is_empty()
        {
            shared.push((BudgetScope::Global, snapshot.policy.global_budget.clone()));
        }
        if app_policy.budget_action == BudgetAction::Block && !app_policy.budget.is_empty() {
            shared.push((
                BudgetScope::App {
                    app: app_type.to_string(),
                },
                app_policy.budget.clone(),
            ));
        }
        let spend = self.spend_counters().await;
        let today = budget::today();
        while let Some(provider) = ready.first() {
            let cost = estimate_cost(snapshot, app_type, provider, request, forced_model);
            let mut blocking = shared.clone();
            let (limits, action) = provider_budget(snapshot, app_type, provider);
            if action == BudgetAction::Block && !limits.is_empty() {
                blocking.push((
                    BudgetScope::Provider {
                        app: app_type.to_string(),
                        provider_id: provider.id.clone(),
                    },
                    limits,
                ));
            }
            match spend.reserve(app_type, &provider.id, cost, &blocking, today) {
                Ok(reservation) => return Ok(Some(reservation)),
                Err(usage) if matches!(usage.scope, BudgetScope::Provider { .. }) => {
                    let provider = ready.remove(0);
                    decision.note(
                        &provider.id,
                        &provider_label(&provider),
                        NoteAction::Skipped,
                        format!(
                            "{} reserved by requests in flight (block)",
                            describe_usage(&usage)
                        ),
                    );
                    if ready.is_empty() {
                        return Err(budget_unavailable(app_type, &usage, decision));
                    }
                }
                Err(usage) => return Err(budget_unavailable(app_type, &usage, decision)),
            }
        }
        Ok(None)
    }

    /// A 429 from `provider_id`: cool it down for as long as the response
    /// asks (CCS-704). The breaker is not touched, but an open breaker does
    /// not half-open before the cooldown ends. Returns the cooldown.
    pub async fn record_rate_limit(
        &self,
        provider_id: &str,
        app_type: &str,
        headers: &http::HeaderMap,
    ) -> Duration {
        let (duration, source) =
            cooldown::rate_limit_cooldown(headers, std::time::SystemTime::now());
        self.set_cooldown(
            provider_id,
            app_type,
            duration,
            CooldownKind::RateLimited,
            source,
        )
        .await;
        duration
    }

    /// Puts a provider in a cooldown and holds its breaker until it ends.
    pub async fn set_cooldown(
        &self,
        provider_id: &str,
        app_type: &str,
        duration: Duration,
        kind: CooldownKind,
        source: String,
    ) {
        let key = BreakerKey::new(app_type, provider_id);
        self.cooldowns.set(key.clone(), duration, kind, source);
        if kind == CooldownKind::RateLimited {
            if let Some(until) = self.cooldowns.until(&key) {
                self.get_or_create_circuit_breaker(key)
                    .await
                    .hold_until(until);
            }
        }
        crate::ui_events::emit_provider_health_changed();
    }

    /// Active cooldowns of an app (UI countdown), including exhausted
    /// subscription quotas (CCS-714).
    pub fn list_cooldowns(&self, app_type: &str) -> Vec<CooldownView> {
        let mut out = self.cooldowns.list(app_type);
        let now = chrono::Utc::now().timestamp_millis();
        for q in self.quotas.list(app_type) {
            if out.iter().any(|c| c.provider_id == q.provider_id) {
                continue;
            }
            out.push(CooldownView {
                provider_id: q.provider_id,
                kind: CooldownKind::QuotaExhausted,
                remaining_secs: ((q.until_epoch_ms - now).max(0) / 1000) as u64,
                until_epoch_ms: q.until_epoch_ms,
                source: format!("subscription {}", q.source),
            });
        }
        out
    }

    /// CCS-714: rate-limit headers of a successful response. Remembers them
    /// for the UI and, when a window reports `*-remaining: 0` with a reset,
    /// demotes the provider until that reset.
    pub async fn observe_quota_headers(
        &self,
        provider_id: &str,
        app_type: &str,
        headers: &http::HeaderMap,
    ) {
        let captured: Vec<(String, String)> = headers
            .iter()
            .filter(|(name, _)| is_rate_limit_header(name.as_str()))
            .filter_map(|(name, value)| {
                Some((name.as_str().to_string(), value.to_str().ok()?.to_string()))
            })
            .collect();
        if captured.is_empty() {
            return;
        }
        self.rate_limit_headers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                BreakerKey::new(app_type, provider_id),
                RateLimitSnapshot {
                    provider_id: provider_id.to_string(),
                    observed_at: chrono::Utc::now().timestamp_millis(),
                    headers: captured,
                },
            );
        if let Some((duration, source)) =
            cooldown::exhausted_window(headers, std::time::SystemTime::now())
        {
            self.set_cooldown(
                provider_id,
                app_type,
                duration,
                CooldownKind::QuotaExhausted,
                source,
            )
            .await;
        }
    }

    /// Last rate-limit headers per provider of an app.
    pub fn rate_limit_headers(&self, app_type: &str) -> Vec<RateLimitSnapshot> {
        let mut out: Vec<RateLimitSnapshot> = self
            .rate_limit_headers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(k, _)| k.app == app_type)
            .map(|(_, v)| v.clone())
            .collect();
        out.sort_by(|a, b| a.provider_id.cmp(&b.provider_id));
        out
    }

    /// Uses another quota registry (tests: isolation from the global one).
    #[cfg(test)]
    pub fn with_quota_registry(
        mut self,
        quotas: &'static crate::proxy::routing::quota::QuotaRegistry,
    ) -> Self {
        self.quotas = quotas;
        self
    }

    /// Ends a provider's cooldown (manual reset).
    pub fn clear_cooldown(&self, provider_id: &str, app_type: &str) {
        self.quotas.clear(app_type, provider_id);
        self.cooldowns
            .clear(&BreakerKey::new(app_type, provider_id));
    }

    /// 请求执行前获取熔断器“放行许可”
    ///
    /// - Closed：直接放行
    /// - Open：超时到达后切到 HalfOpen 并放行一次探测
    /// - HalfOpen：按限流规则放行探测
    ///
    /// 注意：调用方必须在请求结束后通过 `record_result()` 释放 HalfOpen 名额，
    /// 否则会导致该 Provider 长时间无法进入探测状态。
    pub async fn allow_provider_request(&self, provider_id: &str, app_type: &str) -> AllowResult {
        let breaker = self
            .get_or_create_circuit_breaker(BreakerKey::new(app_type, provider_id))
            .await;
        breaker.allow_request().await
    }

    /// 记录供应商请求结果
    pub async fn record_result(
        &self,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: bool,
        success: bool,
        error_msg: Option<String>,
    ) -> Result<(), AppError> {
        let reason = error_msg
            .as_deref()
            .map(super::circuit_breaker::OpenReason::from_message)
            .unwrap_or(super::circuit_breaker::OpenReason::Server);
        self.record_result_with_reason(
            provider_id,
            app_type,
            used_half_open_permit,
            success,
            error_msg,
            reason,
        )
        .await
    }

    /// 记录供应商请求结果；失败时 `reason` 记为熔断器打开原因（CCS-501）
    pub async fn record_result_with_reason(
        &self,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: bool,
        success: bool,
        error_msg: Option<String>,
        reason: super::circuit_breaker::OpenReason,
    ) -> Result<(), AppError> {
        // 1. 更新熔断器状态；失败阈值取自内存中的熔断器配置（随 update_app_configs
        //    热更新），不再每次请求读库（CCS-514）
        let circuit_key = BreakerKey::new(app_type, provider_id);
        let breaker = self
            .get_or_create_circuit_breaker(circuit_key.clone())
            .await;
        let failure_threshold = breaker.failure_threshold();

        if success {
            breaker.record_success(used_half_open_permit).await;
        } else {
            super::metrics::global().upstream_error();
            breaker
                .record_failure_with_reason(used_half_open_permit, reason)
                .await;
            // CCS-704: a rate-limit error seen without reset headers (e.g. a
            // mid-stream error event) still cools the provider down, and a
            // RateLimited breaker waits for that cooldown.
            if reason == super::circuit_breaker::OpenReason::RateLimited {
                self.set_cooldown(
                    provider_id,
                    app_type,
                    cooldown::DEFAULT_RATE_LIMIT_COOLDOWN,
                    CooldownKind::RateLimited,
                    "rate limit error".to_string(),
                )
                .await;
            }
        }

        // 2. 更新数据库健康状态：只在状态变化时写（CCS-514）。
        //    同步 SQLite 写入放到阻塞线程池，避免阻塞 tokio worker
        if !self.health_write_needed(&circuit_key, success) {
            return Ok(());
        }
        self.health_writes.fetch_add(1, Ordering::Relaxed);
        // CCS-512: written by the batched writer (which also emits the
        // CCS-527 health event), not on this task.
        self.writer
            .health(HealthWrite {
                provider_id: provider_id.to_string(),
                app_type: app_type.to_string(),
                success,
                error_msg,
                failure_threshold,
            })
            .await
            .map_err(|_| AppError::Message("health writer stopped".to_string()))?;

        Ok(())
    }

    /// 重置熔断器（手动恢复）
    pub async fn reset_circuit_breaker(&self, circuit_key: &BreakerKey) {
        let breakers = self.circuit_breakers.read().await;
        if let Some(breaker) = breakers.get(circuit_key) {
            breaker.reset().await;
        }
    }

    /// 重置指定供应商的熔断器
    pub async fn reset_provider_breaker(&self, provider_id: &str, app_type: &str) {
        self.clear_cooldown(provider_id, app_type);
        self.reset_circuit_breaker(&BreakerKey::new(app_type, provider_id))
            .await;
    }

    /// 仅释放 HalfOpen permit，不影响健康统计（neutral 接口）
    ///
    /// 用于整流器等场景：请求结果不应计入 Provider 健康度，
    /// 但仍需释放占用的探测名额，避免 HalfOpen 状态卡死
    pub async fn release_permit_neutral(
        &self,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: bool,
    ) {
        if !used_half_open_permit {
            return;
        }
        let breaker = self
            .get_or_create_circuit_breaker(BreakerKey::new(app_type, provider_id))
            .await;
        breaker.release_half_open_permit();
    }

    /// 更新所有熔断器的配置（热更新）
    pub async fn update_all_configs(&self, config: CircuitBreakerConfig) {
        let breakers = self.circuit_breakers.read().await;
        for breaker in breakers.values() {
            breaker.update_config(config.clone()).await;
        }
    }

    /// 更新指定应用已创建熔断器的配置（热更新）
    pub async fn update_app_configs(&self, app_type: &str, config: CircuitBreakerConfig) {
        let breakers = self.circuit_breakers.read().await;
        for (key, breaker) in breakers.iter() {
            if key.app == app_type {
                breaker.update_config(config.clone()).await;
            }
        }
    }

    /// 获取熔断器状态
    pub async fn get_circuit_breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<crate::proxy::circuit_breaker::CircuitBreakerStats> {
        let circuit_key = BreakerKey::new(app_type, provider_id);
        let breakers = self.circuit_breakers.read().await;

        if let Some(breaker) = breakers.get(&circuit_key) {
            Some(breaker.get_stats().await)
        } else {
            None
        }
    }

    /// 获取或创建熔断器
    ///
    /// 配置读取（会访问数据库）在锁外完成，避免持有全局写锁跨 await 阻塞所有应用的路由。
    async fn get_or_create_circuit_breaker(
        &self,
        key: impl Into<BreakerKey>,
    ) -> Arc<CircuitBreaker> {
        let key = key.into();
        {
            let breakers = self.circuit_breakers.read().await;
            if let Some(breaker) = breakers.get(&key) {
                return breaker.clone();
            }
        }

        let config = match self.snapshot().await {
            Ok(snapshot) => CircuitBreakerConfig::from(&snapshot.app(&key.app).config),
            Err(_) => CircuitBreakerConfig::default(),
        };
        let candidate = Arc::new(CircuitBreaker::new(config));

        // 双重检查：并发创建时以先插入者为准
        let mut breakers = self.circuit_breakers.write().await;
        breakers.entry(key).or_insert(candidate).clone()
    }

    /// 获取（或创建）指定供应商的熔断器，用于创建 [`HalfOpenPermitGuard`]
    pub async fn breaker_for(&self, provider_id: &str, app_type: &str) -> Arc<CircuitBreaker> {
        self.get_or_create_circuit_breaker(BreakerKey::new(app_type, provider_id))
            .await
    }

    /// Clears every piece of in-memory routing state of a deleted provider
    /// (CCS-1003): breaker, written health, rate-limit headers, cooldown and
    /// quota demotion, round-robin rotation, latency samples, limit state,
    /// spend counters and alert marks, shadow report and metric series.
    pub async fn forget_provider(&self, app_type: &str, provider_id: &str) {
        let key = BreakerKey::new(app_type, provider_id);
        self.circuit_breakers.write().await.remove(&key);
        self.written_health
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        self.rate_limit_headers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        self.cooldowns.forget(app_type, provider_id);
        self.quotas.clear(app_type, provider_id);
        self.round_robin.forget(app_type, provider_id);
        self.latency.forget(app_type, provider_id);
        self.cache_hits.forget(app_type, provider_id);
        self.limits.forget(&key);
        self.spend.forget(app_type, provider_id);
        crate::proxy::routing::shadow::store().forget(app_type, provider_id);
        self.quotas.forget_balance(app_type, provider_id);
        self.writer.forget_shadow(app_type, provider_id);
        crate::proxy::metrics::global().forget_provider(app_type, provider_id);
    }

    /// 该应用是否开启了自动故障转移
    pub async fn is_failover_enabled(&self, app_type: &str) -> bool {
        self.snapshot()
            .await
            .map(|s| s.app(app_type).config.auto_failover_enabled)
            .unwrap_or(false)
    }

    /// 列出某应用所有已创建熔断器的状态（provider_id → stats）
    pub async fn list_circuit_breaker_stats(
        &self,
        app_type: &str,
    ) -> Vec<(String, crate::proxy::circuit_breaker::CircuitBreakerStats)> {
        let breakers: Vec<(String, Arc<CircuitBreaker>)> = self
            .circuit_breakers
            .read()
            .await
            .iter()
            .filter(|(k, _)| k.app == app_type)
            .map(|(k, v)| (k.provider.clone(), v.clone()))
            .collect();
        let mut out = Vec::with_capacity(breakers.len());
        for (id, breaker) in breakers {
            out.push((id, breaker.get_stats().await));
        }
        out
    }
}

/// Spend per (app, provider) today and this month to seed the budget
/// counters: proxied and shadow rows plus the daily rollups of pruned days,
/// read under the main connection with the writer batch it includes
/// (CCS-1007, CCS-1010, CCS-1012).
pub(crate) fn seed_rows(db: &Database, today: chrono::NaiveDate) -> (Vec<budget::SeedRow>, u64) {
    let (day_start, month_start) = budget::period_starts(today);
    match db.budget_spend_seed(day_start, month_start) {
        Ok(seed) => seed,
        Err(e) => {
            log::warn!("[Budget] 读取历史花费失败: {e}");
            (Vec::new(), 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use serde_json::json;
    use serial_test::serial;
    use std::env;
    use tempfile::TempDir;

    struct TempHome {
        #[allow(dead_code)]
        dir: TempDir,
        original_home: Option<String>,
        original_userprofile: Option<String>,
        original_test_home: Option<String>,
    }

    impl TempHome {
        fn new() -> Self {
            let dir = TempDir::new().expect("failed to create temp home");
            let original_home = env::var("HOME").ok();
            let original_userprofile = env::var("USERPROFILE").ok();
            let original_test_home = env::var("CC_SWITCH_TEST_HOME").ok();

            env::set_var("HOME", dir.path());
            env::set_var("USERPROFILE", dir.path());
            env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            crate::settings::reload_settings().expect("reload settings");

            Self {
                dir,
                original_home,
                original_userprofile,
                original_test_home,
            }
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            match &self.original_home {
                Some(value) => env::set_var("HOME", value),
                None => env::remove_var("HOME"),
            }

            match &self.original_userprofile {
                Some(value) => env::set_var("USERPROFILE", value),
                None => env::remove_var("USERPROFILE"),
            }

            match &self.original_test_home {
                Some(value) => env::set_var("CC_SWITCH_TEST_HOME", value),
                None => env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn save_test_provider(db: &Database, id: &str) {
        let provider = Provider::with_id(id.to_string(), id.to_string(), json!({}), None);
        db.save_provider("claude", &provider).unwrap();
    }

    /// CCS-514: a success streak writes `provider_health` once, not per request.
    #[tokio::test]
    #[serial]
    async fn thousand_successes_write_health_at_most_once() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        save_test_provider(&db, "p1");
        let router = ProviderRouter::new(db.clone());
        for _ in 0..1_000 {
            router
                .record_result("p1", "claude", false, true, None)
                .await
                .unwrap();
        }
        assert!(
            router.health_write_count() <= 1,
            "{}",
            router.health_write_count()
        );
    }

    /// CCS-514: transitions are still written — failure after success, and the
    /// first success after a failure.
    #[tokio::test]
    #[serial]
    async fn health_transitions_are_written() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        save_test_provider(&db, "p1");
        let router = ProviderRouter::new(db.clone());
        router
            .record_result("p1", "claude", false, true, None)
            .await
            .unwrap();
        router
            .record_result("p1", "claude", false, true, None)
            .await
            .unwrap();
        assert_eq!(router.health_write_count(), 1);
        router
            .record_result("p1", "claude", false, false, Some("boom".into()))
            .await
            .unwrap();
        router
            .record_result("p1", "claude", false, false, Some("boom".into()))
            .await
            .unwrap();
        assert_eq!(router.health_write_count(), 3, "every failure is written");
        router
            .record_result("p1", "claude", false, true, None)
            .await
            .unwrap();
        assert_eq!(router.health_write_count(), 4, "recovery is written");
        let health = db.get_provider_health("p1", "claude").await.unwrap();
        assert!(health.is_healthy);
        assert_eq!(health.consecutive_failures, 0);
    }

    #[tokio::test]
    #[serial]
    async fn test_provider_router_creation() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = ProviderRouter::new(db);

        let breaker = router.get_or_create_circuit_breaker("claude:test").await;
        assert!(breaker.allow_request().await.allowed);
    }

    #[tokio::test]
    #[serial]
    async fn test_failover_disabled_uses_current_provider() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        let provider_b =
            Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);

        db.save_provider("claude", &provider_a).unwrap();
        db.save_provider("claude", &provider_b).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        db.add_to_failover_queue("claude", "b").unwrap();

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();

        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "a");
    }

    #[tokio::test]
    #[serial]
    async fn test_failover_enabled_uses_queue_order_ignoring_current() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        // 设置 sort_index 来控制顺序：b=1, a=2
        let mut provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        provider_a.sort_index = Some(2);
        let mut provider_b =
            Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);
        provider_b.sort_index = Some(1);

        db.save_provider("claude", &provider_a).unwrap();
        db.save_provider("claude", &provider_b).unwrap();
        db.set_current_provider("claude", "a").unwrap();

        db.add_to_failover_queue("claude", "b").unwrap();
        db.add_to_failover_queue("claude", "a").unwrap();

        // 启用自动故障转移（使用新的 proxy_config API）
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();

        assert_eq!(providers.len(), 2);
        // 故障转移开启时：仅按队列顺序选择（忽略当前供应商）
        assert_eq!(providers[0].id, "b");
        assert_eq!(providers[1].id, "a");
    }

    #[tokio::test]
    #[serial]
    async fn test_failover_enabled_uses_queue_only_even_if_current_not_in_queue() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        let mut provider_b =
            Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);
        provider_b.sort_index = Some(1);

        db.save_provider("claude", &provider_a).unwrap();
        db.save_provider("claude", &provider_b).unwrap();
        db.set_current_provider("claude", "a").unwrap();

        // 只把 b 加入故障转移队列（模拟“当前供应商不在队列里”的常见配置）
        db.add_to_failover_queue("claude", "b").unwrap();

        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();

        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "b");
    }

    #[tokio::test]
    #[serial]
    async fn test_select_providers_does_not_consume_half_open_permit() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        db.update_circuit_breaker_config(&CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        })
        .await
        .unwrap();

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        let provider_b =
            Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);

        db.save_provider("claude", &provider_a).unwrap();
        db.save_provider("claude", &provider_b).unwrap();

        db.add_to_failover_queue("claude", "a").unwrap();
        db.add_to_failover_queue("claude", "b").unwrap();

        // 启用自动故障转移（使用新的 proxy_config API）
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();

        let router = ProviderRouter::new(db.clone());

        router
            .record_result("b", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();

        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(providers.len(), 2);

        assert!(router.allow_provider_request("b", "claude").await.allowed);
    }

    #[tokio::test]
    #[serial]
    async fn test_release_permit_neutral_frees_half_open_slot() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        // 配置熔断器：1 次失败即熔断，0 秒超时立即进入 HalfOpen
        db.update_circuit_breaker_config(&CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        })
        .await
        .unwrap();

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider_a).unwrap();
        db.add_to_failover_queue("claude", "a").unwrap();

        // 启用自动故障转移
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();

        let router = ProviderRouter::new(db.clone());

        // 触发熔断：1 次失败
        router
            .record_result("a", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();

        // 第一次请求：获取 HalfOpen 探测名额
        let first = router.allow_provider_request("a", "claude").await;
        assert!(first.allowed);
        assert!(first.used_half_open_permit);

        // 第二次请求应被拒绝（名额已被占用）
        let second = router.allow_provider_request("a", "claude").await;
        assert!(!second.allowed);

        // 使用 release_permit_neutral 释放名额（不影响健康统计）
        router
            .release_permit_neutral("a", "claude", first.used_half_open_permit)
            .await;

        // 第三次请求应被允许（名额已释放）
        let third = router.allow_provider_request("a", "claude").await;
        assert!(third.allowed);
        assert!(third.used_half_open_permit);
    }

    async fn failover_router(ids: &[&str]) -> (Arc<Database>, ProviderRouter) {
        let db = Arc::new(Database::memory().unwrap());
        for (i, id) in ids.iter().enumerate() {
            let mut p = Provider::with_id(id.to_string(), id.to_uppercase(), json!({}), None);
            p.sort_index = Some(i);
            db.save_provider("claude", &p).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        let router = ProviderRouter::new(db.clone());
        (db, router)
    }

    fn ids(selection: &Selection) -> Vec<&str> {
        selection.providers.iter().map(|p| p.id.as_str()).collect()
    }

    /// CCS-704: `retry-after: 30` → skipped for 30 s, breaker untouched;
    /// an exhausted quota only demotes; all rate limited → local 429.
    #[tokio::test]
    #[serial]
    async fn rate_limit_cooldown_skips_provider_without_touching_the_breaker() {
        let _home = TempHome::new();
        let (_db, router) = failover_router(&["a", "b"]).await;
        let mut headers = http::HeaderMap::new();
        headers.insert("retry-after", "30".parse().unwrap());
        let cooldown = router.record_rate_limit("a", "claude", &headers).await;
        assert_eq!(cooldown, Duration::from_secs(30));

        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b"]);
        assert_eq!(selection.decision.notes[0].action, NoteAction::Skipped);
        assert!(selection.decision.notes[0]
            .reason
            .starts_with("cooldown 30s"));
        let stats = router
            .get_circuit_breaker_stats("a", "claude")
            .await
            .unwrap();
        assert_eq!(stats.failed_requests, 0);
        assert_eq!(
            stats.state,
            crate::proxy::circuit_breaker::CircuitState::Closed
        );

        router
            .set_cooldown(
                "b",
                "claude",
                Duration::from_secs(60),
                CooldownKind::QuotaExhausted,
                "test".into(),
            )
            .await;
        router.clear_cooldown("a", "claude");
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["a", "b"], "exhausted quota is tried last");

        router.record_rate_limit("a", "claude", &headers).await;
        router.record_rate_limit("b", "claude", &headers).await;
        match router.select("claude", &RouteRequest::default()).await {
            Err(SelectError::Unavailable {
                status,
                retry_after_secs,
                ..
            }) => {
                assert_eq!(status, 429);
                assert!(retry_after_secs.unwrap() <= 30);
            }
            other => panic!("expected local 429, got {other:?}"),
        }
    }

    /// CCS-704: a rate-limit error without headers (mid-stream) counts for
    /// the breaker but also cools the provider down; the RateLimited breaker
    /// does not half-open before the cooldown ends.
    #[tokio::test]
    #[serial]
    async fn rate_limited_breaker_waits_for_cooldown() {
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b"]).await;
        db.update_circuit_breaker_config(&CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        })
        .await
        .unwrap();
        let router = {
            drop(router);
            ProviderRouter::new(db.clone())
        };
        router
            .record_result(
                "a",
                "claude",
                false,
                false,
                Some("rate_limit_error: too many requests".into()),
            )
            .await
            .unwrap();
        let stats = router
            .get_circuit_breaker_stats("a", "claude")
            .await
            .unwrap();
        assert_eq!(
            stats.open_reason,
            Some(crate::proxy::circuit_breaker::OpenReason::RateLimited)
        );
        // Breaker timeout is 0 s, but the cooldown holds it open.
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b"]);
        assert!(!router.allow_provider_request("a", "claude").await.allowed);
    }

    fn insert_spend(db: &Database, provider: &str, cost: &str, id: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, total_cost_usd,
                 input_tokens, latency_ms, status_code, created_at)
             VALUES (?1, ?2, 'claude', 'model-a', ?3, 10, 1, 200, ?4)",
            rusqlite::params![id, provider, cost, chrono::Utc::now().timestamp()],
        )
        .unwrap();
    }

    fn set_budget(db: &Database, provider: &str, daily: f64, action: BudgetAction) {
        use crate::proxy::routing::policy::{AppPolicy, ProviderBudget, RoutingPolicy};
        let mut policy = RoutingPolicy::load(db);
        let app = policy
            .apps
            .entry("claude".into())
            .or_insert_with(|| AppPolicy {
                budget_action: BudgetAction::Warn,
                ..Default::default()
            });
        app.provider_budgets.insert(
            provider.into(),
            ProviderBudget {
                limits: BudgetLimits::new(Some(daily), None),
                action,
            },
        );
        policy.save(db).unwrap();
    }

    /// CCS-701 AC: a provider over budget is skipped (block) or tried last
    /// (fail over) when the failover queue has another one; the counters are
    /// seeded from the request log, so they survive a restart.
    #[tokio::test]
    #[serial]
    async fn provider_over_budget_is_skipped_when_failover_has_another() {
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b"]).await;
        insert_spend(&db, "a", "2.50", "r1");
        insert_spend(&db, "a", "0.60", "r2");
        drop(router);

        set_budget(&db, "a", 3.0, BudgetAction::Block);
        // A fresh router = an app restart: spend comes from the request log.
        let router = ProviderRouter::new(db.clone());
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b"]);
        let note = &selection.decision.notes[0];
        assert_eq!(note.action, NoteAction::Skipped);
        assert!(
            note.reason.contains("daily budget $3.10/$3.00"),
            "{}",
            note.reason
        );
        assert!(selection
            .decision
            .explain(Some("B"))
            .contains("skipped A: daily budget"));

        set_budget(&db, "a", 3.0, BudgetAction::Failover);
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b", "a"], "fail over: tried last");

        set_budget(&db, "a", 3.0, BudgetAction::Warn);
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["a", "b"], "warn only: order kept");

        // Everything blocked → local 429.
        set_budget(&db, "a", 3.0, BudgetAction::Block);
        insert_spend(&db, "b", "9", "r3");
        set_budget(&db, "b", 1.0, BudgetAction::Block);
        let router = ProviderRouter::new(db.clone());
        assert!(matches!(
            router.select("claude", &RouteRequest::default()).await,
            Err(SelectError::Unavailable { status: 429, .. })
        ));
    }

    /// CCS-701: spend recorded by the usage writer moves the live counters
    /// (no restart needed) and a blocking app budget rejects the request.
    #[tokio::test]
    #[serial]
    async fn written_usage_updates_counters_and_app_budget_blocks() {
        use crate::proxy::routing::policy::{AppPolicy, RoutingPolicy};
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b"]).await;
        let mut policy = RoutingPolicy::default();
        policy.apps.insert(
            "claude".into(),
            AppPolicy {
                budget: BudgetLimits::new(Some(1.0), None),
                budget_action: BudgetAction::Block,
                ..Default::default()
            },
        );
        policy.save(&db).unwrap();
        assert!(router
            .select("claude", &RouteRequest::default())
            .await
            .is_ok());

        let snapshot = router.snapshot().await.unwrap();
        let callback = router.on_usage_written(snapshot).unwrap();
        callback(&crate::proxy::usage::logger::RequestLog {
            request_id: "x".into(),
            provider_id: "a".into(),
            app_type: "claude".into(),
            model: "model-a".into(),
            request_model: "model-a".into(),
            pricing_model: "model-a".into(),
            usage: Default::default(),
            cost: Some(crate::proxy::usage::CostBreakdown {
                input_cost: rust_decimal::Decimal::ONE,
                output_cost: rust_decimal::Decimal::ZERO,
                cache_read_cost: rust_decimal::Decimal::ZERO,
                cache_creation_cost: rust_decimal::Decimal::ZERO,
                total_cost: rust_decimal::Decimal::new(125, 2),
            }),
            latency_ms: 1,
            first_token_ms: None,
            status_code: 200,
            error_message: None,
            session_id: None,
            provider_type: None,
            is_streaming: false,
            cost_multiplier: "1".into(),
            inbound_key_id: None,
        });
        match router.select("claude", &RouteRequest::default()).await {
            Err(SelectError::Unavailable {
                status,
                message,
                retry_after_secs,
                budget_scope,
                ..
            }) => {
                assert_eq!(status, 429);
                assert!(message.contains("app claude"), "{message}");
                // CCS-1011 AC: retry-after = seconds until local midnight.
                let until_midnight =
                    budget::secs_until_reset(budget::BudgetPeriod::Daily, chrono::Local::now());
                assert!(retry_after_secs.unwrap().abs_diff(until_midnight) <= 2);
                assert_eq!(budget_scope.as_deref(), Some("app claude"));
            }
            other => panic!("expected app budget block, got {other:?}"),
        }
    }

    fn price(db: &Database, model: &str, input: &str, output: &str, read: &str) {
        db.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO model_pricing (model_id, display_name,
                     input_cost_per_million, output_cost_per_million,
                     cache_read_cost_per_million, cache_creation_cost_per_million)
                 VALUES (?1, ?1, ?2, ?3, ?4, '0')",
                rusqlite::params![model, input, output, read],
            )
            .unwrap();
    }

    /// CCS-1007 AC: 20 concurrent requests estimated at $0.10 against a
    /// blocking $1 budget: at most 10 are admitted while in flight; a
    /// released reservation frees its share.
    #[tokio::test]
    #[serial]
    async fn concurrent_admissions_cannot_overshoot_a_budget() {
        use crate::proxy::routing::policy::{AppPolicy, RoutingPolicy};
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a"]).await;
        price(&db, "model-a", "1", "0", "0");
        let mut policy = RoutingPolicy::default();
        policy.apps.insert(
            "claude".into(),
            AppPolicy {
                budget: BudgetLimits::new(Some(1.0), None),
                budget_action: BudgetAction::Block,
                ..Default::default()
            },
        );
        policy.save(&db).unwrap();
        let router = Arc::new(router);
        // 100k prompt tokens at $1 / M = $0.10.
        let request = RouteRequest {
            model: "model-a".into(),
            context_tokens: 100_000,
            ..Default::default()
        };
        let tasks: Vec<_> = (0..20)
            .map(|_| {
                let router = router.clone();
                let request = request.clone();
                tokio::spawn(async move { router.select("claude", &request).await })
            })
            .collect();
        let mut admitted = Vec::new();
        for task in tasks {
            if let Ok(selection) = task.await.unwrap() {
                assert!((selection.estimated_cost_usd - 0.10).abs() < 1e-9);
                admitted.push(selection);
            }
        }
        assert_eq!(admitted.len(), 10);
        let app = BudgetScope::App {
            app: "claude".into(),
        };
        let spend = router.spend_counters().await;
        assert!((spend.reserved(&app) - 1.0).abs() < 1e-9);
        // An aborted request drops its reservation.
        admitted.pop();
        assert!(router.select("claude", &request).await.is_ok());
        drop(admitted);
        assert_eq!(spend.reserved(&app), 0.0);
        // Previews reserve nothing.
        let preview = router
            .select(
                "claude",
                &RouteRequest {
                    dry_run: true,
                    ..request.clone()
                },
            )
            .await
            .unwrap();
        assert!(preview.reservation.is_none());
    }

    /// CCS-1008 AC: B is slow once, then never picked first by latency;
    /// exploration measures it again within [`strategy::EXPLORE_EVERY`]
    /// requests.
    #[tokio::test]
    #[serial]
    async fn least_latency_explores_a_provider_that_was_slow_once() {
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b"]).await;
        set_strategy(&db, Strategy::LeastLatency, &[]);
        router.latency.record("claude", "a", false, 200);
        router.latency.record("claude", "b", false, 5_000);
        let mut picked_b_at = None;
        for n in 0..strategy::EXPLORE_EVERY {
            let first = first_pick(&router, "").await;
            let ms = if first == "b" { 50 } else { 200 };
            router.latency.record("claude", &first, false, ms);
            if first == "b" {
                picked_b_at = Some(n);
                break;
            }
        }
        assert!(picked_b_at.is_some(), "B was never measured again");
        // The new sample moved B's EWMA off its one slow sample.
        assert!(router.latency.get("claude", "b", false).unwrap() < 5_000.0);
        // Streaming requests have their own samples: none yet, so the
        // unmeasured order applies there.
        assert!(router.latency.get("claude", "b", true).is_none());
    }

    /// CCS-1213 AC: with cache-heavy usage, `least_cost` picks the provider
    /// that is cheaper once cache reads are priced, not the one with the
    /// lower list price.
    #[tokio::test]
    #[serial]
    async fn least_cost_counts_observed_cache_hits() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        // A: cheaper input, no cache discount. B: dearer input, cheap reads.
        price(&db, "model-x", "2", "10", "2");
        price(&db, "model-y", "3", "10", "0.3");
        for (i, (id, model)) in [("a", "model-x"), ("b", "model-y")].into_iter().enumerate() {
            let mut p = Provider::with_id(
                id.into(),
                id.to_uppercase(),
                json!({"env": {"ANTHROPIC_MODEL": model}}),
                None,
            );
            p.sort_index = Some(i);
            db.save_provider("claude", &p).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        set_strategy(&db, Strategy::LeastCost, &[]);
        let router = ProviderRouter::new(db.clone());
        let request = RouteRequest {
            model: "model-a".into(),
            context_tokens: 50_000,
            output_tokens: 500,
            ..Default::default()
        };
        let first = |selection: Selection| selection.providers[0].id.clone();
        // No cache history: list prices decide.
        assert_eq!(first(router.select("claude", &request).await.unwrap()), "a");
        // Agent traffic: 90 % of the prompt comes from the cache.
        for id in ["a", "b"] {
            router.cache_hits.record("claude", id, 45_000, 50_000);
        }
        assert_eq!(first(router.select("claude", &request).await.unwrap()), "b");
    }

    fn set_strategy(db: &Database, strategy: Strategy, weights: &[(&str, u32)]) {
        use crate::proxy::routing::policy::RoutingPolicy;
        let mut policy = RoutingPolicy::load(db);
        let app = policy.apps.entry("claude".into()).or_default();
        app.strategy = strategy;
        app.weights = weights.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        policy.save(db).unwrap();
    }

    async fn first_pick(router: &ProviderRouter, session: &str) -> String {
        router
            .select(
                "claude",
                &RouteRequest {
                    model: "model-a".into(),
                    session_id: session.into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .providers[0]
            .id
            .clone()
    }

    /// CCS-703: weighted round robin follows the smooth WRR sequence;
    /// failover order behind the pick stays priority order.
    #[tokio::test]
    #[serial]
    async fn strategy_weighted_round_robin_is_deterministic() {
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b", "c"]).await;
        set_strategy(
            &db,
            Strategy::WeightedRoundRobin,
            &[("a", 2), ("b", 1), ("c", 0)],
        );
        let mut picks = Vec::new();
        for _ in 0..4 {
            picks.push(first_pick(&router, "").await);
        }
        // weights 2/1/1 (0 counts as 1): a b c a
        assert_eq!(picks, ["a", "b", "c", "a"]);
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        // The cycle restarts with A; B and C follow in priority order.
        assert_eq!(ids(&selection), ["a", "b", "c"]);
        assert!(selection
            .decision
            .explain(Some("A"))
            .contains("strategy weighted_round_robin picked A (weight 2)"));
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b", "a", "c"], "failover behind the pick");
    }

    /// CCS-703: least latency orders by TTFT EWMA; unmeasured first.
    #[tokio::test]
    #[serial]
    async fn strategy_least_latency_orders_by_ewma() {
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b", "c"]).await;
        set_strategy(&db, Strategy::LeastLatency, &[]);
        router.latency.record("claude", "a", false, 300);
        router.latency.record("claude", "b", false, 100);
        router.latency.record("claude", "c", false, 200);
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b", "c", "a"]);
        assert!(selection
            .decision
            .strategy
            .as_deref()
            .unwrap()
            .contains("latency EWMA 100ms"));
        // Usage written for a provider moves its EWMA.
        for _ in 0..10 {
            let snapshot = router.snapshot().await.unwrap();
            let callback = router.on_usage_written(snapshot).unwrap();
            callback(&crate::proxy::usage::logger::RequestLog {
                request_id: "x".into(),
                provider_id: "a".into(),
                app_type: "claude".into(),
                model: "model-a".into(),
                request_model: "model-a".into(),
                pricing_model: "model-a".into(),
                usage: Default::default(),
                cost: None,
                latency_ms: 10,
                first_token_ms: None,
                status_code: 200,
                error_message: None,
                session_id: None,
                provider_type: None,
                is_streaming: false,
                cost_multiplier: "1".into(),
                inbound_key_id: None,
            });
        }
        assert_eq!(first_pick(&router, "").await, "a");
    }

    /// CCS-703: least cost uses the pricing snapshot for each provider's
    /// mapped model × its cost multiplier; unknown prices go last.
    #[tokio::test]
    #[serial]
    async fn strategy_least_cost_uses_mapped_model_prices() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        {
            let conn = db.conn.lock().unwrap();
            for (id, input, output) in [("model-x", "10", "30"), ("model-y", "1", "2")] {
                conn.execute(
                    "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                     VALUES (?1, ?1, ?2, ?3)",
                    rusqlite::params![id, input, output],
                )
                .unwrap();
            }
        }
        for (i, (id, model)) in [("a", "model-x"), ("b", "model-y"), ("c", "model-unknown")]
            .into_iter()
            .enumerate()
        {
            let mut p = Provider::with_id(
                id.into(),
                id.to_uppercase(),
                json!({"env": {"ANTHROPIC_MODEL": model}}),
                None,
            );
            p.sort_index = Some(i);
            db.save_provider("claude", &p).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        set_strategy(&db, Strategy::LeastCost, &[]);
        let router = ProviderRouter::new(db.clone());
        let selection = router
            .select(
                "claude",
                &RouteRequest {
                    model: "model-a".into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b", "a", "c"]);
        assert!(selection
            .decision
            .strategy
            .as_deref()
            .unwrap()
            .contains("per request"));
    }

    /// CCS-703 AC: sticky sessions keep a session on one provider.
    #[tokio::test]
    #[serial]
    async fn strategy_sticky_session_keeps_session_on_one_provider() {
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b", "c"]).await;
        set_strategy(&db, Strategy::StickySession, &[]);
        let first = first_pick(&router, "session-42").await;
        for _ in 0..20 {
            assert_eq!(first_pick(&router, "session-42").await, first);
        }
        let mut seen = std::collections::HashSet::new();
        for i in 0..40 {
            seen.insert(first_pick(&router, &format!("session-{i}")).await);
        }
        assert!(seen.len() > 1, "sessions spread over providers: {seen:?}");
        // Without a client session id the order is plain priority.
        assert_eq!(first_pick(&router, "").await, "a");
    }

    fn set_rules(
        db: &Database,
        rules: Vec<crate::proxy::routing::rules::RoutingRule>,
        aliases: Vec<crate::proxy::routing::rules::ModelAlias>,
    ) {
        use crate::proxy::routing::policy::RoutingPolicy;
        let mut policy = RoutingPolicy::load(db);
        let app = policy.apps.entry("claude".into()).or_default();
        app.rules = rules;
        app.aliases = aliases;
        policy.save(db).unwrap();
    }

    fn model_rule(
        name: &str,
        pattern: &str,
        providers: &[&str],
        model: Option<&str>,
    ) -> crate::proxy::routing::rules::RoutingRule {
        crate::proxy::routing::rules::RoutingRule {
            name: name.into(),
            enabled: true,
            when: crate::proxy::routing::rules::RuleMatch {
                model: Some(pattern.into()),
                ..Default::default()
            },
            providers: providers.iter().map(|s| s.to_string()).collect(),
            model: model.map(str::to_string),
            api_format: None,
            strategy: None,
            priority: None,
        }
    }

    /// CCS-702: rules pick the provider set and outbound model, aliases
    /// rewrite the client model first; every effect is explained. Works
    /// with failover off too (a rule is explicit routing).
    #[tokio::test]
    #[serial]
    async fn routing_rules_and_aliases_pick_providers_and_models() {
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b", "c"]).await;
        let mut images = model_rule("images", "*", &["c"], None);
        images.when.model = None;
        images.when.has_images = Some(true);
        set_rules(
            &db,
            vec![
                images,
                model_rule("big", "*-big", &["a"], None),
                model_rule("small", "*-small", &["b", "c"], Some("model-cheap")),
            ],
            vec![crate::proxy::routing::rules::ModelAlias {
                alias: "fast".into(),
                model: "model-small".into(),
            }],
        );
        let request = |model: &str| RouteRequest {
            model: model.into(),
            ..Default::default()
        };

        let s = router
            .select("claude", &request("model-big"))
            .await
            .unwrap();
        assert_eq!(ids(&s), ["a"]);
        assert_eq!(
            s.decision.rule.as_deref(),
            Some("rule 2 'big' (providers A)")
        );

        let s = router.select("claude", &request("fast")).await.unwrap();
        assert_eq!(ids(&s), ["b", "c"]);
        assert_eq!(s.alias_model.as_deref(), Some("model-small"));
        assert_eq!(s.model_override.as_deref(), Some("model-cheap"));
        let text = s.decision.explain(Some("B"));
        assert!(
            text.contains("rule 3 'small' (providers B, C; model model-cheap)")
                && text.contains("alias fast → model-small"),
            "{text}"
        );

        let mut with_image = request("model-big");
        with_image.has_images = true;
        let s = router.select("claude", &with_image).await.unwrap();
        assert_eq!(ids(&s), ["c"], "the earlier image rule wins");

        // No rule matches → the failover queue as usual.
        let s = router.select("claude", &request("other")).await.unwrap();
        assert_eq!(ids(&s), ["a", "b", "c"]);
        assert!(s.decision.rule.is_none());

        // Failover off: rules still route.
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = false;
        db.update_proxy_config_for_app(config).await.unwrap();
        db.set_current_provider("claude", "a").unwrap();
        let s = router
            .select("claude", &request("model-small"))
            .await
            .unwrap();
        assert_eq!(ids(&s), ["b", "c"]);
        let s = router.select("claude", &request("other")).await.unwrap();
        assert_eq!(ids(&s), ["a"]);
    }

    /// CCS-702 "test a request": the preview shows the order, outbound
    /// models and explanation without touching round-robin state.
    #[tokio::test]
    #[serial]
    async fn routing_preview_explains_a_sample_request() {
        let _home = TempHome::new();
        let (db, router) = failover_router(&["a", "b"]).await;
        set_rules(
            &db,
            vec![model_rule("small", "model-s*", &["b"], Some("model-cheap"))],
            vec![],
        );
        let preview = crate::commands::preview_routing_for_test(
            &router,
            "claude",
            crate::commands::RoutingPreviewRequest {
                model: "model-small".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(preview.candidates.len(), 1);
        assert_eq!(preview.candidates[0].provider_id, "b");
        assert_eq!(preview.candidates[0].outbound_model, "model-cheap");
        assert!(preview
            .explanation
            .starts_with("routed to B because rule 1 'small'"));
        assert!(preview.error.is_none());
    }

    /// CCS-714 AC: an exhausted plan demotes the provider; it is restored
    /// once the reset time passed.
    #[tokio::test]
    #[serial]
    async fn exhausted_plan_demotes_provider_until_reset() {
        let _home = TempHome::new();
        let quotas: &'static crate::proxy::routing::quota::QuotaRegistry =
            Box::leak(Box::default());
        let (_db, router) = failover_router(&["a", "b"]).await;
        let router = router.with_quota_registry(quotas);
        quotas.insert_for_test("claude", "a", chrono::Utc::now().timestamp_millis() + 400);
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b", "a"]);
        assert_eq!(selection.decision.notes[0].action, NoteAction::Demoted);
        assert!(selection.decision.notes[0]
            .reason
            .contains("subscription quota exhausted"));
        assert_eq!(router.list_cooldowns("claude").len(), 1);

        tokio::time::sleep(Duration::from_millis(500)).await;
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["a", "b"], "restored after the reset");
        assert!(router.list_cooldowns("claude").is_empty());
    }

    /// CCS-714: a successful response whose window reports remaining 0
    /// demotes the provider until the announced reset; headers are kept
    /// for the UI.
    #[tokio::test]
    #[serial]
    async fn remaining_zero_headers_demote_until_reset() {
        let _home = TempHome::new();
        let (_db, router) = failover_router(&["a", "b"]).await;
        let mut headers = http::HeaderMap::new();
        headers.insert("x-ratelimit-remaining-tokens", "0".parse().unwrap());
        headers.insert("x-ratelimit-reset-tokens", "1s".parse().unwrap());
        headers.insert("content-type", "application/json".parse().unwrap());
        router.observe_quota_headers("a", "claude", &headers).await;
        let snapshot = router.rate_limit_headers("claude");
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].headers.len(), 2, "only rate-limit headers kept");
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b", "a"]);
        tokio::time::sleep(Duration::from_millis(1_100)).await;
        let selection = router
            .select("claude", &RouteRequest::default())
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["a", "b"]);

        // A window with room left changes nothing.
        let mut ok = http::HeaderMap::new();
        ok.insert("x-ratelimit-remaining-tokens", "10".parse().unwrap());
        ok.insert("x-ratelimit-reset-tokens", "1m".parse().unwrap());
        router.observe_quota_headers("a", "claude", &ok).await;
        assert!(router.list_cooldowns("claude").is_empty());
    }

    async fn router_with_settings(providers: &[(&str, serde_json::Value)]) -> ProviderRouter {
        let db = Arc::new(Database::memory().unwrap());
        for (i, (id, settings)) in providers.iter().enumerate() {
            let mut p =
                Provider::with_id(id.to_string(), id.to_uppercase(), settings.clone(), None);
            p.sort_index = Some(i);
            db.save_provider("claude", &p).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        ProviderRouter::new(db)
    }

    /// CCS-713 AC: an image request skips a provider whose model is
    /// text-only (shipped table); unknown models are kept.
    #[tokio::test]
    #[serial]
    async fn image_request_skips_text_only_provider() {
        let _home = TempHome::new();
        let router = router_with_settings(&[
            ("a", json!({"env": {"ANTHROPIC_MODEL": "deepseek-chat"}})),
            ("b", json!({"env": {"ANTHROPIC_MODEL": "unknown-model-v"}})),
        ])
        .await;
        let body = json!({
            "model": "model-a",
            "messages": [{"role": "user", "content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}},
                {"type": "text", "text": "what is this"}
            ]}]
        });
        let selection = router
            .select("claude", &RouteRequest::from_body("model-a", "", &body))
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["b"]);
        let note = &selection.decision.notes[0];
        assert_eq!(note.action, NoteAction::Skipped);
        assert_eq!(note.reason, "model deepseek-chat has no image input");
        assert!(selection
            .decision
            .explain(Some("B"))
            .contains("skipped A: model deepseek-chat has no image input"));

        // A text request keeps both.
        let text = json!({"model": "model-a", "messages": [{"role": "user", "content": "hi"}]});
        let selection = router
            .select("claude", &RouteRequest::from_body("model-a", "", &text))
            .await
            .unwrap();
        assert_eq!(ids(&selection), ["a", "b"]);
    }

    /// CCS-713 AC: a long-context request skips a provider whose model has
    /// a smaller context window (declared in its model catalog); when no
    /// provider is large enough, all are tried.
    #[tokio::test]
    #[serial]
    async fn long_context_request_skips_small_context_provider() {
        let _home = TempHome::new();
        let router = router_with_settings(&[
            (
                "small",
                json!({
                    "env": {"ANTHROPIC_MODEL": "small-model"},
                    "models": {"small-model": {"contextWindow": 1000}}
                }),
            ),
            (
                "large",
                json!({
                    "env": {"ANTHROPIC_MODEL": "large-model"},
                    "models": {"large-model": {"contextWindow": 200000}}
                }),
            ),
        ])
        .await;
        let request = |tokens: u64| RouteRequest {
            model: "model-a".into(),
            context_tokens: tokens,
            ..Default::default()
        };
        let selection = router.select("claude", &request(5_000)).await.unwrap();
        assert_eq!(ids(&selection), ["large"]);
        assert!(selection.decision.notes[0]
            .reason
            .contains("exceeds the 1000-token context of small-model"));

        let selection = router.select("claude", &request(500)).await.unwrap();
        assert_eq!(ids(&selection), ["small", "large"]);

        let selection = router.select("claude", &request(500_000)).await.unwrap();
        assert_eq!(ids(&selection), ["small", "large"], "fail open");
        assert_eq!(selection.decision.notes[0].action, NoteAction::Noted);
    }

    /// CCS-1003 AC: state for provider X in every registry is gone once X
    /// is forgotten; provider Y and the app totals are untouched.
    #[tokio::test]
    #[serial]
    async fn forgetting_a_provider_clears_every_registry() {
        use crate::proxy::routing::limits::ProviderLimits;
        use crate::proxy::routing::shadow::{store, ShadowSample};
        let _home = TempHome::new();
        let (_db, router) = failover_router(&["x", "y"]).await;
        let key = BreakerKey::new("claude", "x");
        let today = budget::today();

        router.breaker_for("x", "claude").await;
        let mut headers = http::HeaderMap::new();
        headers.insert("retry-after", "30".parse().unwrap());
        headers.insert("x-ratelimit-remaining", "0".parse().unwrap());
        router.record_rate_limit("x", "claude", &headers).await;
        router.observe_quota_headers("x", "claude", &headers).await;
        router.quotas.insert_for_test(
            "claude",
            "x",
            chrono::Utc::now().timestamp_millis() + 60_000,
        );
        router
            .round_robin
            .pick("claude:default", &["x", "y"], |_| 1);
        router.latency.record("claude", "x", true, 120);
        let limits = ProviderLimits {
            tpm: Some(10_000),
            ..Default::default()
        };
        let permit = router.limits.try_acquire(&key, &limits, 100, None).unwrap();
        router.spend.add("claude", "x", 2.0, today);
        router.spend.add("claude", "y", 1.0, today);
        let usages = router.spend.usage(
            &BudgetScope::Provider {
                app: "claude".into(),
                provider_id: "x".into(),
            },
            &BudgetLimits::new(Some(1.0), None),
            today,
        );
        assert_eq!(router.spend.take_alerts(&usages, today).len(), 1);
        store().record(
            "claude",
            "x",
            ShadowSample {
                at: 0,
                primary_provider_id: "y".into(),
                primary_latency_ms: 1,
                shadow_latency_ms: 1,
                status: Some(200),
                error: None,
                primary_cost_usd: None,
                shadow_cost_usd: None,
                similarity: None,
                streaming: false,
            },
        );
        let metrics = crate::proxy::metrics::global();
        metrics.observe_request(&crate::proxy::metrics::RequestObservation {
            app: "claude",
            provider: "x",
            model: "forget-model",
            status_code: 200,
            ..Default::default()
        });

        // Everything mentions X before.
        assert!(!router.list_cooldowns("claude").is_empty());
        assert!(!router.rate_limit_headers("claude").is_empty());
        assert!(router
            .limits
            .usage("claude")
            .iter()
            .any(|u| u.provider_id == "x"));
        assert!(store()
            .report("claude")
            .iter()
            .any(|r| r.provider_id == "x"));
        assert!(router.round_robin.mentions("x"));
        assert!(router.spend.mentions("x"));

        router.forget_provider("claude", "x").await;

        let mentions_x = |ids: Vec<String>| ids.iter().any(|id| id == "x");
        assert!(router.list_cooldowns("claude").is_empty());
        assert!(router.quotas.active("claude", "x").is_none());
        assert!(!mentions_x(
            router
                .rate_limit_headers("claude")
                .into_iter()
                .map(|s| s.provider_id)
                .collect()
        ));
        assert!(!mentions_x(
            router
                .limits
                .usage("claude")
                .into_iter()
                .map(|u| u.provider_id)
                .collect()
        ));
        assert!(!mentions_x(
            store()
                .report("claude")
                .into_iter()
                .map(|r| r.provider_id)
                .collect()
        ));
        assert!(!metrics
            .labelled_series()
            .iter()
            .any(|(k, _)| k.app == "claude" && k.provider == "x"));
        assert!(router
            .list_circuit_breaker_stats("claude")
            .await
            .iter()
            .all(|(id, _)| id != "x"));
        assert!(!router.round_robin.mentions("x"));
        assert!(router.latency.get("claude", "x", true).is_none());
        assert!(!router.spend.mentions("x"));
        assert!(!router.written_health.lock().unwrap().contains_key(&key));
        // The app total keeps X's past spend; Y keeps its own.
        assert_eq!(
            router.spend.spent(
                &BudgetScope::App {
                    app: "claude".into()
                },
                budget::BudgetPeriod::Daily,
                today
            ),
            3.0
        );
        assert!(router.spend.mentions("y"));
        // The permit still held releases into nothing.
        drop(permit);
        assert!(router.limits.usage("claude").is_empty());
    }
}
