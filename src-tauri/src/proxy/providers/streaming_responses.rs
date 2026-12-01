//! OpenAI Responses API 流式转换模块
//!
//! 实现 Responses API SSE → Anthropic SSE 格式转换。
//!
//! Responses API 使用命名事件 (named events) 的生命周期模型：
//! response.created → output_item.added → content_part.added →
//! output_text.delta → content_part.done → output_item.done → response.completed
//!
//! 与 Chat Completions 的 delta chunk 模型完全不同，需要独立的状态机处理。

use super::bridge::anthropic::encode_stream_event;
use super::bridge::ir::{ContentBlock, StreamBlock, StreamEvent};
use super::bridge_common::StopReason;
use super::reasoning_bridge::{encode_openai_reasoning_item, reasoning_summary_text};
use super::transform_responses::{
    build_anthropic_usage_from_responses, sanitize_anthropic_tool_use_input_json,
};
use crate::proxy::sse::{Codec, SseFrame};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

mod done_item_fill;
mod output_items;

#[inline]
fn response_object_from_event(data: &Value) -> &Value {
    data.get("response").unwrap_or(data)
}

/// A gateway that ignored `stream: true` and returned one Responses JSON
/// document: decode it through the IR and replay it as a complete stream.
fn responses_json_to_anthropic_sse(body: Value) -> Vec<StreamEvent> {
    let response = match super::bridge::openai_responses::decode_response(&body) {
        Ok(response) => response,
        Err(error) => {
            return vec![anthropic_error_sse(
                &error.to_string(),
                "response_transform_error",
            )]
        }
    };

    let usage = response.usage.to_anthropic_json();
    let mut start_usage = usage.clone();
    start_usage["output_tokens"] = json!(0);
    let mut events = vec![StreamEvent::MessageStart {
        id: response.id.clone().unwrap_or_default(),
        model: response.model.clone(),
        usage: start_usage,
    }];

    for (index, block) in response.content.iter().enumerate() {
        let index = index as u32;
        match block {
            ContentBlock::Text { text } => {
                events.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::Text,
                });
                if !text.is_empty() {
                    events.push(StreamEvent::TextDelta {
                        index,
                        text: text.clone(),
                    });
                }
            }
            ContentBlock::ToolUse {
                id, name, input, ..
            } => {
                events.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::ToolUse {
                        id: id.clone(),
                        name: name.clone(),
                        empty_input: true,
                        call: Default::default(),
                    },
                });
                events.push(StreamEvent::InputJsonDelta {
                    index,
                    partial_json: serde_json::to_string(input).unwrap_or_else(|_| "{}".to_string()),
                });
            }
            ContentBlock::Thinking {
                thinking,
                signature,
                ..
            } => {
                events.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::Thinking { source: None },
                });
                if !thinking.is_empty() {
                    events.push(StreamEvent::ThinkingDelta {
                        index,
                        thinking: thinking.clone(),
                    });
                }
                if let Some(signature) = signature.as_ref().filter(|s| !s.is_empty()) {
                    events.push(StreamEvent::SignatureDelta {
                        index,
                        signature: signature.clone(),
                    });
                }
            }
            ContentBlock::RedactedThinking { data, .. } => events.push(StreamEvent::BlockStart {
                index,
                block: StreamBlock::RedactedThinking {
                    data: data.clone(),
                    source: None,
                },
            }),
            // The Responses decoder produces no other block types.
            _ => continue,
        }
        events.push(StreamEvent::BlockStop { index });
    }

    events.push(StreamEvent::MessageDelta {
        stop_reason: response.stop_reason,
        usage,
    });
    events.push(StreamEvent::MessageStop);
    events
}

fn responses_error_details(data: &Value, fallback: &str) -> (String, String) {
    let response = response_object_from_event(data);
    let error = response.get("error").unwrap_or(response);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .filter(|message| !message.trim().is_empty())
        .unwrap_or(fallback)
        .to_string();
    let error_type = error
        .get("type")
        .and_then(Value::as_str)
        .or_else(|| error.get("code").and_then(Value::as_str))
        .unwrap_or("upstream_error")
        .to_string();
    (message, error_type)
}

fn anthropic_error_sse(message: &str, error_type: &str) -> StreamEvent {
    StreamEvent::Error {
        error_type: error_type.to_string(),
        message: message.to_string(),
    }
}

