//! 供应商路由器模块
//!
//! 负责选择和管理代理目标供应商，实现智能故障转移

use crate::app_config::AppType;
use crate::database::{Database, ProxyRequestSnapshot};
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::circuit_breaker::{
    AllowResult, CircuitBreaker, CircuitBreakerConfig, CircuitState, HalfOpenPermit,
};
use crate::proxy::routing::RoutingState;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// How often a healthy provider's `provider_health` row is refreshed while
/// its requests keep succeeding (CCS-093). In between, a success on a breaker
/// that was already closed with no failures writes nothing: the row already
/// says healthy, and only `last_success_at` would move.
pub(crate) const HEALTHY_WRITE_INTERVAL: Duration = Duration::from_secs(60);

/// Codex Official requests carry the selected account's native Authorization
/// header. Reusing that request against another account card would cross the
/// account boundary, so these cards must never participate in provider retry.
pub(crate) fn provider_supports_failover(app_type: &str, provider: &Provider) -> bool {
    app_type != AppType::Codex.as_str()
        || !crate::proxy::providers::is_codex_official_provider(provider)
}

/// Whether a served request should make its provider the current one (the
/// forwarder's failover switch plus the B1-16 hold). Only a real failover
/// counts: an earlier attempt for this request failed or was skipped. A
/// provider picked first by a model rule or a rotating strategy is not a
/// failover and must not move the current provider (review B16).
pub(crate) fn failover_switch_wanted(
    after_failover: bool,
    current_at_start: &str,
    served_id: &str,
) -> bool {
    after_failover && current_at_start != served_id
}

/// The app's effective current provider id from a request snapshot: the same
/// rule as `settings::get_effective_current_provider` (the device-local
/// setting when it names a provider in the database, otherwise the database
/// `is_current` row), without another database read.
pub(crate) fn effective_current_provider_id(snapshot: &ProxyRequestSnapshot) -> Option<String> {
    let app_type = snapshot.app_type.as_str();
    AppType::from_str(app_type)
        .ok()
        .and_then(|app_enum| {
            let local_id = crate::settings::get_current_provider(&app_enum)?;
            if snapshot.providers.contains_key(&local_id) {
                return Some(local_id);
            }
            log::warn!(
                "本地 settings 中的供应商 {local_id} ({app_type}) 在数据库中不存在，将清理并 fallback 到数据库"
            );
            let _ = crate::settings::set_current_provider(&app_enum, None);
            None
        })
        .or_else(|| snapshot.db_current_provider_id.clone())
}

/// 供应商路由器
pub struct ProviderRouter {
    /// 数据库连接
    db: Arc<Database>,
    /// 熔断器管理器 - key 格式: "app_type:provider_id"
    circuit_breakers: Arc<RwLock<HashMap<String, Arc<CircuitBreaker>>>>,
    /// Sticky sessions / strategy / concurrency state (PROXY-19).
    routing: Arc<RoutingState>,
    /// When a healthy success was last written to `provider_health`, per
    /// circuit key (CCS-093), with the database's provider-health generation
    /// at that time. A failure or a breaker reset removes the entry; a
    /// generation change (health rows deleted anywhere, review B26) makes it
    /// stale, so the next success writes again.
    healthy_writes: std::sync::Mutex<HashMap<String, (Instant, u64)>>,
}

impl ProviderRouter {
    /// Shared database handle (used by per-attempt checks such as budget limits).
    pub fn db(&self) -> &Arc<Database> {
        &self.db
    }

    /// 创建新的供应商路由器
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            circuit_breakers: Arc::new(RwLock::new(HashMap::new())),
            routing: Arc::new(RoutingState::new()),
            healthy_writes: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn healthy_writes(&self) -> std::sync::MutexGuard<'_, HashMap<String, (Instant, u64)>> {
        self.healthy_writes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Whether a healthy success for `circuit_key` was written recently enough
    /// that another one can be skipped.
    fn healthy_write_is_fresh(&self, circuit_key: &str) -> bool {
        let generation = self.db.provider_health_generation();
        self.healthy_writes()
            .get(circuit_key)
            .is_some_and(|(at, written_gen)| {
                *written_gen == generation && at.elapsed() < HEALTHY_WRITE_INTERVAL
            })
    }

    /// Routing state shared across requests (PROXY-19).
    pub fn routing(&self) -> &Arc<RoutingState> {
        &self.routing
    }

