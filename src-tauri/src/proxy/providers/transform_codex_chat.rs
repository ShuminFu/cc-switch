//! Codex Responses ↔ OpenAI Chat Completions conversion.
//!
//! This module is used when the Codex client talks to CC Switch through the
//! Responses API, while the selected upstream provider only exposes an
//! OpenAI-compatible Chat Completions endpoint.

use super::codex_chat_common::{
    append_reasoning_content, extract_reasoning_field_text, extract_reasoning_summary_text,
    split_leading_think_block,
};
use super::codex_responses_sse::{reasoning_item, response_object, zero_usage};
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::{
    error::ProxyError,
    json_canonical::{
        canonical_json_string, canonicalize_json_string_if_parseable, canonicalize_tool_arguments,
    },
};
use serde_json::{json, Value};

pub(crate) use crate::proxy::codec::tools::{
    build_codex_tool_context_from_request, custom_tool_input_from_chat_arguments,
    response_tool_call_item_from_chat_name, response_tool_call_item_id_from_chat_name,
    CodexToolContext,
};
use crate::proxy::codec::tools::{ToolChoice, CUSTOM_TOOL_INPUT_FIELD, TOOL_SEARCH_PROXY_NAME};
use crate::proxy::codec::{copy_fields, effort_disables_reasoning};

const EXTRA_CHAT_PASSTHROUGH_FIELDS: &[&str] = &[
    "frequency_penalty",
    "logit_bias",
    "logprobs",
    "metadata",
    "n",
    "parallel_tool_calls",
    "presence_penalty",
    "response_format",
    "seed",
    "service_tier",
    "stop",
    "stream_options",
    "top_logprobs",
    "user",
];

/// Convert an OpenAI Responses request into an OpenAI Chat Completions request.
#[allow(dead_code)]
pub fn responses_to_chat_completions(body: Value) -> Result<Value, ProxyError> {
    responses_to_chat_completions_with_reasoning(body, None)
}

/// Convert an OpenAI Responses request into an OpenAI Chat Completions request,
/// using provider-declared Codex Chat reasoning capabilities when available.
pub fn responses_to_chat_completions_with_reasoning(
    body: Value,
    reasoning_config: Option<&CodexChatReasoningConfig>,
) -> Result<Value, ProxyError> {
    let mut result = json!({});
    let tool_context = build_codex_tool_context_from_request(&body);

    if let Some(model) = body.get("model") {
        result["model"] = model.clone();
    }

    let mut messages = Vec::new();
    if let Some(instructions) = body.get("instructions") {
        let instructions = instruction_text(instructions);
        if !instructions.is_empty() {
            messages.push(json!({
                "role": "system",
                "content": instructions
            }));
        }
    }

    if let Some(input) = body.get("input") {
        messages = ChatHistory::build(input, messages, &tool_context);
    }
    let messages = collapse_system_messages_to_head(messages);
    result["messages"] = json!(messages);

    let model = body.get("model").and_then(|v| v.as_str()).unwrap_or("");
    let max_tokens_field = super::transform::chat_max_tokens_field(model);
    copy_fields(
        &mut result,
        &body,
        &[
            ("max_output_tokens", max_tokens_field),
            ("max_tokens", "max_tokens"),
            ("max_completion_tokens", "max_completion_tokens"),
            ("temperature", "temperature"),
            ("top_p", "top_p"),
            ("stream", "stream"),
        ],
    );

    apply_reasoning_options(&mut result, &body, model, reasoning_config);

    let tools = tool_context.chat_tools();
    if !tools.is_empty() {
        result["tools"] = json!(tools);
    }

    if let Some(tool_choice) = body.get("tool_choice") {
        result["tool_choice"] =
            ToolChoice::from_responses(tool_choice).to_chat(Some(&tool_context));
    }

    let passthrough: Vec<(&str, &str)> = EXTRA_CHAT_PASSTHROUGH_FIELDS
        .iter()
        .map(|k| (*k, *k))
        .collect();
    copy_fields(&mut result, &body, &passthrough);

    // Strict OpenAI-compatible upstreams (vLLM, enterprise gateways) reject
    // requests that carry tool_choice or parallel_tool_calls without a non-empty
    // tools array. Drop both fields when tools ended up absent or empty after
    // conversion to avoid 503/400 from such providers.
    let has_tools = result
        .get("tools")
        .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()));
    if !has_tools {
        if let Some(obj) = result.as_object_mut() {
            obj.remove("tool_choice");
            obj.remove("parallel_tool_calls");
        }
    }
    // OpenAI 兼容上游在流式下默认不在 SSE 里返回 usage，必须显式声明
    // include_usage 才会在末尾吐 usage chunk。Codex CLI 用 Responses 协议、
    // 自身不带 stream_options，缺这一注入会导致 kimi/MiniMax 等第三方流式请求的
    // token/成本/缓存命中率全部漏记（input/output/cache 全为 0）。
    // 与 Claude→openai_chat 路径共用同一 helper，保证两个客户端方向一致。
    super::transform::inject_openai_stream_include_usage(&mut result);

    Ok(result)
}

