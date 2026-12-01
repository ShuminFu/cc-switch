//! SSE usage collector shared by passthrough and bridged streams (CCS-505).
//!
//! The collector watches the stream the client receives. Timing is taken
//! *before* the usage pre-filter: the first chunk is "first byte", the first
//! content-bearing event (a text/tool delta, Gemini candidates) is "first
//! token". Only usage-bearing events are kept for parsing.
//!
//! CCS-516: the collector is owned by the stream (no lock per event) and
//! keeps a fixed head plus a ring-buffer tail, so eviction is O(1). Dropping
//! it — the stream finished, failed, or the client went away — runs the
//! completion callback exactly once.

use super::parser::TokenUsage;
use super::recorder::{spawn_record, UsageRecord};
use crate::proxy::handler_config::{StreamUsageEventFilter, UsageParserConfig};
use crate::proxy::handler_context::RequestContext;
use crate::proxy::server::ProxyState;
use serde_json::Value;
use std::collections::VecDeque;
use std::time::Instant;

/// Events kept in total: the first [`KEEP_HEAD`] plus the most recent rest.
const MAX_EVENTS: usize = 1024;
/// Leading events always kept (`message_start` carries input usage).
const KEEP_HEAD: usize = 32;

type UsageCallback = Box<dyn FnOnce(Vec<Value>, Option<u64>) + Send + 'static>;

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

/// SSE usage collector, owned by the stream it watches.
pub struct UsageCollector {
    head: Vec<Value>,
    tail: VecDeque<Value>,
    timing: StreamTiming,
    start_time: Instant,
    on_complete: Option<UsageCallback>,
    should_collect: Option<StreamUsageEventFilter>,
}

impl UsageCollector {
    /// `should_collect` lets the hot path skip events that carry no usage.
    /// `callback` receives the kept events and the time to first token.
    pub fn new(
        start_time: Instant,
        should_collect: Option<StreamUsageEventFilter>,
        callback: impl FnOnce(Vec<Value>, Option<u64>) + Send + 'static,
    ) -> Self {
        Self {
            head: Vec::new(),
            tail: VecDeque::new(),
            timing: StreamTiming::default(),
            start_time,
            on_complete: Some(Box::new(callback)),
            should_collect,
        }
    }

    /// Notes the arrival of a stream chunk.
    pub fn mark_chunk(&mut self) {
        self.timing.first_byte.get_or_insert_with(Instant::now);
    }

    /// Notes an SSE event (before any filtering) and returns whether it is a
    /// usage candidate that should be parsed and [`push`](Self::push)ed.
    pub fn observe(&mut self, data: &str) -> bool {
        let now = Instant::now();
        self.timing.first_event.get_or_insert(now);
        if is_content_event(data) {
            self.timing.first_content.get_or_insert(now);
        }
        self.should_collect(data)
    }

    pub fn should_collect(&self, data: &str) -> bool {
        self.should_collect
            .map(|filter| filter(data))
            .unwrap_or(true)
    }

    /// Time to first token in ms: first content event, else first event,
    /// else first byte.
    pub fn first_token_ms(&self) -> Option<u64> {
        self.timing
            .first_content
            .or(self.timing.first_event)
            .or(self.timing.first_byte)
            .map(|t| t.saturating_duration_since(self.start_time).as_millis() as u64)
    }

    /// Keeps a usage event in O(1).
    ///
    /// Memory cap: usage parsing only needs the first events (`message_start`
    /// …) and the last ones (`message_delta`, `response.completed`, the last
    /// chunk), so long streams keep the first `KEEP_HEAD` and the most recent.
    pub fn push(&mut self, event: Value) {
        if self.head.len() < KEEP_HEAD {
            self.head.push(event);
            return;
        }
        if self.tail.len() >= MAX_EVENTS - KEEP_HEAD {
            self.tail.pop_front();
        }
        self.tail.push_back(event);
    }

    /// Number of events currently kept.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.head.len() + self.tail.len()
    }

    /// Completes collection and runs the callback (once).
    pub fn finish(&mut self) {
        let Some(on_complete) = self.on_complete.take() else {
            return;
        };
        let mut events = std::mem::take(&mut self.head);
        events.extend(std::mem::take(&mut self.tail));
        on_complete(events, self.first_token_ms());
    }
}

impl Drop for UsageCollector {
    /// A stream dropped early (client disconnect) still records its usage.
    fn drop(&mut self) {
        if self.on_complete.is_none() {
            return;
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            self.finish();
        } else {
            log::warn!("SSE 用量收尾时 Tokio runtime 不可用，跳过 usage 记录");
        }
    }
}

