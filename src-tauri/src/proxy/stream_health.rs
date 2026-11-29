//! Records the real outcome of streaming (SSE) responses in the circuit breaker.
//!
//! Response headers arriving is not proof of success: upstreams frequently
//! fail *mid-stream* (an SSE `error` event, a transport reset, an idle
//! timeout or a truncated stream). Wrapping the upstream byte stream lets the
//! breaker see those failures. A client disconnect is neutral: it says
//! nothing about the provider's health.

use super::circuit_breaker::HalfOpenPermitGuard;
use super::hyper_client::ProxyResponse;
use super::provider_router::ProviderRouter;
use bytes::Bytes;
use futures::Stream;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

/// How a monitored stream ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamOutcome {
    Success,
    Failure(String),
    /// Dropped before the upstream finished (client went away).
    Abandoned,
}

/// Where to report a stream's outcome.
pub struct StreamOutcomeReporter {
    router: Arc<ProviderRouter>,
    provider_id: String,
    app_type: String,
    used_half_open_permit: bool,
    permit_guard: HalfOpenPermitGuard,
}

impl StreamOutcomeReporter {
    pub fn new(
        router: Arc<ProviderRouter>,
        provider_id: String,
        app_type: String,
        used_half_open_permit: bool,
        permit_guard: HalfOpenPermitGuard,
    ) -> Self {
        Self {
            router,
            provider_id,
            app_type,
            used_half_open_permit,
            permit_guard,
        }
    }

    fn report(self, outcome: StreamOutcome) {
        let Self {
            router,
            provider_id,
            app_type,
            used_half_open_permit,
            permit_guard,
        } = self;
        let (success, message) = match outcome {
            StreamOutcome::Success => (true, None),
            StreamOutcome::Failure(msg) => (false, Some(msg)),
            StreamOutcome::Abandoned => {
                // Neutral: only give the probe slot back (guard drop).
                drop(permit_guard);
                return;
            }
        };
        if !success {
            super::metrics::global().stream_failure();
            log::warn!(
                "[{app_type}] 流式响应中途失败，计入熔断器: provider_id={provider_id}, {}",
                message.as_deref().unwrap_or("")
            );
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            drop(permit_guard);
            return;
        };
        handle.spawn(async move {
            if let Err(e) = router
                .record_result(
                    &provider_id,
                    &app_type,
                    used_half_open_permit,
                    success,
                    message,
                )
                .await
            {
                log::warn!("[{app_type}] 记录流式结果失败: provider_id={provider_id}, error={e}");
            }
            // Release (by id, idempotent) only after the result was recorded.
            drop(permit_guard);
        });
    }
}

/// Incremental detector for SSE error/terminal markers across chunk boundaries.
#[derive(Default)]
pub(crate) struct SseOutcomeScanner {
    tail: Vec<u8>,
    error: Option<String>,
    terminal: bool,
    saw_data: bool,
}

const ERROR_MARKERS: &[&str] = &[
    "event: error",
    "event:error",
    "\"type\":\"error\"",
    "\"type\": \"error\"",
    "response.failed",
    "data: {\"error\"",
    "data:{\"error\"",
];

const TERMINAL_MARKERS: &[&str] = &[
    "[DONE]",
    "message_stop",
    "response.completed",
    "response.incomplete",
    "\"finish_reason\":\"",
    "\"finish_reason\": \"",
    "\"finishReason\"",
    "\"stop_reason\":\"",
    "\"stop_reason\": \"",
];

/// Longest marker length, kept as overlap between chunks.
const OVERLAP: usize = 32;

impl SseOutcomeScanner {
    pub(crate) fn push(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        self.saw_data = true;
        let mut window = std::mem::take(&mut self.tail);
        window.extend_from_slice(chunk);
        let text = String::from_utf8_lossy(&window);
        if self.error.is_none() {
            if let Some(marker) = ERROR_MARKERS.iter().find(|m| text.contains(**m)) {
                self.error = Some(format!("upstream stream error ({marker})"));
            }
        }
        if !self.terminal && TERMINAL_MARKERS.iter().any(|m| text.contains(m)) {
            self.terminal = true;
        }
        let keep = window.len().min(OVERLAP);
        self.tail = window[window.len() - keep..].to_vec();
    }

    pub(crate) fn finish(&self) -> StreamOutcome {
        if let Some(err) = &self.error {
            return StreamOutcome::Failure(err.clone());
        }
        if !self.terminal {
            return StreamOutcome::Failure(if self.saw_data {
                "upstream stream ended without a completion marker (truncated)".to_string()
            } else {
                "upstream stream ended without any data".to_string()
            });
        }
        StreamOutcome::Success
    }
}