fn apply_reasoning_options(
    result: &mut Value,
    body: &Value,
    model: &str,
    config: Option<&CodexChatReasoningConfig>,
) {
    let Some(config) = config else {
        if super::transform::supports_reasoning_effort(model) {
            if let Some(effort) = body.pointer("/reasoning/effort") {
                result["reasoning_effort"] = effort.clone();
            }
        }
        return;
    };

    let supports_effort = config.supports_effort.unwrap_or(false);
    let supports_thinking = config.supports_thinking.unwrap_or(false) || supports_effort;
    let Some(reasoning_enabled) = reasoning_requested(body) else {
        return;
    };

    if supports_thinking {
        match config
            .thinking_param
            .as_deref()
            .unwrap_or("thinking")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "thinking" => {
                result["thinking"] = json!({
                    "type": if reasoning_enabled { "enabled" } else { "disabled" }
                });
            }
            "enable_thinking" => {
                result["enable_thinking"] = json!(reasoning_enabled);
            }
            "reasoning_split" => {
                result["reasoning_split"] = json!(reasoning_enabled);
            }
            _ => {}
        }
    }

    // effort_param 在 early return 之前算出：reasoning.effort 形态的「显式关闭」分支要用到。
    let effort_param = config
        .effort_param
        .as_deref()
        .unwrap_or("reasoning_effort")
        .trim()
        .to_ascii_lowercase();

    if !reasoning_enabled {
        // OpenRouter 原生 reasoning.effort 支持显式 "none"（语义：彻底关闭推理）。
        // 上游显式发 effort=none/off/disabled（或 reasoning=null）时 reasoning_enabled 为 false，
        // 直接 return 会丢失关闭意图——OpenRouter 部分模型默认开思考，不带字段无法关闭，
        // 造成行为与成本偏差；故对该形态忠实转发 {"reasoning":{"effort":"none"}}。
        // 顶层 reasoning_effort 平台的枚举不含 none，仍走上方 thinking 关闭路径、不发 effort。
        // 注意：完全不带 reasoning 字段时 reasoning_requested 返回 None 已提前 return，
        // 不会走到这里，故只有上游「显式」表达关闭才透传 none。
        if effort_param == "reasoning.effort" {
            result["reasoning"] = json!({ "effort": "none" });
        }
        return;
    }

    if !supports_effort {
        return;
    }

    let Some(effort) = body.pointer("/reasoning/effort").and_then(|v| v.as_str()) else {
        return;
    };
    let Some(mapped) = map_reasoning_effort(effort, config.effort_value_mode.as_deref()) else {
        return;
    };

    match effort_param.as_str() {
        // OpenAI 风格顶层字段（DeepSeek 官方、OpenAI o-series 等）。
        "reasoning_effort" => {
            result["reasoning_effort"] = json!(mapped);
        }
        // OpenRouter 原生归一化对象：reasoning.effort 会被 OpenRouter 翻译成各底层模型
        // （OpenAI/Grok/Gemini/Anthropic）的正确推理参数，覆盖面比顶层 OpenAI 别名更全。
        // 本转换从空对象构造、不残留原始 reasoning 对象，故不会出现 reasoning 与
        // reasoning_effort 并存触发 400 的情况（参见 openclaw#24119）。
        "reasoning.effort" => {
            result["reasoning"] = json!({ "effort": mapped });
        }
        _ => {}
    }
}