#[inline]
fn content_part_key(data: &Value) -> Option<String> {
    if let (Some(item_id), Some(content_index)) = (
        data.get("item_id").and_then(|v| v.as_str()),
        data.get("content_index").and_then(|v| v.as_u64()),
    ) {
        return Some(format!("part:{item_id}:{content_index}"));
    }
    if let (Some(output_index), Some(content_index)) = (
        data.get("output_index").and_then(|v| v.as_u64()),
        data.get("content_index").and_then(|v| v.as_u64()),
    ) {
        return Some(format!("part:out:{output_index}:{content_index}"));
    }
    None
}

#[inline]
fn tool_item_key_from_added(data: &Value, item: &Value) -> Option<String> {
    if let Some(item_id) = item.get("id").and_then(|v| v.as_str()) {
        return Some(format!("tool:{item_id}"));
    }
    if let Some(item_id) = data.get("item_id").and_then(|v| v.as_str()) {
        return Some(format!("tool:{item_id}"));
    }
    if let Some(output_index) = data.get("output_index").and_then(|v| v.as_u64()) {
        return Some(format!("tool:out:{output_index}"));
    }
    None
}

#[inline]
fn tool_item_key_from_event(data: &Value) -> Option<String> {
    if let Some(item_id) = data.get("item_id").and_then(|v| v.as_str()) {
        return Some(format!("tool:{item_id}"));
    }
    if let Some(output_index) = data.get("output_index").and_then(|v| v.as_u64()) {
        return Some(format!("tool:out:{output_index}"));
    }
    None
}

#[inline]
fn reasoning_item_key(data: &Value, item: Option<&Value>) -> Option<String> {
    if let Some(item_id) = item
        .and_then(|value| value.get("id"))
        .and_then(Value::as_str)
        .or_else(|| data.get("item_id").and_then(Value::as_str))
    {
        return Some(format!("reasoning:{item_id}"));
    }
    data.get("output_index")
        .and_then(Value::as_u64)
        .map(|index| format!("reasoning:out:{index}"))
}

/// Resolve content index for a text/refusal content part event.
///
/// Uses `content_part_key` to look up or assign a stable index, falling back to
/// `fallback_open_index` when no key is available.
#[inline]
fn resolve_content_index(
    data: &Value,
    next_content_index: &mut u32,
    index_by_key: &mut HashMap<String, u32>,
    fallback_open_index: &mut Option<u32>,
) -> u32 {
    if let Some(k) = content_part_key(data) {
        if let Some(existing) = index_by_key.get(&k).copied() {
            existing
        } else {
            let assigned = *next_content_index;
            *next_content_index += 1;
            index_by_key.insert(k, assigned);
            assigned
        }
    } else if let Some(existing) = *fallback_open_index {
        existing
    } else {
        let assigned = *next_content_index;
        *next_content_index += 1;
        *fallback_open_index = Some(assigned);
        assigned
    }
}

/// Converter state for one Responses → Anthropic SSE stream (REF-03).
///
/// The `async_stream` generator below only frames SSE (and handles the
/// non-streaming JSON fallback); every upstream event goes through
/// [`Self::handle_event`], which dispatches to one method per event type.
struct ResponsesToAnthropicStream {
    message_id: Option<String>,
    current_model: Option<String>,
    has_sent_message_start: bool,
    has_tool_use: bool,
    next_content_index: u32,
    index_by_key: HashMap<String, u32>,
    open_indices: HashSet<u32>,
    fallback_open_index: Option<u32>,
    current_text_index: Option<u32>,
    tool_index_by_item_id: HashMap<String, u32>,
    tool_name_by_index: HashMap<u32, String>,
    tool_args_by_index: HashMap<u32, String>,
    tool_had_delta: HashSet<u32>,
    last_tool_index: Option<u32>,
    reasoning_index_by_item_id: HashMap<String, u32>,
    reasoning_item_by_index: HashMap<u32, Value>,
    reasoning_text_by_index: HashMap<u32, String>,
    legacy_reasoning_index: Option<u32>,
    has_substantive_output: bool,
    terminated: bool,
}

impl ResponsesToAnthropicStream {
    fn new() -> Self {
        Self {
            message_id: None,
            current_model: None,
            has_sent_message_start: false,
            has_tool_use: false,
            next_content_index: 0,
            index_by_key: HashMap::new(),
            open_indices: HashSet::new(),
            fallback_open_index: None,
            current_text_index: None,
            tool_index_by_item_id: HashMap::new(),
            tool_name_by_index: HashMap::new(),
            tool_args_by_index: HashMap::new(),
            tool_had_delta: HashSet::new(),
            last_tool_index: None,
            reasoning_index_by_item_id: HashMap::new(),
            reasoning_item_by_index: HashMap::new(),
            reasoning_text_by_index: HashMap::new(),
            legacy_reasoning_index: None,
            has_substantive_output: false,
            terminated: false,
        }
    }

