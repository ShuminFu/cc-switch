//! Anthropic Messages codec 的上游一侧（REF-13 PR 3）：Codex Responses 客户端
//! 经 Anthropic 网关时使用的请求编码、响应解码与流解码。
//!
//! 本文件末尾是这条桥接的辅助：历史清理（`drop_incomplete_tool_turns` 等，
//! Anthropic 对 tool_use / tool_result 成对与首条 user 的要求）、thinking 回放校验
//! （`trailing_turn_supports_thinking`）、effort → thinking 预算映射，以及把 Anthropic
//! SSE 聚合成完整消息的 `anthropic_sse_to_message_value`。`[1m]` 后缀、Claude Code
//! 系统提示与缓存断点仍由 `forwarder.rs::build_codex_anthropic_body` 处理。

use super::anthropic::encode_part;
use super::codex_tools::encode_anthropic_thinking_block;
use super::openai_responses_upstream::{
    sanitize_anthropic_tool_use_input, sanitize_anthropic_tool_use_input_json,
};
use super::{
    BlockDelta, BlockStart, ContentPart, Message, MessageContent, Request, Response, StopReason,
    StreamEvent, ToolChoice, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonicalize_tool_arguments_str;
use crate::proxy::sse::{strip_sse_field, take_sse_block, SseEvent};
use crate::proxy::thinking_optimizer::{
    adaptive_thinking_is_default, thinking_cannot_be_disabled, uses_adaptive_thinking,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::collections::HashSet;

// ---------------------------------------------------------------------------
// 请求编码
// ---------------------------------------------------------------------------

fn empty_messages_error() -> ProxyError {
    ProxyError::InvalidRequest("cannot convert Codex request: empty messages".to_string())
}

fn encode_message(message: &Message) -> Value {
    let content: Vec<Value> = match &message.content {
        MessageContent::Parts(parts) => parts.iter().map(encode_part).collect(),
        MessageContent::Text(text) => vec![json!({"type": "text", "text": text})],
        MessageContent::Missing | MessageContent::Opaque(_) => Vec::new(),
    };
    json!({"role": message.role.as_str(), "content": content})
}

fn encode_tool(tool: &super::Tool) -> Option<Value> {
    let name = tool.name.trim();
    if name.is_empty() {
        return None;
    }
    let input_schema = Some(tool.input_schema.clone())
        .filter(|value| value.as_object().is_some_and(|object| !object.is_empty()))
        .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
    let mut encoded = json!({ "name": name, "input_schema": input_schema });
    if let Some(description) = tool.description.as_ref().and_then(Value::as_str) {
        encoded["description"] = json!(description);
    }
    if let Some(strict) = tool.strict.as_ref().and_then(Value::as_bool) {
        encoded["strict"] = json!(strict);
    }
    Some(encoded)
}

fn encode_tool_choice(choice: &ToolChoice) -> Value {
    match choice {
        ToolChoice::Any => json!({ "type": "any" }),
        ToolChoice::None => json!({ "type": "none" }),
        ToolChoice::Tool { name } => json!({ "type": "tool", "name": name }),
        // allowed_tools / 托管工具选择器等 Anthropic 不认识的形式降级为 auto，避免 400
        ToolChoice::Auto | ToolChoice::Other(_) => json!({ "type": "auto" }),
    }
}

pub(super) fn encode_request(
    request: Request,
    default_max_tokens: u64,
) -> Result<Value, ProxyError> {
    let mut result = json!({});
    let model = request.model.as_ref().and_then(Value::as_str).unwrap_or("");
    if let Some(model) = request.model.as_ref().and_then(Value::as_str) {
        result["model"] = json!(model);
    }
    if !request.system.is_empty() {
        result["system"] = json!(request.system.join("\n\n"));
    }

    // Anthropic 要求消息非空、首条为 user、工具调用与结果成对相邻
    let mut messages: Vec<Value> = request.messages.iter().map(encode_message).collect();
    drop_incomplete_tool_turns(&mut messages);
    drop_empty_messages(&mut messages);
    ensure_leading_user_message(&mut messages);
    if messages.is_empty() {
        return Err(empty_messages_error());
    }
    trim_trailing_assistant_text(&mut messages);
    drop_empty_messages(&mut messages);
    if messages.is_empty() {
        return Err(empty_messages_error());
    }
    let thinking_history_is_valid = trailing_turn_supports_thinking(&messages);
    result["messages"] = json!(messages);

    let reasoning_effort = request
        .reasoning
        .as_ref()
        .and_then(|reasoning| reasoning.get("effort"))
        .and_then(Value::as_str);
    let adaptive_model = uses_adaptive_thinking(model);
    let adaptive_by_default = adaptive_thinking_is_default(model);
    let cannot_disable_thinking = thinking_cannot_be_disabled(model);

    let max_tokens = request
        .max_tokens
        .as_ref()
        .and_then(Value::as_u64)
        .filter(|v| *v > 0)
        .unwrap_or(default_max_tokens);
    let mut thinking_enabled = false;
    let mut thinking_budget = reasoning_effort
        .and_then(effort_to_thinking_budget)
        .unwrap_or(0);
    let explicitly_disabled = reasoning_explicitly_disabled(reasoning_effort);
    let adaptive_should_think = adaptive_model
        && (adaptive_by_default
            || reasoning_effort
                .and_then(codex_effort_to_anthropic)
                .is_some());

    if !thinking_history_is_valid {
        if cannot_disable_thinking {
            return Err(ProxyError::InvalidRequest(
                "Anthropic model requires thinking, but the tool history has no signed thinking block to replay"
                    .to_string(),
            ));
        }
        if adaptive_should_think {
            result["thinking"] = json!({ "type": "disabled" });
        }
    } else if adaptive_should_think && (!explicitly_disabled || cannot_disable_thinking) {
        thinking_enabled = true;
        result["thinking"] = json!({ "type": "adaptive" });
        if let Some(effort) = reasoning_effort.and_then(codex_effort_to_anthropic) {
            result["output_config"] = json!({ "effort": effort });
        } else if explicitly_disabled && cannot_disable_thinking {
            // 不能关闭 thinking 的模型：`low` 最接近 Codex 显式的 `none`
            result["output_config"] = json!({ "effort": "low" });
        }
    } else if explicitly_disabled {
        result["thinking"] = json!({ "type": "disabled" });
    } else if thinking_budget > 0 {
        thinking_enabled = true;
        // budget 至多 max_tokens 的一半，给可见回答留余量；低于 1024 下限时关闭 thinking
        thinking_budget = thinking_budget.min(max_tokens / 2);
        if thinking_budget < 1024 {
            thinking_enabled = false;
        }
    }
    result["max_tokens"] = json!(max_tokens);

    if thinking_enabled && !adaptive_model {
        result["thinking"] = json!({
            "type": "enabled",
            "budget_tokens": thinking_budget
        });
    }

    if !thinking_enabled {
        if let Some(v) = &request.temperature {
            result["temperature"] = v.clone();
        }
        if let Some(v) = &request.top_p {
            result["top_p"] = v.clone();
        }
    }

    if let Some(v) = &request.stream {
        result["stream"] = v.clone();
    }

    let tools: Vec<Value> = request.tools.iter().filter_map(encode_tool).collect();
    let has_tools = !tools.is_empty();
    if has_tools {
        result["tools"] = json!(tools);
    }

    // Anthropic 不接受没有 tools 的 tool_choice（不可重试的 400）
    if has_tools {
        if let Some(choice) = &request.tool_choice {
            let mapped = encode_tool_choice(choice);
            let forced = matches!(choice, ToolChoice::Any | ToolChoice::Tool { .. });
            if thinking_enabled && forced {
                if cannot_disable_thinking {
                    return Err(ProxyError::InvalidRequest(
                        "Anthropic model requires adaptive thinking and cannot honor a forced tool_choice"
                            .to_string(),
                    ));
                }
                // thinking 下不能强制工具：保留调用方的工具约束，关闭本次 thinking
                result["thinking"] = json!({ "type": "disabled" });
                if let Some(object) = result.as_object_mut() {
                    object.remove("output_config");
                }
                if let Some(v) = &request.temperature {
                    result["temperature"] = v.clone();
                }
                if let Some(v) = &request.top_p {
                    result["top_p"] = v.clone();
                }
            }
            result["tool_choice"] = mapped;
        }

        if request
            .parallel_tool_calls
            .as_ref()
            .and_then(Value::as_bool)
            == Some(false)
        {
            if result.get("tool_choice").is_none() {
                result["tool_choice"] = json!({ "type": "auto" });
            }
            if let Some(tool_choice) = result.get_mut("tool_choice").and_then(Value::as_object_mut)
            {
                tool_choice.insert("disable_parallel_tool_use".to_string(), json!(true));
            }
        }
    }

    Ok(result)
}

// ---------------------------------------------------------------------------
// 响应解码
// ---------------------------------------------------------------------------

/// Anthropic `usage` → 规范化用量（非数字字段按 0 计）
fn decode_usage(usage: Option<&Value>) -> Usage {
    let Some(usage) = usage.filter(|value| value.is_object()) else {
        return Usage::default();
    };
    let u64_at = |pointer: &str| usage.pointer(pointer).and_then(Value::as_u64).unwrap_or(0);
    Usage {
        input_tokens: u64_at("/input_tokens"),
        output_tokens: u64_at("/output_tokens"),
        cache_read_input_tokens: u64_at("/cache_read_input_tokens"),
        cache_creation_input_tokens: u64_at("/cache_creation_input_tokens"),
        reasoning_tokens: u64_at("/output_tokens_details/thinking_tokens"),
        anthropic: None,
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn is_error_envelope(body: &Value) -> bool {
    body.get("type").and_then(Value::as_str) == Some("error") || body.get("error").is_some()
}

pub(super) fn decode_response(body: Value) -> Result<Response, ProxyError> {
    if is_error_envelope(&body) {
        let error = body.get("error").unwrap_or(&body);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.as_str())
            .unwrap_or("Anthropic upstream returned an error envelope");
        let error_type = error.get("type").and_then(Value::as_str).unwrap_or("error");
        return Err(ProxyError::TransformError(format!(
            "Anthropic upstream {error_type}: {message}"
        )));
    }

    let mut content = Vec::new();
    for block in body
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match str_of(block, "type") {
            "text" => {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    content.push(ContentPart::Text {
                        text: text.to_string(),
                    });
                }
            }
            "tool_use" => {
                let name = str_of(block, "name");
                let input = block.get("input").cloned().unwrap_or(json!({}));
                content.push(ContentPart::ToolUse {
                    id: str_of(block, "id").to_string(),
                    name: name.to_string(),
                    input: sanitize_anthropic_tool_use_input(name, input),
                    arguments: None,
                });
            }
            // 签名 thinking 原样携带，供 Responses 编码进 encrypted_content 回放
            "thinking" | "redacted_thinking" => content.push(ContentPart::Opaque {
                block: block.clone(),
            }),
            _ => {}
        }
    }

    let id = str_of(&body, "id");
    Ok(Response {
        id: (!id.is_empty()).then(|| id.to_string()),
        model: str_of(&body, "model").to_string(),
        created: None,
        content,
        stop_reason: Some(StopReason::from_anthropic(
            body.get("stop_reason").and_then(Value::as_str),
        )),
        usage: decode_usage(body.get("usage")),
        openai_usage: None,
    })
}

// ---------------------------------------------------------------------------
// 流解码
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Tool,
    Thinking,
}

