//! 熔断器模块
//!
//! 实现熔断器模式，用于防止向不健康的供应商发送请求

use super::log_codes::cb as log_cb;
use super::types::AppProxyConfig;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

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

impl CircuitBreakerConfig {
    /// Clamped to the ranges the settings panels enforce (CCS-284), so a value
    /// saved before that check, or sent by another client, cannot take effect.
    pub fn sanitized(&self) -> Self {
        Self {
            failure_threshold: self.failure_threshold.clamp(1, 20),
            success_threshold: self.success_threshold.clamp(1, 10),
            timeout_seconds: self.timeout_seconds.min(300),
            error_rate_threshold: self.error_rate_threshold.clamp(0.0, 1.0),
            min_requests: self.min_requests.clamp(5, 100),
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

/// Outcomes kept for the error-rate rule (at least; grows to `min_requests`).
const ERROR_RATE_WINDOW: usize = 20;
/// Upper bound on the window so a huge `min_requests` cannot grow memory unbounded.
const ERROR_RATE_WINDOW_MAX: usize = 1_000;

/// All mutable breaker state, guarded by one mutex. Every operation is O(1) and never
/// awaits while holding the lock, so a transition and the counters it reads are atomic.
#[derive(Debug)]
struct Inner {
    config: CircuitBreakerConfig,
    state: CircuitState,
    opened_at: Option<Instant>,
    /// Incremented on every state transition (and on a probe-slot reclaim). Permits are
    /// tagged with the epoch they were admitted in; outcomes and slot releases from an
    /// older epoch are ignored, so a late request can neither free a newer probe slot
    /// nor close/reopen a breaker it was not admitted under.
    epoch: u64,
    consecutive_failures: u32,
    consecutive_successes: u32,
    /// Sliding window of recent outcomes (`true` = failure) for the error-rate rule.
    window: VecDeque<bool>,
    window_failures: u32,
    half_open_in_flight: u32,
    probe_taken_at: Option<tokio::time::Instant>,
}

impl Inner {
    fn window_capacity(&self) -> usize {
        (self.config.min_requests as usize).clamp(ERROR_RATE_WINDOW, ERROR_RATE_WINDOW_MAX)
    }

    fn push_outcome(&mut self, failed: bool) {
        let capacity = self.window_capacity();
        while self.window.len() >= capacity {
            if self.window.pop_front() == Some(true) {
                self.window_failures -= 1;
            }
        }
        self.window.push_back(failed);
        if failed {
            self.window_failures += 1;
        }
    }

    fn clear_window(&mut self) {
        self.window.clear();
        self.window_failures = 0;
    }

    fn next_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    fn transition_to_open(&mut self) {
        self.state = CircuitState::Open;
        self.opened_at = Some(Instant::now());
        self.consecutive_failures = 0;
        self.consecutive_successes = 0;
        self.half_open_in_flight = 0;
        self.probe_taken_at = None;
        self.next_epoch();
    }

    /// Open → HalfOpen only; a repeated call while already HalfOpen is a no-op, so it
    /// cannot reset an in-flight probe.
    fn transition_to_half_open(&mut self) {
        if self.state != CircuitState::Open {
            return;
        }
        self.state = CircuitState::HalfOpen;
        self.consecutive_successes = 0;
        self.half_open_in_flight = 0;
        self.probe_taken_at = None;
        self.next_epoch();
    }

    fn transition_to_closed(&mut self) {
        self.state = CircuitState::Closed;
        self.opened_at = None;
        self.consecutive_failures = 0;
        self.consecutive_successes = 0;
        self.half_open_in_flight = 0;
        self.probe_taken_at = None;
        self.clear_window();
        self.next_epoch();
    }

    /// Open → HalfOpen once the timeout elapsed. Returns whether it transitioned.
    fn maybe_half_open(&mut self) -> bool {
        if self.state != CircuitState::Open {
            return false;
        }
        let elapsed = self
            .opened_at
            .is_some_and(|opened_at| opened_at.elapsed().as_secs() >= self.config.timeout_seconds);
        if elapsed {
            log::info!(
                "[{}] 熔断器 Open → HalfOpen (超时恢复)",
                log_cb::OPEN_TO_HALF_OPEN
            );
            self.transition_to_half_open();
        }
        elapsed
    }

    fn release_slot(&mut self) {
        self.half_open_in_flight = self.half_open_in_flight.saturating_sub(1);
        if self.half_open_in_flight == 0 {
            self.probe_taken_at = None;
        }
    }

    fn is_current(&self, epoch: Option<u64>) -> bool {
        epoch.is_none_or(|epoch| epoch == self.epoch)
    }
}

/// 熔断器实例
pub struct CircuitBreaker {
    inner: Mutex<Inner>,
    /// 探测名额兜底回收阈值
    probe_reclaim_after: Duration,
}

/// 熔断器放行结果
///
/// `used_half_open_permit` 表示本次放行是否占用了 HalfOpen 探测名额。
/// 调用方应在请求结束后把该值传回 `record_success` / `record_failure` 用于正确释放名额。
/// `epoch` 是放行时熔断器所处的代次。
#[derive(Debug, Clone, Copy)]
pub struct AllowResult {
    pub allowed: bool,
    pub used_half_open_permit: bool,
    pub epoch: u64,
}

impl CircuitBreaker {
    /// 创建新的熔断器
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            inner: Mutex::new(Inner {
                config,
                state: CircuitState::Closed,
                opened_at: None,
                epoch: 0,
                consecutive_failures: 0,
                consecutive_successes: 0,
                window: VecDeque::new(),
                window_failures: 0,
                half_open_in_flight: 0,
                probe_taken_at: None,
            }),
            probe_reclaim_after: HALF_OPEN_PROBE_RECLAIM_AFTER,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock cannot leave Inner half-updated in a way that
        // matters more than refusing all traffic; keep serving.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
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
        Some(ProbePermit {
            slot: result.used_half_open_permit.then(|| ProbeSlot {
                breaker: self.clone(),
            }),
            epoch: Some(result.epoch),
            label: label.to_string(),
        })
    }

    /// Whether the breaker currently refuses traffic (Open).
    pub fn is_open(&self) -> bool {
        self.lock().state == CircuitState::Open
    }

    /// 更新熔断器配置（热更新，不重置状态）
    pub async fn update_config(&self, new_config: CircuitBreakerConfig) {
        self.lock().config = new_config;
    }

    /// 判断当前 Provider 是否“可被纳入候选链路”
    ///
    /// 这个方法不会占用 HalfOpen 探测名额，仅用于路由选择阶段的“可用性判断”：
    /// - Closed / HalfOpen：可用（返回 true）
    /// - Open：若超时到达则切到 HalfOpen 并返回 true，否则返回 false
    pub async fn is_available(&self) -> bool {
        let mut inner = self.lock();
        match inner.state {
            CircuitState::Closed | CircuitState::HalfOpen => true,
            CircuitState::Open => inner.maybe_half_open(),
        }
    }

    /// 检查是否允许请求通过
    pub async fn allow_request(&self) -> AllowResult {
        let mut inner = self.lock();
        inner.maybe_half_open();
        match inner.state {
            CircuitState::Closed => AllowResult {
                allowed: true,
                used_half_open_permit: false,
                epoch: inner.epoch,
            },
            CircuitState::Open => AllowResult {
                allowed: false,
                used_half_open_permit: false,
                epoch: inner.epoch,
            },
            CircuitState::HalfOpen => self.allow_half_open_probe(&mut inner),
        }
    }

    /// 记录成功（当前代次）
    #[allow(dead_code)]
    pub async fn record_success(&self, used_half_open_permit: bool) {
        self.record(None, used_half_open_permit, false);
    }

    /// 记录失败（当前代次）
    #[allow(dead_code)]
    pub async fn record_failure(&self, used_half_open_permit: bool) {
        self.record(None, used_half_open_permit, true);
    }

    /// 记录在 `epoch` 代次放行的请求结果；代次已过期（熔断器在此期间转换过状态）时忽略。
    pub(crate) fn record_for_epoch(&self, epoch: Option<u64>, failed: bool) {
        self.record(epoch, false, failed);
    }

    fn record(&self, epoch: Option<u64>, used_half_open_permit: bool, failed: bool) {
        let mut inner = self.lock();
        if !inner.is_current(epoch) {
            log::debug!(
                "[CB] ignoring outcome from stale epoch {epoch:?} (current {})",
                inner.epoch
            );
            return;
        }
        if used_half_open_permit {
            inner.release_slot();
        }
        inner.push_outcome(failed);

        if !failed {
            inner.consecutive_failures = 0;
            if inner.state == CircuitState::HalfOpen {
                inner.consecutive_successes += 1;
                if inner.consecutive_successes >= inner.config.success_threshold {
                    log::info!(
                        "[{}] 熔断器 HalfOpen → Closed (恢复正常)",
                        log_cb::HALF_OPEN_TO_CLOSED
                    );
                    inner.transition_to_closed();
                }
            }
            return;
        }

        inner.consecutive_failures += 1;
        inner.consecutive_successes = 0;
        match inner.state {
            CircuitState::HalfOpen => {
                log::warn!(
                    "[{}] 熔断器 HalfOpen 探测失败 → Open",
                    log_cb::HALF_OPEN_PROBE_FAILED
                );
                inner.transition_to_open();
            }
            CircuitState::Closed => {
                let failures = inner.consecutive_failures;
                if failures >= inner.config.failure_threshold {
                    log::warn!(
                        "[{}] 熔断器触发: 连续失败 {failures} 次 → Open",
                        log_cb::TRIGGERED_FAILURES
                    );
                    inner.transition_to_open();
                    return;
                }
                let total = inner.window.len() as u32;
                // The window holds at most `window_capacity()` outcomes, so a larger
                // min_requests must not disable the rule.
                let min_requests = inner
                    .config
                    .min_requests
                    .max(1)
                    .min(inner.window_capacity() as u32);
                if total >= min_requests {
                    let error_rate = f64::from(inner.window_failures) / f64::from(total);
                    if error_rate >= inner.config.error_rate_threshold {
                        log::warn!(
                            "[{}] 熔断器触发: 错误率 {:.1}% (最近 {total} 次) → Open",
                            log_cb::TRIGGERED_ERROR_RATE,
                            error_rate * 100.0
                        );
                        inner.transition_to_open();
                    }
                }
            }
            CircuitState::Open => {}
        }
    }

    /// 获取当前状态
    #[allow(dead_code)]
    pub async fn get_state(&self) -> CircuitState {
        self.lock().state
    }

    /// 获取统计信息（`total_requests` / `failed_requests` 为错误率滑动窗口内的计数）
    #[allow(dead_code)]
    pub async fn get_stats(&self) -> CircuitBreakerStats {
        let inner = self.lock();
        // The Open→HalfOpen transition happens lazily on the next request, so
        // an elapsed timeout is reported as "probe on next request", not 0s.
        let remaining = match (inner.state, inner.opened_at) {
            (CircuitState::Open, Some(opened_at)) => Some(
                inner
                    .config
                    .timeout_seconds
                    .saturating_sub(opened_at.elapsed().as_secs()),
            ),
            _ => None,
        };
        let probe_on_next_request = remaining == Some(0);
        let seconds_until_half_open = remaining.filter(|seconds| *seconds > 0);
        CircuitBreakerStats {
            state: inner.state,
            consecutive_failures: inner.consecutive_failures,
            consecutive_successes: inner.consecutive_successes,
            total_requests: inner.window.len() as u32,
            failed_requests: inner.window_failures,
            half_open_in_flight: inner.half_open_in_flight,
            seconds_until_half_open,
            probe_on_next_request,
        }
    }

    /// 重置熔断器（手动恢复）
    #[allow(dead_code)]
    pub async fn reset(&self) {
        log::info!("[{}] 熔断器手动重置 → Closed", log_cb::MANUAL_RESET);
        self.lock().transition_to_closed();
    }

    fn allow_half_open_probe(&self, inner: &mut Inner) -> AllowResult {
        // 半开状态限流：只允许有限请求通过进行探测
        const MAX_HALF_OPEN_REQUESTS: u32 = 1;

        if inner.half_open_in_flight < MAX_HALF_OPEN_REQUESTS {
            inner.half_open_in_flight += 1;
            inner.probe_taken_at = Some(tokio::time::Instant::now());
            return AllowResult {
                allowed: true,
                used_half_open_permit: true,
                epoch: inner.epoch,
            };
        }

        // 兜底：名额被占用过久（持有者泄漏），回收并转交给本次请求
        let stale = inner
            .probe_taken_at
            .is_some_and(|taken_at| taken_at.elapsed() >= self.probe_reclaim_after);
        if stale {
            log::warn!(
                "[{}] HalfOpen 探测名额占用超过 {}s 未结算，回收并重新放行探测",
                log_cb::PROBE_RECLAIMED,
                self.probe_reclaim_after.as_secs()
            );
            // 递增代次：旧持有者之后的释放/结果将成为 no-op，不会误释放新名额
            inner.next_epoch();
            inner.half_open_in_flight = 1;
            inner.probe_taken_at = Some(tokio::time::Instant::now());
            return AllowResult {
                allowed: true,
                used_half_open_permit: true,
                epoch: inner.epoch,
            };
        }

        AllowResult {
            allowed: false,
            used_half_open_permit: false,
            epoch: inner.epoch,
        }
    }

    /// 释放指定代次的探测名额；代次不匹配（名额已被重置或回收）时不做任何事
    fn release_probe_slot(&self, epoch: Option<u64>) {
        let mut inner = self.lock();
        if inner.is_current(epoch) {
            inner.release_slot();
        }
    }

    /// 仅释放 HalfOpen permit，不影响健康统计
    ///
    /// 用于整流器等场景：请求结果不应计入 Provider 健康度，
    /// 但仍需释放占用的探测名额，避免 HalfOpen 状态卡死
    #[allow(dead_code)]
    pub fn release_half_open_permit(&self) {
        self.lock().release_slot();
    }

    #[cfg(test)]
    fn half_open_in_flight(&self) -> u32 {
        self.lock().half_open_in_flight
    }

    #[cfg(test)]
    async fn transition_to_open(&self) {
        self.lock().transition_to_open();
    }

    #[cfg(test)]
    async fn transition_to_half_open(&self) {
        self.lock().transition_to_half_open();
    }
}

struct ProbeSlot {
    breaker: Arc<CircuitBreaker>,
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
    /// Breaker epoch the request was admitted in (`None`: untracked, use the current one).
    epoch: Option<u64>,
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
            epoch: None,
            label: String::new(),
        }
    }