    /// Handle one upstream SSE event (`event_name` resolved from the
    /// `event:` line or the payload `type`).
    fn handle_event(&mut self, event_name: &str, data: &Value, out: &mut Vec<StreamEvent>) {
        let delta_requires_message_start = matches!(
            event_name,
            "response.output_text.delta"
                | "response.refusal.delta"
                | "response.function_call_arguments.delta"
                | "response.reasoning_summary_text.delta"
                | "response.reasoning_text.delta"
                | "response.reasoning.delta"
        );
        if delta_requires_message_start {
            self.has_substantive_output = true;
        }
        if delta_requires_message_start && !self.has_sent_message_start {
            out.push(StreamEvent::MessageStart {
                id: self.message_id.clone().unwrap_or_default(),
                model: self.current_model.clone().unwrap_or_default(),
                usage: json!({"input_tokens": 0, "output_tokens": 0}),
            });
            self.has_sent_message_start = true;
        }

        match event_name {
            // ================================================
            // response.created → message_start
            // ================================================
            "response.created" => self.on_created(data, out),

            // ================================================
            // response.content_part.added → content_block_start (text)
            // ================================================
            "response.content_part.added" => self.on_content_part_added(data, out),

            // ================================================
            // response.output_text.delta → content_block_delta (text_delta)
            // ================================================
            "response.output_text.delta" => self.on_output_text_delta(data, out),

            // ================================================
            // response.refusal.delta → content_block_delta (text_delta)
            // ================================================
            "response.refusal.delta" => self.on_refusal_delta(data, out),

            // ================================================
            // response.content_part.done → content_block_stop
            // ================================================
            "response.content_part.done" => {}

            // ================================================
            // response.output_item.added (function_call) → content_block_start (tool_use)
            // ================================================
            "response.output_item.added" => self.on_output_item_added(data, out),

            // ================================================
            // response.function_call_arguments.delta → content_block_delta (input_json_delta)
            // ================================================
            "response.function_call_arguments.delta" => {
                self.on_function_call_arguments_delta(data, out)
            }

            // ================================================
            // response.function_call_arguments.done → content_block_stop
            // ================================================
            "response.function_call_arguments.done" => {
                self.on_function_call_arguments_done(data, out)
            }

            // ================================================
            // response.refusal.done → content_block_stop
            // ================================================
            "response.refusal.done" => self.on_refusal_done(data, out),

            // ================================================
            // Official reasoning text events → thinking_delta.
            // response.reasoning.delta is kept as a compatibility alias.
            // ================================================
            "response.reasoning_summary_text.delta"
            | "response.reasoning_text.delta"
            | "response.reasoning.delta" => self.on_reasoning_summary_text_delta(data, out),

            // ================================================
            // Official done events carry the complete visible text. If a
            // gateway omitted deltas, emit the text here. The block stays
            // open until output_item.done supplies encrypted_content.
            // ================================================
            "response.reasoning_summary_text.done" | "response.reasoning_text.done" => {
                self.on_reasoning_summary_text_done(data, out)
            }

            // Legacy gateways do not emit output_item.done, so retain the
            // old close behavior for their non-standard done event.
            "response.reasoning.done" => self.on_reasoning_done(data, out),

            // ================================================
            // response.completed / response.incomplete → message_delta + message_stop
            // ================================================
            "response.completed" | "response.incomplete" => {
                self.on_completed(event_name, data, out)
            }

            // ================================================
            // Semantic failures can be carried inside an HTTP 2xx SSE.
            // Preserve the upstream details instead of silently ending.
            // ================================================
            "response.failed" | "error" => self.on_failed(event_name, data, out),

            // Lifecycle events that don't need Anthropic counterparts.
            // Listed explicitly so new events trigger a match-completeness review.
            "response.output_text.done" => self.on_output_text_done(out),
            "response.output_item.done" => self.on_output_item_done(data, out),
            "response.reasoning_summary_part.added"
            | "response.reasoning_summary_part.done"
            | "response.in_progress" => {}

            // Any other unknown/future events — silently skip.
            _ => {}
        }
    }

