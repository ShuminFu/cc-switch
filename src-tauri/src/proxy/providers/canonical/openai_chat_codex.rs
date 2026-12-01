//! OpenAI Chat codec 的 Codex 一侧（REF-13 PR 3）：Codex Responses 客户端经
//! [`super::openai_responses`] 解码后发往 OpenAI 兼容上游时使用的请求编码、
//! 响应解码与流解码。
//!
//! 与 Claude 一侧（`openai_chat.rs`）分开，是因为两条旧桥接对同一协议的处理
//! 不同：这里推理以 `reasoning_content` 回放、工具定义原样透传、上游流里的
//! `<think>` 前缀拆成推理、工具调用按 Chat 索引顺序放行，等等。
//!
//! 横切处理留在原处：`collapse_system_messages_to_head`（MiniMax 只接受首条
//! system）、`backfill_tool_call_reasoning_placeholders`（kimi / DeepSeek 要求
//! 工具调用消息带 `reasoning_content`）、`apply_reasoning_options`（按供应商声明的
//! reasoning 能力改写参数）与 `inject_openai_stream_include_usage` 仍复用
//! `transform_codex_chat.rs` / `transform.rs` 的实现。

use super::{
    BlockDelta, BlockStart, ContentPart, ImageSource, Message, MessageContent, Request, Response,
    StopReason, StreamEvent, ToolChoice, Usage,
};
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::{
    canonical_json_string, canonicalize_tool_arguments, canonicalize_tool_arguments_str,
};
use crate::proxy::providers::codex_chat_common::{
    extract_reasoning_field_text, split_leading_think_block, strip_leading_think_open_tag,
};
use crate::proxy::providers::streaming_codex_chat::{
    extract_chat_sse_error, leading_think_prefix_decision, ThinkPrefixDecision,
};
use crate::proxy::providers::transform::{inject_openai_stream_include_usage, is_openai_o_series};
use crate::proxy::providers::transform_codex_chat::{
    apply_reasoning_options, backfill_tool_call_reasoning_placeholders, chat_reasoning_text,
    collapse_system_messages_to_head, EXTRA_CHAT_PASSTHROUGH_FIELDS,
};
use crate::proxy::sse::SseEvent;
use serde_json::{json, Value};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// 请求编码
// ---------------------------------------------------------------------------

pub(super) fn encode_request(
    request: Request,
    reasoning_config: Option<&CodexChatReasoningConfig>,
) -> Result<Value, ProxyError> {
    let mut result = json!({});
    if let Some(model) = &request.model {
        result["model"] = model.clone();
    }

    let mut messages: Vec<Value> = request
        .system
        .iter()
        .map(|text| json!({"role": "system", "content": text}))
        .collect();
    for message in &request.messages {
        encode_message(message, &mut messages);
    }
    // 必须在推理全部归属之后再补占位，过早注入会污染真实思考
    backfill_tool_call_reasoning_placeholders(&mut messages);
    result["messages"] = json!(collapse_system_messages_to_head(messages));

    let model = request.model.as_ref().and_then(Value::as_str).unwrap_or("");
    if let Some(max_tokens) = request.max_tokens {
        if is_openai_o_series(model) {
            result["max_completion_tokens"] = max_tokens;
        } else {
            result["max_tokens"] = max_tokens;
        }
    }
    for key in ["max_tokens", "max_completion_tokens"] {
        if let Some(value) = request.openai_passthrough.get(key) {
            result[key] = value.clone();
        }
    }
    for (key, value) in [
        ("temperature", request.temperature),
        ("top_p", request.top_p),
        ("stream", request.stream),
    ] {
        if let Some(value) = value {
            result[key] = value;
        }
    }

    let reasoning_body = match &request.reasoning {
        Some(reasoning) => json!({ "reasoning": reasoning }),
        None => json!({}),
    };
    apply_reasoning_options(&mut result, &reasoning_body, model, reasoning_config);

    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .into_iter()
            .map(|tool| {
                let function = tool.openai_function.unwrap_or_else(|| {
                    let mut function = json!({
                        "name": tool.name,
                        "description": tool.description.unwrap_or(Value::Null),
                        "parameters": tool.input_schema
                    });
                    if let Some(strict) = tool.strict {
                        function["strict"] = strict;
                    }
                    function
                });
                json!({"type": "function", "function": function})
            })
            .collect();
        result["tools"] = json!(tools);
    }

    if let Some(choice) = request.tool_choice {
        result["tool_choice"] = match choice {
            ToolChoice::Auto => json!("auto"),
            ToolChoice::Any => json!("required"),
            ToolChoice::None => json!("none"),
            ToolChoice::Tool { name } => json!({"type": "function", "function": {"name": name}}),
            ToolChoice::Other(value) => value,
        };
    }

    for key in EXTRA_CHAT_PASSTHROUGH_FIELDS {
        let value = if *key == "parallel_tool_calls" {
            request.parallel_tool_calls.clone()
        } else {
            request.openai_passthrough.get(*key).cloned()
        };
        if let Some(value) = value {
            result[*key] = value;
        }
    }

    // 严格的 OpenAI 兼容上游（vLLM、企业网关）拒绝没有非空 tools 的
    // tool_choice / parallel_tool_calls
    let has_tools = result
        .get("tools")
        .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()));
    if !has_tools {
        if let Some(obj) = result.as_object_mut() {
            obj.remove("tool_choice");
            obj.remove("parallel_tool_calls");
        }
    }
    // 流式下显式要求末尾的 usage chunk（与 Claude→Chat 路径共用）
    inject_openai_stream_include_usage(&mut result);
    Ok(result)
}

