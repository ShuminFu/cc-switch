//! Anthropic Messages SSE → OpenAI Responses SSE conversion.
//!
//! The opposite direction of `streaming_responses.rs` (Responses SSE → Anthropic SSE):
//! here the Codex client speaks Responses, while the upstream gateway speaks the native
//! Anthropic Messages protocol.
//!
//! REF-04: the Anthropic events are decoded into bridge IR [`StreamEvent`]s here;
//! `bridge::openai_responses_stream::StreamEncoder` renders the Responses events
//! (the same encoder serves the Chat → Responses stream).

use super::bridge::ir::{OutputItemIds, StopReason, StreamBlock, StreamEvent, ToolCallExt};
use super::bridge::openai_responses_stream::{StreamEncoder, StreamOptions};
use super::transform_codex_anthropic::{
    build_responses_usage_from_anthropic, encode_anthropic_thinking_block,
};
#[cfg(test)]
use super::transform_codex_anthropic::{
    decode_anthropic_thinking_block, ANTHROPIC_THINKING_ENCRYPTED_PREFIX,
};
use super::transform_codex_chat::CodexToolContext;
use super::transform_responses::sanitize_anthropic_tool_use_input_json;
use crate::proxy::json_canonical::canonicalize_tool_arguments_str;
use crate::proxy::sse::{strip_sse_field, take_sse_block};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Tool,
    Thinking,
}

#[derive(Debug)]
struct BlockState {
    kind: BlockKind,
    name: String,
    call_id: String,
    /// Everything streamed into the block (any delta type), plus a prefill.
    accum: String,
    /// For `tool_use`: the `input` carried on `content_block_start` (compact JSON),
    /// used as a fallback when the gateway sends the full input in the start event and
    /// emits no `input_json_delta`. Empty otherwise.
    start_input: String,
    /// The start block, updated with the streamed thinking and signature.
    source_block: Value,
    done: bool,
}

/// Decodes Anthropic Messages SSE events into stream IR events.
#[derive(Default)]
struct AnthropicStreamDecoder {
    started: bool,
    completed: bool,
    blocks: BTreeMap<u64, BlockState>,
    /// Some closed block became an output item.
    produced_item: bool,
    anthropic_usage: Map<String, Value>,
    stop_reason: Option<String>,
    stream_truncated: bool,
}

impl AnthropicStreamDecoder {
    fn start(&mut self, out: &mut Vec<StreamEvent>) {
        self.started = true;
        out.push(StreamEvent::MessageStart {
            id: String::new(),
            model: String::new(),
            usage: Value::Null,
        });
    }

    /// Merge a usage object (null fields ignored) and report the Responses
    /// usage of the merged totals.
    fn merge_usage(&mut self, usage: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(obj) = usage.as_object() {
            for (key, value) in obj {
                if !value.is_null() {
                    self.anthropic_usage.insert(key.clone(), value.clone());
                }
            }
        }
        if !self.anthropic_usage.is_empty() {
            out.push(StreamEvent::MessageUpdate {
                id: None,
                model: None,
                created_at: None,
                usage: Some(build_responses_usage_from_anthropic(Some(&Value::Object(
                    self.anthropic_usage.clone(),
                )))),
            });
        }
    }

    fn handle_message_start(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(message) = data.get("message") {
            out.push(StreamEvent::MessageUpdate {
                id: message
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                model: message
                    .get("model")
                    .and_then(|v| v.as_str())
                    .filter(|model| !model.is_empty())
                    .map(str::to_string),
                created_at: None,
                usage: None,
            });
            if let Some(usage) = message.get("usage") {
                self.merge_usage(usage, out);
            }
        }
        self.start(out);
    }