#[derive(Debug)]
struct BlockState {
    kind: BlockKind,
    index: u32,
    /// 该块收到的全部增量（不区分增量类型）
    accum: String,
    /// tool_use：`content_block_start` 上携带的完整输入（部分网关只在这里给出）
    start_input: String,
    call_id: String,
    name: String,
    /// thinking：随增量更新的原生块，用于判断能否回放（是否已签名）
    source: Value,
    done: bool,
}

/// Anthropic SSE → 规范化块事件。
///
/// 处理网关的各种不规范：缺 `message_start`、缺结尾空行、在 `message_delta` 后
/// 直接断开、中途截断（已有输出 → `max_tokens`，否则报错），以及无视
/// `stream:true` 直接返回一份 JSON。
#[derive(Debug, Default)]
pub(crate) struct StreamDecoder {
    started: bool,
    completed: bool,
    failed: bool,
    next_index: u32,
    blocks: BTreeMap<u64, BlockState>,
    usage: Map<String, Value>,
    stop_reason: Option<String>,
    truncated: bool,
    /// 是否已有块产出 Responses 条目
    has_output: bool,
}

impl StreamDecoder {
    pub(super) fn failed(&self) -> bool {
        self.failed
    }

    pub(super) fn hold_buffer(buffer: &str) -> bool {
        json_document_candidate(buffer).is_some()
    }