    /// 放行时的熔断器代次（`None` 表示不跟踪代次，按当前代次结算）
    pub fn epoch(&self) -> Option<u64> {
        self.epoch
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
                slot.breaker.release_probe_slot(self.epoch);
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
            slot.breaker.release_probe_slot(self.epoch);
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
    /// HalfOpen probes currently admitted and not yet settled.
    pub half_open_in_flight: u32,
    /// While Open: seconds until the next probe is admitted.
    pub seconds_until_half_open: Option<u64>,
    /// While Open: the timeout elapsed, so the next request is admitted as a
    /// probe (the breaker moves to HalfOpen only then).
    pub probe_on_next_request: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitized_config_stays_in_the_panel_ranges() {
        let low = CircuitBreakerConfig {
            failure_threshold: 0,
            success_threshold: 0,
            timeout_seconds: 0,
            error_rate_threshold: -0.5,
            min_requests: 4,
        }
        .sanitized();
        assert_eq!(
            (
                low.failure_threshold,
                low.success_threshold,
                low.timeout_seconds
            ),
            (1, 1, 0)
        );
        assert_eq!((low.error_rate_threshold, low.min_requests), (0.0, 5));

        let high = CircuitBreakerConfig {
            failure_threshold: 21,
            success_threshold: 11,
            timeout_seconds: 301,
            error_rate_threshold: 1.5,
            min_requests: 101,
        }
        .sanitized();
        assert_eq!(
            (
                high.failure_threshold,
                high.success_threshold,
                high.timeout_seconds
            ),
            (20, 10, 300)
        );
        assert_eq!((high.error_rate_threshold, high.min_requests), (1.0, 100));

        let default = CircuitBreakerConfig::default();
        let kept = default.sanitized();
        assert_eq!(
            (
                kept.failure_threshold,
                kept.timeout_seconds,
                kept.min_requests
            ),
            (
                default.failure_threshold,
                default.timeout_seconds,
                default.min_requests
            )
        );
    }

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

        assert_eq!(breaker.half_open_in_flight(), 0);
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
        assert_eq!(breaker.half_open_in_flight(), 0);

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

    #[tokio::test]
    async fn error_rate_uses_sliding_window_not_lifetime_counters() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig::default());
        for _ in 0..1_000 {
            breaker.record_success(false).await;
        }
        let window = ERROR_RATE_WINDOW;
        let mut opened_after = None;
        for i in 0..window {
            if i % 4 == 3 {
                breaker.record_success(false).await;
            } else {
                breaker.record_failure(false).await;
            }
            if breaker.get_state().await == CircuitState::Open {
                opened_after = Some(i + 1);
                break;
            }
        }
        assert!(
            opened_after.is_some_and(|n| n <= window),
            "F,F,F,S must open within one window ({window}) after 1000 successes, got {opened_after:?}"
        );
    }

    #[tokio::test]
    async fn stale_probe_from_previous_half_open_epoch_does_not_free_new_slot() {
        let breaker = half_open_breaker().await;
        // Epoch 1 probe is admitted and stays in flight.
        let stale = breaker.acquire_permit("claude:p1").await.unwrap();
        assert!(stale.used_half_open_permit());

        // Meanwhile the breaker reopens and enters HalfOpen again (epoch 2), where a
        // fresh probe takes the single slot.
        breaker.transition_to_open().await;
        let current = breaker.acquire_permit("claude:p1").await.unwrap();
        assert!(current.used_half_open_permit());
        assert_ne!(stale.epoch(), current.epoch());

        // The epoch-1 probe completes late: it must not free the epoch-2 slot.
        assert!(stale.settle());
        assert_eq!(breaker.half_open_in_flight(), 1);
        assert!(breaker.acquire_permit("claude:p1").await.is_none());

        drop(current);
        assert!(breaker.acquire_permit("claude:p1").await.is_some());
    }

    #[tokio::test]
    async fn stale_success_does_not_close_an_open_breaker() {
        let breaker = Arc::new(CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 2,
            success_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        }));
        // Admitted while Closed.
        let late = breaker.acquire_permit("claude:p1").await.unwrap();
        breaker.record_failure(false).await;
        breaker.record_failure(false).await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);

        breaker.record_for_epoch(late.epoch(), false);
        assert_eq!(breaker.get_state().await, CircuitState::Open);

        // Even once the timeout moved it to HalfOpen, the stale success is ignored.
        assert!(breaker.is_available().await);
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);
        breaker.record_for_epoch(late.epoch(), false);
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);
        late.release_neutral();
    }

    #[tokio::test]
    async fn stats_report_probe_on_next_request_once_the_open_timeout_elapsed() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        });
        breaker.record_for_epoch(None, true);
        let stats = breaker.get_stats().await;
        assert_eq!(stats.state, CircuitState::Open);
        assert_eq!(stats.seconds_until_half_open, None);
        assert!(stats.probe_on_next_request);

        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 60,
            ..Default::default()
        });
        breaker.record_for_epoch(None, true);
        let stats = breaker.get_stats().await;
        assert!(!stats.probe_on_next_request);
        assert!(stats.seconds_until_half_open.is_some_and(|s| s > 0));
    }

    #[tokio::test]
    async fn error_rate_rule_still_fires_when_min_requests_exceeds_the_window() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: u32::MAX,
            error_rate_threshold: 0.5,
            min_requests: (ERROR_RATE_WINDOW_MAX as u32) * 10,
            ..Default::default()
        });
        for i in 0..2 * ERROR_RATE_WINDOW_MAX {
            breaker.record_for_epoch(None, i % 2 == 0);
            if breaker.is_open() {
                break;
            }
        }
        assert!(
            breaker.is_open(),
            "a 50% error rate over a full window trips"
        );
    }
}
