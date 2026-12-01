//! 供应商路由器模块
//!
//! 负责选择和管理代理目标供应商，实现智能故障转移

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::circuit_breaker::{
    AllowResult, CircuitBreaker, CircuitBreakerConfig, CircuitBreakerStats, HalfOpenPermit,
};
use crate::proxy::types::{
    AppProxyConfig, CopilotOptimizerConfig, OptimizerConfig, ProviderHealth, RectifierConfig,
};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// PERF-07: provider health rows are written at most this often.
pub(crate) const HEALTH_FLUSH_INTERVAL: Duration = Duration::from_secs(1);

/// FEAT-11: `AppError::Localized` key for a request refused because every
/// candidate provider reached its spend limit (mapped to HTTP 429).
pub(crate) const SPEND_LIMIT_ERROR_KEY: &str = "proxy.spend_limit_reached";

fn spend_limit_message(
    provider: &Provider,
    reached: crate::services::usage_stats::LimitReached,
) -> String {
    use crate::services::usage_stats::LimitReached;
    match reached {
        LimitReached::Daily { spent, limit } => crate::tr!(
            "proxyError.dailyLimitReached",
            provider = provider.name,
            spent = format!("{spent:.2}"),
            limit = format!("{limit:.2}")
        ),
        LimitReached::Monthly { spent, limit } => crate::tr!(
            "proxyError.monthlyLimitReached",
            provider = provider.name,
            spent = format!("{spent:.2}"),
            limit = format!("{limit:.2}")
        ),
    }
}

/// PERF-04: everything the proxy reads from the database to route and account
/// for one request of an app, read once and reused while the database's
/// routing generation (and the device-local current provider) are unchanged.
#[derive(Debug)]
pub struct AppRoutingSnapshot {
    generation: u64,
    /// Device-local current provider id the snapshot was built for.
    local_current: Option<String>,
    pub app_config: AppProxyConfig,
    pub rectifier_config: RectifierConfig,
    pub optimizer_config: OptimizerConfig,
    pub copilot_optimizer_config: CopilotOptimizerConfig,
    /// Ordered failover queue when auto failover is on, otherwise the current
    /// provider alone (or nothing).
    providers: Arc<Vec<Provider>>,
    /// Whether auto failover is on for the app.
    failover_enabled: bool,
    /// Global pricing defaults (`claude-desktop` inherits Claude's).
    pub default_cost_multiplier: String,
    pub default_pricing_source: String,
}

impl AppRoutingSnapshot {
    /// A provider this snapshot routes to, by id.
    pub fn provider(&self, id: &str) -> Option<&Provider> {
        self.providers.iter().find(|p| p.id == id)
    }
}

/// Device-local current provider id for `app_type` (an in-memory settings read).
fn local_current_provider(app_type: &str) -> Option<String> {
    AppType::from_str(app_type)
        .ok()
        .and_then(|app| crate::settings::get_current_provider(&app))
}

/// Read one app's routing snapshot (blocking; run through `run_blocking`).
fn load_snapshot(
    db: &Database,
    app_type: &str,
    generation: u64,
    local_current: Option<String>,
) -> Result<AppRoutingSnapshot, AppError> {
    let app_config = db.proxy_config_for_app_blocking(app_type)?;
    let rectifier_config = db.get_rectifier_config().unwrap_or_default();
    let optimizer_config = db.get_optimizer_config().unwrap_or_default();
    let copilot_optimizer_config = db.get_copilot_optimizer_config().unwrap_or_default();

    let failover_enabled = app_config.auto_failover_enabled;
    let providers = if failover_enabled {
        let mut all_providers = db.get_all_providers(app_type)?;
        // 使用 DAO 返回的排序结果，确保和前端展示一致
        db.get_failover_queue(app_type)?
            .into_iter()
            .filter_map(|item| all_providers.shift_remove(&item.provider_id))
            .collect()
    } else {
        // 故障转移关闭：仅使用当前供应商
        let current_id = AppType::from_str(app_type)
            .ok()
            .and_then(|app_enum| {
                crate::settings::get_effective_current_provider(db, &app_enum)
                    .ok()
                    .flatten()
            })
            .or_else(|| db.get_current_provider(app_type).ok().flatten());
        match current_id {
            Some(id) => db.get_provider_by_id(&id, app_type)?.into_iter().collect(),
            None => Vec::new(),
        }
    };

    // Claude Desktop 网关没有独立的全局计费配置，全局默认继承 claude。
    let pricing_app = crate::apps::pricing_defaults_app(app_type);
    let default_cost_multiplier = db
        .default_cost_multiplier_blocking(pricing_app)
        .unwrap_or_else(|e| {
            log::warn!("[USG-003] 获取默认倍率失败 (app_type={app_type}): {e}");
            "1".to_string()
        });
    let default_pricing_source = db
        .pricing_model_source_blocking(pricing_app)
        .unwrap_or_else(|e| {
            log::warn!("[USG-003] 获取默认计费模式失败 (app_type={app_type}): {e}");
            crate::database::PRICING_SOURCE_RESPONSE.to_string()
        });

    Ok(AppRoutingSnapshot {
        generation,
        local_current,
        app_config,
        rectifier_config,
        optimizer_config,
        copilot_optimizer_config,
        providers: Arc::new(providers),
        failover_enabled,
        default_cost_multiplier,
        default_pricing_source,
    })
}