fn reasoning_requested(body: &Value) -> Option<bool> {
    match body.pointer("/reasoning/effort").and_then(|v| v.as_str()) {
        Some(effort) => Some(!effort_disables_reasoning(effort)),
        None => body.get("reasoning").map(|value| !value.is_null()),
    }
}

fn map_reasoning_effort(effort: &str, mode: Option<&str>) -> Option<&'static str> {
    if effort_disables_reasoning(effort) {
        return None;
    }
    let effort = effort.trim().to_ascii_lowercase();

    match mode.unwrap_or("passthrough") {
        "deepseek" => match effort.as_str() {
            "max" | "xhigh" => Some("max"),
            _ => Some("high"),
        },
        "low_high" => match effort.as_str() {
            "minimal" | "low" => Some("low"),
            _ => Some("high"),
        },
        // OpenRouter effort 枚举为 xhigh|high|medium|low|minimal（无 max）。max 是
        // Codex / 部分模型的扩展档位，对 OpenRouter 非法，会触发
        // `400 reasoning_effort: Invalid option`（见 openclaw#77350）；钳到最高合法档
        // xhigh，其余合法值透传，未知值丢弃以免被上游拒绝。
        "openrouter" => match effort.as_str() {
            "max" | "xhigh" => Some("xhigh"),
            "high" => Some("high"),
            "medium" => Some("medium"),
            "low" => Some("low"),
            "minimal" => Some("minimal"),
            _ => None,
        },
        _ => match effort.as_str() {
            "minimal" => Some("minimal"),
            "low" => Some("low"),
            "medium" => Some("medium"),
            "high" => Some("high"),
            "xhigh" => Some("xhigh"),
            "max" => Some("max"),
            _ => None,
        },
    }
}

/// MiniMax 严格要求 messages 中只能首条出现 `role=system`，
/// 否则返回 `invalid params, chat content has invalid message role: system (2013)`。
/// 把所有 system 消息合并到首位，避免中间 system（如 Codex 的 `developer` 指令）触发该约束；
/// 该重排对 OpenAI / DeepSeek 等宽松兼容层也是无损的。
fn collapse_system_messages_to_head(messages: Vec<Value>) -> Vec<Value> {
    let mut system_chunks: Vec<String> = Vec::new();
    let mut rest: Vec<Value> = Vec::with_capacity(messages.len());

    for msg in messages {
        if msg.get("role").and_then(|v| v.as_str()) == Some("system") {
            if let Some(text) = msg.get("content").and_then(|v| v.as_str()) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    system_chunks.push(text.to_string());
                }
                continue;
            }
        }
        rest.push(msg);
    }

    let mut out: Vec<Value> = Vec::with_capacity(rest.len() + 1);
    if !system_chunks.is_empty() {
        out.push(json!({
            "role": "system",
            "content": system_chunks.join("\n\n")
        }));
    }
    out.extend(rest);
    out
}

fn instruction_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| {
                part.get("text")
                    .and_then(|v| v.as_str())
                    .or_else(|| part.as_str())
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        other => other.as_str().unwrap_or_default().to_string(),
    }
}

/// Rebuilds Chat messages from Responses input items: tool calls are buffered
/// into one assistant `tool_calls` message, and reasoning is attached as
/// `reasoning_content` to the assistant message it belongs to.
#[derive(Default)]
struct ChatHistory {
    messages: Vec<Value>,
    pending_tool_calls: Vec<Value>,
    pending_reasoning: Option<String>,
    last_assistant_index: Option<usize>,
}