    fn handle_content_block_start(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        self.start(out);
        let Some(index) = data.get("index").and_then(|v| v.as_u64()) else {
            return;
        };
        let block = data.get("content_block").unwrap_or(&Value::Null);
        let field = |key: &str| block.get(key).and_then(Value::as_str).unwrap_or("");
        let (kind, ir_block, prefill) = match field("type") {
            "text" => (BlockKind::Text, StreamBlock::Text, field("text")),
            "tool_use" => (
                BlockKind::Tool,
                StreamBlock::ToolUse {
                    id: field("id").to_string(),
                    name: field("name").to_string(),
                    empty_input: false,
                    call: ToolCallExt::default(),
                },
                "",
            ),
            "thinking" => (
                BlockKind::Thinking,
                StreamBlock::Thinking {
                    source: Some(block.clone()),
                },
                field("thinking"),
            ),
            "redacted_thinking" => (
                BlockKind::Thinking,
                StreamBlock::RedactedThinking {
                    data: field("data").to_string(),
                    source: Some(block.clone()),
                },
                field("thinking"),
            ),
            _ => return,
        };
        // Some gateways put the full tool input on content_block_start and
        // emit no input_json_delta; keep it as a fallback (see close_block).
        let start_input = block
            .get("input")
            .filter(|v| v.as_object().map(|o| !o.is_empty()).unwrap_or(false))
            .map(|v| v.to_string())
            .filter(|_| kind == BlockKind::Tool)
            .unwrap_or_default();
        let ir_index = index as u32;
        out.push(StreamEvent::BlockStart {
            index: ir_index,
            block: ir_block,
        });
        if !prefill.is_empty() {
            out.push(StreamEvent::BlockPrefill {
                index: ir_index,
                text: prefill.to_string(),
            });
        }
        self.blocks.insert(
            index,
            BlockState {
                kind,
                name: if kind == BlockKind::Tool {
                    field("name").to_string()
                } else {
                    String::new()
                },
                call_id: if kind == BlockKind::Tool {
                    field("id").to_string()
                } else {
                    String::new()
                },
                accum: prefill.to_string(),
                start_input,
                source_block: block.clone(),
                done: false,
            },
        );
    }

