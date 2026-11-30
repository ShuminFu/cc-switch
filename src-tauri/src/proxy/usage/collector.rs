//! SSE usage collector shared by passthrough and bridged streams (CCS-505).
//!
//! The collector watches the stream the client receives. Timing is taken
//! *before* the usage pre-filter: the first chunk is "first byte", the first
//! content-bearing event (a text/tool delta, Gemini candidates) is "first
//! token". Only usage-bearing events are kept for parsing.

use super::parser::TokenUsage;
use super::recorder::{spawn_record, UsageRecord};
use crate::proxy::handler_config::{StreamUsageEventFilter, UsageParserConfig};
use crate::proxy::handler_context::RequestContext;
use crate::proxy::server::ProxyState;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;

type UsageCallback = Arc<dyn Fn(Vec<Value>, Option<u64>) + Send + Sync + 'static>;

/// Whether an SSE `data:` payload carries generated content (as opposed to
/// envelope events such as `message_start`, `response.created` or `ping`).
pub(crate) fn is_content_event(data: &str) -> bool {
    data.contains("delta") || data.contains("\"candidates\"")
}

#[derive(Default)]
struct StreamTiming {
    first_byte: Option<Instant>,
    first_event: Option<Instant>,
    first_content: Option<Instant>,
}

/// SSE usage collector.
#[derive(Clone)]
pub struct UsageCollector {
    inner: Arc<Inner>,
}

struct Inner {
    events: Mutex<Vec<Value>>,
    timing: std::sync::Mutex<StreamTiming>,
    start_time: Instant,
    on_complete: UsageCallback,
    should_collect: Option<StreamUsageEventFilter>,
    finished: AtomicBool,
}

impl UsageCollector {
    /// `should_collect` lets the hot path skip events that carry no usage.
    /// `callback` receives the kept events and the time to first token.
    pub fn new(
        start_time: Instant,
        should_collect: Option<StreamUsageEventFilter>,
        callback: impl Fn(Vec<Value>, Option<u64>) + Send + Sync + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                events: Mutex::new(Vec::new()),
                timing: std::sync::Mutex::new(StreamTiming::default()),
                start_time,
                on_complete: Arc::new(callback),
                should_collect,
                finished: AtomicBool::new(false),
            }),
        }
    }

    fn with_timing(&self, f: impl FnOnce(&mut StreamTiming)) {
        if let Ok(mut timing) = self.inner.timing.lock() {
            f(&mut timing);
        }
    }

    /// Notes the arrival of a stream chunk.
    pub fn mark_chunk(&self) {
        self.with_timing(|t| {
            t.first_byte.get_or_insert_with(Instant::now);
        });
    }

    /// Notes an SSE event (before any filtering) and returns whether it is a
    /// usage candidate that should be parsed and [`push`](Self::push)ed.
    pub fn observe(&self, data: &str) -> bool {
        let content = is_content_event(data);
        self.with_timing(|t| {
            let now = Instant::now();
            t.first_event.get_or_insert(now);
            if content {
                t.first_content.get_or_insert(now);
            }
        });
        self.should_collect(data)
    }

    pub fn should_collect(&self, data: &str) -> bool {
        self.inner
            .should_collect
            .map(|filter| filter(data))
            .unwrap_or(true)
    }

    /// Time to first token in ms: first content event, else first event,
    /// else first byte.
    pub fn first_token_ms(&self) -> Option<u64> {
        let timing = self.inner.timing.lock().ok()?;
        timing
            .first_content
            .or(timing.first_event)
            .or(timing.first_byte)
            .map(|t| {
                t.saturating_duration_since(self.inner.start_time)
                    .as_millis() as u64
            })
    }

    /// Keeps a usage event.
    ///
    /// Memory cap: usage parsing only needs the first events (`message_start`
    /// …) and the last ones (`message_delta`, `response.completed`, the last
    /// chunk), so long streams keep the first `KEEP_HEAD` and the most recent.
    pub async fn push(&self, event: Value) {
        const MAX_EVENTS: usize = 1024;
        const KEEP_HEAD: usize = 32;
        let mut events = self.inner.events.lock().await;
        if events.len() >= MAX_EVENTS {
            events.remove(KEEP_HEAD);
        }
        events.push(event);
    }

    /// Completes collection and runs the callback (once).
    pub async fn finish(&self) {
        if self.inner.finished.swap(true, Ordering::SeqCst) {
            return;
        }
        let events = {
            let mut guard = self.inner.events.lock().await;
            std::mem::take(&mut *guard)
        };
        (self.inner.on_complete)(events, self.first_token_ms());
    }
}

