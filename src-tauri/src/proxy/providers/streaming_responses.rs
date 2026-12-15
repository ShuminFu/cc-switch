//! OpenAI Responses API 流式转换模块
//!
//! 实现 Responses API SSE → Anthropic SSE 格式转换。
//!
//! Responses API 使用命名事件 (named events) 的生命周期模型：
//! response.created → output_item.added → content_part.added →
//! output_text.delta → content_part.done → output_item.done → response.completed
//!
//! 与 Chat Completions 的 delta chunk 模型完全不同，需要独立的状态机处理。

use super::anthropic_sse::{build, error_event};
use super::reasoning_bridge::{encode_openai_reasoning_item, reasoning_summary_text};
use super::transform_responses::{
    build_anthropic_usage_from_responses, map_responses_stop_reason, responses_to_anthropic,
    sanitize_anthropic_tool_use_input_json,
};
#[cfg(test)]
use crate::proxy::sse::strip_sse_field;
use crate::proxy::sse::SseDecoder;
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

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
    let message = match responses_to_anthropic(body) {
        Ok(message) => message,
        Err(error) => return vec![error_event("response_transform_error", &error.to_string())],
    };

    let usage = message.get("usage").cloned().unwrap_or_else(|| json!({}));
    let mut start_usage = usage.clone();
    start_usage["output_tokens"] = json!(0);
    let mut events = vec![build::message_start(
        message.get("id").cloned().unwrap_or_else(|| json!("")),
        message.get("model").cloned().unwrap_or_else(|| json!("")),
        start_usage,
    )];

    if let Some(content) = message.get("content").and_then(Value::as_array) {
        for (index, block) in content.iter().enumerate() {
            events.extend(anthropic_block_events(index as u32, block));
        }
    }

    events.push(build::message_delta(
        message.get("stop_reason").cloned().unwrap_or(Value::Null),
        usage,
    ));
    events.push(build::message_stop());
    events
}

/// The start, delta and stop events of one complete Anthropic content block
/// (text, tool_use, thinking or redacted_thinking); other blocks yield none.
fn anthropic_block_events(index: u32, block: &Value) -> Vec<Bytes> {
    let mut events = Vec::with_capacity(4);
    match block.get("type").and_then(Value::as_str) {
        Some("text") => {
            events.push(build::text_block_start(index));
            if let Some(text) = block.get("text").and_then(Value::as_str) {
                if !text.is_empty() {
                    events.push(build::text_delta(index, text));
                }
            }
        }
        Some("tool_use") => {
            events.push(build::block_start(
                index,
                json!({
                    "type":"tool_use",
                    "id":block.get("id").cloned().unwrap_or_else(|| json!("")),
                    "name":block.get("name").cloned().unwrap_or_else(|| json!("")),
                    "input":{}
                }),
            ));
            let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
            events.push(build::input_json_delta(
                index,
                &serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_string()),
            ));
        }
        Some("thinking") => {
            events.push(build::thinking_block_start(index));
            if let Some(thinking) = block.get("thinking").and_then(Value::as_str) {
                if !thinking.is_empty() {
                    events.push(build::thinking_delta(index, thinking));
                }
            }
            if let Some(signature) = block.get("signature").and_then(Value::as_str) {
                if !signature.is_empty() {
                    events.push(build::signature_delta(index, signature));
                }
            }
        }
        Some("redacted_thinking") => {
            events.push(build::block_start(index, block.clone()));
        }
        _ => return events,
    }
    events.push(build::block_stop(index));
    events
}

/// Events that add `text` to the text block at `index`, opening it first if
/// it is not open yet.
fn text_delta_events(index: u32, text: &str, open_indices: &mut HashSet<u32>) -> Vec<Bytes> {
    let mut events = Vec::with_capacity(2);
    if open_indices.insert(index) {
        events.push(build::text_block_start(index));
    }
    events.push(build::text_delta(index, text));
    events
}

/// Keys of the message content part a text or refusal event belongs to, by
/// item id and by output index; `*` when the event names no content index and
/// `?` when it names neither (CCS-220).
fn text_part_keys(data: &Value) -> Vec<String> {
    let part = data
        .get("content_index")
        .and_then(Value::as_u64)
        .map_or_else(|| "*".to_string(), |index| index.to_string());
    let mut keys = Vec::with_capacity(2);
    if let Some(item_id) = data.get("item_id").and_then(Value::as_str) {
        keys.push(format!("{item_id}:{part}"));
    }
    if let Some(output_index) = data.get("output_index").and_then(Value::as_u64) {
        keys.push(format!("out:{output_index}:{part}"));
    }
    if keys.is_empty() {
        keys.push("?".to_string());
    }
    keys
}

/// The output_text/refusal texts of a finished message item whose parts were
/// never streamed as deltas or done events (CCS-220).
fn unstreamed_message_parts(data: &Value, emitted_parts: &HashSet<String>) -> Vec<String> {
    let Some(item) = data
        .get("item")
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("message"))
    else {
        return Vec::new();
    };
    let Some(content) = item.get("content").and_then(Value::as_array) else {
        return Vec::new();
    };
    let item_id = item
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| data.get("item_id").and_then(Value::as_str));
    let output_index = data.get("output_index").and_then(Value::as_u64);
    let streamed = |position: usize| {
        let mut keys = vec!["?".to_string()];
        for part in [position.to_string(), "*".to_string()] {
            if let Some(item_id) = item_id {
                keys.push(format!("{item_id}:{part}"));
            }
            if let Some(output_index) = output_index {
                keys.push(format!("out:{output_index}:{part}"));
            }
        }
        keys.iter().any(|key| emitted_parts.contains(key))
    };
    content
        .iter()
        .enumerate()
        .filter(|(position, _)| !streamed(*position))
        .filter_map(|(_, part)| match part.get("type").and_then(Value::as_str) {
            Some("output_text") => part.get("text").and_then(Value::as_str),
            Some("refusal") => part.get("refusal").and_then(Value::as_str),
            _ => None,
        })
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .collect()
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