impl ChatHistory {
    fn build(input: &Value, messages: Vec<Value>, tool_context: &CodexToolContext) -> Vec<Value> {
        let mut history = Self {
            messages,
            ..Self::default()
        };
        match input {
            Value::String(text) => history
                .messages
                .push(json!({ "role": "user", "content": text })),
            Value::Array(items) => {
                for item in items {
                    history.push_item(item, tool_context);
                }
            }
            Value::Object(_) => history.push_item(input, tool_context),
            _ => {}
        }
        history.flush_tool_calls();
        // 整个 input 处理完毕后仍剩余的 pending reasoning 属于「真正的尾部」思考
        // （其后已没有任何可前向附挂的 message / function_call），回溯附挂到最后一条
        // assistant；目标已有 reasoning_content 时追加，以保留同一 turn 的 embedded
        // reasoning 与 trailing reasoning。
        history.attach_reasoning_to_previous_assistant();
        // 所有 input 处理完毕后，对仍缺 `reasoning_content` 的 assistant tool-call 消息补占位。
        // kimi/Moonshot、DeepSeek 等 thinking 模型要求每条带 `tool_calls` 的 assistant 消息都
        // 携带非空 `reasoning_content`（跨轮历史恢复 miss 时也不例外）；必须在管线末端执行，
        // 过早注入占位会被尾随 reasoning 追加而污染真实思考。与
        // `transform::anthropic_to_openai_with_reasoning_content` 的占位行为保持对称。
        for message in history.messages.iter_mut() {
            let has_tool_calls = message
                .get("tool_calls")
                .and_then(Value::as_array)
                .is_some_and(|calls| !calls.is_empty());
            let has_reasoning = message
                .get("reasoning_content")
                .and_then(Value::as_str)
                .is_some_and(|text| !text.trim().is_empty());
            if message.get("role").and_then(Value::as_str) == Some("assistant")
                && has_tool_calls
                && !has_reasoning
            {
                if let Some(obj) = message.as_object_mut() {
                    obj.insert("reasoning_content".to_string(), json!("tool call"));
                }
            }
        }
        history.messages
    }