    fn handle_content_block_delta(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        let Some(index) = data.get("index").and_then(|v| v.as_u64()) else {
            return;
        };
        let Some(block) = self.blocks.get_mut(&index) else {
            return;
        };
        let ir_index = index as u32;
        let delta = data.get("delta").unwrap_or(&Value::Null);
        let text = |key: &str| delta.get(key).and_then(|t| t.as_str()).unwrap_or("");

        match delta.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "text_delta" => {
                block.accum.push_str(text("text"));
                out.push(StreamEvent::TextDelta {
                    index: ir_index,
                    text: text("text").to_string(),
                });
            }
            "input_json_delta" => {
                let partial = text("partial_json");
                block.accum.push_str(partial);
                // The Read tool is sanitized when it closes, so no `pages: ""`
                // delta escapes mid-stream.
                if block.name != "Read" {
                    out.push(StreamEvent::InputJsonDelta {
                        index: ir_index,
                        partial_json: partial.to_string(),
                    });
                }
            }
            "thinking_delta" => {
                block.accum.push_str(text("thinking"));
                block.source_block["thinking"] = json!(block.accum);
                out.push(StreamEvent::ThinkingDelta {
                    index: ir_index,
                    thinking: text("thinking").to_string(),
                });
            }
            "signature_delta" => {
                if let Some(signature) = delta.get("signature").and_then(Value::as_str) {
                    block.source_block["signature"] = json!(signature);
                    out.push(StreamEvent::SignatureDelta {
                        index: ir_index,
                        signature: signature.to_string(),
                    });
                }
            }
            _ => {}
        }
    }

    fn close_block(&mut self, index: u64, out: &mut Vec<StreamEvent>) {
        let Some(block) = self.blocks.get_mut(&index) else {
            return;
        };
        if block.done {
            return;
        }
        block.done = true;
        let ir_index = index as u32;

        match block.kind {
            BlockKind::Text => self.produced_item = true,
            BlockKind::Tool => {
                // Prefer streamed input_json_delta; fall back to the input on
                // content_block_start when the gateway emitted no deltas (as
                // the non-streaming aggregator does).
                let raw_input = if block.accum.trim().is_empty() {
                    &block.start_input
                } else {
                    &block.accum
                };
                let arguments = if raw_input.trim().is_empty() {
                    "{}".to_string()
                } else if block.name == "Read" {
                    sanitize_anthropic_tool_use_input_json("Read", raw_input)
                } else {
                    canonicalize_tool_arguments_str(raw_input)
                };
                out.push(StreamEvent::ToolCallDone {
                    index: ir_index,
                    arguments,
                    reasoning: None,
                    incomplete: self.stream_truncated,
                });
                self.produced_item = true;
            }
            BlockKind::Thinking => {
                let mut source = block.source_block.clone();
                if source.get("type").and_then(Value::as_str) == Some("thinking") {
                    source["thinking"] = json!(block.accum);
                }
                // Unsigned thinking cannot be replayed and yields no item.
                if encode_anthropic_thinking_block(&source).is_some() {
                    self.produced_item = true;
                }
            }
        }
        out.push(StreamEvent::BlockStop { index: ir_index });
    }

    fn handle_message_delta(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(reason) = data.pointer("/delta/stop_reason").and_then(|v| v.as_str()) {
            self.stop_reason = Some(reason.to_string());
            out.push(StreamEvent::MessageDelta {
                stop_reason: Some(StopReason::from_anthropic(reason)),
                usage: Value::Null,
            });
        }
        if let Some(usage) = data.get("usage") {
            self.merge_usage(usage, out);
        }
    }

    /// Whether any partial output was produced (completed items, buffered text, or a
    /// started tool call). Used to distinguish a truncated-with-output stream (report
    /// incomplete) from one that produced nothing (report failed).
    fn has_substantive_output(&self) -> bool {
        self.produced_item
            || self.blocks.values().any(|b| {
                !b.accum.trim().is_empty()
                    || !b.call_id.trim().is_empty()
                    || !b.name.trim().is_empty()
            })
    }

    fn finalize(&mut self, out: &mut Vec<StreamEvent>) {
        if self.completed {
            return;
        }
        self.start(out);
        // Close any blocks still open.
        let open: Vec<u64> = self
            .blocks
            .iter()
            .filter(|(_, b)| !b.done)
            .map(|(index, _)| *index)
            .collect();
        for index in open {
            self.close_block(index, out);
        }
        out.push(StreamEvent::MessageStop);
        self.completed = true;
    }

    fn failed(&mut self, message: String, error_type: Option<String>) -> Option<StreamEvent> {
        if self.completed {
            return None;
        }
        self.completed = true;
        Some(StreamEvent::Error {
            error_type: error_type.unwrap_or_default(),
            message,
        })
    }

    /// Feed one SSE block; returns the IR events and whether it failed the
    /// stream.
    fn process_sse_block(&mut self, block: &str) -> (Vec<StreamEvent>, bool) {
        let mut out = Vec::new();
        if block.trim().is_empty() {
            return (out, false);
        }
        let mut event_name: Option<String> = None;
        let mut data_parts: Vec<String> = Vec::new();
        for line in block.lines() {
            if let Some(event) = strip_sse_field(line, "event") {
                event_name = Some(event.trim().to_string());
            }
            if let Some(data) = strip_sse_field(line, "data") {
                data_parts.push(data.to_string());
            }
        }
        if data_parts.is_empty() {
            return (out, false);
        }
        let Ok(data) = serde_json::from_str::<Value>(&data_parts.join("\n")) else {
            return (out, false);
        };
        let msg_type = data
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or(event_name)
            .unwrap_or_default();
        self.process_event(&msg_type, &data, &mut out);
        let failed = msg_type == "error";
        (out, failed)
    }

    fn process_event(&mut self, msg_type: &str, data: &Value, out: &mut Vec<StreamEvent>) {
        match msg_type {
            "message_start" => self.handle_message_start(data, out),
            "content_block_start" => self.handle_content_block_start(data, out),
            "content_block_delta" => self.handle_content_block_delta(data, out),
            "content_block_stop" => {
                if let Some(index) = data.get("index").and_then(|v| v.as_u64()) {
                    self.close_block(index, out);
                }
            }
            "message_delta" => self.handle_message_delta(data, out),
            "message_stop" => self.finalize(out),
            "error" => {
                let (message, error_type) = extract_anthropic_sse_error(data);
                out.extend(self.failed(message, error_type));
            }
            _ => {}
        }
    }
}

