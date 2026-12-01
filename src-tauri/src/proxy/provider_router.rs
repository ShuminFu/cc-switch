//! 供应商路由器模块
//!
//! 负责选择和管理代理目标供应商，实现智能故障转移

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::balancing::{self, LatencyTracker};
use crate::proxy::circuit_breaker::{
    AllowResult, CircuitBreaker, CircuitBreakerConfig, CircuitState,
};
use crate::proxy::types::{BalancingStrategy, FailoverPolicy};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, RwLock, Semaphore};

/// Why no provider could be selected, for the all-down error (PX-14).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnavailableSummary {
    /// Names of the providers that were considered.
    pub providers: Vec<String>,
    /// Seconds until the earliest breaker probe or rate-limit reset.
    pub retry_after_secs: Option<u64>,
}

/// Outcome of trying to take a concurrency slot (PX-08).
pub enum SlotResult {
    /// No limit configured for the provider.
    Unlimited,
    /// A slot was taken; hold the permit for the whole response.
    Acquired {
        permit: OwnedSemaphorePermit,
        waited: Duration,
    },
    /// The provider is saturated (and the wait, if any, timed out).
    Saturated { waited: Duration },
}

/// 供应商路由器
pub struct ProviderRouter {
    /// 数据库连接
    db: Arc<Database>,
    /// 熔断器管理器 - key 格式: "app_type:provider_id"
    circuit_breakers: Arc<RwLock<HashMap<String, Arc<CircuitBreaker>>>>,
    /// Cached spend-limit verdicts: key -> (checked_at, exceeded) (FEAT-02).
    limit_cache: Arc<std::sync::Mutex<HashMap<String, (std::time::Instant, bool)>>>,
    /// EWMA time-to-first-byte per `app:provider_id` (PX-06).
    latency: LatencyTracker,
    /// Sticky session pins: `app:session_key` -> (provider_id, last_used) (PX-07).
    sticky: std::sync::Mutex<HashMap<String, (String, Instant)>>,
    /// Concurrency semaphores per `app:provider_id`: (limit, semaphore) (PX-08).
    slots: std::sync::Mutex<HashMap<String, (u32, Arc<Semaphore>)>>,
    /// Cached budget verdicts (CO-01): key -> (checked_at, enforcement).
    budget_cache: Arc<
        std::sync::Mutex<
            HashMap<
                String,
                (
                    std::time::Instant,
                    crate::services::usage_controls::budget::Enforcement,
                ),
            >,
        >,
    >,
    /// Next free request slot per throttled scope (CO-01).
    throttle_slots: Arc<std::sync::Mutex<HashMap<String, std::time::Instant>>>,
    /// Side-request router (PX-04/05): results are never persisted to the
    /// provider health table and breakers are throwaway.
    isolated: bool,
}