    fn push_item(&mut self, item: &Value, tool_context: &CodexToolContext) {
        let item_type = item.get("type").and_then(Value::as_str);
        match item_type {
            Some("function_call" | "custom_tool_call" | "tool_search_call") => {
                self.append_reasoning(extract_reasoning_field_text(item), true);
                self.pending_tool_calls
                    .push(responses_tool_call_to_chat(item, tool_context));
            }
            // reasoning 一律先进入 pending_reasoning，前向附挂到其后的 message /
            // function_call（后者经 flush_tool_calls 消费）；直接回溯附挂到上一条 assistant
            // 会把新一轮的思考错拼进旧消息，思考型模型（kimi 等）多轮对话因此"断片"。
            Some("reasoning") => self.append_reasoning(extract_reasoning_summary_text(item), false),
            Some(
                kind @ ("function_call_output" | "custom_tool_call_output" | "tool_search_output"),
            ) => {
                self.flush_tool_calls();
                let output = match (kind, item.get("output")) {
                    ("function_call_output", Some(Value::String(s))) => {
                        canonicalize_json_string_if_parseable(s)
                    }
                    ("function_call_output", Some(v)) => canonical_json_string(v),
                    ("function_call_output", None) => String::new(),
                    _ => canonical_json_string(item),
                };
                let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
                self.messages.push(json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": output
                }));
            }
            Some("input_text" | "input_image" | "input_file" | "input_audio") => {
                self.flush_tool_calls();
                let role = item
                    .get("role")
                    .and_then(Value::as_str)
                    .map(responses_role_to_chat_role)
                    .unwrap_or("user");
                let content = responses_content_to_chat_content(&Value::Array(vec![item.clone()]));
                self.push_message(json!({ "role": role, "content": content }), None);
            }
            _ => {
                self.flush_tool_calls();
                if item.get("role").is_some() || item.get("content").is_some() {
                    let role = item.get("role").and_then(Value::as_str).unwrap_or("user");
                    let content = item
                        .get("content")
                        .map(responses_content_to_chat_content)
                        .unwrap_or(Value::Null);
                    let message =
                        json!({ "role": responses_role_to_chat_role(role), "content": content });
                    self.push_message(message, extract_reasoning_field_text(item));
                }
            }
        }
    }

    /// An assistant message takes the pending reasoning (plus its own); any other
    /// role is a turn boundary: pending reasoning goes back to the previous
    /// assistant and never leaks across the user turn.
    fn push_message(&mut self, mut message: Value, own_reasoning: Option<String>) {
        match message.get("role").and_then(Value::as_str) {
            Some("assistant") => {
                self.append_reasoning(own_reasoning, false);
                self.attach_reasoning(&mut message);
                self.last_assistant_index = Some(self.messages.len());
            }
            role => {
                self.attach_reasoning_to_previous_assistant();
                if role != Some("tool") {
                    self.last_assistant_index = None;
                }
            }
        }
        self.messages.push(message);
    }

    fn flush_tool_calls(&mut self) {
        if self.pending_tool_calls.is_empty() {
            return;
        }
        let mut message = json!({
            "role": "assistant",
            "content": null,
            "tool_calls": std::mem::take(&mut self.pending_tool_calls)
        });
        self.attach_reasoning(&mut message);
        self.last_assistant_index = Some(self.messages.len());
        self.messages.push(message);
    }

    /// Queues reasoning text; `unique` skips text already queued.
    fn append_reasoning(&mut self, reasoning: Option<String>, unique: bool) {
        let Some(reasoning) = reasoning
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
        else {
            return;
        };
        match &mut self.pending_reasoning {
            Some(existing) if unique && existing.contains(reasoning) => {}
            Some(existing) if !existing.is_empty() => {
                existing.push_str("\n\n");
                existing.push_str(reasoning);
            }
            pending => *pending = Some(reasoning.to_string()),
        }
    }

    fn attach_reasoning(&mut self, message: &mut Value) {
        let Some(reasoning) = self.pending_reasoning.take() else {
            return;
        };
        if let Some(obj) = message
            .as_object_mut()
            .filter(|_| !reasoning.trim().is_empty())
        {
            append_reasoning_content(obj, &reasoning);
        }
    }

    /// Hands the pending reasoning to the last assistant message. Only for true
    /// tail/boundary points (end of input, or a user-turn boundary); the pending
    /// text is consumed either way and never carried to a later assistant.
    fn attach_reasoning_to_previous_assistant(&mut self) {
        let Some(reasoning) = self.pending_reasoning.take() else {
            return;
        };
        let reasoning = reasoning.trim();
        let target = self
            .last_assistant_index
            .and_then(|index| self.messages.get_mut(index))
            .filter(|message| message.get("role").and_then(Value::as_str) == Some("assistant"));
        if let Some(obj) = target.and_then(Value::as_object_mut) {
            if !reasoning.is_empty() {
                append_reasoning_content(obj, reasoning);
            }
        }
    }
}

fn responses_role_to_chat_role(role: &str) -> &'static str {
    match role {
        "system" | "developer" => "system",
        "assistant" => "assistant",
        "tool" => "tool",
        _ => "user",
    }
}