fn encode_message(message: &Message, out: &mut Vec<Value>) {
    let role = message.role.as_str();
    let mut msg = match &message.content {
        MessageContent::Parts(parts)
            if parts
                .iter()
                .any(|part| matches!(part, ContentPart::ToolResult { .. })) =>
        {
            for part in parts {
                if let ContentPart::ToolResult {
                    tool_use_id,
                    content,
                    ..
                } = part
                {
                    out.push(json!({
                        "role": "tool",
                        "tool_call_id": tool_use_id,
                        "content": super::openai_chat::tool_result_text(content)
                    }));
                }
            }
            return;
        }
        MessageContent::Parts(parts)
            if parts
                .iter()
                .any(|part| matches!(part, ContentPart::ToolUse { .. })) =>
        {
            let tool_calls: Vec<Value> = parts
                .iter()
                .filter_map(|part| match part {
                    ContentPart::ToolUse {
                        id,
                        name,
                        input,
                        arguments,
                    } => Some(json!({
                        "id": id,
                        "type": "function",
                        "function": {
                            "name": name,
                            "arguments": arguments
                                .clone()
                                .unwrap_or_else(|| canonical_json_string(input))
                        }
                    })),
                    _ => None,
                })
                .collect();
            json!({"role": role, "content": null, "tool_calls": tool_calls})
        }
        MessageContent::Parts(parts) => {
            let content: Vec<Value> = parts.iter().filter_map(encode_part).collect();
            json!({"role": role, "content": content})
        }
        MessageContent::Text(text) => json!({"role": role, "content": text}),
        MessageContent::Missing => json!({"role": role, "content": null}),
        MessageContent::Opaque(value) => json!({"role": role, "content": value}),
    };
    if let Some(reasoning) = &message.reasoning {
        msg["reasoning_content"] = json!(reasoning);
    }
    out.push(msg);
}

