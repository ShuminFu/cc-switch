//! 熔断器模块
//!
//! 实现熔断器模式，用于防止向不健康的供应商发送请求

use super::log_codes::cb as log_cb;
use super::types::AppProxyConfig;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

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

/// FIX-30: the single source of breaker defaults is `AppProxyConfig`'s.
impl Default for CircuitBreakerConfig {
    fn default() -> Self {
        Self::from(&AppProxyConfig::default())
    }
}

/// FIX-30: the error rate is computed over the most recent outcomes only —
/// those from the last [`WINDOW_SPAN`], and at most `max(WINDOW_MAX, min_requests)`
/// of them — so an outage after hours of success still opens the breaker.
pub(crate) const WINDOW_SPAN: Duration = Duration::from_secs(60);
pub(crate) const WINDOW_MAX: usize = 100;

/// Sliding window of request outcomes (FIX-30).
#[derive(Debug, Default)]
pub(crate) struct OutcomeWindow {
    entries: VecDeque<(Instant, bool)>,
    failures: u32,
}

impl OutcomeWindow {
    pub(crate) fn record(&mut self, now: Instant, ok: bool, cap: usize) {
        self.entries.push_back((now, ok));
        if !ok {
            self.failures += 1;
        }
        self.evict(now, cap);
    }

    fn evict(&mut self, now: Instant, cap: usize) {
        let cap = cap.max(1);
        while let Some(&(at, ok)) = self.entries.front() {
            let expired = now.saturating_duration_since(at) > WINDOW_SPAN;
            if !expired && self.entries.len() <= cap {
                break;
            }
            self.entries.pop_front();
            if !ok {
                self.failures -= 1;
            }
        }
    }

    /// `(total, failed)` within the window as of `now`.
    pub(crate) fn counts(&mut self, now: Instant, cap: usize) -> (u32, u32) {
        self.evict(now, cap);
        (self.entries.len() as u32, self.failures)
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.failures = 0;
    }
}

fn window_cap(config: &CircuitBreakerConfig) -> usize {
    WINDOW_MAX.max(config.min_requests as usize)
}

/// HalfOpen probe slots. `epoch` changes on every Open → HalfOpen transition so
/// a permit from an earlier probing period can never free a slot of a later one.
#[derive(Debug, Default)]
struct HalfOpenSlots {
    epoch: u64,
    in_flight: u32,
}

fn lock_slots(slots: &Mutex<HalfOpenSlots>) -> std::sync::MutexGuard<'_, HalfOpenSlots> {
    slots
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// FIX-28: a HalfOpen probe slot. Released exactly once — by
/// `record_success` / `record_failure`, or on `Drop` when the request future
/// is cancelled (client disconnect) or ends without a verdict.
#[derive(Debug)]
pub struct HalfOpenPermit {
    slots: Arc<Mutex<HalfOpenSlots>>,
    epoch: u64,
    released: bool,
}

impl HalfOpenPermit {
    fn release_slot(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        let mut slots = lock_slots(&self.slots);
        if slots.epoch == self.epoch && slots.in_flight > 0 {
            slots.in_flight -= 1;
        }
    }

    /// Release the slot without touching health statistics.
    pub fn release(mut self) {
        self.release_slot();
    }
}

impl Drop for HalfOpenPermit {
    fn drop(&mut self) {
        self.release_slot();
    }
}

/// 熔断器实例
pub struct CircuitBreaker {
    /// 当前状态
    state: RwLock<CircuitState>,
    /// 连续失败计数
    consecutive_failures: AtomicU32,
    /// 连续成功计数（半开状态）
    consecutive_successes: AtomicU32,
    /// FIX-30: recent outcomes for the error rate
    window: Mutex<OutcomeWindow>,
    /// 上次打开时间
    last_opened_at: RwLock<Option<Instant>>,
    /// 配置（支持热更新）
    config: RwLock<CircuitBreakerConfig>,
    /// 半开状态的探测名额
    half_open: Arc<Mutex<HalfOpenSlots>>,
}

/// 熔断器放行结果
///
/// `permit` is the HalfOpen probe slot this request holds, if any; pass it
/// back to `record_success` / `record_failure` (or drop it) when the request
/// ends.
#[derive(Debug)]
pub struct AllowResult {
    pub allowed: bool,
    pub permit: Option<HalfOpenPermit>,
}

