//! 流式响应转换模块
//!
//! 实现 OpenAI SSE → Anthropic SSE 格式转换

use super::codex_chat_common::{
    chat_error_is_reportable, chat_error_text, extract_reasoning_field_text, InlineThinkSplitter,
    ThinkSegment,
};
use super::streaming_responses::message_json_to_events;
use super::transform::{
    anthropic_safe_tool_id, openai_to_anthropic, openai_usage_to_anthropic,
    promote_end_turn_for_tool_use,
};
use crate::proxy::sse::{json_document_candidate, strip_sse_field, take_sse_block, BodyMode};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
struct ToolBlockState {
    /// Anthropic content index, assigned when the block actually starts so
    /// that `content_block_start` indices stay 0,1,2… in emission order.
    anthropic_index: Option<u32>,
    /// Order in which this tool call was first seen; late starts follow it.
    first_seen: usize,
    /// Raw upstream id; sanitized with [`anthropic_safe_tool_id`] on emission.
    id: String,
    name: String,
    started: bool,
    pending_args: String,
    /// 连续空白字符计数 — 用于检测 Copilot 无限换行 bug
    /// 当 function call 参数中的连续空白字符达到阈值时，强制终止流
    consecutive_whitespace: usize,
    /// 是否已因无限空白 bug 被中止
    aborted: bool,
}

/// 无限空白 bug 的连续空白字符阈值
const INFINITE_WHITESPACE_THRESHOLD: usize = 500;

fn default_anthropic_usage_json() -> Value {
    json!({
        "input_tokens": 0,
        "output_tokens": 0
    })
}

fn build_message_delta_event(stop_reason: Option<String>, usage_json: Option<Value>) -> Value {
    let usage = usage_json
        .filter(|usage| usage.is_object())
        .unwrap_or_else(default_anthropic_usage_json);

    json!({
        "type": "message_delta",
        "delta": {
            "stop_reason": stop_reason,
            "stop_sequence": null
        },
        "usage": usage
    })
}

fn anthropic_sse_event(event_name: &str, payload: &Value) -> Bytes {
    Bytes::from(format!(
        "event: {event_name}\ndata: {}\n\n",
        serde_json::to_string(payload).unwrap_or_default()
    ))
}

fn anthropic_error_event(error_type: &str, message: &str) -> Bytes {
    anthropic_sse_event(
        "error",
        &json!({
            "type": "error",
            "error": {
                "type": error_type,
                "message": message
            }
        }),
    )
}

/// Map a numeric upstream error code (usually an HTTP status) to an Anthropic error type.
fn anthropic_error_type_for_status(code: u64) -> &'static str {
    match code {
        429 => "rate_limit_error",
        401 => "authentication_error",
        403 => "permission_error",
        400 | 422 => "invalid_request_error",
        503 | 529 => "overloaded_error",
        _ => "api_error",
    }
}

/// Detect an in-band error carried by a Chat Completions SSE payload.
///
/// An error is signalled by an `event: error` SSE block, a reportable
/// top-level `error` (see [`chat_error_is_reportable`]; placeholder shapes such
/// as `{}` or `false` that some gateways attach to every chunk are ignored), or
/// OpenRouter's `choices[0].finish_reason == "error"`. Returns the Anthropic
/// `(error_type, message)` pair.
fn detect_chat_stream_error(event_name: Option<&str>, value: &Value) -> Option<(String, String)> {
    let error = value
        .get("error")
        .filter(|error| chat_error_is_reportable(error));
    let finish_error = value
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        == Some("error");
    if event_name != Some("error") && error.is_none() && !finish_error {
        return None;
    }

    let source = error.unwrap_or(value);
    let message = chat_error_text(source).unwrap_or_else(|| {
        if error.is_none() && finish_error {
            "Upstream stream finished with finish_reason \"error\"".to_string()
        } else {
            serde_json::to_string(source).unwrap_or_default()
        }
    });

    let code = source.get("code");
    let error_type = source
        .get("type")
        .and_then(Value::as_str)
        .filter(|kind| !kind.is_empty() && *kind != "error")
        .map(ToString::to_string)
        .or_else(|| match code {
            Some(Value::String(code)) if !code.is_empty() => Some(
                code.parse::<u64>()
                    .map(|status| anthropic_error_type_for_status(status).to_string())
                    .unwrap_or_else(|_| code.clone()),
            ),
            Some(Value::Number(number)) => number
                .as_u64()
                .map(|status| anthropic_error_type_for_status(status).to_string()),
            _ => None,
        })
        .unwrap_or_else(|| "api_error".to_string());

    Some((error_type, message))
}

/// Converter state for one Chat Completions → Anthropic SSE stream.
///
/// Event-producing methods return `Vec<Bytes>` because `async_stream!` cannot
/// yield from closures or nested functions.
#[derive(Default)]
struct ChatToAnthropicState {
    message_id: Option<String>,
    current_model: Option<String>,
    next_content_index: u32,
    has_sent_message_start: bool,
    // 某些上游 provider（如 OpenRouter 的 kimi-k2.6）会在 tool_use 后发送多个
    // 带 finish_reason 的 SSE chunk。Anthropic 协议要求每个消息流只能有一个
    // message_delta，重复会导致 Claude Code abort 连接。因此需要：
    // 1) has_emitted_message_delta: 去重，只处理第一个 finish_reason
    // 2) pending_message_delta: 缓存延迟到 [DONE] 发送，确保 usage 完整
    has_emitted_message_delta: bool,
    pending_message_delta: Option<(Option<String>, Option<Value>)>,
    has_sent_message_stop: bool,
    latest_usage: Option<Value>,
    current_non_tool_block_type: Option<&'static str>,
    current_non_tool_block_index: Option<u32>,
    tool_blocks_by_index: HashMap<usize, ToolBlockState>,
    /// Number of distinct tool calls seen so far (source of `first_seen`).
    tool_calls_seen: usize,
    open_tool_block_indices: HashSet<u32>,
    /// Key of the most recently touched tool state, for continuation deltas
    /// that omit `index` and `id`.
    last_tool_key: Option<usize>,
    /// A non-empty text delta has been emitted.
    has_text_output: bool,
    /// At least one tool_use content block has been started.
    has_started_tool_block: bool,
    /// Splits a leading inline `<think>…</think>` out of `delta.content`.
    inline_think: InlineThinkSplitter,
    /// A terminal event (message_stop or error) has been emitted; all further
    /// input is ignored.
    terminated: bool,
}

impl ChatToAnthropicState {
    /// Handle one SSE block (everything between two blank lines).
    fn handle_sse_block(&mut self, block: &str) -> Vec<Bytes> {
        let mut out = Vec::new();
        if self.terminated || block.trim().is_empty() {
            return out;
        }

        let event_name = block
            .lines()
            .find_map(|line| strip_sse_field(line, "event"))
            .map(str::trim);
        let mut saw_data = false;
        for line in block.lines() {
            let Some(data) = strip_sse_field(line, "data") else {
                continue;
            };
            saw_data = true;
            out.extend(self.handle_data(event_name, data));
            if self.terminated {
                return out;
            }
        }

        if !saw_data && event_name == Some("error") {
            out.push(self.error_event("api_error", "Upstream emitted an SSE error event"));
        }
        out
    }

    fn handle_data(&mut self, event_name: Option<&str>, data: &str) -> Vec<Bytes> {
        if data.trim() == "[DONE]" {
            log::debug!("[Claude/OpenRouter] <<< OpenAI SSE: [DONE]");
            return self.handle_done();
        }

        let value = match serde_json::from_str::<Value>(data) {
            Ok(value) => value,
            Err(_) => {
                log::debug!(
                    "[Claude/OpenRouter] Ignoring unparseable SSE data payload ({} bytes)",
                    data.len()
                );
                if event_name == Some("error") {
                    let message = data.trim();
                    let message = if message.is_empty() {
                        "Upstream emitted an SSE error event"
                    } else {
                        message
                    };
                    return vec![self.error_event("api_error", message)];
                }
                return Vec::new();
            }
        };

        if let Some((error_type, message)) = detect_chat_stream_error(event_name, &value) {
            log::warn!("[Claude/OpenRouter] Upstream stream error ({error_type}): {message}");
            return vec![self.error_event(&error_type, &message)];
        }

        self.handle_chunk(&value)
    }

    fn error_event(&mut self, error_type: &str, message: &str) -> Bytes {
        self.terminated = true;
        anthropic_error_event(error_type, message)
    }

    fn message_stop_event(&mut self) -> Bytes {
        self.has_sent_message_stop = true;
        self.terminated = true;
        anthropic_sse_event("message_stop", &json!({"type": "message_stop"}))
    }

    /// `[DONE]`: finish the message and ignore all further input.
    fn handle_done(&mut self) -> Vec<Bytes> {
        let mut out = Vec::new();
        if self.has_emitted_message_delta {
            // 流正常结束，发出缓存的 message_delta（含完整 usage）。
            if let Some((stop_reason, usage_json)) = self.pending_message_delta.take() {
                let event = build_message_delta_event(stop_reason, usage_json);
                log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta (from pending)");
                out.push(anthropic_sse_event("message_delta", &event));
            }
            log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_stop");
            out.push(self.message_stop_event());
        } else if !self.has_sent_message_start {
            out.push(
                self.error_event("api_error", "upstream stream completed without any choices"),
            );
        } else {
            // [DONE] without a finish_reason: close everything and finish the
            // message instead of leaving blocks dangling.
            out.extend(self.flush_inline_think());
            out.extend(self.close_blocks_for_finish());
            let stop_reason = if self.has_started_tool_block {
                "tool_use"
            } else {
                "end_turn"
            };
            let event =
                build_message_delta_event(Some(stop_reason.to_string()), self.latest_usage.clone());
            log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta ([DONE] without finish_reason)");
            out.push(anthropic_sse_event("message_delta", &event));
            out.push(self.message_stop_event());
        }
        self.terminated = true;
        out
    }

    /// Clean EOF (no `[DONE]`, no transport error).
    fn handle_eof(&mut self) -> Vec<Bytes> {
        let mut out = Vec::new();
        if self.terminated {
            return out;
        }

        if self.has_emitted_message_delta {
            // 流自然结束但未收到 [DONE] 时，确保发送缓存的 message_delta 和 message_stop。
            if let Some((stop_reason, usage_json)) = self.pending_message_delta.take() {
                let event = build_message_delta_event(stop_reason, usage_json);
                log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta (at stream end)");
                out.push(anthropic_sse_event("message_delta", &event));
                if !self.has_sent_message_stop {
                    log::debug!(
                        "[Claude/OpenRouter] >>> Anthropic SSE: message_stop (at stream end)"
                    );
                    out.push(self.message_stop_event());
                }
            }
            self.terminated = true;
            return out;
        }

        // Content still held back by the inline-think splitter is flushed first,
        // so the truncation decision sees every block.
        out.extend(self.flush_inline_think());
        if self.is_text_only_truncation() {
            // The output was cut off: keep the partial text and report it truthfully
            // as max_tokens instead of a successful end_turn.
            log::warn!("[Claude/OpenRouter] Upstream stream ended without finish_reason; finishing as max_tokens");
            out.extend(self.close_open_blocks());
            let event = build_message_delta_event(
                Some("max_tokens".to_string()),
                self.latest_usage.clone(),
            );
            out.push(anthropic_sse_event("message_delta", &event));
            out.push(self.message_stop_event());
        } else {
            log::warn!("[Claude/OpenRouter] Upstream stream ended without finish_reason; reporting stream_truncated");
            out.push(self.error_event(
                "stream_truncated",
                "Upstream Chat Completions stream ended before sending finish_reason",
            ));
        }
        self.terminated = true;
        out
    }