/// Usage collector for a stream of `config`'s protocol answering `ctx`'s
/// request; `None` when usage logging is disabled (no per-event parsing).
///
/// A stream without usage still yields a row (`usage_missing = 1`).
pub(crate) fn stream_usage_collector(
    ctx: &RequestContext,
    state: &ProxyState,
    status_code: u16,
    config: &UsageParserConfig,
) -> Option<UsageCollector> {
    if !super::recorder::logging_enabled(state) {
        return None;
    }
    let state = state.clone();
    let template = UsageRecord::for_request(
        ctx,
        TokenUsage::default(),
        String::new(),
        status_code,
        true,
        None,
    );
    let fallback_model = template.outbound_model.clone();
    let start_time = ctx.start_time;
    let tag = ctx.tag;
    let parser = config.app_type_str;
    let stream_parser = config.stream_parser;
    let model_extractor = config.model_extractor;

    Some(UsageCollector::new(
        start_time,
        config.stream_event_filter,
        move |events, first_token_ms| {
            let usage = stream_parser(&events).unwrap_or_else(|| {
                log::debug!(
                    "[{tag}] 流式响应缺少 usage 统计（{parser} 解析器），记为 usage_missing"
                );
                TokenUsage::default()
            });
            let record = UsageRecord {
                model: model_extractor(&events, &fallback_model),
                usage,
                latency_ms: start_time.elapsed().as_millis() as u64,
                first_token_ms,
                ..template.clone()
            };
            spawn_record(&state, record);
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_events_are_deltas_and_candidates() {
        assert!(is_content_event(
            r#"{"type":"content_block_delta","delta":{"text":"a"}}"#
        ));
        assert!(is_content_event(
            r#"{"type":"response.output_text.delta","delta":"a"}"#
        ));
        assert!(is_content_event(
            r#"{"choices":[{"delta":{"content":"a"}}]}"#
        ));
        assert!(is_content_event(r#"{"candidates":[]}"#));
        assert!(!is_content_event(r#"{"type":"message_start"}"#));
        assert!(!is_content_event(r#"{"type":"response.created"}"#));
        assert!(!is_content_event(r#"{"type":"ping"}"#));
    }

    /// TTFT is the first content event, not the first usage-bearing event:
    /// an OpenAI Chat stream without `include_usage` only reports usage at
    /// the very end.
    #[tokio::test]
    async fn first_token_is_first_content_not_first_usage_event() {
        let start = Instant::now() - std::time::Duration::from_millis(500);
        let seen: Arc<std::sync::Mutex<Option<Option<u64>>>> = Default::default();
        let out = seen.clone();
        let collector = UsageCollector::new(
            start,
            Some(|d: &str| d.contains("\"usage\"")),
            move |_, ttft| {
                *out.lock().unwrap() = Some(ttft);
            },
        );
        collector.mark_chunk();
        assert!(!collector.observe(r#"{"choices":[{"delta":{"content":"hi"}}]}"#));
        let ttft_at_content = collector.first_token_ms().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(collector.observe(r#"{"choices":[],"usage":{"prompt_tokens":1}}"#));
        collector.finish().await;
        let ttft = seen.lock().unwrap().unwrap().unwrap();
        assert_eq!(ttft, ttft_at_content);
        assert!(ttft >= 500);
    }

    #[tokio::test]
    async fn first_token_falls_back_to_first_byte() {
        let collector = UsageCollector::new(Instant::now(), None, |_, _| {});
        assert_eq!(collector.first_token_ms(), None);
        collector.mark_chunk();
        assert!(collector.first_token_ms().is_some());
    }
}