    /// 选择可用的供应商（支持故障转移）
    ///
    /// 返回按优先级排序的可用供应商列表：
    /// - 故障转移关闭时：仅返回当前供应商
    /// - 故障转移开启时：仅使用故障转移队列，按队列顺序依次尝试（P1 → P2 → ...）
    ///
    /// 配置来自 [`Database::proxy_request_snapshot_async`] 的缓存快照，命中时不访问数据库。
    pub async fn select_providers(&self, app_type: &str) -> Result<Vec<Provider>, AppError> {
        let snapshot = self.db.proxy_request_snapshot_async(app_type).await?;
        self.select_providers_from_snapshot(&snapshot).await
    }

    /// 基于已获取的配置快照选择供应商（请求路径复用同一快照，避免重复查询）。
    pub async fn select_providers_from_snapshot(
        &self,
        snapshot: &ProxyRequestSnapshot,
    ) -> Result<Vec<Provider>, AppError> {
        let app_type = snapshot.app_type.as_str();
        let mut result = Vec::new();
        let mut total_providers = 0usize;
        let mut circuit_open_count = 0usize;
        let current_id = effective_current_provider_id(snapshot);
        let current_provider = current_id
            .as_deref()
            .and_then(|id| snapshot.providers.get(id).cloned());

        // 该应用的自动故障转移开关（proxy_config 表）
        let auto_failover_enabled = snapshot.app_config.auto_failover_enabled;

        // 故障转移开启时，队列中实际存在且支持故障转移的供应商
        // （按 DAO 排序，与前端展示一致）
        let queued: Vec<&Provider> = if auto_failover_enabled {
            snapshot
                .failover_queue
                .iter()
                .filter_map(|provider_id| snapshot.providers.get(provider_id))
                .filter(|provider| provider_supports_failover(app_type, provider))
                .collect()
        } else {
            Vec::new()
        };

        if auto_failover_enabled
            && current_provider
                .as_ref()
                .is_some_and(|provider| !provider_supports_failover(app_type, provider))
        {
            // A selected Codex Official account is an explicit account choice.
            // Keep it as a single route even if an old failover setting remains
            // enabled; retrying would reuse its inbound token for another card.
            total_providers = 1;
            result.push(current_provider.expect("checked above"));
        } else if auto_failover_enabled && queued.len() == 1 {
            // PROXY-11 / PERF-40: a single-entry queue has nothing to fail
            // over to. Gating it by the breaker would turn four upstream
            // errors into a local 503 outage for `timeout_seconds`; the
            // forwarder already bypasses `allow_request` for one provider, so
            // selection does the same (and skips the breaker-map lookup).
            total_providers = 1;
            result.push(queued[0].clone());
        } else if auto_failover_enabled && !queued.is_empty() {
            // 故障转移开启：仅按队列顺序依次尝试（P1 → P2 → ...）
            total_providers = queued.len();

            for provider in queued {
                let circuit_key = format!("{app_type}:{}", provider.id);
                let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;

                if breaker.is_available().await {
                    result.push(provider.clone());
                } else {
                    circuit_open_count += 1;
                }
            }

            // B1-16 hysteresis: after a failover switched the current provider,
            // keep it first for a while instead of retrying the queue head on
            // every request (a flaky primary would flip the current provider
            // back and forth). The queue head is tried first again once the
            // hold expires, or right away if the held provider's breaker opens.
            // Only for the priority strategy: round-robin / weighted /
            // least-latency order the list themselves, and a reordered input
            // would disturb their rotation (review B16).
            if self.routing.failover_hold_active(app_type)
                && self.routing.config_for(&self.db, app_type).await.strategy
                    == crate::proxy::routing::RoutingStrategy::Priority
            {
                if let Some(index) = current_id
                    .as_deref()
                    .and_then(|id| result.iter().position(|p| p.id == id))
                    .filter(|index| *index > 0)
                {
                    let held = result.remove(index);
                    result.insert(0, held);
                }
            }
        } else {
            if auto_failover_enabled {
                // PROXY-39: failover is on but the queue is empty (last entry
                // removed or its provider deleted). Serve the effective current
                // provider instead of answering every request with 503.
                log::warn!("[{app_type}] [FO-006] 故障转移已开启但队列为空，回退到当前供应商");
            }
            // 故障转移关闭：仅使用当前供应商，跳过熔断器检查
            if let Some(current) = current_provider {
                total_providers = 1;
                result.push(current);
            }
        }

        if result.is_empty() {
            if total_providers > 0 && circuit_open_count == total_providers {
                log::warn!("[{app_type}] [FO-004] 所有供应商均已熔断");
                return Err(AppError::AllProvidersCircuitOpen);
            } else {
                log::warn!("[{app_type}] [FO-005] 未配置供应商");
                return Err(AppError::NoProvidersConfigured);
            }
        }

        Ok(result)
    }