    /// `response.created`
    fn on_created(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        let response_obj = response_object_from_event(data);
        if let Some(id) = response_obj.get("id").and_then(|i| i.as_str()) {
            self.message_id = Some(id.to_string());
        }
        if let Some(model) = response_obj.get("model").and_then(|m| m.as_str()) {
            self.current_model = Some(model.to_string());
        }

        self.has_sent_message_start = true;
        // Build usage with defensive null handling
        // Some() wrapper ensures build function always receives valid input
        // Fallback to empty object {} if usage field missing, ensuring message_start
        // event always has valid usage structure for VSCode Extension compatibility
        let start_usage = build_anthropic_usage_from_responses(Some(
            response_obj.get("usage").unwrap_or(&json!({})),
        ));

        log::debug!("[Claude/Responses] >>> Anthropic SSE: message_start");
        out.push(StreamEvent::MessageStart {
            id: self.message_id.clone().unwrap_or_default(),
            model: self.current_model.clone().unwrap_or_default(),
            usage: start_usage,
        });
    }

    /// `response.content_part.added`
    fn on_content_part_added(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        // 确保 message_start 已发送
        if !self.has_sent_message_start {
            out.push(StreamEvent::MessageStart {
                id: self.message_id.clone().unwrap_or_default(),
                model: self.current_model.clone().unwrap_or_default(),
                usage: json!({"input_tokens": 0, "output_tokens": 0}),
            });
            self.has_sent_message_start = true;
        }

        if let Some(part) = data.get("part") {
            let part_type = part.get("type").and_then(|t| t.as_str());
            if matches!(part_type, Some("output_text") | Some("refusal")) {
                let index = if let Some(index) = self.current_text_index {
                    index
                } else {
                    let index = resolve_content_index(
                        data,
                        &mut self.next_content_index,
                        &mut self.index_by_key,
                        &mut self.fallback_open_index,
                    );
                    self.current_text_index = Some(index);
                    index
                };

                if self.open_indices.contains(&index) {
                    return;
                }

                out.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::Text,
                });
                self.open_indices.insert(index);
            }
        }
    }

    /// `response.output_text.delta`
    fn on_output_text_delta(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(delta) = data.get("delta").and_then(|d| d.as_str()) {
            let index = if let Some(index) = self.current_text_index {
                index
            } else {
                let index = resolve_content_index(
                    data,
                    &mut self.next_content_index,
                    &mut self.index_by_key,
                    &mut self.fallback_open_index,
                );
                self.current_text_index = Some(index);
                index
            };

            if !self.open_indices.contains(&index) {
                out.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::Text,
                });
                self.open_indices.insert(index);
            }
            out.push(StreamEvent::TextDelta {
                index,
                text: (delta).to_string(),
            });
        }
    }

    /// `response.refusal.delta`
    fn on_refusal_delta(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(delta) = data.get("delta").and_then(|d| d.as_str()) {
            let index = if let Some(index) = self.current_text_index {
                index
            } else {
                let index = resolve_content_index(
                    data,
                    &mut self.next_content_index,
                    &mut self.index_by_key,
                    &mut self.fallback_open_index,
                );
                self.current_text_index = Some(index);
                index
            };

            if !self.open_indices.contains(&index) {
                out.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::Text,
                });
                self.open_indices.insert(index);
            }

            out.push(StreamEvent::TextDelta {
                index,
                text: (delta).to_string(),
            });
        }
    }
}

/// The Responses SSE → IR decoder as a push parser (REF-20): the streaming
/// converter below and the non-streaming SSE aggregator
/// (`handlers::aggregate`) share it.
pub(crate) struct ResponsesSseDecoder {
    codec: Codec,
    state: ResponsesToAnthropicStream,
    /// Aggregation only: fill items sent without deltas from their done
    /// snapshot (see `done_item_fill`).
    fill: Option<done_item_fill::DoneItemFill>,
}

impl ResponsesSseDecoder {
    pub(crate) fn new() -> Self {
        Self {
            codec: Codec::default(),
            state: ResponsesToAnthropicStream::new(),
            fill: None,
        }
    }

    /// A decoder for aggregating a buffered body into one response: an
    /// output item that arrives without deltas keeps the text / arguments
    /// of its done snapshot.
    pub(crate) fn for_aggregation() -> Self {
        Self {
            fill: Some(done_item_fill::DoneItemFill::default()),
            ..Self::new()
        }
    }

    /// Decode `bytes`. `eof` marks the end-of-stream sentinel (an empty
    /// push), so a final event without its trailing blank line still counts.
    pub(crate) fn push(&mut self, bytes: &[u8], eof: bool) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        let codec = &mut self.codec;
        let state = &mut self.state;
        codec.push(bytes);

