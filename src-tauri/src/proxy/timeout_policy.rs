//! One timeout policy for every upstream call (CCS-503).
//!
//! Built once per request from the app's [`AppProxyConfig`]. The timeouts
//! apply whether or not auto-failover is on: failover only decides what
//! happens *after* a timeout (try the next provider or fail the request), it
//! no longer decides whether a stalled upstream can hang the client forever.
//! A configured value of 0 means "use the default", never "no timeout".

use super::ingress::ClientProtocol;
use super::types::AppProxyConfig;
use std::time::Duration;

/// TCP/TLS connect timeout to the upstream.
pub const DEFAULT_CONNECT: Duration = Duration::from_secs(10);
/// Response headers / first body chunk.
pub const DEFAULT_FIRST_BYTE: Duration = Duration::from_secs(120);
/// Silence between two chunks of a streamed body.
pub const DEFAULT_IDLE: Duration = Duration::from_secs(300);
/// Whole non-streaming request (headers and body).
pub const DEFAULT_TOTAL_NON_STREAM: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeoutPolicy {
    pub connect: Duration,
    pub first_byte: Duration,
    pub idle: Duration,
    pub total_non_stream: Duration,
}

impl Default for TimeoutPolicy {
    fn default() -> Self {
        Self {
            connect: DEFAULT_CONNECT,
            first_byte: DEFAULT_FIRST_BYTE,
            idle: DEFAULT_IDLE,
            total_non_stream: DEFAULT_TOTAL_NON_STREAM,
        }
    }
}

fn secs_or(value: u32, default: Duration) -> Duration {
    if value == 0 {
        default
    } else {
        Duration::from_secs(value as u64)
    }
}

impl TimeoutPolicy {
    pub fn from_config(config: &AppProxyConfig) -> Self {
        Self {
            connect: DEFAULT_CONNECT,
            first_byte: secs_or(config.streaming_first_byte_timeout, DEFAULT_FIRST_BYTE),
            idle: secs_or(config.streaming_idle_timeout, DEFAULT_IDLE),
            total_non_stream: secs_or(config.non_streaming_timeout, DEFAULT_TOTAL_NON_STREAM),
        }
    }

    /// Timeouts for relaying a streamed body to a client of `client`'s protocol.
    pub fn streaming(&self, client: ClientProtocol) -> StreamTimeouts {
        StreamTimeouts {
            first_byte: self.first_byte,
            idle: self.idle,
            client,
        }
    }
}

/// Timeouts of one relayed stream, plus the protocol its timeout error event
/// is written in.
#[derive(Debug, Clone, Copy)]
pub struct StreamTimeouts {
    pub first_byte: Duration,
    pub idle: Duration,
    pub client: ClientProtocol,
}

/// The SSE event that ends a stream the upstream stopped feeding, in the
/// client's protocol, so the client sees a proper error instead of a cut
/// connection.
pub fn stream_timeout_event(client: ClientProtocol, message: &str) -> bytes::Bytes {
    let event = match client {
        ClientProtocol::Anthropic => format!(
            "event: error\ndata: {}\n\n",
            serde_json::json!({
                "type": "error",
                "error": {"type": "timeout_error", "message": message},
            })
        ),
        // Readable by both Responses (`type`/`code`/`message`) and Chat
        // Completions (`error` object) stream consumers.
        ClientProtocol::OpenAi => format!(
            "event: error\ndata: {}\n\n",
            serde_json::json!({
                "type": "error",
                "code": "stream_timeout",
                "message": message,
                "param": null,
                "error": {
                    "type": "timeout_error",
                    "code": "stream_timeout",
                    "message": message,
                },
            })
        ),
        ClientProtocol::Gemini => format!(
            "data: {}\n\n",
            serde_json::json!({
                "error": {"code": 504, "message": message, "status": "DEADLINE_EXCEEDED"},
            })
        ),
    };
    bytes::Bytes::from(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(first_byte: u32, idle: u32, total: u32, failover: bool) -> AppProxyConfig {
        AppProxyConfig {
            app_type: "claude".into(),
            enabled: true,
            auto_failover_enabled: failover,
            max_retries: 3,
            streaming_first_byte_timeout: first_byte,
            streaming_idle_timeout: idle,
            non_streaming_timeout: total,
            circuit_failure_threshold: 4,
            circuit_success_threshold: 2,
            circuit_timeout_seconds: 60,
            circuit_error_rate_threshold: 0.6,
            circuit_min_requests: 10,
        }
    }

    #[test]
    fn zero_means_default_and_failover_does_not_matter() {
        for failover in [false, true] {
            let policy = TimeoutPolicy::from_config(&config(0, 0, 0, failover));
            assert_eq!(policy, TimeoutPolicy::default());
            assert_eq!(policy.connect, Duration::from_secs(10));
            assert_eq!(policy.first_byte, Duration::from_secs(120));
            assert_eq!(policy.idle, Duration::from_secs(300));
            assert_eq!(policy.total_non_stream, Duration::from_secs(600));

            let policy = TimeoutPolicy::from_config(&config(30, 90, 200, failover));
            assert_eq!(policy.first_byte, Duration::from_secs(30));
            assert_eq!(policy.idle, Duration::from_secs(90));
            assert_eq!(policy.total_non_stream, Duration::from_secs(200));
        }
    }

    #[test]
    fn timeout_events_parse_in_each_protocol() {
        let anthropic = stream_timeout_event(ClientProtocol::Anthropic, "idle");
        let text = std::str::from_utf8(&anthropic).unwrap();
        assert!(text.starts_with("event: error\n"));
        let data: serde_json::Value =
            serde_json::from_str(text.lines().nth(1).unwrap().trim_start_matches("data: "))
                .unwrap();
        assert_eq!(data["error"]["type"], "timeout_error");

        let gemini = stream_timeout_event(ClientProtocol::Gemini, "idle");
        let text = std::str::from_utf8(&gemini).unwrap();
        let data: serde_json::Value =
            serde_json::from_str(text.trim().trim_start_matches("data: ")).unwrap();
        assert_eq!(data["error"]["status"], "DEADLINE_EXCEEDED");

        let openai = stream_timeout_event(ClientProtocol::OpenAi, "idle");
        let text = std::str::from_utf8(&openai).unwrap();
        let data: serde_json::Value =
            serde_json::from_str(text.lines().nth(1).unwrap().trim_start_matches("data: "))
                .unwrap();
        assert_eq!(data["type"], "error");
        assert_eq!(data["error"]["code"], "stream_timeout");
    }
}
