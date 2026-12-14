//! OpenAI Chat Completions SSE → OpenAI Responses SSE conversion.

use super::codex_responses_sse as sse;
use super::{
    codex_chat_common::{error_event_message, extract_reasoning_field_text},
    transform_codex_chat::{
        chat_error_to_response_error, chat_usage_to_responses_usage,
        custom_tool_input_from_chat_arguments, response_id_from_chat_id,
        response_status_from_finish_reason, response_tool_call_item_from_chat_name,
        response_tool_call_item_id_from_chat_name, synthesize_chat_call_id, CodexToolContext,
    },
};
use crate::proxy::json_canonical::canonicalize_tool_arguments_str;
use crate::proxy::sse::{strip_sse_field, SseDecoder, SseEvent};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Default)]
struct TextItemState {
    output_index: Option<u32>,
    item_id: String,
    text: String,
    added: bool,
    done: bool,
}

#[derive(Debug, Default)]
struct ReasoningItemState {
    output_index: Option<u32>,
    item_id: String,
    text: String,
    added: bool,
    done: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum InlineThinkMode {
    #[default]
    Detecting,
    Reasoning,
    Text,
}

#[derive(Debug, Default)]
struct InlineThinkState {
    mode: InlineThinkMode,
    /// Detecting: the raw prefix seen so far. Reasoning: think-body text not
    /// yet emitted (a possible `</think>` prefix and trailing whitespace).
    buffer: String,
    /// Reasoning: whether any non-whitespace reasoning was emitted yet (the
    /// leading whitespace of the think body is dropped).
    emitted_any: bool,
}

const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

/// Length of the longest suffix of `text` that is a proper prefix of `</think>`.
fn partial_close_tag_suffix_len(text: &str) -> usize {
    (1..THINK_CLOSE.len())
        .rev()
        .find(|&len| {
            text.len() >= len
                && text.is_char_boundary(text.len() - len)
                && THINK_CLOSE.starts_with(&text[text.len() - len..])
        })
        .unwrap_or(0)
}

#[derive(Debug, Default)]
struct ToolCallState {
    output_index: Option<u32>,
    item_id: String,
    call_id: String,
    name: String,
    arguments: String,
    reasoning_content: String,
    added: bool,
    done: bool,
}

#[derive(Debug, Default)]
struct ChatToResponsesState {
    response_started: bool,
    completed: bool,
    /// Pinned before response.created (see `ensure_response_started`).
    response_id: String,
    model: String,
    created_at: u64,
    next_output_index: u32,
    text: TextItemState,
    reasoning: ReasoningItemState,
    /// Reasoning items opened so far; reasoning arriving after the current item closed
    /// (e.g. reasoning → tool call → reasoning) opens a fresh item instead of reusing it.
    reasoning_items: u32,
    inline_think: InlineThinkState,
    tools: BTreeMap<usize, ToolCallState>,
    next_tool_index_to_add: usize,
    output_items: Vec<(u32, Value)>,
    latest_usage: Option<Value>,
    finish_reason: Option<String>,
    /// 是否收到过任何 choice（仅 metadata/usage + [DONE] 的流不算有响应）
    saw_choice: bool,
    /// 流在 finish_reason 之前被截断：未完成的工具调用标记为 incomplete
    stream_truncated: bool,
    tool_context: CodexToolContext,
    /// 首个无法解析为 JSON 的 data 负载/裸文本，流无输出结束时作失败消息
    non_json_data: Option<String>,
}

impl ChatToResponsesState {
    fn with_tool_context(tool_context: CodexToolContext) -> Self {
        Self {
            tool_context,
            ..Self::default()
        }
    }

    fn remember_non_json_data(&mut self, data: &str) {
        const MAX_CHARS: usize = 500;
        let trimmed = data.trim();
        if self.non_json_data.is_none() && !trimmed.is_empty() {
            let mut text: String = trimmed.chars().take(MAX_CHARS).collect();
            if trimmed.chars().nth(MAX_CHARS).is_some() {
                text.push('…');
            }
            self.non_json_data = Some(text);
        }
    }

    fn handle_chat_chunk(&mut self, chunk: &Value) -> Vec<Bytes> {
        let mut events = Vec::new();

        // id/model/created are pinned from the first chunk that carries a
        // non-empty value before response.created, and never change afterwards
        // (an Azure prelude chunk has "id": "").
        if !self.response_started {
            if let Some(id) = chunk
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|id| !id.is_empty())
            {
                self.response_id = response_id_from_chat_id(Some(id));
            }
        }
        if self.model.is_empty() {
            if let Some(model) = chunk.get("model").and_then(|v| v.as_str()) {
                self.model = model.to_string();
            }
        }
        if self.created_at == 0 {
            if let Some(created) = chunk.get("created").and_then(|v| v.as_u64()) {
                self.created_at = created;
            }
        }

        events.extend(self.ensure_response_started());

        if let Some(usage) = chunk.get("usage").filter(|v| !v.is_null()) {
            self.latest_usage = Some(chat_usage_to_responses_usage(Some(usage)));
        }

        let Some(choice) = chunk
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|choices| choices.first())
        else {
            return events;
        };
        self.saw_choice = true;

        // payload 选择（与 handlers::chat_sse_to_response_value 一致，C3）：非空 delta
        // 优先；假流式中转把完整 chat.completion 包成单帧时只有 message 快照（可能附带
        // 空 delta:{}），此时改用 message；都没有内容时退回空 delta（纯收尾块）。
        // 已流式输出过内容后再到的 message 快照不再采用：事件已发出无法撤回，
        // 采用会把同一内容重复输出一遍（混合形态双计）。
        let delta_nonempty = choice
            .get("delta")
            .and_then(|d| d.as_object())
            .is_some_and(|o| !o.is_empty());
        let payload = if delta_nonempty {
            choice.get("delta")
        } else if !self.has_substantive_output() {
            choice.get("message").or_else(|| choice.get("delta"))
        } else {
            choice.get("delta")
        };

        if let Some(payload) = payload {
            if let Some(reasoning) = chat_delta_reasoning_text(payload) {
                events.extend(self.push_reasoning_delta(&reasoning));
                self.append_reasoning_to_active_tools(&reasoning);
            }

            let content = chat_payload_visible_text(payload);
            if !content.is_empty() {
                events.extend(self.push_content_delta(&content));
            }

            let tool_calls: Vec<(usize, Value)> =
                if let Some(tool_calls) = payload.get("tool_calls").and_then(|v| v.as_array()) {
                    // 缺 index 时退到所在数组中的位置：同一 delta 内的并行调用按 0
                    // 处理会合并成一个调用、arguments 拼成非法 JSON
                    tool_calls
                        .iter()
                        .enumerate()
                        .map(|(pos, tool_call)| (pos, tool_call.clone()))
                        .collect()
                } else if let Some(function_call) =
                    payload.get("function_call").filter(|v| !v.is_null())
                {
                    // legacy function_call（已弃用但仍有中转回传）→ index 0 的合成 tool_call（C17）
                    vec![(
                        0,
                        json!({
                            "index": 0,
                            "id": function_call.get("id").cloned().unwrap_or(Value::Null),
                            "type": "function",
                            "function": function_call,
                        }),
                    )]
                } else {
                    Vec::new()
                };

            if !tool_calls.is_empty() {
                events.extend(self.flush_inline_think_at_boundary());
                let reasoning_for_tool_call = self.current_reasoning_text();
                events.extend(self.finalize_reasoning());
                for (pos, tool_call) in &tool_calls {
                    events.extend(self.push_tool_call_delta(
                        tool_call,
                        *pos,
                        reasoning_for_tool_call.as_deref(),
                    ));
                }
            }
        }

        // finish_reason 首个非 null 即锁定（与聚合器、streaming.rs 一致）：尾块的
        // "stop" 不能覆盖先到的 "length" / "tool_calls"
        if self.finish_reason.is_none() {
            if let Some(finish_reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
                self.finish_reason = Some(finish_reason.to_string());
            }
        }