    fn handle_transport_error(&mut self, message: String) -> Bytes {
        self.error_event("stream_error", &message)
    }

    /// The upstream ignored `stream:true` and answered with one Chat
    /// Completions JSON document: replay it as a complete Anthropic message.
    ///
    /// A reportable top-level `error` (or `finish_reason:"error"`) becomes one
    /// error event, exactly as it would in an SSE chunk; an unparseable body
    /// becomes one `api_error`.
    fn handle_json_body(&mut self, body: &str) -> Vec<Bytes> {
        if self.terminated {
            return Vec::new();
        }
        let candidate = json_document_candidate(body).unwrap_or(body);
        let value = match serde_json::from_str::<Value>(candidate) {
            Ok(value) => value,
            Err(error) => {
                log::warn!(
                    "[Claude/OpenRouter] Unparseable JSON body for a streaming request: {error}"
                );
                return vec![self.error_event(
                    "api_error",
                    &format!("Invalid JSON response from Chat Completions upstream: {error}"),
                )];
            }
        };

        if let Some((error_type, message)) = detect_chat_stream_error(None, &value) {
            log::warn!("[Claude/OpenRouter] Upstream JSON error ({error_type}): {message}");
            return vec![self.error_event(&error_type, &message)];
        }

        match openai_to_anthropic(value) {
            Ok(mut message) => {
                log::debug!(
                    "[Claude/OpenRouter] Upstream ignored stream:true; replaying its JSON body as Anthropic SSE"
                );
                // A complete JSON document is a finished response; without a
                // finish_reason it still ends the turn normally.
                if message.get("stop_reason").is_none_or(Value::is_null) {
                    message["stop_reason"] = json!("end_turn");
                }
                self.has_sent_message_stop = true;
                self.terminated = true;
                message_json_to_events(&message)
            }
            Err(error) => vec![self.error_event(
                "api_error",
                &format!("Invalid Chat Completions response: {error}"),
            )],
        }
    }

    /// True when only text was produced: no tool block started or pending and
    /// no thinking block left open.
    fn is_text_only_truncation(&self) -> bool {
        let tool_activity = self.has_started_tool_block
            || self.tool_blocks_by_index.values().any(|state| {
                state.started
                    || !state.pending_args.is_empty()
                    || !state.id.is_empty()
                    || !state.name.is_empty()
            });
        self.has_text_output
            && !tool_activity
            && self.current_non_tool_block_type != Some("thinking")
    }

    fn close_non_tool_block(&mut self) -> Option<Bytes> {
        let index = self.current_non_tool_block_index.take()?;
        Some(anthropic_sse_event(
            "content_block_stop",
            &json!({
                "type": "content_block_stop",
                "index": index
            }),
        ))
    }

    /// Late start for tool blocks that accumulated args before id/name arrived.
    ///
    /// Blocks start in first-seen order and take the next content index; a
    /// missing id gets a unique synthesized one.
    fn start_pending_tool_blocks(&mut self) -> Vec<Bytes> {
        let mut out = Vec::new();
        let mut pending_keys: Vec<(usize, usize)> = self
            .tool_blocks_by_index
            .iter()
            .filter(|(_, state)| {
                !state.started
                    && (!state.pending_args.is_empty()
                        || !state.id.is_empty()
                        || !state.name.is_empty())
            })
            .map(|(key, state)| (state.first_seen, *key))
            .collect();
        pending_keys.sort_unstable();

        let mut late_tool_starts: Vec<(u32, String, String, String)> = Vec::new();
        for (_, key) in pending_keys {
            let Some(state) = self.tool_blocks_by_index.get_mut(&key) else {
                continue;
            };
            let index = self.next_content_index;
            self.next_content_index += 1;
            state.anthropic_index = Some(index);
            state.started = true;
            let id = anthropic_safe_tool_id(&state.id);
            let name = if state.name.is_empty() {
                "unknown_tool".to_string()
            } else {
                state.name.clone()
            };
            let pending = std::mem::take(&mut state.pending_args);
            late_tool_starts.push((index, id, name, pending));
        }
        for (index, id, name, pending) in late_tool_starts {
            out.push(anthropic_sse_event(
                "content_block_start",
                &json!({
                    "type": "content_block_start",
                    "index": index,
                    "content_block": {
                        "type": "tool_use",
                        "id": id,
                        "name": name
                    }
                }),
            ));
            self.open_tool_block_indices.insert(index);
            self.has_started_tool_block = true;
            if !pending.is_empty() {
                out.push(anthropic_sse_event(
                    "content_block_delta",
                    &json!({
                        "type": "content_block_delta",
                        "index": index,
                        "delta": {
                            "type": "input_json_delta",
                            "partial_json": pending
                        }
                    }),
                ));
            }
        }
        out
    }

    fn close_tool_blocks(&mut self) -> Vec<Bytes> {
        let mut tool_indices: Vec<u32> = self.open_tool_block_indices.drain().collect();
        tool_indices.sort_unstable();
        tool_indices
            .into_iter()
            .map(|index| {
                anthropic_sse_event(
                    "content_block_stop",
                    &json!({
                        "type": "content_block_stop",
                        "index": index
                    }),
                )
            })
            .collect()
    }

    /// Close the open non-tool block and all open tool blocks, in index order.
    fn close_open_blocks(&mut self) -> Vec<Bytes> {
        let mut indices: Vec<u32> = self.open_tool_block_indices.drain().collect();
        if let Some(index) = self.current_non_tool_block_index.take() {
            indices.push(index);
        }
        self.current_non_tool_block_type = None;
        indices.sort_unstable();
        indices
            .into_iter()
            .map(|index| {
                anthropic_sse_event(
                    "content_block_stop",
                    &json!({
                        "type": "content_block_stop",
                        "index": index
                    }),
                )
            })
            .collect()
    }

    /// Block bookkeeping when the message finishes: close the non-tool block,
    /// late-start pending tool blocks, then close every open tool block.
    fn close_blocks_for_finish(&mut self) -> Vec<Bytes> {
        let mut out = Vec::new();
        out.extend(self.close_non_tool_block());
        self.current_non_tool_block_type = None;
        out.extend(self.start_pending_tool_blocks());
        out.extend(self.close_tool_blocks());
        out
    }

    fn open_non_tool_block(&mut self, block_type: &'static str) -> Vec<Bytes> {
        let mut out = Vec::new();
        out.extend(self.close_non_tool_block());
        let index = self.next_content_index;
        self.next_content_index += 1;
        let content_block = match block_type {
            "thinking" => json!({"type": "thinking", "thinking": ""}),
            _ => json!({"type": "text", "text": ""}),
        };
        out.push(anthropic_sse_event(
            "content_block_start",
            &json!({
                "type": "content_block_start",
                "index": index,
                "content_block": content_block
            }),
        ));
        self.current_non_tool_block_type = Some(block_type);
        self.current_non_tool_block_index = Some(index);
        out
    }

    fn emit_thinking_delta(&mut self, thinking: &str) -> Vec<Bytes> {
        let mut out = Vec::new();
        if self.current_non_tool_block_type != Some("thinking") {
            out.extend(self.open_non_tool_block("thinking"));
        }
        if let Some(index) = self.current_non_tool_block_index {
            out.push(anthropic_sse_event(
                "content_block_delta",
                &json!({
                    "type": "content_block_delta",
                    "index": index,
                    "delta": {
                        "type": "thinking_delta",
                        "thinking": thinking
                    }
                }),
            ));
        }
        out
    }

    fn emit_text_delta(&mut self, text: &str) -> Vec<Bytes> {
        let mut out = Vec::new();
        if self.current_non_tool_block_type != Some("text") {
            out.extend(self.open_non_tool_block("text"));
        }
        if let Some(index) = self.current_non_tool_block_index {
            out.push(anthropic_sse_event(
                "content_block_delta",
                &json!({
                    "type": "content_block_delta",
                    "index": index,
                    "delta": {
                        "type": "text_delta",
                        "text": text
                    }
                }),
            ));
            self.has_text_output = true;
        }
        out
    }

    fn emit_think_segments(&mut self, segments: Vec<ThinkSegment>) -> Vec<Bytes> {
        let mut out = Vec::new();
        for segment in segments {
            match segment {
                ThinkSegment::Reasoning(thinking) => {
                    out.extend(self.emit_thinking_delta(&thinking))
                }
                ThinkSegment::Text(text) => out.extend(self.emit_text_delta(&text)),
            }
        }
        out
    }

    /// Flush content held back by the inline-think splitter. Called before
    /// tool calls and before the message is finalized.
    fn flush_inline_think(&mut self) -> Vec<Bytes> {
        let segments = self.inline_think.finish();
        self.emit_think_segments(segments)
    }