impl AllowResult {
    fn denied() -> Self {
        Self {
            allowed: false,
            permit: None,
        }
    }

    fn allowed() -> Self {
        Self {
            allowed: true,
            permit: None,
        }
    }

    /// Whether this request holds a HalfOpen probe slot.
    #[cfg(test)]
    pub fn used_half_open_permit(&self) -> bool {
        self.permit.is_some()
    }
}

impl CircuitBreaker {
    /// 创建新的熔断器
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            state: RwLock::new(CircuitState::Closed),
            consecutive_failures: AtomicU32::new(0),
            consecutive_successes: AtomicU32::new(0),
            window: Mutex::new(OutcomeWindow::default()),
            last_opened_at: RwLock::new(None),
            config: RwLock::new(config),
            half_open: Arc::new(Mutex::new(HalfOpenSlots::default())),
        }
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
    /// 注意：真正发起请求前仍需调用 `allow_request()` 来获取 HalfOpen 探测名额。
    pub async fn is_available(&self) -> bool {
        let state = *self.state.read().await;
        match state {
            CircuitState::Closed | CircuitState::HalfOpen => true,
            CircuitState::Open => {
                if self.open_timeout_elapsed().await {
                    log::info!(
                        "[{}] 熔断器 Open → HalfOpen (超时恢复)",
                        log_cb::OPEN_TO_HALF_OPEN
                    );
                    self.transition_to_half_open().await;
                    return true;
                }
                false
            }
        }
    }

    async fn open_timeout_elapsed(&self) -> bool {
        let timeout_seconds = self.config.read().await.timeout_seconds;
        match *self.last_opened_at.read().await {
            Some(opened_at) => opened_at.elapsed().as_secs() >= timeout_seconds,
            None => false,
        }
    }

    /// 检查是否允许请求通过
    pub async fn allow_request(&self) -> AllowResult {
        let state = *self.state.read().await;

        match state {
            CircuitState::Closed => AllowResult::allowed(),
            CircuitState::Open => {
                if !self.open_timeout_elapsed().await {
                    return AllowResult::denied();
                }
                log::info!(
                    "[{}] 熔断器 Open → HalfOpen (超时恢复)",
                    log_cb::OPEN_TO_HALF_OPEN
                );
                self.transition_to_half_open().await;

                // 转换后按当前状态决定是否需要获取 HalfOpen 探测名额
                let current_state = *self.state.read().await;
                match current_state {
                    CircuitState::Closed => AllowResult::allowed(),
                    CircuitState::HalfOpen => self.allow_half_open_probe(),
                    CircuitState::Open => AllowResult::denied(),
                }
            }
            CircuitState::HalfOpen => self.allow_half_open_probe(),
        }
    }

    fn record_outcome(&self, ok: bool, config: &CircuitBreakerConfig) -> (u32, u32) {
        let mut window = self.window.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        let cap = window_cap(config);
        window.record(now, ok, cap);
        window.counts(now, cap)
    }

    /// 记录成功
    pub async fn record_success(&self, permit: Option<HalfOpenPermit>) {
        drop(permit);
        let state = *self.state.read().await;
        let config = self.config.read().await.clone();

        // 重置失败计数
        self.consecutive_failures.store(0, Ordering::SeqCst);
        self.record_outcome(true, &config);

        if state == CircuitState::HalfOpen {
            let successes = self.consecutive_successes.fetch_add(1, Ordering::SeqCst) + 1;

            if successes >= config.success_threshold {
                log::info!(
                    "[{}] 熔断器 HalfOpen → Closed (恢复正常)",
                    log_cb::HALF_OPEN_TO_CLOSED
                );
                self.transition_to_closed().await;
            }
        }
    }

    /// 记录失败
    pub async fn record_failure(&self, permit: Option<HalfOpenPermit>) {
        drop(permit);
        let state = *self.state.read().await;
        let config = self.config.read().await.clone();

        // 更新计数器
        let failures = self.consecutive_failures.fetch_add(1, Ordering::SeqCst) + 1;
        let (total, failed) = self.record_outcome(false, &config);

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
                self.transition_to_open().await;
            }
            CircuitState::Closed => {
                // 检查连续失败次数
                if failures >= config.failure_threshold {
                    log::warn!(
                        "[{}] 熔断器触发: 连续失败 {failures} 次 → Open",
                        log_cb::TRIGGERED_FAILURES
                    );
                    self.transition_to_open().await;
                } else if total > 0 && total >= config.min_requests {
                    // 检查窗口内错误率
                    let error_rate = failed as f64 / total as f64;
                    if error_rate >= config.error_rate_threshold {
                        log::warn!(
                            "[{}] 熔断器触发: 错误率 {:.1}% → Open",
                            log_cb::TRIGGERED_ERROR_RATE,
                            error_rate * 100.0
                        );
                        self.transition_to_open().await;
                    }
                }
            }
            CircuitState::Open => {}
        }
    }

    /// 获取当前状态
    #[cfg(test)]
    pub async fn get_state(&self) -> CircuitState {
        *self.state.read().await
    }

    /// FIX-32: live statistics for `get_circuit_breaker_stats`.
    pub async fn stats(&self) -> CircuitBreakerStats {
        let state = *self.state.read().await;
        let cap = window_cap(&*self.config.read().await);
        let (total_requests, failed_requests) = self
            .window
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .counts(Instant::now(), cap);
        CircuitBreakerStats {
            state,
            consecutive_failures: self.consecutive_failures.load(Ordering::SeqCst),
            consecutive_successes: self.consecutive_successes.load(Ordering::SeqCst),
            total_requests,
            failed_requests,
        }
    }

    /// 重置熔断器（手动恢复）
    pub async fn reset(&self) {
        log::info!("[{}] 熔断器手动重置 → Closed", log_cb::MANUAL_RESET);
        self.transition_to_closed().await;
    }

    fn allow_half_open_probe(&self) -> AllowResult {
        // 半开状态限流：只允许有限请求通过进行探测
        const MAX_HALF_OPEN_REQUESTS: u32 = 1;
        let mut slots = lock_slots(&self.half_open);
        if slots.in_flight < MAX_HALF_OPEN_REQUESTS {
            slots.in_flight += 1;
            AllowResult {
                allowed: true,
                permit: Some(HalfOpenPermit {
                    slots: self.half_open.clone(),
                    epoch: slots.epoch,
                    released: false,
                }),
            }
        } else {
            AllowResult::denied()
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
        // 新一轮探测：旧 permit 不再能释放新名额
        let mut slots = lock_slots(&self.half_open);
        slots.epoch = slots.epoch.wrapping_add(1);
        slots.in_flight = 0;
    }

    /// 转换到关闭状态
    async fn transition_to_closed(&self) {
        *self.state.write().await = CircuitState::Closed;
        self.consecutive_failures.store(0, Ordering::SeqCst);
        self.consecutive_successes.store(0, Ordering::SeqCst);
        self.window
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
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
            breaker.record_failure(None).await;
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
        breaker.record_failure(None).await;
        breaker.record_failure(None).await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);

        // 手动转换到半开状态
        breaker.transition_to_half_open().await;
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);

        // 记录 2 次成功
        breaker.record_success(None).await;
        breaker.record_success(None).await;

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
        assert!(first.used_half_open_permit());
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);

        // 模拟并发下的“重复 HalfOpen 转换调用”，不应重置 in-flight 计数
        breaker.transition_to_half_open().await;

        // 由于名额仍被占用，第二次请求应被拒绝
        let second = breaker.allow_request().await;
        assert!(!second.allowed);
        assert!(!second.used_half_open_permit());
    }

    #[tokio::test]
    async fn test_circuit_breaker_reset() {
        let config = CircuitBreakerConfig {
            failure_threshold: 2,
            ..Default::default()
        };
        let breaker = CircuitBreaker::new(config);

        // 打开熔断器
        breaker.record_failure(None).await;
        breaker.record_failure(None).await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);

        // 重置
        breaker.reset().await;
        assert_eq!(breaker.get_state().await, CircuitState::Closed);
        assert!(breaker.allow_request().await.allowed);
    }

    fn opened_half_open_breaker() -> CircuitBreaker {
        CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        })
    }

    // FIX-28: a probe whose request future is dropped (client disconnect)
    // must hand its slot back.
    #[tokio::test]
    async fn dropping_a_probe_future_frees_the_half_open_slot() {
        let breaker = std::sync::Arc::new(opened_half_open_breaker());
        breaker.record_failure(None).await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);

        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let probe = {
            let breaker = breaker.clone();
            tokio::spawn(async move {
                let permit = breaker.allow_request().await;
                assert!(permit.used_half_open_permit());
                let _ = started_tx.send(());
                // The upstream never answers: the request is cancelled below.
                std::future::pending::<()>().await;
                drop(permit);
            })
        };
        started_rx.await.unwrap();
        assert!(
            !breaker.allow_request().await.allowed,
            "the probe slot is taken while the probe runs"
        );
        probe.abort();
        let _ = probe.await;

        let next = breaker.allow_request().await;
        assert!(next.allowed, "the next request must be able to probe");
        assert!(next.used_half_open_permit());
    }

    #[tokio::test]
    async fn permit_is_released_once_and_never_frees_a_later_probe() {
        let breaker = opened_half_open_breaker();
        breaker.record_failure(None).await;
        let stale = breaker.allow_request().await.permit.expect("probe");
        // The breaker re-opens and a new probing period starts.
        breaker.transition_to_open().await;
        breaker.transition_to_half_open().await;
        let current = breaker.allow_request().await;
        assert!(current.used_half_open_permit());
        // Dropping the stale permit must not free the current probe's slot.
        drop(stale);
        assert!(!breaker.allow_request().await.allowed);
        drop(current);
        assert!(breaker.allow_request().await.allowed);
    }

    // FIX-30: the error rate slides; old successes do not hide an outage.
    #[tokio::test]
    async fn outage_after_long_success_streak_opens_the_breaker() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1_000_000,
            error_rate_threshold: 0.5,
            min_requests: 10,
            ..Default::default()
        });
        for _ in 0..10_000 {
            breaker.record_success(None).await;
        }
        let mut failures = 0;
        while breaker.get_state().await == CircuitState::Closed {
            breaker.record_failure(None).await;
            failures += 1;
            assert!(failures <= WINDOW_MAX, "breaker never opened");
        }
        assert_eq!(failures, WINDOW_MAX / 2);
    }

    #[test]
    fn window_forgets_outcomes_older_than_its_span() {
        let mut window = OutcomeWindow::default();
        let t0 = Instant::now();
        for _ in 0..50 {
            window.record(t0, true, WINDOW_MAX);
        }
        for _ in 0..5 {
            window.record(t0, false, WINDOW_MAX);
        }
        assert_eq!(window.counts(t0, WINDOW_MAX), (55, 5));
        let later = t0 + WINDOW_SPAN + Duration::from_secs(1);
        window.record(later, false, WINDOW_MAX);
        assert_eq!(window.counts(later, WINDOW_MAX), (1, 1));
        // The count cap keeps only the newest outcomes.
        for _ in 0..(WINDOW_MAX + 10) {
            window.record(later, true, WINDOW_MAX);
        }
        assert_eq!(window.counts(later, WINDOW_MAX), (WINDOW_MAX as u32, 0));
    }

    #[test]
    fn breaker_defaults_match_the_app_proxy_config_defaults() {
        let app = AppProxyConfig::default();
        let cb = CircuitBreakerConfig::default();
        assert_eq!(cb.failure_threshold, app.circuit_failure_threshold);
        assert_eq!(cb.min_requests, app.circuit_min_requests);
        assert_eq!(cb.timeout_seconds, app.circuit_timeout_seconds as u64);
    }

    #[tokio::test]
    async fn stats_report_live_counters() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 3,
            ..Default::default()
        });
        breaker.record_success(None).await;
        breaker.record_failure(None).await;
        let stats = breaker.stats().await;
        assert_eq!(stats.state, CircuitState::Closed);
        assert_eq!(stats.total_requests, 2);
        assert_eq!(stats.failed_requests, 1);
        assert_eq!(stats.consecutive_failures, 1);
    }
}