        events
    }

    fn push_content_delta(&mut self, delta: &str) -> Vec<Bytes> {
        match self.inline_think.mode {
            InlineThinkMode::Text => {
                let mut events = self.finalize_reasoning();
                events.extend(self.push_text_delta(delta));
                events
            }
            InlineThinkMode::Detecting => {
                self.inline_think.buffer.push_str(delta);
                match leading_think_prefix_decision(&self.inline_think.buffer) {
                    ThinkPrefixDecision::NeedMore => Vec::new(),
                    ThinkPrefixDecision::Reasoning => {
                        let buffered = std::mem::take(&mut self.inline_think.buffer);
                        let body = buffered
                            .trim_start()
                            .strip_prefix(THINK_OPEN)
                            .unwrap_or_default()
                            .to_string();
                        self.inline_think.mode = InlineThinkMode::Reasoning;
                        self.inline_think.emitted_any = false;
                        self.push_inline_reasoning(&body)
                    }
                    ThinkPrefixDecision::Text => {
                        self.inline_think.mode = InlineThinkMode::Text;
                        let text = std::mem::take(&mut self.inline_think.buffer);
                        let mut events = self.finalize_reasoning();
                        events.extend(self.push_text_delta(&text));
                        events
                    }
                }
            }
            InlineThinkMode::Reasoning => self.push_inline_reasoning(delta),
        }
    }

    /// Stream inline `<think>` content incrementally. Only a tail that could be
    /// the start of `</think>` (plus trailing whitespace) is held back, and the
    /// close tag is searched only from the previous scan position, so the cost
    /// is linear in the length of the thinking.
    fn push_inline_reasoning(&mut self, delta: &str) -> Vec<Bytes> {
        let scan_from = {
            let buffer = &self.inline_think.buffer;
            let mut from = buffer.len().saturating_sub(THINK_CLOSE.len() - 1);
            while !buffer.is_char_boundary(from) {
                from -= 1;
            }
            from
        };
        self.inline_think.buffer.push_str(delta);

        if let Some(relative) = self.inline_think.buffer[scan_from..].find(THINK_CLOSE) {
            let close_start = scan_from + relative;
            let buffered = std::mem::take(&mut self.inline_think.buffer);
            let reasoning = buffered[..close_start].trim_end();
            let answer = buffered[close_start + THINK_CLOSE.len()..]
                .trim_start_matches(['\r', '\n', '\t', ' '])
                .to_string();
            let mut events = self.emit_inline_reasoning(reasoning);
            self.inline_think.mode = InlineThinkMode::Text;
            if self.inline_think.emitted_any {
                events.extend(self.finalize_reasoning());
            }
            if !answer.is_empty() {
                events.extend(self.push_text_delta(&answer));
            }
            return events;
        }

        let buffer = &self.inline_think.buffer;
        let tag_tail = partial_close_tag_suffix_len(buffer);
        let without_tag = &buffer[..buffer.len() - tag_tail];
        let emit_len = without_tag.trim_end().len();
        if emit_len == 0 {
            return Vec::new();
        }
        let emit = buffer[..emit_len].to_string();
        self.inline_think.buffer.drain(..emit_len);
        self.emit_inline_reasoning(&emit)
    }

    fn emit_inline_reasoning(&mut self, text: &str) -> Vec<Bytes> {
        let text = if self.inline_think.emitted_any {
            text
        } else {
            text.trim_start()
        };
        if text.is_empty() {
            return Vec::new();
        }
        self.inline_think.emitted_any = true;
        self.push_reasoning_delta(text)
    }

    fn flush_inline_think_at_boundary(&mut self) -> Vec<Bytes> {
        match self.inline_think.mode {
            InlineThinkMode::Text => Vec::new(),
            InlineThinkMode::Detecting => {
                self.inline_think.mode = InlineThinkMode::Text;
                let text = std::mem::take(&mut self.inline_think.buffer);
                if text.is_empty() {
                    Vec::new()
                } else {
                    let mut events = self.finalize_reasoning();
                    events.extend(self.push_text_delta(&text));
                    events
                }
            }
            InlineThinkMode::Reasoning => {
                // No </think> before the boundary: the rest is reasoning.
                let buffered = std::mem::take(&mut self.inline_think.buffer);
                let mut events = self.emit_inline_reasoning(buffered.trim_end());
                self.inline_think.mode = InlineThinkMode::Text;
                if self.inline_think.emitted_any {
                    events.extend(self.finalize_reasoning());
                }
                events
            }
        }
    }

    fn ensure_response_started(&mut self) -> Vec<Bytes> {
        if self.response_started {
            return Vec::new();
        }

        self.response_started = true;
        self.pin_response_id();
        let response = self.base_response("in_progress", Vec::new());

        vec![
            sse::response_created(&response),
            sse::response_in_progress(&response),
        ]
    }

    fn push_reasoning_delta(&mut self, delta: &str) -> Vec<Bytes> {
        let mut events = Vec::new();

        if self.reasoning.done {
            // The previous reasoning item is closed (and already in output_items):
            // never stream deltas into it, open a new one with a fresh index and id.
            self.reasoning = ReasoningItemState::default();
        }

        if !self.reasoning.added {
            let output_index = self.next_output_index();
            let item_id = if self.reasoning_items == 0 {
                format!("rs_{}", self.response_id)
            } else {
                format!("rs_{}_{}", self.response_id, self.reasoning_items)
            };
            self.reasoning_items += 1;
            self.reasoning.output_index = Some(output_index);
            self.reasoning.item_id = item_id.clone();
            self.reasoning.added = true;

            events.push(sse::reasoning_item_added(output_index, &item_id));
            events.push(sse::reasoning_summary_part_added(output_index, &item_id));
        }

        self.reasoning.text.push_str(delta);
        let output_index = self.reasoning.output_index.unwrap_or(0);
        events.push(sse::reasoning_summary_text_delta(
            output_index,
            &self.reasoning.item_id,
            delta,
        ));

        events
    }

    fn push_text_delta(&mut self, delta: &str) -> Vec<Bytes> {
        let mut events = Vec::new();

        if !self.text.added {
            let output_index = self.next_output_index();
            let item_id = format!("{}_msg", self.response_id);
            self.text.output_index = Some(output_index);
            self.text.item_id = item_id.clone();
            self.text.added = true;

            events.push(sse::message_item_added(output_index, &item_id));
            events.push(sse::message_content_part_added(output_index, &item_id));
        }

        self.text.text.push_str(delta);
        let output_index = self.text.output_index.unwrap_or(0);
        events.push(sse::output_text_delta(
            output_index,
            &self.text.item_id,
            delta,
        ));

        events
    }

    fn current_reasoning_text(&self) -> Option<String> {
        (!self.reasoning.text.trim().is_empty()).then(|| self.reasoning.text.trim().to_string())
    }

    fn push_tool_call_delta(
        &mut self,
        tool_call: &Value,
        fallback_index: usize,
        reasoning: Option<&str>,
    ) -> Vec<Bytes> {
        let chat_index = tool_call
            .get("index")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize)
            .unwrap_or(fallback_index);
        let id_delta = tool_call
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let function = tool_call.get("function").unwrap_or(&Value::Null);
        let name_delta = function
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        // message 快照常把 arguments 作对象回传（OpenAI 兼容偏差，C16）：序列化后使用
        let args_delta = match function.get("arguments") {
            Some(Value::String(args)) => args.clone(),
            Some(v @ (Value::Object(_) | Value::Array(_))) => {
                serde_json::to_string(v).unwrap_or_default()
            }
            _ => String::new(),
        };

        let mut output_index = None;
        let mut item_id = String::new();
        let current_name: String;

        {
            let state = self.tools.entry(chat_index).or_default();
            if let Some(ref id) = id_delta {
                if !id.is_empty() {
                    state.call_id.clone_from(id);
                }
            }
            if let Some(ref name) = name_delta {
                if !name.is_empty() {
                    state.name.clone_from(name);
                }
            }
            if !args_delta.is_empty() {
                state.arguments.push_str(&args_delta);
            }
            if state.reasoning_content.is_empty() {
                if let Some(reasoning) = reasoning.map(str::trim).filter(|value| !value.is_empty())
                {
                    state.reasoning_content = reasoning.to_string();
                }
            }

            if state.added {
                output_index = state.output_index;
                item_id = state.item_id.clone();
            }
            current_name = state.name.clone();
        }

        let streams_arguments = self.tool_context.streams_function_arguments(&current_name);
        let mut events = Vec::new();

        if !args_delta.is_empty() && streams_arguments {
            if let Some(output_index) = output_index {
                events.push(sse::function_call_arguments_delta(
                    output_index,
                    &item_id,
                    &args_delta,
                ));
            }
        }

        events.extend(self.flush_ready_tool_calls());

        events
    }

    fn flush_ready_tool_calls(&mut self) -> Vec<Bytes> {
        // Release consecutive Chat indexes so late identity fragments cannot reorder calls.
        let mut events = Vec::new();
        loop {
            let key = self.next_tool_index_to_add;
            let Some(state) = self.tools.get(&key) else {
                break;
            };
            if state.added || state.done {
                self.next_tool_index_to_add += 1;
                continue;
            }
            if state.call_id.is_empty() || state.name.is_empty() {
                break;
            }

            let assigned = self.next_output_index();
            let Some(state) = self.tools.get_mut(&key) else {
                continue;
            };
            state.added = true;
            state.output_index = Some(assigned);
            state.item_id = response_tool_call_item_id_from_chat_name(
                &state.call_id,
                &state.name,
                &self.tool_context,
            );

            let item = response_tool_call_item_from_chat_name(
                &state.item_id,
                "in_progress",
                &state.call_id,
                &state.name,
                "",
                Some(&state.reasoning_content),
                &self.tool_context,
            );

            events.push(sse::output_item_added(assigned, &item));

            if !state.arguments.is_empty()
                && self.tool_context.streams_function_arguments(&state.name)
            {
                events.push(sse::function_call_arguments_delta(
                    assigned,
                    &state.item_id,
                    &state.arguments,
                ));
            }
            self.next_tool_index_to_add += 1;
        }

        events
    }

    fn append_reasoning_to_active_tools(&mut self, delta: &str) {
        if delta.trim().is_empty() {
            return;
        }

        for state in self.tools.values_mut().filter(|state| !state.done) {
            if state.reasoning_content.is_empty() {
                state.reasoning_content = delta.trim_start().to_string();
            } else {
                state.reasoning_content.push_str(delta);
            }
        }
    }

    fn has_substantive_output(&self) -> bool {
        !self.text.text.trim().is_empty()
            || !self.reasoning.text.trim().is_empty()
            || !self.inline_think.buffer.trim().is_empty()
            || !self.output_items.is_empty()
            || self.tools.values().any(|state| {
                state.added
                    || !state.call_id.trim().is_empty()
                    || !state.name.trim().is_empty()
                    || !state.arguments.trim().is_empty()
                    || !state.reasoning_content.trim().is_empty()
            })
    }

    fn finalize(&mut self) -> Vec<Bytes> {
        if self.completed {
            return Vec::new();
        }

        let mut events = self.ensure_response_started();
        events.extend(self.flush_inline_think_at_boundary());
        events.extend(self.finalize_reasoning());
        events.extend(self.finalize_text());
        events.extend(self.finalize_tools());

        let (status, incomplete_reason) =
            response_status_from_finish_reason(self.finish_reason.as_deref());
        let mut response = self.base_response(status, self.completed_output_items());
        if let Some(reason) = incomplete_reason {
            response["incomplete_details"] = json!({ "reason": reason });
        }

        events.push(sse::response_completed(&response));
        self.completed = true;
        events
    }

    fn finalize_reasoning(&mut self) -> Vec<Bytes> {
        if !self.reasoning.added || self.reasoning.done {
            return Vec::new();
        }

        let output_index = self.reasoning.output_index.unwrap_or(0);
        let item_id = self.reasoning.item_id.clone();
        let text = self.reasoning.text.clone();
        let (events, item) = sse::reasoning_close(output_index, &item_id, &text);
        self.output_items.push((output_index, item));
        self.reasoning.done = true;
        events
    }

    fn finalize_text(&mut self) -> Vec<Bytes> {
        if !self.text.added || self.text.done {
            return Vec::new();
        }

        let output_index = self.text.output_index.unwrap_or(0);
        let item_id = self.text.item_id.clone();
        let text = self.text.text.clone();
        let (events, item) = sse::message_close(output_index, &item_id, &text);
        self.output_items.push((output_index, item));
        self.text.done = true;
        events
    }

    fn finalize_tools(&mut self) -> Vec<Bytes> {
        let mut events = Vec::new();
        let keys: Vec<usize> = self.tools.keys().copied().collect();

        for key in keys {
            let mut add_event: Option<Bytes> = None;
            if self.tools.get(&key).map(|state| state.done).unwrap_or(true) {
                continue;
            }

            // Skip tool calls with missing names (defensive: some models generate
            // tool call deltas without providing a valid function name)
            let has_bad_name = self
                .tools
                .get(&key)
                .map(|state| state.name.is_empty())
                .unwrap_or(true);
            if has_bad_name {
                if let Some(state) = self.tools.get_mut(&key) {
                    state.done = true;
                }
                log::warn!("[Codex] Skipping streaming tool call with missing name");
                continue;
            }

            if self
                .tools
                .get(&key)
                .map(|state| !state.added && !state.done)
                .unwrap_or(false)
            {
                let assigned = self.next_output_index();
                let Some(state) = self.tools.get_mut(&key) else {
                    continue;
                };
                state.added = true;
                if state.call_id.is_empty() {
                    state.call_id = synthesize_chat_call_id();
                }
                state.output_index = Some(assigned);
                state.item_id = response_tool_call_item_id_from_chat_name(
                    &state.call_id,
                    &state.name,
                    &self.tool_context,
                );
                let item = response_tool_call_item_from_chat_name(
                    &state.item_id,
                    "in_progress",
                    &state.call_id,
                    &state.name,
                    "",
                    Some(&state.reasoning_content),
                    &self.tool_context,
                );
                add_event = Some(sse::output_item_added(assigned, &item));
            }

            if let Some(event) = add_event {
                events.push(event);
            }

            let Some(state) = self.tools.get_mut(&key) else {
                continue;
            };
            let output_index = state.output_index.unwrap_or(0);
            let arguments = canonicalize_tool_arguments_str(&state.arguments);
            let is_custom_tool = self.tool_context.is_custom_tool_chat_name(&state.name);
            let truncated = self.stream_truncated;
            let item = response_tool_call_item_from_chat_name(
                &state.item_id,
                if truncated { "incomplete" } else { "completed" },
                &state.call_id,
                &state.name,
                &arguments,
                Some(&state.reasoning_content),
                &self.tool_context,
            );
            state.done = true;
            self.output_items.push((output_index, item.clone()));

            if truncated {
                // 参数可能被截断成非法 JSON：不发 arguments.done，避免 Codex 当作完整调用派发
            } else if is_custom_tool {
                let input = custom_tool_input_from_chat_arguments(&arguments);
                if !input.is_empty() {
                    events.push(sse::custom_tool_call_input_delta(
                        output_index,
                        &state.item_id,
                        &input,
                    ));
                }
                events.push(sse::custom_tool_call_input_done(
                    output_index,
                    &state.item_id,
                    &input,
                ));
            } else if self.tool_context.streams_function_arguments(&state.name) {
                events.push(sse::function_call_arguments_done(
                    output_index,
                    &state.item_id,
                    &arguments,
                ));
            }
            events.push(sse::output_item_done(output_index, &item));
        }

        events
    }

    fn completed_output_items(&self) -> Vec<Value> {
        let mut output_items = self.output_items.clone();
        output_items.sort_by_key(|(output_index, _)| *output_index);
        output_items
            .into_iter()
            .map(|(_, item)| item)
            .collect::<Vec<_>>()
    }

    /// Upstreams without an id get a unique `resp_<uuid>` (never a shared constant).
    fn pin_response_id(&mut self) {
        if self.response_id.is_empty() {
            self.response_id = response_id_from_chat_id(None);
        }
    }

    fn base_response(&self, status: &str, output: Vec<Value>) -> Value {
        json!({
            "id": self.response_id,
            "object": "response",
            "created_at": self.created_at,
            "status": status,
            "model": self.model,
            "output": output,
            "usage": self.latest_usage.clone().unwrap_or_else(|| {
                json!({
                    "input_tokens": 0,
                    "output_tokens": 0,
                    "total_tokens": 0,
                    "output_tokens_details": { "reasoning_tokens": 0 }
                })
            })
        })
    }

    fn next_output_index(&mut self) -> u32 {
        let index = self.next_output_index;
        self.next_output_index += 1;
        index
    }

    /// `None` once the response already ended: exactly one terminal event per response.
    fn failed_event(&mut self, message: String, error_type: Option<String>) -> Option<Bytes> {
        let mut error = json!({ "message": message });
        if let Some(error_type) = error_type.filter(|value| !value.is_empty()) {
            error["type"] = json!(error_type);
        }
        self.failed_event_with_error(error)
    }

    /// 以 Responses 错误对象（message/type/code/param）结束响应
    fn failed_event_with_error(&mut self, error: Value) -> Option<Bytes> {
        if self.completed {
            return None;
        }
        self.completed = true;
        self.pin_response_id();
        let mut response = self.base_response("failed", self.completed_output_items());
        response["error"] = error;

        Some(sse::response_failed(&response))
    }
}