impl ProviderRouter {
    /// 创建新的供应商路由器
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            circuit_breakers: Arc::new(RwLock::new(HashMap::new())),
            limit_cache: Arc::new(std::sync::Mutex::new(HashMap::new())),
            latency: LatencyTracker::default(),
            sticky: std::sync::Mutex::new(HashMap::new()),
            slots: std::sync::Mutex::new(HashMap::new()),
            budget_cache: Arc::new(std::sync::Mutex::new(HashMap::new())),
            throttle_slots: Arc::new(std::sync::Mutex::new(HashMap::new())),
            isolated: false,
        }
    }

    /// A throwaway router for replay / shadow requests (PX-04/05): its
    /// breakers, pins and slots are private and results never reach the
    /// provider health table, so side traffic cannot affect routing.
    pub fn isolated(db: Arc<Database>) -> Self {
        Self {
            isolated: true,
            ..Self::new(db)
        }
    }

    /// Whether `provider` could serve a request now: breaker available and
    /// no spend limit / blocking budget hit (PX-02 routing targets).
    pub async fn is_routable(&self, provider: &Provider, app_type: &str) -> bool {
        if self.provider_over_limit(provider, app_type)
            || !self
                .budget_enforcement(provider, app_type)
                .blocked_by
                .is_empty()
        {
            return false;
        }
        self.get_or_create_circuit_breaker(&format!("{app_type}:{}", provider.id))
            .await
            .is_available()
            .await
    }

    /// Upper bound of remembered sticky sessions (oldest are evicted).
    const STICKY_MAX_ENTRIES: usize = 10_000;

    /// Record a time-to-first-byte sample for `provider_id` (PX-06).
    pub fn record_latency(&self, provider_id: &str, app_type: &str, ttfb: Duration) {
        self.latency
            .record(&format!("{app_type}:{provider_id}"), ttfb);
    }

    /// Record a latency sample by breaker key `app:provider_id` (health probe).
    pub fn record_latency_by_key(&self, key: &str, ttfb: Duration) {
        self.latency.record(key, ttfb);
    }

    /// Current EWMA TTFB in milliseconds.
    pub fn latency_ewma_ms(&self, provider_id: &str, app_type: &str) -> Option<f64> {
        self.latency.get(&format!("{app_type}:{provider_id}"))
    }

    /// Pin a session to the provider that just served it (PX-07).
    pub fn pin_session(&self, app_type: &str, session_key: &str, provider_id: &str) {
        let mut map = self.sticky.lock().unwrap_or_else(|e| e.into_inner());
        let key = format!("{app_type}:{session_key}");
        if map.len() >= Self::STICKY_MAX_ENTRIES && !map.contains_key(&key) {
            if let Some(oldest) = map
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
        }
        map.insert(key, (provider_id.to_string(), Instant::now()));
    }

    /// Provider a session is pinned to, if the pin is younger than `ttl`.
    pub fn pinned_provider(
        &self,
        app_type: &str,
        session_key: &str,
        ttl: Duration,
    ) -> Option<String> {
        let key = format!("{app_type}:{session_key}");
        let mut map = self.sticky.lock().unwrap_or_else(|e| e.into_inner());
        match map.get(&key) {
            Some((id, at)) if at.elapsed() < ttl => Some(id.clone()),
            Some(_) => {
                map.remove(&key);
                None
            }
            None => None,
        }
    }

    /// Park a provider after a rate-limit response (PX-01). Not a failure.
    pub async fn park_provider(&self, provider_id: &str, app_type: &str, duration: Duration) {
        let breaker = self
            .get_or_create_circuit_breaker(&format!("{app_type}:{provider_id}"))
            .await;
        breaker.park(duration);
        log::info!(
            "[{app_type}] provider {provider_id} rate limited; skipped for {}s",
            duration.as_secs()
        );
    }

    /// Take a concurrency slot on `provider_id` (PX-08). With a non-zero
    /// `wait`, block up to that long for a slot; otherwise fail fast.
    pub async fn acquire_slot(
        &self,
        provider_id: &str,
        app_type: &str,
        limit: Option<u32>,
        wait: Duration,
    ) -> SlotResult {
        let Some(limit) = limit.filter(|l| *l > 0) else {
            return SlotResult::Unlimited;
        };
        let key = format!("{app_type}:{provider_id}");
        let semaphore = {
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            match slots.get(&key) {
                Some((l, sem)) if *l == limit => sem.clone(),
                _ => {
                    // New or changed limit: permits of an old semaphore drain
                    // on their own.
                    let sem = Arc::new(Semaphore::new(limit as usize));
                    slots.insert(key, (limit, sem.clone()));
                    sem
                }
            }
        };
        let started = Instant::now();
        if let Ok(permit) = semaphore.clone().try_acquire_owned() {
            return SlotResult::Acquired {
                permit,
                waited: Duration::ZERO,
            };
        }
        if wait.is_zero() {
            return SlotResult::Saturated {
                waited: Duration::ZERO,
            };
        }
        match tokio::time::timeout(wait, semaphore.acquire_owned()).await {
            Ok(Ok(permit)) => SlotResult::Acquired {
                permit,
                waited: started.elapsed(),
            },
            _ => SlotResult::Saturated {
                waited: started.elapsed(),
            },
        }
    }

    /// Names of the queue providers and the earliest time one may become
    /// available again, for the all-down error (PX-14).
    pub async fn unavailable_summary(&self, app_type: &str) -> UnavailableSummary {
        let mut summary = UnavailableSummary::default();
        let providers = self.db.get_all_providers(app_type).unwrap_or_default();
        let queue = self.db.get_failover_queue(app_type).unwrap_or_default();
        let mut earliest: Option<u64> = None;
        for item in queue {
            let name = providers
                .get(&item.provider_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| item.provider_id.clone());
            summary.providers.push(name);
            let key = format!("{app_type}:{}", item.provider_id);
            let breaker = self.circuit_breakers.read().await.get(&key).cloned();
            if let Some(breaker) = breaker {
                let stats = breaker.get_stats().await;
                let parked = breaker.parked_remaining().map(|d| d.as_secs().max(1));
                let wait = match (stats.seconds_until_probe, parked) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
                if let Some(wait) = wait {
                    earliest = Some(earliest.map_or(wait, |e| e.min(wait)));
                }
            }
        }
        summary.retry_after_secs = earliest;
        summary
    }

    /// Budget enforcement for `provider` (CO-01), cached like spend limits.
    /// Without block/throttle budgets the database is not queried.
    fn budget_enforcement(
        &self,
        provider: &Provider,
        app_type: &str,
    ) -> crate::services::usage_controls::budget::Enforcement {
        use crate::services::usage_controls::budget;
        let key = format!("{app_type}:{}", provider.id);
        if let Ok(cache) = self.budget_cache.lock() {
            if let Some((at, verdict)) = cache.get(&key) {
                if at.elapsed() < Self::LIMIT_CACHE_TTL {
                    return verdict.clone();
                }
            }
        }
        let verdict =
            budget::enforcement_for(&self.db, app_type, &provider.id).unwrap_or_else(|e| {
                log::warn!("[{app_type}] budget check for {} failed: {e}", provider.id);
                budget::Enforcement::default()
            });
        if !verdict.blocked_by.is_empty() {
            log::warn!(
                "[{app_type}] provider {} blocked by budget(s): {}",
                provider.id,
                verdict.blocked_by.join(", ")
            );
        }
        if let Ok(mut cache) = self.budget_cache.lock() {
            cache.insert(key, (std::time::Instant::now(), verdict.clone()));
        }
        verdict
    }

    /// OB-01: session and project budgets of one request. Returns the names
    /// of exceeded blocking budgets; an exceeded throttle budget delays the
    /// request instead. Not cached: the next request of a session must see
    /// the spend of the previous one.
    pub async fn request_budget_gate(
        &self,
        app_type: &str,
        session_id: Option<&str>,
        project_id: Option<&str>,
    ) -> Result<(), Vec<String>> {
        use crate::services::usage_controls::budget;
        let verdict = budget::request_enforcement(&self.db, app_type, session_id, project_id)
            .unwrap_or_else(|e| {
                log::warn!("[{app_type}] session/project budget check failed: {e}");
                budget::Enforcement::default()
            });
        if !verdict.blocked_by.is_empty() {
            log::warn!(
                "[{app_type}] request blocked by budget(s): {}",
                verdict.blocked_by.join(", ")
            );
            return Err(verdict.blocked_by);
        }
        if verdict.throttle {
            let key = format!(
                "{app_type}:session={}:project={}",
                session_id.unwrap_or_default(),
                project_id.unwrap_or_default()
            );
            let wait = budget::reserve_throttle_slot(
                &self.throttle_slots,
                &key,
                budget::THROTTLE_INTERVAL,
                std::time::Instant::now(),
            );
            if !wait.is_zero() {
                log::info!("[{app_type}] session/project budget throttle: delaying {wait:?}");
                tokio::time::sleep(wait.min(std::time::Duration::from_secs(60))).await;
            }
        }
        Ok(())
    }

    /// How long a spend-limit verdict is reused before re-querying usage.
    const LIMIT_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(30);

    /// Whether `provider` has reached its daily or monthly spend limit
    /// (FEAT-02). Providers without limits never touch the database.
    fn provider_over_limit(&self, provider: &Provider, app_type: &str) -> bool {
        let has_limit = provider
            .meta
            .as_ref()
            .map(|m| {
                let set = |v: &Option<String>| {
                    v.as_deref()
                        .map(str::trim)
                        .is_some_and(|s| !s.is_empty() && s.parse::<f64>().is_ok())
                };
                set(&m.limit_daily_usd) || set(&m.limit_monthly_usd)
            })
            .unwrap_or(false);
        if !has_limit {
            return false;
        }

        let key = format!("{app_type}:{}", provider.id);
        if let Ok(cache) = self.limit_cache.lock() {
            if let Some((at, exceeded)) = cache.get(&key) {
                if at.elapsed() < Self::LIMIT_CACHE_TTL {
                    return *exceeded;
                }
            }
        }

        let exceeded = match self.db.check_provider_limits(&provider.id, app_type) {
            Ok(status) => status.daily_exceeded || status.monthly_exceeded,
            Err(e) => {
                log::warn!("[{app_type}] 检查供应商 {} 限额失败: {e}", provider.id);
                false
            }
        };
        if exceeded {
            log::warn!("[{app_type}] 供应商 {} 已达到消费限额，跳过", provider.id);
        }
        let newly_exceeded = if let Ok(mut cache) = self.limit_cache.lock() {
            let was_exceeded = cache.get(&key).is_some_and(|(_, e)| *e);
            cache.insert(key, (std::time::Instant::now(), exceeded));
            exceeded && !was_exceeded
        } else {
            false
        };
        if newly_exceeded {
            // FEAT-15: report once per transition, not on every request.
            crate::services::activity::record(
                &self.db,
                crate::services::activity::ActivityKind::LimitReached,
                Some(app_type),
                serde_json::json!({
                    "providerId": provider.id,
                    "providerName": provider.name,
                }),
            );
        }
        exceeded
    }

    /// Forget cached limit verdicts (e.g. after the user edits a limit).
    pub fn invalidate_limit_cache(&self) {
        if let Ok(mut cache) = self.limit_cache.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = self.budget_cache.lock() {
            cache.clear();
        }
    }

    /// 选择可用的供应商（支持故障转移）
    ///
    /// 返回按优先级排序的可用供应商列表：
    /// - 故障转移关闭时：仅返回当前供应商
    /// - 故障转移开启时：仅使用故障转移队列，按队列顺序依次尝试（P1 → P2 → ...）
    pub async fn select_providers(&self, app_type: &str) -> Result<Vec<Provider>, AppError> {
        let policy = FailoverPolicy::load(&self.db, app_type);
        self.select_providers_with(app_type, &policy, None).await
    }

    /// [`Self::select_providers`] with an explicit policy and an optional
    /// sticky-session key. With failover on, the healthy queue is ordered by
    /// the balancing strategy (PX-06), a pinned session moves its provider to
    /// the front (PX-07) and the emergency provider, if any, is appended as
    /// the last resort (PX-14).
    pub async fn select_providers_with(
        &self,
        app_type: &str,
        policy: &FailoverPolicy,
        sticky_key: Option<&str>,
    ) -> Result<Vec<Provider>, AppError> {
        self.select_providers_inner(app_type, policy, sticky_key, true)
            .await
    }

    /// RT-06: the same selection without side effects (no budget throttle
    /// delay), for the routing simulator.
    pub async fn select_providers_dry_run(
        &self,
        app_type: &str,
        policy: &FailoverPolicy,
        sticky_key: Option<&str>,
    ) -> Result<Vec<Provider>, AppError> {
        self.select_providers_inner(app_type, policy, sticky_key, false)
            .await
    }

    /// RT-06: why a provider is not among the healthy candidates (`None` =
    /// it is available). Reads state only.
    pub async fn unavailable_reason(
        &self,
        provider: &Provider,
        app_type: &str,
    ) -> Option<&'static str> {
        if self.provider_over_limit(provider, app_type) {
            return Some("spend_limit");
        }
        if !self
            .budget_enforcement(provider, app_type)
            .blocked_by
            .is_empty()
        {
            return Some("budget");
        }
        let breaker = self
            .get_or_create_circuit_breaker(&format!("{app_type}:{}", provider.id))
            .await;
        if !breaker.is_available().await {
            return Some("circuit_open");
        }
        None
    }

    /// RT-01/RT-02: filter an explicit chain (a passthrough provider and its
    /// fallbacks) by spend limits, blocking budgets and breakers, keeping its
    /// order. A single provider skips the breaker, like failover-off routing.
    pub async fn select_chain(
        &self,
        app_type: &str,
        chain: Vec<Provider>,
    ) -> Result<Vec<Provider>, AppError> {
        let total = chain.len();
        let single = total == 1;
        let mut result = Vec::new();
        let mut over_limit = Vec::new();
        let mut circuit_open = 0usize;
        for provider in chain {
            if self.provider_over_limit(&provider, app_type)
                || !self
                    .budget_enforcement(&provider, app_type)
                    .blocked_by
                    .is_empty()
            {
                over_limit.push(provider.name.clone());
                continue;
            }
            if !single
                && !self
                    .get_or_create_circuit_breaker(&format!("{app_type}:{}", provider.id))
                    .await
                    .is_available()
                    .await
            {
                circuit_open += 1;
                continue;
            }
            result.push(provider);
        }
        if result.is_empty() {
            if !over_limit.is_empty() {
                return Err(AppError::ProviderLimitExceeded(over_limit.join(", ")));
            }
            if total > 0 && circuit_open == total {
                return Err(AppError::AllProvidersCircuitOpen);
            }
            return Err(AppError::NoProvidersConfigured);
        }
        if self.budget_enforcement(&result[0], app_type).throttle {
            let wait = crate::services::usage_controls::budget::reserve_throttle_slot(
                &self.throttle_slots,
                app_type,
                crate::services::usage_controls::budget::THROTTLE_INTERVAL,
                std::time::Instant::now(),
            );
            if !wait.is_zero() {
                tokio::time::sleep(wait.min(std::time::Duration::from_secs(60))).await;
            }
        }
        Ok(result)
    }

    async fn select_providers_inner(
        &self,
        app_type: &str,
        policy: &FailoverPolicy,
        sticky_key: Option<&str>,
        throttle: bool,
    ) -> Result<Vec<Provider>, AppError> {
        let mut result = Vec::new();
        let mut total_providers = 0usize;
        let mut circuit_open_count = 0usize;
        let mut over_limit: Vec<String> = Vec::new();

        // 检查该应用的自动故障转移开关是否开启（从 proxy_config 表读取）
        let auto_failover_enabled = match self.db.get_proxy_config_for_app(app_type).await {
            Ok(config) => config.auto_failover_enabled,
            Err(e) => {
                log::error!("[{app_type}] 读取 proxy_config 失败: {e}，默认禁用故障转移");
                false
            }
        };

        if auto_failover_enabled {
            // 故障转移开启：仅按队列顺序依次尝试（P1 → P2 → ...）
            let all_providers = self.db.get_all_providers(app_type)?;

            // 使用 DAO 返回的排序结果，确保和前端展示一致
            let ordered_ids: Vec<String> = self
                .db
                .get_failover_queue(app_type)?
                .into_iter()
                .map(|item| item.provider_id)
                .collect();

            total_providers = ordered_ids.len();

            for provider_id in ordered_ids {
                let Some(provider) = all_providers.get(&provider_id).cloned() else {
                    continue;
                };

                if self.provider_over_limit(&provider, app_type)
                    || !self
                        .budget_enforcement(&provider, app_type)
                        .blocked_by
                        .is_empty()
                {
                    over_limit.push(provider.name.clone());
                    continue;
                }

                let circuit_key = format!("{app_type}:{}", provider.id);
                let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;

                if breaker.is_available().await {
                    result.push(provider);
                } else {
                    circuit_open_count += 1;
                }
            }

            result = self.order_by_strategy(app_type, policy, result);

            if policy.sticky_sessions {
                if let Some(key) = sticky_key {
                    let ttl = Duration::from_secs(policy.sticky_ttl_seconds);
                    if let Some(pinned) = self.pinned_provider(app_type, key, ttl) {
                        if let Some(pos) = result.iter().position(|p| p.id == pinned) {
                            let p = result.remove(pos);
                            result.insert(0, p);
                        }
                    }
                }
            }

            if let Some(emergency_id) = policy.emergency_provider_id.as_deref() {
                if !result.iter().any(|p| p.id == emergency_id) {
                    if let Some(emergency) = all_providers.get(emergency_id).cloned() {
                        if result.is_empty() {
                            log::warn!(
                                "[{app_type}] [PX-14] 所有供应商不可用，使用应急供应商 {}",
                                emergency.name
                            );
                        }
                        result.push(emergency);
                    }
                }
            }
        } else {
            // 故障转移关闭：仅使用当前供应商，跳过熔断器检查
            let current_id = AppType::from_str(app_type)
                .ok()
                .and_then(|app_enum| {
                    crate::settings::get_effective_current_provider(&self.db, &app_enum)
                        .ok()
                        .flatten()
                })
                .or_else(|| self.db.get_current_provider(app_type).ok().flatten());

            if let Some(current_id) = current_id {
                if let Some(current) = self.db.get_provider_by_id(&current_id, app_type)? {
                    total_providers = 1;
                    if self.provider_over_limit(&current, app_type)
                        || !self
                            .budget_enforcement(&current, app_type)
                            .blocked_by
                            .is_empty()
                    {
                        over_limit.push(current.name.clone());
                    } else {
                        result.push(current);
                    }
                }
            }
        }

        if result.is_empty() {
            if !over_limit.is_empty() && over_limit.len() + circuit_open_count == total_providers {
                return Err(AppError::ProviderLimitExceeded(over_limit.join(", ")));
            }
            if total_providers > 0 && circuit_open_count == total_providers {
                log::warn!("[{app_type}] [FO-004] 所有供应商均已熔断");
                return Err(AppError::AllProvidersCircuitOpen);
            } else {
                log::warn!("[{app_type}] [FO-005] 未配置供应商");
                return Err(AppError::NoProvidersConfigured);
            }
        }

        // CO-01: exceeded throttle budgets space requests out.
        if throttle && self.budget_enforcement(&result[0], app_type).throttle {
            let wait = crate::services::usage_controls::budget::reserve_throttle_slot(
                &self.throttle_slots,
                app_type,
                crate::services::usage_controls::budget::THROTTLE_INTERVAL,
                std::time::Instant::now(),
            );
            if !wait.is_zero() {
                log::info!("[{app_type}] budget throttle: delaying request by {wait:?}");
                tokio::time::sleep(wait.min(std::time::Duration::from_secs(60))).await;
            }
        }

        Ok(result)
    }

    /// Apply the balancing strategy to the healthy candidates (PX-06).
    fn order_by_strategy(
        &self,
        app_type: &str,
        policy: &FailoverPolicy,
        providers: Vec<Provider>,
    ) -> Vec<Provider> {
        if providers.len() < 2 {
            return providers;
        }
        match policy.balancing {
            BalancingStrategy::Ordered => providers,
            BalancingStrategy::Weighted => {
                let mut rng = balancing::Rng::from_entropy();
                balancing::weighted_order(providers, |p| policy.weight_of(&p.id), &mut rng)
            }
            BalancingStrategy::Fastest => {
                balancing::fastest_order(providers, |p| self.latency_ewma_ms(&p.id, app_type))
            }
        }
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
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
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
        if self.isolated {
            return Ok(());
        }
        // 1. 按应用独立获取熔断器配置
        // Same default source as the breaker itself (PRX-08).
        let failure_threshold = match self.db.get_proxy_config_for_app(app_type).await {
            Ok(app_config) => app_config.circuit_failure_threshold,
            Err(_) => CircuitBreakerConfig::default().failure_threshold,
        };

        // 2. 更新熔断器状态
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;

        if success {
            breaker.record_success(used_half_open_permit).await;
        } else {
            let was_open = breaker.get_state().await == CircuitState::Open;
            breaker.record_failure(used_half_open_permit).await;
            if !was_open && breaker.get_state().await == CircuitState::Open {
                // FEAT-15: a breaker tripped.
                let provider_name = self
                    .db
                    .get_provider_by_id(provider_id, app_type)
                    .ok()
                    .flatten()
                    .map(|p| p.name);
                crate::services::activity::record(
                    &self.db,
                    crate::services::activity::ActivityKind::BreakerOpened,
                    Some(app_type),
                    serde_json::json!({
                        "providerId": provider_id,
                        "providerName": provider_name,
                        "error": error_msg,
                    }),
                );
            }
        }

        // 3. 更新数据库健康状态（使用配置的阈值）
        self.db
            .update_provider_health_with_threshold(
                provider_id,
                app_type,
                success,
                error_msg.clone(),
                failure_threshold,
            )
            .await?;

        Ok(())
    }

    /// 重置熔断器（手动恢复）
    pub async fn reset_circuit_breaker(&self, circuit_key: &str) {
        let breakers = self.circuit_breakers.read().await;
        if let Some(breaker) = breakers.get(circuit_key) {
            breaker.reset().await;
        }
    }

    /// 重置指定供应商的熔断器
    pub async fn reset_provider_breaker(&self, provider_id: &str, app_type: &str) {
        let circuit_key = format!("{app_type}:{provider_id}");
        self.reset_circuit_breaker(&circuit_key).await;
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
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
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
        let prefix = format!("{app_type}:");
        let breakers = self.circuit_breakers.read().await;
        for (key, breaker) in breakers.iter() {
            if key.starts_with(&prefix) {
                breaker.update_config(config.clone()).await;
            }
        }
    }

    /// Keys (`app:provider_id`) of breakers that are currently Open.
    /// State of every breaker created so far, keyed `app:provider_id` (PX-12).
    pub async fn breaker_states(&self) -> Vec<(String, CircuitState)> {
        let breakers = self.circuit_breakers.read().await;
        let mut out = Vec::with_capacity(breakers.len());
        for (key, breaker) in breakers.iter() {
            out.push((key.clone(), breaker.get_state().await));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub async fn open_breaker_keys(&self) -> Vec<String> {
        let breakers = self.circuit_breakers.read().await;
        let mut keys = Vec::new();
        for (key, breaker) in breakers.iter() {
            if breaker.get_stats().await.state == crate::proxy::circuit_breaker::CircuitState::Open
            {
                keys.push(key.clone());
            }
        }
        keys
    }

    /// Report a successful active probe for `key` (FEAT-03).
    pub async fn record_probe_success(&self, key: &str) -> bool {
        let breaker = self.circuit_breakers.read().await.get(key).cloned();
        match breaker {
            Some(b) => b.probe_succeeded().await,
            None => false,
        }
    }

    /// 获取熔断器状态
    pub async fn get_circuit_breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<crate::proxy::circuit_breaker::CircuitBreakerStats> {
        let circuit_key = format!("{app_type}:{provider_id}");
        let breakers = self.circuit_breakers.read().await;

        if let Some(breaker) = breakers.get(&circuit_key) {
            Some(breaker.get_stats().await)
        } else {
            None
        }
    }

    /// 获取或创建熔断器
    async fn get_or_create_circuit_breaker(&self, key: &str) -> Arc<CircuitBreaker> {
        // 先尝试读锁获取
        {
            let breakers = self.circuit_breakers.read().await;
            if let Some(breaker) = breakers.get(key) {
                return breaker.clone();
            }
        }

        // 从 key 中提取 app_type (格式: "app_type:provider_id")
        let app_type = key.split(':').next().unwrap_or("claude");

        // Load the config BEFORE taking the write lock: holding the map lock
        // across a DB await would block every request on every provider
        // (PRX-06/PRX-08).
        let config = match self.db.get_proxy_config_for_app(app_type).await {
            Ok(app_config) => CircuitBreakerConfig::from(&app_config),
            Err(_) => CircuitBreakerConfig::default(),
        };

        let mut breakers = self.circuit_breakers.write().await;

        // 双重检查，防止竞争条件
        if let Some(breaker) = breakers.get(key) {
            return breaker.clone();
        }

        let breaker = Arc::new(CircuitBreaker::new(config));
        breakers.insert(key.to_string(), breaker.clone());

        breaker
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
        _dir: TempDir,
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
                _dir: dir,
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

    /// Three queue providers with failover on; returns the router.
    async fn three_provider_router(db: &Arc<Database>) -> ProviderRouter {
        for id in ["a", "b", "c"] {
            let p = Provider::with_id(id.to_string(), id.to_uppercase(), json!({}), None);
            db.save_provider("claude", &p).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        config.circuit_failure_threshold = 1;
        db.update_proxy_config_for_app(config).await.unwrap();
        ProviderRouter::new(db.clone())
    }

    /// PX-06: weighted balancing still drops providers with an open breaker
    /// or a rate-limit park, and spreads the rest by weight.
    #[tokio::test]
    #[serial]
    async fn weighted_strategy_respects_breakers_and_parks() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = three_provider_router(&db).await;
        router
            .record_result("a", "claude", false, false, Some("down".into()))
            .await
            .unwrap();
        router
            .park_provider("c", "claude", Duration::from_secs(60))
            .await;
        let policy = FailoverPolicy {
            balancing: BalancingStrategy::Weighted,
            weights: [("a".to_string(), 100), ("b".to_string(), 1)]
                .into_iter()
                .collect(),
            ..Default::default()
        };
        for _ in 0..50 {
            let ids: Vec<String> = router
                .select_providers_with("claude", &policy, None)
                .await
                .unwrap()
                .into_iter()
                .map(|p| p.id)
                .collect();
            assert_eq!(ids, vec!["b".to_string()]);
        }
    }

    /// PX-06: `fastest` orders by EWMA TTFB; unmeasured keep queue order.
    #[tokio::test]
    #[serial]
    async fn fastest_strategy_orders_by_latency_ewma() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = three_provider_router(&db).await;
        router.record_latency("a", "claude", Duration::from_millis(900));
        router.record_latency("c", "claude", Duration::from_millis(100));
        let policy = FailoverPolicy {
            balancing: BalancingStrategy::Fastest,
            ..Default::default()
        };
        let ids: Vec<String> = router
            .select_providers_with("claude", &policy, None)
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, vec!["c", "a", "b"]);

        // A slow sample moves `c` behind `a` once its EWMA overtakes.
        for _ in 0..10 {
            router.record_latency("c", "claude", Duration::from_millis(3000));
        }
        let first = router
            .select_providers_with("claude", &policy, None)
            .await
            .unwrap()[0]
            .id
            .clone();
        assert_eq!(first, "a");
    }

    /// PX-07: a pin moves its provider to the front only while it is valid.
    #[tokio::test]
    #[serial]
    async fn sticky_pin_moves_provider_first_until_ttl_or_breaker() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = three_provider_router(&db).await;
        let policy = FailoverPolicy {
            sticky_sessions: true,
            ..Default::default()
        };
        router.pin_session("claude", "s1", "c");
        let first = |providers: Vec<Provider>| providers[0].id.clone();
        assert_eq!(
            first(
                router
                    .select_providers_with("claude", &policy, Some("s1"))
                    .await
                    .unwrap()
            ),
            "c"
        );
        assert_eq!(
            first(
                router
                    .select_providers_with("claude", &policy, Some("other"))
                    .await
                    .unwrap()
            ),
            "a"
        );
        // Expired pin.
        assert!(router
            .pinned_provider("claude", "s1", Duration::ZERO)
            .is_none());
        // An unhealthy pinned provider is not forced: failover still applies.
        router.pin_session("claude", "s1", "c");
        router
            .record_result("c", "claude", false, false, Some("down".into()))
            .await
            .unwrap();
        assert_eq!(
            first(
                router
                    .select_providers_with("claude", &policy, Some("s1"))
                    .await
                    .unwrap()
            ),
            "a"
        );
    }

    /// PX-14: the emergency provider is appended last and used alone when
    /// every queue provider is down.
    #[tokio::test]
    #[serial]
    async fn emergency_provider_is_last_resort() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = three_provider_router(&db).await;
        let e = Provider::with_id("e".into(), "E".into(), json!({}), None);
        db.save_provider("claude", &e).unwrap();
        let policy = FailoverPolicy {
            emergency_provider_id: Some("e".into()),
            ..Default::default()
        };
        let ids: Vec<String> = router
            .select_providers_with("claude", &policy, None)
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, vec!["a", "b", "c", "e"]);

        for id in ["a", "b", "c"] {
            router
                .record_result(id, "claude", false, false, Some("down".into()))
                .await
                .unwrap();
        }
        assert!(matches!(
            router
                .select_providers_with("claude", &FailoverPolicy::default(), None)
                .await,
            Err(AppError::AllProvidersCircuitOpen)
        ));
        let ids: Vec<String> = router
            .select_providers_with("claude", &policy, None)
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, vec!["e"]);

        let summary = router.unavailable_summary("claude").await;
        assert_eq!(summary.providers, vec!["A", "B", "C"]);
        assert!(summary.retry_after_secs.is_some());
    }

    /// PX-08: slots are limited per provider and released with the permit.
    #[tokio::test]
    async fn concurrency_slots_limit_and_release() {
        let db = Arc::new(Database::memory().unwrap());
        let router = ProviderRouter::new(db);
        let take = |r: SlotResult| match r {
            SlotResult::Acquired { permit, .. } => Some(permit),
            _ => None,
        };
        assert!(matches!(
            router
                .acquire_slot("a", "claude", None, Duration::ZERO)
                .await,
            SlotResult::Unlimited
        ));
        let p1 = take(
            router
                .acquire_slot("a", "claude", Some(2), Duration::ZERO)
                .await,
        );
        let p2 = take(
            router
                .acquire_slot("a", "claude", Some(2), Duration::ZERO)
                .await,
        );
        assert!(p1.is_some() && p2.is_some());
        assert!(matches!(
            router
                .acquire_slot("a", "claude", Some(2), Duration::ZERO)
                .await,
            SlotResult::Saturated { .. }
        ));
        drop(p1);
        let waited = router
            .acquire_slot("a", "claude", Some(2), Duration::from_millis(50))
            .await;
        assert!(matches!(waited, SlotResult::Acquired { .. }));
    }
}