    pub(super) fn on_event(&mut self, event: SseEvent) -> Vec<StreamEvent> {
        let Ok(data) = serde_json::from_str::<Value>(&event.data) else {
            return Vec::new();
        };
        let msg_type = data
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or(event.event)
            .unwrap_or_default();
        match msg_type.as_str() {
            "message_start" => self.message_start(&data),
            "content_block_start" => self.content_block_start(&data),
            "content_block_delta" => self.content_block_delta(&data),
            "content_block_stop" => match data.get("index").and_then(Value::as_u64) {
                Some(index) => self.close_block(index),
                None => Vec::new(),
            },
            "message_delta" => self.message_delta(&data),
            "message_stop" => self.finalize(),
            "error" => {
                self.failed = true;
                self.error_event(&data)
            }
            _ => Vec::new(),
        }
    }

    fn error_event(&mut self, data: &Value) -> Vec<StreamEvent> {
        let (message, error_type) = extract_anthropic_sse_error(data);
        self.completed = true;
        vec![StreamEvent::Error {
            kind: error_type.unwrap_or_default(),
            message,
        }]
    }

    pub(super) fn finish(&mut self, residual: &str) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        // 上游缺最后的空行（缓冲型反代常见）：剩余缓冲按最后一个事件处理
        if !self.failed && !residual.trim().is_empty() {
            if !self.started {
                if let Some(body) = json_document_candidate(residual)
                    .and_then(|candidate| serde_json::from_str::<Value>(candidate).ok())
                {
                    out.extend(self.decode_message(&body, true));
                    self.completed = true;
                }
            }
            if !self.completed {
                if let Some(event) = SseEvent::from_block(residual) {
                    out.extend(self.on_event(event));
                }
            }
        }

