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
    let pricing_app = if app_type == "claude-desktop" {
        "claude"
    } else {
        app_type
    };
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
    async fn routing_cache_is_invalidated_by_queue_and_config_changes() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let a = Provider::with_id("a".into(), "A".into(), json!({}), None);
        let b = Provider::with_id("b".into(), "B".into(), json!({}), None);
        db.save_provider("claude", &a).unwrap();
        db.save_provider("claude", &b).unwrap();
        db.add_to_failover_queue("claude", "a").unwrap();
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config.clone()).unwrap();

        let router = ProviderRouter::new(db.clone());
        let ids = |v: Arc<Vec<Provider>>| v.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(router.select_providers("claude").await.unwrap()), ["a"]);
        // Served from cache while nothing changes.
        assert_eq!(ids(router.select_providers("claude").await.unwrap()), ["a"]);

        db.add_to_failover_queue("claude", "b").unwrap();
        assert_eq!(
            ids(router.select_providers("claude").await.unwrap()),
            ["a", "b"]
        );

        config.auto_failover_enabled = false;
        db.update_proxy_config_for_app(config).unwrap();
        db.set_current_provider("claude", "b").unwrap();
        assert_eq!(ids(router.select_providers("claude").await.unwrap()), ["b"]);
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
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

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

        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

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
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

        let router = ProviderRouter::new(db.clone());

        router
            .record_result("b", "claude", None, false, Some("fail".to_string()))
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
        .unwrap();

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider_a).unwrap();
        db.add_to_failover_queue("claude", "a").unwrap();

        // 启用自动故障转移
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

        let router = ProviderRouter::new(db.clone());

        // 触发熔断：1 次失败
        router
            .record_result("a", "claude", None, false, Some("fail".to_string()))
            .await
            .unwrap();

        // 第一次请求：获取 HalfOpen 探测名额
        let first = router.allow_provider_request("a", "claude").await;
        assert!(first.allowed);
        assert!(first.used_half_open_permit());

        // 第二次请求应被拒绝（名额已被占用）
        let second = router.allow_provider_request("a", "claude").await;
        assert!(!second.allowed);

        // 使用 release_permit_neutral 释放名额（不影响健康统计）
        router.release_permit_neutral(first.permit);

        // 第三次请求应被允许（名额已释放）
        let third = router.allow_provider_request("a", "claude").await;
        assert!(third.allowed);
        assert!(third.used_half_open_permit());
    }

    async fn failover_db(apps: &[&str]) -> Arc<Database> {
        let db = Arc::new(Database::memory().unwrap());
        for app in apps {
            for id in ["a", "b"] {
                let p = Provider::with_id(id.into(), id.into(), json!({}), None);
                db.save_provider(app, &p).unwrap();
                db.add_to_failover_queue(app, id).unwrap();
            }
            let mut config = db.get_proxy_config_for_app(app).unwrap();
            config.auto_failover_enabled = true;
            db.update_proxy_config_for_app(config).unwrap();
        }
        db
    }

    // FIX-30: creating app A's breaker reads A's config without holding the
    // breaker map's write lock, so routing for app B is not blocked by it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[serial]
    async fn creating_one_apps_breaker_does_not_block_another_app() {
        let _home = TempHome::new();
        let db = failover_db(&["claude", "codex"]).await;
        let router = Arc::new(ProviderRouter::new(db.clone()));
        // App B (codex) is warm: snapshot and breakers exist.
        router.select_providers("codex").await.unwrap();

        // Stall every database access while A's breaker is created.
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder = {
            let db = db.clone();
            std::thread::spawn(move || {
                let _conn = db.conn.lock().unwrap();
                locked_tx.send(()).unwrap();
                // Hold the connection until app B has been served (QA-12:
                // wait on a condition, not a fixed sleep).
                let _ = release_rx.recv();
            })
        };
        locked_rx.recv().unwrap();
        let creating_a = {
            let router = router.clone();
            tokio::spawn(async move { router.allow_provider_request("a", "claude").await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        let started = std::time::Instant::now();
        let b = router.allow_provider_request("a", "codex").await;
        assert!(b.allowed);
        assert!(
            started.elapsed() < std::time::Duration::from_millis(300),
            "app B waited {:?} for app A's breaker",
            started.elapsed()
        );
        release_tx.send(()).unwrap();
        assert!(creating_a.await.unwrap().allowed);
        holder.join().unwrap();
    }

    // PERF-04: at steady state routing needs no database access at all.
    #[tokio::test]
    #[serial]
    async fn steady_state_routing_does_not_touch_the_database() {
        let _home = TempHome::new();
        let db = failover_db(&["claude"]).await;
        let router = ProviderRouter::new(db.clone());
        router.select_providers("claude").await.unwrap();
        let before = db.access_count();
        for _ in 0..50 {
            router.select_providers("claude").await.unwrap();
            router.snapshot("claude").await.unwrap();
            router.resolve_pricing("a", "claude").await;
            let permit = router.allow_provider_request("a", "claude").await.permit;
            router
                .record_result("a", "claude", permit, true, None)
                .await
                .unwrap();
        }
        // The only accesses are the batched health flushes (writes).
        assert!(db.access_count() - before <= router.health_writes());
    }

    // PERF-07: health counters are exact under concurrency and written in
    // batches, at most once per second.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[serial]
    async fn concurrent_results_give_exact_health_and_batched_writes() {
        let _home = TempHome::new();
        let db = failover_db(&["claude"]).await;
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.circuit_failure_threshold = 1000;
        db.update_proxy_config_for_app(config).unwrap();
        let router = Arc::new(ProviderRouter::new(db.clone()));

        let started = std::time::Instant::now();
        let mut tasks = Vec::new();
        for i in 0..100 {
            let router = router.clone();
            tasks.push(tokio::spawn(async move {
                router
                    .record_result("a", "claude", None, false, Some(format!("e{i}")))
                    .await
                    .unwrap();
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
        let health = router.health_of("a", "claude").unwrap();
        assert_eq!(health.consecutive_failures, 100);
        assert!(health.is_healthy, "threshold 1000 not reached");

        // Wait (bounded) for the last batch to land, then compare.
        let deadline = std::time::Instant::now() + HEALTH_FLUSH_INTERVAL * 4;
        let stored = loop {
            let stored = db.get_provider_health("a", "claude").unwrap();
            if stored.consecutive_failures == 100 || std::time::Instant::now() > deadline {
                break stored;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        };
        assert_eq!(stored.consecutive_failures, 100);
        let elapsed = started.elapsed().as_secs_f64();
        let writes = router.health_writes();
        assert!(
            writes as f64 <= elapsed.ceil() + 1.0,
            "{writes} health writes in {elapsed:.1}s"
        );
        assert!(writes >= 1);

        // A success resets the counter.
        router
            .record_result("a", "claude", None, true, None)
            .await
            .unwrap();
        assert_eq!(
            router
                .health_of("a", "claude")
                .unwrap()
                .consecutive_failures,
            0
        );
    }

    /// PERF-07: clearing an app's health (takeover off) forgets the
    /// in-memory counters and breaker state as well as the rows, so the next
    /// failure counts from one and no pending flush brings old rows back.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[serial]
    async fn clear_health_resets_memory_breakers_and_rows() {
        let _home = TempHome::new();
        let db = failover_db(&["claude", "codex"]).await;
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.circuit_failure_threshold = 2;
        config.circuit_min_requests = 2;
        db.update_proxy_config_for_app(config).unwrap();
        let router = Arc::new(ProviderRouter::new(db.clone()));
        for _ in 0..3 {
            router
                .record_result("a", "claude", None, false, Some("boom".into()))
                .await
                .unwrap();
        }
        router
            .record_result("a", "codex", None, false, None)
            .await
            .unwrap();
        assert!(!router.breaker_for("claude", "a").await.is_available().await);

        // Clear while a flush may still be pending.
        router.clear_health(Some("claude")).await.unwrap();
        assert!(router.health_of("a", "claude").is_none());
        assert!(router.health_of("a", "codex").is_some(), "other apps kept");
        assert!(router.breaker_for("claude", "a").await.is_available().await);

        // Let any flush scheduled before the clear run: no stale row returns.
        let deadline = std::time::Instant::now() + HEALTH_FLUSH_INTERVAL * 3;
        while std::time::Instant::now() < deadline {
            assert_eq!(
                db.get_provider_health("a", "claude")
                    .unwrap()
                    .consecutive_failures,
                0
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        router
            .record_result("a", "claude", None, false, None)
            .await
            .unwrap();
        assert_eq!(
            router
                .health_of("a", "claude")
                .unwrap()
                .consecutive_failures,
            1
        );

        router.clear_health(None).await.unwrap();
        assert!(router.health_of("a", "codex").is_none());
    }
}