fn chat_delta_reasoning_text(delta: &Value) -> Option<String> {
    extract_reasoning_field_text(delta)
}

/// delta / message 中的可见文本：content（字符串或 text/refusal 分片数组）加上
/// refusal 字符串。refusal 是 OpenAI 的拒绝形态，漏读会让拒绝变成空内容假成功（C15）。
fn chat_payload_visible_text(payload: &Value) -> String {
    let mut text = String::new();
    match payload.get("content") {
        Some(Value::String(content)) => text.push_str(content),
        Some(Value::Array(parts)) => {
            for part in parts {
                if let Some(part_text) = part.get("text").and_then(|t| t.as_str()) {
                    text.push_str(part_text);
                } else if let Some(refusal) = part.get("refusal").and_then(|r| r.as_str()) {
                    text.push_str(refusal);
                }
            }
        }
        _ => {}
    }
    if let Some(refusal) = payload.get("refusal").and_then(|r| r.as_str()) {
        text.push_str(refusal);
    }
    text
}

enum ThinkPrefixDecision {
    NeedMore,
    Reasoning,
    Text,
}

fn leading_think_prefix_decision(buffer: &str) -> ThinkPrefixDecision {
    let trimmed = buffer.trim_start();
    if trimmed.is_empty() {
        return ThinkPrefixDecision::NeedMore;
    }

    if trimmed.starts_with("<think>") {
        return ThinkPrefixDecision::Reasoning;
    }

    if "<think>".starts_with(trimmed) {
        return ThinkPrefixDecision::NeedMore;
    }

    ThinkPrefixDecision::Text
}

