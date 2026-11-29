//! OpenAI Responses API 流式转换模块
//!
//! 实现 Responses API SSE → Anthropic SSE 格式转换。
//!
//! Responses API 使用命名事件 (named events) 的生命周期模型：
//! response.created → output_item.added → content_part.added →
//! output_text.delta → content_part.done → output_item.done → response.completed
//!
//! 与 Chat Completions 的 delta chunk 模型完全不同，需要独立的状态机处理。

use super::reasoning_bridge::{encode_openai_reasoning_item, reasoning_summary_text};
use super::transform_responses::{
    build_anthropic_usage_from_responses, map_responses_stop_reason, responses_to_anthropic,
    sanitize_anthropic_tool_use_input_json,
};
use crate::proxy::codec::anthropic_sse as sse;
use crate::proxy::sse::{take_sse_block, SseEvent};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

#[inline]
fn response_object_from_event(data: &Value) -> &Value {
    data.get("response").unwrap_or(data)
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

/// Convert a compatible gateway's non-streaming Responses JSON into a complete
/// Anthropic SSE lifecycle. This is used when the client requested streaming but
/// the upstream ignored `stream:true` and returned `application/json`.
fn responses_json_to_anthropic_sse(body: Value) -> Vec<Bytes> {
    match responses_to_anthropic(body) {
        Ok(message) => sse::message_to_events(&message),
        Err(error) => vec![sse::error("response_transform_error", &error.to_string())],
    }
}

fn content_part_key(data: &Value) -> Option<String> {
    let content_index = data.get("content_index").and_then(Value::as_u64)?;
    if let Some(item_id) = data.get("item_id").and_then(Value::as_str) {
        return Some(format!("part:{item_id}:{content_index}"));
    }
    let output_index = data.get("output_index").and_then(Value::as_u64)?;
    Some(format!("part:out:{output_index}:{content_index}"))
}

/// Key of a tool item from its `item.id`, the event `item_id`, or `output_index`.
fn tool_item_key(data: &Value, item: Option<&Value>) -> Option<String> {
    if let Some(item_id) = item
        .and_then(|item| item.get("id"))
        .and_then(Value::as_str)
        .or_else(|| data.get("item_id").and_then(Value::as_str))
    {
        return Some(format!("tool:{item_id}"));
    }
    data.get("output_index")
        .and_then(Value::as_u64)
        .map(|index| format!("tool:out:{index}"))
}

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

/// `item.id`, falling back to the event's `item_id`.
fn item_id<'a>(data: &'a Value, item: &'a Value) -> Option<&'a str> {
    item.get("id")
        .and_then(Value::as_str)
        .or_else(|| data.get("item_id").and_then(Value::as_str))
}

/// Complete function-call arguments carried by a done event.
fn done_arguments(data: &Value) -> Option<&str> {
    data.get("arguments")
        .or_else(|| data.pointer("/item/arguments"))
        .and_then(Value::as_str)
}

#[derive(Default)]
struct ResponsesToAnthropicState {
    message_id: Option<String>,
    model: Option<String>,
    started: bool,
    has_tool_use: bool,
    next_index: u32,
    index_by_key: HashMap<String, u32>,
    open: BTreeSet<u32>,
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

impl ResponsesToAnthropicState {
    fn alloc(&mut self) -> u32 {
        self.next_index += 1;
        self.next_index - 1
    }

    /// Index for `key` (assigned on first use), or a fresh one without a key.
    fn keyed_index(&mut self, key: Option<String>) -> u32 {
        if let Some(existing) = key.as_ref().and_then(|k| self.index_by_key.get(k)) {
            return *existing;
        }
        let assigned = self.alloc();
        if let Some(key) = key {
            self.index_by_key.insert(key, assigned);
        }
        assigned
    }

    fn ensure_started(&mut self, out: &mut Vec<Bytes>) {
        if !self.started {
            out.push(self.message_start(sse::zero_usage()));
            self.started = true;
        }
    }

    fn message_start(&self, usage: Value) -> Bytes {
        sse::message_start(
            self.message_id.as_deref().unwrap_or_default(),
            self.model.as_deref().unwrap_or_default(),
            usage,
        )
    }

    /// Opens a block with `start` unless it is already open.
    fn open_block(&mut self, index: u32, start: impl FnOnce() -> Bytes, out: &mut Vec<Bytes>) {
        if self.open.insert(index) {
            out.push(start());
        }
    }

    fn close_block(&mut self, index: u32, out: &mut Vec<Bytes>) -> bool {
        let was_open = self.open.remove(&index);
        if was_open {
            out.push(sse::block_stop(index));
        }
        was_open
    }

    fn close_text(&mut self, out: &mut Vec<Bytes>) {
        if let Some(index) = self.current_text_index.take() {
            self.close_block(index, out);
            if self.fallback_open_index == Some(index) {
                self.fallback_open_index = None;
            }
        }
    }

    /// Text/refusal content index: the current one, else keyed by content part,
    /// else the fallback open index.
    fn text_index(&mut self, data: &Value) -> u32 {
        if let Some(index) = self.current_text_index {
            return index;
        }
        let index = if let Some(key) = content_part_key(data) {
            self.keyed_index(Some(key))
        } else if let Some(existing) = self.fallback_open_index {
            existing
        } else {
            let assigned = self.alloc();
            *self.fallback_open_index.insert(assigned)
        };
        *self.current_text_index.insert(index)
    }

    fn tool_index(&self, data: &Value, item_id: Option<&str>) -> Option<u32> {
        item_id
            .and_then(|id| self.tool_index_by_item_id.get(id).copied())
            .or_else(|| {
                tool_item_key(data, None).and_then(|key| self.index_by_key.get(&key).copied())
            })
            .or(self.last_tool_index)
    }

    fn forget_tool(&mut self, index: u32, item_id: Option<&str>) {
        if let Some(item_id) = item_id {
            self.tool_index_by_item_id.remove(item_id);
        }
        self.tool_name_by_index.remove(&index);
        self.tool_args_by_index.remove(&index);
        self.tool_had_delta.remove(&index);
    }

    fn is_read_tool(&self, index: u32) -> bool {
        self.tool_name_by_index.get(&index).map(String::as_str) == Some("Read")
    }

    /// Existing reasoning block index for an event (no allocation).
    fn reasoning_index(&self, data: &Value) -> Option<u32> {
        let item_id = data.get("item_id").and_then(Value::as_str);
        let item_key = reasoning_item_key(data, None);
        let keyless = item_id.is_none() && item_key.is_none();
        item_id
            .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
            .or_else(|| item_key.and_then(|key| self.index_by_key.get(&key).copied()))
            .or_else(|| keyless.then_some(self.legacy_reasoning_index).flatten())
    }

    fn push_thinking(&mut self, index: u32, text: &str, out: &mut Vec<Bytes>) {
        self.open_block(index, || sse::kind_start(index, "thinking"), out);
        self.reasoning_text_by_index
            .entry(index)
            .or_default()
            .push_str(text);
        out.push(sse::kind_delta(index, "thinking", text));
    }

    fn on_event(&mut self, event_name: &str, data: &Value) -> Vec<Bytes> {
        let mut out = Vec::new();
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
            self.ensure_started(&mut out);
        }

        match event_name {
            "response.created" => {
                let response = response_object_from_event(data);
                if let Some(id) = response.get("id").and_then(Value::as_str) {
                    self.message_id = Some(id.to_string());
                }
                if let Some(model) = response.get("model").and_then(Value::as_str) {
                    self.model = Some(model.to_string());
                }
                self.started = true;
                // Always send a valid usage object (VSCode extension compatibility).
                let usage = response.get("usage").unwrap_or(&json!({})).clone();
                out.push(self.message_start(build_anthropic_usage_from_responses(Some(&usage))));
            }
            "response.content_part.added" => {
                self.ensure_started(&mut out);
                let part_type = data.pointer("/part/type").and_then(Value::as_str);
                if matches!(part_type, Some("output_text") | Some("refusal")) {
                    let index = self.text_index(data);
                    self.open_block(index, || sse::kind_start(index, "text"), &mut out);
                }
            }
            "response.output_text.delta" | "response.refusal.delta" => {
                if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                    let index = self.text_index(data);
                    self.open_block(index, || sse::kind_start(index, "text"), &mut out);
                    out.push(sse::kind_delta(index, "text", delta));
                }
            }
            "response.output_item.added" => {
                let Some(item) = data.get("item") else {
                    return out;
                };
                match item.get("type").and_then(Value::as_str).unwrap_or("") {
                    "function_call" => {
                        self.has_tool_use = true;
                        self.has_substantive_output = true;
                        self.close_text(&mut out);
                        self.ensure_started(&mut out);
                        let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
                        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                        let index = self.keyed_index(tool_item_key(data, Some(item)));
                        if let Some(item_id) = item_id(data, item) {
                            self.tool_index_by_item_id
                                .insert(item_id.to_string(), index);
                        }
                        self.tool_name_by_index.insert(index, name.to_string());
                        self.last_tool_index = Some(index);
                        if !self.open.contains(&index) {
                            self.tool_args_by_index.insert(index, String::new());
                            self.open_block(
                                index,
                                || sse::tool_use_start(index, call_id, name),
                                &mut out,
                            );
                        }
                    }
                    "reasoning" => {
                        self.ensure_started(&mut out);
                        let index = self.keyed_index(reasoning_item_key(data, Some(item)));
                        if let Some(item_id) = item_id(data, item) {
                            self.reasoning_index_by_item_id
                                .insert(item_id.to_string(), index);
                        }
                        self.reasoning_item_by_index.insert(index, item.clone());
                        self.reasoning_text_by_index.entry(index).or_default();
                    }
                    // message output_item.added is handled via content_part.added
                    _ => {}
                }
            }
            "response.function_call_arguments.delta" => {
                let Some(delta) = data.get("delta").and_then(Value::as_str) else {
                    return out;
                };
                self.has_tool_use = true;
                let item_id = data.get("item_id").and_then(Value::as_str);
                let index = match self.tool_index(data, item_id) {
                    Some(index) => index,
                    None => self.alloc(),
                };
                if let Some(id) = item_id {
                    self.tool_index_by_item_id.insert(id.to_string(), index);
                }
                let name = data.get("name").and_then(Value::as_str);
                match name {
                    Some(name) => {
                        self.tool_name_by_index.insert(index, name.to_string());
                    }
                    None => {
                        self.tool_name_by_index.entry(index).or_default();
                    }
                }
                self.last_tool_index = Some(index);
                let call_id = data.get("call_id").and_then(Value::as_str).or(item_id);
                self.open_block(
                    index,
                    || sse::tool_use_start(index, call_id.unwrap_or(""), name.unwrap_or("")),
                    &mut out,
                );
                self.tool_args_by_index
                    .entry(index)
                    .or_default()
                    .push_str(delta);
                self.tool_had_delta.insert(index);
                // Read is sanitized at close time to avoid emitting pages:"" mid-stream.
                if !self.is_read_tool(index) {
                    out.push(sse::input_json_delta(index, delta));
                }
            }
            "response.function_call_arguments.done" => {
                self.has_tool_use = true;
                let item_id = data.get("item_id").and_then(Value::as_str);
                let Some(index) = self.tool_index(data, item_id) else {
                    return out;
                };
                if !self.open.remove(&index) {
                    return out;
                }
                if self.is_read_tool(index) {
                    let raw = done_arguments(data).map(str::to_string).unwrap_or_else(|| {
                        self.tool_args_by_index
                            .get(&index)
                            .cloned()
                            .unwrap_or_default()
                    });
                    let sanitized = sanitize_anthropic_tool_use_input_json("Read", &raw);
                    if !sanitized.is_empty() {
                        out.push(sse::input_json_delta(index, &sanitized));
                    }
                } else if !self.tool_had_delta.contains(&index) {
                    // Some compatible gateways skip delta events and only provide
                    // the complete arguments on the done event.
                    if let Some(arguments) = done_arguments(data).filter(|v| !v.is_empty()) {
                        out.push(sse::input_json_delta(index, arguments));
                    }
                }
                out.push(sse::block_stop(index));
                self.forget_tool(index, item_id);
            }
            "response.refusal.done" => {
                let index =
                    self.current_text_index
                        .take()
                        .or_else(|| match content_part_key(data) {
                            Some(key) => self.index_by_key.get(&key).copied(),
                            None => self.fallback_open_index,
                        });
                if let Some(index) = index {
                    if self.close_block(index, &mut out) && self.fallback_open_index == Some(index)
                    {
                        self.fallback_open_index = None;
                    }
                }
            }
            // Official reasoning text events → thinking_delta.
            // response.reasoning.delta is kept as a compatibility alias.
            "response.reasoning_summary_text.delta"
            | "response.reasoning_text.delta"
            | "response.reasoning.delta" => {
                let Some(delta) = data
                    .get("delta")
                    .or_else(|| data.get("text"))
                    .and_then(Value::as_str)
                else {
                    return out;
                };
                self.close_text(&mut out);
                let index = match self.reasoning_index(data) {
                    Some(index) => index,
                    None => {
                        let item_id = data.get("item_id").and_then(Value::as_str);
                        let item_key = reasoning_item_key(data, None);
                        let keyless = item_id.is_none() && item_key.is_none();
                        let assigned = self.keyed_index(item_key);
                        if let Some(id) = item_id {
                            self.reasoning_index_by_item_id
                                .insert(id.to_string(), assigned);
                        } else if keyless {
                            self.legacy_reasoning_index = Some(assigned);
                        }
                        assigned
                    }
                };
                self.push_thinking(index, delta, &mut out);
            }
            // Official done events carry the complete visible text. If a gateway
            // omitted deltas, emit the text here. The block stays open until
            // output_item.done supplies encrypted_content.
            "response.reasoning_summary_text.done" | "response.reasoning_text.done" => {
                let Some(index) = self.reasoning_index(data) else {
                    return out;
                };
                let already_emitted = self
                    .reasoning_text_by_index
                    .get(&index)
                    .is_some_and(|value| !value.is_empty());
                let text = data.get("text").and_then(Value::as_str);
                if let Some(text) = text.filter(|text| !already_emitted && !text.is_empty()) {
                    self.push_thinking(index, text, &mut out);
                }
            }
            // Legacy gateways do not emit output_item.done, so retain the old
            // close behavior for their non-standard done event.
            "response.reasoning.done" => {
                if let Some(index) = self.reasoning_index(data) {
                    self.close_block(index, &mut out);
                    if self.legacy_reasoning_index == Some(index) {
                        self.legacy_reasoning_index = None;
                    }
                }
            }
            "response.completed" | "response.incomplete" => {
                self.on_terminal(event_name, data, &mut out);
            }
            // Semantic failures can be carried inside an HTTP 2xx SSE. Preserve
            // the upstream details instead of silently ending.
            "response.failed" | "error" => {
                let (message, error_type) = responses_error_details(
                    data,
                    if event_name == "response.failed" {
                        "Responses upstream reported response.failed"
                    } else {
                        "Responses upstream emitted an error event"
                    },
                );
                out.push(sse::error(&error_type, &message));
                self.terminated = true;
            }
            "response.output_text.done" => self.close_text(&mut out),
            "response.output_item.done" => {
                if let Some(item) = data.get("item") {
                    self.on_output_item_done(data, item, &mut out);
                }
            }
            // content_part.done, reasoning_summary_part.*, in_progress and unknown
            // or future events have no Anthropic counterpart.
            _ => {}
        }
        out
    }

    fn on_terminal(&mut self, event_name: &str, data: &Value, out: &mut Vec<Bytes>) {
        let response = response_object_from_event(data);
        let status = response.get("status").and_then(Value::as_str);
        if matches!(status, Some("failed" | "cancelled"))
            || response.get("error").is_some_and(|error| !error.is_null())
        {
            let (message, error_type) = responses_error_details(
                data,
                "Responses upstream returned a failed terminal response",
            );
            out.push(sse::error(&error_type, &message));
            self.terminated = true;
            return;
        }
        if !self.started {
            if let Some(id) = response.get("id").and_then(Value::as_str) {
                self.message_id = Some(id.to_string());
            }
            if let Some(model) = response.get("model").and_then(Value::as_str) {
                self.model = Some(model.to_string());
            }
            self.ensure_started(out);
        }
        let terminal_status = status.or(match event_name {
            "response.incomplete" => Some("incomplete"),
            _ => Some("completed"),
        });
        let stop_reason = map_responses_stop_reason(
            terminal_status,
            self.has_tool_use,
            response
                .pointer("/incomplete_details/reason")
                .and_then(Value::as_str),
        );
        // Best effort: close any dangling blocks before message_delta/message_stop.
        for index in std::mem::take(&mut self.open) {
            out.push(sse::block_stop(index));
        }
        self.fallback_open_index = None;
        let usage = response.get("usage").unwrap_or(&json!({})).clone();
        let usage = build_anthropic_usage_from_responses(Some(&usage));
        log::debug!("[Claude/Responses] >>> Anthropic SSE: message_delta + message_stop");
        out.push(sse::message_delta(json!(stop_reason), usage));
        out.push(sse::message_stop());
        self.terminated = true;
    }

    fn on_output_item_done(&mut self, data: &Value, item: &Value, out: &mut Vec<Bytes>) {
        let item_id = item_id(data, item);
        match item.get("type").and_then(Value::as_str) {
            Some("function_call") => {
                self.has_tool_use = true;
                let Some(index) = self
                    .tool_index(data, item_id)
                    .filter(|index| self.open.contains(index))
                else {
                    return;
                };
                let name = self
                    .tool_name_by_index
                    .get(&index)
                    .map(String::as_str)
                    .unwrap_or("");
                if !self.tool_had_delta.contains(&index) || name == "Read" {
                    let raw = item
                        .get("arguments")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            self.tool_args_by_index
                                .get(&index)
                                .cloned()
                                .unwrap_or_default()
                        });
                    let arguments = if name == "Read" {
                        sanitize_anthropic_tool_use_input_json(name, &raw)
                    } else {
                        raw
                    };
                    if !arguments.is_empty() {
                        out.push(sse::input_json_delta(index, &arguments));
                    }
                }
                self.close_block(index, out);
                self.forget_tool(index, item_id);
            }
            Some("reasoning") => {
                let known = item_id
                    .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
                    .or_else(|| {
                        reasoning_item_key(data, Some(item))
                            .and_then(|key| self.index_by_key.get(&key).copied())
                    });
                let index = match known {
                    Some(index) => index,
                    None => self.alloc(),
                };
                let full_text = reasoning_summary_text(item);
                let emitted_text = self.reasoning_text_by_index.get(&index);
                if emitted_text.is_none_or(String::is_empty) && !full_text.is_empty() {
                    out.push(sse::kind_start(index, "thinking"));
                    self.open.insert(index);
                    out.push(sse::kind_delta(index, "thinking", &full_text));
                }
                let encrypted = item
                    .get("encrypted_content")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty());
                if let Some(envelope) = encrypted
                    .then(|| encode_openai_reasoning_item(item))
                    .flatten()
                {
                    if self.open.contains(&index) {
                        out.push(sse::signature_delta(index, &envelope));
                    } else {
                        let block = json!({ "type": "redacted_thinking", "data": envelope });
                        self.open_block(index, || sse::block_start(index, block), out);
                    }
                }
                self.close_block(index, out);
                if let Some(id) = item_id {
                    self.reasoning_index_by_item_id.remove(id);
                }
                self.reasoning_item_by_index.remove(&index);
                self.reasoning_text_by_index.remove(&index);
            }
            _ => {}
        }
    }

    /// Clean end of the upstream body without a terminal event.
    fn on_eof(&mut self) -> Vec<Bytes> {
        let has_open_tool = self.open.iter().any(|index| {
            self.tool_name_by_index.contains_key(index)
                || self.tool_args_by_index.contains_key(index)
        });
        let has_open_reasoning = self.open.iter().any(|index| {
            self.reasoning_item_by_index.contains_key(index)
                || self.reasoning_text_by_index.contains_key(index)
                || self.legacy_reasoning_index == Some(*index)
        });
        if !self.has_substantive_output || has_open_tool || has_open_reasoning {
            // A truncated tool/reasoning block cannot be safely finalized: tool
            // JSON may be partial and thinking may be missing its signature.
            return vec![sse::error(
                "stream_truncated",
                "Responses upstream stream ended before a terminal event",
            )];
        }
        // Text-only partial output is safe to expose as a max-token style
        // incomplete turn. Close blocks before the terminal events.
        let mut out: Vec<Bytes> = self
            .open
            .iter()
            .map(|index| sse::block_stop(*index))
            .collect();
        self.ensure_started(&mut out);
        out.push(sse::message_delta(json!("max_tokens"), sse::zero_usage()));
        out.push(sse::message_stop());
        out
    }
}

