//! 熔断器模块
//!
//! 实现熔断器模式，用于防止向不健康的供应商发送请求

use super::log_codes::cb as log_cb;
use super::types::AppProxyConfig;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;

/// 熔断器状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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

/// Why a breaker opened (CCS-501): decides whether the active health probe
/// may re-admit the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "CircuitOpenReason"))]
#[serde(rename_all = "snake_case")]
pub enum OpenReason {
    /// 401/403 or a credential error: needs a config change or manual reset.
    Auth,
    /// 429 / quota: waits for the cooldown instead of being probed.
    RateLimited,
    /// 5xx, bad responses, mid-stream errors.
    Server,
    /// Connection / transport failures.
    Network,
    /// Timeouts.
    Timeout,
}

impl OpenReason {
    /// Classifies a failed attempt.
    pub fn from_error(error: &super::ProxyError) -> Self {
        use super::ProxyError;
        match error {
            ProxyError::UpstreamError { status, .. } => match *status {
                401 | 403 => Self::Auth,
                429 => Self::RateLimited,
                408 | 504 => Self::Timeout,
                _ => Self::Server,
            },
            ProxyError::AuthError(_) => Self::Auth,
            ProxyError::Timeout(_) | ProxyError::StreamIdleTimeout(_) => Self::Timeout,
            ProxyError::ForwardFailed(_) => Self::Network,
            _ => Self::Server,
        }
    }

    /// Classifies a failure known only by its message (mid-stream errors).
    pub fn from_message(message: &str) -> Self {
        let lower = message.to_ascii_lowercase();
        if lower.contains("authentication_error")
            || lower.contains("permission_error")
            || lower.contains("invalid_api_key")
            || lower.contains("unauthorized")
        {
            Self::Auth
        } else if lower.contains("rate_limit")
            || lower.contains("rate limit")
            || lower.contains("quota")
            || lower.contains("resource_exhausted")
        {
            Self::RateLimited
        } else if lower.contains("timeout") || lower.contains("timed out") {
            Self::Timeout
        } else if lower.contains("transport error") {
            Self::Network
        } else {
            Self::Server
        }
    }
}

/// 熔断器配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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

/// 错误率滚动窗口的最大样本数
const ERROR_RATE_WINDOW: usize = 100;
/// HalfOpen 状态下允许的并发探测数
const MAX_HALF_OPEN_PROBES: usize = 1;

/// 熔断器内部状态：全部字段在同一把锁下更新，避免状态与时间戳/计数不一致
#[derive(Debug)]
struct Inner {
    state: CircuitState,
    /// 上次打开时间（与 state 同步更新）
    opened_at: Option<Instant>,
    consecutive_failures: u32,
    consecutive_successes: u32,
    /// 自上次关闭以来的累计请求/失败（用于统计展示）
    total_requests: u32,
    failed_requests: u32,
    /// 最近 N 次结果（true = 失败），用于计算滚动错误率
    window: std::collections::VecDeque<bool>,
    /// 尚未归还的 HalfOpen 探测名额（permit id）
    outstanding_probes: Vec<u64>,
    next_permit_id: u64,
    /// 最近一次打开熔断器的原因（Open 期间有效）
    open_reason: Option<OpenReason>,
    /// An Open breaker does not half-open before this instant: the
    /// provider's rate-limit cooldown (CCS-704).
    hold_until: Option<Instant>,
}

impl Inner {
    fn new() -> Self {
        Self {
            state: CircuitState::Closed,
            opened_at: None,
            consecutive_failures: 0,
            consecutive_successes: 0,
            total_requests: 0,
            failed_requests: 0,
            window: std::collections::VecDeque::with_capacity(ERROR_RATE_WINDOW),
            outstanding_probes: Vec::new(),
            next_permit_id: 1,
            open_reason: None,
            hold_until: None,
        }
    }

    fn push_outcome(&mut self, failed: bool) {
        if self.window.len() == ERROR_RATE_WINDOW {
            self.window.pop_front();
        }
        self.window.push_back(failed);
        self.total_requests = self.total_requests.saturating_add(1);
        if failed {
            self.failed_requests = self.failed_requests.saturating_add(1);
        }
    }

    fn window_error_rate(&self) -> (usize, f64) {
        let n = self.window.len();
        if n == 0 {
            return (0, 0.0);
        }
        let failed = self.window.iter().filter(|f| **f).count();
        (n, failed as f64 / n as f64)
    }