        if !self.failed && !self.completed {
            if self.stop_reason.is_some() {
                // 收到了 message_delta 但没有 message_stop：语义上已完成
                out.extend(self.finalize());
            } else if self.has_substantive_output() {
                // 中途截断但已有输出：报告 incomplete，避免 Codex 当成正常完成
                self.stop_reason = Some("max_tokens".to_string());
                self.truncated = true;
                out.extend(self.finalize());
            } else {
                self.completed = true;
                out.push(StreamEvent::Error {
                    kind: "stream_truncated".to_string(),
                    message: "Upstream Anthropic stream ended before message_stop".to_string(),
                });
            }
        }
        out
    }

    /// 完整的非流式消息（或错误信封）按流事件重放。`reset` 时先清掉此前
    /// （未开始的）流留下的停止原因与用量，与旧实现用全新状态转换一致。
    pub(super) fn decode_message(&mut self, body: &Value, reset: bool) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        if reset {
            let stale_usage = !self.usage.is_empty();
            *self = Self::default();
            if stale_usage {
                out.push(usage_metadata(Usage::default()));
            }
        }
        if is_error_envelope(body) {
            out.extend(self.error_event(body));
            return out;
        }

        let mut message_start = body.clone();
        message_start["content"] = json!([]);
        out.extend(self.message_start(&json!({
            "type": "message_start",
            "message": message_start
        })));

        for (index, block) in body
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let block_type = str_of(block, "type");
            let mut start_block = block.clone();
            match block_type {
                "text" => start_block["text"] = json!(""),
                "thinking" => start_block["thinking"] = json!(""),
                _ => {}
            }
            out.extend(self.content_block_start(&json!({
                "type": "content_block_start",
                "index": index,
                "content_block": start_block
            })));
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
                out.extend(self.content_block_delta(&json!({
                    "type": "content_block_delta",
                    "index": index,
                    "delta": delta
                })));
            }
            out.extend(self.close_block(index as u64));
        }

        out.extend(self.message_delta(&json!({
            "type": "message_delta",
            "delta": { "stop_reason": body.get("stop_reason").cloned().unwrap_or(Value::Null) }
        })));
        out.extend(self.finalize());
        out
    }

    fn ensure_started(&mut self, out: &mut Vec<StreamEvent>) {
        if !self.started {
            self.started = true;
            out.push(StreamEvent::MessageStart {
                id: String::new(),
                model: String::new(),
                usage: decode_usage(Some(&Value::Object(self.usage.clone()))),
            });
        }
    }

    fn merge_usage(&mut self, usage: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(object) = usage.as_object() {
            for (key, value) in object {
                if !value.is_null() {
                    self.usage.insert(key.clone(), value.clone());
                }
            }
        }
        out.push(usage_metadata(decode_usage(Some(&Value::Object(
            self.usage.clone(),
        )))));
    }

    fn message_start(&mut self, data: &Value) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        if let Some(message) = data.get("message") {
            let id = message
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string);
            let model = message
                .get("model")
                .and_then(Value::as_str)
                .filter(|model| !model.is_empty())
                .map(str::to_string);
            if id.is_some() || model.is_some() {
                out.push(StreamEvent::Metadata {
                    id,
                    model,
                    created: None,
                    usage: None,
                    openai_usage: None,
                });
            }
            if let Some(usage) = message.get("usage") {
                self.merge_usage(usage, &mut out);
            }
        }
        self.ensure_started(&mut out);
        out
    }

    fn content_block_start(&mut self, data: &Value) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        self.ensure_started(&mut out);
        let Some(anthropic_index) = data.get("index").and_then(Value::as_u64) else {
            return out;
        };
        let block = data.get("content_block").unwrap_or(&Value::Null);
        let block_type = str_of(block, "type");
        let (kind, start) = match block_type {
            "text" => (
                BlockKind::Text,
                BlockStart::Text {
                    initial: str_of(block, "text").to_string(),
                },
            ),
            "tool_use" => (
                BlockKind::Tool,
                BlockStart::ToolUse {
                    id: str_of(block, "id").to_string(),
                    name: str_of(block, "name").to_string(),
                    reasoning: None,
                },
            ),
            "thinking" | "redacted_thinking" => (
                BlockKind::Thinking,
                BlockStart::NativeReasoning {
                    block: block.clone(),
                },
            ),
            _ => return out,
        };
        let index = self.next_index;
        self.next_index += 1;
        let state = BlockState {
            kind,
            index,
            accum: match kind {
                BlockKind::Text => str_of(block, "text").to_string(),
                BlockKind::Thinking => str_of(block, "thinking").to_string(),
                BlockKind::Tool => String::new(),
            },
            // 部分网关在开始事件里给出完整输入、不发 input_json_delta
            start_input: block
                .get("input")
                .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))
                .map(|v| v.to_string())
                .unwrap_or_default(),
            call_id: if kind == BlockKind::Tool {
                str_of(block, "id").to_string()
            } else {
                String::new()
            },
            name: if kind == BlockKind::Tool {
                str_of(block, "name").to_string()
            } else {
                String::new()
            },
            source: block.clone(),
            done: false,
        };
        self.blocks.insert(anthropic_index, state);
        out.push(StreamEvent::BlockStart {
            index,
            block: start,
        });
        out
    }

    fn content_block_delta(&mut self, data: &Value) -> Vec<StreamEvent> {
        let Some(anthropic_index) = data.get("index").and_then(Value::as_u64) else {
            return Vec::new();
        };
        let delta = data.get("delta").unwrap_or(&Value::Null);
        let Some(block) = self.blocks.get_mut(&anthropic_index) else {
            return Vec::new();
        };
        let delta = match str_of(delta, "type") {
            "text_delta" => {
                let text = str_of(delta, "text");
                block.accum.push_str(text);
                BlockDelta::Text(text.to_string())
            }
            "input_json_delta" => {
                let partial = str_of(delta, "partial_json");
                block.accum.push_str(partial);
                // Read 工具要在结束时清理（去掉 pages:""），不能中途发出增量
                if block.name == "Read" {
                    return Vec::new();
                }
                BlockDelta::ToolInputJson(partial.to_string())
            }
            "thinking_delta" => {
                let text = str_of(delta, "thinking");
                block.accum.push_str(text);
                block.source["thinking"] = json!(block.accum);
                BlockDelta::Reasoning(text.to_string())
            }
            "signature_delta" => {
                let Some(signature) = delta.get("signature").and_then(Value::as_str) else {
                    return Vec::new();
                };
                block.source["signature"] = json!(signature);
                BlockDelta::Signature(signature.to_string())
            }
            _ => return Vec::new(),
        };
        vec![StreamEvent::BlockDelta {
            index: block.index,
            delta,
        }]
    }

    fn close_block(&mut self, anthropic_index: u64) -> Vec<StreamEvent> {
        let truncated = self.truncated;
        let Some(block) = self.blocks.get_mut(&anthropic_index) else {
            return Vec::new();
        };
        if block.done {
            return Vec::new();
        }
        block.done = true;
        match block.kind {
            BlockKind::Text => {
                self.has_output = true;
                vec![StreamEvent::BlockStop { index: block.index }]
            }
            BlockKind::Tool => {
                // 优先用流式增量；没有增量时回退到开始事件里的输入
                let raw_input = if block.accum.trim().is_empty() {
                    block.start_input.as_str()
                } else {
                    block.accum.as_str()
                };
                let arguments = if raw_input.trim().is_empty() {
                    "{}".to_string()
                } else if block.name == "Read" {
                    sanitize_anthropic_tool_use_input_json("Read", raw_input)
                } else {
                    canonicalize_tool_arguments_str(raw_input)
                };
                self.has_output = true;
                vec![StreamEvent::ToolUseStop {
                    index: block.index,
                    arguments,
                    reasoning: None,
                    truncated,
                }]
            }
            BlockKind::Thinking => {
                if encode_anthropic_thinking_block(&block.source).is_some() {
                    self.has_output = true;
                }
                vec![StreamEvent::BlockStop { index: block.index }]
            }
        }
    }

    fn message_delta(&mut self, data: &Value) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        if let Some(reason) = data.pointer("/delta/stop_reason").and_then(Value::as_str) {
            self.stop_reason = Some(reason.to_string());
        }
        if let Some(usage) = data.get("usage") {
            self.merge_usage(usage, &mut out);
        }
        out
    }

    fn has_substantive_output(&self) -> bool {
        self.has_output
            || self.blocks.values().any(|block| {
                !block.accum.trim().is_empty()
                    || !block.call_id.trim().is_empty()
                    || !block.name.trim().is_empty()
            })
    }

    fn finalize(&mut self) -> Vec<StreamEvent> {
        if self.completed {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.ensure_started(&mut out);
        let open: Vec<u64> = self
            .blocks
            .iter()
            .filter(|(_, block)| !block.done)
            .map(|(index, _)| *index)
            .collect();
        for index in open {
            out.extend(self.close_block(index));
        }
        out.push(StreamEvent::MessageDelta {
            stop_reason: Some(StopReason::from_anthropic(self.stop_reason.as_deref())),
            usage: None,
        });
        out.push(StreamEvent::MessageStop);
        self.completed = true;
        out
    }
}