fn extract_anthropic_sse_error(value: &Value) -> (String, Option<String>) {
    let error = value.get("error").unwrap_or(value);
    let message = error
        .as_str()
        .map(ToString::to_string)
        .or_else(|| {
            error
                .get("message")
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| error.to_string());
    let error_type = error
        .get("type")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    (message, error_type)
}

fn json_document_candidate(input: &str) -> Option<&str> {
    let trimmed = input.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
    matches!(trimmed.as_bytes().first(), Some(b'{') | Some(b'[')).then_some(trimmed)
}

fn new_encoder(tool_context: CodexToolContext) -> StreamEncoder {
    StreamEncoder::new(
        StreamOptions {
            item_ids: OutputItemIds::Indexed,
            custom_input_delta: false,
        },
        tool_context,
    )
}

fn encode_all(encoder: &mut StreamEncoder, events: &[StreamEvent]) -> Vec<Bytes> {
    events
        .iter()
        .flat_map(|event| encoder.encode(event))
        .collect()
}

/// IR events of a complete non-streaming Anthropic message (or error envelope),
/// replayed as the stream it would have been.
fn events_from_anthropic_message(body: &Value) -> Vec<StreamEvent> {
    let mut decoder = AnthropicStreamDecoder::default();
    let mut out = Vec::new();
    if body.get("type").and_then(Value::as_str) == Some("error") || body.get("error").is_some() {
        let (message, error_type) = extract_anthropic_sse_error(body);
        out.extend(decoder.failed(message, error_type));
        return out;
    }

    let mut message_start = body.clone();
    message_start["content"] = json!([]);
    decoder.handle_message_start(
        &json!({ "type": "message_start", "message": message_start }),
        &mut out,
    );

    if let Some(content) = body.get("content").and_then(Value::as_array) {
        for (index, block) in content.iter().enumerate() {
            let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
            let mut start_block = block.clone();
            match block_type {
                "text" => start_block["text"] = json!(""),
                "thinking" => start_block["thinking"] = json!(""),
                _ => {}
            }
            decoder.handle_content_block_start(
                &json!({ "type": "content_block_start", "index": index, "content_block": start_block }),
                &mut out,
            );
            let delta = match block_type {
                "text" => block
                    .get("text")
                    .and_then(Value::as_str)
                    .map(|text| json!({ "type": "text_delta", "text": text })),
                "thinking" => block
                    .get("thinking")
                    .and_then(Value::as_str)
                    .map(|thinking| json!({ "type": "thinking_delta", "thinking": thinking })),
                _ => None,
            };
            if let Some(delta) = delta {
                decoder.handle_content_block_delta(
                    &json!({ "type": "content_block_delta", "index": index, "delta": delta }),
                    &mut out,
                );
            }
            decoder.close_block(index as u64, &mut out);
        }
    }

    decoder.handle_message_delta(
        &json!({
            "type": "message_delta",
            "delta": { "stop_reason": body.get("stop_reason").cloned().unwrap_or(Value::Null) }
        }),
        &mut out,
    );
    decoder.finalize(&mut out);
    out
}

/// Convert a complete non-streaming Anthropic message (or error envelope) into
/// the same Responses SSE lifecycle emitted by the live stream converter. Some
/// compatible gateways ignore `stream:true` and return JSON with HTTP 200.
pub(crate) fn responses_sse_events_from_anthropic_message(
    body: &Value,
    tool_context: CodexToolContext,
) -> Vec<Bytes> {
    let mut encoder = new_encoder(tool_context);
    encode_all(&mut encoder, &events_from_anthropic_message(body))
}

/// Convert the upstream Anthropic Messages SSE into the Responses SSE that Codex expects.
#[allow(dead_code)]
pub fn create_responses_sse_stream_from_anthropic<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    create_responses_sse_stream_from_anthropic_with_context(stream, CodexToolContext::default())
}

pub(crate) fn create_responses_sse_stream_from_anthropic_with_context<
    E: std::error::Error + Send + 'static,