    fn handle_chunk(&mut self, chunk: &Value) -> Vec<Bytes> {
        let mut out = Vec::new();
        log::debug!("[Claude/OpenRouter] <<< SSE chunk received");

        if self.message_id.is_none() {
            if let Some(id) = chunk
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
            {
                self.message_id = Some(id.to_string());
            }
        }
        if self.current_model.is_none() {
            if let Some(model) = chunk
                .get("model")
                .and_then(Value::as_str)
                .filter(|model| !model.is_empty())
            {
                self.current_model = Some(model.to_string());
            }
        }

        // `"usage": null` is sent on every chunk by some upstreams; only objects count.
        let chunk_usage_json = chunk
            .get("usage")
            .filter(|usage| usage.is_object())
            .map(openai_usage_to_anthropic);
        if let Some(usage_json) = &chunk_usage_json {
            self.latest_usage = Some(usage_json.clone());
            if let Some((_, pending_usage)) = self.pending_message_delta.as_mut() {
                *pending_usage = Some(usage_json.clone());
            }
        }

        let Some(choice) = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
        else {
            return out;
        };
        let empty_delta = json!({});
        let delta = choice
            .get("delta")
            .filter(|delta| delta.is_object())
            .unwrap_or(&empty_delta);

        if !self.has_sent_message_start {
            // Build usage with cache tokens if available from first chunk
            let start_usage = match &chunk_usage_json {
                Some(usage_json) => {
                    let mut start_usage = usage_json.clone();
                    start_usage["output_tokens"] = json!(0);
                    start_usage
                }
                None => default_anthropic_usage_json(),
            };

            out.push(anthropic_sse_event(
                "message_start",
                &json!({
                    "type": "message_start",
                    "message": {
                        "id": self.message_id.clone().unwrap_or_default(),
                        "type": "message",
                        "role": "assistant",
                        "model": self.current_model.clone().unwrap_or_default(),
                        "usage": start_usage
                    }
                }),
            ));
            self.has_sent_message_start = true;
        }

        // 处理 reasoning（thinking）：reasoning_content > reasoning（字符串/对象）> reasoning_details，
        // 空字符串不会开启 thinking block。
        if let Some(reasoning) = extract_reasoning_field_text(delta) {
            // 上游已用独立字段返回 reasoning：不再把正文开头的 <think> 解释为思考内容
            // （与非流式 openai_to_anthropic 的优先级一致）。
            self.inline_think.disable_if_undecided();
            out.extend(self.emit_thinking_delta(&reasoning));
        }

        // 处理文本内容（非字符串 content 忽略，不丢弃整个 chunk）。
        // 开头的内联 <think>…</think>（R1 类模型 / 无 reasoning parser 的 vLLM）
        // 拆为 thinking block，其余作为 text。
        if let Some(content) = delta.get("content").and_then(Value::as_str) {
            if !content.is_empty() {
                let segments = self.inline_think.push(content);
                out.extend(self.emit_think_segments(segments));
            }
        }

        // 处理工具调用
        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            if !tool_calls.is_empty() {
                out.extend(self.flush_inline_think());
                out.extend(self.close_non_tool_block());
                self.current_non_tool_block_type = None;

                for tool_call in tool_calls {
                    out.extend(self.handle_tool_call_delta(tool_call));
                }
            }
        }

        // 处理 finish_reason。
        // 注意：OpenRouter 某些 provider 会发送多个带 finish_reason 的 chunk
        // （第一个 usage 为 null，后续才补全）。此处只做缓存，不立即发送，
        // 等到 [DONE] 或流末尾再统一发出，确保 usage 完整且只发一次。
        if let Some(finish_reason) = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .filter(|reason| !reason.is_empty())
        {
            let mapped_stop_reason = map_stop_reason(Some(finish_reason));
            let usage_json = chunk_usage_json
                .clone()
                .or_else(|| self.latest_usage.clone());

            if self.has_emitted_message_delta {
                // 更新缓存的 message_delta usage（如果有更完整的 usage）
                if let (Some((_, ref mut usage)), Some(uj)) =
                    (&mut self.pending_message_delta, usage_json)
                {
                    *usage = Some(uj);
                }
                return out;
            }
            self.has_emitted_message_delta = true;

            out.extend(self.flush_inline_think());
            out.extend(self.close_blocks_for_finish());

            // 已发出 tool_use 块（含延迟启动）时，finish_reason "stop" 等映射出的
            // end_turn 提升为 tool_use，保持与 Gemini/Responses 转换器一致。
            let stop_reason = mapped_stop_reason.map(|reason| {
                promote_end_turn_for_tool_use(&reason, self.has_started_tool_block).to_string()
            });

            // 缓存 message_delta，等到 [DONE] 时发送（以便收集完整的 usage）
            self.pending_message_delta = Some((stop_reason, usage_json));
        }

        out
    }

    /// Resolve the tool-state key for a tool-call delta.
    ///
    /// Upstream `index` wins. Without it: a known `id` reuses its state, a new
    /// `id` gets a fresh synthetic key above every key seen so far, and a delta
    /// with neither continues the most recently touched call (or key 0). Array
    /// position alone is never used, so upstreams that send one complete call
    /// per chunk keep distinct calls apart.
    fn resolve_tool_key(&self, index: Option<usize>, id: Option<&str>) -> usize {
        if let Some(index) = index {
            return index;
        }
        if let Some(id) = id {
            if let Some((&key, _)) = self
                .tool_blocks_by_index
                .iter()
                .find(|(_, state)| state.id == id)
            {
                return key;
            }
            return self
                .tool_blocks_by_index
                .keys()
                .max()
                .map_or(0, |max| max + 1);
        }
        self.last_tool_key.unwrap_or(0)
    }

    fn handle_tool_call_delta(&mut self, tool_call: &Value) -> Vec<Bytes> {
        let mut out = Vec::new();
        let upstream_index = tool_call
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|index| usize::try_from(index).ok());
        let call_id = tool_call
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let function = tool_call.get("function");
        let call_name = function
            .and_then(|function| function.get("name"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty());
        let args_delta = match function.and_then(|function| function.get("arguments")) {
            Some(Value::String(arguments)) => Some(arguments.clone()),
            Some(arguments @ Value::Object(_)) => Some(arguments.to_string()),
            _ => None,
        };

        let key = self.resolve_tool_key(upstream_index, call_id);
        self.last_tool_key = Some(key);
        let tool_calls_seen = &mut self.tool_calls_seen;
        let state = self.tool_blocks_by_index.entry(key).or_insert_with(|| {
            let first_seen = *tool_calls_seen;
            *tool_calls_seen += 1;
            ToolBlockState {
                anthropic_index: None,
                first_seen,
                id: String::new(),
                name: String::new(),
                started: false,
                pending_args: String::new(),
                consecutive_whitespace: 0,
                aborted: false,
            }
        });

        // 如果此 tool call 已被中止（无限空白 bug），跳过后续处理
        if state.aborted {
            return out;
        }

        if let Some(id) = call_id {
            state.id = id.to_string();
        }
        if let Some(name) = call_name {
            state.name = name.to_string();
        }

        let should_start = !state.started && !state.id.is_empty() && !state.name.is_empty();
        if should_start {
            // The content index is reserved only now, so any block started in
            // the meantime keeps a lower index and indices stay in emission order.
            state.started = true;
            state.anthropic_index = Some(self.next_content_index);
            self.next_content_index += 1;
        }
        let pending_after_start = if should_start && !state.pending_args.is_empty() {
            Some(std::mem::take(&mut state.pending_args))
        } else {
            None
        };
        let immediate_delta = if let Some(args) = args_delta {
            // 无限空白 bug 检测：跟踪连续空白字符
            for ch in args.chars() {
                if ch.is_whitespace() {
                    state.consecutive_whitespace += 1;
                } else {
                    state.consecutive_whitespace = 0;
                }
            }
            if state.consecutive_whitespace >= INFINITE_WHITESPACE_THRESHOLD {
                log::warn!(
                    "[Copilot] 检测到无限空白 bug (tool: {}), 中止此 tool call 流",
                    state.name
                );
                state.aborted = true;
                None
            } else if state.started {
                Some(args)
            } else {
                state.pending_args.push_str(&args);
                None
            }
        } else {
            None
        };
        let Some(anthropic_index) = state.anthropic_index else {
            // Not started yet: arguments were buffered in `pending_args`.
            return out;
        };
        let name = state.name.clone();

        if should_start {
            let id = anthropic_safe_tool_id(&state.id);
            out.push(anthropic_sse_event(
                "content_block_start",
                &json!({
                    "type": "content_block_start",
                    "index": anthropic_index,
                    "content_block": {
                        "type": "tool_use",
                        "id": id,
                        "name": name
                    }
                }),
            ));
            self.open_tool_block_indices.insert(anthropic_index);
            self.has_started_tool_block = true;
        }

        for args in [pending_after_start, immediate_delta].into_iter().flatten() {
            out.push(anthropic_sse_event(
                "content_block_delta",
                &json!({
                    "type": "content_block_delta",
                    "index": anthropic_index,
                    "delta": {
                        "type": "input_json_delta",
                        "partial_json": args
                    }
                }),
            ));
        }

        out
    }
}

/// 创建 Anthropic SSE 流
pub fn create_anthropic_sse_stream<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut buffer = String::new();
        let mut utf8_remainder: Vec<u8> = Vec::new();
        let mut state = ChatToAnthropicState::default();
        let mut body_mode = BodyMode::Undecided;

        // Append an EOF sentinel so a final SSE event without its trailing blank
        // line is still parsed, and so a clean EOF can be finalized. The boolean
        // distinguishes the sentinel from a legitimate empty upstream chunk.
        let stream = stream
            .map(|result| (result, false))
            .chain(futures::stream::once(async {
                (Ok::<Bytes, E>(Bytes::new()), true)
            }));
        tokio::pin!(stream);

        while let Some((chunk, is_eof)) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    crate::proxy::sse::append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);

                    // A relay that ignores `stream:true` answers with one JSON
                    // document. The first significant byte decides once (see
                    // `BodyMode`); a JSON body is buffered intact until EOF,
                    // including pretty-printed blank lines, then replayed.
                    match body_mode.decide(&buffer) {
                        BodyMode::Json => {
                            if is_eof {
                                for event in state.handle_json_body(&buffer) {
                                    yield Ok(event);
                                }
                            }
                            continue;
                        }
                        BodyMode::Undecided if !is_eof => continue,
                        BodyMode::Undecided | BodyMode::Sse => {}
                    }

                    if is_eof && !buffer.trim().is_empty() {
                        buffer.push_str("\n\n");
                    }

                    while let Some(block) = take_sse_block(&mut buffer) {
                        for event in state.handle_sse_block(&block) {
                            yield Ok(event);
                        }
                        if state.terminated {
                            break;
                        }
                    }
                    if state.terminated {
                        break;
                    }

                    if is_eof {
                        // 流自然结束但未收到 [DONE]：若已收到 finish_reason 则补发缓存的
                        // message_delta/message_stop；否则按截断策略收尾（纯文本 → max_tokens，
                        // 其余 → stream_truncated 错误），绝不伪装成成功的 end_turn。
                        for event in state.handle_eof() {
                            yield Ok(event);
                        }
                    }
                }
                Err(e) => {
                    // 上游已显式报错：只保留 error 事件，避免把失败伪装成成功完成。
                    log::error!("Stream error: {e}");
                    yield Ok(state.handle_transport_error(format!("Stream error: {e}")));
                    break;
                }
            }
        }
    }
}

