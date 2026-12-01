//! 熔断器模块
//!
//! 实现熔断器模式，用于防止向不健康的供应商发送请求

use super::log_codes::cb as log_cb;
use super::types::AppProxyConfig;
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// 熔断器状态
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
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
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CircuitBreakerConfig {
    /// 失败阈值 - 连续失败多少次后打开熔断器
    pub failure_threshold: u32,
    /// 成功阈值 - 半开状态下成功多少次后关闭熔断器
    pub success_threshold: u32,
    /// 超时时间 - 熔断器打开后多久尝试半开（秒）
    #[cfg_attr(test, ts(type = "number"))]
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

/// Mutable breaker state. Every read-modify-write happens under one mutex so
/// state transitions are atomic (PRX-08). The mutex is never held across an
/// `.await`.
#[derive(Debug)]
struct BreakerInner {
    state: CircuitState,
    consecutive_failures: u32,
    consecutive_successes: u32,
    /// Sliding window of the most recent outcomes (`true` = failure), used for
    /// the error-rate trigger so old history cannot dilute new failures.
    window: std::collections::VecDeque<bool>,
    last_opened_at: Option<Instant>,
    half_open_in_flight: u32,
    config: CircuitBreakerConfig,
    /// Rate-limit parking (PX-01): the provider answered 429/503 with a reset
    /// time and is skipped until then. Independent of the breaker state and
    /// never counted as a failure.
    parked_until: Option<(Instant, i64)>,
}

impl BreakerInner {
    /// Whether the provider is parked right now (clears an expired park).
    fn is_parked(&mut self) -> bool {
        match self.parked_until {
            Some((until, _)) if Instant::now() < until => true,
            Some(_) => {
                self.parked_until = None;
                false
            }
            None => false,
        }
    }

    fn window_capacity(&self) -> usize {
        (self.config.min_requests as usize).max(MIN_WINDOW_SIZE)
    }

    fn push_outcome(&mut self, failed: bool) {
        let cap = self.window_capacity();
        self.window.push_back(failed);
        while self.window.len() > cap {
            self.window.pop_front();
        }
    }

    fn window_failures(&self) -> u32 {
        self.window.iter().filter(|f| **f).count() as u32
    }

    fn open_timeout_elapsed(&self) -> bool {
        self.last_opened_at
            .map(|at| at.elapsed().as_secs() >= self.config.timeout_seconds)
            .unwrap_or(true)
    }

    fn enter_open(&mut self) {
        self.state = CircuitState::Open;
        self.last_opened_at = Some(Instant::now());
        self.consecutive_failures = 0;
        self.consecutive_successes = 0;
        self.half_open_in_flight = 0;
    }

    fn enter_half_open(&mut self) {
        if self.state != CircuitState::Open {
            return;
        }
        log::info!(
            "[{}] 熔断器 Open → HalfOpen (超时恢复)",
            log_cb::OPEN_TO_HALF_OPEN
        );
        self.state = CircuitState::HalfOpen;
        self.consecutive_successes = 0;
        self.half_open_in_flight = 0;
    }

    fn enter_closed(&mut self) {
        self.state = CircuitState::Closed;
        self.consecutive_failures = 0;
        self.consecutive_successes = 0;
        self.half_open_in_flight = 0;
        self.window.clear();
    }

    fn take_half_open_permit(&mut self) -> AllowResult {
        const MAX_HALF_OPEN_REQUESTS: u32 = 1;
        if self.half_open_in_flight < MAX_HALF_OPEN_REQUESTS {
            self.half_open_in_flight += 1;
            AllowResult {
                allowed: true,
                used_half_open_permit: true,
            }
        } else {
            AllowResult {
                allowed: false,
                used_half_open_permit: false,
            }
        }
    }

    fn release_permit(&mut self) {
        self.half_open_in_flight = self.half_open_in_flight.saturating_sub(1);
    }
}

/// Smallest sliding window used for the error-rate trigger.
const MIN_WINDOW_SIZE: usize = 20;

/// 熔断器
pub struct CircuitBreaker {
    inner: std::sync::Mutex<BreakerInner>,
}

/// `allow_request` 的结果
#[derive(Debug, Clone, Copy)]
pub struct AllowResult {
    pub allowed: bool,
    pub used_half_open_permit: bool,
}

impl CircuitBreaker {
    /// 创建新的熔断器
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            inner: std::sync::Mutex::new(BreakerInner {
                state: CircuitState::Closed,
                consecutive_failures: 0,
                consecutive_successes: 0,
                window: std::collections::VecDeque::new(),
                last_opened_at: None,
                half_open_in_flight: 0,
                config,
                parked_until: None,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BreakerInner> {
        // A poisoned breaker mutex only means a panic elsewhere; the counters
        // are still usable.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 更新熔断器配置（热更新，不重置状态）
    pub async fn update_config(&self, new_config: CircuitBreakerConfig) {
        self.lock().config = new_config;
    }

    /// 检查是否可用（用于故障转移选择，不占用 HalfOpen 名额）
    pub async fn is_available(&self) -> bool {
        let mut inner = self.lock();
        if inner.is_parked() {
            return false;
        }
        match inner.state {
            CircuitState::Closed | CircuitState::HalfOpen => true,
            CircuitState::Open => {
                if inner.open_timeout_elapsed() {
                    inner.enter_half_open();
                    true
                } else {
                    false
                }
            }
        }
    }

    /// 检查是否允许请求通过（HalfOpen 状态下占用探测名额）
    pub async fn allow_request(&self) -> AllowResult {
        let mut inner = self.lock();
        if inner.is_parked() {
            return AllowResult {
                allowed: false,
                used_half_open_permit: false,
            };
        }
        match inner.state {
            CircuitState::Closed => AllowResult {
                allowed: true,
                used_half_open_permit: false,
            },
            CircuitState::Open => {
                if inner.open_timeout_elapsed() {
                    inner.enter_half_open();
                    inner.take_half_open_permit()
                } else {
                    AllowResult {
                        allowed: false,
                        used_half_open_permit: false,
                    }
                }
            }
            CircuitState::HalfOpen => inner.take_half_open_permit(),
        }
    }

    /// 记录成功
    pub async fn record_success(&self, used_half_open_permit: bool) {
        let mut inner = self.lock();
        if used_half_open_permit {
            inner.release_permit();
        }
        inner.consecutive_failures = 0;
        inner.push_outcome(false);

        if inner.state == CircuitState::HalfOpen {
            inner.consecutive_successes += 1;
            if inner.consecutive_successes >= inner.config.success_threshold {
                log::info!(
                    "[{}] 熔断器 HalfOpen → Closed (恢复正常)",
                    log_cb::HALF_OPEN_TO_CLOSED
                );
                inner.enter_closed();
            }
        }
    }

    /// 记录失败
    pub async fn record_failure(&self, used_half_open_permit: bool) {
        let mut inner = self.lock();
        if used_half_open_permit {
            inner.release_permit();
        }
        inner.consecutive_failures += 1;
        inner.consecutive_successes = 0;
        inner.push_outcome(true);

        match inner.state {
            CircuitState::HalfOpen => {
                log::warn!(
                    "[{}] 熔断器 HalfOpen 探测失败 → Open",
                    log_cb::HALF_OPEN_PROBE_FAILED
                );
                inner.enter_open();
            }
            CircuitState::Closed => {
                let failures = inner.consecutive_failures;
                if failures >= inner.config.failure_threshold {
                    log::warn!(
                        "[{}] 熔断器触发: 连续失败 {failures} 次 → Open",
                        log_cb::TRIGGERED_FAILURES
                    );
                    inner.enter_open();
                    return;
                }
                let total = inner.window.len() as u32;
                if total >= inner.config.min_requests && total > 0 {
                    let error_rate = inner.window_failures() as f64 / total as f64;
                    if error_rate >= inner.config.error_rate_threshold {
                        log::warn!(
                            "[{}] 熔断器触发: 错误率 {:.1}% → Open",
                            log_cb::TRIGGERED_ERROR_RATE,
                            error_rate * 100.0
                        );
                        inner.enter_open();
                    }
                }
            }
            CircuitState::Open => {}
        }
    }

    /// Move an Open breaker to HalfOpen ahead of its timeout after an active
    /// health probe saw the provider reachable again (FEAT-03).
    pub async fn probe_succeeded(&self) -> bool {
        let mut inner = self.lock();
        if inner.state == CircuitState::Open {
            inner.enter_half_open();
            true
        } else {
            false
        }
    }

    /// Park the provider for `duration` after a rate-limit response (PX-01).
    /// An existing later park is kept. Does not touch failure counters.
    pub fn park(&self, duration: std::time::Duration) {
        let mut inner = self.lock();
        let until = Instant::now() + duration;
        if matches!(inner.parked_until, Some((existing, _)) if existing >= until) {
            return;
        }
        let epoch_ms = chrono::Utc::now().timestamp_millis() + duration.as_millis() as i64;
        inner.parked_until = Some((until, epoch_ms));
    }

    /// Remaining park time, if the provider is rate-limited right now.
    pub fn parked_remaining(&self) -> Option<std::time::Duration> {
        let mut inner = self.lock();
        if !inner.is_parked() {
            return None;
        }
        inner
            .parked_until
            .map(|(until, _)| until.saturating_duration_since(Instant::now()))
    }

    /// 获取当前状态
    #[cfg_attr(not(test), allow(dead_code))]
    pub async fn get_state(&self) -> CircuitState {
        self.lock().state
    }

    /// 获取统计信息
    pub async fn get_stats(&self) -> CircuitBreakerStats {
        let mut inner = self.lock();
        let rate_limited_until = if inner.is_parked() {
            inner.parked_until.map(|(_, ms)| ms)
        } else {
            None
        };
        let total = inner.window.len() as u32;
        let failed = inner.window_failures();
        let opened_seconds_ago = match inner.state {
            CircuitState::Closed => None,
            _ => inner.last_opened_at.map(|at| at.elapsed().as_secs()),
        };
        let seconds_until_probe = match (inner.state, inner.last_opened_at) {
            (CircuitState::Open, Some(at)) => Some(
                inner
                    .config
                    .timeout_seconds
                    .saturating_sub(at.elapsed().as_secs()),
            ),
            _ => None,
        };
        CircuitBreakerStats {
            state: inner.state,
            consecutive_failures: inner.consecutive_failures,
            consecutive_successes: inner.consecutive_successes,
            total_requests: total,
            failed_requests: failed,
            error_rate: if total > 0 {
                failed as f64 / total as f64
            } else {
                0.0
            },
            opened_seconds_ago,
            seconds_until_probe,
            rate_limited_until,
        }
    }

    /// 重置熔断器（手动恢复）
    pub async fn reset(&self) {
        log::info!("[{}] 熔断器手动重置 → Closed", log_cb::MANUAL_RESET);
        let mut inner = self.lock();
        inner.enter_closed();
        inner.parked_until = None;
    }

    #[cfg(test)]
    async fn transition_to_open(&self) {
        self.lock().enter_open();
    }

    #[cfg(test)]
    async fn transition_to_half_open(&self) {
        self.lock().enter_half_open();
    }

    /// 仅释放 HalfOpen permit，不影响健康统计
    ///
    /// 用于整流器等场景：请求结果不应计入 Provider 健康度，
    /// 但仍需释放占用的探测名额，避免 HalfOpen 状态卡死
    pub fn release_half_open_permit(&self) {
        self.lock().release_permit();
    }
}

/// 熔断器统计信息
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CircuitBreakerStats {
    pub state: CircuitState,
    pub consecutive_failures: u32,
    pub consecutive_successes: u32,
    /// Requests in the current sliding window.
    pub total_requests: u32,
    /// Failures in the current sliding window.
    pub failed_requests: u32,
    /// `failed_requests / total_requests` over the window (0 when empty).
    pub error_rate: f64,
    /// Seconds since the breaker last opened (None when Closed).
    #[cfg_attr(test, ts(type = "number | null"))]
    pub opened_seconds_ago: Option<u64>,
    /// Seconds until an Open breaker allows a probe (None unless Open).
    #[cfg_attr(test, ts(type = "number | null"))]
    pub seconds_until_probe: Option<u64>,
    /// Unix epoch milliseconds until which the provider is parked after a
    /// rate-limit response (PX-01); None when not rate limited.
    #[cfg_attr(test, ts(type = "number | null"))]
    pub rate_limited_until: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn error_rate_uses_sliding_window_not_lifetime_totals() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 100,
            error_rate_threshold: 0.5,
            min_requests: 10,
            ..Default::default()
        });
        // Long healthy history must not dilute a fresh burst of failures.
        for _ in 0..500 {
            breaker.record_success(false).await;
        }
        for i in 0..20 {
            breaker.record_failure(false).await;
            breaker.record_success(false).await;
            if breaker.get_state().await == CircuitState::Open {
                assert!(i < 20);
                break;
            }
        }
        // 1 failure + 1 success alternating => 50% over the window => opens.
        assert_eq!(breaker.get_state().await, CircuitState::Open);
    }

    #[tokio::test]
    async fn half_open_allows_exactly_one_probe_under_concurrency() {
        let breaker = std::sync::Arc::new(CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        }));
        breaker.record_failure(false).await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);

        let mut handles = Vec::new();
        for _ in 0..16 {
            let b = breaker.clone();
            handles.push(tokio::spawn(async move { b.allow_request().await }));
        }
        let mut permits = 0;
        for h in handles {
            if h.await.unwrap().used_half_open_permit {
                permits += 1;
            }
        }
        assert_eq!(permits, 1);
    }

    #[tokio::test]
    async fn concurrent_failures_open_once_and_stats_report_window() {
        let breaker = std::sync::Arc::new(CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 4,
            ..Default::default()
        }));
        let mut handles = Vec::new();
        for _ in 0..32 {
            let b = breaker.clone();
            handles.push(tokio::spawn(async move { b.record_failure(false).await }));
        }
        for h in handles {
            h.await.unwrap();
        }
        let stats = breaker.get_stats().await;
        assert_eq!(stats.state, CircuitState::Open);
        assert!(stats.opened_seconds_ago.is_some());
        assert!(stats.seconds_until_probe.is_some());
        assert!(stats.total_requests <= 32);
    }

    #[tokio::test]
    async fn parking_skips_provider_without_counting_a_failure() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            ..Default::default()
        });
        breaker.park(std::time::Duration::from_secs(30));
        assert!(!breaker.is_available().await);
        assert!(!breaker.allow_request().await.allowed);
        let stats = breaker.get_stats().await;
        assert_eq!(stats.state, CircuitState::Closed);
        assert_eq!(stats.failed_requests, 0);
        let until = stats.rate_limited_until.expect("parked");
        let delta = until - chrono::Utc::now().timestamp_millis();
        assert!((28_000..=30_000).contains(&delta), "{delta}");
        assert!(breaker.parked_remaining().unwrap().as_secs() >= 28);

        // A shorter park never shortens an existing one.
        breaker.park(std::time::Duration::from_secs(1));
        assert!(breaker.parked_remaining().unwrap().as_secs() >= 28);

        breaker.reset().await;
        assert!(breaker.is_available().await);
        assert!(breaker.get_stats().await.rate_limited_until.is_none());
    }

    #[tokio::test]
    async fn expired_park_is_cleared() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig::default());
        breaker.park(std::time::Duration::from_millis(20));
        assert!(!breaker.is_available().await);
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        assert!(breaker.is_available().await);
        assert!(breaker.parked_remaining().is_none());
    }

    #[tokio::test]
    async fn config_hot_update_does_not_reset_state() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            ..Default::default()
        });
        breaker.record_failure(false).await;
        breaker
            .update_config(CircuitBreakerConfig {
                failure_threshold: 10,
                ..Default::default()
            })
            .await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);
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
}