/// The Responses → Anthropic conversion state (CCS-298): one upstream event
/// in, the Anthropic events it maps to out. The stream wrapper below only
/// buffers and decodes; this state can be driven without a runtime.
#[derive(Default)]
struct ResponsesToAnthropicState {
    message_id: Option<String>,
    current_model: Option<String>,
    has_sent_message_start: bool,
    has_tool_use: bool,
    next_content_index: u32,
    index_by_key: HashMap<String, u32>,
    open_indices: HashSet<u32>,
    fallback_open_index: Option<u32>,
    current_text_index: Option<u32>,
    /// Text blocks that received text (a delta, or the text of a done event).
    text_delta_seen: HashSet<u32>,
    /// Message content parts whose text was emitted ([`text_part_keys`]).
    text_parts_emitted: HashSet<String>,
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
    /// The Anthropic events for one upstream event. Every event after a
    /// terminal one is ignored; in particular no message_start is synthesized
    /// for a late delta a broken gateway sends after response.failed/error.
    fn on_event(&mut self, event_name: &str, data: &Value) -> Vec<Bytes> {
        if self.terminated {
            return Vec::new();
        }
        // Some gateways send a text part only on output_text.done or
        // refusal.done, without deltas (CCS-196, CCS-220) ...
        let done_only_text = self.done_only_text(event_name, data);
        // ... or only in output_item.done for the message (CCS-220).
        let unstreamed_parts = if event_name == "response.output_item.done" {
            unstreamed_message_parts(data, &self.text_parts_emitted)
        } else {
            Vec::new()
        };
        let mut events = Vec::new();
        if done_only_text.is_some()
            || !unstreamed_parts.is_empty()
            || matches!(
                event_name,
                "response.output_text.delta"
                    | "response.refusal.delta"
                    | "response.function_call_arguments.delta"
                    | "response.reasoning_summary_text.delta"
                    | "response.reasoning_text.delta"
                    | "response.reasoning.delta"
            )
        {
            self.has_substantive_output = true;
            events.extend(self.ensure_message_start());
        }

        match event_name {
            "response.created" => events.push(self.on_created(data)),
            "response.content_part.added" => events.extend(self.on_content_part_added(data)),
            "response.output_text.delta" | "response.refusal.delta" => {
                events.extend(self.on_text_delta(data))
            }
            "response.output_item.added" => events.extend(self.on_output_item_added(data)),
            "response.function_call_arguments.delta" => {
                events.extend(self.on_function_call_arguments_delta(data))
            }
            "response.function_call_arguments.done" => {
                events.extend(self.on_function_call_arguments_done(data))
            }
            "response.refusal.done" => events.extend(self.on_refusal_done(data, done_only_text)),
            // Official reasoning text events → thinking_delta;
            // response.reasoning.delta is kept as a compatibility alias.
            "response.reasoning_summary_text.delta"
            | "response.reasoning_text.delta"
            | "response.reasoning.delta" => events.extend(self.on_reasoning_delta(data)),
            "response.reasoning_summary_text.done" | "response.reasoning_text.done" => {
                events.extend(self.on_reasoning_text_done(data))
            }
            "response.reasoning.done" => events.extend(self.on_legacy_reasoning_done(data)),
            "response.completed" | "response.incomplete" => {
                events.extend(self.on_terminal(event_name, data))
            }
            "response.failed" | "error" => events.push(self.on_failure(event_name, data)),
            "response.output_text.done" => {
                events.extend(self.on_output_text_done(data, done_only_text))
            }
            "response.output_item.done" => {
                events.extend(self.on_output_item_done(data, unstreamed_parts))
            }
            // Lifecycle events without an Anthropic counterpart, listed so new
            // events trigger a match-completeness review; others are skipped.
            "response.content_part.done"
            | "response.reasoning_summary_part.added"
            | "response.reasoning_summary_part.done"
            | "response.in_progress" => {}
            _ => {}
        }
        events
    }

    /// The end of the upstream stream: a turn that never reached a terminal
    /// event ends as a max-token style incomplete turn when only text was
    /// output, or as an error when a tool or reasoning block is still open.
    fn on_eof(&mut self) -> Vec<Bytes> {
        if self.terminated {
            return Vec::new();
        }
        let has_open_tool = self.open_indices.iter().any(|index| {
            self.tool_name_by_index.contains_key(index)
                || self.tool_args_by_index.contains_key(index)
        });
        let has_open_reasoning = self.open_indices.iter().any(|index| {
            self.reasoning_item_by_index.contains_key(index)
                || self.reasoning_text_by_index.contains_key(index)
                || self.legacy_reasoning_index == Some(*index)
        });
        if !self.has_substantive_output || has_open_tool || has_open_reasoning {
            // A truncated tool/reasoning block cannot be safely finalized: tool
            // JSON may be partial and thinking may be missing its signature.
            return vec![error_event(
                "stream_truncated",
                "Responses upstream stream ended before a terminal event",
            )];
        }
        let mut events = self.close_open_blocks();
        events.extend(self.ensure_message_start());
        events.push(build::message_delta(
            "max_tokens",
            json!({"input_tokens": 0, "output_tokens": 0}),
        ));
        events.push(build::message_stop());
        events
    }

    /// A transport error from the upstream body.
    fn on_transport_error(&mut self, error: &str) -> Bytes {
        log::error!("Responses stream error: {error}");
        self.terminated = true;
        error_event("stream_error", &format!("Stream error: {error}"))
    }

    /// The whole body was one JSON document (the upstream ignored stream:true).
    fn on_json_document(&mut self, text: &str) -> Vec<Bytes> {
        self.terminated = true;
        match serde_json::from_str::<Value>(text) {
            Ok(body) => responses_json_to_anthropic_sse(body),
            Err(error) => vec![error_event(
                "response_parse_error",
                &format!("Invalid JSON response from Responses upstream: {error}"),
            )],
        }
    }

    fn done_only_text(&self, event_name: &str, data: &Value) -> Option<String> {
        match event_name {
            "response.output_text.done" => data.get("text"),
            "response.refusal.done" => data.get("refusal"),
            _ => None,
        }
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .filter(|_| match self.current_text_index {
            Some(index) => !self.text_delta_seen.contains(&index),
            None => !content_part_key(data).is_some_and(|key| self.index_by_key.contains_key(&key)),
        })
        .map(str::to_string)
    }