    fn enter_open(&mut self, reason: OpenReason) {
        super::metrics::global().breaker_opened();
        self.open_reason = Some(reason);
        self.state = CircuitState::Open;
        self.opened_at = Some(Instant::now());
        self.consecutive_failures = 0;
        self.consecutive_successes = 0;
        self.outstanding_probes.clear();
    }

    fn enter_half_open(&mut self) {
        if self.state != CircuitState::Open {
            return;
        }
        self.state = CircuitState::HalfOpen;
        self.consecutive_successes = 0;
        self.outstanding_probes.clear();
    }

    fn enter_closed(&mut self) {
        self.state = CircuitState::Closed;
        self.open_reason = None;
        self.hold_until = None;
        self.opened_at = None;
        self.consecutive_failures = 0;
        self.consecutive_successes = 0;
        self.total_requests = 0;
        self.failed_requests = 0;
        self.window.clear();
        self.outstanding_probes.clear();
    }

    /// Open 且超时已到 → 转为 HalfOpen
    fn maybe_recover(&mut self, timeout_seconds: u64) -> bool {
        if self.state == CircuitState::Open {
            if self.hold_until.is_some_and(|until| Instant::now() < until) {
                return false;
            }
            if let Some(opened_at) = self.opened_at {
                if opened_at.elapsed().as_secs() >= timeout_seconds {
                    log::info!(
                        "[{}] 熔断器 Open → HalfOpen (超时恢复)",
                        log_cb::OPEN_TO_HALF_OPEN
                    );
                    self.enter_half_open();
                    return true;
                }
            }
        }
        false
    }

    fn try_acquire_probe(&mut self) -> AllowResult {
        if self.outstanding_probes.len() < MAX_HALF_OPEN_PROBES {
            let id = self.next_permit_id;
            self.next_permit_id = self.next_permit_id.wrapping_add(1);
            self.outstanding_probes.push(id);
            AllowResult {
                allowed: true,
                used_half_open_permit: true,
                permit_id: Some(id),
            }
        } else {
            AllowResult::denied()
        }
    }

    /// 归还任意一个探测名额（旧的 bool 风格 API）
    fn release_any_probe(&mut self) -> bool {
        self.outstanding_probes.pop().is_some()
    }

    /// 仅当 permit 仍未归还时归还（幂等）
    fn release_probe(&mut self, id: u64) -> bool {
        if let Some(pos) = self.outstanding_probes.iter().position(|p| *p == id) {
            self.outstanding_probes.swap_remove(pos);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;

    /// CCS-501 + CCS-704: a RateLimited breaker waits for the cooldown even
    /// when its own timeout has passed, and a probe cannot re-admit it.
    #[tokio::test]
    async fn rate_limited_breaker_waits_for_the_cooldown() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        });
        breaker
            .record_failure_with_reason(false, OpenReason::RateLimited)
            .await;
        breaker.hold_until(Instant::now() + std::time::Duration::from_secs(60));
        assert!(!breaker.is_available().await);
        assert!(!breaker.probe_succeeded());
        assert!(!breaker.allow_request().await.allowed);

        breaker.hold_until(Instant::now()); // an earlier hold does not shorten it
        assert!(!breaker.is_available().await);

        let released = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        });
        released
            .record_failure_with_reason(false, OpenReason::RateLimited)
            .await;
        released.hold_until(Instant::now() - std::time::Duration::from_millis(1));
        assert!(released.is_available().await, "expired hold releases it");
    }
}

/// 熔断器实例
pub struct CircuitBreaker {
    inner: std::sync::Mutex<Inner>,
    /// 配置（支持热更新）
    config: std::sync::RwLock<CircuitBreakerConfig>,
}

/// 熔断器放行结果
///
/// `used_half_open_permit` 表示本次放行是否占用了 HalfOpen 探测名额。
/// 调用方应在请求结束后把该值传回 `record_success` / `record_failure` 用于正确释放名额。
/// `permit_id` 可交给 [`HalfOpenPermitGuard`] 以便在请求被取消时自动归还名额。
#[derive(Debug, Clone, Copy)]
pub struct AllowResult {
    pub allowed: bool,
    pub used_half_open_permit: bool,
    pub permit_id: Option<u64>,
}