fn usage_metadata(usage: Usage) -> StreamEvent {
    StreamEvent::Metadata {
        id: None,
        model: None,
        created: None,
        usage: Some(usage),
        openai_usage: None,
    }
}

/// Maps Codex's reasoning.effort to the token budget for Anthropic thinking.
///
/// Returning `None` indicates an unrecognized effort value—in that case extended
/// thinking should not be enabled (to avoid accidentally swallowing
/// temperature/top_p), keeping normal sampling.
pub(crate) fn effort_to_thinking_budget(effort: &str) -> Option<u64> {
    match effort.trim().to_ascii_lowercase().as_str() {
        "minimal" | "low" => Some(2048),
        "medium" => Some(8192),
        "high" => Some(16384),
        "xhigh" | "max" => Some(24576),
        _ => None,
    }
}

pub(crate) fn codex_effort_to_anthropic(effort: &str) -> Option<&'static str> {
    match effort.trim().to_ascii_lowercase().as_str() {
        "minimal" | "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" | "max" => Some("max"),
        _ => None,
    }
}

pub(crate) fn reasoning_explicitly_disabled(effort: Option<&str>) -> bool {
    matches!(
        effort
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("none" | "off" | "disabled")
    )
}

/// Ensures the first message is a user: compacted/resumed sessions may start with
/// assistant or function_call, but Anthropic requires the first to be user, else 400.
/// An empty array is not handled (the caller decides whether to error).
pub(crate) fn ensure_leading_user_message(messages: &mut Vec<Value>) {
    let leads_with_user = messages
        .first()
        .and_then(|m| m.get("role"))
        .and_then(|r| r.as_str())
        == Some("user");
    if !messages.is_empty() && !leads_with_user {
        messages.insert(
            0,
            json!({
                "role": "user",
                "content": [{ "type": "text", "text": "(continuing the conversation)" }]
            }),
        );
    }
}