fn responses_content_to_chat_content(content: &Value) -> Value {
    let Some(parts) = content.as_array() else {
        return content.clone();
    };
    let mut chat_parts: Vec<Value> = Vec::new();
    let mut has_non_text_part = false;
    for part in parts {
        let text = match part.get("type").and_then(Value::as_str).unwrap_or("") {
            "input_text" | "output_text" | "text" => part.get("text"),
            "refusal" => part.get("refusal"),
            "input_image" => {
                if let Some(image_url) = part.get("image_url") {
                    let image_url = if image_url.is_object() {
                        image_url.clone()
                    } else {
                        json!({ "url": image_url.as_str().unwrap_or_default() })
                    };
                    chat_parts.push(json!({ "type": "image_url", "image_url": image_url }));
                    has_non_text_part = true;
                }
                None
            }
            "input_file" => {
                let has_file_ref = part.get("file_id").is_some() || part.get("file_data").is_some();
                if has_file_ref {
                    let file: serde_json::Map<String, Value> = ["file_id", "file_data", "filename"]
                        .iter()
                        .filter_map(|key| part.get(*key).map(|v| (key.to_string(), v.clone())))
                        .collect();
                    chat_parts.push(json!({ "type": "file", "file": file }));
                    has_non_text_part = true;
                }
                None
            }
            "input_audio" => {
                if let Some(input_audio) = part.get("input_audio") {
                    chat_parts.push(json!({ "type": "input_audio", "input_audio": input_audio }));
                    has_non_text_part = true;
                }
                None
            }
            _ => None,
        };
        if let Some(text) = text.and_then(Value::as_str).filter(|t| !t.is_empty()) {
            chat_parts.push(json!({ "type": "text", "text": text }));
        }
    }
    if has_non_text_part {
        return Value::Array(chat_parts);
    }
    let texts: Vec<&str> = chat_parts
        .iter()
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect();
    Value::String(texts.join("\n"))
}

/// A Responses function / custom / tool_search call as a Chat `tool_calls` entry.
fn responses_tool_call_to_chat(item: &Value, tool_context: &CodexToolContext) -> Value {
    let call_id = item
        .get("call_id")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
    let (name, arguments) = match item.get("type").and_then(Value::as_str) {
        Some("custom_tool_call") => {
            let input = item.get("input").cloned().unwrap_or_else(|| json!(""));
            let arguments = json!({ CUSTOM_TOOL_INPUT_FIELD: input });
            (name.to_string(), canonical_json_string(&arguments))
        }
        Some("tool_search_call") => {
            let arguments = item.get("arguments").map(canonical_json_string);
            (
                TOOL_SEARCH_PROXY_NAME.to_string(),
                arguments.unwrap_or_else(|| "{}".to_string()),
            )
        }
        _ => {
            let namespace = item.get("namespace").and_then(Value::as_str);
            (
                tool_context.chat_name_for_response_function(name, namespace),
                canonicalize_tool_arguments(item.get("arguments")),
            )
        }
    };
    json!({
        "id": call_id,
        "type": "function",
        "function": { "name": name, "arguments": arguments }
    })
}

/// Convert a non-streaming Chat Completions response into a Responses response.
#[allow(dead_code)]
pub fn chat_completion_to_response(body: Value) -> Result<Value, ProxyError> {
    chat_completion_to_response_with_context(body, &CodexToolContext::default())
}

/// Convert a non-streaming Chat Completions response into a Responses response,
/// restoring Codex-specific tool names using the original Responses request.
pub(crate) fn chat_completion_to_response_with_context(
    body: Value,
    tool_context: &CodexToolContext,
) -> Result<Value, ProxyError> {
    let missing = |what: &str| ProxyError::TransformError(what.to_string());
    let choice = body
        .get("choices")
        .and_then(Value::as_array)
        .ok_or_else(|| missing("No choices in chat response"))?
        .first()
        .ok_or_else(|| missing("Empty choices in chat response"))?;
    let message = choice
        .get("message")
        .ok_or_else(|| missing("No message in chat choice"))?;

    let response_id = response_id_from_chat_id(body.get("id").and_then(Value::as_str));
    let finish_reason = choice.get("finish_reason").and_then(Value::as_str);
    let reasoning = extract_reasoning_field_text(message).or_else(|| {
        let content = message.get("content").and_then(Value::as_str)?;
        split_leading_think_block(content)
            .map(|(reasoning, _answer)| reasoning)
            .filter(|reasoning| !reasoning.is_empty())
    });

    let mut output = Vec::new();
    if let Some(reasoning) = reasoning.as_deref().filter(|r| !r.is_empty()) {
        output.push(reasoning_item(&format!("rs_{response_id}"), reasoning));
    }
    output.extend(chat_message_to_response_output_item(message, &response_id));
    output.extend(chat_tool_calls_to_response_output_items(
        message,
        reasoning.as_deref(),
        tool_context,
    ));

    let mut response = response_object(
        &response_id,
        body.get("created").and_then(Value::as_u64).unwrap_or(0),
        response_status_from_finish_reason(finish_reason),
        body.get("model").and_then(Value::as_str).unwrap_or(""),
        output,
        chat_usage_to_responses_usage(body.get("usage")),
    );
    if finish_reason == Some("length") {
        response["incomplete_details"] = json!({ "reason": "max_output_tokens" });
    }
    Ok(response)
}