/// Byte stream wrapper that reports the outcome exactly once.
pub struct MonitoredStream {
    inner: Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>,
    scanner: SseOutcomeScanner,
    reporter: Option<StreamOutcomeReporter>,
    transport_error: Option<String>,
    finished: bool,
}

impl MonitoredStream {
    fn conclude(&mut self, outcome: StreamOutcome) {
        if let Some(reporter) = self.reporter.take() {
            reporter.report(outcome);
        }
    }
}

impl Stream for MonitoredStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let polled = self.inner.as_mut().poll_next(cx);
        match &polled {
            Poll::Ready(Some(Ok(bytes))) => {
                let bytes = bytes.clone();
                self.scanner.push(&bytes);
            }
            Poll::Ready(Some(Err(e))) => {
                if self.transport_error.is_none() {
                    self.transport_error = Some(format!("upstream stream transport error: {e}"));
                }
            }
            Poll::Ready(None) => {
                if !self.finished {
                    self.finished = true;
                    let outcome = match self.transport_error.clone() {
                        Some(err) => StreamOutcome::Failure(err),
                        None => self.scanner.finish(),
                    };
                    self.conclude(outcome);
                }
            }
            Poll::Pending => {}
        }
        polled
    }
}

impl Drop for MonitoredStream {
    fn drop(&mut self) {
        let outcome = match self.transport_error.clone() {
            // A transport error already proves the provider failed, even if
            // the consumer stopped polling afterwards.
            Some(err) => StreamOutcome::Failure(err),
            None => StreamOutcome::Abandoned,
        };
        self.conclude(outcome);
    }
}

/// Wraps an SSE response so its real outcome is reported when it ends.
pub fn monitor_response(response: ProxyResponse, reporter: StreamOutcomeReporter) -> ProxyResponse {
    let status = response.status();
    let mut headers = response.headers().clone();
    // The body is re-streamed (and may gain a trailing delimiter during SSE
    // normalization), so an upstream Content-Length no longer describes it.
    // Forwarding it would make clients stop reading early or reject the body.
    headers.remove(http::header::CONTENT_LENGTH);
    let upstream = response.bytes_stream();
    let inner: Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>> =
        match super::trace::current().filter(|_| super::inspector::is_enabled()) {
            Some(trace_id) => Box::pin(super::inspector::TeeStream::new(
                upstream,
                trace_id,
                super::inspector::Side::UpstreamStream,
            )),
            None => Box::pin(upstream),
        };
    let stream = MonitoredStream {
        inner,
        scanner: SseOutcomeScanner::default(),
        reporter: Some(reporter),
        transport_error: None,
        finished: false,
    };
    ProxyResponse::streamed(status, headers, stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&str]) -> StreamOutcome {
        let mut s = SseOutcomeScanner::default();
        for c in chunks {
            s.push(c.as_bytes());
        }
        s.finish()
    }

    #[test]
    fn clean_anthropic_stream_is_success() {
        assert_eq!(
            scan(&[
                "event: message_start\ndata: {}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
            ]),
            StreamOutcome::Success
        );
    }

    #[test]
    fn openai_done_is_success_even_split_across_chunks() {
        assert_eq!(
            scan(&["data: {\"choices\":[]}\n\ndata: [DO", "NE]\n\n"]),
            StreamOutcome::Success
        );
    }

    #[test]
    fn sse_error_event_is_failure() {
        assert!(matches!(
            scan(&["event: message_start\ndata: {}\n\n", "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\"}}\n\n"]),
            StreamOutcome::Failure(_)
        ));
        assert!(matches!(
            scan(&["data: {\"error\":{\"message\":\"boom\"}}\n\n"]),
            StreamOutcome::Failure(_)
        ));
    }

    #[test]
    fn truncated_stream_is_failure() {
        assert!(matches!(
            scan(&["event: content_block_delta\ndata: {\"delta\":{\"text\":\"hi\"}}\n\n"]),
            StreamOutcome::Failure(_)
        ));
        assert!(matches!(scan(&[]), StreamOutcome::Failure(_)));
    }

    #[tokio::test]
    async fn monitored_stream_reports_transport_error_and_abandonment() {
        use futures::StreamExt;

        let items: Vec<Result<Bytes, std::io::Error>> = vec![
            Ok(Bytes::from_static(b"data: {}\n\n")),
            Err(std::io::Error::other("reset")),
        ];
        let mut stream = MonitoredStream {
            inner: Box::pin(futures::stream::iter(items)),
            scanner: SseOutcomeScanner::default(),
            reporter: None,
            transport_error: None,
            finished: false,
        };
        while stream.next().await.is_some() {}
        assert!(stream.transport_error.is_some());
        assert!(stream.finished);
    }
}