/// 创建从 Responses API SSE 到 Anthropic SSE 的转换流
///
/// SSE 解析支持 named events (event: + data: 行)
pub fn create_anthropic_sse_stream_from_responses<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut buffer = String::new();
        let mut utf8_remainder: Vec<u8> = Vec::new();
        let mut state = ResponsesToAnthropicState::default();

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
            let bytes = match chunk {
                Ok(bytes) => bytes,
                Err(e) => {
                    log::error!("Responses stream error: {e}");
                    yield Ok(sse::error("stream_error", &format!("Stream error: {e}")));
                    return;
                }
            };
            crate::proxy::sse::append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);

            // A few compatible gateways ignore stream:true and return one JSON
            // document. Hold it intact until EOF, including any pretty-printed
            // blank lines that would otherwise look like SSE separators.
            let looks_like_json = matches!(
                buffer
                    .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
                    .as_bytes()
                    .first(),
                Some(b'{') | Some(b'[')
            );
            if looks_like_json {
                if is_eof {
                    let events = match serde_json::from_str::<Value>(buffer.trim()) {
                        Ok(body) => responses_json_to_anthropic_sse(body),
                        Err(error) => vec![sse::error(
                            "response_parse_error",
                            &format!("Invalid JSON response from Responses upstream: {error}"),
                        )],
                    };
                    for event in events {
                        yield Ok(event);
                    }
                    state.terminated = true;
                    buffer.clear();
                }
                continue;
            }
            if is_eof && !buffer.trim().is_empty() {
                buffer.push_str("\n\n");
            }

            while let Some(block) = take_sse_block(&mut buffer) {
                let Some(event) = SseEvent::parse(&block) else { continue };
                let Ok(data) = serde_json::from_str::<Value>(&event.data) else { continue };
                // Official streams use both a named SSE event and `type` in the JSON
                // payload. Compatible gateways sometimes omit the `event:` line, so
                // fall back to the payload type.
                let event_name = event
                    .event
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .or_else(|| data.get("type").and_then(Value::as_str))
                    .unwrap_or("");
                log::debug!("[Claude/Responses] <<< SSE event: {event_name}");
                // Ignore every event after a terminal response. In particular, do
                // not synthesize message_start if a broken gateway emits a late
                // delta after response.failed/error.
                if state.terminated {
                    continue;
                }
                for event in state.on_event(event_name, &data) {
                    yield Ok(event);
                }
            }
        }

        if !state.terminated {
            for event in state.on_eof() {
                yield Ok(event);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::sse::strip_sse_field;
    use futures::stream;
    use futures::StreamExt;
    use std::collections::HashMap;

    async fn convert_stream_text(input: impl Into<Bytes>) -> String {
        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(input.into())]);
        create_anthropic_sse_stream_from_responses(upstream)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect()
    }

    #[test]
    fn test_map_responses_stop_reason_tool_use() {
        assert_eq!(
            map_responses_stop_reason(Some("completed"), true, None),
            Some("tool_use")
        );
        assert_eq!(
            map_responses_stop_reason(Some("completed"), false, None),
            Some("end_turn")
        );
        assert_eq!(
            map_responses_stop_reason(Some("incomplete"), false, Some("max_output_tokens")),
            Some("max_tokens")
        );
        assert_eq!(
            map_responses_stop_reason(Some("incomplete"), false, Some("content_filter")),
            Some("end_turn")
        );
    }

    #[test]
    fn test_response_object_from_event_with_wrapper() {
        let data = json!({
            "type": "response.created",
            "response": {
                "id": "resp_1",
                "model": "gpt-4o"
            }
        });
        let obj = response_object_from_event(&data);
        assert_eq!(obj["id"], "resp_1");
        assert_eq!(obj["model"], "gpt-4o");
    }

    #[tokio::test]
    async fn test_response_failed_event_becomes_anthropic_error() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5\"}}\n\n",
            "event: response.failed\n",
            "data: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"type\":\"server_error\",\"message\":\"backend exploded\"}}}\n\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("event: error"));
        assert!(merged.contains("backend exploded"));
        assert!(!merged.contains("event: message_stop"));
    }

    #[tokio::test]
    async fn test_late_delta_after_failure_does_not_emit_message_start() {
        let input = concat!(
            "event: response.failed\n",
            "data: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"message\":\"boom\"}}}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"too late\"}\n\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("event: error"));
        assert!(!merged.contains("event: message_start"));
        assert!(!merged.contains("too late"));
    }

    #[tokio::test]
    async fn test_completed_event_with_failed_status_is_error() {
        let input = concat!(
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"failed\",\"error\":{\"type\":\"server_error\",\"message\":\"failed wrapper\"},\"output\":[]}}\n\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("event: error"));
        assert!(merged.contains("failed wrapper"));
        assert!(!merged.contains("event: message_stop"));
    }

    #[tokio::test]
    async fn test_response_incomplete_event_terminates_with_max_tokens() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5\"}}\n\n",
            "event: response.incomplete\n",
            "data: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"},\"usage\":{\"input_tokens\":10,\"output_tokens\":3}}}\n\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("\"stop_reason\":\"max_tokens\""));
        assert!(merged.contains("event: message_stop"));
        assert!(!merged.contains("event: error"));
    }

    #[tokio::test]
    async fn test_response_incomplete_event_without_status_uses_event_fallback() {
        let input = concat!(
            "event: response.incomplete\n",
            "data: {\"type\":\"response.incomplete\",\"response\":{\"usage\":{\"output_tokens\":3}}}\n\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("\"stop_reason\":\"max_tokens\""));
        assert!(merged.contains("event: message_stop"));
    }

    #[tokio::test]
    async fn test_final_event_without_blank_line_is_processed() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5\"}}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("\"stop_reason\":\"end_turn\""));
        assert_eq!(merged.matches("event: message_stop").count(), 1);
        assert!(!merged.contains("stream_truncated"));
    }

    #[tokio::test]
    async fn test_clean_eof_after_partial_text_is_explicitly_incomplete() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5\"}}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("\"stop_reason\":\"max_tokens\""));
        assert!(merged.contains("event: content_block_stop"));
        assert!(merged.contains("event: message_stop"));
    }

    #[tokio::test]
    async fn test_clean_eof_during_tool_arguments_is_error() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5\"}}\n\n",
            "event: response.function_call_arguments.delta\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"exec\",\"delta\":\"{\\\"cmd\\\":\"}\n\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("event: error"));
        assert!(merged.contains("stream_truncated"));
        assert!(!merged.contains("event: message_stop"));
    }

    #[tokio::test]
    async fn test_stream_request_with_complete_json_response_is_converted() {
        let input = r#"{
            "id":"resp_json",
            "status":"completed",
            "model":"gpt-5",
            "output":[{"type":"message","content":[{"type":"output_text","text":"hello"}]}],
            "usage":{"input_tokens":4,"output_tokens":1}
        }"#;

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("event: message_start"));
        assert!(merged.contains("\"text\":\"hello\""));
        assert!(merged.contains("event: message_stop"));
    }

    #[tokio::test]
    async fn test_stream_request_with_failed_json_response_is_error() {
        let input = r#"{
            "id":"resp_json",
            "status":"failed",
            "error":{"type":"server_error","message":"json backend failed"},
            "output":[]
        }"#;

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("event: error"));
        assert!(merged.contains("json backend failed"));
        assert!(!merged.contains("event: message_stop"));
    }

    #[tokio::test]
    async fn test_streaming_conversion_with_wrapped_response_events() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-4o\",\"usage\":{\"input_tokens\":12,\"output_tokens\":0}}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"get_weather\"}}\n\n",
            "event: response.function_call_arguments.delta\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"delta\":\"{\\\"city\\\":\\\"Tokyo\\\"}\"}\n\n",
            "event: response.function_call_arguments.done\n",
            "data: {\"type\":\"response.function_call_arguments.done\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":12,\"output_tokens\":3}}}\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream_from_responses(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|c| String::from_utf8_lossy(c.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert!(merged.contains("\"type\":\"message_start\""));
        assert!(merged.contains("\"id\":\"resp_1\""));
        assert!(merged.contains("\"model\":\"gpt-4o\""));
        assert!(merged.contains("\"type\":\"tool_use\""));
        assert!(merged.contains("\"name\":\"get_weather\""));
        assert!(merged.contains("\"type\":\"input_json_delta\""));
        assert!(merged.contains("\"stop_reason\":\"tool_use\""));
        assert!(merged.contains("\"input_tokens\":12"));
        assert!(merged.contains("\"output_tokens\":3"));
        assert!(merged.contains("\"type\":\"message_stop\""));
    }

    #[tokio::test]
    async fn test_streaming_read_tool_drops_empty_pages() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_read\",\"model\":\"gpt-5.5\"}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_read\",\"type\":\"function_call\",\"call_id\":\"call_read\",\"name\":\"Read\"}}\n\n",
            "event: response.function_call_arguments.delta\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_read\",\"delta\":\"{\\\"file_path\\\":\\\"/tmp/demo.py\\\",\\\"limit\\\":2000,\\\"offset\\\":0,\\\"pages\\\":\\\"\\\"}\"}\n\n",
            "event: response.function_call_arguments.done\n",
            "data: {\"type\":\"response.function_call_arguments.done\",\"item_id\":\"fc_read\",\"arguments\":\"{\\\"file_path\\\":\\\"/tmp/demo.py\\\",\\\"limit\\\":2000,\\\"offset\\\":0,\\\"pages\\\":\\\"\\\"}\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream_from_responses(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|c| String::from_utf8_lossy(c.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert!(merged.contains("\"name\":\"Read\""));
        assert!(merged.contains("\"partial_json\":\"{\\\"file_path\\\":\\\"/tmp/demo.py\\\",\\\"limit\\\":2000,\\\"offset\\\":0}"));
        assert!(!merged.contains("\\\"pages\\\":\\\"\\\""));
    }

    #[tokio::test]
    async fn test_streaming_read_tool_duplicate_start_preserves_buffered_args() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_read\",\"model\":\"gpt-5.5\"}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_read\",\"type\":\"function_call\",\"call_id\":\"call_read\",\"name\":\"Read\"}}\n\n",
            "event: response.function_call_arguments.delta\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_read\",\"delta\":\"{\\\"file_path\\\":\\\"/tmp/demo.py\\\",\\\"limit\\\":2000,\\\"offset\\\":0,\\\"pages\\\":\\\"\\\"}\"}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_read\",\"type\":\"function_call\",\"call_id\":\"call_read\",\"name\":\"Read\"}}\n\n",
            "event: response.function_call_arguments.done\n",
            "data: {\"type\":\"response.function_call_arguments.done\",\"item_id\":\"fc_read\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream_from_responses(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|c| String::from_utf8_lossy(c.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert_eq!(merged.matches("event: content_block_start").count(), 1);
        assert_eq!(merged.matches("event: content_block_stop").count(), 1);
        assert!(merged.contains("\"partial_json\":\"{\\\"file_path\\\":\\\"/tmp/demo.py\\\",\\\"limit\\\":2000,\\\"offset\\\":0}"));
        assert!(!merged.contains("\\\"pages\\\":\\\"\\\""));
    }

    #[tokio::test]
    async fn test_streaming_conversion_interleaved_tool_deltas_by_item_id() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_2\",\"model\":\"gpt-4o\"}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_1\",\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"first_tool\"}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_2\",\"type\":\"function_call\",\"call_id\":\"call_2\",\"name\":\"second_tool\"}}\n\n",
            "event: response.function_call_arguments.delta\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_2\",\"delta\":\"{\\\"b\\\":2}\"}\n\n",
            "event: response.function_call_arguments.delta\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"delta\":\"{\\\"a\\\":1}\"}\n\n",
            "event: response.function_call_arguments.done\n",
            "data: {\"type\":\"response.function_call_arguments.done\",\"item_id\":\"fc_1\"}\n\n",
            "event: response.function_call_arguments.done\n",
            "data: {\"type\":\"response.function_call_arguments.done\",\"item_id\":\"fc_2\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":8,\"output_tokens\":4}}}\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream_from_responses(upstream);
        let chunks: Vec<_> = converted.collect().await;
        let merged = chunks
            .into_iter()
            .map(|c| String::from_utf8_lossy(c.unwrap().as_ref()).to_string())
            .collect::<String>();

        let events: Vec<Value> = merged
            .split("\n\n")
            .filter_map(|block| {
                let data = block
                    .lines()
                    .find_map(|line| strip_sse_field(line, "data"))?;
                serde_json::from_str::<Value>(data).ok()
            })
            .collect();

        let mut tool_index_by_call: HashMap<String, u64> = HashMap::new();
        for event in &events {
            if event.get("type").and_then(|v| v.as_str()) == Some("content_block_start") {
                let cb = event.get("content_block");
                if cb.and_then(|v| v.get("type")).and_then(|v| v.as_str()) == Some("tool_use") {
                    if let (Some(call_id), Some(index)) = (
                        cb.and_then(|v| v.get("id")).and_then(|v| v.as_str()),
                        event.get("index").and_then(|v| v.as_u64()),
                    ) {
                        tool_index_by_call.insert(call_id.to_string(), index);
                    }
                }
            }
        }

        let delta_indices: Vec<u64> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_delta")
                    && event.pointer("/delta/type").and_then(|v| v.as_str())
                        == Some("input_json_delta")
            })
            .filter_map(|event| event.get("index").and_then(|v| v.as_u64()))
            .collect();

        assert_eq!(delta_indices.len(), 2);
        assert_eq!(delta_indices[0], *tool_index_by_call.get("call_2").unwrap());
        assert_eq!(delta_indices[1], *tool_index_by_call.get("call_1").unwrap());
        assert_ne!(
            tool_index_by_call.get("call_1"),
            tool_index_by_call.get("call_2")
        );
    }

    #[tokio::test]
    async fn test_streaming_tool_done_arguments_fallback_without_deltas() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_done\",\"model\":\"gpt-5.6\"}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"id\":\"fc_done\",\"type\":\"function_call\",\"call_id\":\"call_done\",\"name\":\"lookup\",\"arguments\":\"\"}}\n\n",
            "event: response.function_call_arguments.done\n",
            "data: {\"type\":\"response.function_call_arguments.done\",\"item_id\":\"fc_done\",\"output_index\":0,\"item\":{\"id\":\"fc_done\",\"type\":\"function_call\",\"arguments\":\"{\\\"q\\\":\\\"rust\\\"}\"}}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n"
        );
        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(input))]);
        let merged = create_anthropic_sse_stream_from_responses(upstream)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert!(merged.contains("\"partial_json\":\"{\\\"q\\\":\\\"rust\\\"}\""));
        assert_eq!(merged.matches("event: content_block_stop").count(), 1);
    }

    #[tokio::test]
    async fn test_official_reasoning_events_emit_signature_before_stop() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_reason\",\"model\":\"gpt-5.6\"}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"id\":\"rs_1\",\"type\":\"reasoning\",\"summary\":[]}}\n\n",
            "event: response.reasoning_summary_part.added\n",
            "data: {\"type\":\"response.reasoning_summary_part.added\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":0,\"part\":{\"type\":\"summary_text\",\"text\":\"\"}}\n\n",
            "event: response.reasoning_summary_text.delta\n",
            "data: {\"type\":\"response.reasoning_summary_text.delta\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":0,\"delta\":\"Need a tool.\"}\n\n",
            "event: response.reasoning_summary_text.done\n",
            "data: {\"type\":\"response.reasoning_summary_text.done\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":0,\"text\":\"Need a tool.\"}\n\n",
            "event: response.output_item.done\n",
            "data: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"id\":\"rs_1\",\"type\":\"reasoning\",\"summary\":[{\"type\":\"summary_text\",\"text\":\"Need a tool.\"}],\"encrypted_content\":\"opaque\"}}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n"
        );
        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(input))]);
        let merged = create_anthropic_sse_stream_from_responses(upstream)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert!(merged.contains("\"type\":\"thinking_delta\""));
        assert!(merged.contains("\"type\":\"signature_delta\""));
        let signature_position = merged.find("signature_delta").unwrap();
        let stop_position = merged.find("event: content_block_stop").unwrap();
        assert!(signature_position < stop_position);
        assert!(!merged[stop_position..].contains("content_block_delta"));
    }

    #[tokio::test]
    async fn test_streaming_reasoning_delta_emits_thinking_blocks() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_r\",\"model\":\"o3\",\"usage\":{\"input_tokens\":5,\"output_tokens\":0}}}\n\n",
            "event: response.reasoning.delta\n",
            "data: {\"type\":\"response.reasoning.delta\",\"delta\":\"Let me \"}\n\n",
            "event: response.reasoning.delta\n",
            "data: {\"type\":\"response.reasoning.delta\",\"delta\":\"think...\"}\n\n",
            "event: response.reasoning.done\n",
            "data: {\"type\":\"response.reasoning.done\"}\n\n",
            "event: response.content_part.added\n",
            "data: {\"type\":\"response.content_part.added\",\"part\":{\"type\":\"output_text\",\"text\":\"\"},\"output_index\":0,\"content_index\":0}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"42\",\"output_index\":0,\"content_index\":0}\n\n",
            "event: response.content_part.done\n",
            "data: {\"type\":\"response.content_part.done\",\"output_index\":0,\"content_index\":0}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":5,\"output_tokens\":10}}}\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream_from_responses(upstream);
        let chunks: Vec<_> = converted.collect().await;
        let merged = chunks
            .into_iter()
            .map(|c| String::from_utf8_lossy(c.unwrap().as_ref()).to_string())
            .collect::<String>();

        // Should contain thinking block start, thinking delta, and text content
        assert!(
            merged.contains("\"type\":\"thinking\""),
            "should emit thinking content_block_start"
        );
        assert!(
            merged.contains("\"type\":\"thinking_delta\""),
            "should emit thinking_delta"
        );
        assert!(
            merged.contains("\"thinking\":\"Let me \"")
                && merged.contains("\"thinking\":\"think...\""),
            "should contain both thinking deltas"
        );
        assert!(
            merged.contains("\"type\":\"text_delta\""),
            "should also emit text content"
        );
        assert!(
            merged.contains("\"text\":\"42\""),
            "should contain text delta"
        );
        assert!(merged.contains("\"stop_reason\":\"end_turn\""));

        let events: Vec<Value> = merged
            .split("\n\n")
            .filter_map(|block| {
                block
                    .lines()
                    .find_map(|line| line.strip_prefix("data: "))
                    .and_then(|data| serde_json::from_str(data).ok())
            })
            .collect();
        let thinking_starts: Vec<&Value> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(Value::as_str) == Some("content_block_start")
                    && event.pointer("/content_block/type").and_then(Value::as_str)
                        == Some("thinking")
            })
            .collect();
        assert_eq!(
            thinking_starts.len(),
            1,
            "keyless deltas must share one block"
        );
        let thinking_index = thinking_starts[0]
            .get("index")
            .and_then(Value::as_u64)
            .unwrap();
        let thinking_delta_indices: Vec<u64> = events
            .iter()
            .filter(|event| {
                event.pointer("/delta/type").and_then(Value::as_str) == Some("thinking_delta")
            })
            .filter_map(|event| event.get("index").and_then(Value::as_u64))
            .collect();
        assert_eq!(thinking_delta_indices, vec![thinking_index, thinking_index]);

        let stop_position = events
            .iter()
            .position(|event| {
                event.get("type").and_then(Value::as_str) == Some("content_block_stop")
                    && event.get("index").and_then(Value::as_u64) == Some(thinking_index)
            })
            .expect("legacy reasoning done must close the thinking block");
        let text_start_position = events
            .iter()
            .position(|event| {
                event.get("type").and_then(Value::as_str) == Some("content_block_start")
                    && event.pointer("/content_block/type").and_then(Value::as_str) == Some("text")
            })
            .expect("text block must start");
        assert!(stop_position < text_start_position);
    }

    #[tokio::test]
    async fn test_streaming_text_parts_are_merged_into_one_text_block() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_merge\",\"model\":\"gpt-5.4\",\"usage\":{\"input_tokens\":5,\"output_tokens\":0}}}\n\n",
            "event: response.content_part.added\n",
            "data: {\"type\":\"response.content_part.added\",\"part\":{\"type\":\"output_text\",\"text\":\"\"},\"output_index\":0,\"content_index\":0}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"你\",\"output_index\":0,\"content_index\":0}\n\n",
            "event: response.content_part.done\n",
            "data: {\"type\":\"response.content_part.done\",\"output_index\":0,\"content_index\":0}\n\n",
            "event: response.content_part.added\n",
            "data: {\"type\":\"response.content_part.added\",\"part\":{\"type\":\"output_text\",\"text\":\"\"},\"output_index\":0,\"content_index\":1}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"好\",\"output_index\":0,\"content_index\":1}\n\n",
            "event: response.content_part.done\n",
            "data: {\"type\":\"response.content_part.done\",\"output_index\":0,\"content_index\":1}\n\n",
            "event: response.output_text.done\n",
            "data: {\"type\":\"response.output_text.done\",\"output_index\":0,\"content_index\":1}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}}\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream_from_responses(upstream);
        let chunks: Vec<_> = converted.collect().await;
        let events: Vec<Value> = chunks
            .into_iter()
            .flat_map(|chunk| {
                let bytes = chunk.unwrap();
                let text = String::from_utf8_lossy(bytes.as_ref()).to_string();
                text.split("\n\n")
                    .filter_map(|block| {
                        block.lines().find_map(|line| {
                            strip_sse_field(line, "data")
                                .and_then(|payload| serde_json::from_str::<Value>(payload).ok())
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .collect();

        let text_starts = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_start")
                    && event
                        .pointer("/content_block/type")
                        .and_then(|v| v.as_str())
                        == Some("text")
            })
            .count();
        let text_stops = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_stop")
            })
            .count();
        let text_deltas: Vec<String> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_delta")
                    && event.pointer("/delta/type").and_then(|v| v.as_str()) == Some("text_delta")
            })
            .filter_map(|event| {
                event
                    .pointer("/delta/text")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string)
            })
            .collect();

        assert_eq!(text_starts, 1);
        assert_eq!(text_stops, 1);
        assert_eq!(text_deltas, vec!["你".to_string(), "好".to_string()]);
    }

    #[tokio::test]
    async fn test_streaming_responses_chinese_split_across_chunks_no_replacement_chars() {
        // Chinese text delta split across two TCP chunks.
        let full = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_cn\",\"model\":\"gpt-4o\",\"usage\":{\"input_tokens\":5,\"output_tokens\":0}}}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"你好世界\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":5,\"output_tokens\":4}}}\n\n"
        );
        let bytes = full.as_bytes();

        // Find "你" and split inside it
        let ni_start = bytes.windows(3).position(|w| w == "你".as_bytes()).unwrap();
        let split_point = ni_start + 2; // split after second byte of "你"

        let chunk1 = Bytes::from(bytes[..split_point].to_vec());
        let chunk2 = Bytes::from(bytes[split_point..].to_vec());

        let upstream = stream::iter(vec![
            Ok::<_, std::io::Error>(chunk1),
            Ok::<_, std::io::Error>(chunk2),
        ]);
        let converted = create_anthropic_sse_stream_from_responses(upstream);
        let chunks: Vec<_> = converted.collect().await;
        let merged = chunks
            .into_iter()
            .map(|c| String::from_utf8_lossy(c.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert!(
            merged.contains("你好世界"),
            "expected '你好世界' in output, got replacement chars (U+FFFD)"
        );
        assert!(
            !merged.contains('\u{FFFD}'),
            "output must not contain U+FFFD replacement characters"
        );
    }
}