/// PERF-07: provider health kept in memory and flushed in batches.
#[derive(Default)]
struct HealthTracker {
    entries: std::sync::Mutex<HashMap<(String, String), HealthEntry>>,
    flush_scheduled: AtomicBool,
    last_flush: std::sync::Mutex<Option<Instant>>,
    writes: AtomicU64,
    /// Held while a flush takes and writes rows, and while health is cleared.
    flush_lock: std::sync::Mutex<()>,
}

struct HealthEntry {
    row: ProviderHealth,
    dirty: bool,
}

impl HealthTracker {
    fn lock_entries(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), HealthEntry>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn record(
        &self,
        provider_id: &str,
        app_type: &str,
        success: bool,
        error_msg: Option<String>,
        failure_threshold: u32,
    ) {
        let now = chrono::Utc::now().to_rfc3339();
        let mut entries = self.lock_entries();
        let entry = entries
            .entry((app_type.to_string(), provider_id.to_string()))
            .or_insert_with(|| HealthEntry {
                row: ProviderHealth {
                    provider_id: provider_id.to_string(),
                    app_type: app_type.to_string(),
                    is_healthy: true,
                    consecutive_failures: 0,
                    last_success_at: None,
                    last_failure_at: None,
                    last_error: None,
                    updated_at: now.clone(),
                },
                dirty: false,
            });
        let row = &mut entry.row;
        if success {
            row.consecutive_failures = 0;
            row.is_healthy = true;
            row.last_success_at = Some(now.clone());
        } else {
            row.consecutive_failures = row.consecutive_failures.saturating_add(1);
            row.is_healthy = row.consecutive_failures < failure_threshold;
            row.last_failure_at = Some(now.clone());
        }
        row.last_error = error_msg;
        row.updated_at = now;
        entry.dirty = true;
    }

    fn take_dirty(&self) -> Vec<ProviderHealth> {
        let mut entries = self.lock_entries();
        entries
            .values_mut()
            .filter(|e| e.dirty)
            .map(|e| {
                e.dirty = false;
                e.row.clone()
            })
            .collect()
    }

    fn has_dirty(&self) -> bool {
        self.lock_entries().values().any(|e| e.dirty)
    }

    fn reset(&self, provider_id: &str, app_type: &str) {
        self.lock_entries()
            .remove(&(app_type.to_string(), provider_id.to_string()));
    }

    fn lock_flush(&self) -> std::sync::MutexGuard<'_, ()> {
        self.flush_lock.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// PERF-07: forget the in-memory health of one app (or every app) and
    /// delete its rows, atomically with respect to a flush (blocking).
    fn clear(&self, db: &Database, app_type: Option<&str>) -> Result<(), AppError> {
        let _flush = self.lock_flush();
        self.lock_entries()
            .retain(|(app, _), _| app_type.is_some_and(|cleared| cleared != app));
        match app_type {
            Some(app) => db.clear_provider_health_for_app(app),
            None => db.clear_all_provider_health(),
        }
    }

    #[cfg(test)]
    fn get(&self, provider_id: &str, app_type: &str) -> Option<ProviderHealth> {
        self.lock_entries()
            .get(&(app_type.to_string(), provider_id.to_string()))
            .map(|e| e.row.clone())
    }