    fn ensure_message_start(&mut self) -> Option<Bytes> {
        if self.has_sent_message_start {
            return None;
        }
        self.has_sent_message_start = true;
        Some(build::message_start(
            super::ensure_message_id(&mut self.message_id),
            self.current_model.clone().unwrap_or_default(),
            json!({"input_tokens": 0, "output_tokens": 0}),
        ))
    }

    fn allocate_index(&mut self) -> u32 {
        let assigned = self.next_content_index;
        self.next_content_index += 1;
        assigned
    }

    fn index_for_key(&mut self, key: String) -> u32 {
        if let Some(existing) = self.index_by_key.get(&key).copied() {
            return existing;
        }
        let assigned = self.allocate_index();
        self.index_by_key.insert(key, assigned);
        assigned
    }

    /// The current text block, or the index of the part `data` names.
    fn text_index(&mut self, data: &Value) -> u32 {
        if let Some(index) = self.current_text_index {
            return index;
        }
        let index = resolve_content_index(
            data,
            &mut self.next_content_index,
            &mut self.index_by_key,
            &mut self.fallback_open_index,
        );
        self.current_text_index = Some(index);
        index
    }

    fn emit_text(&mut self, data: &Value, text: &str) -> Vec<Bytes> {
        let index = self.text_index(data);
        let events = text_delta_events(index, text, &mut self.open_indices);
        self.text_delta_seen.insert(index);
        self.text_parts_emitted.extend(text_part_keys(data));
        events
    }

    fn close_current_text(&mut self) -> Option<Bytes> {
        let index = self.current_text_index.take()?;
        if self.fallback_open_index == Some(index) {
            self.fallback_open_index = None;
        }
        self.open_indices
            .remove(&index)
            .then(|| build::block_stop(index))
    }

    fn close_open_blocks(&mut self) -> Vec<Bytes> {
        let mut remaining: Vec<u32> = self.open_indices.drain().collect();
        remaining.sort_unstable();
        remaining.into_iter().map(build::block_stop).collect()
    }

