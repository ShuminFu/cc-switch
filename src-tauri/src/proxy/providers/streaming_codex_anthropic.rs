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

    /// The input ended without `message_stop` (and without an error).
    fn finish_unterminated(&mut self) -> Vec<StreamEvent> {
        let mut events = Vec::new();
        if self.stop_reason.is_some() {
            // message_delta (stop_reason + final usage) arrived but the stream ended
            // before message_stop; the turn is semantically complete, finalize normally.
            self.finalize(&mut events);
        } else if self.has_substantive_output() {
            // Upstream truncated mid-stream (e.g. a proxy closed the connection without
            // an I/O error) after emitting partial output. Report it as incomplete so
            // Codex does not accept the truncated output as a normal completion.
            self.stop_reason = Some("max_tokens".to_string());
            self.stream_truncated = true;
            events.push(StreamEvent::MessageDelta {
                stop_reason: Some(StopReason::MaxTokens),
                usage: Value::Null,
            });
            self.finalize(&mut events);
        } else {
            // Stream ended before any terminal signal or output: surface a failure.
            events.extend(self.failed(
                "Upstream Anthropic stream ended before message_stop".to_string(),
                Some("stream_truncated".to_string()),
            ));
        }
        events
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

/// A whole buffered Anthropic Messages SSE body decoded into IR events
/// (REF-20: the non-streaming SSE aggregator shares the streaming decoder).
pub(crate) struct DecodedAnthropicSse {
    pub events: Vec<StreamEvent>,
    /// The merged Anthropic usage object (`message_start` + `message_delta`).
    pub usage: Value,
}

/// Decode a buffered Anthropic Messages SSE body the way the streaming
/// converter decodes a stream that ends there: the residual block without a
/// trailing blank line is processed, and an unterminated stream finalizes
/// (or fails) exactly as at the end of a live stream.
pub(crate) fn decode_anthropic_sse_body(body: &str) -> DecodedAnthropicSse {
    let mut buffer = body.to_string();
    let mut decoder = AnthropicStreamDecoder::default();
    let mut events = Vec::new();
    let mut failed = false;
    while let Some(block) = take_sse_block(&mut buffer) {
        let (decoded, block_failed) = decoder.process_sse_block(&block);
        events.extend(decoded);
        if block_failed {
            failed = true;
            break;
        }
    }
    if !failed && !buffer.trim().is_empty() && !decoder.completed {
        let (decoded, block_failed) = decoder.process_sse_block(&buffer);
        events.extend(decoded);
        failed = block_failed;
    }
    if !failed && !decoder.completed {
        events.extend(decoder.finish_unterminated());
    }
    DecodedAnthropicSse {
        events,
        usage: Value::Object(decoder.anthropic_usage),
    }
}

/// Convert the upstream Anthropic Messages SSE into the Responses SSE that Codex expects.
#[cfg(test)]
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
            let events = decoder.finish_unterminated();
            for bytes in encode_all(&mut encoder, &events) {
                yield Ok(bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests;