/// 映射停止原因
fn map_stop_reason(finish_reason: Option<&str>) -> Option<String> {
    finish_reason.map(|r| {
        match r {
            "tool_calls" | "function_call" => "tool_use",
            "stop" => "end_turn",
            "length" => "max_tokens",
            "content_filter" => "end_turn",
            other => {
                log::warn!("[Claude/OpenRouter] Unknown finish_reason in streaming: {other}");
                "end_turn"
            }
        }
        .to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::providers::anthropic_sse_contract::assert_anthropic_sse_contract;
    use futures::stream;
    use futures::StreamExt;
    use serde_json::Value;
    use std::collections::{HashMap, HashSet};

    async fn convert_to_raw_sse(input: &str) -> String {
        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;
        chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>()
    }

    fn parse_events(merged: &str) -> Vec<Value> {
        merged
            .split("\n\n")
            .filter_map(|block| {
                let data = block
                    .lines()
                    .find_map(|line| strip_sse_field(line, "data"))?;
                serde_json::from_str::<Value>(data).ok()
            })
            .collect()
    }

    /// Convert `input` and assert the Anthropic SSE protocol contract.
    async fn collect_anthropic_events(input: &str) -> Vec<Value> {
        let merged = convert_to_raw_sse(input).await;
        assert_anthropic_sse_contract(&merged);
        parse_events(&merged)
    }

    /// Like [`collect_anthropic_events`] but without the contract check. Only for
    /// tests that pin a known protocol violation; each use must carry a
    /// `KNOWN VIOLATION: fixed by PROXYXFORM-NN` comment. Currently unused: no
    /// known violation remains on this converter.
    #[allow(dead_code)]
    async fn collect_anthropic_events_unchecked(input: &str) -> Vec<Value> {
        let merged = convert_to_raw_sse(input).await;
        parse_events(&merged)
    }

    fn event_type(event: &Value) -> Option<&str> {
        event.get("type").and_then(|v| v.as_str())
    }

    #[test]
    fn test_map_stop_reason_legacy_and_filtered_values() {
        assert_eq!(
            map_stop_reason(Some("function_call")),
            Some("tool_use".to_string())
        );
        assert_eq!(
            map_stop_reason(Some("content_filter")),
            Some("end_turn".to_string())
        );
    }

    #[tokio::test]
    async fn test_streaming_tool_calls_routed_by_index() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"type\":\"function\",\"function\":{\"name\":\"first_tool\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"second_tool\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"{\\\"b\\\":2}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":1}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":8,\"completion_tokens\":4}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        let mut tool_index_by_call: HashMap<String, u64> = HashMap::new();
        for event in &events {
            if event.get("type").and_then(|v| v.as_str()) == Some("content_block_start")
                && event
                    .pointer("/content_block/type")
                    .and_then(|v| v.as_str())
                    == Some("tool_use")
            {
                if let (Some(call_id), Some(index)) = (
                    event.pointer("/content_block/id").and_then(|v| v.as_str()),
                    event.get("index").and_then(|v| v.as_u64()),
                ) {
                    tool_index_by_call.insert(call_id.to_string(), index);
                }
            }
        }

        assert_eq!(tool_index_by_call.len(), 2);
        assert_ne!(
            tool_index_by_call.get("call_0"),
            tool_index_by_call.get("call_1")
        );

        let deltas: Vec<(u64, String)> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_delta")
                    && event.pointer("/delta/type").and_then(|v| v.as_str())
                        == Some("input_json_delta")
            })
            .filter_map(|event| {
                let index = event.get("index").and_then(|v| v.as_u64())?;
                let partial_json = event
                    .pointer("/delta/partial_json")
                    .and_then(|v| v.as_str())?
                    .to_string();
                Some((index, partial_json))
            })
            .collect();

        assert_eq!(deltas.len(), 2);
        let second_idx = deltas
            .iter()
            .find_map(|(index, payload)| (payload == "{\"b\":2}").then_some(*index))
            .unwrap();
        let first_idx = deltas
            .iter()
            .find_map(|(index, payload)| (payload == "{\"a\":1}").then_some(*index))
            .unwrap();

        assert_eq!(second_idx, *tool_index_by_call.get("call_1").unwrap());
        assert_eq!(first_idx, *tool_index_by_call.get("call_0").unwrap());

        assert!(events.iter().any(|event| {
            event.get("type").and_then(|v| v.as_str()) == Some("message_delta")
                && event.pointer("/delta/stop_reason").and_then(|v| v.as_str()) == Some("tool_use")
        }));
    }

    #[tokio::test]
    async fn test_streaming_delays_tool_start_until_id_and_name_ready() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"type\":\"function\",\"function\":{\"name\":\"first_tool\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"1}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":6,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        let starts: Vec<&Value> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_start")
                    && event
                        .pointer("/content_block/type")
                        .and_then(|v| v.as_str())
                        == Some("tool_use")
            })
            .collect();
        assert_eq!(starts.len(), 1);
        assert_eq!(
            starts[0]
                .pointer("/content_block/id")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            "call_0"
        );
        assert_eq!(
            starts[0]
                .pointer("/content_block/name")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            "first_tool"
        );

        let deltas: Vec<&str> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_delta")
                    && event.pointer("/delta/type").and_then(|v| v.as_str())
                        == Some("input_json_delta")
            })
            .filter_map(|event| {
                event
                    .pointer("/delta/partial_json")
                    .and_then(|v| v.as_str())
            })
            .collect();
        assert!(deltas.contains(&"{\"a\":"));
        assert!(deltas.contains(&"1}"));
    }

    #[tokio::test]
    async fn test_streaming_chinese_split_across_chunks_no_replacement_chars() {
        // "你好" split across two TCP chunks inside a streaming text delta.
        // Before the fix, from_utf8_lossy would produce U+FFFD for each half.
        let full = concat!(
            "data: {\"id\":\"chatcmpl_3\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_3\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        );
        let bytes = full.as_bytes();

        // Find "你" in the byte stream and split inside it
        let ni_start = bytes.windows(3).position(|w| w == "你".as_bytes()).unwrap();
        let split_point = ni_start + 1; // split after first byte of "你"

        let chunk1 = Bytes::from(bytes[..split_point].to_vec());
        let chunk2 = Bytes::from(bytes[split_point..].to_vec());

        let upstream = stream::iter(vec![
            Ok::<_, std::io::Error>(chunk1),
            Ok::<_, std::io::Error>(chunk2),
        ]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert_anthropic_sse_contract(&merged);
        // Must contain the original Chinese characters, not replacement chars
        assert!(
            merged.contains("你好"),
            "expected '你好' in output, got replacement chars (U+FFFD)"
        );
        assert!(
            !merged.contains('\u{FFFD}'),
            "output must not contain U+FFFD replacement characters"
        );
    }

    #[tokio::test]
    async fn test_duplicate_finish_reason_emits_only_one_message_delta() {
        // Simulates OpenRouter behavior where two chunks carry finish_reason:
        // first with null usage, second with populated usage.
        let input = concat!(
            "data: {\"id\":\"chatcmpl_dup\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"id\":\"chatcmpl_dup\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        let message_deltas: Vec<&Value> = events
            .iter()
            .filter(|e| e.get("type").and_then(|v| v.as_str()) == Some("message_delta"))
            .collect();

        assert_eq!(
            message_deltas.len(),
            1,
            "duplicate finish_reason chunks must produce exactly one message_delta, got {}: {:?}",
            message_deltas.len(),
            message_deltas
        );

        assert_eq!(message_deltas[0]["usage"]["input_tokens"], 10);
        assert_eq!(message_deltas[0]["usage"]["output_tokens"], 5);

        let message_stops = events
            .iter()
            .filter(|e| e.get("type").and_then(|v| v.as_str()) == Some("message_stop"))
            .count();
        assert_eq!(message_stops, 1, "message_stop must only be emitted once");
    }

    #[tokio::test]
    async fn test_usage_only_chunk_after_finish_reason_updates_message_delta_usage() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_split\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"tool-0924\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\\\"pwd\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_split\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":13312,\"completion_tokens\":79,\"prompt_tokens_details\":{\"cached_tokens\":100}}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let message_deltas: Vec<&Value> = events
            .iter()
            .filter(|event| event_type(event) == Some("message_delta"))
            .collect();
        let message_stops = events
            .iter()
            .filter(|event| event_type(event) == Some("message_stop"))
            .count();

        assert_eq!(message_deltas.len(), 1);
        assert_eq!(message_stops, 1);

        let message_delta = message_deltas[0];
        assert_eq!(
            message_delta
                .pointer("/delta/stop_reason")
                .and_then(|v| v.as_str()),
            Some("tool_use")
        );
        assert_eq!(
            message_delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(13212)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/output_tokens")
                .and_then(|v| v.as_u64()),
            Some(79)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_read_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(100)
        );
    }

    #[tokio::test]
    async fn test_usage_chunk_subtracts_cache_read_and_creation_from_input() {
        // prompt_tokens(1000) 含 cache_read(600) 与 cache_creation(300)；转 Anthropic 后
        // input 应为 fresh，守恒：input(100) + cache_read(600) + cache_creation(300) == prompt(1000)。
        let input = concat!(
            "data: {\"id\":\"chatcmpl_cc\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"tool-1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\\\"pwd\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_cc\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1000,\"completion_tokens\":50,\"prompt_tokens_details\":{\"cached_tokens\":600,\"cache_write_tokens\":300}}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let message_delta = events
            .iter()
            .find(|event| event_type(event) == Some("message_delta"))
            .expect("should emit message_delta with usage");

        // fresh input = 1000 - 600 - 300 = 100
        assert_eq!(
            message_delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(100)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_read_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(600)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_creation_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(300)
        );
    }

    #[tokio::test]
    async fn test_usage_chunk_clamps_input_to_zero_when_cache_exceeds_prompt() {
        // prompt(100) < cache_read(80)+cache_creation(50)=130：saturating 钳到 0，防下溢。
        // 钉桩：阻止未来把 saturating_sub 误改成普通减法(debug panic / release wrap)。
        let input = concat!(
            "data: {\"id\":\"chatcmpl_uf\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"tool-1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\\\"pwd\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_uf\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":50,\"prompt_tokens_details\":{\"cached_tokens\":80},\"cache_creation_input_tokens\":50}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let message_delta = events
            .iter()
            .find(|event| event_type(event) == Some("message_delta"))
            .expect("should emit message_delta with usage");

        assert_eq!(
            message_delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(0)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_read_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(80)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_creation_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(50)
        );
    }

    #[tokio::test]
    async fn test_message_delta_includes_zero_usage_when_stream_has_no_usage() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_no_usage\",\"model\":\"gpt-5.5\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"type\":\"function\",\"function\":{\"name\":\"get_time\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_no_usage\",\"model\":\"gpt-5.5\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let message_deltas: Vec<&Value> = events
            .iter()
            .filter(|event| event_type(event) == Some("message_delta"))
            .collect();

        assert_eq!(message_deltas.len(), 1);
        let message_delta = message_deltas[0];
        assert_eq!(
            message_delta
                .pointer("/delta/stop_reason")
                .and_then(|v| v.as_str()),
            Some("tool_use")
        );
        assert_eq!(
            message_delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(0)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/output_tokens")
                .and_then(|v| v.as_u64()),
            Some(0)
        );
    }

    #[tokio::test]
    async fn test_streaming_finalizes_after_finish_when_done_is_missing() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_no_done\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_no_done\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert!(events.iter().any(|event| {
            event_type(event) == Some("message_delta")
                && event.pointer("/delta/stop_reason").and_then(|v| v.as_str()) == Some("end_turn")
        }));
        assert_eq!(
            events.last().and_then(|event| event_type(event)),
            Some("message_stop")
        );
    }

    fn events_of_type<'a>(events: &'a [Value], kind: &str) -> Vec<&'a Value> {
        events
            .iter()
            .filter(|event| event_type(event) == Some(kind))
            .collect()
    }

    fn assert_single_terminal_error(events: &[Value], expected_type: &str) {
        let errors = events_of_type(events, "error");
        assert_eq!(errors.len(), 1, "expected exactly one error: {events:?}");
        assert_eq!(
            errors[0].pointer("/error/type").and_then(|v| v.as_str()),
            Some(expected_type)
        );
        assert_eq!(events.last().and_then(event_type), Some("error"));
        assert!(events_of_type(events, "message_delta").is_empty());
        assert!(events_of_type(events, "message_stop").is_empty());
    }

    #[tokio::test]
    async fn openrouter_midstream_error_emits_anthropic_error() {
        let input = concat!(
            "data: {\"id\":\"gen-1\",\"model\":\"moonshotai/kimi-k2\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "data: {\"id\":\"gen-1\",\"object\":\"chat.completion.chunk\",\"model\":\"moonshotai/kimi-k2\",\"error\":{\"code\":\"server_error\",\"message\":\"Provider disconnected\"},\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\"},\"finish_reason\":\"error\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "server_error");
        let error = events_of_type(&events, "error")[0];
        assert_eq!(
            error.pointer("/error/message").and_then(|v| v.as_str()),
            Some("Provider disconnected")
        );
        assert_eq!(event_type(&events[0]), Some("message_start"));
    }

    #[tokio::test]
    async fn placeholder_error_fields_do_not_end_the_stream() {
        // Some OpenAI-compatible gateways attach a placeholder `error` to every
        // chunk; the non-stream SSE aggregator tolerates the same shapes.
        for placeholder in ["{}", "false", "\"\"", "{\"message\":\"\"}"] {
            let input = format!(
                "data: {{\"id\":\"c1\",\"model\":\"m\",\"error\":{placeholder},\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"hi\"}}}}]}}\n\n\
data: {{\"id\":\"c1\",\"model\":\"m\",\"error\":{placeholder},\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\n\
data: [DONE]\n\n"
            );
            let events = collect_anthropic_events(&input).await;
            let types: Vec<_> = events.iter().filter_map(event_type).collect();
            assert!(
                !types.contains(&"error"),
                "placeholder error={placeholder} ended the stream: {events:?}"
            );
            assert_eq!(types.first(), Some(&"message_start"), "{placeholder}");
            assert!(
                events.iter().any(|event| {
                    event.pointer("/delta/text").and_then(|v| v.as_str()) == Some("hi")
                }),
                "text lost for placeholder error={placeholder}: {events:?}"
            );
            let deltas = events_of_type(&events, "message_delta");
            assert_eq!(deltas.len(), 1, "{placeholder}");
            assert_eq!(
                deltas[0]
                    .pointer("/delta/stop_reason")
                    .and_then(|v| v.as_str()),
                Some("end_turn")
            );
            assert_eq!(types.last(), Some(&"message_stop"), "{placeholder}");
        }

        for placeholder in [
            json!(null),
            json!(false),
            json!(""),
            json!("   "),
            json!({}),
            json!({"message": ""}),
            json!({"message": "", "code": null, "type": ""}),
            json!({"code": 0}),
            json!([]),
        ] {
            assert!(
                detect_chat_stream_error(
                    None,
                    &json!({"error": placeholder, "choices": [{"delta": {"content": "x"}}]})
                )
                .is_none(),
                "placeholder {placeholder} must not be treated as an error"
            );
        }
    }

    #[tokio::test]
    async fn code_only_error_object_still_ends_the_stream() {
        let input = concat!(
            "data: {\"id\":\"gen-5\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"gen-5\",\"model\":\"x\",\"error\":{\"code\":429},\"choices\":[{\"index\":0,\"delta\":{}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "rate_limit_error");
        assert_eq!(
            events_of_type(&events, "error")[0]
                .pointer("/error/message")
                .and_then(|v| v.as_str()),
            Some("{\"code\":429}")
        );

        // A placeholder error does not mask finish_reason "error".
        let input = concat!(
            "data: {\"id\":\"gen-6\",\"model\":\"x\",\"error\":{},\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"gen-6\",\"model\":\"x\",\"error\":{},\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"error\"}]}\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "api_error");
        assert_eq!(
            events_of_type(&events, "error")[0]
                .pointer("/error/message")
                .and_then(|v| v.as_str()),
            Some("Upstream stream finished with finish_reason \"error\"")
        );

        // An `event: error` block stays fatal even with a placeholder payload.
        let events = collect_anthropic_events("event: error\ndata: {\"error\":{}}\n\n").await;
        assert_single_terminal_error(&events, "api_error");
    }

    #[tokio::test]
    async fn numeric_error_code_maps_to_anthropic_error_type() {
        let input = concat!(
            "data: {\"id\":\"gen-2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"gen-2\",\"model\":\"x\",\"error\":{\"code\":429,\"message\":\"Rate limit exceeded\"},\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"error\"}]}\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "rate_limit_error");

        for (code, expected) in [
            (429, "rate_limit_error"),
            (401, "authentication_error"),
            (403, "permission_error"),
            (400, "invalid_request_error"),
            (422, "invalid_request_error"),
            (503, "overloaded_error"),
            (529, "overloaded_error"),
            (500, "api_error"),
        ] {
            let (error_type, message) =
                detect_chat_stream_error(None, &json!({"error": {"code": code, "message": "m"}}))
                    .expect("error detected");
            assert_eq!(error_type, expected, "code {code}");
            assert_eq!(message, "m");
        }

        // A string error.type wins over the code; a string code is used as-is.
        let (error_type, _) = detect_chat_stream_error(
            None,
            &json!({"error": {"type": "overloaded_error", "code": 500, "message": "m"}}),
        )
        .unwrap();
        assert_eq!(error_type, "overloaded_error");
        let (error_type, message) =
            detect_chat_stream_error(None, &json!({"error": {"code": "server_error"}})).unwrap();
        assert_eq!(error_type, "server_error");
        assert_eq!(message, "{\"code\":\"server_error\"}");

        // Message fallbacks: detail, then a string error.
        let (_, message) =
            detect_chat_stream_error(None, &json!({"error": {"detail": "details here"}})).unwrap();
        assert_eq!(message, "details here");
        let (error_type, message) =
            detect_chat_stream_error(None, &json!({"error": "plain failure"})).unwrap();
        assert_eq!(error_type, "api_error");
        assert_eq!(message, "plain failure");

        // Ordinary chunks (including an explicit null error) are not errors.
        assert!(detect_chat_stream_error(
            None,
            &json!({"error": null, "choices": [{"delta": {}, "finish_reason": "stop"}]})
        )
        .is_none());
    }

    #[tokio::test]
    async fn event_error_block_emits_anthropic_error() {
        let input = concat!(
            "data: {\"id\":\"gen-3\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "event: error\ndata: {\"message\":\"upstream overloaded\",\"type\":\"overloaded_error\"}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "overloaded_error");
        assert_eq!(
            events_of_type(&events, "error")[0]
                .pointer("/error/message")
                .and_then(|v| v.as_str()),
            Some("upstream overloaded")
        );

        // A non-JSON payload on an `event: error` block is still an error.
        let events = collect_anthropic_events("event: error\ndata: gateway timeout\n\n").await;
        assert_single_terminal_error(&events, "api_error");
        assert_eq!(
            events[0].pointer("/error/message").and_then(|v| v.as_str()),
            Some("gateway timeout")
        );
    }

    #[tokio::test]
    async fn events_after_error_are_ignored() {
        let input = concat!(
            "data: {\"id\":\"gen-4\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"before\"}}]}\n\n",
            "data: {\"error\":{\"message\":\"boom\",\"type\":\"api_error\"}}\n\n",
            "data: {\"id\":\"gen-4\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"after\"}}]}\n\n",
            "data: {\"id\":\"gen-4\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let raw = convert_to_raw_sse(input).await;
        assert_anthropic_sse_contract(&raw);
        assert!(!raw.contains("after"));
        let events = parse_events(&raw);
        assert_single_terminal_error(&events, "api_error");
    }

    #[tokio::test]
    async fn done_without_finish_reason_closes_blocks_and_emits_message_delta() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Running\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\\\"ls\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"more\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;

        assert_eq!(event_type(&events[0]), Some("message_start"));
        let starts = events_of_type(&events, "content_block_start").len();
        let stops = events_of_type(&events, "content_block_stop").len();
        assert_eq!(starts, 3);
        assert_eq!(stops, starts, "every open block must be closed");
        let deltas = events_of_type(&events, "message_delta");
        assert_eq!(deltas.len(), 1);
        assert_eq!(
            deltas[0]
                .pointer("/delta/stop_reason")
                .and_then(|v| v.as_str()),
            Some("tool_use")
        );
        assert_eq!(events.last().and_then(event_type), Some("message_stop"));

        // Text-only [DONE] without finish_reason ends as end_turn.
        let input = concat!(
            "data: {\"id\":\"c2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello\"}}],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":1}}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let delta = events_of_type(&events, "message_delta")[0];
        assert_eq!(
            delta.pointer("/delta/stop_reason").and_then(|v| v.as_str()),
            Some("end_turn")
        );
        assert_eq!(
            delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(7)
        );
    }

    #[tokio::test]
    async fn done_with_pending_tool_without_finish_reason_finalizes_as_tool_use() {
        // Arguments arrive before id/name, and the stream ends with [DONE] only.
        let input = concat!(
            "data: {\"id\":\"c3\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":1}\"}}]}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;

        let tool_start = events_of_type(&events, "content_block_start")
            .into_iter()
            .find(|event| {
                event
                    .pointer("/content_block/type")
                    .and_then(|v| v.as_str())
                    == Some("tool_use")
            })
            .expect("pending tool block is late-started");
        assert_eq!(
            tool_start
                .pointer("/content_block/name")
                .and_then(|v| v.as_str()),
            Some("unknown_tool")
        );
        assert!(events.iter().any(|event| {
            event
                .pointer("/delta/partial_json")
                .and_then(|v| v.as_str())
                == Some("{\"a\":1}")
        }));
        let delta = events_of_type(&events, "message_delta")[0];
        assert_eq!(
            delta.pointer("/delta/stop_reason").and_then(|v| v.as_str()),
            Some("tool_use")
        );
        assert_eq!(events.last().and_then(event_type), Some("message_stop"));
    }

    #[tokio::test]
    async fn done_without_any_choice_emits_error() {
        let input = concat!(
            "data: {\"id\":\"c4\",\"model\":\"x\",\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":0}}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "api_error");
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].pointer("/error/message").and_then(|v| v.as_str()),
            Some("upstream stream completed without any choices")
        );
    }

    #[tokio::test]
    async fn events_after_done_are_ignored() {
        let input = concat!(
            "data: {\"id\":\"c5\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello\"}}]}\n\n",
            "data: {\"id\":\"c5\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
            "data: {\"id\":\"c5\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"late\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let raw = convert_to_raw_sse(input).await;
        assert_anthropic_sse_contract(&raw);
        assert!(!raw.contains("late"));
        let events = parse_events(&raw);
        assert_eq!(events_of_type(&events, "message_stop").len(), 1);
        assert_eq!(events.last().and_then(event_type), Some("message_stop"));

        // Same without a finish_reason: [DONE] finalizes and later input is dropped.
        let input = concat!(
            "data: {\"id\":\"c6\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello\"}}]}\n\n",
            "data: [DONE]\n\n",
            "data: {\"id\":\"c6\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"late\"}}]}\n\n"
        );
        let raw = convert_to_raw_sse(input).await;
        assert_anthropic_sse_contract(&raw);
        assert!(!raw.contains("late"));
    }

    #[tokio::test]
    async fn truncated_text_stream_finishes_as_max_tokens() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_truncated\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"reasoning_content\":\"think\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_truncated\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n"
        );

        let events = collect_anthropic_events(input).await;

        let deltas = events_of_type(&events, "message_delta");
        assert_eq!(deltas.len(), 1);
        assert_eq!(
            deltas[0]
                .pointer("/delta/stop_reason")
                .and_then(|v| v.as_str()),
            Some("max_tokens")
        );
        assert!(!events.iter().any(|event| {
            event.pointer("/delta/stop_reason").and_then(|v| v.as_str()) == Some("end_turn")
        }));
        assert_eq!(events.last().and_then(event_type), Some("message_stop"));
        assert!(events_of_type(&events, "error").is_empty());
    }

    #[tokio::test]
    async fn truncated_tool_stream_emits_stream_truncated_error() {
        let input = concat!(
            "data: {\"id\":\"c7\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Let me run it\"}}]}\n\n",
            "data: {\"id\":\"c7\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\"}}]}}]}\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "stream_truncated");

        // A tool call that never got its id/name (pending args only) is truncated too.
        let input = "data: {\"id\":\"c8\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\",\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":\"}}]}}]}\n\n";
        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "stream_truncated");
    }

    #[tokio::test]
    async fn truncated_thinking_only_stream_emits_stream_truncated_error() {
        let input = "data: {\"id\":\"c9\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"Let me think\"}}]}\n\n";
        let events = collect_anthropic_events(input).await;
        assert_single_terminal_error(&events, "stream_truncated");

        // Nothing produced at all.
        let events = collect_anthropic_events(
            "data: {\"id\":\"c10\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\"}}]}\n\n",
        )
        .await;
        assert_single_terminal_error(&events, "stream_truncated");
        let events = collect_anthropic_events("").await;
        assert_single_terminal_error(&events, "stream_truncated");
    }

    #[tokio::test]
    async fn final_event_without_trailing_blank_line_is_processed() {
        let input = concat!(
            "data: {\"id\":\"c11\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello\"}}]}\n\n",
            "data: {\"id\":\"c11\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":1}}"
        );
        let events = collect_anthropic_events(input).await;
        let deltas = events_of_type(&events, "message_delta");
        assert_eq!(deltas.len(), 1);
        assert_eq!(
            deltas[0]
                .pointer("/delta/stop_reason")
                .and_then(|v| v.as_str()),
            Some("end_turn")
        );
        assert_eq!(
            deltas[0]
                .pointer("/usage/output_tokens")
                .and_then(|v| v.as_u64()),
            Some(1)
        );
        assert_eq!(events.last().and_then(event_type), Some("message_stop"));

        // Also with a lone trailing newline and a final [DONE] without blank line.
        let input = concat!(
            "data: {\"id\":\"c12\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(events_of_type(&events, "message_stop").len(), 1);
    }

    fn thinking_deltas(events: &[Value]) -> Vec<&str> {
        events
            .iter()
            .filter(|event| {
                event.pointer("/delta/type").and_then(|v| v.as_str()) == Some("thinking_delta")
            })
            .filter_map(|event| event.pointer("/delta/thinking").and_then(|v| v.as_str()))
            .collect()
    }

    fn block_start_types(events: &[Value]) -> Vec<&str> {
        events_of_type(events, "content_block_start")
            .into_iter()
            .filter_map(|event| {
                event
                    .pointer("/content_block/type")
                    .and_then(|v| v.as_str())
            })
            .collect()
    }

    #[tokio::test]
    async fn finish_chunk_without_delta_is_not_dropped() {
        let input = concat!(
            "data: {\"id\":\"c20\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"cut\"}}]}\n\n",
            "data: {\"id\":\"c20\",\"model\":\"x\",\"choices\":[{\"index\":0,\"finish_reason\":\"length\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":9}}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let delta = events_of_type(&events, "message_delta")[0];
        assert_eq!(
            delta.pointer("/delta/stop_reason").and_then(|v| v.as_str()),
            Some("max_tokens")
        );
        assert_eq!(
            delta
                .pointer("/usage/output_tokens")
                .and_then(|v| v.as_u64()),
            Some(9)
        );
    }

    #[tokio::test]
    async fn tool_call_without_index_continues_current_call() {
        let input = concat!(
            "data: {\"id\":\"c21\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"id\":\"c21\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"function\":{\"arguments\":\"{\\\"command\\\":\"}}]}}]}\n\n",
            "data: {\"id\":\"c21\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"function\":{\"arguments\":\"\\\"ls\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"c21\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(block_start_types(&events), vec!["tool_use"]);
        let args: String = events
            .iter()
            .filter_map(|event| {
                event
                    .pointer("/delta/partial_json")
                    .and_then(|v| v.as_str())
            })
            .collect();
        assert_eq!(args, "{\"command\":\"ls\"}");
    }

    #[tokio::test]
    async fn tool_calls_without_index_in_separate_chunks_stay_distinct() {
        let input = concat!(
            "data: {\"id\":\"c22\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"Read\",\"arguments\":\"{\\\"file_path\\\":\\\"a.txt\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"c22\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"id\":\"call_b\",\"type\":\"function\",\"function\":{\"name\":\"Read\",\"arguments\":\"{\\\"file_path\\\":\\\"b.txt\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"c22\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let tool_ids: Vec<&str> = events_of_type(&events, "content_block_start")
            .into_iter()
            .filter_map(|event| event.pointer("/content_block/id").and_then(|v| v.as_str()))
            .collect();
        assert_eq!(tool_ids, vec!["call_a", "call_b"]);
        let args: Vec<(u64, &str)> = events
            .iter()
            .filter_map(|event| {
                Some((
                    event.get("index")?.as_u64()?,
                    event.pointer("/delta/partial_json")?.as_str()?,
                ))
            })
            .collect();
        assert_eq!(
            args,
            vec![
                (0, "{\"file_path\":\"a.txt\"}"),
                (1, "{\"file_path\":\"b.txt\"}")
            ]
        );
    }

    #[tokio::test]
    async fn null_usage_and_id_fields_do_not_drop_chunk() {
        let input = concat!(
            "data: {\"id\":null,\"model\":null,\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\",\"tool_calls\":null}}],\"usage\":null}\n\n",
            "data: {\"id\":\"c23\",\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":null},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":null,\"completion_tokens\":5,\"prompt_tokens_details\":{\"cached_tokens\":null}}}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert!(events
            .iter()
            .any(|event| { event.pointer("/delta/text").and_then(|v| v.as_str()) == Some("hi") }));
        let delta = events_of_type(&events, "message_delta")[0];
        assert_eq!(
            delta.pointer("/delta/stop_reason").and_then(|v| v.as_str()),
            Some("end_turn")
        );
        assert_eq!(
            delta["usage"],
            json!({"input_tokens": 0, "output_tokens": 5})
        );
        // The first chunk had null id/model; later chunks fill them in.
        assert_eq!(
            events[0].pointer("/message/model").and_then(|v| v.as_str()),
            Some("")
        );
    }

    #[tokio::test]
    async fn delta_with_reasoning_and_reasoning_content_emits_thinking_once() {
        let input = concat!(
            "data: {\"id\":\"c24\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"Plan\",\"reasoning\":\"Plan\"}}]}\n\n",
            "data: {\"id\":\"c24\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\" more\",\"reasoning\":\"ignored\"}}]}\n\n",
            "data: {\"id\":\"c24\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Done\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(thinking_deltas(&events), vec!["Plan", " more"]);
        assert_eq!(block_start_types(&events), vec!["thinking", "text"]);
    }

    #[tokio::test]
    async fn reasoning_details_delta_emits_thinking() {
        let input = concat!(
            "data: {\"id\":\"c25\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"Step\"}]}}]}\n\n",
            "data: {\"id\":\"c25\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Answer\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(thinking_deltas(&events), vec!["Step"]);
        assert_eq!(block_start_types(&events), vec!["thinking", "text"]);
    }

    #[tokio::test]
    async fn empty_reasoning_string_does_not_open_thinking_block() {
        let input = concat!(
            "data: {\"id\":\"c26\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"\",\"content\":\"\"}}]}\n\n",
            "data: {\"id\":\"c26\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"\",\"content\":\"hello\"}}]}\n\n",
            "data: {\"id\":\"c26\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(block_start_types(&events), vec!["text"]);
        assert!(thinking_deltas(&events).is_empty());
    }

    #[tokio::test]
    async fn usage_with_input_tokens_details_cache_write_is_mapped_in_streaming() {
        let input = concat!(
            "data: {\"id\":\"c27\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":0,\"input_tokens_details\":{\"cache_write_tokens\":40}}}\n\n",
            "data: {\"id\":\"c27\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":3,\"input_tokens_details\":{\"cache_write_tokens\":40}}}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let start_usage = &events[0]["message"]["usage"];
        assert_eq!(
            start_usage,
            &json!({"input_tokens": 60, "output_tokens": 0, "cache_creation_input_tokens": 40})
        );
        let delta = events_of_type(&events, "message_delta")[0];
        assert_eq!(
            delta["usage"],
            json!({"input_tokens": 60, "output_tokens": 3, "cache_creation_input_tokens": 40})
        );
    }

    #[tokio::test]
    async fn scenario_openai_parallel_tool_calls_with_interleaved_args() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_par\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":null,\"tool_calls\":[{\"index\":0,\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_par\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"city\\\":\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_par\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_b\",\"type\":\"function\",\"function\":{\"name\":\"get_time\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_par\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"{\\\"tz\\\":\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_par\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"Tokyo\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_par\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"\\\"JST\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_par\",\"model\":\"gpt-4.1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"id\":\"chatcmpl_par\",\"model\":\"gpt-4.1\",\"choices\":[],\"usage\":{\"prompt_tokens\":30,\"completion_tokens\":12}}\n\n",
            "data: [DONE]\n\n"
        );

        // Contract-only scenario: the helper asserts the protocol shape.
        let events = collect_anthropic_events(input).await;
        let tool_starts = events
            .iter()
            .filter(|event| {
                event_type(event) == Some("content_block_start")
                    && event
                        .pointer("/content_block/type")
                        .and_then(|v| v.as_str())
                        == Some("tool_use")
            })
            .count();
        assert_eq!(tool_starts, 2);
    }

    #[tokio::test]
    async fn scenario_deepseek_reasoning_then_text_then_tool() {
        let input = concat!(
            "data: {\"id\":\"ds_1\",\"model\":\"deepseek-reasoner\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":null,\"reasoning_content\":\"Let me \"}}]}\n\n",
            "data: {\"id\":\"ds_1\",\"model\":\"deepseek-reasoner\",\"choices\":[{\"index\":0,\"delta\":{\"content\":null,\"reasoning_content\":\"think.\"}}]}\n\n",
            "data: {\"id\":\"ds_1\",\"model\":\"deepseek-reasoner\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"I will list \"}}]}\n\n",
            "data: {\"id\":\"ds_1\",\"model\":\"deepseek-reasoner\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"the files.\"}}]}\n\n",
            "data: {\"id\":\"ds_1\",\"model\":\"deepseek-reasoner\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_ls\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"id\":\"ds_1\",\"model\":\"deepseek-reasoner\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"command\\\":\\\"ls\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"ds_1\",\"model\":\"deepseek-reasoner\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\"},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":40,\"completion_tokens\":20,\"prompt_cache_hit_tokens\":0}}\n\n",
            "data: [DONE]\n\n"
        );

        // Contract-only scenario: the helper asserts the protocol shape.
        let events = collect_anthropic_events(input).await;
        let block_types: Vec<&str> = events
            .iter()
            .filter(|event| event_type(event) == Some("content_block_start"))
            .filter_map(|event| {
                event
                    .pointer("/content_block/type")
                    .and_then(|v| v.as_str())
            })
            .collect();
        assert_eq!(block_types, vec!["thinking", "text", "tool_use"]);
    }

    fn tool_use_starts(events: &[Value]) -> Vec<&Value> {
        events_of_type(events, "content_block_start")
            .into_iter()
            .filter(|event| {
                event
                    .pointer("/content_block/type")
                    .and_then(|v| v.as_str())
                    == Some("tool_use")
            })
            .collect()
    }

    fn tool_use_ids(events: &[Value]) -> Vec<String> {
        tool_use_starts(events)
            .into_iter()
            .filter_map(|event| event.pointer("/content_block/id").and_then(|v| v.as_str()))
            .map(ToString::to_string)
            .collect()
    }

    fn stop_reason_of(events: &[Value]) -> Option<&str> {
        events_of_type(events, "message_delta")
            .first()
            .and_then(|event| event.pointer("/delta/stop_reason"))
            .and_then(|v| v.as_str())
    }

    fn is_anthropic_tool_id(id: &str) -> bool {
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    }

    #[tokio::test]
    async fn stop_finish_with_tool_calls_maps_to_tool_use() {
        let input = concat!(
            "data: {\"id\":\"s1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Running\"}}]}\n\n",
            "data: {\"id\":\"s1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\\\"ls\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"s1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(stop_reason_of(&events), Some("tool_use"));

        // Late-started tool (no id until finish) also promotes end_turn.
        let input = concat!(
            "data: {\"id\":\"s2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"Bash\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"s2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(tool_use_starts(&events).len(), 1);
        assert_eq!(stop_reason_of(&events), Some("tool_use"));

        // max_tokens is kept even when tool calls were emitted.
        let input = concat!(
            "data: {\"id\":\"s3\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"s3\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(stop_reason_of(&events), Some("max_tokens"));

        // Text-only stop stays end_turn.
        let input = concat!(
            "data: {\"id\":\"s4\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(stop_reason_of(&events), Some("end_turn"));
    }

    #[tokio::test]
    async fn missing_tool_id_gets_unique_synthesized_id_across_streams() {
        // Two tool calls without ids in one stream; started late at finish.
        let input = concat!(
            "data: {\"id\":\"m1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"Read\",\"arguments\":\"{}\"}},{\"index\":1,\"function\":{\"name\":\"Read\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"m1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let first = tool_use_ids(&collect_anthropic_events(input).await);
        let second = tool_use_ids(&collect_anthropic_events(input).await);
        assert_eq!(first.len(), 2);
        assert_eq!(second.len(), 2);

        let all: Vec<&String> = first.iter().chain(second.iter()).collect();
        for id in &all {
            assert!(id.starts_with("toolu_ccs_"), "synthesized id: {id}");
            assert!(is_anthropic_tool_id(id), "invalid charset: {id}");
            assert!(!id.starts_with("tool_call_"));
        }
        let unique: HashSet<&String> = all.iter().copied().collect();
        assert_eq!(
            unique.len(),
            4,
            "ids must be unique within and across streams"
        );
    }

    #[tokio::test]
    async fn invalid_tool_id_is_encoded_in_stream() {
        let input = concat!(
            "data: {\"id\":\"k1\",\"model\":\"kimi-k2\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"functions.Bash:0\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"id\":\"k1\",\"model\":\"kimi-k2\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"command\\\":\\\"ls\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"k1\",\"model\":\"kimi-k2\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_ok-1\",\"type\":\"function\",\"function\":{\"name\":\"Read\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"k1\",\"model\":\"kimi-k2\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let ids = tool_use_ids(&events);
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().all(|id| is_anthropic_tool_id(id)), "{ids:?}");
        assert!(ids[0].starts_with("ccsx_"));
        assert_eq!(
            crate::proxy::providers::transform::upstream_tool_id(&ids[0]),
            "functions.Bash:0"
        );
        // A valid id is passed through byte-identical.
        assert_eq!(ids[1], "call_ok-1");
        // Continuation deltas still route to the encoded block.
        let args: String = events
            .iter()
            .filter(|event| event.get("index").and_then(|v| v.as_u64()) == Some(0))
            .filter_map(|event| {
                event
                    .pointer("/delta/partial_json")
                    .and_then(|v| v.as_str())
            })
            .collect();
        assert_eq!(args, "{\"command\":\"ls\"}");
    }

    #[tokio::test]
    async fn tool_start_index_order_is_monotonic_when_text_interleaves() {
        // Tool args arrive before id/name, text starts in between: the text
        // block must take index 0 and the tool block index 1.
        let input = concat!(
            "data: {\"id\":\"o1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":\"}}]}}]}\n\n",
            "data: {\"id\":\"o1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Working\"}}]}\n\n",
            "data: {\"id\":\"o1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"Bash\"}}]}}]}\n\n",
            "data: {\"id\":\"o1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"1}\"}}]}}]}\n\n",
            "data: {\"id\":\"o1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let starts: Vec<(u64, &str)> = events_of_type(&events, "content_block_start")
            .into_iter()
            .filter_map(|event| {
                Some((
                    event.get("index")?.as_u64()?,
                    event.pointer("/content_block/type")?.as_str()?,
                ))
            })
            .collect();
        assert_eq!(starts, vec![(0, "text"), (1, "tool_use")]);
        let args: String = events
            .iter()
            .filter(|event| event.get("index").and_then(|v| v.as_u64()) == Some(1))
            .filter_map(|event| {
                event
                    .pointer("/delta/partial_json")
                    .and_then(|v| v.as_str())
            })
            .collect();
        assert_eq!(args, "{\"a\":1}");

        // Late starts follow first-seen order, not the upstream index value.
        let input = concat!(
            "data: {\"id\":\"o2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":5,\"function\":{\"name\":\"First\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"o2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"text\"}}]}\n\n",
            "data: {\"id\":\"o2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"name\":\"Second\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"o2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let names: Vec<(u64, &str)> = tool_use_starts(&events)
            .into_iter()
            .filter_map(|event| {
                Some((
                    event.get("index")?.as_u64()?,
                    event.pointer("/content_block/name")?.as_str()?,
                ))
            })
            .collect();
        assert_eq!(names, vec![(1, "First"), (2, "Second")]);
    }

    fn text_deltas(events: &[Value]) -> String {
        events
            .iter()
            .filter(|event| {
                event.pointer("/delta/type").and_then(|v| v.as_str()) == Some("text_delta")
            })
            .filter_map(|event| event.pointer("/delta/text").and_then(|v| v.as_str()))
            .collect()
    }

    /// Build a Chat SSE stream with one `delta.content` chunk per entry.
    fn content_stream(contents: &[&str], tail: &str) -> String {
        let mut input = String::new();
        for content in contents {
            let chunk = json!({
                "id": "think_1",
                "model": "deepseek-r1",
                "choices": [{"index": 0, "delta": {"content": content}}]
            });
            input.push_str(&format!("data: {chunk}\n\n"));
        }
        input.push_str(tail);
        input
    }

    const STOP_AND_DONE: &str = concat!(
        "data: {\"id\":\"think_1\",\"model\":\"deepseek-r1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n"
    );

    #[tokio::test]
    async fn inline_think_becomes_thinking_block() {
        let input = content_stream(
            &[
                "<think>",
                "\nLet me ",
                "add.\n",
                "</think>",
                "\n\n",
                "The answer is 4.",
            ],
            STOP_AND_DONE,
        );
        let raw = convert_to_raw_sse(&input).await;
        assert_anthropic_sse_contract(&raw);
        assert!(!raw.contains("think>"), "tag leaked: {raw}");
        let events = parse_events(&raw);
        assert_eq!(block_start_types(&events), vec!["thinking", "text"]);
        assert_eq!(thinking_deltas(&events).concat(), "Let me add.");
        // Reasoning streams before `</think>` arrives.
        assert_eq!(thinking_deltas(&events)[0], "Let me");
        assert_eq!(text_deltas(&events), "The answer is 4.");
        assert_eq!(stop_reason_of(&events), Some("end_turn"));

        // An unterminated think is flushed as thinking when the message finishes.
        let input = content_stream(&["<think>still ", "thinking  "], STOP_AND_DONE);
        let events = collect_anthropic_events(&input).await;
        assert_eq!(block_start_types(&events), vec!["thinking"]);
        assert_eq!(thinking_deltas(&events).concat(), "still thinking");

        // Same when the stream ends with [DONE] only.
        let input = content_stream(&["<think>plan"], "data: [DONE]\n\n");
        let events = collect_anthropic_events(&input).await;
        assert_eq!(thinking_deltas(&events).concat(), "plan");

        // Content without a leading tag is byte-identical.
        let input = content_stream(&["  \n", "Hello <think>x</think>"], STOP_AND_DONE);
        let events = collect_anthropic_events(&input).await;
        assert_eq!(block_start_types(&events), vec!["text"]);
        assert_eq!(text_deltas(&events), "  \nHello <think>x</think>");

        // A reasoning field wins: inline tags in content stay text.
        let input = concat!(
            "data: {\"id\":\"think_2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"field\"}}]}\n\n",
            "data: {\"id\":\"think_2\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"<think>a</think>b\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(thinking_deltas(&events), vec!["field"]);
        assert_eq!(text_deltas(&events), "<think>a</think>b");

        // Held-back reasoning is flushed before a tool call starts.
        let input = format!(
            "{}{}",
            content_stream(&["<think>use a </thi"], ""),
            concat!(
                "data: {\"id\":\"think_1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{}\"}}]}}]}\n\n",
                "data: {\"id\":\"think_1\",\"model\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n"
            )
        );
        let events = collect_anthropic_events(&input).await;
        assert_eq!(block_start_types(&events), vec!["thinking", "tool_use"]);
        assert_eq!(thinking_deltas(&events).concat(), "use a </thi");
    }

    #[tokio::test]
    async fn inline_think_split_across_chunks_has_no_tag_leakage() {
        let content = "<think>a</think>b";
        for split in 0..=content.len() {
            let input = content_stream(&[&content[..split], &content[split..]], STOP_AND_DONE);
            let raw = convert_to_raw_sse(&input).await;
            assert_anthropic_sse_contract(&raw);
            let events = parse_events(&raw);
            assert_eq!(thinking_deltas(&events).concat(), "a", "split at {split}");
            assert_eq!(text_deltas(&events), "b", "split at {split}");
            assert_eq!(
                block_start_types(&events),
                vec!["thinking", "text"],
                "split at {split}"
            );
            assert!(
                !raw.contains('<') && !raw.contains("think>"),
                "split at {split}: {raw}"
            );
        }

        // Truncated stream (EOF without finish_reason): reasoning held back by
        // the splitter is still emitted before the truncation error.
        let input = content_stream(&["<think>half a thought  "], "");
        let events = collect_anthropic_events(&input).await;
        assert_eq!(thinking_deltas(&events).concat(), "half a thought");
        assert_single_terminal_error(&events, "stream_truncated");

        // Text-only truncation still finishes as max_tokens after the flush.
        let input = content_stream(&["<think>t</think>", "partial answer"], "");
        let events = collect_anthropic_events(&input).await;
        assert_eq!(text_deltas(&events), "partial answer");
        assert_eq!(stop_reason_of(&events), Some("max_tokens"));
    }

    #[tokio::test]
    async fn test_stream_error_does_not_emit_success_terminal_events() {
        let upstream = stream::iter(vec![Err::<Bytes, _>(std::io::Error::other(
            "upstream disconnected",
        ))]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert_anthropic_sse_contract(&merged);
        let events = parse_events(&merged);

        assert!(events
            .iter()
            .any(|e| e.get("type").and_then(|v| v.as_str()) == Some("error")));
        assert!(!events
            .iter()
            .any(|e| e.get("type").and_then(|v| v.as_str()) == Some("message_delta")));
        assert!(!events
            .iter()
            .any(|e| e.get("type").and_then(|v| v.as_str()) == Some("message_stop")));
    }

    // ------------------------------------------------------------------
    // FU-06: a 200 JSON body returned for a streaming request
    // ------------------------------------------------------------------

    async fn convert_chunks_to_raw_sse(chunks: &[&str]) -> String {
        let upstream = stream::iter(
            chunks
                .iter()
                .map(|chunk| Ok::<_, std::io::Error>(Bytes::from(chunk.as_bytes().to_vec())))
                .collect::<Vec<_>>(),
        );
        create_anthropic_sse_stream(upstream)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect()
    }

    async fn collect_chunked_events(chunks: &[&str]) -> Vec<Value> {
        let merged = convert_chunks_to_raw_sse(chunks).await;
        assert_anthropic_sse_contract(&merged);
        parse_events(&merged)
    }

    const CHAT_JSON_HI: &str = r#"{"id":"chatcmpl_json","object":"chat.completion","model":"gpt-4o","choices":[{"index":0,"message":{"role":"assistant","content":"hi"},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":1,"total_tokens":6}}"#;

    fn assert_hi_message(events: &[Value]) {
        let types: Vec<&str> = events.iter().filter_map(event_type).collect();
        assert_eq!(
            types,
            vec![
                "message_start",
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "message_delta",
                "message_stop"
            ],
            "{events:?}"
        );
        assert_eq!(
            events[0].pointer("/message/id").and_then(Value::as_str),
            Some("chatcmpl_json")
        );
        assert_eq!(
            events[0].pointer("/message/model").and_then(Value::as_str),
            Some("gpt-4o")
        );
        assert_eq!(block_start_types(events), vec!["text"]);
        assert_eq!(text_deltas(events), "hi");
        assert_eq!(stop_reason_of(events), Some("end_turn"));
        let delta = events_of_type(events, "message_delta")[0];
        assert_eq!(
            delta.pointer("/usage/input_tokens").and_then(Value::as_u64),
            Some(5)
        );
        assert_eq!(
            delta
                .pointer("/usage/output_tokens")
                .and_then(Value::as_u64),
            Some(1)
        );
        assert!(events_of_type(events, "error").is_empty());
    }

    #[tokio::test]
    async fn json_body_is_replayed_as_anthropic_sse() {
        let events = collect_anthropic_events(CHAT_JSON_HI).await;
        assert_hi_message(&events);

        // A UTF-8 BOM before the document is skipped as well.
        let events = collect_anthropic_events(&format!("\u{feff}{CHAT_JSON_HI}")).await;
        assert_hi_message(&events);
    }

    #[tokio::test]
    async fn pretty_json_body_split_across_chunks() {
        // Blank lines inside the document would look like SSE separators.
        let pretty = "{\n  \"id\": \"chatcmpl_json\",\n\n  \"object\": \"chat.completion\",\n  \"model\": \"gpt-4o\",\n\n  \"choices\": [\n    {\n      \"index\": 0,\n      \"message\": {\"role\": \"assistant\", \"content\": \"hi\"},\n\n      \"finish_reason\": \"stop\"\n    }\n  ],\n  \"usage\": {\"prompt_tokens\": 5, \"completion_tokens\": 1, \"total_tokens\": 6}\n}\n";
        assert!(pretty.contains("\n\n"));
        for split in [1, 17, 40, 90, pretty.len() - 3] {
            let (head, tail) = pretty.split_at(split);
            let events = collect_chunked_events(&[head, tail]).await;
            assert_hi_message(&events);
        }
        let thirds = pretty.len() / 3;
        let events = collect_chunked_events(&[
            &pretty[..thirds],
            &pretty[thirds..2 * thirds],
            &pretty[2 * thirds..],
        ])
        .await;
        assert_hi_message(&events);
    }

    #[tokio::test]
    async fn whitespace_first_chunk_then_json_body() {
        let events = collect_chunked_events(&[" \r\n\n", "\n\t", CHAT_JSON_HI]).await;
        assert_hi_message(&events);

        // A whitespace-only body is still an empty (truncated) stream.
        let events = collect_chunked_events(&["  \n\n", "\n"]).await;
        assert_single_terminal_error(&events, "stream_truncated");
    }

    #[tokio::test]
    async fn json_body_with_tool_calls_emits_tool_use() {
        let body = r#"{"id":"chatcmpl_tool","model":"gpt-4o","choices":[{"index":0,"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"get_weather","arguments":"{\"city\":\"Tokyo\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":9,"completion_tokens":3}}"#;
        let events = collect_anthropic_events(body).await;

        let starts = tool_use_starts(&events);
        assert_eq!(starts.len(), 1, "{events:?}");
        assert_eq!(
            starts[0]
                .pointer("/content_block/name")
                .and_then(Value::as_str),
            Some("get_weather")
        );
        assert_eq!(tool_use_ids(&events), vec!["call_1".to_string()]);
        let input_json: String = events
            .iter()
            .filter_map(|event| event.pointer("/delta/partial_json").and_then(Value::as_str))
            .collect();
        let input: Value = serde_json::from_str(&input_json).unwrap();
        assert_eq!(input, json!({"city": "Tokyo"}));
        assert_eq!(stop_reason_of(&events), Some("tool_use"));
        assert!(events_of_type(&events, "error").is_empty());
    }

    #[tokio::test]
    async fn json_body_with_reasoning_content_emits_thinking() {
        let body = r#"{"id":"chatcmpl_r","model":"deepseek-reasoner","choices":[{"index":0,"message":{"role":"assistant","reasoning_content":"Let me think","content":"answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":6}}"#;
        let events = collect_anthropic_events(body).await;

        assert_eq!(block_start_types(&events), vec!["thinking", "text"]);
        assert_eq!(thinking_deltas(&events).concat(), "Let me think");
        assert_eq!(text_deltas(&events), "answer");
        assert_eq!(stop_reason_of(&events), Some("end_turn"));
    }

    #[tokio::test]
    async fn json_error_envelope_emits_single_error_event() {
        let events = collect_anthropic_events(r#"{"error":{"message":"quota","code":429}}"#).await;
        assert_eq!(events.len(), 1, "{events:?}");
        assert_single_terminal_error(&events, "rate_limit_error");
        assert_eq!(
            events[0].pointer("/error/message").and_then(Value::as_str),
            Some("quota")
        );

        // A placeholder error next to a real completion is not an error.
        let body = r#"{"id":"chatcmpl_json","model":"gpt-4o","error":null,"choices":[{"index":0,"message":{"role":"assistant","content":"hi"},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":1}}"#;
        let events = collect_anthropic_events(body).await;
        assert_eq!(text_deltas(&events), "hi");
        assert!(events_of_type(&events, "error").is_empty());
    }

    #[tokio::test]
    async fn invalid_json_body_emits_api_error() {
        let events = collect_anthropic_events("{\"choices\": [ {\"message\": ").await;
        assert_eq!(events.len(), 1, "{events:?}");
        assert_single_terminal_error(&events, "api_error");

        // Valid JSON that is not a Chat completion is reported the same way.
        let events = collect_anthropic_events("[1, 2]").await;
        assert_eq!(events.len(), 1, "{events:?}");
        assert_single_terminal_error(&events, "api_error");
    }

    #[tokio::test]
    async fn sse_with_leading_comment_is_unchanged() {
        let sse = concat!(
            "data: {\"id\":\"c_sse\",\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"c_sse\",\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":1}}\n\n",
            "data: [DONE]\n\n"
        );
        let expected = convert_to_raw_sse(sse).await;

        let with_comment = format!(": keep-alive\n\n{sse}");
        assert_eq!(convert_to_raw_sse(&with_comment).await, expected);
        // Comment alone in the first chunk, then whitespace-led SSE data.
        assert_eq!(
            convert_chunks_to_raw_sse(&[": OPENROUTER PROCESSING\n\n", sse]).await,
            expected
        );
        assert_eq!(convert_chunks_to_raw_sse(&["\n", sse]).await, expected);

        let events = collect_anthropic_events(&with_comment).await;
        assert_eq!(text_deltas(&events), "hi");
        assert_eq!(stop_reason_of(&events), Some("end_turn"));
    }
}