    fn tool_index(&self, data: &Value, item_id: Option<&str>) -> Option<u32> {
        item_id
            .and_then(|id| self.tool_index_by_item_id.get(id).copied())
            .or_else(|| {
                tool_item_key_from_event(data).and_then(|key| self.index_by_key.get(&key).copied())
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

    fn reasoning_index(&self, item_id: Option<&str>, item_key: Option<&String>) -> Option<u32> {
        item_id
            .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
            .or_else(|| item_key.and_then(|key| self.index_by_key.get(key).copied()))
            .or_else(|| {
                (item_id.is_none() && item_key.is_none())
                    .then_some(self.legacy_reasoning_index)
                    .flatten()
            })
    }

    fn open_thinking(&mut self, index: u32) -> Option<Bytes> {
        self.open_indices
            .insert(index)
            .then(|| build::thinking_block_start(index))
    }

    /// response.created → message_start with the upstream id, model and usage.
    fn on_created(&mut self, data: &Value) -> Bytes {
        let response_obj = response_object_from_event(data);
        if let Some(id) = response_obj.get("id").and_then(Value::as_str) {
            self.message_id = Some(id.to_string());
        }
        if let Some(model) = response_obj.get("model").and_then(Value::as_str) {
            self.current_model = Some(model.to_string());
        }
        self.has_sent_message_start = true;
        // A missing usage still yields a valid usage object, which the VS Code
        // extension needs.
        let start_usage = build_anthropic_usage_from_responses(Some(
            response_obj.get("usage").unwrap_or(&json!({})),
        ));
        log::debug!("[Claude/Responses] >>> Anthropic SSE: message_start");
        build::message_start(
            super::ensure_message_id(&mut self.message_id),
            self.current_model.clone().unwrap_or_default(),
            start_usage,
        )
    }

    /// response.content_part.added (text or refusal) → a text block start.
    fn on_content_part_added(&mut self, data: &Value) -> Vec<Bytes> {
        let mut events: Vec<Bytes> = self.ensure_message_start().into_iter().collect();
        let part_type = data
            .get("part")
            .and_then(|part| part.get("type"))
            .and_then(Value::as_str);
        if matches!(part_type, Some("output_text" | "refusal")) {
            let index = self.text_index(data);
            if self.open_indices.insert(index) {
                events.push(build::text_block_start(index));
            }
        }
        events
    }

    /// response.output_text.delta / response.refusal.delta → text_delta.
    fn on_text_delta(&mut self, data: &Value) -> Vec<Bytes> {
        match data.get("delta").and_then(Value::as_str) {
            Some(delta) => self.emit_text(data, delta),
            None => Vec::new(),
        }
    }

    /// response.output_item.added → a tool_use block start, or a reasoning
    /// item to track; message items start with content_part.added.
    fn on_output_item_added(&mut self, data: &Value) -> Vec<Bytes> {
        let Some(item) = data.get("item") else {
            return Vec::new();
        };
        match item.get("type").and_then(Value::as_str).unwrap_or("") {
            "function_call" => self.on_function_call_added(data, item),
            "reasoning" => self.on_reasoning_added(data, item),
            _ => Vec::new(),
        }
    }

    fn on_function_call_added(&mut self, data: &Value, item: &Value) -> Vec<Bytes> {
        self.has_tool_use = true;
        self.has_substantive_output = true;
        let mut events: Vec<Bytes> = self.close_current_text().into_iter().collect();
        events.extend(self.ensure_message_start());

        let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
        let index = match tool_item_key_from_added(data, item) {
            Some(key) => self.index_for_key(key),
            None => self.allocate_index(),
        };
        if let Some(item_id) = item
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| data.get("item_id").and_then(Value::as_str))
        {
            self.tool_index_by_item_id
                .insert(item_id.to_string(), index);
        }
        self.tool_name_by_index.insert(index, name.to_string());
        self.last_tool_index = Some(index);
        if self.open_indices.contains(&index) {
            return events;
        }
        self.tool_args_by_index.insert(index, String::new());
        events.push(build::tool_use_block_start(index, call_id, name));
        self.open_indices.insert(index);
        events
    }

    fn on_reasoning_added(&mut self, data: &Value, item: &Value) -> Vec<Bytes> {
        let events: Vec<Bytes> = self.ensure_message_start().into_iter().collect();
        let index = match reasoning_item_key(data, Some(item)) {
            Some(key) => self.index_for_key(key),
            None => self.allocate_index(),
        };
        if let Some(item_id) = item
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| data.get("item_id").and_then(Value::as_str))
        {
            self.reasoning_index_by_item_id
                .insert(item_id.to_string(), index);
        }
        self.reasoning_item_by_index.insert(index, item.clone());
        self.reasoning_text_by_index.entry(index).or_default();
        events
    }

    /// response.function_call_arguments.delta → input_json_delta (held back
    /// for Read, whose arguments are sanitized when they are complete).
    fn on_function_call_arguments_delta(&mut self, data: &Value) -> Vec<Bytes> {
        let Some(delta) = data.get("delta").and_then(Value::as_str) else {
            return Vec::new();
        };
        self.has_tool_use = true;
        let item_id = data.get("item_id").and_then(Value::as_str);
        let index = match self.tool_index(data, item_id) {
            Some(index) => index,
            None => self.allocate_index(),
        };
        if let Some(id) = item_id {
            self.tool_index_by_item_id.insert(id.to_string(), index);
        }
        if let Some(name) = data.get("name").and_then(Value::as_str) {
            self.tool_name_by_index.insert(index, name.to_string());
        } else {
            self.tool_name_by_index.entry(index).or_default();
        }
        self.last_tool_index = Some(index);

        let mut events = Vec::new();
        if !self.open_indices.contains(&index) {
            let call_id = data
                .get("call_id")
                .and_then(Value::as_str)
                .or(item_id)
                .unwrap_or("");
            let name = data.get("name").and_then(Value::as_str).unwrap_or("");
            events.push(build::tool_use_block_start(index, call_id, name));
            self.open_indices.insert(index);
        }
        self.tool_args_by_index
            .entry(index)
            .or_default()
            .push_str(delta);
        self.tool_had_delta.insert(index);
        if self.tool_name_by_index.get(&index).map(String::as_str) != Some("Read") {
            events.push(build::input_json_delta(index, delta));
        }
        events
    }

    /// response.function_call_arguments.done → content_block_stop, after the
    /// sanitized Read arguments or arguments a gateway sent only here.
    fn on_function_call_arguments_done(&mut self, data: &Value) -> Vec<Bytes> {
        self.has_tool_use = true;
        let item_id = data.get("item_id").and_then(Value::as_str);
        let Some(index) = self.tool_index(data, item_id) else {
            return Vec::new();
        };
        if !self.open_indices.remove(&index) {
            return Vec::new();
        }
        let done_arguments = data
            .get("arguments")
            .or_else(|| data.pointer("/item/arguments"))
            .and_then(Value::as_str);
        let mut events = Vec::new();
        if self.tool_name_by_index.get(&index).map(String::as_str) == Some("Read") {
            let raw = done_arguments.map(str::to_string).unwrap_or_else(|| {
                self.tool_args_by_index
                    .get(&index)
                    .cloned()
                    .unwrap_or_default()
            });
            let sanitized = sanitize_anthropic_tool_use_input_json("Read", &raw);
            if !sanitized.is_empty() {
                events.push(build::input_json_delta(index, &sanitized));
            }
        } else if !self.tool_had_delta.contains(&index) {
            // Some compatible gateways skip delta events and only provide the
            // complete arguments on the done event.
            if let Some(arguments) = done_arguments.filter(|value| !value.is_empty()) {
                events.push(build::input_json_delta(index, arguments));
            }
        }
        events.push(build::block_stop(index));
        self.forget_tool(index, item_id);
        events
    }

    /// response.refusal.done → the done-only refusal text, then the block stop.
    fn on_refusal_done(&mut self, data: &Value, done_only_text: Option<String>) -> Vec<Bytes> {
        let mut events = match done_only_text {
            Some(text) => self.emit_text(data, &text),
            None => Vec::new(),
        };
        let index = self
            .current_text_index
            .take()
            .or_else(|| match content_part_key(data) {
                Some(key) => self.index_by_key.get(&key).copied(),
                None => self.fallback_open_index,
            });
        if let Some(index) = index {
            if !self.open_indices.remove(&index) {
                return events;
            }
            events.push(build::block_stop(index));
            if self.fallback_open_index == Some(index) {
                self.fallback_open_index = None;
            }
        }
        events
    }

    fn on_reasoning_delta(&mut self, data: &Value) -> Vec<Bytes> {
        let Some(delta) = data
            .get("delta")
            .or_else(|| data.get("text"))
            .and_then(Value::as_str)
        else {
            return Vec::new();
        };
        let mut events: Vec<Bytes> = self.close_current_text().into_iter().collect();
        let item_id = data.get("item_id").and_then(Value::as_str);
        let item_key = reasoning_item_key(data, None);
        let index = match self.reasoning_index(item_id, item_key.as_ref()) {
            Some(index) => index,
            None => {
                let is_keyless = item_id.is_none() && item_key.is_none();
                let assigned = self.allocate_index();
                if let Some(key) = item_key {
                    self.index_by_key.insert(key, assigned);
                }
                if let Some(id) = item_id {
                    self.reasoning_index_by_item_id
                        .insert(id.to_string(), assigned);
                } else if is_keyless {
                    self.legacy_reasoning_index = Some(assigned);
                }
                assigned
            }
        };
        events.extend(self.open_thinking(index));
        self.reasoning_text_by_index
            .entry(index)
            .or_default()
            .push_str(delta);
        events.push(build::thinking_delta(index, delta));
        events
    }

    /// Official done events carry the complete visible text: emit it when a
    /// gateway omitted the deltas. The block stays open until
    /// output_item.done supplies encrypted_content.
    fn on_reasoning_text_done(&mut self, data: &Value) -> Vec<Bytes> {
        let item_id = data.get("item_id").and_then(Value::as_str);
        let item_key = reasoning_item_key(data, None);
        let Some(index) = self.reasoning_index(item_id, item_key.as_ref()) else {
            return Vec::new();
        };
        let already_emitted = self
            .reasoning_text_by_index
            .get(&index)
            .is_some_and(|value| !value.is_empty());
        let text = data
            .get("text")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty());
        let (false, Some(text)) = (already_emitted, text) else {
            return Vec::new();
        };
        let mut events: Vec<Bytes> = self.open_thinking(index).into_iter().collect();
        self.reasoning_text_by_index
            .entry(index)
            .or_default()
            .push_str(text);
        events.push(build::thinking_delta(index, text));
        events
    }