fn chat_message_to_response_output_item(message: &Value, response_id: &str) -> Option<Value> {
    let output_text =
        |text: &str| json!({ "type": "output_text", "text": text, "annotations": [] });
    let refusal = |text: &str| json!({ "type": "refusal", "refusal": text });
    let mut content = Vec::new();
    match message.get("content") {
        Some(Value::String(text)) => {
            let text = split_leading_think_block(text)
                .map(|(_reasoning, answer)| answer)
                .unwrap_or_else(|| text.to_string());
            if !text.is_empty() {
                content.push(output_text(&text));
            }
        }
        Some(Value::Array(parts)) => {
            for part in parts {
                let (key, build): (&str, &dyn Fn(&str) -> Value) =
                    match part.get("type").and_then(Value::as_str).unwrap_or("") {
                        "text" | "output_text" => ("text", &output_text),
                        "refusal" => ("refusal", &refusal),
                        _ => continue,
                    };
                if let Some(text) = part
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                {
                    content.push(build(text));
                }
            }
        }
        _ => {}
    }
    if let Some(text) = message
        .get("refusal")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    {
        content.push(refusal(text));
    }
    (!content.is_empty()).then(|| {
        json!({
            "id": format!("{response_id}_msg"),
            "type": "message",
            "status": "completed",
            "role": "assistant",
            "content": content
        })
    })
}

fn chat_tool_calls_to_response_output_items(
    message: &Value,
    reasoning: Option<&str>,
    tool_context: &CodexToolContext,
) -> Vec<Value> {
    // (call_id, function) pairs; legacy `function_call` is a single call.
    let calls: Vec<(String, &Value)> = match message.get("tool_calls").and_then(Value::as_array) {
        Some(tool_calls) => tool_calls
            .iter()
            .enumerate()
            .map(|(index, tool_call)| {
                let call_id = tool_call
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|v| !v.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| format!("call_{index}"));
                (call_id, tool_call.get("function").unwrap_or(&Value::Null))
            })
            .collect(),
        None => message
            .get("function_call")
            .map(|function_call| {
                let call_id = function_call
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|v| !v.is_empty())
                    .unwrap_or("call_0");
                (call_id.to_string(), function_call)
            })
            .into_iter()
            .collect(),
    };
    calls
        .into_iter()
        .filter_map(|(call_id, function)| {
            let name = function.get("name").and_then(Value::as_str).unwrap_or("");
            // Skip tool calls with missing function names (defensive: some models
            // may generate tool calls without providing a valid name)
            if name.is_empty() {
                log::warn!("[Codex] Skipping tool call with missing name");
                return None;
            }
            let arguments = canonicalize_tool_arguments(function.get("arguments"));
            let item_id = response_tool_call_item_id_from_chat_name(&call_id, name, tool_context);
            Some(response_tool_call_item_from_chat_name(
                &item_id,
                "completed",
                &call_id,
                name,
                &arguments,
                reasoning,
                tool_context,
            ))
        })
        .collect()
}

