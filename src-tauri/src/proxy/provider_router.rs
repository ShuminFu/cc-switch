//! 供应商路由器模块
//!
//! 负责选择和管理代理目标供应商，实现智能故障转移

use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::circuit_breaker::{CircuitBreaker, CircuitBreakerConfig, ProbePermit};
use crate::proxy::config_snapshot::{AppConfigSnapshot, ConfigSnapshotCache};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::{mpsc, RwLock};

/// One provider_health upsert, applied by the router's background writer.
struct HealthWrite {
    provider_id: String,
    app_type: String,
    success: bool,
    error_msg: Option<String>,
    /// Breaker state after this outcome: the DB flag mirrors it (Open = unhealthy).
    healthy: bool,
    /// Health-clear epoch the write was queued under; stale writes are dropped.
    epoch: u64,
}

/// Dedup state: keys whose last stored outcome was a healthy success, valid for
/// one health-clear epoch.
#[derive(Default)]
struct HealthDedup {
    epoch: u64,
    healthy_recorded: HashSet<String>,
}

/// Writes provider health off the request task, in submission order, and skips
/// success writes for providers whose stored row is already healthy.
struct HealthRecorder {
    db: Arc<Database>,
    dedup: Mutex<HealthDedup>,
    sender: OnceLock<mpsc::UnboundedSender<HealthWrite>>,
}

impl HealthRecorder {
    fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            dedup: Mutex::new(HealthDedup::default()),
            sender: OnceLock::new(),
        }
    }

    /// Decide whether this outcome needs a DB write (a repeated healthy success
    /// does not) and, if so, hand it to `write` — both under the dedup lock, so
    /// concurrent outcomes for a key are queued in the order they were decided.
    fn record_with(
        &self,
        provider_id: &str,
        app_type: &str,
        success: bool,
        error_msg: Option<String>,
        healthy: bool,
        write: impl FnOnce(HealthWrite),
    ) {
        let mut dedup = self.dedup.lock().unwrap_or_else(|e| e.into_inner());
        let epoch = crate::database::provider_health_epoch();
        if dedup.epoch != epoch {
            // Health rows were cleared: nothing stored is known to be healthy.
            dedup.epoch = epoch;
            dedup.healthy_recorded.clear();
        }
        let key = format!("{app_type}:{provider_id}");
        let needed = if success && healthy {
            dedup.healthy_recorded.insert(key)
        } else {
            dedup.healthy_recorded.remove(&key);
            true
        };
        if needed {
            write(HealthWrite {
                provider_id: provider_id.to_string(),
                app_type: app_type.to_string(),
                success,
                error_msg,
                healthy,
                epoch,
            });
        }
    }

    fn record(
        &self,
        provider_id: &str,
        app_type: &str,
        success: bool,
        error_msg: Option<String>,
        healthy: bool,
    ) {
        let sender = self.sender();
        self.record_with(
            provider_id,
            app_type,
            success,
            error_msg,
            healthy,
            |write| {
                let _ = sender.send(write);
            },
        );
    }

    /// Forget the dedup state of `key` ("app_type:provider_id"), e.g. after a
    /// manual breaker reset, so the next outcome is written.
    fn forget(&self, key: &str) {
        self.dedup
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .healthy_recorded
            .remove(key);
    }

    fn sender(&self) -> &mpsc::UnboundedSender<HealthWrite> {
        self.sender.get_or_init(|| {
            let (tx, mut rx) = mpsc::unbounded_channel::<HealthWrite>();
            let db = self.db.clone();
            tokio::spawn(async move {
                while let Some(write) = rx.recv().await {
                    if let Err(e) = db
                        .update_provider_health_at_epoch(
                            &write.provider_id,
                            &write.app_type,
                            write.success,
                            write.error_msg,
                            write.healthy,
                            write.epoch,
                        )
                        .await
                    {
                        log::warn!(
                            "[{}] 更新供应商 {} 健康状态失败: {e}",
                            write.app_type,
                            write.provider_id
                        );
                    }
                }
            });
            tx
        })
    }
}

/// 供应商路由器
pub struct ProviderRouter {
    /// 数据库连接
    #[cfg_attr(not(test), allow(dead_code))]
    db: Arc<Database>,
    /// 熔断器管理器 - key 格式: "app_type:provider_id"
    circuit_breakers: Arc<RwLock<HashMap<String, Arc<CircuitBreaker>>>>,
    /// Per-request configuration, rebuilt from SQLite only when it changes.
    snapshots: ConfigSnapshotCache,
    health: Arc<HealthRecorder>,
}