    /// Legacy gateways do not emit output_item.done, so their non-standard
    /// response.reasoning.done closes the block.
    fn on_legacy_reasoning_done(&mut self, data: &Value) -> Vec<Bytes> {
        let item_id = data.get("item_id").and_then(Value::as_str);
        let item_key = reasoning_item_key(data, None);
        let Some(index) = self.reasoning_index(item_id, item_key.as_ref()) else {
            return Vec::new();
        };
        if self.legacy_reasoning_index == Some(index) {
            self.legacy_reasoning_index = None;
        }
        self.open_indices
            .remove(&index)
            .then(|| build::block_stop(index))
            .into_iter()
            .collect()
    }

    /// response.completed / response.incomplete → message_delta + message_stop,
    /// or an error for a terminal response that failed.
    fn on_terminal(&mut self, event_name: &str, data: &Value) -> Vec<Bytes> {
        let response_obj = response_object_from_event(data);
        if matches!(
            response_obj.get("status").and_then(Value::as_str),
            Some("failed" | "cancelled")
        ) || response_obj
            .get("error")
            .is_some_and(|error| !error.is_null())
        {
            let (message, error_type) = responses_error_details(
                data,
                "Responses upstream returned a failed terminal response",
            );
            self.terminated = true;
            return vec![error_event(&error_type, &message)];
        }
        let mut events = Vec::new();
        if !self.has_sent_message_start {
            if let Some(id) = response_obj.get("id").and_then(Value::as_str) {
                self.message_id = Some(id.to_string());
            }
            if let Some(model) = response_obj.get("model").and_then(Value::as_str) {
                self.current_model = Some(model.to_string());
            }
            events.extend(self.ensure_message_start());
        }
        // A stream that emitted no content block at all (the gateway put
        // everything in the terminal response): rebuild the blocks from
        // response.output (CCS-220).
        if self.next_content_index == 0 {
            let rebuilt = responses_to_anthropic(response_obj.clone())
                .ok()
                .and_then(|message| message.get("content").cloned())
                .and_then(|content| match content {
                    Value::Array(blocks) => Some(blocks),
                    _ => None,
                })
                .unwrap_or_default();
            for block in &rebuilt {
                let index = self.allocate_index();
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    self.has_tool_use = true;
                }
                events.extend(anthropic_block_events(index, block));
            }
        }
        let terminal_status =
            response_obj
                .get("status")
                .and_then(Value::as_str)
                .or(match event_name {
                    "response.incomplete" => Some("incomplete"),
                    "response.completed" => Some("completed"),
                    _ => None,
                });
        let stop_reason = map_responses_stop_reason(
            terminal_status,
            self.has_tool_use,
            response_obj
                .pointer("/incomplete_details/reason")
                .and_then(Value::as_str),
        );
        // Best effort: close any dangling blocks before message_delta.
        events.extend(self.close_open_blocks());
        self.fallback_open_index = None;
        let usage_json = build_anthropic_usage_from_responses(Some(
            response_obj.get("usage").unwrap_or(&json!({})),
        ));
        log::debug!("[Claude/Responses] >>> Anthropic SSE: message_delta");
        events.push(build::message_delta(stop_reason, usage_json));
        log::debug!("[Claude/Responses] >>> Anthropic SSE: message_stop");
        events.push(build::message_stop());
        self.terminated = true;
        events
    }

    /// Semantic failures can come inside an HTTP 2xx SSE: keep the upstream
    /// details instead of silently ending.
    fn on_failure(&mut self, event_name: &str, data: &Value) -> Bytes {
        let (message, error_type) = responses_error_details(
            data,
            if event_name == "response.failed" {
                "Responses upstream reported response.failed"
            } else {
                "Responses upstream emitted an error event"
            },
        );
        self.terminated = true;
        error_event(&error_type, &message)
    }

    /// response.output_text.done → the done-only text, then the block stop.
    fn on_output_text_done(&mut self, data: &Value, done_only_text: Option<String>) -> Vec<Bytes> {
        let mut events = match done_only_text {
            Some(text) => self.emit_text(data, &text),
            None => Vec::new(),
        };
        events.extend(self.close_current_text());
        events
    }

    fn on_output_item_done(&mut self, data: &Value, unstreamed_parts: Vec<String>) -> Vec<Bytes> {
        let Some(item) = data.get("item") else {
            return Vec::new();
        };
        match item.get("type").and_then(Value::as_str) {
            Some("function_call") => self.on_function_call_done(data, item),
            Some("reasoning") => self.on_reasoning_item_done(data, item),
            Some("message") => self.on_message_item_done(unstreamed_parts),
            _ => Vec::new(),
        }
    }

    fn on_function_call_done(&mut self, data: &Value, item: &Value) -> Vec<Bytes> {
        self.has_tool_use = true;
        let item_id = item
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| data.get("item_id").and_then(Value::as_str));
        let Some(index) = self
            .tool_index(data, item_id)
            .filter(|index| self.open_indices.contains(index))
        else {
            return Vec::new();
        };
        let mut events = Vec::new();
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
                events.push(build::input_json_delta(index, &arguments));
            }
        }
        self.open_indices.remove(&index);
        events.push(build::block_stop(index));
        self.forget_tool(index, item_id);
        events
    }

    fn on_reasoning_item_done(&mut self, data: &Value, item: &Value) -> Vec<Bytes> {
        let item_id = item
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| data.get("item_id").and_then(Value::as_str));
        let known = item_id
            .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
            .or_else(|| {
                reasoning_item_key(data, Some(item))
                    .and_then(|key| self.index_by_key.get(&key).copied())
            });
        let index = match known {
            Some(index) => index,
            None => self.allocate_index(),
        };
        self.reasoning_item_by_index.insert(index, item.clone());

        let final_item = self
            .reasoning_item_by_index
            .get(&index)
            .cloned()
            .unwrap_or_else(|| item.clone());
        let full_text = reasoning_summary_text(&final_item);
        let emitted_text = self
            .reasoning_text_by_index
            .get(&index)
            .cloned()
            .unwrap_or_default();
        let mut events = Vec::new();
        if emitted_text.is_empty() && !full_text.is_empty() {
            events.push(build::thinking_block_start(index));
            self.open_indices.insert(index);
            events.push(build::thinking_delta(index, &full_text));
        }

        let encrypted = final_item
            .get("encrypted_content")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty());
        if let Some(envelope) = encrypted
            .then(|| encode_openai_reasoning_item(&final_item))
            .flatten()
        {
            if self.open_indices.contains(&index) {
                events.push(build::signature_delta(index, &envelope));
            } else {
                events.push(build::redacted_thinking_block_start(index, &envelope));
                self.open_indices.insert(index);
            }
        }
        if self.open_indices.remove(&index) {
            events.push(build::block_stop(index));
        }
        if let Some(id) = item_id {
            self.reasoning_index_by_item_id.remove(id);
        }
        self.reasoning_item_by_index.remove(&index);
        self.reasoning_text_by_index.remove(&index);
        events
    }

    /// Parts sent only in the message's output_item.done, never as deltas or
    /// done events (CCS-220). An empty text block opened for this message
    /// takes the first one.
    fn on_message_item_done(&mut self, unstreamed_parts: Vec<String>) -> Vec<Bytes> {
        let mut events = Vec::new();
        for text in unstreamed_parts {
            let reusable = self.current_text_index.filter(|index| {
                self.open_indices.contains(index) && !self.text_delta_seen.contains(index)
            });
            let index = match reusable {
                Some(index) => index,
                None => self.allocate_index(),
            };
            events.extend(text_delta_events(index, &text, &mut self.open_indices));
            self.text_delta_seen.insert(index);
            self.open_indices.remove(&index);
            events.push(build::block_stop(index));
            if self.current_text_index == Some(index) {
                self.current_text_index = None;
            }
            if self.fallback_open_index == Some(index) {
                self.fallback_open_index = None;
            }
        }
        events
    }
}