/// Create a stream that converts Chat Completions SSE chunks into Responses SSE events.
#[allow(dead_code)]
pub fn create_responses_sse_stream_from_chat<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    create_responses_sse_stream_from_chat_with_context(stream, CodexToolContext::default())
}

/// Create a stream that converts Chat Completions SSE chunks into Responses SSE
/// events while restoring Codex tool namespace/custom/tool_search metadata.
pub fn create_responses_sse_stream_from_chat_with_context<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
    tool_context: CodexToolContext,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut decoder = SseDecoder::new();
        let mut state = ChatToResponsesState::with_tool_context(tool_context);
        let mut stream_failed = false;

        tokio::pin!(stream);

        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    decoder.push(&bytes);

                    // 部分网关忽略 stream:true 直接回一个 JSON 文档（chat.completion 或
                    // 2xx 错误信封）。整段保留到 EOF 再转换，不能按 SSE 块切分（美化
                    // 打印的 JSON 含空行）。
                    if json_document_candidate(decoder.pending()).is_none() {
                        while let Some(block) = decoder.next_block() {
                            let (events, failed) = process_chat_sse_block(&mut state, &block);
                            for event in events {
                                yield Ok(event);
                            }
                            if failed {
                                stream_failed = true;
                                break;
                            }
                            if state.completed {
                                break;
                            }
                        }
                    }

                    // [DONE] already finalized the response: stop reading so a later
                    // error frame or transport error cannot add a second terminal event.
                    if stream_failed || state.completed {
                        break;
                    }
                }
                Err(e) => {
                    if let Some(event) = state.failed_event(
                        format!("Stream error: {e}"),
                        Some("stream_error".to_string()),
                    ) {
                        yield Ok(event);
                    }
                    stream_failed = true;
                    break;
                }
            }
        }

        // EOF 时处理残余 buffer：完整 JSON 文档整体转换；否则当作缺少结尾空行的
        // 最后一帧（缓冲型反代常见），不能丢掉 finish_reason/usage/[DONE]。
        let mut buffer = decoder.take_remaining();
        if !stream_failed && !state.completed && !buffer.trim().is_empty() {
            let json_body = if state.response_started {
                None
            } else {
                json_document_candidate(&buffer)
                    .and_then(|candidate| serde_json::from_str::<Value>(candidate).ok())
            };
            let (events, failed) = match json_body {
                Some(body) => process_chat_json_body(&mut state, &body),
                None => {
                    let residual = std::mem::take(&mut buffer);
                    process_chat_sse_block(&mut state, &residual)
                }
            };
            for event in events {
                yield Ok(event);
            }
            stream_failed = failed;
        }

        if !stream_failed {
            if state.completed || state.finish_reason.is_some() {
                for event in state.finalize() {
                    yield Ok(event);
                }
            } else if state.has_substantive_output() {
                state.finish_reason = Some("length".to_string());
                state.stream_truncated = true;
                for event in state.finalize() {
                    yield Ok(event);
                }
            } else {
                let failed = if !state.saw_choice && state.non_json_data.is_none() {
                    state.failed_event(
                        NO_CHOICES_MESSAGE.to_string(),
                        Some("upstream_error".to_string()),
                    )
                } else if let Some(text) = state.non_json_data.take() {
                    // 上游只回了非 JSON 内容（纯文本/HTML 错误页等）：原文就是最好的诊断
                    state.failed_event(text, Some("upstream_error".to_string()))
                } else {
                    state.failed_event(
                        "Upstream Chat Completions stream ended before sending finish_reason"
                            .to_string(),
                        Some("stream_truncated".to_string()),
                    )
                };
                if let Some(event) = failed {
                    yield Ok(event);
                }
            }
        }
    }
}

const KEEP_ALIVE_FRAME: &[u8] = b": keep-alive\n\n";

const NO_CHOICES_MESSAGE: &str = "No chat completion choices in upstream SSE";

/// 处理一个 SSE 块，返回要下发的事件及是否已以失败结束。
fn process_chat_sse_block(state: &mut ChatToResponsesState, block: &str) -> (Vec<Bytes>, bool) {
    if block.trim().is_empty() || state.completed {
        return (Vec::new(), false);
    }

    let SseEvent {
        event: event_name,
        data_lines: data_parts,
    } = SseEvent::parse(block);

    if data_parts.is_empty() {
        let is_comment = block.lines().any(|line| line.trim_start().starts_with(':'));
        if is_comment {
            // Forward upstream keep-alives so downstream first-byte/idle timers
            // (and the client) see that the stream is alive.
            return (vec![Bytes::from_static(KEEP_ALIVE_FRAME)], false);
        }
        // 既非 SSE 字段也非注释的裸文本（例如纯文本错误体）留作失败诊断
        let is_sse_metadata = block.lines().any(|line| {
            let line = line.trim_start();
            strip_sse_field(line, "id").is_some() || strip_sse_field(line, "retry").is_some()
        });
        if event_name.is_none() && !is_sse_metadata {
            state.remember_non_json_data(block);
        }
        return (Vec::new(), false);
    }

    let data = data_parts.join("\n");
    if data.trim() == "[DONE]" {
        // 全程没有 choice 也没有输出的 [DONE]（中转吞掉上游错误后常见）不能包装成
        // 空的成功回合：Codex 会静默结束且无从重试
        if !state.saw_choice && !state.has_substantive_output() {
            let message = state
                .non_json_data
                .take()
                .unwrap_or_else(|| NO_CHOICES_MESSAGE.to_string());
            return (
                state
                    .failed_event(message, Some("upstream_error".to_string()))
                    .into_iter()
                    .collect(),
                true,
            );
        }
        return (state.finalize(), false);
    }

    let chunk: Value = match serde_json::from_str(&data) {
        Ok(value) => value,
        Err(_) => {
            state.remember_non_json_data(&data);
            return (Vec::new(), false);
        }
    };

    if let Some(error) = chat_sse_chunk_error(event_name.as_deref(), &chunk) {
        return (
            state.failed_event_with_error(error).into_iter().collect(),
            true,
        );
    }

    (state.handle_chat_chunk(&chunk), false)
}

/// 忽略 stream:true 的网关返回的整段 JSON：chat.completion 走与流式相同的状态机
/// （message 快照路径）生成完整 Responses 事件序列；错误信封（error / base_resp）
/// 转为携带原始 message/type/code 的 response.failed。
fn process_chat_json_body(state: &mut ChatToResponsesState, body: &Value) -> (Vec<Bytes>, bool) {
    if let Some(error) = chat_sse_chunk_error(None, body) {
        return (
            state.failed_event_with_error(error).into_iter().collect(),
            true,
        );
    }
    if body.get("choices").and_then(Value::as_array).is_some() {
        let mut events = state.handle_chat_chunk(body);
        if state.finish_reason.is_some() {
            events.extend(state.finalize());
        }
        return (events, false);
    }
    let error = chat_error_to_response_error(Some(body))
        .get("error")
        .cloned()
        .unwrap_or_else(|| json!({}));
    (
        state.failed_event_with_error(error).into_iter().collect(),
        true,
    )
}

fn json_document_candidate(input: &str) -> Option<&str> {
    let trimmed = input.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
    matches!(trimmed.as_bytes().first(), Some(b'{') | Some(b'[')).then_some(trimmed)
}

