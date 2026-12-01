//! Configurable retry policy (CCS-706).
//!
//! Before CCS-706 each provider was tried exactly once and the statuses that
//! end a request without failover were hard-coded. Per app, the routing
//! policy now says:
//!
//! - `sameProviderRetries`: how often a failed attempt is retried on the
//!   *same* provider before failing over (default 0 = previous behaviour);
//! - `retryOn`: which failures qualify (`connect_error`, `timeout`, or HTTP
//!   statuses; default connect errors, 502, 503, 529);
//! - `neverRetry`: statuses that end the request at once — no same-provider
//!   retry and no failover (added to the built-in client-error list);
//! - exponential backoff with optional jitter between same-provider tries.
//!
//! Retries only happen before the first byte reaches the client (the
//! forwarder returns a response only once it is committed), 429 is never
//! retried on the same provider (it cools down, CCS-704), and the whole
//! request — attempts plus backoff — stays within the request's
//! `TimeoutPolicy` (a retry that would end past it is skipped).

use crate::proxy::ProxyError;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// A failure kind a retry can be configured for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RetryKind {
    ConnectError,
    Timeout,
}

/// One `retryOn` entry: a failure kind or an HTTP status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(untagged)]
pub enum RetryOn {
    Status(u16),
    Kind(RetryKind),
}

fn default_retry_on() -> Vec<RetryOn> {
    vec![
        RetryOn::Kind(RetryKind::ConnectError),
        RetryOn::Status(502),
        RetryOn::Status(503),
        RetryOn::Status(529),
    ]
}

fn default_base() -> u64 {
    250
}

fn default_max() -> u64 {
    4_000
}

fn yes() -> bool {
    true
}

/// Most same-provider retries a policy may ask for.
pub const MAX_SAME_PROVIDER_RETRIES: u32 = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RetryPolicy {
    #[serde(default)]
    pub same_provider_retries: u32,
    #[serde(default = "default_base")]
    pub backoff_base_ms: u64,
    #[serde(default = "default_max")]
    pub backoff_max_ms: u64,
    #[serde(default = "yes")]
    pub jitter: bool,
    #[serde(default = "default_retry_on")]
    pub retry_on: Vec<RetryOn>,
    #[serde(default)]
    pub never_retry: Vec<u16>,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            same_provider_retries: 0,
            backoff_base_ms: default_base(),
            backoff_max_ms: default_max(),
            jitter: true,
            retry_on: default_retry_on(),
            never_retry: Vec::new(),
        }
    }
}

/// What to do after a failed attempt (before the generic failover logic).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryDecision {
    /// Retry the same provider after the delay.
    RetrySame(Duration),
    /// The retry would end past the request's time budget.
    OutOfTime,
    /// End the request now: no retry, no failover (`neverRetry`).
    Stop,
    /// Not covered by the policy: the usual failover rules apply.
    Default,
}

impl RetryPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.same_provider_retries > MAX_SAME_PROVIDER_RETRIES {
            return Err(format!(
                "sameProviderRetries must be at most {MAX_SAME_PROVIDER_RETRIES}"
            ));
        }
        if self.backoff_max_ms > 0 && self.backoff_base_ms > self.backoff_max_ms {
            return Err("backoffBaseMs must not exceed backoffMaxMs".to_string());
        }
        for status in self
            .retry_on
            .iter()
            .filter_map(|r| match r {
                RetryOn::Status(s) => Some(*s),
                RetryOn::Kind(_) => None,
            })
            .chain(self.never_retry.iter().copied())
        {
            if !(100..=599).contains(&status) {
                return Err(format!("{status} is not an HTTP status"));
            }
        }
        Ok(())
    }

    fn matches(&self, error: &ProxyError) -> bool {
        self.retry_on.iter().any(|r| match (r, error) {
            (RetryOn::Status(s), ProxyError::UpstreamError { status, .. }) => s == status,
            (RetryOn::Kind(RetryKind::ConnectError), ProxyError::ForwardFailed(_)) => true,
            (
                RetryOn::Kind(RetryKind::Timeout),
                ProxyError::Timeout(_) | ProxyError::StreamIdleTimeout(_),
            ) => true,
            _ => false,
        })
    }

    /// Whether `error` must end the request without failover.
    pub fn never(&self, error: &ProxyError) -> bool {
        matches!(error, ProxyError::UpstreamError { status, .. } if self.never_retry.contains(status))
    }

    /// Exponential backoff of retry number `retry` (1-based) with jitter in
    /// [0.5, 1.0) of the delay when enabled; `jitter_unit` ∈ [0, 1).
    pub fn backoff(&self, retry: u32, jitter_unit: f64) -> Duration {
        let exp = self
            .backoff_base_ms
            .saturating_mul(1u64 << retry.saturating_sub(1).min(20));
        let capped = exp.min(self.backoff_max_ms.max(self.backoff_base_ms));
        let ms = if self.jitter {
            (capped as f64 * (0.5 + 0.5 * jitter_unit.clamp(0.0, 1.0))) as u64
        } else {
            capped
        };
        Duration::from_millis(ms)
    }

    /// Decision after `error` on a provider that was already retried
    /// `retries_done` times, `elapsed` into a request allowed `budget`.
    pub fn decide(
        &self,
        error: &ProxyError,
        retries_done: u32,
        elapsed: Duration,
        budget: Duration,
        jitter_unit: f64,
    ) -> RetryDecision {
        if self.never(error) {
            return RetryDecision::Stop;
        }
        if matches!(error, ProxyError::UpstreamError { status: 429, .. })
            || retries_done >= self.same_provider_retries.min(MAX_SAME_PROVIDER_RETRIES)
            || !self.matches(error)
        {
            return RetryDecision::Default;
        }
        let delay = self.backoff(retries_done + 1, jitter_unit);
        // The retry itself needs time too: require room for the delay plus
        // a tenth of the budget.
        if elapsed + delay + budget / 10 >= budget {
            return RetryDecision::OutOfTime;
        }
        RetryDecision::RetrySame(delay)
    }
}