/// Removes compacted/resumed tool turns that no longer form a complete adjacent
/// assistant `tool_use` → user `tool_result` pair. Anthropic requires every tool
/// call in an assistant turn to be answered together in the immediately following
/// user turn. Dropping the whole incomplete assistant turn also avoids modifying a
/// subset of a signed thinking/tool-use response.
pub(crate) fn drop_incomplete_tool_turns(messages: &mut Vec<Value>) {
    let original = std::mem::take(messages);
    let mut sanitized = Vec::with_capacity(original.len());
    let mut index = 0;

    while index < original.len() {
        let message = &original[index];
        let is_assistant = message.get("role").and_then(Value::as_str) == Some("assistant");
        let tool_use_ids = if is_assistant {
            message_block_ids(message, "tool_use", "id")
        } else {
            Vec::new()
        };

        if !tool_use_ids.is_empty() {
            let paired_user = original
                .get(index + 1)
                .filter(|next| next.get("role").and_then(Value::as_str) == Some("user"));
            let tool_result_ids = paired_user
                .map(|user| message_block_ids(user, "tool_result", "tool_use_id"))
                .unwrap_or_default();
            let unique_tool_uses: HashSet<&str> = tool_use_ids.iter().copied().collect();
            let unique_tool_results: HashSet<&str> = tool_result_ids.iter().copied().collect();
            let complete = tool_use_ids.iter().all(|id| !id.is_empty())
                && tool_result_ids.iter().all(|id| !id.is_empty())
                && unique_tool_uses.len() == tool_use_ids.len()
                && unique_tool_results.len() == tool_result_ids.len()
                && unique_tool_uses == unique_tool_results;

            if complete {
                sanitized.push(message.clone());
                sanitized.push(paired_user.unwrap().clone());
            } else if let Some(user) = paired_user {
                let mut user = user.clone();
                drop_tool_result_blocks(&mut user);
                if message_has_content(&user) {
                    sanitized.push(user);
                }
            }

            index += if paired_user.is_some() { 2 } else { 1 };
            continue;
        }

        let mut message = message.clone();
        if message.get("role").and_then(Value::as_str) == Some("user") {
            // A user message not consumed as the adjacent half of a complete tool
            // pair cannot legally retain any tool_result blocks.
            drop_tool_result_blocks(&mut message);
        }
        if message_has_content(&message) {
            sanitized.push(message);
        }
        index += 1;
    }

    *messages = sanitized;
}

pub(crate) fn message_block_ids<'a>(
    message: &'a Value,
    block_type: &str,
    id_field: &str,
) -> Vec<&'a str> {
    message
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some(block_type))
        .map(|block| block.get(id_field).and_then(Value::as_str).unwrap_or(""))
        .collect()
}

pub(crate) fn drop_tool_result_blocks(message: &mut Value) {
    if let Some(content) = message.get_mut("content").and_then(Value::as_array_mut) {
        content.retain(|block| block.get("type").and_then(Value::as_str) != Some("tool_result"));
    }
}

pub(crate) fn message_has_content(message: &Value) -> bool {
    message
        .get("content")
        .and_then(Value::as_array)
        .map(|content| !content.is_empty())
        .unwrap_or(true)
}