/// 判断一个 Chat SSE chunk 是否为错误，并规整为 Responses 错误对象。
///
/// - `event: error`：无论 data 形状如何都判失败（消息缺失时用兜底文案）
/// - 普通 data chunk：仅当 `error` 含可报告消息时判失败。`null` / `{}` / `false` /
///   `{"message":""}` 等占位形状（部分网关每个 chunk 都带）不算错误（C12）
///
/// 错误对象经 chat_error_to_response_error 构造，保留 type、code（字符串或数值，
/// 含 base_resp.status_code）与 param，Codex 才能按 code 做针对性处理。
fn chat_sse_chunk_error(event_name: Option<&str>, chunk: &Value) -> Option<Value> {
    let error_value = chunk.get("error").filter(|e| !e.is_null());
    let is_error_event = event_name.is_some_and(|name| name.eq_ignore_ascii_case("error"));
    let message = error_value
        .and_then(error_event_message)
        .or_else(|| is_error_event.then(|| error_event_message(chunk)).flatten());

    // MiniMax 等的 base_resp 信封：status_code 非 0 即错误（成功块常带 status_code 0）
    let base_resp_failed = chunk
        .pointer("/base_resp/status_code")
        .and_then(Value::as_i64)
        .is_some_and(|code| code != 0);

    if !is_error_event && message.is_none() && !base_resp_failed {
        return None;
    }

    let source = error_value.filter(|e| e.is_object()).unwrap_or(chunk);
    let mut error = chat_error_to_response_error(Some(source))
        .get("error")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if let Some(message) = message {
        error["message"] = json!(message);
    } else if is_error_event && error_event_message(&error).is_none() {
        error["message"] = json!("upstream error event in SSE stream");
    }
    Some(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{stream, StreamExt};

    // Every converted stream in these tests is checked against the Responses
    // streaming contract (CCS-195/196).
    fn create_responses_sse_stream_from_chat<E: std::error::Error + Send + 'static>(
        stream: impl futures::Stream<Item = Result<Bytes, E>> + Send + 'static,
    ) -> impl futures::Stream<Item = Result<Bytes, std::io::Error>> + Send {
        create_responses_sse_stream_from_chat_with_context(stream, CodexToolContext::default())
    }

    fn create_responses_sse_stream_from_chat_with_context<E: std::error::Error + Send + 'static>(
        stream: impl futures::Stream<Item = Result<Bytes, E>> + Send + 'static,
        tool_context: CodexToolContext,
    ) -> impl futures::Stream<Item = Result<Bytes, std::io::Error>> + Send {
        crate::proxy::providers::sse_contract::checked_stream(
            super::create_responses_sse_stream_from_chat_with_context(stream, tool_context),
            crate::proxy::providers::sse_contract::assert_responses_stream_contract,
        )
    }

    async fn collect(chunks: Vec<&str>) -> String {
        collect_with_context(chunks, CodexToolContext::default()).await
    }

    async fn collect_with_context(chunks: Vec<&str>, tool_context: CodexToolContext) -> String {
        let chunks: Vec<Result<Bytes, std::io::Error>> = chunks
            .into_iter()
            .map(|chunk| Ok(Bytes::copy_from_slice(chunk.as_bytes())))
            .collect();
        let upstream = stream::iter(chunks);
        let converted = create_responses_sse_stream_from_chat_with_context(upstream, tool_context);
        let bytes: Vec<Bytes> = converted.map(|item| item.unwrap()).collect().await;
        String::from_utf8(bytes.concat()).unwrap()
    }

    fn parse_sse_events(output: &str) -> Vec<Value> {
        output
            .split("\n\n")
            .filter_map(|block| {
                let data = block.lines().find_map(|line| line.strip_prefix("data: "))?;
                serde_json::from_str(data).ok()
            })
            .collect()
    }

    fn response_ids(events: &[Value], event_type: &str) -> Vec<String> {
        events
            .iter()
            .filter(|e| e["type"] == event_type)
            .filter_map(|e| e.pointer("/response/id").and_then(Value::as_str))
            .map(str::to_string)
            .collect()
    }

    #[tokio::test]
    async fn empty_prelude_id_keeps_one_response_id() {
        let output = collect(vec![
            "data: {\"id\":\"\",\"model\":\"\",\"choices\":[],\"prompt_filter_results\":[]}\n\n",
            "data: {\"id\":\"chatcmpl_real\",\"created\":5,\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let created = response_ids(&events, "response.created");
        let completed = response_ids(&events, "response.completed");
        assert_eq!(created.len(), 1);
        assert_eq!(created, completed);
        assert_ne!(created[0], "resp_");
        assert!(created[0].starts_with("resp_"));
    }

    #[tokio::test]
    async fn id_less_streams_get_distinct_response_and_call_ids() {
        let chunks = vec![
            "data: {\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"lookup\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ];
        let mut response_seen = Vec::new();
        let mut calls_seen = Vec::new();
        for _ in 0..2 {
            let events = parse_sse_events(&collect(chunks.clone()).await);
            let ids = response_ids(&events, "response.completed");
            assert_eq!(ids.len(), 1);
            response_seen.push(ids[0].clone());
            let call_id = events
                .iter()
                .filter(|e| e["type"] == "response.output_item.done")
                .find_map(|e| e.pointer("/item/call_id").and_then(Value::as_str))
                .expect("tool call item")
                .to_string();
            assert_ne!(call_id, "call_0");
            calls_seen.push(call_id);
        }
        assert_ne!(response_seen[0], response_seen[1]);
        assert_ne!(response_seen[0], "resp_ccswitch");
        assert_ne!(calls_seen[0], calls_seen[1]);
    }

    fn reasoning_deltas(events: &[Value]) -> Vec<String> {
        events
            .iter()
            .filter(|e| e["type"] == "response.reasoning_summary_text.delta")
            .filter_map(|e| e["delta"].as_str())
            .map(str::to_string)
            .collect()
    }

    fn text_of(events: &[Value]) -> String {
        events
            .iter()
            .filter(|e| e["type"] == "response.output_text.delta")
            .filter_map(|e| e["delta"].as_str())
            .collect()
    }

    fn content_chunk(text: &str) -> String {
        format!(
            "data: {}\n\n",
            json!({"id": "c1", "model": "m", "choices": [{"delta": {"content": text}}]})
        )
    }

    #[tokio::test]
    async fn long_inline_think_streams_reasoning_progressively() {
        let mut chunks = vec![content_chunk("<think>")];
        let mut body = String::new();
        for i in 0..10_000 {
            let piece = format!("w{i} ");
            body.push_str(&piece);
            chunks.push(content_chunk(&piece));
        }
        chunks.push(content_chunk("</think>answer"));
        chunks.push(
            "data: {\"id\":\"c1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n"
                .to_string(),
        );
        chunks.push("data: [DONE]\n\n".to_string());

        let mut state = ChatToResponsesState::default();
        let mut emitted_after_first_thousand = 0;
        let mut all = Vec::new();
        for (i, chunk) in chunks.iter().enumerate() {
            let (events, _) = process_chat_sse_block(&mut state, chunk.trim_end());
            let parsed: Vec<Value> = events
                .iter()
                .flat_map(|b| parse_sse_events(&String::from_utf8_lossy(b)))
                .collect();
            if i <= 1000 {
                emitted_after_first_thousand += reasoning_deltas(&parsed).len();
            }
            all.extend(parsed);
        }
        assert!(
            emitted_after_first_thousand > 900,
            "reasoning must stream before </think> arrives"
        );
        assert_eq!(reasoning_deltas(&all).concat(), body.trim_end());
        assert_eq!(text_of(&all), "answer");
    }

    #[tokio::test]
    async fn close_tag_split_across_deltas_does_not_leak() {
        let output = collect(vec![
            &content_chunk("<think>plan"),
            &content_chunk(" more</thi"),
            &content_chunk("nk>\n\nfinal"),
            "data: {\"id\":\"c1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let reasoning = reasoning_deltas(&events).concat();
        assert_eq!(reasoning, "plan more");
        assert_eq!(text_of(&events), "final");
        assert!(!output.contains("</thi"));
        assert!(!output.contains("nk>"));
    }

    #[test]
    fn partial_close_tag_suffix_detection() {
        assert_eq!(partial_close_tag_suffix_len("abc</thi"), 5);
        assert_eq!(partial_close_tag_suffix_len("abc<"), 1);
        assert_eq!(partial_close_tag_suffix_len("abc"), 0);
        assert_eq!(partial_close_tag_suffix_len("é</"), 2);
    }

    #[tokio::test]
    async fn keep_alive_comment_is_forwarded_immediately() {
        let mut state = ChatToResponsesState::default();
        let (events, failed) = process_chat_sse_block(&mut state, ": keep-alive");
        assert!(!failed);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].as_ref(), b": keep-alive\n\n");
        assert!(!state.response_started);
    }

    #[tokio::test]
    async fn converts_text_chat_sse_to_responses_sse() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_1\",\"created\":123,\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"created\":123,\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2,\"total_tokens\":6}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.created"));
        assert!(output.contains("event: response.output_text.delta"));
        assert!(output.contains("\"text\":\"Hello\""));
        assert!(output.contains("event: response.completed"));
        assert!(output.contains("\"input_tokens\":4"));
    }

    #[tokio::test]
    async fn converts_reasoning_content_chat_sse_to_responses_reasoning_events() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_reason\",\"created\":123,\"model\":\"deepseek-reasoner\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Need context. \"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_reason\",\"created\":123,\"model\":\"deepseek-reasoner\",\"choices\":[{\"delta\":{\"reasoning\":\"Now answer. \"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_reason\",\"created\":123,\"model\":\"deepseek-reasoner\",\"choices\":[{\"delta\":{\"content\":\"Done\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":6,\"total_tokens\":10,\"completion_tokens_details\":{\"reasoning_tokens\":3}}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.reasoning_summary_part.added"));
        assert!(output.contains("event: response.reasoning_summary_text.delta"));
        assert!(output.contains("event: response.reasoning_summary_text.done"));
        assert!(output.contains("Need context. Now answer. "));
        assert!(output.contains("\"type\":\"reasoning\""));
        assert!(output.contains("\"text\":\"Done\""));
        assert!(output.contains("\"reasoning_tokens\":3"));

        let reasoning_pos = output.find("\"type\":\"reasoning\"").unwrap();
        let message_pos = output.find("\"type\":\"message\"").unwrap();
        assert!(reasoning_pos < message_pos);
    }

    #[tokio::test]
    async fn converts_inline_think_chat_sse_to_reasoning_without_leaking_tags() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_minimax\",\"created\":123,\"model\":\"MiniMax-M2.7\",\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"<think>\\nNeed\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_minimax\",\"created\":123,\"model\":\"MiniMax-M2.7\",\"choices\":[{\"delta\":{\"content\":\" context.</think>\\n\\npong\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"id\":\"chatcmpl_minimax\",\"created\":123,\"model\":\"MiniMax-M2.7\",\"choices\":[],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":6,\"total_tokens\":10,\"completion_tokens_details\":{\"reasoning_tokens\":3}}}\n\n",
        ])
        .await;

        assert!(output.contains("event: response.reasoning_summary_text.delta"));
        assert!(output.contains("Need context."));
        assert!(output.contains("\"text\":\"pong\""));
        assert!(output.contains("\"reasoning_tokens\":3"));
        assert!(!output.contains("<think>"));
        assert!(!output.contains("</think>"));
        assert!(output.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn converts_tool_call_chat_sse_to_responses_sse() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"city\\\":\\\"Tokyo\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.function_call_arguments.delta"));
        assert!(output.contains("event: response.function_call_arguments.done"));
        assert!(output.contains("\"type\":\"function_call\""));
        assert!(output.contains("\"call_id\":\"call_1\""));
    }

    #[tokio::test]
    async fn preserves_tool_identity_across_empty_continuation_deltas() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_dashscope\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_dashscope\",\"type\":\"function\",\"function\":{\"name\":\"exec_command\",\"arguments\":\"{\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_dashscope\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"\",\"type\":\"function\",\"function\":{\"name\":\"\",\"arguments\":\"\\\"cmd\\\":\\\"date\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let added = events
            .iter()
            .filter(|event| event["type"] == "response.output_item.added")
            .collect::<Vec<_>>();
        let done = events
            .iter()
            .find(|event| event["type"] == "response.output_item.done")
            .unwrap();
        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .unwrap();

        assert_eq!(added.len(), 1);
        for item in [&done["item"], &completed["response"]["output"][0]] {
            assert_eq!(item["type"], "function_call");
            assert_eq!(item["name"], "exec_command");
            assert_eq!(item["call_id"], "call_dashscope");
            assert_eq!(item["arguments"], r#"{"cmd":"date"}"#);
        }
        assert!(!output.contains(r#""name":"""#));
        assert!(!output.contains(r#""call_id":"""#));
    }

    #[tokio::test]
    async fn preserves_parallel_tool_order_when_earlier_name_arrives_late() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_parallel\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_first\",\"type\":\"function\",\"function\":{\"name\":\"\",\"arguments\":\"{\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_parallel\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_second\",\"type\":\"function\",\"function\":{\"name\":\"second_tool\",\"arguments\":\"{\\\"value\\\":2}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_parallel\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"first_tool\",\"arguments\":\"\\\"value\\\":1}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let added = events
            .iter()
            .filter(|event| event["type"] == "response.output_item.added")
            .collect::<Vec<_>>();
        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .unwrap();
        let items = completed["response"]["output"].as_array().unwrap();

        assert_eq!(added.len(), 2);
        assert_eq!(added[0]["output_index"], 0);
        assert_eq!(added[0]["item"]["name"], "first_tool");
        assert_eq!(added[1]["output_index"], 1);
        assert_eq!(added[1]["item"]["name"], "second_tool");
        assert_eq!(items[0]["name"], "first_tool");
        assert_eq!(items[0]["call_id"], "call_first");
        assert_eq!(items[0]["arguments"], r#"{"value":1}"#);
        assert_eq!(items[1]["name"], "second_tool");
        assert_eq!(items[1]["call_id"], "call_second");
        assert_eq!(items[1]["arguments"], r#"{"value":2}"#);
    }

    #[tokio::test]
    async fn finalization_keeps_valid_call_after_unnamed_earlier_call() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_parallel_missing\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_missing\",\"type\":\"function\",\"function\":{\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_parallel_missing\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_valid\",\"type\":\"function\",\"function\":{\"name\":\"exec_command\",\"arguments\":\"{\\\"cmd\\\":\\\"date\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .unwrap();
        let items = completed["response"]["output"].as_array().unwrap();

        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "exec_command");
        assert_eq!(items[0]["call_id"], "call_valid");
        assert_eq!(items[0]["arguments"], r#"{"cmd":"date"}"#);
        assert!(!output.contains("call_missing"));
    }

    #[tokio::test]
    async fn finalization_keeps_non_contiguous_tool_index() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_sparse\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":2,\"id\":\"call_sparse\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"README.md\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .unwrap();
        let items = completed["response"]["output"].as_array().unwrap();

        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "read_file");
        assert_eq!(items[0]["call_id"], "call_sparse");
        assert_eq!(items[0]["arguments"], r#"{"path":"README.md"}"#);
    }

    #[tokio::test]
    async fn restores_custom_tool_input_stream_events() {
        let request = json!({
            "model": "gpt-5.4",
            "tools": [{ "type": "custom", "name": "exec" }]
        });
        let context =
            super::super::transform_codex_chat::build_codex_tool_context_from_request(&request);
        let output = collect_with_context(
            vec![
                "data: {\"id\":\"chatcmpl_custom\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_custom\",\"type\":\"function\",\"function\":{\"name\":\"exec\"}}]}}]}\n\n",
                "data: {\"id\":\"chatcmpl_custom\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"input\\\":\"}}]}}]}\n\n",
                "data: {\"id\":\"chatcmpl_custom\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"ls -la\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n",
            ],
            context,
        )
        .await;

        assert!(output.contains("event: response.custom_tool_call_input.delta"));
        assert!(output.contains("event: response.custom_tool_call_input.done"));
        assert!(!output.contains("event: response.function_call_arguments.delta"));
        assert!(!output.contains("event: response.function_call_arguments.done"));
        assert!(output.contains("\"id\":\"ctc_call_custom\""));
        assert!(output.contains("\"type\":\"custom_tool_call\""));
        assert!(output.contains("\"name\":\"exec\""));
        assert!(output.contains("\"input\":\"ls -la\""));
    }

    #[tokio::test]
    async fn canonicalizes_streamed_tool_call_arguments_on_done_events() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_args\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"lookup\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_args\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{ \\\"b\\\": 2,\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_args\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\" \\\"a\\\": 1 }\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains(r#""arguments":"{\"a\":1,\"b\":2}""#));
    }

    #[tokio::test]
    async fn preserves_reasoning_content_on_streamed_tool_call_items() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_tool_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Need file.\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"read_file\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"path\\\":\\\"README.md\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.output_item.done"));
        assert!(output.contains("\"type\":\"function_call\""));
        assert!(output.contains("\"reasoning_content\":\"Need file.\""));
    }

    #[tokio::test]
    async fn preserves_late_reasoning_content_on_streamed_tool_call_items() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_tool_late_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"read_file\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_late_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"path\\\":\\\"README.md\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_late_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Need file.\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_late_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.output_item.done"));
        assert!(output.contains("\"type\":\"function_call\""));
        assert!(output.contains("\"reasoning_content\":\"Need file.\""));
    }

    #[tokio::test]
    async fn restores_namespace_on_streamed_tool_call_items() {
        let request = json!({
            "model": "gpt-5.4",
            "input": [{
                "type": "tool_search_output",
                "call_id": "call_tool_search_1",
                "tools": [{
                    "type": "namespace",
                    "name": "mcp__codex_apps__gmail",
                    "tools": [{
                        "type": "function",
                        "name": "_search_emails",
                        "description": "Search Gmail.",
                        "parameters": {"type": "object"}
                    }]
                }]
            }]
        });
        let context =
            super::super::transform_codex_chat::build_codex_tool_context_from_request(&request);
        let output = collect_with_context(
            vec![
                "data: {\"id\":\"chatcmpl_gmail\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_gmail\",\"type\":\"function\",\"function\":{\"name\":\"mcp__codex_apps__gmail___search_emails\"}}]}}]}\n\n",
                "data: {\"id\":\"chatcmpl_gmail\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"query\\\":\\\"in:inbox\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n",
            ],
            context,
        )
        .await;

        assert!(output.contains("\"type\":\"function_call\""));
        assert!(output.contains("\"namespace\":\"mcp__codex_apps__gmail\""));
        assert!(output.contains("\"name\":\"_search_emails\""));
        assert!(output.contains(r#""arguments":"{\"query\":\"in:inbox\"}""#));
    }

    #[tokio::test]
    async fn restores_tool_search_on_streamed_tool_call_items() {
        let request = json!({
            "model": "gpt-5.4",
            "tools": [{"type": "tool_search"}],
            "input": "Search for Gmail tools."
        });
        let context =
            super::super::transform_codex_chat::build_codex_tool_context_from_request(&request);
        let output = collect_with_context(
            vec![
                "data: {\"id\":\"chatcmpl_tool_search\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_tool_search_1\",\"type\":\"function\",\"function\":{\"name\":\"tool_search\"}}]}}]}\n\n",
                "data: {\"id\":\"chatcmpl_tool_search\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"query\\\":\\\"Gmail search emails\\\",\\\"limit\\\":10}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n",
            ],
            context,
        )
        .await;

        assert!(output.contains("\"type\":\"tool_search_call\""));
        assert!(output.contains("\"execution\":\"client\""));
        assert!(output.contains("\"call_id\":\"call_tool_search_1\""));
        assert!(output.contains("\"query\":\"Gmail search emails\""));
    }

    #[tokio::test]
    async fn error_frame_after_done_does_not_emit_second_terminal_event() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_t\",\"choices\":[{\"delta\":{\"content\":\"Hi\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
            "event: error\ndata: {\"error\":{\"message\":\"late\"}}\n\n",
        ])
        .await;
        assert_eq!(output.matches("event: response.completed").count(), 1);
        assert_eq!(output.matches("event: response.failed").count(), 0);
    }

    #[tokio::test]
    async fn transport_error_after_done_does_not_emit_second_terminal_event() {
        let upstream = stream::iter(vec![
            Ok(Bytes::from_static(
                b"data: {\"id\":\"chatcmpl_t\",\"choices\":[{\"delta\":{\"content\":\"Hi\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            )),
            Err(std::io::Error::other("reset")),
        ]);
        let converted = create_responses_sse_stream_from_chat(upstream);
        let bytes: Vec<Bytes> = converted.map(|item| item.unwrap()).collect().await;
        let output = String::from_utf8(bytes.concat()).unwrap();
        assert_eq!(output.matches("event: response.completed").count(), 1);
        assert_eq!(output.matches("event: response.failed").count(), 0);
    }

    #[tokio::test]
    async fn reasoning_after_tool_call_opens_a_second_reasoning_item() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_r2\",\"choices\":[{\"delta\":{\"reasoning_content\":\"First thought. \"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_r2\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"shell\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_r2\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Second thought.\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_r2\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);

        // Per reasoning item id: the ordered lifecycle event types.
        let mut lifecycles: Vec<(String, Vec<String>)> = Vec::new();
        for event in &events {
            let kind = event["type"].as_str().unwrap_or_default().to_string();
            let item_id = match kind.as_str() {
                "response.output_item.added" | "response.output_item.done"
                    if event["item"]["type"] == "reasoning" =>
                {
                    event["item"]["id"].as_str().unwrap().to_string()
                }
                "response.reasoning_summary_text.delta"
                | "response.reasoning_summary_text.done" => {
                    event["item_id"].as_str().unwrap().to_string()
                }
                _ => continue,
            };
            match lifecycles.iter_mut().find(|(id, _)| *id == item_id) {
                Some((_, kinds)) => kinds.push(kind),
                None => lifecycles.push((item_id, vec![kind])),
            }
        }

        assert_eq!(lifecycles.len(), 2, "{lifecycles:?}");
        assert_ne!(lifecycles[0].0, lifecycles[1].0);
        for (id, kinds) in &lifecycles {
            assert_eq!(
                kinds,
                &vec![
                    "response.output_item.added".to_string(),
                    "response.reasoning_summary_text.delta".to_string(),
                    "response.reasoning_summary_text.done".to_string(),
                    "response.output_item.done".to_string(),
                ],
                "reasoning item {id}"
            );
        }

        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .expect("response.completed");
        let reasoning_texts: Vec<&str> = completed["response"]["output"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == "reasoning")
            .filter_map(|item| item["summary"][0]["text"].as_str())
            .collect();
        assert_eq!(reasoning_texts, vec!["First thought. ", "Second thought."]);
        let output_indexes: Vec<u64> = events
            .iter()
            .filter(|event| event["type"] == "response.output_item.added")
            .filter_map(|event| event["output_index"].as_u64())
            .collect();
        let unique: std::collections::HashSet<u64> = output_indexes.iter().copied().collect();
        assert_eq!(
            unique.len(),
            output_indexes.len(),
            "fresh output_index per item: {output_indexes:?}"
        );
    }

    #[tokio::test]
    async fn stream_error_emits_failed_without_completed() {
        let upstream = stream::iter(vec![Err::<Bytes, std::io::Error>(std::io::Error::other(
            "boom",
        ))]);
        let converted = create_responses_sse_stream_from_chat(upstream);
        let bytes: Vec<Bytes> = converted.map(|item| item.unwrap()).collect().await;
        let output = String::from_utf8(bytes.concat()).unwrap();

        assert!(output.contains("event: response.failed"));
        assert!(!output.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn stream_end_with_output_without_finish_reason_emits_incomplete_without_failed() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_truncated\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
        ])
        .await;

        assert!(output.contains("event: response.completed"));
        assert!(output.contains("\"status\":\"incomplete\""));
        assert!(output.contains("\"incomplete_details\":{\"reason\":\"max_output_tokens\"}"));
        assert!(!output.contains("event: response.failed"));
    }

    #[tokio::test]
    async fn stream_end_without_output_or_finish_reason_emits_failed_without_completed() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_truncated\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{}}]}\n\n",
        ])
        .await;

        assert!(output.contains("event: response.failed"));
        assert!(output.contains("stream_truncated"));
        assert!(!output.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn chat_sse_error_event_emits_failed_without_completed() {
        let output = collect(vec![
            "event: error\ndata: {\"error\":{\"message\":\"bad request\",\"type\":\"invalid_request_error\"}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.failed"));
        assert!(output.contains("bad request"));
        assert!(output.contains("invalid_request_error"));
        assert!(!output.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn chat_sse_data_only_error_emits_failed_without_completed() {
        let output = collect(vec![
            "data: {\"error\":{\"message\":\"quota exceeded\",\"code\":\"rate_limit_exceeded\"}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.failed"));
        assert!(output.contains("quota exceeded"));
        assert!(output.contains("rate_limit_exceeded"));
        assert!(!output.contains("event: response.completed"));
    }

    fn terminal_response(output: &str) -> Value {
        parse_sse_events(output)
            .into_iter()
            .find(|event| {
                matches!(
                    event["type"].as_str(),
                    Some("response.completed" | "response.failed")
                )
            })
            .map(|event| event["response"].clone())
            .expect("terminal response event")
    }

    fn function_call_items(response: &Value) -> Vec<Value> {
        response["output"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == "function_call")
            .cloned()
            .collect()
    }

    fn output_text(response: &Value) -> String {
        response["output"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == "message")
            .flat_map(|item| item["content"].as_array().cloned().unwrap_or_default())
            .filter_map(|part| part["text"].as_str().map(str::to_string))
            .collect()
    }

    #[tokio::test]
    async fn placeholder_error_fields_do_not_fail_the_stream() {
        for placeholder in ["null", "{}", "false", "{\"message\":\"\"}"] {
            let first = format!(
                "data: {{\"id\":\"c\",\"model\":\"m\",\"error\":{placeholder},\"choices\":[{{\"delta\":{{\"content\":\"Hel\"}}}}]}}\n\n"
            );
            let second = format!(
                "data: {{\"id\":\"c\",\"model\":\"m\",\"error\":{placeholder},\"choices\":[{{\"delta\":{{\"content\":\"lo\"}},\"finish_reason\":\"stop\"}}]}}\n\n"
            );
            let output = collect(vec![&first, &second, "data: [DONE]\n\n"]).await;

            assert!(
                !output.contains("event: response.failed"),
                "placeholder {placeholder} failed the stream"
            );
            let response = terminal_response(&output);
            assert_eq!(response["status"], "completed", "placeholder {placeholder}");
            assert_eq!(output_text(&response), "Hello", "placeholder {placeholder}");
        }
    }

    #[tokio::test]
    async fn single_frame_message_fake_stream_yields_message_and_tool_calls() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"message\":{\"role\":\"assistant\",\"content\":\"Checking\",\"tool_calls\":[{\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Tokyo\\\"}\"}},{\"id\":\"call_b\",\"type\":\"function\",\"function\":{\"name\":\"get_time\",\"arguments\":{\"tz\":\"JST\"}}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        let response = terminal_response(&output);
        assert_eq!(response["status"], "completed");
        assert_eq!(output_text(&response), "Checking");
        let calls = function_call_items(&response);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["call_id"], "call_a");
        assert_eq!(calls[0]["name"], "get_weather");
        assert_eq!(
            serde_json::from_str::<Value>(calls[0]["arguments"].as_str().unwrap()).unwrap(),
            json!({"city": "Tokyo"})
        );
        assert_eq!(calls[1]["call_id"], "call_b");
        assert_eq!(
            serde_json::from_str::<Value>(calls[1]["arguments"].as_str().unwrap()).unwrap(),
            json!({"tz": "JST"})
        );
    }

    #[tokio::test]
    async fn refusal_delta_becomes_output_text() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"refusal\":\"I can't help \"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"refusal\":\"with that.\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        let response = terminal_response(&output);
        assert_eq!(response["status"], "completed");
        assert_eq!(output_text(&response), "I can't help with that.");
    }

    #[tokio::test]
    async fn legacy_function_call_delta_becomes_function_call_item() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"function_call\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\"}}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"function_call\":{\"arguments\":\"\\\"Paris\\\"}\"}},\"finish_reason\":\"function_call\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        let response = terminal_response(&output);
        let calls = function_call_items(&response);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["name"], "get_weather");
        assert_eq!(
            serde_json::from_str::<Value>(calls[0]["arguments"].as_str().unwrap()).unwrap(),
            json!({"city": "Paris"})
        );
    }

    #[tokio::test]
    async fn parallel_tool_calls_without_index_stay_separate() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\\\"a\\\"}\"}},{\"id\":\"call_b\",\"type\":\"function\",\"function\":{\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\\\"b\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        let response = terminal_response(&output);
        let calls = function_call_items(&response);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["call_id"], "call_a");
        assert_eq!(
            serde_json::from_str::<Value>(calls[0]["arguments"].as_str().unwrap()).unwrap(),
            json!({"path": "a"})
        );
        assert_eq!(calls[1]["call_id"], "call_b");
        assert_eq!(
            serde_json::from_str::<Value>(calls[1]["arguments"].as_str().unwrap()).unwrap(),
            json!({"path": "b"})
        );
    }

    #[tokio::test]
    async fn mid_stream_error_keeps_code_and_type() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "data: {\"error\":{\"message\":\"m\",\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\"}}\n\n",
        ])
        .await;

        assert!(!output.contains("event: response.completed"));
        let response = terminal_response(&output);
        assert_eq!(response["status"], "failed");
        assert_eq!(response["error"]["message"], "m");
        assert_eq!(response["error"]["type"], "invalid_request_error");
        assert_eq!(response["error"]["code"], "context_length_exceeded");
    }

    #[tokio::test]
    async fn mid_stream_error_keeps_numeric_code() {
        let output = collect(vec![
            "data: {\"error\":{\"message\":\"insufficient balance\",\"code\":1008}}\n\n",
        ])
        .await;

        let response = terminal_response(&output);
        assert_eq!(response["status"], "failed");
        assert_eq!(response["error"]["message"], "insufficient balance");
        assert_eq!(response["error"]["code"], 1008);
    }

    #[tokio::test]
    async fn json_chat_completion_body_converts_to_full_response_lifecycle() {
        // 美化打印且含空行的 JSON，分多段到达：不能被按 SSE 块切开
        let body = "{\n  \"id\": \"chatcmpl_json\",\n  \"object\": \"chat.completion\",\n  \"created\": 7,\n  \"model\": \"gpt-x\",\n\n  \"choices\": [{\n    \"index\": 0,\n    \"message\": {\"role\": \"assistant\", \"content\": \"Hello\\n\\nworld\"},\n\n    \"finish_reason\": \"stop\"\n  }],\n  \"usage\": {\"prompt_tokens\": 5, \"completion_tokens\": 3, \"total_tokens\": 8}\n}\n";
        let (head, tail) = body.split_at(body.len() / 2);
        let output = collect(vec![head, tail]).await;

        let types: Vec<String> = parse_sse_events(&output)
            .iter()
            .filter_map(|event| event["type"].as_str().map(str::to_string))
            .collect();
        assert_eq!(types.first().map(String::as_str), Some("response.created"));
        assert_eq!(types.last().map(String::as_str), Some("response.completed"));
        assert!(!output.contains("event: response.failed"));

        let response = terminal_response(&output);
        assert_eq!(response["status"], "completed");
        assert_eq!(output_text(&response), "Hello\n\nworld");
        assert_eq!(response["usage"]["input_tokens"], 5);
        assert_eq!(response["usage"]["output_tokens"], 3);
    }

    #[tokio::test]
    async fn json_base_resp_error_envelope_emits_failed_with_code() {
        let output = collect(vec![
            "{\"base_resp\":{\"status_code\":1004,\"status_msg\":\"login fail: invalid api key\"}}",
        ])
        .await;

        assert!(!output.contains("stream_truncated"));
        assert!(!output.contains("event: response.completed"));
        let response = terminal_response(&output);
        assert_eq!(response["status"], "failed");
        assert_eq!(response["error"]["message"], "login fail: invalid api key");
        assert_eq!(response["error"]["code"], 1004);
    }

    #[tokio::test]
    async fn json_error_envelope_emits_failed_with_type_and_code() {
        let output = collect(vec![
            "{\"error\":{\"message\":\"Insufficient balance\",\"type\":\"billing_error\",\"code\":\"insufficient_quota\"}}\n",
        ])
        .await;

        let response = terminal_response(&output);
        assert_eq!(response["status"], "failed");
        assert_eq!(response["error"]["message"], "Insufficient balance");
        assert_eq!(response["error"]["type"], "billing_error");
        assert_eq!(response["error"]["code"], "insufficient_quota");
    }

    #[tokio::test]
    async fn final_frame_without_trailing_blank_line_completes_with_usage() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2,\"total_tokens\":6}}",
        ])
        .await;

        let response = terminal_response(&output);
        assert_eq!(response["status"], "completed");
        assert!(response.get("incomplete_details").is_none());
        assert_eq!(output_text(&response), "Hi");
        assert_eq!(response["usage"]["input_tokens"], 4);
        assert_eq!(response["usage"]["output_tokens"], 2);
    }

    #[tokio::test]
    async fn final_done_without_trailing_blank_line_completes() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n",
            "data: [DONE]",
        ])
        .await;

        let response = terminal_response(&output);
        assert_eq!(response["status"], "completed");
        assert_eq!(output.matches("event: response.completed").count(), 1);
    }

    #[tokio::test]
    async fn non_json_body_is_used_as_failure_message() {
        let output = collect(vec!["Service temporarily unavailable"]).await;

        let response = terminal_response(&output);
        assert_eq!(response["status"], "failed");
        assert_eq!(
            response["error"]["message"],
            "Service temporarily unavailable"
        );
        assert!(!output.contains("stream_truncated"));
    }

    #[tokio::test]
    async fn done_without_any_choice_emits_failed() {
        for chunks in [
            vec!["data: [DONE]\n\n"],
            vec![
                "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":0,\"total_tokens\":3}}\n\n",
                "data: [DONE]\n\n",
            ],
        ] {
            let output = collect(chunks).await;

            assert!(!output.contains("event: response.completed"), "{output}");
            let response = terminal_response(&output);
            assert_eq!(response["status"], "failed");
            assert_eq!(
                response["error"]["message"],
                "No chat completion choices in upstream SSE"
            );
        }
    }

    #[tokio::test]
    async fn stream_cut_inside_tool_arguments_marks_tool_incomplete() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"exec_command\",\"arguments\":\"{\\\"cmd\\\":\\\"rm -\"}}]}}]}\n\n",
        ])
        .await;

        assert!(!output.contains("event: response.function_call_arguments.done"));
        let response = terminal_response(&output);
        assert_eq!(response["status"], "incomplete");
        let calls = function_call_items(&response);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["status"], "incomplete");
    }

    #[tokio::test]
    async fn content_filter_finish_reason_is_incomplete() {
        for reason in ["content_filter", "sensitive"] {
            let chunk = format!(
                "data: {{\"id\":\"c\",\"model\":\"m\",\"choices\":[{{\"delta\":{{\"content\":\"partial\"}},\"finish_reason\":\"{reason}\"}}]}}\n\n"
            );
            let output = collect(vec![&chunk, "data: [DONE]\n\n"]).await;

            let response = terminal_response(&output);
            assert_eq!(response["status"], "incomplete", "{reason}");
            assert_eq!(
                response["incomplete_details"]["reason"], "content_filter",
                "{reason}"
            );
        }
    }

    #[tokio::test]
    async fn trailing_stop_does_not_override_earlier_length() {
        let output = collect(vec![
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"cut\"},\"finish_reason\":\"length\"}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        let response = terminal_response(&output);
        assert_eq!(response["status"], "incomplete");
        assert_eq!(
            response["incomplete_details"]["reason"],
            "max_output_tokens"
        );
    }
}