>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
    tool_context: CodexToolContext,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut buffer = String::new();
        let mut utf8_remainder: Vec<u8> = Vec::new();
        let mut decoder = AnthropicStreamDecoder::default();
        let mut encoder = new_encoder(tool_context);
        let mut stream_failed = false;

        tokio::pin!(stream);

        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    crate::proxy::sse::append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);

                    // A few compatible gateways ignore stream:true and return one
                    // JSON document. Hold that body intact (including pretty-printed
                    // blank lines) until EOF instead of discarding it as SSE blocks.
                    if json_document_candidate(&buffer).is_none() {
                        while let Some(block) = take_sse_block(&mut buffer) {
                            let (events, failed) = decoder.process_sse_block(&block);
                            for bytes in encode_all(&mut encoder, &events) {
                                yield Ok(bytes);
                            }
                            if failed {
                                stream_failed = true;
                                break;
                            }
                        }
                    }

                    if stream_failed {
                        break;
                    }
                }
                Err(e) => {
                    let failed = decoder.failed(
                        format!("Stream error: {e}"),
                        Some("stream_error".to_string()),
                    );
                    for bytes in encode_all(&mut encoder, failed.as_slice()) {
                        yield Ok(bytes);
                    }
                    stream_failed = true;
                    break;
                }
            }
        }

        // Process a final event even when the upstream omitted the trailing blank
        // line. This is common with buffering reverse proxies and must not discard
        // the last delta or terminal message_stop.
        if !stream_failed && !buffer.trim().is_empty() {
            if !decoder.started {
                if let Some(candidate) = json_document_candidate(&buffer) {
                    if let Ok(body) = serde_json::from_str::<Value>(candidate) {
                        let tool_context = encoder.tool_context().clone();
                        for bytes in responses_sse_events_from_anthropic_message(&body, tool_context) {
                            yield Ok(bytes);
                        }
                        decoder.completed = true;
                    }
                }
            }
            if !decoder.completed {
                let (events, failed) = decoder.process_sse_block(&buffer);
                for bytes in encode_all(&mut encoder, &events) {
                    yield Ok(bytes);
                }
                stream_failed = failed;
            }
        }

        if !stream_failed && !decoder.completed {
            let mut events = Vec::new();
            if decoder.stop_reason.is_some() {
                // message_delta (stop_reason + final usage) arrived but the stream ended
                // before message_stop; the turn is semantically complete, finalize normally.
                decoder.finalize(&mut events);
            } else if decoder.has_substantive_output() {
                // Upstream truncated mid-stream (e.g. a proxy closed the connection without
                // an I/O error) after emitting partial output. Report it as incomplete so
                // Codex does not accept the truncated output as a normal completion.
                decoder.stop_reason = Some("max_tokens".to_string());
                decoder.stream_truncated = true;
                events.push(StreamEvent::MessageDelta {
                    stop_reason: Some(StopReason::MaxTokens),
                    usage: Value::Null,
                });
                decoder.finalize(&mut events);
            } else {
                // Stream ended before any terminal signal or output: surface a failure.
                events.extend(decoder.failed(
                    "Upstream Anthropic stream ended before message_stop".to_string(),
                    Some("stream_truncated".to_string()),
                ));
            }
            for bytes in encode_all(&mut encoder, &events) {
                yield Ok(bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream;

    async fn run(input: &str) -> String {
        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_responses_sse_stream_from_anthropic(upstream);
        let chunks: Vec<_> = converted.collect().await;
        chunks
            .into_iter()
            .map(|c| String::from_utf8_lossy(c.unwrap().as_ref()).to_string())
            .collect::<String>()
    }

    async fn run_with_context(input: &str, context: CodexToolContext) -> String {
        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        create_responses_sse_stream_from_anthropic_with_context(upstream, context)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect()
    }

    fn render_message_events(body: &Value) -> String {
        responses_sse_events_from_anthropic_message(body, CodexToolContext::default())
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(&chunk).to_string())
            .collect()
    }

    #[test]
    fn test_json_error_envelope_preserves_upstream_error() {
        let merged = render_message_events(&json!({
            "type": "error",
            "error": { "type": "authentication_error", "message": "bad key" }
        }));
        assert!(merged.contains("event: response.failed"));
        assert!(merged.contains("authentication_error"));
        assert!(merged.contains("bad key"));
        assert!(!merged.contains("stream_truncated"));
    }

    #[test]
    fn test_json_message_becomes_complete_responses_stream() {
        let merged = render_message_events(&json!({
            "id": "msg_json",
            "type": "message",
            "role": "assistant",
            "model": "claude",
            "content": [{ "type": "text", "text": "Hello" }],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 4, "output_tokens": 2 }
        }));
        assert!(merged.contains("event: response.created"));
        assert!(merged.contains("event: response.output_text.delta"));
        assert!(merged.contains("\"delta\":\"Hello\""));
        assert!(merged.contains("event: response.completed"));
        assert!(merged.contains("\"status\":\"completed\""));
        assert!(!merged.contains("event: response.failed"));
    }

    #[tokio::test]
    async fn test_raw_json_error_body_is_not_reported_as_truncated_sse() {
        let merged = run(concat!(
            "{\n",
            "  \"type\": \"error\",\n\n",
            "  \"error\": {\"type\":\"overloaded_error\",\"message\":\"busy\"}\n",
            "}"
        ))
        .await;
        assert!(merged.contains("event: response.failed"));
        assert!(merged.contains("overloaded_error"));
        assert!(merged.contains("busy"));
        assert!(!merged.contains("stream_truncated"));
    }

    #[tokio::test]
    async fn test_raw_json_message_body_becomes_responses_stream() {
        let merged = run(
            r#"{"id":"msg_json","type":"message","role":"assistant","model":"claude","content":[{"type":"text","text":"Hello"}],"stop_reason":"end_turn","usage":{"input_tokens":4,"output_tokens":2}}"#,
        )
        .await;
        assert!(merged.contains("event: response.output_text.delta"));
        assert!(merged.contains("\"delta\":\"Hello\""));
        assert!(merged.contains("event: response.completed"));
        assert!(!merged.contains("stream_truncated"));
    }

    #[tokio::test]
    async fn test_text_stream() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"model\":\"claude\",\"usage\":{\"input_tokens\":12,\"output_tokens\":0}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("event: response.created"));
        assert!(merged.contains("\"id\":\"resp_msg_1\""));
        assert!(merged.contains("\"model\":\"claude\""));
        assert!(merged.contains("event: response.output_text.delta"));
        assert!(merged.contains("\"delta\":\"Hello\""));
        assert!(merged.contains("event: response.completed"));
        assert!(merged.contains("\"status\":\"completed\""));
        assert!(merged.contains("\"input_tokens\":12"));
        assert!(merged.contains("\"output_tokens\":3"));
    }

    #[tokio::test]
    async fn test_truncated_stream_with_output_reports_incomplete() {
        // Upstream closes after partial text but before message_delta/message_stop.
        // The partial output must be reported as incomplete, not a normal completion.
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_t1\",\"model\":\"claude\",\"usage\":{\"input_tokens\":4}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"partial\"}}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("\"delta\":\"partial\""));
        assert!(merged.contains("event: response.completed"));
        // The top-level response is incomplete (message output items keep their own
        // "completed" status, but the response status must not be "completed").
        assert!(merged.contains("\"status\":\"incomplete\""));
        assert!(merged.contains("\"reason\":\"max_output_tokens\""));
    }

    #[tokio::test]
    async fn test_truncated_tool_call_is_not_marked_completed() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_tool_truncated\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"exec\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"cmd\\\":\"}}\n\n"
        );

        let merged = run(input).await;
        assert!(merged.contains("\"status\":\"incomplete\""));
        assert!(!merged.contains("event: response.function_call_arguments.done"));
        assert!(merged.contains("\"reason\":\"max_output_tokens\""));
    }

    #[tokio::test]
    async fn test_truncated_stream_without_output_reports_failed() {
        // Upstream closes before producing any output or terminal signal: report failed.
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_t2\",\"model\":\"claude\"}}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("event: response.failed"));
        assert!(merged.contains("stream_truncated"));
        assert!(!merged.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn test_stop_reason_without_message_stop_completes() {
        // message_delta carried the stop_reason and final usage, but the stream ended
        // before message_stop; the turn is complete and should finalize normally.
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_t3\",\"model\":\"claude\",\"usage\":{\"input_tokens\":4}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"done\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("event: response.completed"));
        assert!(merged.contains("\"status\":\"completed\""));
        assert!(!merged.contains("event: response.failed"));
    }

    #[tokio::test]
    async fn test_tool_use_stream() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_2\",\"model\":\"claude\",\"usage\":{\"input_tokens\":5}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"get_weather\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"city\\\":\\\"Tokyo\\\"}\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":7}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("\"type\":\"function_call\""));
        assert!(merged.contains("\"call_id\":\"toolu_1\""));
        assert!(merged.contains("\"name\":\"get_weather\""));
        assert!(merged.contains("event: response.function_call_arguments.delta"));
        assert!(merged.contains("event: response.function_call_arguments.done"));
        assert!(merged.contains("\"status\":\"completed\""));
    }

    #[tokio::test]
    async fn test_tool_use_input_only_in_start_event() {
        // Some gateways carry the full tool input on content_block_start and emit no
        // input_json_delta. The arguments must still be populated (previously empty) —
        // matching the non-streaming aggregator's behavior.
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_si\",\"model\":\"claude\",\"usage\":{\"input_tokens\":5}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_i\",\"name\":\"get_weather\",\"input\":{\"city\":\"Tokyo\"}}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":3}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("\"name\":\"get_weather\""));
        assert!(merged.contains("event: response.function_call_arguments.done"));
        // The tool arguments came from the start event, not from any delta.
        assert!(merged.contains("Tokyo"));
        assert!(merged.contains("\"status\":\"completed\""));
    }

    #[tokio::test]
    async fn test_thinking_stream() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_3\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hmm\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("\"type\":\"reasoning\""));
        assert!(merged.contains("event: response.reasoning_summary_text.delta"));
        assert!(merged.contains("\"delta\":\"hmm\""));
        assert!(merged.contains(ANTHROPIC_THINKING_ENCRYPTED_PREFIX));
    }

    #[tokio::test]
    async fn test_thinking_signature_is_preserved() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_sig\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hmm\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig_abc\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run(input).await;
        let encoded_start = merged.find(ANTHROPIC_THINKING_ENCRYPTED_PREFIX).unwrap();
        let encoded = merged[encoded_start..].split('"').next().unwrap();
        let block = decode_anthropic_thinking_block(encoded).unwrap();
        assert_eq!(block["signature"], "sig_abc");
        assert_eq!(block["thinking"], "hmm");
    }

    #[tokio::test]
    async fn test_max_tokens_incomplete() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_4\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"partial\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("\"status\":\"incomplete\""));
        assert!(merged.contains("\"reason\":\"max_output_tokens\""));
    }

    #[tokio::test]
    async fn test_read_tool_drops_empty_pages() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_5\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_r\",\"name\":\"Read\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"file_path\\\":\\\"/tmp/x\\\",\\\"pages\\\":\\\"\\\"}\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("/tmp/x"));
        assert!(!merged.contains("pages"));
    }

    #[tokio::test]
    async fn test_empty_read_input_finishes_as_empty_object() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_read\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_r\",\"name\":\"Read\",\"input\":{}}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("\"arguments\":\"{}\""));
    }

    #[tokio::test]
    async fn test_namespace_tool_stream_restores_namespace() {
        let context = super::super::transform_codex_chat::build_codex_tool_context_from_request(
            &json!({
                "tools": [{
                    "type": "namespace",
                    "name": "mcp_files",
                    "tools": [{"type": "function", "name": "read", "parameters": {"type": "object"}}]
                }]
            }),
        );
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_ns\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_1\",\"name\":\"mcp_files__read\",\"input\":{}}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let merged = run_with_context(input, context).await;
        assert!(merged.contains("\"namespace\":\"mcp_files\""));
        assert!(merged.contains("\"name\":\"read\""));
    }

    #[tokio::test]
    async fn test_final_event_without_blank_line_is_processed() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_tail\"}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"tail\"}}"
        );
        let merged = run(input).await;
        assert!(merged.contains("\"delta\":\"tail\""));
        assert!(merged.contains("\"status\":\"incomplete\""));
    }

    #[tokio::test]
    async fn test_error_after_message_stop_does_not_emit_second_terminal_event() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_terminal\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
            "event: error\n",
            "data: {\"type\":\"error\",\"error\":{\"message\":\"late\"}}\n\n"
        );
        let merged = run(input).await;
        assert_eq!(merged.matches("event: response.completed").count(), 1);
        assert_eq!(merged.matches("event: response.failed").count(), 0);
    }

    #[tokio::test]
    async fn test_error_event_becomes_failed() {
        let input = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_6\",\"model\":\"claude\"}}\n\n",
            "event: error\n",
            "data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"boom\"}}\n\n"
        );
        let merged = run(input).await;
        assert!(merged.contains("event: response.failed"));
        assert!(merged.contains("boom"));
    }
}
