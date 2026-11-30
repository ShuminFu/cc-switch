//! Retries for idempotent sync requests (SYNC-08).
//!
//! WebDAV and S3 GET/HEAD/PUT/DELETE are idempotent, so a transient 5xx, 429,
//! timeout or connection failure is retried a few times with jittered
//! exponential backoff before the error reaches the sync layer.

use std::future::Future;
use std::time::Duration;

/// Total attempts, i.e. the first try plus 3 retries.
pub(crate) const MAX_ATTEMPTS: u32 = 4;
const BASE_DELAY: Duration = Duration::from_millis(500);

/// Send an idempotent request built by `make`, retrying transient failures.
pub(crate) async fn send_idempotent<F, Fut>(make: F) -> Result<reqwest::Response, reqwest::Error>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    retry_with(make, is_retryable, BASE_DELAY, MAX_ATTEMPTS).await
}

fn is_retryable(result: &Result<reqwest::Response, reqwest::Error>) -> bool {
    match result {
        Ok(resp) => {
            let status = resp.status();
            status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        }
        Err(e) => e.is_timeout() || e.is_connect() || e.is_request(),
    }
}

/// Delay before retry `attempt` (1-based): base × 2^(attempt-1), ±25 % jitter.
fn backoff_delay(attempt: u32, base: Duration) -> Duration {
    let exp = base.saturating_mul(1u32 << attempt.saturating_sub(1).min(10));
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    // jitter factor in [0.75, 1.25]
    let factor = 0.75 + f64::from(nanos % 1000) / 2000.0;
    exp.mul_f64(factor)
}

pub(crate) async fn retry_with<T, E, F, Fut>(
    mut make: F,
    retryable: impl Fn(&Result<T, E>) -> bool,
    base: Duration,
    max_attempts: u32,
) -> Result<T, E>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let mut attempt = 0;
    loop {
        let result = make().await;
        attempt += 1;
        if attempt >= max_attempts || !retryable(&result) {
            return result;
        }
        let delay = backoff_delay(attempt, base);
        log::debug!("[sync] transient failure, retrying in {delay:?} (attempt {attempt})");
        tokio::time::sleep(delay).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[tokio::test]
    async fn retries_transient_failures_then_succeeds() {
        let calls = AtomicU32::new(0);
        let result: Result<u32, u32> = retry_with(
            || async {
                let n = calls.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    Err(503)
                } else {
                    Ok(200)
                }
            },
            |r| matches!(r, Err(503)),
            Duration::from_millis(1),
            MAX_ATTEMPTS,
        )
        .await;
        assert_eq!(result, Ok(200), "a single transient 503 still succeeds");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn gives_up_after_max_attempts_and_never_retries_permanent_errors() {
        let calls = AtomicU32::new(0);
        let result: Result<(), u32> = retry_with(
            || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Err(503)
            },
            |r| matches!(r, Err(503)),
            Duration::from_millis(1),
            MAX_ATTEMPTS,
        )
        .await;
        assert_eq!(result, Err(503));
        assert_eq!(calls.load(Ordering::SeqCst), MAX_ATTEMPTS);

        let calls = AtomicU32::new(0);
        let result: Result<(), u32> = retry_with(
            || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Err(403)
            },
            |r| matches!(r, Err(503)),
            Duration::from_millis(1),
            MAX_ATTEMPTS,
        )
        .await;
        assert_eq!(result, Err(403));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "403 is not retried");
    }

    #[test]
    fn backoff_grows_exponentially_with_bounded_jitter() {
        let base = Duration::from_millis(100);
        for attempt in 1..=3u32 {
            let d = backoff_delay(attempt, base);
            let nominal = 100.0 * f64::from(1u32 << (attempt - 1));
            let ms = d.as_secs_f64() * 1000.0;
            assert!(
                ms >= nominal * 0.75 - 0.001 && ms <= nominal * 1.25 + 0.001,
                "{ms}"
            );
        }
    }
}
