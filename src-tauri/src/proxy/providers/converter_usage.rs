//! Converter-fed usage for the Responses and Gemini converters (CA-17,
//! ADR-0012).
//!
//! `create_anthropic_sse_stream_from_responses` and
//! `create_anthropic_sse_stream_from_gemini` yield exactly one Anthropic SSE
//! event per chunk (`event: <name>\ndata: <json>\n\n`). This adapter hands
//! the two events usage logging reads (`message_start`, `message_delta`) to
//! the request's [`SseUsageCollector`] as they are produced, by looking at
//! the start of each chunk only, so the logged passthrough behind it (with
//! a collector marked `fed_by_producer`) forwards the converted bytes
//! without framing and parsing every event again. The bytes are unchanged.

use bytes::Bytes;
use futures::{Stream, StreamExt};
use serde_json::Value;

use crate::proxy::response_processor::SseUsageCollector;

/// The usage event in a converter chunk, if it is one.
fn usage_event(chunk: &[u8]) -> Option<Value> {
    const START: &[u8] = b"event: message_start\n";
    const DELTA: &[u8] = b"event: message_delta\n";
    let rest = chunk
        .strip_prefix(START)
        .or_else(|| chunk.strip_prefix(DELTA))?;
    let data = rest.strip_prefix(b"data: ")?;
    let end = data.iter().position(|&b| b == b'\n').unwrap_or(data.len());
    serde_json::from_slice(&data[..end]).ok()
}

