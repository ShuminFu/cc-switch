//! 供应商路由器模块
//!
//! 负责选择和管理代理目标供应商，实现智能故障转移

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::circuit_breaker::{AllowResult, CircuitBreaker, CircuitBreakerConfig};
use std::collections::HashMap;
use std::str::FromStr;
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
    /// 数据库连接
    db: Arc<Database>,
    /// 熔断器管理器 - key 格式: "app_type:provider_id"
    circuit_breakers: Arc<RwLock<HashMap<String, Arc<CircuitBreaker>>>>,
    /// Last health write per breaker key; successes after a success are not
    /// written again until [`HEALTHY_REFRESH_INTERVAL`] (CCS-514).
    written_health: std::sync::Mutex<HashMap<String, WrittenHealth>>,
    /// Number of `provider_health` writes issued (observability / tests).
    health_writes: AtomicU64,
}

impl ProviderRouter {
    /// 创建新的供应商路由器
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            circuit_breakers: Arc::new(RwLock::new(HashMap::new())),
            written_health: std::sync::Mutex::new(HashMap::new()),
            health_writes: AtomicU64::new(0),
        }
    }

    /// Number of `provider_health` writes issued since start.
    #[cfg(test)]
    pub fn health_write_count(&self) -> u64 {
        self.health_writes.load(Ordering::Relaxed)
    }

    /// Whether a result must be written to `provider_health`: every failure
    /// (the failure count changes) and the first success after a failure;
    /// a success streak only refreshes its row every [`HEALTHY_REFRESH_INTERVAL`].
    fn health_write_needed(&self, key: &str, success: bool) -> bool {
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
            key.to_string(),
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
        let mut result = Vec::new();
        let mut total_providers = 0usize;
        let mut circuit_open_count = 0usize;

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

                let circuit_key = format!("{app_type}:{}", provider.id);
                let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;

                if breaker.is_available().await {
                    result.push(provider);
                } else {
                    circuit_open_count += 1;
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
                    result.push(current);
                }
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
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        let failure_threshold = breaker.failure_threshold();

        if success {
            breaker.record_success(used_half_open_permit).await;
        } else {
            super::metrics::global().upstream_error();
            breaker
                .record_failure_with_reason(used_half_open_permit, reason)
                .await;
        }

        // 2. 更新数据库健康状态：只在状态变化时写（CCS-514）。
        //    同步 SQLite 写入放到阻塞线程池，避免阻塞 tokio worker
        if !self.health_write_needed(&circuit_key, success) {
            return Ok(());
        }
        self.health_writes.fetch_add(1, Ordering::Relaxed);
        let db = self.db.clone();
        let provider_id_owned = provider_id.to_string();
        let app_type_owned = app_type.to_string();
        tokio::task::spawn_blocking(move || {
            db.update_provider_health_with_threshold_sync(
                &provider_id_owned,
                &app_type_owned,
                success,
                error_msg,
                failure_threshold,
            )
        })
        .await
        .map_err(|e| AppError::Message(format!("health update task failed: {e}")))??;
        // CCS-527: let the UI refresh health instead of polling it.
        crate::ui_events::emit_provider_health_changed();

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
    ///
    /// 配置读取（会访问数据库）在锁外完成，避免持有全局写锁跨 await 阻塞所有应用的路由。
    async fn get_or_create_circuit_breaker(&self, key: &str) -> Arc<CircuitBreaker> {
        {
            let breakers = self.circuit_breakers.read().await;
            if let Some(breaker) = breakers.get(key) {
                return breaker.clone();
            }
        }

        // 从 key 中提取 app_type (格式: "app_type:provider_id")
        let app_type = key.split(':').next().unwrap_or("claude");
        let config = match self.db.get_proxy_config_for_app(app_type).await {
            Ok(app_config) => CircuitBreakerConfig::from(&app_config),
            Err(_) => CircuitBreakerConfig::default(),
        };
        let candidate = Arc::new(CircuitBreaker::new(config));

        // 双重检查：并发创建时以先插入者为准
        let mut breakers = self.circuit_breakers.write().await;
        breakers.entry(key.to_string()).or_insert(candidate).clone()
    }

    /// 获取（或创建）指定供应商的熔断器，用于创建 [`HalfOpenPermitGuard`]
    pub async fn breaker_for(&self, provider_id: &str, app_type: &str) -> Arc<CircuitBreaker> {
        self.get_or_create_circuit_breaker(&format!("{app_type}:{provider_id}"))
            .await
    }

    /// 删除供应商后移除其熔断器，避免内存中残留陈旧状态
    pub async fn remove_provider_breakers(&self, provider_id: &str) {
        let suffix = format!(":{provider_id}");
        self.circuit_breakers
            .write()
            .await
            .retain(|key, _| !key.ends_with(&suffix));
        self.written_health
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|key, _| !key.ends_with(&suffix));
    }

    /// 该应用是否开启了自动故障转移
    pub async fn is_failover_enabled(&self, app_type: &str) -> bool {
        self.db
            .get_proxy_config_for_app(app_type)
            .await
            .map(|c| c.auto_failover_enabled)
            .unwrap_or(false)
    }

    /// 列出某应用所有已创建熔断器的状态（provider_id → stats）
    pub async fn list_circuit_breaker_stats(
        &self,
        app_type: &str,
    ) -> Vec<(String, crate::proxy::circuit_breaker::CircuitBreakerStats)> {
        let prefix = format!("{app_type}:");
        let breakers: Vec<(String, Arc<CircuitBreaker>)> = self
            .circuit_breakers
            .read()
            .await
            .iter()
            .filter_map(|(k, v)| {
                k.strip_prefix(&prefix)
                    .map(|id| (id.to_string(), v.clone()))
            })
            .collect();
        let mut out = Vec::with_capacity(breakers.len());
        for (id, breaker) in breakers {
            out.push((id, breaker.get_stats().await));
        }
        out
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
}