        // A few compatible gateways ignore stream:true and return one
        // JSON document. Hold it intact until EOF, including any pretty-
        // printed blank lines that would otherwise look like SSE separators.
        let looks_like_json = matches!(
            codec
                .pending()
                .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
                .as_bytes()
                .first(),
            Some(b'{') | Some(b'[')
        );
        if looks_like_json && !eof {
            return out;
        }
        if looks_like_json && eof {
            match serde_json::from_str::<Value>(codec.pending().trim()) {
                Ok(body) => {
                    out.extend(responses_json_to_anthropic_sse(body));
                    state.terminated = true;
                }
                Err(error) => {
                    out.push(anthropic_error_sse(
                        &format!("Invalid JSON response from Responses upstream: {error}"),
                        "response_parse_error",
                    ));
                    state.terminated = true;
                }
            }
            codec.clear();
            return out;
        }

        if eof {
            codec.finish();
        }

        // SSE 事件由 \n\n 分隔
        while let Some(block) = codec.next_block() {
            if block.trim().is_empty() {
                continue;
            }

            // 解析 SSE 块：提取 event: 和 data: 行
            let frame = SseFrame::parse(&block);
            let Some(data_str) = frame.data() else {
                continue;
            };
            let event_type = frame.event;

            // 解析 JSON 数据
            let data: Value = match serde_json::from_str(&data_str) {
                Ok(v) => v,
                Err(_) => continue,
            };

            // Official streams use both a named SSE event and `type` in
            // the JSON payload. Compatible gateways sometimes omit the
            // `event:` line, so fall back to the payload type.
            let event_name = event_type
                .as_deref()
                .filter(|name| !name.is_empty())
                .or_else(|| data.get("type").and_then(Value::as_str))
                .unwrap_or("");

            log::debug!("[Claude/Responses] <<< SSE event: {event_name}");

            // Ignore every event after a terminal response. In particular,
            // do not synthesize message_start if a broken gateway emits a
            // late delta after response.failed/error.
            if state.terminated {
                continue;
            }

            match self.fill.as_mut() {
                Some(fill) => {
                    for (name, data) in fill.expand(event_name, &data) {
                        if !state.terminated {
                            state.handle_event(&name, &data, &mut out);
                        }
                    }
                }
                None => state.handle_event(event_name, &data, &mut out),
            }
        }
        out
    }

    /// A terminal event (`response.completed` / `failed` / ...) was decoded.
    pub(crate) fn terminated(&self) -> bool {
        self.state.terminated
    }

    /// The transport failed mid-stream.
    pub(crate) fn stream_error(&mut self, message: &str) -> Vec<StreamEvent> {
        self.state.terminated = true;
        vec![anthropic_error_sse(
            &format!("Stream error: {message}"),
            "stream_error",
        )]
    }

    /// End of input: a stream that never reached a terminal event is
    /// reported as truncated.
    pub(crate) fn finish(&mut self) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        if !self.state.terminated {
            self.state.finish_truncated(&mut out);
        }
        out
    }
}

/// 创建从 Responses API SSE 到 Anthropic SSE 的转换流
///
/// 状态机跟踪: message_id, current_model, has_sent_message_start, item/content index map
/// SSE 解析支持 named events (event: + data: 行)
pub fn create_anthropic_sse_stream_from_responses<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut decoder = ResponsesSseDecoder::new();

        // Append an EOF sentinel so the same parser handles a final SSE event that
        // omitted its trailing blank line. The boolean distinguishes the sentinel
        // from a legitimate empty upstream chunk.
        let stream = stream
            .map(|result| (result, false))
            .chain(futures::stream::once(async {
                (Ok::<Bytes, E>(Bytes::new()), true)
            }));
        tokio::pin!(stream);

        while let Some((chunk, is_eof)) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    for event in &decoder.push(&bytes, is_eof) {
                        let bytes = encode_stream_event(event);
                        if !bytes.is_empty() {
                            yield Ok(bytes);
                        }
                    }
                }
                Err(e) => {
                    log::error!("Responses stream error: {e}");
                    for event in &decoder.stream_error(&e.to_string()) {
                        yield Ok(encode_stream_event(event));
                    }
                    break;
                }
            }
        }

        for event in &decoder.finish() {
            yield Ok(encode_stream_event(event));
        }
    }
}

#[cfg(test)]
mod tests;
