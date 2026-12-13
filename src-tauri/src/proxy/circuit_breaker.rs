//! 熔断器模块
//!
//! 实现熔断器模式，用于防止向不健康的供应商发送请求

use super::log_codes::cb as log_cb;
use super::types::AppProxyConfig;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// HalfOpen 探测名额的最长占用时间（兜底回收）。
///
/// 探测名额在收到上游响应头（或请求失败）时就会被结算，正常情况下远小于此值。
/// 超过该时长仍未结算的名额视为泄漏（例如持有者被意外遗忘），下一次
/// `allow_request()` 会将其回收，避免 Provider 永久卡在 HalfOpen。
pub const HALF_OPEN_PROBE_RECLAIM_AFTER: Duration = Duration::from_secs(600);

/// 熔断器状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CircuitState {
    /// 关闭状态 - 正常工作
    Closed,
    /// 打开状态 - 熔断激活，拒绝请求
    Open,
    /// 半开状态 - 尝试恢复，允许部分请求通过
    HalfOpen,
}

impl std::fmt::Display for CircuitState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CircuitState::Closed => write!(f, "closed"),
            CircuitState::Open => write!(f, "open"),
            CircuitState::HalfOpen => write!(f, "half_open"),
        }
    }
}

/// 熔断器配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CircuitBreakerConfig {
    /// 失败阈值 - 连续失败多少次后打开熔断器
    pub failure_threshold: u32,
    /// 成功阈值 - 半开状态下成功多少次后关闭熔断器
    pub success_threshold: u32,
    /// 超时时间 - 熔断器打开后多久尝试半开（秒）
    pub timeout_seconds: u64,
    /// 错误率阈值 - 错误率超过此值时打开熔断器 (0.0-1.0)
    pub error_rate_threshold: f64,
    /// 最小请求数 - 计算错误率前的最小请求数
    pub min_requests: u32,
}

impl From<&AppProxyConfig> for CircuitBreakerConfig {
    fn from(config: &AppProxyConfig) -> Self {
        Self {
            failure_threshold: config.circuit_failure_threshold,
            success_threshold: config.circuit_success_threshold,
            timeout_seconds: config.circuit_timeout_seconds as u64,
            error_rate_threshold: config.circuit_error_rate_threshold,
            min_requests: config.circuit_min_requests,
        }
    }
}

impl From<&crate::proxy::types::FailoverTuning> for CircuitBreakerConfig {
    fn from(config: &crate::proxy::types::FailoverTuning) -> Self {
        Self {
            failure_threshold: config.circuit_failure_threshold,
            success_threshold: config.circuit_success_threshold,
            timeout_seconds: config.circuit_timeout_seconds as u64,
            error_rate_threshold: config.circuit_error_rate_threshold,
            min_requests: config.circuit_min_requests,
        }
    }
}

impl Default for CircuitBreakerConfig {
    fn default() -> Self {
        Self {
            failure_threshold: 4,
            success_threshold: 2,
            timeout_seconds: 60,
            error_rate_threshold: 0.6,
            min_requests: 10,
        }
    }
}

/// 熔断器实例
pub struct CircuitBreaker {
    /// 当前状态
    state: Arc<RwLock<CircuitState>>,
    /// 连续失败计数
    consecutive_failures: Arc<AtomicU32>,
    /// 连续成功计数（半开状态）
    consecutive_successes: Arc<AtomicU32>,
    /// 总请求计数
    total_requests: Arc<AtomicU32>,
    /// 失败请求计数
    failed_requests: Arc<AtomicU32>,
    /// 上次打开时间
    last_opened_at: Arc<RwLock<Option<Instant>>>,
    /// 配置（支持热更新）
    config: Arc<RwLock<CircuitBreakerConfig>>,
    /// 半开状态已放行的请求数（用于限流）
    half_open_requests: Arc<AtomicU32>,
    /// 探测名额代次：每次重置/回收名额时递增，使过期 permit 的释放成为 no-op
    probe_generation: AtomicU64,
    /// 当前探测名额被占用的时间点（用于兜底回收）
    probe_taken_at: Mutex<Option<tokio::time::Instant>>,
    /// 探测名额兜底回收阈值
    probe_reclaim_after: Duration,
}