    /// Schedule a flush unless one is pending; writes happen at most once per
    /// [`HEALTH_FLUSH_INTERVAL`].
    fn schedule_flush(self: &Arc<Self>, db: &Arc<Database>) {
        if self.flush_scheduled.swap(true, Ordering::AcqRel) {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            self.flush_scheduled.store(false, Ordering::Release);
            return;
        };
        let (tracker, db) = (self.clone(), db.clone());
        handle.spawn(async move {
            loop {
                let wait = tracker
                    .last_flush
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .map(|at| HEALTH_FLUSH_INTERVAL.saturating_sub(at.elapsed()))
                    .unwrap_or(Duration::ZERO);
                if !wait.is_zero() {
                    tokio::time::sleep(wait).await;
                }
                // Taking the rows and writing them happen under `flush_lock`,
                // so a concurrent `clear` can never be overwritten by rows
                // taken before it (PERF-07).
                let flushing = tracker.clone();
                let result = db
                    .run_blocking(move |db| {
                        let _flush = flushing.lock_flush();
                        let rows = flushing.take_dirty();
                        if rows.is_empty() {
                            return Ok(false);
                        }
                        *flushing
                            .last_flush
                            .lock()
                            .unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
                        flushing.writes.fetch_add(1, Ordering::Relaxed);
                        db.write_provider_health_batch(&rows).map(|()| true)
                    })
                    .await;
                if let Err(e) = result {
                    log::warn!("更新供应商健康状态失败: {e}");
                }
                tracker.flush_scheduled.store(false, Ordering::Release);
                // A result recorded after `take_dirty` saw the flag still set;
                // pick it up here instead of losing it.
                if !tracker.has_dirty() || tracker.flush_scheduled.swap(true, Ordering::AcqRel) {
                    break;
                }
            }
        });
    }
}

/// 供应商路由器
pub struct ProviderRouter {
    /// 数据库连接
    db: Arc<Database>,
    /// 熔断器管理器 - key 格式: "app_type:provider_id"
    circuit_breakers: Arc<RwLock<HashMap<String, Arc<CircuitBreaker>>>>,
    /// PERF-04: per-app routing snapshots.
    snapshots: std::sync::RwLock<HashMap<String, Arc<AppRoutingSnapshot>>>,
    /// PERF-07: in-memory provider health.
    health: Arc<HealthTracker>,
}