    /// 请求执行前获取熔断器“放行许可”
    ///
    /// - Closed：直接放行
    /// - Open：超时到达后切到 HalfOpen 并放行一次探测
    /// - HalfOpen：按限流规则放行探测
    ///
    /// 注意：调用方必须在请求结束后通过 `record_result()` 释放 HalfOpen 名额，
    /// 否则会导致该 Provider 长时间无法进入探测状态。生产路径请使用
    /// `allow_provider_request_guarded()`，它在请求被取消时也会释放名额。
    #[allow(dead_code)]
    pub async fn allow_provider_request(&self, provider_id: &str, app_type: &str) -> AllowResult {
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        breaker.allow_request().await
    }

    /// Like [`allow_provider_request`](Self::allow_provider_request), but returns an
    /// RAII [`HalfOpenPermit`] that releases the probe slot if the request future is
    /// dropped (client disconnect / cancellation) before a result is recorded.
    pub async fn allow_provider_request_guarded(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> (AllowResult, HalfOpenPermit) {
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        breaker.allow_request_guarded().await
    }

    /// 记录供应商请求结果
    pub async fn record_result(
        &self,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: impl Into<crate::proxy::circuit_breaker::PermitUse>,
        success: bool,
        error_msg: Option<String>,
    ) -> Result<(), AppError> {
        let used_half_open_permit = used_half_open_permit.into();
        // 1. 更新熔断器状态
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;

        // CCS-093: a success on a breaker that was closed with no failures
        // leaves the health row as it was (healthy, 0 failures).
        let was_healthy = if success {
            let stats = breaker.get_stats().await;
            stats.state == CircuitState::Closed && stats.consecutive_failures == 0
        } else {
            false
        };
        if success {
            breaker.record_success(used_half_open_permit).await;
        } else {
            breaker.record_failure(used_half_open_permit).await;
        }
        if was_healthy && self.healthy_write_is_fresh(&circuit_key) {
            return Ok(());
        }

        // 2. 按应用独立获取熔断器配置（缓存快照，命中时不访问数据库）
        let failure_threshold = match self.db.proxy_request_snapshot_async(app_type).await {
            Ok(snapshot) => snapshot.app_config.circuit_failure_threshold,
            Err(_) => crate::proxy::circuit_breaker::DEFAULT_FAILURE_THRESHOLD,
        };

        // 3. 更新数据库健康状态（使用配置的阈值）
        //    同步 SQLite 写入放到阻塞线程池，不在 Tokio worker 上持有 std 互斥锁
        if !success {
            self.healthy_writes().remove(&circuit_key);
        }
        // Read before the write: a delete racing with it then leaves a stale
        // generation, and the next success writes again.
        let health_generation = self.db.provider_health_generation();
        let db = Arc::clone(&self.db);
        let provider_id = provider_id.to_string();
        let app_type = app_type.to_string();
        tokio::task::spawn_blocking(move || {
            db.update_provider_health_with_threshold_blocking(
                &provider_id,
                &app_type,
                success,
                error_msg,
                failure_threshold,
            )
        })
        .await
        .map_err(|e| AppError::Database(format!("更新供应商健康状态任务失败: {e}")))??;

        if success {
            self.healthy_writes()
                .insert(circuit_key, (Instant::now(), health_generation));
        }
        Ok(())
    }

    /// 重置熔断器（手动恢复）
    pub async fn reset_circuit_breaker(&self, circuit_key: &str) {
        // A reset usually comes with a health-row reset: write the next success.
        self.healthy_writes().remove(circuit_key);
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
        used_half_open_permit: impl Into<crate::proxy::circuit_breaker::PermitUse>,
    ) {
        let permit = used_half_open_permit.into();
        if !permit.is_probe() {
            return;
        }
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        breaker.release_permit(permit);
    }

    /// 更新所有熔断器的配置（热更新）
    pub async fn update_all_configs(&self, config: CircuitBreakerConfig) {
        // PROXY-16: snapshot the breakers, then update without holding the map lock.
        let breakers: Vec<Arc<CircuitBreaker>> = self
            .circuit_breakers
            .read()
            .await
            .values()
            .cloned()
            .collect();
        for breaker in breakers {
            breaker.update_config(config.clone()).await;
        }
    }

    /// 更新指定应用已创建熔断器的配置（热更新）
    pub async fn update_app_configs(&self, app_type: &str, config: CircuitBreakerConfig) {
        let prefix = format!("{app_type}:");
        let breakers: Vec<Arc<CircuitBreaker>> = self
            .circuit_breakers
            .read()
            .await
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .map(|(_, breaker)| breaker.clone())
            .collect();
        for breaker in breakers {
            breaker.update_config(config.clone()).await;
        }
    }

    /// 获取熔断器状态
    #[allow(dead_code)]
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

        // PROXY-16: read the per-app config *before* taking the write lock so
        // no SQLite access happens while every other request's breaker lookup
        // is blocked behind it. CCS-093: from the request snapshot cache, which
        // rebuilds on the blocking pool, not with a std mutex on this worker.
        let config = match self.db.proxy_request_snapshot_async(app_type).await {
            Ok(snapshot) => {
                let app_config = &snapshot.app_config;
                crate::proxy::circuit_breaker::CircuitBreakerConfig {
                    failure_threshold: app_config.circuit_failure_threshold,
                    success_threshold: app_config.circuit_success_threshold,
                    timeout_seconds: app_config.circuit_timeout_seconds as u64,
                    error_rate_threshold: app_config.circuit_error_rate_threshold,
                    min_requests: app_config.circuit_min_requests,
                }
            }
            Err(_) => crate::proxy::circuit_breaker::CircuitBreakerConfig::default(),
        };

        // 获取写锁创建；双重检查，防止竞争条件
        let mut breakers = self.circuit_breakers.write().await;
        if let Some(breaker) = breakers.get(key) {
            return breaker.clone();
        }

        let breaker = CircuitBreaker::new_registered(key, config);
        breakers.insert(key.to_string(), breaker.clone());

        breaker
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::provider::{AuthBinding, AuthBindingSource, ProviderMeta};
    use serde_json::json;
    use serial_test::serial;
    use std::env;
    use tempfile::TempDir;

    fn managed_codex_official(id: &str, account_id: &str) -> Provider {
        let mut provider = Provider::with_id(
            id.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "" }),
            None,
        );
        provider.category = Some("official".to_string());
        provider.meta = Some(ProviderMeta {
            provider_type: Some("codex_oauth".to_string()),
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some(account_id.to_string()),
            }),
            ..Default::default()
        });
        provider
    }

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

    /// PERF-05：选择结果来自缓存快照，重复请求不再访问数据库，
    /// 但任何配置写入（故障转移开关、队列、当前供应商）都会立即生效。
    #[tokio::test]
    #[serial]
    async fn test_select_providers_uses_cache_and_follows_config_writes() {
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

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(providers[0].id, "a");

        // 重复选择命中缓存，不重建快照
        let builds = db.proxy_request_snapshot_builds();
        for _ in 0..5 {
            let providers = router.select_providers("claude").await.unwrap();
            assert_eq!(providers[0].id, "a");
        }
        assert_eq!(db.proxy_request_snapshot_builds(), builds);

        // 切换当前供应商
        db.set_current_provider("claude", "b").unwrap();
        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(providers[0].id, "b");

        // 启用故障转移并调整队列
        db.add_to_failover_queue("claude", "a").unwrap();
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "a");

        db.add_to_failover_queue("claude", "b").unwrap();
        let providers = router.select_providers("claude").await.unwrap();
        let ids: Vec<_> = providers.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "a"]);
    }

    #[tokio::test]
    #[serial]
    async fn codex_official_current_stays_single_route_when_failover_is_stale() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let official = managed_codex_official("official-a", "account-a");
        let fallback = Provider::with_id(
            "fallback".to_string(),
            "Fallback".to_string(),
            json!({}),
            None,
        );
        db.save_provider("codex", &official).unwrap();
        db.save_provider("codex", &fallback).unwrap();
        db.set_current_provider("codex", &official.id).unwrap();
        db.add_to_failover_queue("codex", &fallback.id).unwrap();

        let mut config = db.get_proxy_config_for_app("codex").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();

        let providers = ProviderRouter::new(db)
            .select_providers("codex")
            .await
            .unwrap();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, official.id);
    }

    #[tokio::test]
    #[serial]
    async fn stale_codex_official_queue_entries_are_not_retry_targets() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let current = Provider::with_id(
            "third-party".to_string(),
            "Third Party".to_string(),
            json!({}),
            None,
        );
        let official = managed_codex_official("official-a", "account-a");
        let fallback = Provider::with_id(
            "fallback".to_string(),
            "Fallback".to_string(),
            json!({}),
            None,
        );
        db.save_provider("codex", &current).unwrap();
        db.save_provider("codex", &official).unwrap();
        db.save_provider("codex", &fallback).unwrap();
        db.set_current_provider("codex", &current.id).unwrap();
        db.add_to_failover_queue("codex", &official.id).unwrap();
        db.add_to_failover_queue("codex", &fallback.id).unwrap();

        let mut config = db.get_proxy_config_for_app("codex").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();

        let providers = ProviderRouter::new(db)
            .select_providers("codex")
            .await
            .unwrap();
        assert_eq!(
            providers
                .iter()
                .map(|provider| provider.id.as_str())
                .collect::<Vec<_>>(),
            vec!["fallback"]
        );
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

    async fn enable_failover(db: &Database) {
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
    }

    /// PROXY-11: a single-entry queue keeps forwarding after its breaker opens.
    #[tokio::test]
    #[serial]
    async fn test_single_provider_queue_is_not_gated_by_open_breaker() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        db.update_circuit_breaker_config(&CircuitBreakerConfig {
            failure_threshold: 4,
            timeout_seconds: 600,
            ..Default::default()
        })
        .await
        .unwrap();

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider_a).unwrap();
        db.add_to_failover_queue("claude", "a").unwrap();
        enable_failover(&db).await;

        let router = ProviderRouter::new(db.clone());
        for _ in 0..4 {
            router
                .record_result("a", "claude", false, false, Some("503".to_string()))
                .await
                .unwrap();
        }
        let breaker = router.get_or_create_circuit_breaker("claude:a").await;
        assert!(!breaker.is_available().await, "breaker should be open");

        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "a");
    }

    /// With two queued providers an open breaker still filters as before.
    #[tokio::test]
    #[serial]
    async fn test_multi_provider_queue_still_skips_open_breaker() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        db.update_circuit_breaker_config(&CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 600,
            ..Default::default()
        })
        .await
        .unwrap();
        for id in ["a", "b"] {
            let p = Provider::with_id(id.to_string(), id.to_uppercase(), json!({}), None);
            db.save_provider("claude", &p).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        enable_failover(&db).await;

        let router = ProviderRouter::new(db.clone());
        router
            .record_result("a", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();
        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(
            providers.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["b"]
        );
    }

    /// PROXY-39: failover on + emptied queue falls back to the current provider.
    #[tokio::test]
    #[serial]
    async fn test_failover_enabled_with_empty_queue_uses_current_provider() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider_a).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        db.add_to_failover_queue("claude", "a").unwrap();
        enable_failover(&db).await;
        db.remove_from_failover_queue("claude", "a").unwrap();

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "a");
    }

    /// CCS-076 / B1-16: P1 fails 30% of requests (never enough to open its
    /// breaker). The current provider must not flip back and forth: over 100
    /// requests there are at most 2 switches.
    #[tokio::test]
    #[serial]
    async fn ccs076_flaky_primary_below_breaker_threshold_switches_at_most_twice() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for (id, sort) in [("p1", 1), ("p2", 2)] {
            let mut provider = Provider::with_id(id.to_string(), id.to_string(), json!({}), None);
            provider.sort_index = Some(sort);
            db.save_provider("claude", &provider).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        db.set_current_provider("claude", "p1").unwrap();
        crate::settings::set_current_provider(&AppType::Claude, Some("p1")).unwrap();
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();

        let router = ProviderRouter::new(db.clone());
        let mut switches = 0;
        let mut p1_failures = 0;
        for i in 0..100 {
            let snapshot = db.proxy_request_snapshot_async("claude").await.unwrap();
            let current_at_start = effective_current_provider_id(&snapshot);
            let chain = router
                .select_providers_from_snapshot(&snapshot)
                .await
                .unwrap();
            let mut served = None;
            for provider in &chain {
                // Deterministic 30% failure pattern, never two in a row.
                let fails = provider.id == "p1" && matches!(i % 10, 1 | 4 | 7);
                router
                    .record_result(&provider.id, "claude", false, !fails, None)
                    .await
                    .unwrap();
                if fails {
                    p1_failures += 1;
                    continue;
                }
                served = Some(provider.id.clone());
                break;
            }
            let served = served.expect("p2 always serves");
            if current_at_start.as_deref() != Some(served.as_str()) {
                // What the forwarder's failover switch does.
                switches += 1;
                db.set_current_provider("claude", &served).unwrap();
                crate::settings::set_current_provider(&AppType::Claude, Some(&served)).unwrap();
                router.routing().record_failover_switch("claude");
            }
        }
        assert!(p1_failures >= 1, "the primary failed at least once");
        assert!(switches <= 2, "{switches} switches over 100 requests");
    }

    #[tokio::test]
    #[serial]
    async fn ccs076_effective_current_falls_back_to_the_database_row() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let provider = Provider::with_id("a".to_string(), "A".to_string(), json!({}), None);
        db.save_provider("claude", &provider).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        crate::settings::set_current_provider(&AppType::Claude, None).unwrap();
        let snapshot = db.proxy_request_snapshot_async("claude").await.unwrap();
        assert_eq!(
            effective_current_provider_id(&snapshot).as_deref(),
            Some("a")
        );
    }

    /// Simulates what the forwarder does after a request is served: the
    /// failover switch (current provider + B1-16 hold) only when wanted.
    fn simulate_served(
        db: &Database,
        router: &ProviderRouter,
        app: AppType,
        current_at_start: &str,
        served: &str,
        after_failover: bool,
    ) -> bool {
        if !failover_switch_wanted(after_failover, current_at_start, served) {
            return false;
        }
        db.set_current_provider(app.as_str(), served).unwrap();
        crate::settings::set_current_provider(&app, Some(served)).unwrap();
        router.routing().record_failover_switch(app.as_str());
        true
    }

    async fn routed_chain(
        db: &Arc<Database>,
        router: &ProviderRouter,
        app: &str,
        model: &str,
    ) -> (Option<String>, Vec<String>) {
        let snapshot = db.proxy_request_snapshot_async(app).await.unwrap();
        let current = effective_current_provider_id(&snapshot);
        let selected = router
            .select_providers_from_snapshot(&snapshot)
            .await
            .unwrap();
        let config = router.routing().config_for(db, app).await;
        let decision = router.routing().route(app, &config, None, model, selected);
        (
            current,
            decision.providers.into_iter().map(|p| p.id).collect(),
        )
    }

    /// Review B16: a non-exclusive rule's provider serving a matching request
    /// first (no failed attempt) is not a failover. It must not become the
    /// current provider or start the hold, so a request that matches no rule
    /// still goes to the queue head.
    #[tokio::test]
    #[serial]
    async fn review_b16_rule_provider_serving_first_is_not_a_failover() {
        use crate::proxy::routing::{save_routing_config, ModelRoutingRule, RoutingConfig};
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for (id, sort) in [("g-default", 1), ("g-flash", 2)] {
            let mut provider = Provider::with_id(id.to_string(), id.to_string(), json!({}), None);
            provider.sort_index = Some(sort);
            db.save_provider("gemini", &provider).unwrap();
            db.add_to_failover_queue("gemini", id).unwrap();
        }
        db.set_current_provider("gemini", "g-default").unwrap();
        crate::settings::set_current_provider(&AppType::Gemini, Some("g-default")).unwrap();
        let mut config = db.get_proxy_config_for_app("gemini").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        save_routing_config(
            &db,
            "gemini",
            &RoutingConfig {
                model_rules: vec![ModelRoutingRule {
                    name: "flash".to_string(),
                    pattern: "gemini-2.5-flash*".to_string(),
                    providers: vec!["g-flash".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .unwrap();
        let router = ProviderRouter::new(db.clone());

        let (current, chain) = routed_chain(&db, &router, "gemini", "gemini-2.5-flash").await;
        assert_eq!(chain[0], "g-flash");
        let switched = simulate_served(
            &db,
            &router,
            AppType::Gemini,
            current.as_deref().unwrap(),
            &chain[0],
            false,
        );
        assert!(!switched, "a rule's first choice is not a failover");
        assert!(!router.routing().failover_hold_active("gemini"));

        let (current, chain) = routed_chain(&db, &router, "gemini", "gemini-2.5-pro").await;
        assert_eq!(current.as_deref(), Some("g-default"));
        assert_eq!(
            chain[0], "g-default",
            "unmatched model goes to the queue head"
        );

        // A real failover still switches and holds.
        assert!(simulate_served(
            &db,
            &router,
            AppType::Gemini,
            "g-default",
            "g-flash",
            true
        ));
        assert!(router.routing().failover_hold_active("gemini"));
        crate::settings::set_current_provider(&AppType::Gemini, None).ok();
    }

    /// Review B16: with round-robin, the hold must not reorder the input of
    /// the strategy. Driving select + route with the forwarder's switch logic
    /// after every served request still rotates evenly.
    #[tokio::test]
    #[serial]
    async fn review_b16_round_robin_rotates_evenly_with_failover_hold() {
        use crate::proxy::routing::{save_routing_config, RoutingConfig, RoutingStrategy};
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let ids = ["p1", "p2", "p3"];
        for (sort, id) in ids.iter().enumerate() {
            let mut provider = Provider::with_id(id.to_string(), id.to_string(), json!({}), None);
            provider.sort_index = Some(sort);
            db.save_provider("claude", &provider).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        db.set_current_provider("claude", "p1").unwrap();
        crate::settings::set_current_provider(&AppType::Claude, Some("p1")).unwrap();
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        save_routing_config(
            &db,
            "claude",
            &RoutingConfig {
                strategy: RoutingStrategy::RoundRobin,
                ..Default::default()
            },
        )
        .unwrap();
        let router = ProviderRouter::new(db.clone());

        let mut first_choices = Vec::new();
        for i in 0..30 {
            let (current, chain) = routed_chain(&db, &router, "claude", "claude-x").await;
            // Every fifth request: the first choice fails and the next serves,
            // which switches the current provider and starts the hold.
            let (served, after_failover) = if i % 5 == 4 {
                (chain[1].clone(), true)
            } else {
                (chain[0].clone(), false)
            };
            simulate_served(
                &db,
                &router,
                AppType::Claude,
                current.as_deref().unwrap_or_default(),
                &chain[0],
                false,
            );
            if after_failover {
                simulate_served(
                    &db,
                    &router,
                    AppType::Claude,
                    current.as_deref().unwrap_or_default(),
                    &served,
                    true,
                );
            }
            first_choices.push(chain[0].clone());
        }
        // Strict rotation in queue order: p1, p2, p3, p1, ...
        let expected: Vec<String> = (0..30).map(|i| ids[i % 3].to_string()).collect();
        assert_eq!(first_choices, expected);
        crate::settings::set_current_provider(&AppType::Claude, None).ok();
    }

    /// Record every SQL statement the database's main connection runs until
    /// the returned guard is dropped (CCS-093).
    struct SqlTrace {
        db: Arc<Database>,
        statements: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl SqlTrace {
        fn start(db: &Arc<Database>) -> Self {
            let statements = Arc::new(std::sync::Mutex::new(Vec::new()));
            let sink = Arc::clone(&statements);
            let mut conn = crate::database::lock_conn!(db.conn);
            conn.trace_v2(
                rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
                Some(move |event: rusqlite::trace::TraceEvent<'_>| {
                    if let rusqlite::trace::TraceEvent::Stmt(_, sql) = event {
                        sink.lock().unwrap().push(sql.to_string());
                    }
                }),
            )
            .expect("install trace");
            Self {
                db: Arc::clone(db),
                statements,
            }
        }

        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.statements.lock().unwrap())
        }
    }

    impl Drop for SqlTrace {
        fn drop(&mut self) {
            let mut conn = crate::database::lock_conn!(self.db.conn);
            let _ = conn.trace_v2(
                rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
                None::<fn(rusqlite::trace::TraceEvent<'_>)>,
            );
        }
    }

    fn health_writes(statements: &[String]) -> usize {
        statements
            .iter()
            .filter(|sql| sql.contains("provider_health"))
            .count()
    }

    /// CCS-093: steady healthy traffic issues no provider_health write and at
    /// most 2 statements per request outside usage logging (the budget switch
    /// read); a failure, and the success after it, still write.
    #[tokio::test]
    #[serial]
    async fn healthy_success_skips_the_health_write() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let provider =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        let router = ProviderRouter::new(db.clone());

        // Warm up: the snapshot cache and the first (persisted) success.
        router.select_providers("claude").await.unwrap();
        router
            .record_result("a", "claude", false, true, None)
            .await
            .unwrap();

        let trace = SqlTrace::start(&db);
        for _ in 0..3 {
            let providers = router.select_providers("claude").await.unwrap();
            assert_eq!(providers[0].id, "a");
            assert!(router.allow_provider_request("a", "claude").await.allowed);
            assert!(
                crate::services::budget::hard_limit_breach(&db, "claude", "a")
                    .unwrap()
                    .is_none()
            );
            router
                .record_result("a", "claude", false, true, None)
                .await
                .unwrap();
            let statements = trace.take();
            assert_eq!(health_writes(&statements), 0, "{statements:#?}");
            assert!(statements.len() <= 2, "{statements:#?}");
        }

        router
            .record_result("a", "claude", false, false, Some("boom".into()))
            .await
            .unwrap();
        assert_eq!(health_writes(&trace.take()), 1, "a failure is persisted");
        router
            .record_result("a", "claude", false, true, None)
            .await
            .unwrap();
        assert_eq!(
            health_writes(&trace.take()),
            1,
            "the success after a failure clears the failure count"
        );
        router
            .record_result("a", "claude", false, true, None)
            .await
            .unwrap();
        assert_eq!(health_writes(&trace.take()), 0);

        // A breaker reset (with its health reset) writes the next success.
        router.reset_provider_breaker("a", "claude").await;
        router
            .record_result("a", "claude", false, true, None)
            .await
            .unwrap();
        assert_eq!(health_writes(&trace.take()), 1);
        drop(trace);

        let health = db.get_provider_health("a", "claude").await.unwrap();
        assert!(health.is_healthy);
        assert_eq!(health.consecutive_failures, 0);
        assert!(health.last_success_at.is_some());
    }

    /// Review B26: health rows deleted outside the router (takeover off,
    /// failover-queue removal, a whole-database replacement) are recreated by
    /// the next success instead of staying missing for up to a minute.
    #[tokio::test]
    #[serial]
    async fn success_recreates_health_rows_deleted_outside_the_router() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let provider =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        let router = ProviderRouter::new(db.clone());
        let succeed = || async {
            router
                .record_result("a", "claude", false, true, None)
                .await
                .unwrap();
        };
        let has_row = || async {
            db.get_provider_health("a", "claude")
                .await
                .unwrap()
                .last_success_at
                .is_some()
        };

        succeed().await;
        assert!(has_row().await);

        db.clear_provider_health_for_app("claude").await.unwrap();
        assert!(!has_row().await);
        succeed().await;
        assert!(
            has_row().await,
            "row recreated after clear_provider_health_for_app"
        );

        db.add_to_failover_queue("claude", "a").unwrap();
        db.remove_from_failover_queue("claude", "a").unwrap();
        assert!(!has_row().await);
        succeed().await;
        assert!(
            has_row().await,
            "row recreated after failover-queue removal"
        );

        // Whole-database replacements fire no row hooks; their explicit
        // invalidation also moves the health generation.
        let before = db.provider_health_generation();
        db.invalidate_proxy_request_cache();
        assert_ne!(db.provider_health_generation(), before);
        succeed().await;
        assert!(has_row().await);

        // Steady state still skips the write.
        let trace = SqlTrace::start(&db);
        succeed().await;
        assert_eq!(health_writes(&trace.take()), 0);
    }

    /// CCS-093: a provider edit is seen by the next request without a restart.
    #[tokio::test]
    #[serial]
    async fn provider_edits_reach_the_next_request() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let mut provider = Provider::with_id(
            "a".to_string(),
            "Provider A".to_string(),
            json!({ "env": { "ANTHROPIC_BASE_URL": "https://old.example" } }),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        let router = ProviderRouter::new(db.clone());
        let selected = router.select_providers("claude").await.unwrap();
        assert_eq!(
            selected[0].settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://old.example"
        );

        provider.settings_config =
            json!({ "env": { "ANTHROPIC_BASE_URL": "https://new.example" } });
        db.save_provider("claude", &provider).unwrap();
        let selected = router.select_providers("claude").await.unwrap();
        assert_eq!(
            selected[0].settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://new.example"
        );
    }

    /// CCS-093 / PROXY-16: creating a breaker while the database is slow must
    /// not hold the breaker map's write lock, so lookups of existing breakers
    /// (every other request) are not blocked behind the database.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[serial]
    async fn slow_database_does_not_block_breaker_lookups() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = Arc::new(ProviderRouter::new(db.clone()));
        router.get_or_create_circuit_breaker("claude:old").await;

        // A slow database: hold the connection while the new breaker's config
        // read (a snapshot rebuild after invalidation) waits for it.
        db.invalidate_proxy_request_cache();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let slow_db = db.clone();
        let holder = std::thread::spawn(move || {
            let _conn = crate::database::lock_conn!(slow_db.conn);
            held_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(800));
        });
        held_rx.recv().unwrap();

        let creating = {
            let router = router.clone();
            tokio::spawn(async move { router.get_or_create_circuit_breaker("claude:new").await })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            !creating.is_finished(),
            "the new breaker waits for the slow database"
        );

        let started = Instant::now();
        tokio::time::timeout(
            Duration::from_millis(400),
            router.get_or_create_circuit_breaker("claude:old"),
        )
        .await
        .expect("an existing breaker must not wait for the slow database");
        assert!(started.elapsed() < Duration::from_millis(400));

        holder.join().unwrap();
        creating.await.unwrap();
    }

    /// CCS-093: the effective current provider is an existence check, not a
    /// load of every provider of the app.
    #[tokio::test]
    #[serial]
    async fn effective_current_provider_checks_existence_only() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for id in ["a", "b", "c"] {
            let provider = Provider::with_id(id.to_string(), id.to_string(), json!({}), None);
            db.save_provider("claude", &provider).unwrap();
        }
        db.set_current_provider("claude", "a").unwrap();
        crate::settings::set_current_provider(&AppType::Claude, Some("b")).unwrap();

        let trace = SqlTrace::start(&db);
        let current =
            crate::settings::get_effective_current_provider(&db, &AppType::Claude).unwrap();
        assert_eq!(current.as_deref(), Some("b"));
        let statements = trace.take();
        assert_eq!(statements.len(), 1, "{statements:#?}");
        assert!(statements[0].contains("EXISTS"), "{statements:#?}");

        // A device-local id that is gone falls back to the database row.
        crate::settings::set_current_provider(&AppType::Claude, Some("ghost")).unwrap();
        let current =
            crate::settings::get_effective_current_provider(&db, &AppType::Claude).unwrap();
        assert_eq!(current.as_deref(), Some("a"));
        drop(trace);
        crate::settings::set_current_provider(&AppType::Claude, None).ok();
    }
}