/// 熔断器放行结果
///
/// `used_half_open_permit` 表示本次放行是否占用了 HalfOpen 探测名额。
/// 调用方应在请求结束后把该值传回 `record_success` / `record_failure` 用于正确释放名额。
#[derive(Debug, Clone, Copy)]
pub struct AllowResult {
    pub allowed: bool,
    pub used_half_open_permit: bool,
}

impl CircuitBreaker {
    /// 创建新的熔断器
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            state: Arc::new(RwLock::new(CircuitState::Closed)),
            consecutive_failures: Arc::new(AtomicU32::new(0)),
            consecutive_successes: Arc::new(AtomicU32::new(0)),
            total_requests: Arc::new(AtomicU32::new(0)),
            failed_requests: Arc::new(AtomicU32::new(0)),
            last_opened_at: Arc::new(RwLock::new(None)),
            config: Arc::new(RwLock::new(config)),
            half_open_requests: Arc::new(AtomicU32::new(0)),
            probe_generation: AtomicU64::new(0),
            probe_taken_at: Mutex::new(None),
            probe_reclaim_after: HALF_OPEN_PROBE_RECLAIM_AFTER,
        }
    }

    /// 获取放行许可，并以 RAII 守卫的形式返回。
    ///
    /// - `None`：熔断器拒绝本次请求
    /// - `Some(permit)`：放行；若占用了 HalfOpen 探测名额，守卫在被结算或 drop 时归还名额
    ///
    /// 守卫未经结算就被 drop（例如客户端断连导致请求 future 被取消）时，
    /// 名额会以中性方式同步归还（不影响健康统计），并记录一条 ClientAbort 日志。
    pub async fn acquire_permit(self: &Arc<Self>, label: &str) -> Option<ProbePermit> {
        let result = self.allow_request().await;
        if !result.allowed {
            return None;
        }
        if !result.used_half_open_permit {
            return Some(ProbePermit::untracked());
        }
        Some(ProbePermit {
            slot: Some(ProbeSlot {
                breaker: self.clone(),
                generation: self.probe_generation.load(Ordering::SeqCst),
            }),
            label: label.to_string(),
        })
    }

    /// 更新熔断器配置（热更新，不重置状态）
    pub async fn update_config(&self, new_config: CircuitBreakerConfig) {
        *self.config.write().await = new_config;
    }

    /// 判断当前 Provider 是否“可被纳入候选链路”
    ///
    /// 这个方法不会占用 HalfOpen 探测名额，仅用于路由选择阶段的“可用性判断”：
    /// - Closed / HalfOpen：可用（返回 true）
    /// - Open：若超时到达则切到 HalfOpen 并返回 true，否则返回 false
    ///
    /// 注意：真正发起请求前仍需调用 `allow_request()` 来获取 HalfOpen 探测名额，
    /// 并在请求结束后通过 `record_success()` / `record_failure()` 释放。
    pub async fn is_available(&self) -> bool {
        let state = *self.state.read().await;
        let config = self.config.read().await;

        match state {
            CircuitState::Closed | CircuitState::HalfOpen => true,
            CircuitState::Open => {
                if let Some(opened_at) = *self.last_opened_at.read().await {
                    if opened_at.elapsed().as_secs() >= config.timeout_seconds {
                        drop(config); // 释放读锁再转换状态
                        log::info!(
                            "[{}] 熔断器 Open → HalfOpen (超时恢复)",
                            log_cb::OPEN_TO_HALF_OPEN
                        );
                        self.transition_to_half_open().await;
                        return true;
                    }
                }
                false
            }
        }
    }

    /// 检查是否允许请求通过
    pub async fn allow_request(&self) -> AllowResult {
        let state = *self.state.read().await;

        match state {
            CircuitState::Closed => AllowResult {
                allowed: true,
                used_half_open_permit: false,
            },
            CircuitState::Open => {
                let config = self.config.read().await;
                // 检查是否应该尝试半开
                if let Some(opened_at) = *self.last_opened_at.read().await {
                    if opened_at.elapsed().as_secs() >= config.timeout_seconds {
                        drop(config); // 释放读锁再转换状态
                        log::info!(
                            "[{}] 熔断器 Open → HalfOpen (超时恢复)",
                            log_cb::OPEN_TO_HALF_OPEN
                        );
                        self.transition_to_half_open().await;

                        // 转换后按当前状态决定是否需要获取 HalfOpen 探测名额
                        let current_state = *self.state.read().await;
                        return match current_state {
                            CircuitState::Closed => AllowResult {
                                allowed: true,
                                used_half_open_permit: false,
                            },
                            CircuitState::HalfOpen => self.allow_half_open_probe(),
                            CircuitState::Open => AllowResult {
                                allowed: false,
                                used_half_open_permit: false,
                            },
                        };
                    }
                }

                AllowResult {
                    allowed: false,
                    used_half_open_permit: false,
                }
            }
            CircuitState::HalfOpen => self.allow_half_open_probe(),
        }
    }

    /// 记录成功
    pub async fn record_success(&self, used_half_open_permit: bool) {
        let state = *self.state.read().await;
        let config = self.config.read().await;

        if used_half_open_permit {
            self.release_half_open_permit();
        }

        // 重置失败计数
        self.consecutive_failures.store(0, Ordering::SeqCst);
        self.total_requests.fetch_add(1, Ordering::SeqCst);

        if state == CircuitState::HalfOpen {
            let successes = self.consecutive_successes.fetch_add(1, Ordering::SeqCst) + 1;

            if successes >= config.success_threshold {
                drop(config); // 释放读锁再转换状态
                log::info!(
                    "[{}] 熔断器 HalfOpen → Closed (恢复正常)",
                    log_cb::HALF_OPEN_TO_CLOSED
                );
                self.transition_to_closed().await;
            }
        }
    }

    /// 记录失败
    pub async fn record_failure(&self, used_half_open_permit: bool) {
        let state = *self.state.read().await;
        let config = self.config.read().await;

        if used_half_open_permit {
            self.release_half_open_permit();
        }

        // 更新计数器
        let failures = self.consecutive_failures.fetch_add(1, Ordering::SeqCst) + 1;
        self.total_requests.fetch_add(1, Ordering::SeqCst);
        self.failed_requests.fetch_add(1, Ordering::SeqCst);

        // 重置成功计数
        self.consecutive_successes.store(0, Ordering::SeqCst);

        // 检查是否应该打开熔断器
        match state {
            CircuitState::HalfOpen => {
                // HalfOpen 状态下失败，立即转为 Open
                log::warn!(
                    "[{}] 熔断器 HalfOpen 探测失败 → Open",
                    log_cb::HALF_OPEN_PROBE_FAILED
                );
                drop(config);
                self.transition_to_open().await;
            }
            CircuitState::Closed => {
                // 检查连续失败次数
                if failures >= config.failure_threshold {
                    log::warn!(
                        "[{}] 熔断器触发: 连续失败 {failures} 次 → Open",
                        log_cb::TRIGGERED_FAILURES
                    );
                    drop(config); // 释放读锁再转换状态
                    self.transition_to_open().await;
                } else {
                    // 检查错误率
                    let total = self.total_requests.load(Ordering::SeqCst);
                    let failed = self.failed_requests.load(Ordering::SeqCst);

                    if total >= config.min_requests {
                        let error_rate = failed as f64 / total as f64;

                        if error_rate >= config.error_rate_threshold {
                            log::warn!(
                                "[{}] 熔断器触发: 错误率 {:.1}% → Open",
                                log_cb::TRIGGERED_ERROR_RATE,
                                error_rate * 100.0
                            );
                            drop(config); // 释放读锁再转换状态
                            self.transition_to_open().await;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// 获取当前状态
    #[allow(dead_code)]
    pub async fn get_state(&self) -> CircuitState {
        *self.state.read().await
    }

    /// 获取统计信息
    #[allow(dead_code)]
    pub async fn get_stats(&self) -> CircuitBreakerStats {
        CircuitBreakerStats {
            state: *self.state.read().await,
            consecutive_failures: self.consecutive_failures.load(Ordering::SeqCst),
            consecutive_successes: self.consecutive_successes.load(Ordering::SeqCst),
            total_requests: self.total_requests.load(Ordering::SeqCst),
            failed_requests: self.failed_requests.load(Ordering::SeqCst),
        }
    }

    /// 重置熔断器（手动恢复）
    #[allow(dead_code)]
    pub async fn reset(&self) {
        log::info!("[{}] 熔断器手动重置 → Closed", log_cb::MANUAL_RESET);
        self.transition_to_closed().await;
    }

    fn allow_half_open_probe(&self) -> AllowResult {
        // 半开状态限流：只允许有限请求通过进行探测
        let max_half_open_requests = 1u32;
        let current = self.half_open_requests.fetch_add(1, Ordering::SeqCst);

        if current < max_half_open_requests {
            self.mark_probe_taken();
            return AllowResult {
                allowed: true,
                used_half_open_permit: true,
            };
        }

        // 超过限额，回退计数
        self.half_open_requests.fetch_sub(1, Ordering::SeqCst);

        // 兜底：名额被占用过久（持有者泄漏），回收并转交给本次请求
        if self.probe_slot_is_stale() {
            log::warn!(
                "[{}] HalfOpen 探测名额占用超过 {}s 未结算，回收并重新放行探测",
                log_cb::PROBE_RECLAIMED,
                self.probe_reclaim_after.as_secs()
            );
            // 递增代次：旧持有者之后的释放将成为 no-op，不会误释放新名额
            self.probe_generation.fetch_add(1, Ordering::SeqCst);
            self.mark_probe_taken();
            return AllowResult {
                allowed: true,
                used_half_open_permit: true,
            };
        }

        AllowResult {
            allowed: false,
            used_half_open_permit: false,
        }
    }

    fn mark_probe_taken(&self) {
        if let Ok(mut taken_at) = self.probe_taken_at.lock() {
            *taken_at = Some(tokio::time::Instant::now());
        }
    }

    fn probe_slot_is_stale(&self) -> bool {
        self.probe_taken_at
            .lock()
            .ok()
            .and_then(|taken_at| *taken_at)
            .is_some_and(|taken_at| taken_at.elapsed() >= self.probe_reclaim_after)
    }

    /// 释放指定代次的探测名额；代次不匹配（名额已被重置或回收）时不做任何事
    fn release_probe_slot(&self, generation: u64) {
        if self.probe_generation.load(Ordering::SeqCst) == generation {
            self.release_half_open_permit();
        }
    }

    /// 仅释放 HalfOpen permit，不影响健康统计
    ///
    /// 用于整流器等场景：请求结果不应计入 Provider 健康度，
    /// 但仍需释放占用的探测名额，避免 HalfOpen 状态卡死
    pub fn release_half_open_permit(&self) {
        let mut current = self.half_open_requests.load(Ordering::SeqCst);
        loop {
            if current == 0 {
                return;
            }

            match self.half_open_requests.compare_exchange(
                current,
                current - 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => return,
                Err(actual) => current = actual,
            }
        }
    }

    /// 转换到打开状态
    async fn transition_to_open(&self) {
        *self.state.write().await = CircuitState::Open;
        *self.last_opened_at.write().await = Some(Instant::now());
        self.consecutive_failures.store(0, Ordering::SeqCst);
        self.consecutive_successes.store(0, Ordering::SeqCst);
    }

    /// 转换到半开状态
    async fn transition_to_half_open(&self) {
        let mut state = self.state.write().await;
        if *state != CircuitState::Open {
            return;
        }

        *state = CircuitState::HalfOpen;
        self.consecutive_successes.store(0, Ordering::SeqCst);
        // 重置半开状态的请求限流计数；递增代次使上一轮遗留 permit 的释放成为 no-op
        self.probe_generation.fetch_add(1, Ordering::SeqCst);
        self.half_open_requests.store(0, Ordering::SeqCst);
    }

    /// 转换到关闭状态
    async fn transition_to_closed(&self) {
        *self.state.write().await = CircuitState::Closed;
        self.consecutive_failures.store(0, Ordering::SeqCst);
        self.consecutive_successes.store(0, Ordering::SeqCst);
        // 重置计数器
        self.total_requests.store(0, Ordering::SeqCst);
        self.failed_requests.store(0, Ordering::SeqCst);
    }
}

struct ProbeSlot {
    breaker: Arc<CircuitBreaker>,
    generation: u64,
}

/// 熔断器放行许可（RAII 守卫）
///
/// 每次转发尝试持有恰好一个守卫，并且必须通过消费式方法结算：
/// - [`ProbePermit::settle`]：交给调用方记录成功/失败前，同步归还探测名额
/// - [`ProbePermit::release_neutral`]：结果不计入健康度，仅归还探测名额
///
/// 若守卫未结算就被 drop（请求 future 被取消，例如客户端在等待首包时断开），
/// `Drop` 会同步、中性地归还 HalfOpen 探测名额，并记录 ClientAbort 日志，
/// 避免 Provider 永久卡在 HalfOpen。
#[must_use = "probe permits must be settled or released"]
pub struct ProbePermit {
    slot: Option<ProbeSlot>,
    label: String,
}

impl std::fmt::Debug for ProbePermit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProbePermit")
            .field("label", &self.label)
            .field("used_half_open_permit", &self.used_half_open_permit())
            .finish()
    }
}

impl ProbePermit {
    /// 不占用探测名额的许可（Closed 状态或跳过熔断器的场景）
    pub fn untracked() -> Self {
        Self {
            slot: None,
            label: String::new(),
        }
    }

    /// 本许可是否占用了 HalfOpen 探测名额
    pub fn used_half_open_permit(&self) -> bool {
        self.slot.is_some()
    }

    /// 结算许可：同步归还探测名额，返回是否占用过名额。
    ///
    /// 调用方随后应以 `used_half_open_permit=false` 记录成功/失败（名额已归还）。
    pub fn settle(mut self) -> bool {
        match self.slot.take() {
            Some(slot) => {
                slot.breaker.release_probe_slot(slot.generation);
                true
            }
            None => false,
        }
    }

    /// 中性释放：不影响健康统计，仅归还探测名额
    pub fn release_neutral(self) {
        let _ = self.settle();
    }
}

impl Drop for ProbePermit {
    fn drop(&mut self) {
        if let Some(slot) = self.slot.take() {
            slot.breaker.release_probe_slot(slot.generation);
            log::warn!(
                "[{}] [ClientAbort] {} 的 HalfOpen 探测请求在结算前被取消，已中性归还探测名额",
                log_cb::PROBE_ABANDONED,
                self.label
            );
        }
    }
}

/// 熔断器统计信息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CircuitBreakerStats {
    pub state: CircuitState,
    pub consecutive_failures: u32,
    pub consecutive_successes: u32,
    pub total_requests: u32,
    pub failed_requests: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_circuit_breaker_closed_to_open() {
        let config = CircuitBreakerConfig {
            failure_threshold: 3,
            ..Default::default()
        };
        let breaker = CircuitBreaker::new(config);

        // 初始状态应该是关闭
        assert_eq!(breaker.get_state().await, CircuitState::Closed);
        assert!(breaker.allow_request().await.allowed);

        // 记录 3 次失败
        for _ in 0..3 {
            breaker.record_failure(false).await;
        }

        // 应该转换到打开状态
        assert_eq!(breaker.get_state().await, CircuitState::Open);
        assert!(!breaker.allow_request().await.allowed);
    }

    #[tokio::test]
    async fn test_circuit_breaker_half_open_to_closed() {
        let config = CircuitBreakerConfig {
            failure_threshold: 2,
            success_threshold: 2,
            ..Default::default()
        };
        let breaker = CircuitBreaker::new(config);

        // 打开熔断器
        breaker.record_failure(false).await;
        breaker.record_failure(false).await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);

        // 手动转换到半开状态
        breaker.transition_to_half_open().await;
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);

        // 记录 2 次成功
        breaker.record_success(false).await;
        breaker.record_success(false).await;

        // 应该转换到关闭状态
        assert_eq!(breaker.get_state().await, CircuitState::Closed);
    }

    #[tokio::test]
    async fn test_half_open_transition_does_not_reset_inflight_permit() {
        let config = CircuitBreakerConfig {
            timeout_seconds: 0,
            ..Default::default()
        };
        let breaker = CircuitBreaker::new(config);

        // 进入 Open，然后由于 timeout_seconds=0，allow_request 会立即切换到 HalfOpen 并占用探测名额
        breaker.transition_to_open().await;
        let first = breaker.allow_request().await;
        assert!(first.allowed);
        assert!(first.used_half_open_permit);
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);

        // 模拟并发下的“重复 HalfOpen 转换调用”，不应重置 in-flight 计数
        breaker.transition_to_half_open().await;

        // 由于名额仍被占用，第二次请求应被拒绝
        let second = breaker.allow_request().await;
        assert!(!second.allowed);
        assert!(!second.used_half_open_permit);
    }

    #[tokio::test]
    async fn test_circuit_breaker_reset() {
        let config = CircuitBreakerConfig {
            failure_threshold: 2,
            ..Default::default()
        };
        let breaker = CircuitBreaker::new(config);

        // 打开熔断器
        breaker.record_failure(false).await;
        breaker.record_failure(false).await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);

        // 重置
        breaker.reset().await;
        assert_eq!(breaker.get_state().await, CircuitState::Closed);
        assert!(breaker.allow_request().await.allowed);
    }

    async fn half_open_breaker() -> Arc<CircuitBreaker> {
        let breaker = Arc::new(CircuitBreaker::new(CircuitBreakerConfig {
            timeout_seconds: 0,
            ..Default::default()
        }));
        breaker.transition_to_open().await;
        breaker
    }

    #[tokio::test]
    async fn dropped_unsettled_permit_releases_half_open_slot() {
        let breaker = half_open_breaker().await;

        let permit = breaker
            .acquire_permit("claude:p1")
            .await
            .expect("probe allowed");
        assert!(permit.used_half_open_permit());
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);
        assert!(breaker.acquire_permit("claude:p1").await.is_none());

        // 请求被取消：守卫未结算即 drop
        drop(permit);

        assert_eq!(breaker.half_open_requests.load(Ordering::SeqCst), 0);
        let next = breaker.allow_request().await;
        assert!(next.allowed);
        assert!(next.used_half_open_permit);
        // 中性释放：健康计数不变
        let stats = breaker.get_stats().await;
        assert_eq!(stats.state, CircuitState::HalfOpen);
        assert_eq!(stats.total_requests, 0);
        assert_eq!(stats.failed_requests, 0);
    }

    #[tokio::test]
    async fn settled_permit_is_not_released_twice() {
        let breaker = half_open_breaker().await;
        let permit = breaker.acquire_permit("claude:p1").await.unwrap();
        assert!(permit.settle());
        assert_eq!(breaker.half_open_requests.load(Ordering::SeqCst), 0);

        let untracked = ProbePermit::untracked();
        assert!(!untracked.used_half_open_permit());
        assert!(!untracked.settle());
    }

    #[tokio::test(start_paused = true)]
    async fn stale_probe_slot_is_reclaimed_after_bound() {
        let breaker = half_open_breaker().await;

        // 泄漏的持有者：一直不结算
        let leaked = breaker.acquire_permit("claude:p1").await.unwrap();
        assert!(breaker.acquire_permit("claude:p1").await.is_none());

        tokio::time::advance(HALF_OPEN_PROBE_RECLAIM_AFTER - Duration::from_secs(1)).await;
        assert!(breaker.acquire_permit("claude:p1").await.is_none());

        tokio::time::advance(Duration::from_secs(2)).await;
        let reclaimed = breaker
            .acquire_permit("claude:p1")
            .await
            .expect("stale slot reclaimed");
        assert!(reclaimed.used_half_open_permit());

        // 旧持有者迟到的释放不能误释放新名额
        drop(leaked);
        assert!(breaker.acquire_permit("claude:p1").await.is_none());

        drop(reclaimed);
        assert!(breaker.acquire_permit("claude:p1").await.is_some());
    }
}