/// A fresh user prompt can start a new thinking turn. A tool-result continuation
/// may keep thinking enabled only when the preceding assistant turn includes the
/// signed thinking/redacted-thinking block that Anthropic requires callers to replay.
pub(crate) fn trailing_turn_supports_thinking(messages: &[Value]) -> bool {
    let Some(last) = messages.last() else {
        return false;
    };
    if last.get("role").and_then(Value::as_str) != Some("user") {
        return false;
    }
    let mut tool_result_ids = Vec::new();
    if let Some(blocks) = last.get("content").and_then(Value::as_array) {
        for block in blocks {
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let Some(id) = block
                .get("tool_use_id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
            else {
                return false;
            };
            tool_result_ids.push(id);
        }
    }
    if tool_result_ids.is_empty() {
        return true;
    }

    // A tool-result turn answers the immediately preceding assistant tool-use turn.
    // Looking any farther back can pick up an unrelated signed thinking block and
    // incorrectly re-enable thinking for an unsigned tool call.
    let Some(paired_assistant) = messages.get(messages.len().saturating_sub(2)) else {
        return false;
    };
    if paired_assistant.get("role").and_then(Value::as_str) != Some("assistant") {
        return false;
    }
    let Some(blocks) = paired_assistant.get("content").and_then(Value::as_array) else {
        return false;
    };
    let has_signed_thinking = blocks.iter().any(|block| {
        matches!(
            block.get("type").and_then(Value::as_str),
            Some("thinking" | "redacted_thinking")
        )
    });
    if !has_signed_thinking {
        return false;
    }

    let paired_tool_use_ids: HashSet<&str> = blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter_map(|block| block.get("id").and_then(Value::as_str))
        .collect();
    tool_result_ids
        .iter()
        .all(|id| paired_tool_use_ids.contains(id))
}

/// Removes whitespace-only assistant prefills and trims trailing whitespace from a
/// real prefill. Anthropic rejects an assistant prefill whose final text ends in
/// whitespace, and Codex may replay an empty assistant text beside a tool call.
pub(crate) fn trim_trailing_assistant_text(messages: &mut [Value]) {
    let Some(last) = messages.last_mut() else {
        return;
    };
    if last.get("role").and_then(Value::as_str) != Some("assistant") {
        return;
    }
    let Some(blocks) = last.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(block) = blocks.last_mut() else {
        return;
    };
    if block.get("type").and_then(Value::as_str) != Some("text") {
        return;
    }
    let Some(text) = block.get("text").and_then(Value::as_str) else {
        return;
    };
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        blocks.pop();
    } else if trimmed.len() != text.len() {
        block["text"] = json!(trimmed);
    }
}

/// Removes messages whose content array ended up empty (e.g. a turn that carried
/// only empty text that was filtered out). Anthropic 400s on empty content.
pub(crate) fn drop_empty_messages(messages: &mut Vec<Value>) {
    messages.retain(|msg| {
        msg.get("content")
            .and_then(|c| c.as_array())
            .map(|arr| !arr.is_empty())
            .unwrap_or(true)
    });
}