/// A cheap jitter source in [0, 1) (no RNG dependency needed).
pub fn jitter_unit() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    (nanos % 1_000_000) as f64 / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upstream(status: u16) -> ProxyError {
        ProxyError::UpstreamError { status, body: None }
    }

    const BUDGET: Duration = Duration::from_secs(600);

    fn policy(retries: u32) -> RetryPolicy {
        RetryPolicy {
            same_provider_retries: retries,
            jitter: false,
            ..Default::default()
        }
    }

    #[test]
    fn default_policy_keeps_the_old_behaviour() {
        let p = RetryPolicy::default();
        for e in [
            upstream(503),
            upstream(500),
            ProxyError::ForwardFailed("x".into()),
        ] {
            assert_eq!(
                p.decide(&e, 0, Duration::ZERO, BUDGET, 0.0),
                RetryDecision::Default
            );
        }
    }

    #[test]
    fn retry_on_bucket_retries_the_same_provider_with_backoff() {
        let p = policy(2);
        assert_eq!(
            p.decide(&upstream(503), 0, Duration::ZERO, BUDGET, 0.0),
            RetryDecision::RetrySame(Duration::from_millis(250))
        );
        assert_eq!(
            p.decide(&upstream(503), 1, Duration::ZERO, BUDGET, 0.0),
            RetryDecision::RetrySame(Duration::from_millis(500))
        );
        assert_eq!(
            p.decide(&upstream(503), 2, Duration::ZERO, BUDGET, 0.0),
            RetryDecision::Default,
            "retries exhausted → failover"
        );
        assert_eq!(
            p.decide(
                &ProxyError::ForwardFailed("reset".into()),
                0,
                Duration::ZERO,
                BUDGET,
                0.0
            ),
            RetryDecision::RetrySame(Duration::from_millis(250)),
            "connect_error bucket"
        );
    }

    #[test]
    fn statuses_outside_retry_on_and_429_fail_over() {
        let p = policy(3);
        assert_eq!(
            p.decide(&upstream(500), 0, Duration::ZERO, BUDGET, 0.0),
            RetryDecision::Default
        );
        assert_eq!(
            p.decide(&upstream(429), 0, Duration::ZERO, BUDGET, 0.0),
            RetryDecision::Default
        );
        assert_eq!(
            p.decide(
                &ProxyError::Timeout("t".into()),
                0,
                Duration::ZERO,
                BUDGET,
                0.0
            ),
            RetryDecision::Default,
            "timeout is not in the default retry_on"
        );
        let with_timeout = RetryPolicy {
            retry_on: vec![RetryOn::Kind(RetryKind::Timeout)],
            ..policy(1)
        };
        assert!(matches!(
            with_timeout.decide(
                &ProxyError::Timeout("t".into()),
                0,
                Duration::ZERO,
                BUDGET,
                0.0
            ),
            RetryDecision::RetrySame(_)
        ));
    }

    #[test]
    fn never_retry_bucket_stops_the_request() {
        let p = RetryPolicy {
            never_retry: vec![401, 403],
            ..policy(3)
        };
        assert_eq!(
            p.decide(&upstream(401), 0, Duration::ZERO, BUDGET, 0.0),
            RetryDecision::Stop
        );
        assert_eq!(
            p.decide(&upstream(402), 0, Duration::ZERO, BUDGET, 0.0),
            RetryDecision::Default
        );
    }

    #[test]
    fn total_time_is_bounded_by_the_timeout_policy() {
        let p = RetryPolicy {
            backoff_base_ms: 2_000,
            backoff_max_ms: 2_000,
            ..policy(5)
        };
        let budget = Duration::from_secs(10);
        assert!(matches!(
            p.decide(&upstream(503), 0, Duration::from_secs(1), budget, 0.0),
            RetryDecision::RetrySame(_)
        ));
        assert_eq!(
            p.decide(&upstream(503), 1, Duration::from_secs(7), budget, 0.0),
            RetryDecision::OutOfTime
        );
    }

    #[test]
    fn backoff_is_exponential_capped_and_jittered() {
        let p = RetryPolicy {
            backoff_base_ms: 100,
            backoff_max_ms: 1_000,
            ..policy(5)
        };
        let ms: Vec<u128> = (1..=6).map(|r| p.backoff(r, 0.0).as_millis()).collect();
        assert_eq!(ms, [100, 200, 400, 800, 1_000, 1_000]);
        let jittered = RetryPolicy { jitter: true, ..p };
        assert_eq!(jittered.backoff(1, 0.0).as_millis(), 50);
        assert_eq!(jittered.backoff(1, 0.999).as_millis(), 99);
    }

    #[test]
    fn serde_shape_and_validation() {
        let p: RetryPolicy =
            serde_json::from_value(serde_json::json!({"sameProviderRetries": 2, "retryOn": ["timeout", 500], "neverRetry": [401]}))
                .unwrap();
        assert_eq!(
            p.retry_on,
            [RetryOn::Kind(RetryKind::Timeout), RetryOn::Status(500)]
        );
        assert_eq!(
            serde_json::to_value(RetryPolicy::default()).unwrap()["retryOn"],
            serde_json::json!(["connect_error", 502, 503, 529])
        );
        assert!(p.validate().is_ok());
        assert!(policy(9).validate().is_err());
        assert!(RetryPolicy {
            never_retry: vec![42],
            ..policy(0)
        }
        .validate()
        .is_err());
    }
}