/// Usage collector for a stream of `config`'s protocol answering `ctx`'s
/// request. It is built even with usage logging off: budgets, key budgets,
/// TPM correction and latency stats account every request (CCS-902); only
/// storing the row depends on logging.
///
/// A stream without usage still yields a row (`usage_missing = 1`).
pub(crate) fn stream_usage_collector(
    ctx: &RequestContext,
    state: &ProxyState,
    status_code: u16,
    config: &UsageParserConfig,
) -> Option<UsageCollector> {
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
                ..template
            };
            spawn_record(&state, record);
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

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
        let seen: Arc<Mutex<Option<Option<u64>>>> = Default::default();
        let out = seen.clone();
        let mut collector = UsageCollector::new(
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
        collector.finish();
        let ttft = seen.lock().unwrap().unwrap().unwrap();
        assert_eq!(ttft, ttft_at_content);
        assert!(ttft >= 500);
    }

    #[tokio::test]
    async fn first_token_falls_back_to_first_byte() {
        let mut collector = UsageCollector::new(Instant::now(), None, |_, _| {});
        assert_eq!(collector.first_token_ms(), None);
        collector.mark_chunk();
        assert!(collector.first_token_ms().is_some());
    }

    /// Dropping an unfinished collector (client disconnect) still reports,
    /// exactly once.
    #[tokio::test]
    async fn drop_runs_the_callback_once() {
        let calls = Arc::new(Mutex::new(0));
        let counter = calls.clone();
        let mut collector = UsageCollector::new(Instant::now(), None, move |_, _| {
            *counter.lock().unwrap() += 1;
        });
        collector.push(serde_json::json!({"n": 1}));
        drop(collector);
        assert_eq!(*calls.lock().unwrap(), 1);

        let calls = Arc::new(Mutex::new(0));
        let counter = calls.clone();
        let mut collector = UsageCollector::new(Instant::now(), None, move |_, _| {
            *counter.lock().unwrap() += 1;
        });
        collector.finish();
        drop(collector);
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    /// Head and the most recent tail are kept; the middle is evicted.
    #[tokio::test]
    async fn keeps_head_and_most_recent_tail() {
        let kept: Arc<Mutex<Vec<Value>>> = Default::default();
        let out = kept.clone();
        let mut collector = UsageCollector::new(Instant::now(), None, move |events, _| {
            *out.lock().unwrap() = events;
        });
        for n in 0..5_000u64 {
            collector.push(serde_json::json!(n));
        }
        assert_eq!(collector.len(), MAX_EVENTS);
        collector.finish();
        let kept = kept.lock().unwrap();
        assert_eq!(kept.len(), MAX_EVENTS);
        assert_eq!(kept[0], 0);
        assert_eq!(kept[KEEP_HEAD - 1], (KEEP_HEAD - 1) as u64);
        assert_eq!(kept[KEEP_HEAD], (5_000 - (MAX_EVENTS - KEEP_HEAD)) as u64);
        assert_eq!(kept[MAX_EVENTS - 1], 4_999);
    }

    /// CCS-516 micro-benchmark: 100k events go through in linear time. With
    /// O(1) eviction, 10x the events take roughly 10x the time (bounded
    /// generously against scheduler noise), not a per-event memmove of the
    /// whole buffer.
    #[test]
    fn hundred_thousand_events_in_linear_time() {
        fn run(n: u64) -> std::time::Duration {
            let mut collector = UsageCollector::new(Instant::now(), None, |_, _| {});
            let started = Instant::now();
            for i in 0..n {
                collector.observe(r#"{"type":"message_delta","usage":{}}"#);
                collector.push(Value::from(i));
            }
            let elapsed = started.elapsed();
            collector.finish();
            elapsed
        }
        // Best of three per size, so a busy machine (parallel builds) does
        // not turn scheduler noise into a failure; the linearity bound below
        // is unchanged.
        run(1_000); // warm-up
        let best = |n: u64| (0..3).map(|_| run(n)).min().unwrap();
        let small = best(10_000);
        let large = best(100_000);
        assert!(
            large < std::time::Duration::from_secs(2),
            "100k events took {large:?}"
        );
        assert!(
            large.as_nanos() < small.as_nanos().max(1) * 40,
            "not linear: 10k={small:?} 100k={large:?}"
        );
    }
}