/// Aggregates an Anthropic Messages **SSE stream** (with no Content-Type marker)
/// back into a single Anthropic non-streaming message JSON.
///
/// Used as a fallback: the upstream returned an SSE body for a `stream:false`
/// request but without the `text/event-stream` header (symmetric to the
/// `body_looks_like_sse` fallback on the chat / claude side, see #2234). The
/// aggregated message can be handed directly to [`anthropic_response_to_responses`].
///
/// It also tolerates the last event missing a trailing blank line (truncated
/// stream): after looping over complete event blocks, it processes the residual
/// buffer as the last event.
pub fn anthropic_sse_to_message_value(body: &str) -> Result<Value, ProxyError> {
    let mut message: Option<Value> = None;
    // Collect blocks by content index along with the partial_json accumulator for their tool_use.
    let mut blocks: BTreeMap<u64, Value> = BTreeMap::new();
    let mut json_accum: BTreeMap<u64, String> = BTreeMap::new();
    let mut stop_reason: Option<String> = None;
    let mut delta_output_tokens: Option<u64> = None;
    let mut saw_message_stop = false;

    let mut buffer = body.to_string();
    let process_block = |block: &str,
                         message: &mut Option<Value>,
                         blocks: &mut BTreeMap<u64, Value>,
                         json_accum: &mut BTreeMap<u64, String>,
                         stop_reason: &mut Option<String>,
                         delta_output_tokens: &mut Option<u64>,
                         saw_message_stop: &mut bool|
     -> Result<(), ProxyError> {
        let mut data = String::new();
        for line in block.lines() {
            if let Some(chunk) = strip_sse_field(line, "data") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(chunk);
            }
        }
        if data.trim().is_empty() || data.trim() == "[DONE]" {
            return Ok(());
        }
        let value: Value = match serde_json::from_str(data.trim()) {
            Ok(v) => v,
            Err(_) => return Ok(()), // Skip events that cannot be parsed (ping, etc.)
        };
        match value.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "message_start" => {
                if let Some(msg) = value.get("message") {
                    *message = Some(msg.clone());
                }
            }
            "content_block_start" => {
                if let Some(index) = value.get("index").and_then(|v| v.as_u64()) {
                    let block = value.get("content_block").cloned().unwrap_or(json!({}));
                    blocks.insert(index, block);
                    json_accum.entry(index).or_default();
                }
            }
            "content_block_delta" => {
                if let Some(index) = value.get("index").and_then(|v| v.as_u64()) {
                    let delta = value.get("delta").cloned().unwrap_or(json!({}));
                    match delta.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                        "text_delta" => {
                            if let Some(text) = delta.get("text").and_then(|t| t.as_str()) {
                                append_str_field(
                                    blocks.entry(index).or_insert(json!({})),
                                    "text",
                                    text,
                                );
                            }
                        }
                        "thinking_delta" => {
                            if let Some(text) = delta.get("thinking").and_then(|t| t.as_str()) {
                                append_str_field(
                                    blocks.entry(index).or_insert(json!({})),
                                    "thinking",
                                    text,
                                );
                            }
                        }
                        "signature_delta" => {
                            if let Some(sig) = delta.get("signature").and_then(|t| t.as_str()) {
                                blocks.entry(index).or_insert(json!({}))["signature"] = json!(sig);
                            }
                        }
                        "input_json_delta" => {
                            if let Some(partial) =
                                delta.get("partial_json").and_then(|t| t.as_str())
                            {
                                json_accum.entry(index).or_default().push_str(partial);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_stop" => {
                if let Some(index) = value.get("index").and_then(|v| v.as_u64()) {
                    if let Some(accum) = json_accum.get(&index) {
                        if !accum.trim().is_empty() {
                            let parsed: Value =
                                serde_json::from_str(accum).unwrap_or_else(|_| json!({}));
                            if let Some(block) = blocks.get_mut(&index) {
                                block["input"] = parsed;
                            }
                        }
                    }
                }
            }
            "message_delta" => {
                if let Some(reason) = value.pointer("/delta/stop_reason").and_then(|v| v.as_str()) {
                    *stop_reason = Some(reason.to_string());
                }
                if let Some(output) = value
                    .pointer("/usage/output_tokens")
                    .and_then(|v| v.as_u64())
                {
                    *delta_output_tokens = Some(output);
                }
            }
            "message_stop" => *saw_message_stop = true,
            "error" => {
                let msg = value
                    .pointer("/error/message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("upstream anthropic SSE error");
                return Err(ProxyError::TransformError(format!(
                    "anthropic SSE error event: {msg}"
                )));
            }
            _ => {}
        }
        Ok(())
    };

    while let Some(block) = take_sse_block(&mut buffer) {
        process_block(
            &block,
            &mut message,
            &mut blocks,
            &mut json_accum,
            &mut stop_reason,
            &mut delta_output_tokens,
            &mut saw_message_stop,
        )?;
    }
    // Tolerate the last event missing a trailing blank line (truncated stream).
    if !buffer.trim().is_empty() {
        process_block(
            &buffer.clone(),
            &mut message,
            &mut blocks,
            &mut json_accum,
            &mut stop_reason,
            &mut delta_output_tokens,
            &mut saw_message_stop,
        )?;
    }

    let mut message = message.ok_or_else(|| {
        ProxyError::TransformError(
            "anthropic SSE aggregation: missing message_start event".to_string(),
        )
    })?;

    if !saw_message_stop && stop_reason.is_none() {
        if blocks.is_empty() {
            return Err(ProxyError::TransformError(
                "anthropic SSE aggregation: stream ended before message_stop".to_string(),
            ));
        }
        // Preserve partial content but make the truncation visible to Codex instead
        // of returning a normal completed response.
        stop_reason = Some("max_tokens".to_string());
    }

    // Merge in the content blocks (ordered by index), stop_reason, and the cumulative output_tokens.
    let content: Vec<Value> = blocks.into_values().collect();
    message["content"] = json!(content);
    if let Some(reason) = stop_reason {
        message["stop_reason"] = json!(reason);
    }
    if let Some(output) = delta_output_tokens {
        // message_delta's usage.output_tokens is a cumulative value, overriding the 0 from message_start.
        if let Some(usage) = message.get_mut("usage").and_then(|u| u.as_object_mut()) {
            usage.insert("output_tokens".to_string(), json!(output));
        }
    }

    Ok(message)
}

/// Appends content to a string field of a JSON object (creating it if absent).
pub(crate) fn append_str_field(block: &mut Value, field: &str, text: &str) {
    let existing = block
        .get(field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    block[field] = json!(format!("{existing}{text}"));
}

pub(crate) fn extract_anthropic_sse_error(value: &Value) -> (String, Option<String>) {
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

pub(crate) fn json_document_candidate(input: &str) -> Option<&str> {
    let trimmed = input.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
    matches!(trimmed.as_bytes().first(), Some(b'{') | Some(b'[')).then_some(trimmed)
}