pub(crate) fn chat_usage_to_responses_usage(usage: Option<&Value>) -> Value {
    let Some(usage) = usage.filter(|value| value.is_object()) else {
        return zero_usage();
    };
    let tokens = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| usage.get(*key))
            .and_then(Value::as_u64)
    };
    let input_tokens = tokens(&["prompt_tokens", "input_tokens"]).unwrap_or(0);
    let output_tokens = tokens(&["completion_tokens", "output_tokens"]).unwrap_or(0);
    let total_tokens = tokens(&["total_tokens"]).unwrap_or(input_tokens + output_tokens);
    let mut result = json!({
        "input_tokens": input_tokens,
        "output_tokens": output_tokens,
        "total_tokens": total_tokens
    });

    let nested = |key: &str| {
        usage
            .pointer(&format!("/prompt_tokens_details/{key}"))
            .or_else(|| usage.pointer(&format!("/input_tokens_details/{key}")))
            .and_then(Value::as_u64)
    };
    let cached = nested("cached_tokens").unwrap_or(0);
    let cache_write = nested("cache_write_tokens")
        .or_else(|| tokens(&["cache_creation_input_tokens"]))
        .unwrap_or(0);
    if cached > 0 || cache_write > 0 {
        result["input_tokens_details"] = json!({
            "cached_tokens": cached,
            "cache_write_tokens": cache_write
        });
    }

    let mut details = usage
        .get("completion_tokens_details")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    if details.get("reasoning_tokens").is_none() {
        details["reasoning_tokens"] = json!(0);
    }
    result["output_tokens_details"] = details;

    if let Some(cache_read) = usage.get("cache_read_input_tokens") {
        result["cache_read_input_tokens"] = cache_read.clone();
    }
    if cache_write > 0 {
        result["cache_creation_input_tokens"] = json!(cache_write);
    }
    result
}

pub(crate) fn response_id_from_chat_id(id: Option<&str>) -> String {
    let id = id.unwrap_or("ccswitch");
    if id.starts_with("resp_") {
        id.to_string()
    } else {
        format!("resp_{id}")
    }
}

pub(crate) fn response_status_from_finish_reason(finish_reason: Option<&str>) -> &'static str {
    match finish_reason {
        Some("length") => "incomplete",
        _ => "completed",
    }
}

/// 把 Chat Completions 上游的错误体规整成 OpenAI Responses API 风格的错误对象。
///
/// 兼容三类输入：
/// 1. 标准 OpenAI 形式 `{"error": {"message": "...", "type": "...", "code": ...}}`
/// 2. MiniMax 等非标形式（如 `{"base_resp": {"status_code": 2013, "status_msg": "..."}}`）
/// 3. 顶层只有 `message` / `detail` / 裸字符串的最小错误
///
/// 输出统一为 `{"error": {"message", "type", "code", "param"}}`，与 OpenAI Responses
/// API 错误响应一致；Codex 客户端的错误处理只识别这个形状。
pub fn chat_error_to_response_error(body: Option<&Value>) -> Value {
    let error = |message: Value, error_type: Value, code: Value, param: Value| json!({ "error": { "message": message, "type": error_type, "code": code, "param": param } });
    let upstream = || json!("upstream_error");
    let Some(value) = body else {
        let message = json!("Upstream returned an empty error response");
        return error(message, upstream(), Value::Null, Value::Null);
    };
    if let Some(text) = value.as_str() {
        return error(json!(text), upstream(), Value::Null, Value::Null);
    }

    let source = value.get("error").unwrap_or(value);
    let message = source
        .get("message")
        .or_else(|| source.get("detail"))
        .or_else(|| source.get("status_msg"))
        .or_else(|| source.pointer("/base_resp/status_msg"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| source.as_str().map(ToString::to_string))
        // 没法从字段提取出文本，就把整个 JSON 序列化回去，方便用户排查。
        .unwrap_or_else(|| {
            serde_json::to_string(source).unwrap_or_else(|_| "Upstream error".to_string())
        });
    let error_type = source.get("type").and_then(Value::as_str).map(|t| json!(t));
    let code = source
        .get("code")
        .or_else(|| source.pointer("/base_resp/status_code"))
        .cloned();
    error(
        json!(message),
        error_type.unwrap_or_else(upstream),
        code.unwrap_or(Value::Null),
        source.get("param").cloned().unwrap_or(Value::Null),
    )
}

#[cfg(test)]
mod tests;