impl ProviderRouter {
    /// 创建新的供应商路由器
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            circuit_breakers: Arc::new(RwLock::new(HashMap::new())),
            snapshots: std::sync::RwLock::new(HashMap::new()),
            health: Arc::new(HealthTracker::default()),
        }
    }

    /// PERF-04: the app's routing snapshot — cached while the database's
    /// routing generation and the device-local current provider are
    /// unchanged; on a miss it is read on the blocking pool.
    pub async fn snapshot(&self, app_type: &str) -> Result<Arc<AppRoutingSnapshot>, AppError> {
        let generation = self.db.routing_generation();
        let local_current = local_current_provider(app_type);
        let cached = self.snapshots.read().ok().and_then(|c| {
            c.get(app_type)
                .filter(|s| {
                    s.generation == generation
                        && (s.failover_enabled || s.local_current == local_current)
                })
                .cloned()
        });
        if let Some(snapshot) = cached {
            return Ok(snapshot);
        }
        let app = app_type.to_string();
        let snapshot = Arc::new(
            self.db
                .run_blocking(move |db| load_snapshot(db, &app, generation, local_current))
                .await?,
        );
        if let Ok(mut cache) = self.snapshots.write() {
            cache.insert(app_type.to_string(), snapshot.clone());
        }
        Ok(snapshot)
    }

    /// PERF-04: cost multiplier and pricing-model source for a usage row,
    /// from the cached snapshot when it holds the provider; otherwise read
    /// from the database as before.
    pub async fn resolve_pricing(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> (rust_decimal::Decimal, String) {
        if let Ok(snapshot) = self.snapshot(app_type).await {
            if let Some(provider) = snapshot.provider(provider_id) {
                return crate::proxy::usage::logger::pricing_from_parts(
                    provider_id,
                    app_type,
                    Some(provider),
                    &snapshot.default_cost_multiplier,
                    &snapshot.default_pricing_source,
                );
            }
        }
        crate::proxy::usage::logger::UsageLogger::new(&self.db)
            .resolve_pricing_config(provider_id, app_type)
            .await
    }

    /// 选择可用的供应商（支持故障转移）
    ///
    /// 返回按优先级排序的可用供应商列表：
    /// - 故障转移关闭时：仅返回当前供应商
    /// - 故障转移开启时：仅使用故障转移队列，按队列顺序依次尝试（P1 → P2 → ...）
    pub async fn select_providers(&self, app_type: &str) -> Result<Arc<Vec<Provider>>, AppError> {
        let snapshot = self.snapshot(app_type).await?;
        let total_providers = snapshot.providers.len();

        let result = if snapshot.failover_enabled {
            // 故障转移开启：仅按队列顺序依次尝试，跳过熔断中的供应商
            let mut available = Vec::with_capacity(total_providers);
            for (index, provider) in snapshot.providers.iter().enumerate() {
                let breaker = self.breaker_for(app_type, &provider.id).await;
                available.push((index, breaker.is_available().await));
            }
            if available.iter().all(|(_, ok)| *ok) {
                snapshot.providers.clone()
            } else {
                Arc::new(
                    available
                        .into_iter()
                        .filter(|(_, ok)| *ok)
                        .map(|(i, _)| snapshot.providers[i].clone())
                        .collect(),
                )
            }
        } else {
            // 故障转移关闭：仅使用当前供应商，跳过熔断器检查
            snapshot.providers.clone()
        };

        // FEAT-11: providers over a spend limit are skipped (failover) or,
        // when none is left, the request is refused with a 429.
        let (result, limit_message) = self.apply_spend_limits(app_type, result).await;
        if result.is_empty() {
            if let Some(message) = limit_message {
                log::warn!("[{app_type}] [FO-006] {message}");
                return Err(AppError::Localized {
                    key: SPEND_LIMIT_ERROR_KEY,
                    message,
                });
            }
            if total_providers > 0 {
                log::warn!("[{app_type}] [FO-004] 所有供应商均已熔断");
                return Err(AppError::AllProvidersCircuitOpen);
            } else {
                log::warn!("[{app_type}] [FO-005] 未配置供应商");
                return Err(AppError::NoProvidersConfigured);
            }
        }

        Ok(result)
    }

    /// FEAT-11: drop providers that reached a spend limit. Returns the
    /// remaining providers and, if any was dropped, the first refusal message.
    /// Providers without limits cost nothing here (no database access).
    async fn apply_spend_limits(
        &self,
        app_type: &str,
        providers: Arc<Vec<Provider>>,
    ) -> (Arc<Vec<Provider>>, Option<String>) {
        let limited: Vec<usize> = providers
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                let (daily, monthly) = crate::services::usage_stats::provider_limits(p);
                daily.is_some() || monthly.is_some()
            })
            .map(|(i, _)| i)
            .collect();
        if limited.is_empty() {
            return (providers, None);
        }
        let checked = {
            let (providers, app) = (providers.clone(), app_type.to_string());
            self.db
                .run_blocking(move |db| {
                    Ok(limited
                        .into_iter()
                        .map(|i| (i, db.provider_limit_reached(&providers[i], &app)))
                        .collect::<Vec<_>>())
                })
                .await
        };
        let mut blocked = Vec::new();
        let mut message = None;
        for (index, reached) in checked.unwrap_or_default() {
            match reached {
                Ok(Some(reached)) => {
                    blocked.push(index);
                    message.get_or_insert_with(|| spend_limit_message(&providers[index], reached));
                }
                Ok(None) => {}
                // Fail open: a spend lookup error never blocks traffic.
                Err(e) => log::warn!("[{app_type}] 读取供应商消费额失败: {e}"),
            }
        }
        if blocked.is_empty() {
            return (providers, None);
        }
        let remaining = providers
            .iter()
            .enumerate()
            .filter(|(i, _)| !blocked.contains(i))
            .map(|(_, p)| p.clone())
            .collect::<Vec<_>>();
        if !remaining.is_empty() {
            if let Some(message) = &message {
                log::info!("[{app_type}] [FO-006] {message}");
            }
        }
        (Arc::new(remaining), message)
    }

    /// 请求执行前获取熔断器“放行许可”
    ///
    /// - Closed：直接放行
    /// - Open：超时到达后切到 HalfOpen 并放行一次探测
    /// - HalfOpen：按限流规则放行探测
    ///
    /// The returned permit (if any) is released when it is passed to
    /// `record_result()` or dropped (FIX-28).
    pub async fn allow_provider_request(&self, provider_id: &str, app_type: &str) -> AllowResult {
        self.breaker_for(app_type, provider_id)
            .await
            .allow_request()
            .await
    }

    /// 记录供应商请求结果
    pub async fn record_result(
        &self,
        provider_id: &str,
        app_type: &str,
        permit: Option<HalfOpenPermit>,
        success: bool,
        error_msg: Option<String>,
    ) -> Result<(), AppError> {
        // 1. 更新熔断器状态
        let breaker = self.breaker_for(app_type, provider_id).await;
        if success {
            breaker.record_success(permit).await;
        } else {
            breaker.record_failure(permit).await;
        }

        // 2. PERF-07: health is kept in memory and flushed at most once per
        // second; routing decisions use the in-memory breaker above.
        let failure_threshold = match self.snapshot(app_type).await {
            Ok(snapshot) => snapshot.app_config.circuit_failure_threshold,
            Err(_) => CircuitBreakerConfig::default().failure_threshold,
        };
        self.health
            .record(provider_id, app_type, success, error_msg, failure_threshold);
        self.health.schedule_flush(&self.db);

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
        self.health.reset(provider_id, app_type);
    }

    /// PERF-07: reset provider health of one app (or every app): the
    /// breakers, the in-memory health and its database rows. Used when
    /// takeover is turned off or the proxy stops.
    pub async fn clear_health(&self, app_type: Option<&str>) -> Result<(), AppError> {
        {
            let prefix = app_type.map(|app| format!("{app}:"));
            let breakers = self.circuit_breakers.read().await;
            for (key, breaker) in breakers.iter() {
                if prefix.as_deref().is_none_or(|p| key.starts_with(p)) {
                    breaker.reset().await;
                }
            }
        }
        let (health, app) = (self.health.clone(), app_type.map(str::to_string));
        self.db
            .run_blocking(move |db| health.clear(db, app.as_deref()))
            .await
    }

    /// FIX-32: live breaker statistics (`None` until the provider was routed).
    pub async fn breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<CircuitBreakerStats> {
        let breaker = self
            .circuit_breakers
            .read()
            .await
            .get(&format!("{app_type}:{provider_id}"))
            .cloned()?;
        Some(breaker.stats().await)
    }

    /// Drop the in-memory breaker and health of a deleted provider (FIX-38),
    /// so no later batched flush writes a row for it. Returns whether a
    /// breaker existed.
    pub async fn remove_provider_breaker(&self, provider_id: &str, app_type: &str) -> bool {
        self.health.reset(provider_id, app_type);
        let circuit_key = format!("{app_type}:{provider_id}");
        self.circuit_breakers
            .write()
            .await
            .remove(&circuit_key)
            .is_some()
    }

    /// Whether a breaker exists for `provider_id` (tests / diagnostics).
    #[cfg(test)]
    pub async fn has_provider_breaker(&self, provider_id: &str, app_type: &str) -> bool {
        let circuit_key = format!("{app_type}:{provider_id}");
        self.circuit_breakers
            .read()
            .await
            .contains_key(&circuit_key)
    }

    /// 仅释放 HalfOpen permit，不影响健康统计（neutral 接口）
    ///
    /// 用于整流器等场景：请求结果不应计入 Provider 健康度，
    /// 但仍需释放占用的探测名额，避免 HalfOpen 状态卡死
    pub fn release_permit_neutral(&self, permit: Option<HalfOpenPermit>) {
        if let Some(permit) = permit {
            permit.release();
        }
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

    async fn breaker_for(&self, app_type: &str, provider_id: &str) -> Arc<CircuitBreaker> {
        self.get_or_create_circuit_breaker(&format!("{app_type}:{provider_id}"))
            .await
    }

    /// 获取或创建熔断器
    async fn get_or_create_circuit_breaker(&self, key: &str) -> Arc<CircuitBreaker> {
        // 先尝试读锁获取
        if let Some(breaker) = self.circuit_breakers.read().await.get(key) {
            return breaker.clone();
        }

        // FIX-30: read the app's config before taking the write lock, so a
        // slow database never blocks routing for other apps.
        // 从 key 中提取 app_type (格式: "app_type:provider_id")
        let app_type = key.split(':').next().unwrap_or("claude");
        let config = match self.snapshot(app_type).await {
            Ok(snapshot) => CircuitBreakerConfig::from(&snapshot.app_config),
            Err(e) => {
                log::warn!("[{app_type}] 读取熔断器配置失败，使用默认值: {e}");
                CircuitBreakerConfig::default()
            }
        };

        let mut breakers = self.circuit_breakers.write().await;
        // 双重检查，防止竞争条件
        breakers
            .entry(key.to_string())
            .or_insert_with(|| Arc::new(CircuitBreaker::new(config)))
            .clone()
    }

    /// PERF-07 test hooks.
    #[cfg(test)]
    pub(crate) fn health_writes(&self) -> u64 {
        self.health.writes.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn health_of(&self, provider_id: &str, app_type: &str) -> Option<ProviderHealth> {
        self.health.get(provider_id, app_type)
    }
}

#[cfg(test)]
mod tests;