/// Feed the usage events of a converter's output to `usage` (when set).
pub fn feed_converter_usage(
    stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static,
    usage: Option<SseUsageCollector>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        tokio::pin!(stream);
        while let Some(item) = stream.next().await {
            if let (Ok(chunk), Some(collector)) = (&item, &usage) {
                if let Some(event) = usage_event(chunk) {
                    collector.push(event).await;
                }
            }
            yield item;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::handler_config::claude_stream_usage_event_filter;
    use crate::proxy::usage::parser::TokenUsage;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn responses_upstream() -> String {
        let events = [
            r#"{"type":"response.created","response":{"id":"resp_1","model":"gpt-5","usage":null}}"#,
            r#"{"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"msg_1","role":"assistant","content":[]}}"#,
            r#"{"type":"response.content_part.added","output_index":0,"content_index":0,"part":{"type":"output_text","text":""}}"#,
            r#"{"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"Hello "}"#,
            r#"{"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"world"}"#,
            r#"{"type":"response.output_text.done","output_index":0,"content_index":0,"text":"Hello world"}"#,
            r#"{"type":"response.output_item.done","output_index":0,"item":{"type":"message","id":"msg_1","role":"assistant","content":[{"type":"output_text","text":"Hello world"}]}}"#,
            r#"{"type":"response.completed","response":{"id":"resp_1","model":"gpt-5","status":"completed","usage":{"input_tokens":120,"output_tokens":7,"total_tokens":127,"input_tokens_details":{"cached_tokens":20}}}}"#,
        ];
        events
            .iter()
            .map(|e| {
                let name = serde_json::from_str::<Value>(e).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .to_string();
                format!("event: {name}\ndata: {e}\n\n")
            })
            .collect()
    }

    fn gemini_upstream() -> String {
        [
            r#"{"candidates":[{"content":{"parts":[{"text":"Hello "}],"role":"model"},"index":0}],"usageMetadata":{"promptTokenCount":90,"candidatesTokenCount":1,"totalTokenCount":91},"modelVersion":"gemini-2.5-pro","responseId":"r1"}"#,
            r#"{"candidates":[{"content":{"parts":[{"text":"world"}],"role":"model"},"finishReason":"STOP","index":0}],"usageMetadata":{"promptTokenCount":90,"candidatesTokenCount":5,"totalTokenCount":95,"cachedContentTokenCount":10},"modelVersion":"gemini-2.5-pro","responseId":"r1"}"#,
        ]
        .iter()
        .map(|e| format!("data: {e}\r\n\r\n"))
        .collect()
    }

    fn pieces(s: &str) -> Vec<Result<Bytes, std::io::Error>> {
        s.as_bytes()
            .chunks(37)
            .map(|c| Ok(Bytes::copy_from_slice(c)))
            .collect()
    }

    /// Run a converter twice: through the logged passthrough re-parsing its
    /// output (old path) and fed by the converter (new path). Output bytes
    /// and the logged usage must be identical.
    async fn compare(
        make: impl Fn() -> std::pin::Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>,
    ) -> TokenUsage {
        let run = |fed: bool| {
            let stream = make();
            async move {
                let seen: Arc<Mutex<Option<TokenUsage>>> = Arc::default();
                let sink = seen.clone();
                let collector = SseUsageCollector::new(
                    std::time::Instant::now(),
                    Some(claude_stream_usage_event_filter),
                    move |events, _| {
                        *sink.lock().unwrap() = TokenUsage::from_claude_stream_events(&events);
                    },
                );
                let timeouts = crate::proxy::handler_context::StreamingTimeoutConfig {
                    first_byte_timeout: 0,
                    idle_timeout: 0,
                };
                let out: Vec<Bytes> = if fed {
                    let collector = collector.fed_by_producer();
                    let converted = feed_converter_usage(stream, Some(collector.clone()));
                    crate::proxy::response_processor::create_logged_passthrough_stream(
                        converted,
                        "test",
                        Some(collector),
                        timeouts,
                        None,
                    )
                    .map(|c| c.unwrap())
                    .collect()
                    .await
                } else {
                    crate::proxy::response_processor::create_logged_passthrough_stream(
                        stream,
                        "test",
                        Some(collector),
                        timeouts,
                        None,
                    )
                    .map(|c| c.unwrap())
                    .collect()
                    .await
                };
                let usage = seen.lock().unwrap().take();
                (out.concat(), usage)
            }
        };
        let (old_bytes, old_usage) = run(false).await;
        let (new_bytes, new_usage) = run(true).await;
        assert_eq!(new_bytes, old_bytes, "converted bytes are unchanged");
        let (old_usage, new_usage) = (old_usage.expect("old usage"), new_usage.expect("new usage"));
        assert_eq!(new_usage.input_tokens, old_usage.input_tokens);
        assert_eq!(new_usage.output_tokens, old_usage.output_tokens);
        assert_eq!(new_usage.cache_read_tokens, old_usage.cache_read_tokens);
        assert_eq!(new_usage.model, old_usage.model);
        new_usage
    }

    #[tokio::test]
    async fn responses_converter_feeds_the_same_usage() {
        let usage = compare(|| {
            Box::pin(
                super::super::streaming_responses::create_anthropic_sse_stream_from_responses(
                    futures::stream::iter(pieces(&responses_upstream())),
                ),
            )
        })
        .await;
        assert_eq!(usage.output_tokens, 7);
    }

    #[tokio::test]
    async fn gemini_converter_feeds_the_same_usage() {
        let usage = compare(|| {
            Box::pin(
                super::super::streaming_gemini::create_anthropic_sse_stream_from_gemini(
                    futures::stream::iter(pieces(&gemini_upstream())),
                    None,
                    None,
                    None,
                    None,
                ),
            )
        })
        .await;
        assert_eq!(usage.output_tokens, 5);
    }

    async fn collect(stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send) -> Vec<u8> {
        stream
            .map(|c| c.unwrap())
            .collect::<Vec<_>>()
            .await
            .concat()
    }

    /// CA-17 golden check: the text-delta fast paths produce exactly the
    /// bytes of the general path, for plain, escaped, cumulative and mixed
    /// (thought / safety) Gemini chunks and for Responses deltas.
    #[tokio::test]
    async fn fast_paths_write_the_same_bytes() {
        let mut gemini = String::new();
        let texts = [
            "Hel",
            "Hello \"wo",
            "Hello \"world\"\n",
            "中文 🎉",
            "\u{1}x",
        ];
        for (i, text) in texts.iter().enumerate() {
            let mut part = json!({"text": text});
            if i == 3 {
                part["thought"] = json!(true);
            }
            let mut candidate = json!({"content": {"parts": [part], "role": "model"}, "index": 0});
            if i == 1 {
                candidate["safetyRatings"] = json!([]);
            }
            if i == texts.len() - 1 {
                candidate["finishReason"] = json!("STOP");
            }
            let chunk = json!({
                "candidates": [candidate],
                "usageMetadata": {"promptTokenCount": 9, "candidatesTokenCount": i + 1},
                "modelVersion": "gemini-2.5-pro",
                "responseId": "r1"
            });
            gemini.push_str(&format!("data: {chunk}\r\n\r\n"));
        }
        let mut responses = responses_upstream();
        responses = responses.replace(
            "\"delta\":\"world\"",
            "\"delta\":\"wor\\\\\\\"ld \\u00e9\\n中\"",
        );
        let run = |fast: bool| {
            let gemini = gemini.clone();
            let responses = responses.clone();
            async move {
                super::super::streaming::set_fast_paths_for_tests(fast);
                let g = collect(
                    super::super::streaming_gemini::create_anthropic_sse_stream_from_gemini(
                        futures::stream::iter(pieces(&gemini)),
                        None,
                        None,
                        None,
                        None,
                    ),
                )
                .await;
                let r = collect(
                    super::super::streaming_responses::create_anthropic_sse_stream_from_responses(
                        futures::stream::iter(pieces(&responses)),
                    ),
                )
                .await;
                super::super::streaming::set_fast_paths_for_tests(true);
                (g, r)
            }
        };
        let (gemini_general, responses_general) = run(false).await;
        let (gemini_fast, responses_fast) = run(true).await;
        assert!(String::from_utf8_lossy(&gemini_general).contains("content_block_delta"));
        assert_eq!(
            String::from_utf8(gemini_fast).unwrap(),
            String::from_utf8(gemini_general).unwrap()
        );
        assert!(String::from_utf8_lossy(&responses_general).contains("wor"));
        assert_eq!(
            String::from_utf8(responses_fast).unwrap(),
            String::from_utf8(responses_general).unwrap()
        );
    }

    #[test]
    fn only_whole_usage_events_are_picked() {
        assert!(
            usage_event(b"event: message_start\ndata: {\"type\":\"message_start\"}\n\n").is_some()
        );
        assert!(
            usage_event(b"event: message_delta\ndata: {\"type\":\"message_delta\"}\n\n").is_some()
        );
        assert!(usage_event(b"event: content_block_delta\ndata: {}\n\n").is_none());
        assert!(usage_event(b"event: message_start\ndata: {broken\n\n").is_none());
    }
}