impl AllowResult {
    fn granted() -> Self {
        Self {
            allowed: true,
            used_half_open_permit: false,
            permit_id: None,
        }
    }

    fn denied() -> Self {
        Self {
            allowed: false,
            used_half_open_permit: false,
            permit_id: None,
        }
    }
}

impl CircuitBreaker {
    /// 创建新的熔断器
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            inner: std::sync::Mutex::new(Inner::new()),
            config: std::sync::RwLock::new(config),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn config(&self) -> CircuitBreakerConfig {
        self.config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Consecutive failures that open this breaker (current config).
    pub fn failure_threshold(&self) -> u32 {
        self.config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .failure_threshold
    }

    /// Keeps an Open breaker from half-opening before `until` (the
    /// provider's rate-limit cooldown, CCS-704). Does not open it.
    pub fn hold_until(&self, until: Instant) {
        let mut inner = self.lock();
        if inner.hold_until.is_none_or(|current| current < until) {
            inner.hold_until = Some(until);
        }
    }

    /// 更新熔断器配置（热更新，不重置状态）
    pub async fn update_config(&self, new_config: CircuitBreakerConfig) {
        *self.config.write().unwrap_or_else(|e| e.into_inner()) = new_config;
    }

    /// 判断当前 Provider 是否“可被纳入候选链路”
    ///
    /// 这个方法不会占用 HalfOpen 探测名额，仅用于路由选择阶段的“可用性判断”：
    /// - Closed / HalfOpen：可用（返回 true）
    /// - Open：若超时到达则切到 HalfOpen 并返回 true，否则返回 false
    pub async fn is_available(&self) -> bool {
        let timeout = self.config().timeout_seconds;
        let mut inner = self.lock();
        inner.maybe_recover(timeout);
        inner.state != CircuitState::Open
    }

    /// 检查是否允许请求通过
    pub async fn allow_request(&self) -> AllowResult {
        let timeout = self.config().timeout_seconds;
        let mut inner = self.lock();
        inner.maybe_recover(timeout);
        match inner.state {
            CircuitState::Closed => AllowResult::granted(),
            CircuitState::Open => AllowResult::denied(),
            CircuitState::HalfOpen => inner.try_acquire_probe(),
        }
    }

    /// 记录成功
    pub async fn record_success(&self, used_half_open_permit: bool) {
        let config = self.config();
        let mut inner = self.lock();

        if used_half_open_permit {
            inner.release_any_probe();
        }

        match inner.state {
            CircuitState::HalfOpen => {
                // 只有真正占用探测名额的请求才能证明恢复；在 Open 之前发出、
                // 现在才返回的旧请求结果不计入（避免陈旧结果关闭熔断器）。
                if !used_half_open_permit {
                    return;
                }
                inner.consecutive_failures = 0;
                inner.push_outcome(false);
                inner.consecutive_successes += 1;
                if inner.consecutive_successes >= config.success_threshold {
                    log::info!(
                        "[{}] 熔断器 HalfOpen → Closed (恢复正常)",
                        log_cb::HALF_OPEN_TO_CLOSED
                    );
                    inner.enter_closed();
                }
            }
            CircuitState::Closed => {
                inner.consecutive_failures = 0;
                inner.push_outcome(false);
            }
            CircuitState::Open => {}
        }
    }

    /// 记录失败（原因未知时按 [`OpenReason::Server`] 处理）
    #[cfg(test)]
    pub async fn record_failure(&self, used_half_open_permit: bool) {
        self.record_failure_with_reason(used_half_open_permit, OpenReason::Server)
            .await
    }

    /// 记录失败，并在熔断器因此打开时记下原因（CCS-501）
    pub async fn record_failure_with_reason(
        &self,
        used_half_open_permit: bool,
        reason: OpenReason,
    ) {
        let config = self.config();
        let mut inner = self.lock();

        if used_half_open_permit {
            inner.release_any_probe();
        }

        match inner.state {
            CircuitState::HalfOpen => {
                if !used_half_open_permit {
                    // 陈旧的 in-flight 结果，忽略
                    return;
                }
                inner.push_outcome(true);
                log::warn!(
                    "[{}] 熔断器 HalfOpen 探测失败 → Open",
                    log_cb::HALF_OPEN_PROBE_FAILED
                );
                inner.enter_open(reason);
            }
            CircuitState::Closed => {
                inner.push_outcome(true);
                inner.consecutive_successes = 0;
                inner.consecutive_failures += 1;
                let failures = inner.consecutive_failures;
                if failures >= config.failure_threshold {
                    log::warn!(
                        "[{}] 熔断器触发: 连续失败 {failures} 次 → Open",
                        log_cb::TRIGGERED_FAILURES
                    );
                    inner.enter_open(reason);
                    return;
                }
                let (samples, error_rate) = inner.window_error_rate();
                if samples as u32 >= config.min_requests.max(1)
                    && error_rate >= config.error_rate_threshold
                {
                    log::warn!(
                        "[{}] 熔断器触发: 错误率 {:.1}% (最近 {samples} 次) → Open",
                        log_cb::TRIGGERED_ERROR_RATE,
                        error_rate * 100.0
                    );
                    inner.enter_open(reason);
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

    /// 获取统计信息
    pub async fn get_stats(&self) -> CircuitBreakerStats {
        let config = self.config();
        let inner = self.lock();
        let (_, error_rate) = inner.window_error_rate();
        let next_retry_in_secs = match (inner.state, inner.opened_at) {
            (CircuitState::Open, Some(at)) => Some(
                config
                    .timeout_seconds
                    .saturating_sub(at.elapsed().as_secs()),
            ),
            _ => None,
        };
        CircuitBreakerStats {
            open_reason: match inner.state {
                CircuitState::Open => inner.open_reason,
                _ => None,
            },
            state: inner.state,
            consecutive_failures: inner.consecutive_failures,
            consecutive_successes: inner.consecutive_successes,
            total_requests: inner.total_requests,
            failed_requests: inner.failed_requests,
            window_error_rate: error_rate,
            next_retry_in_secs,
        }
    }

    /// 重置熔断器（手动恢复）
    pub async fn reset(&self) {
        log::info!("[{}] 熔断器手动重置 → Closed", log_cb::MANUAL_RESET);
        self.lock().enter_closed();
    }

    /// 仅释放 HalfOpen permit，不影响健康统计
    ///
    /// 用于整流器等场景：请求结果不应计入 Provider 健康度，
    /// 但仍需释放占用的探测名额，避免 HalfOpen 状态卡死
    pub fn release_half_open_permit(&self) {
        self.lock().release_any_probe();
    }

    /// 主动健康探测成功：Open 状态直接进入 HalfOpen（不必等待超时），
    /// 让下一个真实请求作为探测请求验证恢复。
    pub fn probe_succeeded(&self) -> bool {
        let mut inner = self.lock();
        if inner.hold_until.is_some_and(|until| Instant::now() < until) {
            // Rate limited: wait for the cooldown, not the probe (CCS-704).
            return false;
        }
        if inner.state == CircuitState::Open {
            log::info!(
                "[{}] 主动探测成功，熔断器 Open → HalfOpen",
                log_cb::OPEN_TO_HALF_OPEN
            );
            inner.enter_half_open();
            true
        } else {
            false
        }
    }

    /// 按 permit id 幂等释放探测名额（已归还则无操作）
    pub fn release_permit(&self, permit_id: u64) -> bool {
        self.lock().release_probe(permit_id)
    }

    /// 转换到打开状态
    #[cfg(test)]
    async fn transition_to_open(&self) {
        self.lock().enter_open(OpenReason::Server);
    }

    /// 转换到半开状态
    #[cfg(test)]
    async fn transition_to_half_open(&self) {
        self.lock().enter_half_open();
    }
}

/// 在 drop 时自动归还 HalfOpen 探测名额。
///
/// 客户端中途断开时 axum 会直接 drop 处理 future，显式的 `record_*` 调用不会执行；
/// 没有这个守卫，名额永远不会归还，Provider 会一直卡在 HalfOpen。
/// 释放按 permit id 进行，因此在正常记录结果后再 drop 是安全的空操作。
pub struct HalfOpenPermitGuard {
    breaker: Option<Arc<CircuitBreaker>>,
    permit_id: u64,
}

impl HalfOpenPermitGuard {
    pub fn new(breaker: Arc<CircuitBreaker>, permit_id: u64) -> Self {
        Self {
            breaker: Some(breaker),
            permit_id,
        }
    }

    /// 不持有任何名额的空守卫
    pub fn none() -> Self {
        Self {
            breaker: None,
            permit_id: 0,
        }
    }
}

impl Drop for HalfOpenPermitGuard {
    fn drop(&mut self) {
        if let Some(breaker) = self.breaker.take() {
            if breaker.release_permit(self.permit_id) {
                log::debug!("HalfOpen 探测名额在请求取消时自动归还");
            }
        }
    }
}

/// 熔断器统计信息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CircuitBreakerStats {
    pub state: CircuitState,
    pub consecutive_failures: u32,
    pub consecutive_successes: u32,
    pub total_requests: u32,
    pub failed_requests: u32,
    /// 最近窗口内的错误率 (0.0-1.0)
    #[serde(default)]
    pub window_error_rate: f64,
    /// Open 状态下距离下次探测的秒数
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub next_retry_in_secs: Option<u64>,
    /// Open 状态下熔断器打开的原因（CCS-501）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub open_reason: Option<OpenReason>,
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

        // 记录 2 次探测成功（每次探测需先获取名额）
        for _ in 0..2 {
            let permit = breaker.allow_request().await;
            assert!(permit.used_half_open_permit);
            breaker.record_success(true).await;
        }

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

    #[tokio::test]
    async fn dropped_permit_guard_releases_probe() {
        let breaker = Arc::new(CircuitBreaker::new(CircuitBreakerConfig {
            timeout_seconds: 0,
            ..Default::default()
        }));
        breaker.transition_to_open().await;
        let permit = breaker.allow_request().await;
        assert!(permit.used_half_open_permit);
        {
            // 模拟客户端断开：持有守卫的 future 被 drop，且没有调用 record_*
            let _guard = HalfOpenPermitGuard::new(breaker.clone(), permit.permit_id.unwrap());
        }
        let next = breaker.allow_request().await;
        assert!(next.allowed, "probe slot must be free after cancellation");
    }

    #[tokio::test]
    async fn guard_drop_after_record_does_not_release_newer_probe() {
        let breaker = Arc::new(CircuitBreaker::new(CircuitBreakerConfig {
            timeout_seconds: 0,
            success_threshold: 3,
            ..Default::default()
        }));
        breaker.transition_to_open().await;
        let first = breaker.allow_request().await;
        let guard = HalfOpenPermitGuard::new(breaker.clone(), first.permit_id.unwrap());
        breaker.record_success(true).await;
        let second = breaker.allow_request().await;
        assert!(second.allowed);
        drop(guard); // must not free the second probe's slot
        assert!(!breaker.allow_request().await.allowed);
    }

    #[tokio::test]
    async fn error_rate_uses_rolling_window() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1000,
            error_rate_threshold: 0.5,
            min_requests: 10,
            ..Default::default()
        });
        for _ in 0..1000 {
            breaker.record_success(false).await;
        }
        // 交替失败：窗口内错误率很快达到 50%，即使历史成功很多
        for _ in 0..60 {
            breaker.record_failure(false).await;
            if breaker.get_state().await == CircuitState::Open {
                break;
            }
            breaker.record_success(false).await;
        }
        assert_eq!(breaker.get_state().await, CircuitState::Open);
    }

    #[tokio::test]
    async fn stale_results_do_not_change_half_open_state() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            timeout_seconds: 0,
            success_threshold: 1,
            ..Default::default()
        });
        breaker.transition_to_open().await;
        breaker.transition_to_half_open().await;
        // 在 Open 之前发出的请求现在才返回：既不能关闭也不能重新打开熔断器
        breaker.record_success(false).await;
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);
        breaker.record_failure(false).await;
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);
    }

    #[tokio::test]
    async fn concurrent_transitions_keep_state_consistent() {
        let breaker = Arc::new(CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 3,
            timeout_seconds: 3600,
            ..Default::default()
        }));
        let mut handles = Vec::new();
        for i in 0..64 {
            let b = breaker.clone();
            handles.push(tokio::spawn(async move {
                if i % 2 == 0 {
                    b.record_failure(false).await;
                } else {
                    let _ = b.allow_request().await;
                }
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        let stats = breaker.get_stats().await;
        assert_eq!(stats.state, CircuitState::Open);
        // Open 时一定有打开时间；超时未到不能被放行
        assert!(stats.next_retry_in_secs.is_some());
        assert!(!breaker.allow_request().await.allowed);
    }
}