fn encode_part(part: &ContentPart) -> Option<Value> {
    Some(match part {
        ContentPart::Text { text } | ContentPart::Refusal { text } => {
            json!({"type": "text", "text": text})
        }
        ContentPart::Image { source } => {
            let image_url = match source {
                ImageSource::OpenAi(image_url) => image_url.clone(),
                ImageSource::Url { url } => json!({ "url": url }),
                ImageSource::Base64 { media_type, data } => {
                    json!({ "url": format!("data:{media_type};base64,{data}") })
                }
            };
            json!({"type": "image_url", "image_url": image_url})
        }
        ContentPart::File { file } => json!({"type": "file", "file": file}),
        ContentPart::Audio { input_audio } => {
            json!({"type": "input_audio", "input_audio": input_audio})
        }
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// 响应解码
// ---------------------------------------------------------------------------

pub(super) fn decode_response(body: Value) -> Result<Response, ProxyError> {
    let choice = body
        .get("choices")
        .and_then(Value::as_array)
        .ok_or_else(|| ProxyError::TransformError("No choices in chat response".to_string()))?
        .first()
        .ok_or_else(|| ProxyError::TransformError("Empty choices in chat response".to_string()))?;
    let message = choice
        .get("message")
        .ok_or_else(|| ProxyError::TransformError("No message in chat choice".to_string()))?;

    let mut content = Vec::new();
    // 推理：reasoning_content 等字段，或正文开头的 <think>…</think>
    if let Some(text) = chat_reasoning_text(message).filter(|text| !text.is_empty()) {
        content.push(ContentPart::Reasoning {
            text,
            signature: None,
        });
    }

    let non_empty = |text: Option<&str>| text.filter(|t| !t.is_empty()).map(str::to_string);
    if let Some(text) = message.get("content").and_then(Value::as_str) {
        let text = split_leading_think_block(text)
            .map(|(_reasoning, answer)| answer)
            .unwrap_or_else(|| text.to_string());
        if !text.is_empty() {
            content.push(ContentPart::Text { text });
        }
    } else if let Some(parts) = message.get("content").and_then(Value::as_array) {
        for part in parts {
            match part.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" | "output_text" => {
                    if let Some(text) = non_empty(part.get("text").and_then(Value::as_str)) {
                        content.push(ContentPart::Text { text });
                    }
                }
                "refusal" => {
                    if let Some(text) = non_empty(part.get("refusal").and_then(Value::as_str)) {
                        content.push(ContentPart::Refusal { text });
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(text) = non_empty(message.get("refusal").and_then(Value::as_str)) {
        content.push(ContentPart::Refusal { text });
    }

    let tool_use = |id: String, function: &Value| {
        let arguments = canonicalize_tool_arguments(function.get("arguments"));
        ContentPart::ToolUse {
            id,
            name: function
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            input: serde_json::from_str(&arguments).unwrap_or(Value::Null),
            arguments: Some(arguments),
        }
    };
    let has_name = |function: &Value| {
        !function
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .is_empty()
    };
    if let Some(tool_calls) = message.get("tool_calls").and_then(Value::as_array) {
        for (index, tool_call) in tool_calls.iter().enumerate() {
            let function = tool_call.get("function").unwrap_or(&Value::Null);
            // 有些模型会生成没有名字的工具调用
            if !has_name(function) {
                log::warn!("[Codex] Skipping tool call with missing name");
                continue;
            }
            let id = tool_call
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("call_{index}"));
            content.push(tool_use(id, function));
        }
    } else if let Some(function_call) = message.get("function_call") {
        if has_name(function_call) {
            let id = function_call
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .unwrap_or("call_0")
                .to_string();
            content.push(tool_use(id, function_call));
        } else {
            log::warn!("[Codex] Skipping legacy function_call with missing name");
        }
    }

    Ok(Response {
        id: body.get("id").and_then(Value::as_str).map(str::to_string),
        model: body
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        created: body.get("created").and_then(Value::as_u64),
        content,
        stop_reason: choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .map(StopReason::from_openai_finish),
        usage: Usage::default(),
        openai_usage: body.get("usage").cloned(),
    })
}

// ---------------------------------------------------------------------------
// 流解码
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct ItemState {
    index: Option<u32>,
    text: String,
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
struct ToolCallState {
    index: Option<u32>,
    call_id: String,
    name: String,
    arguments: String,
    reasoning_content: String,
    done: bool,
}

/// Chat SSE → 规范化块事件（Codex 一侧）。
///
/// 与 Claude 一侧的差异：推理只有一个块，一旦关闭后续推理增量仍发往该块；
/// 正文开头的 `<think>` 拆成推理；工具调用按 Chat 索引连续放行（迟到的
/// id / 名字不会打乱顺序），结束时补齐从未凑齐 id / 名字的调用；每个工具
/// 调用记录归属于它的推理。
#[derive(Debug, Default)]
pub(super) struct StreamDecoder {
    started: bool,
    completed: bool,
    failed: bool,
    next_index: u32,
    reasoning: ItemState,
    text: ItemState,
    think_mode: InlineThinkMode,
    think_buffer: String,
    tools: BTreeMap<usize, ToolCallState>,
    next_tool_index_to_add: usize,
    /// 是否已有条目完成（推理 / 文本 / 工具）
    has_output: bool,
    finish_reason: Option<String>,
}

impl StreamDecoder {
    pub(super) fn failed(&self) -> bool {
        self.failed
    }

    fn next_index(&mut self) -> u32 {
        let index = self.next_index;
        self.next_index += 1;
        index
    }

    pub(super) fn on_event(&mut self, event: SseEvent) -> Vec<StreamEvent> {
        if event.data.trim() == "[DONE]" {
            return self.finalize();
        }
        let Ok(chunk) = serde_json::from_str::<Value>(&event.data) else {
            return Vec::new();
        };
        if event.event.as_deref() == Some("error") || chunk.get("error").is_some() {
            let (message, error_type) = extract_chat_sse_error(&chunk);
            self.failed = true;
            self.completed = true;
            return vec![StreamEvent::Error {
                kind: error_type.unwrap_or_default(),
                message,
            }];
        }
        self.on_chunk(&chunk)
    }

    pub(super) fn finish(&mut self) -> Vec<StreamEvent> {
        if self.completed || self.finish_reason.is_some() {
            return self.finalize();
        }
        if self.has_substantive_output() {
            // 上游中途截断但已有输出：按 length 收尾，避免 Codex 把截断当正常完成
            self.finish_reason = Some("length".to_string());
            return self.finalize();
        }
        self.completed = true;
        vec![StreamEvent::Error {
            kind: "stream_truncated".to_string(),
            message: "Upstream Chat Completions stream ended before sending finish_reason"
                .to_string(),
        }]
    }

    fn ensure_started(&mut self, out: &mut Vec<StreamEvent>) {
        if !self.started {
            self.started = true;
            out.push(StreamEvent::MessageStart {
                id: String::new(),
                model: String::new(),
                usage: Usage::default(),
            });
        }
    }

    fn on_chunk(&mut self, chunk: &Value) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        let id = chunk.get("id").and_then(Value::as_str).map(str::to_string);
        let model = chunk
            .get("model")
            .and_then(Value::as_str)
            .filter(|model| !model.is_empty())
            .map(str::to_string);
        let created = chunk.get("created").and_then(Value::as_u64);
        if id.is_some() || model.is_some() || created.is_some() {
            out.push(StreamEvent::Metadata {
                id,
                model,
                created,
                usage: None,
                openai_usage: None,
            });
        }
        self.ensure_started(&mut out);

        if let Some(usage) = chunk.get("usage").filter(|v| !v.is_null()) {
            out.push(StreamEvent::Metadata {
                id: None,
                model: None,
                created: None,
                usage: None,
                openai_usage: Some(usage.clone()),
            });
        }

        let Some(choice) = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
        else {
            return out;
        };

        if let Some(delta) = choice.get("delta") {
            if let Some(reasoning) = extract_reasoning_field_text(delta) {
                self.push_reasoning(&reasoning, &mut out);
                self.append_reasoning_to_active_tools(&reasoning);
            }
            if let Some(content) = delta.get("content").and_then(Value::as_str) {
                if !content.is_empty() {
                    self.push_content(content, &mut out);
                }
            }
            if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
                self.flush_inline_think(&mut out);
                let reasoning_for_tool_call = (!self.reasoning.text.trim().is_empty())
                    .then(|| self.reasoning.text.trim().to_string());
                self.close_reasoning(&mut out);
                for tool_call in tool_calls {
                    self.push_tool_call(tool_call, reasoning_for_tool_call.as_deref(), &mut out);
                }
            }
        }

        if let Some(finish_reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish_reason = Some(finish_reason.to_string());
        }
        out
    }

    fn push_reasoning(&mut self, delta: &str, out: &mut Vec<StreamEvent>) {
        let index = match self.reasoning.index {
            Some(index) => index,
            None => {
                let index = self.next_index();
                self.reasoning.index = Some(index);
                out.push(StreamEvent::BlockStart {
                    index,
                    block: BlockStart::Reasoning,
                });
                index
            }
        };
        self.reasoning.text.push_str(delta);
        out.push(StreamEvent::BlockDelta {
            index,
            delta: BlockDelta::Reasoning(delta.to_string()),
        });
    }

    fn push_text(&mut self, delta: &str, out: &mut Vec<StreamEvent>) {
        let index = match self.text.index {
            Some(index) => index,
            None => {
                let index = self.next_index();
                self.text.index = Some(index);
                out.push(StreamEvent::BlockStart {
                    index,
                    block: BlockStart::Text {
                        initial: String::new(),
                    },
                });
                index
            }
        };
        self.text.text.push_str(delta);
        out.push(StreamEvent::BlockDelta {
            index,
            delta: BlockDelta::Text(delta.to_string()),
        });
    }

    fn close_reasoning(&mut self, out: &mut Vec<StreamEvent>) {
        if let Some(index) = self.reasoning.index.filter(|_| !self.reasoning.done) {
            self.reasoning.done = true;
            self.has_output = true;
            out.push(StreamEvent::BlockStop { index });
        }
    }

    fn close_text(&mut self, out: &mut Vec<StreamEvent>) {
        if let Some(index) = self.text.index.filter(|_| !self.text.done) {
            self.text.done = true;
            self.has_output = true;
            out.push(StreamEvent::BlockStop { index });
        }
    }

    fn push_content(&mut self, delta: &str, out: &mut Vec<StreamEvent>) {
        match self.think_mode {
            InlineThinkMode::Text => {
                self.close_reasoning(out);
                self.push_text(delta, out);
            }
            InlineThinkMode::Detecting => {
                self.think_buffer.push_str(delta);
                match leading_think_prefix_decision(&self.think_buffer) {
                    ThinkPrefixDecision::NeedMore => {}
                    ThinkPrefixDecision::Reasoning => {
                        self.think_mode = InlineThinkMode::Reasoning;
                        self.drain_complete_inline_think(out);
                    }
                    ThinkPrefixDecision::Text => {
                        self.think_mode = InlineThinkMode::Text;
                        let text = std::mem::take(&mut self.think_buffer);
                        self.close_reasoning(out);
                        self.push_text(&text, out);
                    }
                }
            }
            InlineThinkMode::Reasoning => {
                self.think_buffer.push_str(delta);
                self.drain_complete_inline_think(out);
            }
        }
    }

    fn emit_think_split(&mut self, reasoning: &str, answer: &str, out: &mut Vec<StreamEvent>) {
        if !reasoning.is_empty() {
            self.push_reasoning(reasoning, out);
            self.close_reasoning(out);
        }
        if !answer.is_empty() {
            self.push_text(answer, out);
        }
    }

    fn drain_complete_inline_think(&mut self, out: &mut Vec<StreamEvent>) {
        let Some((reasoning, answer)) = split_leading_think_block(&self.think_buffer) else {
            return;
        };
        self.think_mode = InlineThinkMode::Text;
        self.think_buffer.clear();
        self.emit_think_split(&reasoning, &answer, out);
    }

    fn flush_inline_think(&mut self, out: &mut Vec<StreamEvent>) {
        match self.think_mode {
            InlineThinkMode::Text => {}
            InlineThinkMode::Detecting => {
                self.think_mode = InlineThinkMode::Text;
                let text = std::mem::take(&mut self.think_buffer);
                if !text.is_empty() {
                    self.close_reasoning(out);
                    self.push_text(&text, out);
                }
            }
            InlineThinkMode::Reasoning => {
                let buffered = std::mem::take(&mut self.think_buffer);
                self.think_mode = InlineThinkMode::Text;
                if let Some((reasoning, answer)) = split_leading_think_block(&buffered) {
                    self.emit_think_split(&reasoning, &answer, out);
                    return;
                }
                let reasoning = strip_leading_think_open_tag(&buffered).unwrap_or(buffered);
                if !reasoning.is_empty() {
                    self.push_reasoning(&reasoning, out);
                    self.close_reasoning(out);
                }
            }
        }
    }

    fn push_tool_call(
        &mut self,
        tool_call: &Value,
        reasoning: Option<&str>,
        out: &mut Vec<StreamEvent>,
    ) {
        let chat_index = tool_call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let function = tool_call.get("function").unwrap_or(&Value::Null);
        let args_delta = function
            .get("arguments")
            .and_then(Value::as_str)
            .unwrap_or("");

        let state = self.tools.entry(chat_index).or_default();
        let mut identity_changed = false;
        if let Some(id) = tool_call
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            identity_changed |= state.call_id != id;
            state.call_id = id.to_string();
        }
        if let Some(name) = function
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            identity_changed |= state.name != name;
            state.name = name.to_string();
        }
        state.arguments.push_str(args_delta);
        if state.reasoning_content.is_empty() {
            if let Some(reasoning) = reasoning.map(str::trim).filter(|value| !value.is_empty()) {
                state.reasoning_content = reasoning.to_string();
            }
        }
        if let Some(index) = state.index {
            if identity_changed {
                out.push(StreamEvent::BlockDelta {
                    index,
                    delta: BlockDelta::ToolIdentity {
                        id: state.call_id.clone(),
                        name: state.name.clone(),
                    },
                });
            }
            if !args_delta.is_empty() {
                out.push(StreamEvent::BlockDelta {
                    index,
                    delta: BlockDelta::ToolInputJson(args_delta.to_string()),
                });
            }
        }
        self.flush_ready_tool_calls(out);
    }

    /// 按 Chat 索引连续放行已凑齐 id 与名字的工具调用
    fn flush_ready_tool_calls(&mut self, out: &mut Vec<StreamEvent>) {
        loop {
            let key = self.next_tool_index_to_add;
            let Some(state) = self.tools.get(&key) else {
                break;
            };
            if state.index.is_some() || state.done {
                self.next_tool_index_to_add += 1;
                continue;
            }
            if state.call_id.is_empty() || state.name.is_empty() {
                break;
            }
            let index = self.next_index();
            let Some(state) = self.tools.get_mut(&key) else {
                continue;
            };
            state.index = Some(index);
            out.push(StreamEvent::BlockStart {
                index,
                block: BlockStart::ToolUse {
                    id: state.call_id.clone(),
                    name: state.name.clone(),
                    reasoning: Some(state.reasoning_content.clone()),
                },
            });
            if !state.arguments.is_empty() {
                out.push(StreamEvent::BlockDelta {
                    index,
                    delta: BlockDelta::ToolInputJson(state.arguments.clone()),
                });
            }
            self.next_tool_index_to_add += 1;
        }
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
            || !self.think_buffer.trim().is_empty()
            || self.has_output
            || self.tools.values().any(|state| {
                state.index.is_some()
                    || !state.call_id.trim().is_empty()
                    || !state.name.trim().is_empty()
                    || !state.arguments.trim().is_empty()
                    || !state.reasoning_content.trim().is_empty()
            })
    }

    fn finalize(&mut self) -> Vec<StreamEvent> {
        if self.completed {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.ensure_started(&mut out);
        self.flush_inline_think(&mut out);
        self.close_reasoning(&mut out);
        self.close_text(&mut out);
        self.finalize_tools(&mut out);
        out.push(StreamEvent::MessageDelta {
            stop_reason: self
                .finish_reason
                .as_deref()
                .map(StopReason::from_openai_finish),
            usage: None,
        });
        out.push(StreamEvent::MessageStop);
        self.completed = true;
        out
    }

    fn finalize_tools(&mut self, out: &mut Vec<StreamEvent>) {
        let keys: Vec<usize> = self.tools.keys().copied().collect();
        for key in keys {
            let Some((done, nameless, unstarted)) = self
                .tools
                .get(&key)
                .map(|state| (state.done, state.name.is_empty(), state.index.is_none()))
            else {
                continue;
            };
            if done {
                continue;
            }
            if nameless {
                if let Some(state) = self.tools.get_mut(&key) {
                    state.done = true;
                }
                log::warn!("[Codex] Skipping streaming tool call with missing name");
                continue;
            }
            let late_index = unstarted.then(|| self.next_index());
            let Some(state) = self.tools.get_mut(&key) else {
                continue;
            };
            if let Some(index) = late_index {
                state.index = Some(index);
                if state.call_id.is_empty() {
                    state.call_id = format!("call_{key}");
                }
                out.push(StreamEvent::BlockStart {
                    index,
                    block: BlockStart::ToolUse {
                        id: state.call_id.clone(),
                        name: state.name.clone(),
                        reasoning: Some(state.reasoning_content.clone()),
                    },
                });
            }
            state.done = true;
            self.has_output = true;
            out.push(StreamEvent::ToolUseStop {
                index: state.index.unwrap_or(0),
                arguments: canonicalize_tool_arguments_str(&state.arguments),
                reasoning: Some(state.reasoning_content.clone()),
                truncated: false,
            });
        }
    }
}