impl ProviderRouter {
    /// 创建新的供应商路由器
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            snapshots: ConfigSnapshotCache::new(db.clone()),
            health: Arc::new(HealthRecorder::new(db.clone())),
            db,
            circuit_breakers: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// The access guard's caller token and allow flag, kept in memory (CCS-208).
    pub(crate) fn caller_auth(
        &self,
    ) -> Result<Arc<crate::proxy::caller_auth::CallerAuthSettings>, AppError> {
        self.snapshots.caller_auth()
    }

    /// How many times the configuration snapshots were rebuilt from SQLite.
    #[cfg(test)]
    pub(crate) fn snapshot_build_count(&self) -> usize {
        self.snapshots.build_count()
    }

    /// How many times the caller token and allow flag were loaded from SQLite.
    #[cfg(test)]
    pub(crate) fn caller_auth_load_count(&self) -> usize {
        self.snapshots.caller_auth_load_count()
    }

    /// The in-memory configuration snapshot for `app_type`.
    pub async fn config_snapshot(
        &self,
        app_type: &str,
    ) -> Result<Arc<AppConfigSnapshot>, AppError> {
        self.snapshots.get(app_type).await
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

        // 配置来自内存快照（proxy_config / 供应商 / 故障转移队列变更时才重读 SQLite）
        let snapshot = self.snapshots.get(app_type).await?;

        if snapshot.app_config.auto_failover_enabled {
            // 故障转移开启：仅按队列顺序依次尝试（P1 → P2 → ...），顺序与 DAO / 前端展示一致
            total_providers = snapshot.failover_providers.len();

            for provider in snapshot.failover_providers.iter().cloned() {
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
            if let Some(current) = snapshot.current_provider.clone() {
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
    /// 返回 `None` 表示熔断器拒绝本次请求。返回的 [`ProviderPermit`] 是 RAII 守卫：
    /// 调用方应通过 `record_success` / `record_failure` / `release_neutral` 结算；
    /// 未结算即被 drop（请求被取消）时会中性归还 HalfOpen 探测名额。
    pub async fn allow_provider_request(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<ProviderPermit> {
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        let probe = breaker.acquire_permit(&circuit_key).await?;
        Some(ProviderPermit {
            probe,
            breaker,
            health: self.health.clone(),
            provider_id: provider_id.to_string(),
            app_type: app_type.to_string(),
        })
    }

    /// 跳过熔断器检查时使用的许可（单 Provider 场景）：不占用探测名额，
    /// 但结算时仍会记录健康度。
    pub async fn bypass_permit(&self, provider_id: &str, app_type: &str) -> ProviderPermit {
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        ProviderPermit {
            probe: ProbePermit::untracked(),
            breaker,
            health: self.health.clone(),
            provider_id: provider_id.to_string(),
            app_type: app_type.to_string(),
        }
    }

    /// 记录供应商请求结果（测试辅助；生产路径经由 [`ProviderPermit`] 结算）
    #[cfg(test)]
    pub async fn record_result(
        &self,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: bool,
        success: bool,
        error_msg: Option<String>,
    ) -> Result<(), AppError> {
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        if used_half_open_permit {
            breaker.release_half_open_permit();
        }
        breaker.record_for_epoch(None, !success);
        // Test helper: write synchronously so assertions can read the row.
        let healthy = !breaker.is_open();
        let mut pending = None;
        self.health.record_with(
            provider_id,
            app_type,
            success,
            error_msg,
            healthy,
            |write| pending = Some(write),
        );
        if let Some(write) = pending {
            self.db
                .update_provider_health_at_epoch(
                    &write.provider_id,
                    &write.app_type,
                    write.success,
                    write.error_msg,
                    write.healthy,
                    write.epoch,
                )
                .await?;
        }
        Ok(())
    }

    /// 重置熔断器（手动恢复）
    pub async fn reset_circuit_breaker(&self, circuit_key: &str) {
        self.health.forget(circuit_key);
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

    /// 获取熔断器状态（未创建熔断器——该供应商尚未经过代理——时为 None）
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

        // 如果不存在，获取写锁创建
        let mut breakers = self.circuit_breakers.write().await;

        // 双重检查，防止竞争条件
        if let Some(breaker) = breakers.get(key) {
            return breaker.clone();
        }

        // 从 key 中提取 app_type (格式: "app_type:provider_id")
        let app_type = key.split(':').next().unwrap_or("claude");

        // 按应用独立读取熔断器配置
        let config = match self.snapshots.get(app_type).await {
            Ok(snapshot) => CircuitBreakerConfig::from(&snapshot.app_config),
            Err(_) => CircuitBreakerConfig::default(),
        };

        let breaker = Arc::new(CircuitBreaker::new(config));
        breakers.insert(key.to_string(), breaker.clone());

        breaker
    }
}

/// 更新熔断器与数据库健康状态
///
/// `after_breaker_update` 在熔断器状态更新之后、数据库写入之前同步调用，
/// 供 [`ProviderPermit`] 在此时归还 HalfOpen 探测名额：探测失败时熔断器已转为 Open，
/// 归还名额后不会再放行第二个探测。
#[allow(clippy::too_many_arguments)]
fn record_outcome(
    health: &HealthRecorder,
    breaker: &CircuitBreaker,
    provider_id: &str,
    app_type: &str,
    epoch: Option<u64>,
    success: bool,
    error_msg: Option<String>,
    after_breaker_update: impl FnOnce(),
) -> Result<(), AppError> {
    // 1. 更新熔断器状态
    // 结果按放行时的代次记录：熔断器此后已转换过状态时（迟到的请求）忽略。
    breaker.record_for_epoch(epoch, !success);
    after_breaker_update();

    // 2. 数据库健康状态交给后台写入（不在请求任务上读写 SQLite）。健康标志直接取
    //    熔断器状态（Open = 不健康，含错误率触发的熔断），连续成功不重复写入。
    let healthy = !breaker.is_open();
    health.record(provider_id, app_type, success, error_msg, healthy);

    Ok(())
}

/// 单次转发尝试的放行许可（RAII 守卫）
///
/// 所有结果都必须经由该守卫的消费式方法结算，保证每次尝试恰好结算一次：
/// - `record_success` / `record_failure`：计入熔断器与数据库健康度
/// - `release_neutral`：不计入健康度，仅归还 HalfOpen 探测名额
///
/// 未结算即被 drop 时（请求 future 被取消），内部的 [`ProbePermit`] 会同步、中性地
/// 归还探测名额并记录 ClientAbort 日志，健康计数与数据库均不受影响。
#[must_use = "provider permits must be settled"]
pub struct ProviderPermit {
    probe: ProbePermit,
    breaker: Arc<CircuitBreaker>,
    health: Arc<HealthRecorder>,
    provider_id: String,
    app_type: String,
}

impl ProviderPermit {
    /// 本许可是否占用了 HalfOpen 探测名额
    pub fn used_half_open_permit(&self) -> bool {
        self.probe.used_half_open_permit()
    }

    /// 记录成功（熔断器状态更新后才归还探测名额）
    pub async fn record_success(self) -> Result<(), AppError> {
        self.record(true, None).await
    }

    /// 记录失败（熔断器状态更新后才归还探测名额）
    pub async fn record_failure(self, error_msg: String) -> Result<(), AppError> {
        self.record(false, Some(error_msg)).await
    }

    /// 中性释放：不影响健康统计，仅归还探测名额
    pub fn release_neutral(self) {
        self.probe.release_neutral();
    }

    async fn record(self, success: bool, error_msg: Option<String>) -> Result<(), AppError> {
        let Self {
            probe,
            breaker,
            health,
            provider_id,
            app_type,
        } = self;
        // 先更新熔断器（探测失败 → Open），再同步归还名额，避免名额归还与状态更新之间
        // 放行第二个 HalfOpen 探测。名额由守卫归还（按放行代次，过期代次为 no-op）。
        // 若在归还前被取消，守卫的 Drop 会中性归还名额。
        let epoch = probe.epoch();
        record_outcome(
            &health,
            &breaker,
            &provider_id,
            &app_type,
            epoch,
            success,
            error_msg,
            move || {
                let _ = probe.settle();
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::proxy::circuit_breaker::CircuitState;
    use crate::test_support::TestHome;
    use serde_json::json;
    use serial_test::serial;

    #[tokio::test]
    #[serial]
    async fn test_provider_router_creation() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = ProviderRouter::new(db);

        let breaker = router.get_or_create_circuit_breaker("claude:test").await;
        assert!(breaker.allow_request().await.allowed);
    }

    #[tokio::test]
    #[serial]
    async fn test_failover_disabled_uses_current_provider() {
        let _home = TestHome::new();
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
        let _home = TestHome::new();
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
        db.set_auto_failover_flag("claude", true).unwrap();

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
        let _home = TestHome::new();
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

        db.set_auto_failover_flag("claude", true).unwrap();

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();

        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "b");
    }

    #[tokio::test]
    #[serial]
    async fn test_select_providers_does_not_consume_half_open_permit() {
        let _home = TestHome::new();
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
        db.set_auto_failover_flag("claude", true).unwrap();

        let router = ProviderRouter::new(db.clone());

        router
            .record_result("b", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();

        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(providers.len(), 2);

        let permit = router.allow_provider_request("b", "claude").await;
        assert!(permit.is_some());
    }

    #[tokio::test]
    #[serial]
    async fn test_release_permit_neutral_frees_half_open_slot() {
        let _home = TestHome::new();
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
        db.set_auto_failover_flag("claude", true).unwrap();

        let router = ProviderRouter::new(db.clone());

        // 触发熔断：1 次失败
        router
            .record_result("a", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();

        // 第一次请求：获取 HalfOpen 探测名额
        let first = router
            .allow_provider_request("a", "claude")
            .await
            .expect("first probe allowed");
        assert!(first.used_half_open_permit());

        // 第二次请求应被拒绝（名额已被占用）
        assert!(router.allow_provider_request("a", "claude").await.is_none());

        // 使用 release_neutral 释放名额（不影响健康统计）
        first.release_neutral();

        // 第三次请求应被允许（名额已释放）
        let third = router
            .allow_provider_request("a", "claude")
            .await
            .expect("third probe allowed");
        assert!(third.used_half_open_permit());
        third.release_neutral();
    }

    async fn wait_for_health<F>(db: &Database, check: F) -> crate::proxy::types::ProviderHealth
    where
        F: Fn(&crate::proxy::types::ProviderHealth) -> bool,
    {
        for _ in 0..200 {
            let health = db.get_provider_health("a", "claude").await.unwrap();
            if check(&health) {
                return health;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("health row never reached the expected state");
    }

    #[tokio::test]
    #[serial]
    async fn repeated_successes_write_health_once_off_the_request_task() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider_a).unwrap();
        let router = ProviderRouter::new(db.clone());

        let permit = router.bypass_permit("a", "claude").await;
        permit.record_failure("boom".to_string()).await.unwrap();
        wait_for_health(&db, |h| h.consecutive_failures == 1).await;

        let permit = router.bypass_permit("a", "claude").await;
        permit.record_success().await.unwrap();
        let first = wait_for_health(&db, |h| h.consecutive_failures == 0).await;

        for _ in 0..5 {
            let permit = router.bypass_permit("a", "claude").await;
            permit.record_success().await.unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let after = db.get_provider_health("a", "claude").await.unwrap();
        assert_eq!(
            after.updated_at, first.updated_at,
            "repeated successes must not rewrite provider_health"
        );
    }

    #[tokio::test]
    #[serial]
    async fn health_write_queued_before_a_clear_does_not_recreate_the_row() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let recorder = HealthRecorder::new(db.clone());
        let mut queued = None;
        recorder.record_with("a", "claude", false, Some("boom".into()), true, |write| {
            queued = Some(write)
        });
        let queued = queued.expect("a failure is always written");

        db.clear_all_provider_health().await.unwrap();
        db.update_provider_health_at_epoch(
            &queued.provider_id,
            &queued.app_type,
            queued.success,
            queued.error_msg,
            queued.healthy,
            queued.epoch,
        )
        .await
        .unwrap();

        let health = db.get_provider_health("a", "claude").await.unwrap();
        assert_eq!(health.consecutive_failures, 0, "stale write was dropped");
        assert!(health.last_failure_at.is_none());
    }

    #[tokio::test]
    #[serial]
    async fn health_clear_and_breaker_reset_forget_recorded_successes() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = ProviderRouter::new(db.clone());
        let writes = |router: &ProviderRouter| {
            let mut written = false;
            router
                .health
                .record_with("a", "claude", true, None, true, |_| written = true);
            written
        };
        assert!(writes(&router));
        assert!(!writes(&router), "a repeated healthy success is skipped");

        db.clear_all_provider_health().await.unwrap();
        assert!(writes(&router), "after a clear the success is stored again");

        router.reset_circuit_breaker("claude:a").await;
        assert!(writes(&router), "after a reset the success is stored again");
        assert!(!writes(&router));
    }

    #[tokio::test]
    #[serial]
    async fn error_rate_trip_marks_provider_unhealthy_and_reports_stats() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider_a).unwrap();
        let router = ProviderRouter::new(db.clone());
        assert!(router
            .get_circuit_breaker_stats("a", "claude")
            .await
            .is_none());

        let breaker = router.get_or_create_circuit_breaker("claude:a").await;
        breaker
            .update_config(CircuitBreakerConfig {
                failure_threshold: 100,
                error_rate_threshold: 0.5,
                min_requests: 4,
                timeout_seconds: 60,
                ..Default::default()
            })
            .await;
        for success in [true, false, true, false] {
            router
                .record_result("a", "claude", false, success, None)
                .await
                .unwrap();
        }

        let stats = router
            .get_circuit_breaker_stats("a", "claude")
            .await
            .unwrap();
        assert_eq!(stats.state, CircuitState::Open);
        assert!(stats.seconds_until_half_open.is_some_and(|s| s <= 60));
        assert_eq!(stats.half_open_in_flight, 0);
        let health = db.get_provider_health("a", "claude").await.unwrap();
        assert!(
            !health.is_healthy,
            "an error-rate trip must show as unhealthy even below the failure threshold"
        );
        assert_eq!(health.consecutive_failures, 1);
    }

    #[tokio::test]
    #[serial]
    async fn select_providers_sees_dao_edits_on_next_request() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for id in ["a", "b"] {
            db.save_provider(
                "claude",
                &Provider::with_id(id.to_string(), id.to_string(), json!({}), None),
            )
            .unwrap();
        }
        db.set_current_provider("claude", "a").unwrap();
        let router = ProviderRouter::new(db.clone());
        let ids =
            |providers: Vec<Provider>| providers.into_iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids(router.select_providers("claude").await.unwrap()), ["a"]);

        db.set_current_provider("claude", "b").unwrap();
        assert_eq!(ids(router.select_providers("claude").await.unwrap()), ["b"]);

        db.add_to_failover_queue("claude", "a").unwrap();
        db.add_to_failover_queue("claude", "b").unwrap();
        db.set_auto_failover_flag("claude", true).unwrap();
        assert_eq!(
            ids(router.select_providers("claude").await.unwrap()),
            ["a", "b"]
        );
    }

    #[tokio::test]
    #[serial]
    async fn test_dropped_permit_is_released_neutrally() {
        let _home = TestHome::new();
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
        db.save_provider("claude", &provider_a).unwrap();

        let router = ProviderRouter::new(db.clone());
        router
            .record_result("a", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();

        let stats_before = router
            .get_circuit_breaker_stats("a", "claude")
            .await
            .unwrap();
        let health_before = db.get_provider_health("a", "claude").await.unwrap();

        let permit = router
            .allow_provider_request("a", "claude")
            .await
            .expect("probe allowed");
        assert!(permit.used_half_open_permit());
        assert!(router.allow_provider_request("a", "claude").await.is_none());

        // 模拟请求被取消：守卫未结算即被 drop
        drop(permit);

        // 健康计数与数据库健康行均不受影响（中性释放）
        let stats_after = router
            .get_circuit_breaker_stats("a", "claude")
            .await
            .unwrap();
        assert_eq!(stats_after.state, CircuitState::HalfOpen);
        assert_eq!(
            stats_after.consecutive_failures,
            stats_before.consecutive_failures
        );
        assert_eq!(stats_after.total_requests, stats_before.total_requests);
        assert_eq!(stats_after.failed_requests, stats_before.failed_requests);
        let health_after = db.get_provider_health("a", "claude").await.unwrap();
        assert_eq!(
            health_after.consecutive_failures,
            health_before.consecutive_failures
        );
        assert_eq!(health_after.is_healthy, health_before.is_healthy);
        assert_eq!(health_after.updated_at, health_before.updated_at);

        // 名额已归还：下一次请求可以再次探测
        let next = router
            .allow_provider_request("a", "claude")
            .await
            .expect("probe allowed after drop");
        assert!(next.used_half_open_permit());
        next.release_neutral();
    }

    #[tokio::test]
    #[serial]
    async fn test_failed_probe_opens_breaker_before_slot_is_released() {
        let _home = TestHome::new();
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
        db.save_provider("claude", &provider_a).unwrap();

        let router = ProviderRouter::new(db.clone());
        router
            .record_result("a", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();

        let breaker = router.get_or_create_circuit_breaker("claude:a").await;
        let probe = breaker
            .acquire_permit("claude:a")
            .await
            .expect("probe allowed");
        assert!(probe.used_half_open_permit());

        // 归还名额的那一刻，熔断器必须已经因探测失败转为 Open
        let state_at_release = std::sync::Arc::new(std::sync::Mutex::new(None));
        let observed = state_at_release.clone();
        let observer = breaker.clone();
        let epoch = probe.epoch();
        record_outcome(
            &router.health,
            &breaker,
            "a",
            "claude",
            epoch,
            false,
            Some("probe failed".to_string()),
            move || {
                *observed.lock().unwrap() = Some(futures::executor::block_on(observer.get_state()));
                let _ = probe.settle();
            },
        )
        .unwrap();

        assert_eq!(*state_at_release.lock().unwrap(), Some(CircuitState::Open));
    }
}
