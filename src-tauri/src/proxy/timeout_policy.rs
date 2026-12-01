//! FIX-31: one timeout policy for both upstream transports (pooled reqwest
//! and the raw header-case-preserving hyper path).
//!
//! - `first_byte` (streaming): response headers, then the first body chunk.
//! - `idle` (streaming): the longest gap between two body chunks.
//! - `total` (non-streaming): headers plus the whole body.
//!
//! A disabled limit (`None`) means no limit, except that waiting for response
//! headers is always bounded by [`HEADER_TIMEOUT_FALLBACK`] on both transports.

use super::handler_context::StreamingTimeoutConfig;
use super::types::AppProxyConfig;
use bytes::Bytes;
use futures::{Stream, StreamExt};
use std::time::Duration;

/// Upper bound for waiting on response headers when no limit is configured
/// (auto failover off, or the limit set to 0).
pub const HEADER_TIMEOUT_FALLBACK: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimeoutPolicy {
    pub first_byte: Option<Duration>,
    pub idle: Option<Duration>,
    pub total: Option<Duration>,
}

fn secs(value: u32) -> Option<Duration> {
    (value > 0).then(|| Duration::from_secs(value as u64))
}

impl TimeoutPolicy {
    /// Timeouts apply only while auto failover is on (a timeout exists to
    /// move on to the next provider); 0 disables a limit.
    pub fn from_app_config(config: &AppProxyConfig) -> Self {
        if !config.auto_failover_enabled {
            return Self::default();
        }
        Self {
            first_byte: secs(config.streaming_first_byte_timeout),
            idle: secs(config.streaming_idle_timeout),
            total: secs(config.non_streaming_timeout),
        }
    }

    /// How long to wait for response headers.
    pub fn header_timeout(&self, streaming: bool) -> Duration {
        let limit = if streaming {
            self.first_byte
        } else {
            self.total
        };
        limit.unwrap_or(HEADER_TIMEOUT_FALLBACK)
    }

    /// The streaming limits in whole seconds (0 = disabled), for the
    /// downstream stream wrappers.
    pub fn streaming_config(&self) -> StreamingTimeoutConfig {
        StreamingTimeoutConfig {
            first_byte_timeout: self.first_byte.map(|d| d.as_secs().max(1)).unwrap_or(0),
            idle_timeout: self.idle.map(|d| d.as_secs().max(1)).unwrap_or(0),
        }
    }
}

/// Enforce `first_byte` (first chunk) and `idle` (between chunks) on a body
/// stream; a timeout ends the stream with an error.
pub(crate) fn with_stream_timeouts(
    stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static,
    first_byte: Option<Duration>,
    idle: Option<Duration>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    async_stream::stream! {
        tokio::pin!(stream);
        let mut first = true;
        loop {
            let limit = if first { first_byte } else { idle };
            let next = match limit {
                Some(limit) => match tokio::time::timeout(limit, stream.next()).await {
                    Ok(next) => next,
                    Err(_) => {
                        let message = if first {
                            crate::tr!("proxy.streamFirstByteTimeout")
                        } else {
                            crate::tr!("proxy.streamIdleTimeout")
                        };
                        yield Err(std::io::Error::new(std::io::ErrorKind::TimedOut, message));
                        break;
                    }
                },
                None => stream.next().await,
            };
            match next {
                Some(Ok(chunk)) => {
                    if !chunk.is_empty() {
                        first = false;
                    }
                    yield Ok(chunk);
                }
                Some(Err(e)) => {
                    yield Err(e);
                    break;
                }
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failover_off_disables_limits_but_bounds_headers() {
        let config = AppProxyConfig {
            auto_failover_enabled: false,
            ..AppProxyConfig::default()
        };
        let policy = TimeoutPolicy::from_app_config(&config);
        assert_eq!(policy, TimeoutPolicy::default());
        assert_eq!(policy.header_timeout(true), HEADER_TIMEOUT_FALLBACK);
        assert_eq!(policy.header_timeout(false), HEADER_TIMEOUT_FALLBACK);
        assert_eq!(policy.streaming_config().idle_timeout, 0);
    }

    #[test]
    fn failover_on_uses_configured_limits_and_zero_disables() {
        let config = AppProxyConfig {
            auto_failover_enabled: true,
            streaming_first_byte_timeout: 7,
            streaming_idle_timeout: 0,
            non_streaming_timeout: 30,
            ..AppProxyConfig::default()
        };
        let policy = TimeoutPolicy::from_app_config(&config);
        assert_eq!(policy.first_byte, Some(Duration::from_secs(7)));
        assert_eq!(policy.idle, None);
        assert_eq!(policy.header_timeout(true), Duration::from_secs(7));
        assert_eq!(policy.header_timeout(false), Duration::from_secs(30));
        let streaming = policy.streaming_config();
        assert_eq!(
            (streaming.first_byte_timeout, streaming.idle_timeout),
            (7, 0)
        );
    }

    #[tokio::test]
    async fn stream_timeouts_cut_a_stalled_stream() {
        let chunks = futures::stream::iter(vec![Ok(Bytes::from_static(b"a"))])
            .chain(futures::stream::pending());
        let out: Vec<_> = with_stream_timeouts(chunks, None, Some(Duration::from_millis(50)))
            .collect()
            .await;
        assert_eq!(out.len(), 2);
        assert!(out[0].is_ok());
        assert_eq!(
            out[1].as_ref().unwrap_err().kind(),
            std::io::ErrorKind::TimedOut
        );
    }
}