/// 创建从 Responses API SSE 到 Anthropic SSE 的转换流：只负责缓冲与 SSE 解码，
/// 事件映射由 [`ResponsesToAnthropicState`] 完成（CCS-298）。
pub fn create_anthropic_sse_stream_from_responses<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    let converted = async_stream::stream! {
        let mut decoder = SseDecoder::new();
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
                    yield Ok(state.on_transport_error(&e.to_string()));
                    break;
                }
            };
            decoder.push(&bytes);

            // A few compatible gateways ignore stream:true and return one JSON
            // document. Hold it intact until EOF, including any pretty-printed
            // blank lines that would otherwise look like SSE separators.
            let looks_like_json = matches!(
                decoder
                    .pending()
                    .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
                    .as_bytes()
                    .first(),
                Some(b'{') | Some(b'[')
            );
            if looks_like_json {
                if is_eof {
                    for event in state.on_json_document(decoder.take_remaining().trim()) {
                        yield Ok(event);
                    }
                }
                continue;
            }

            if is_eof && !decoder.pending().trim().is_empty() {
                decoder.push_str("\n\n");
            }
            while let Some(sse_event) = decoder.next_event() {
                let Some(data_str) = sse_event.data() else {
                    continue;
                };
                let Ok(data) = serde_json::from_str::<Value>(&data_str) else {
                    continue;
                };
                // Official streams name the SSE event and repeat it as `type`;
                // gateways that omit the `event:` line fall back to the type.
                let event_name = sse_event.name(&data);
                log::debug!("[Claude/Responses] <<< SSE event: {event_name}");
                for event in state.on_event(event_name, &data) {
                    yield Ok(event);
                }
            }
        }

        for event in state.on_eof() {
            yield Ok(event);
        }
    };
    #[cfg(test)]
    let converted = super::anthropic_sse::check_anthropic_sse_stream(converted);
    converted
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream;
    use futures::StreamExt;
    use std::collections::HashMap;

    // Every converted stream in these tests is checked against the Anthropic
    // streaming contract (CCS-196).
    fn create_anthropic_sse_stream_from_responses<E: std::error::Error + Send + 'static>(
        stream: impl futures::Stream<Item = Result<Bytes, E>> + Send + 'static,
    ) -> impl futures::Stream<Item = Result<Bytes, std::io::Error>> + Send {
        crate::proxy::providers::sse_contract::checked_stream(
            super::create_anthropic_sse_stream_from_responses(stream),
            crate::proxy::providers::sse_contract::assert_anthropic_stream_contract,
        )
    }

    /// The event names of Anthropic SSE frames, in order.
    fn event_names(frames: &[Bytes]) -> Vec<String> {
        frames
            .iter()
            .map(|frame| {
                std::str::from_utf8(frame)
                    .unwrap()
                    .lines()
                    .find_map(|line| line.strip_prefix("event: "))
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    // CCS-298: the conversion state is driven directly, without a runtime.
    #[test]
    fn state_maps_a_text_turn_without_a_runtime() {
        let mut state = ResponsesToAnthropicState::default();
        let mut frames = Vec::new();
        for (name, data) in [
            (
                "response.created",
                json!({"response": {"id": "resp_1", "model": "gpt-5"}}),
            ),
            (
                "response.output_text.delta",
                json!({"item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": "Hi"}),
            ),
            (
                "response.output_text.done",
                json!({"item_id": "msg_1", "output_index": 0, "content_index": 0, "text": "Hi"}),
            ),
            (
                "response.completed",
                json!({"response": {"status": "completed", "usage": {"input_tokens": 3, "output_tokens": 1}}}),
            ),
        ] {
            frames.extend(state.on_event(name, &data));
        }
        frames.extend(state.on_eof());
        assert_eq!(
            event_names(&frames),
            [
                "message_start",
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "message_delta",
                "message_stop"
            ]
        );
        assert!(std::str::from_utf8(&frames[2])
            .unwrap()
            .contains(r#""text":"Hi""#));
        assert!(
            state
                .on_event("response.output_text.delta", &json!({"delta": "late"}))
                .is_empty(),
            "nothing follows the terminal event"
        );
    }

    #[test]
    fn state_fails_a_tool_call_cut_off_at_eof() {
        let mut state = ResponsesToAnthropicState::default();
        let mut frames = state.on_event(
            "response.output_item.added",
            &json!({"output_index": 0, "item": {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "shell"}}),
        );
        frames.extend(state.on_event(
            "response.function_call_arguments.delta",
            &json!({"item_id": "fc_1", "delta": "{\"cmd\""}),
        ));
        frames.extend(state.on_eof());
        assert_eq!(
            event_names(&frames),
            [
                "message_start",
                "content_block_start",
                "content_block_delta",
                "error"
            ]
        );
        assert!(std::str::from_utf8(frames.last().unwrap())
            .unwrap()
            .contains("stream_truncated"));
    }

    #[test]
    fn state_turns_a_transport_error_into_one_error_event() {
        let mut state = ResponsesToAnthropicState::default();
        let frame = state.on_transport_error("connection reset");
        assert!(std::str::from_utf8(&frame)
            .unwrap()
            .contains("Stream error: connection reset"));
        assert!(state.on_eof().is_empty());
    }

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
            Some("refusal")
        );
    }

    /// CCS-218: a content-filtered stream ends as a refusal.
    #[tokio::test]
    async fn test_response_incomplete_content_filter_is_refusal() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5\"}}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"Partial\"}\n\n",
            "event: response.incomplete\n",
            "data: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"content_filter\"},\"usage\":{\"input_tokens\":10,\"output_tokens\":3}}}\n\n"
        );

        let merged = convert_stream_text(input).await;
        assert!(merged.contains("\"stop_reason\":\"refusal\""), "{merged}");
        assert!(merged.contains("event: message_stop"));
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

    #[tokio::test]
    async fn test_missing_response_id_synthesizes_message_id() {
        let input = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"model\":\"gpt-4o\"}}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n"
        );
        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let merged = create_anthropic_sse_stream_from_responses(upstream)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .map(|c| String::from_utf8_lossy(c.unwrap().as_ref()).to_string())
            .collect::<String>();

        assert!(merged.contains("\"type\":\"message_start\""));
        assert!(merged.contains("\"id\":\"msg_"), "{merged}");
        assert!(!merged.contains("\"id\":\"\""), "{merged}");
    }

    // ==================== contract fixtures (CCS-196) ====================

    /// Render Responses events (`{"type": ...}` objects) as an SSE body.
    fn responses_sse(events: &[serde_json::Value]) -> String {
        events
            .iter()
            .map(|event| {
                format!(
                    "event: {}\ndata: {event}\n\n",
                    event["type"].as_str().unwrap()
                )
            })
            .collect()
    }

    fn created() -> serde_json::Value {
        serde_json::json!({"type": "response.created", "response": {"id": "resp_fx", "model": "gpt"}})
    }

    fn completed(output: serde_json::Value, usage: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "type": "response.completed",
            "response": {"id": "resp_fx", "status": "completed", "output": output, "usage": usage}
        })
    }

    async fn convert_events(
        events: &[serde_json::Value],
    ) -> Vec<crate::proxy::providers::sse_contract::SseEvent> {
        crate::proxy::providers::sse_contract::parse_events(
            &convert_stream_text(responses_sse(events)).await,
        )
    }

    fn block_types(events: &[crate::proxy::providers::sse_contract::SseEvent]) -> Vec<String> {
        events
            .iter()
            .filter(|event| event.name == "content_block_start")
            .map(|event| {
                event.data["content_block"]["type"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect()
    }

    #[tokio::test]
    async fn fixture_done_only_text_becomes_one_text_block() {
        use serde_json::json;
        let message = json!({"id": "msg_1", "type": "message", "role": "assistant",
            "content": [{"type": "output_text", "text": "only done"}]});
        let events = convert_events(&[
            created(),
            json!({"type": "response.output_item.added", "output_index": 0,
                "item": {"id": "msg_1", "type": "message", "role": "assistant", "content": []}}),
            json!({"type": "response.output_text.done", "item_id": "msg_1", "output_index": 0,
                "content_index": 0, "text": "only done"}),
            json!({"type": "response.output_item.done", "output_index": 0, "item": message}),
            completed(
                json!([message]),
                json!({"input_tokens": 1, "output_tokens": 1}),
            ),
        ])
        .await;
        assert_eq!(block_types(&events), ["text"]);
        let text: String = events
            .iter()
            .filter_map(|event| event.data.pointer("/delta/text").and_then(|v| v.as_str()))
            .collect();
        assert_eq!(text, "only done");
    }

    fn streamed_text(events: &[crate::proxy::providers::sse_contract::SseEvent]) -> String {
        events
            .iter()
            .filter_map(|event| event.data.pointer("/delta/text").and_then(|v| v.as_str()))
            .collect()
    }

    fn stop_reason(events: &[crate::proxy::providers::sse_contract::SseEvent]) -> Value {
        events
            .iter()
            .find(|event| event.name == "message_delta")
            .map(|event| event.data["delta"]["stop_reason"].clone())
            .expect("message_delta")
    }

    fn message_added() -> Value {
        json!({"type": "response.output_item.added", "output_index": 0,
            "item": {"id": "msg_1", "type": "message", "role": "assistant", "content": []}})
    }

    fn usage() -> Value {
        json!({"input_tokens": 1, "output_tokens": 1})
    }

    /// CCS-220: a refusal sent only on refusal.done reaches the client, with or
    /// without an opened content part, and the stop reason is unchanged.
    #[tokio::test]
    async fn fixture_refusal_only_done_becomes_one_text_block() {
        let message = json!({"id": "msg_1", "type": "message", "role": "assistant",
            "content": [{"type": "refusal", "refusal": "I can't help with that."}]});
        let refusal_done = json!({"type": "response.refusal.done", "item_id": "msg_1",
            "output_index": 0, "content_index": 0, "refusal": "I can't help with that."});
        let item_done =
            json!({"type": "response.output_item.done", "output_index": 0, "item": message});
        let part_added = json!({"type": "response.content_part.added", "item_id": "msg_1",
            "output_index": 0, "content_index": 0, "part": {"type": "refusal", "refusal": ""}});
        for with_part in [false, true] {
            let mut events = vec![created(), message_added()];
            if with_part {
                events.push(part_added.clone());
            }
            events.extend([
                refusal_done.clone(),
                item_done.clone(),
                completed(json!([message]), usage()),
            ]);
            let events = convert_events(&events).await;
            assert_eq!(block_types(&events), ["text"], "with_part={with_part}");
            assert_eq!(streamed_text(&events), "I can't help with that.");
            assert_eq!(stop_reason(&events), "end_turn");
        }
    }

    /// CCS-220: a message sent only as output_item.done becomes one text block.
    #[tokio::test]
    async fn fixture_item_only_message_becomes_one_text_block() {
        let message = json!({"id": "msg_1", "type": "message", "role": "assistant",
            "content": [{"type": "output_text", "text": "Hello", "annotations": []}]});
        let events = convert_events(&[
            created(),
            message_added(),
            json!({"type": "response.output_item.done", "output_index": 0, "item": message}),
            completed(json!([message]), usage()),
        ])
        .await;
        assert_eq!(block_types(&events), ["text"]);
        assert_eq!(streamed_text(&events), "Hello");
        assert_eq!(stop_reason(&events), "end_turn");
    }

    /// CCS-220: a stream that put all content in response.completed is rebuilt
    /// from response.output, tool calls included.
    #[tokio::test]
    async fn fixture_terminal_only_output_is_rebuilt() {
        let output = json!([
            {"id": "msg_1", "type": "message", "role": "assistant",
             "content": [{"type": "output_text", "text": "Reading it.", "annotations": []}]},
            {"id": "fc_1", "type": "function_call", "call_id": "call_1", "name": "read_file",
             "arguments": "{\"path\":\"a.txt\"}"}
        ]);
        let events = convert_events(&[created(), completed(output, usage())]).await;
        assert_eq!(block_types(&events), ["text", "tool_use"]);
        assert_eq!(streamed_text(&events), "Reading it.");
        assert_eq!(stop_reason(&events), "tool_use");
    }

    /// CCS-220: text streamed as deltas is not repeated by the done events that
    /// carry it again (output_text.done, refusal.done, output_item.done).
    #[tokio::test]
    async fn fixture_deltas_plus_done_events_do_not_duplicate_text() {
        let message = json!({"id": "msg_1", "type": "message", "role": "assistant",
            "content": [{"type": "output_text", "text": "Hello", "annotations": []}]});
        let events = convert_events(&[
            created(),
            message_added(),
            json!({"type": "response.content_part.added", "item_id": "msg_1", "output_index": 0,
                "content_index": 0, "part": {"type": "output_text", "text": ""}}),
            json!({"type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0,
                "content_index": 0, "delta": "Hel"}),
            json!({"type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0,
                "content_index": 0, "delta": "lo"}),
            json!({"type": "response.output_text.done", "item_id": "msg_1", "output_index": 0,
                "content_index": 0, "text": "Hello"}),
            json!({"type": "response.content_part.done", "item_id": "msg_1", "output_index": 0,
                "content_index": 0, "part": {"type": "output_text", "text": "Hello"}}),
            json!({"type": "response.output_item.done", "output_index": 0, "item": message}),
            completed(json!([message]), usage()),
        ])
        .await;
        assert_eq!(block_types(&events), ["text"]);
        assert_eq!(streamed_text(&events), "Hello");

        // Deltas without part coordinates still count for the whole message.
        let refusal = json!({"id": "msg_1", "type": "message", "role": "assistant",
            "content": [{"type": "refusal", "refusal": "No."}]});
        let events = convert_events(&[
            created(),
            message_added(),
            json!({"type": "response.refusal.delta", "delta": "No."}),
            json!({"type": "response.refusal.done", "refusal": "No."}),
            json!({"type": "response.output_item.done", "output_index": 0, "item": refusal}),
            completed(json!([refusal]), usage()),
        ])
        .await;
        assert_eq!(block_types(&events), ["text"]);
        assert_eq!(streamed_text(&events), "No.");
    }

    #[tokio::test]
    async fn fixture_unsigned_reasoning_without_encrypted_content_is_closed() {
        use serde_json::json;
        let reasoning = json!({"id": "rs_1", "type": "reasoning",
            "summary": [{"type": "summary_text", "text": "think"}]});
        let events = convert_events(&[
            created(),
            json!({"type": "response.output_item.added", "output_index": 0,
                "item": {"id": "rs_1", "type": "reasoning", "summary": []}}),
            json!({"type": "response.reasoning_summary_text.delta", "item_id": "rs_1",
                "output_index": 0, "summary_index": 0, "delta": "think"}),
            json!({"type": "response.output_item.done", "output_index": 0, "item": reasoning}),
            completed(
                json!([reasoning]),
                json!({"input_tokens": 1, "output_tokens": 1}),
            ),
        ])
        .await;
        assert!(events.iter().any(|event| event.name == "message_stop"));
    }

    #[tokio::test]
    async fn fixture_cache_token_usage_is_split_out_of_input_tokens() {
        use serde_json::json;
        let events = convert_events(&[
            created(),
            completed(
                json!([]),
                json!({"input_tokens": 100, "output_tokens": 7,
                    "input_tokens_details": {"cached_tokens": 60}}),
            ),
        ])
        .await;
        let usage = events
            .iter()
            .find(|event| event.name == "message_delta")
            .map(|event| event.data["usage"].clone())
            .expect("message_delta carries usage");
        assert_eq!(usage["cache_read_input_tokens"], 60, "{usage}");
        assert_eq!(usage["input_tokens"], 40, "{usage}");
        assert_eq!(usage["output_tokens"], 7, "{usage}");
    }

    #[tokio::test]
    async fn fixture_transport_error_ends_with_a_single_error() {
        let first = responses_sse(&[
            created(),
            serde_json::json!({"type": "response.output_text.delta", "item_id": "msg_1",
                "output_index": 0, "delta": "par"}),
        ]);
        let upstream = stream::iter(vec![
            Ok(Bytes::from(first)),
            Err(std::io::Error::other("connection reset")),
        ]);
        let output: String = create_anthropic_sse_stream_from_responses(upstream)
            .filter_map(|chunk| async move { chunk.ok() })
            .map(|chunk| String::from_utf8_lossy(&chunk).to_string())
            .collect()
            .await;
        let events =
            crate::proxy::providers::sse_contract::assert_anthropic_stream_contract(&output);
        assert_eq!(events.last().unwrap().name, "error", "{output}");
    }
}
