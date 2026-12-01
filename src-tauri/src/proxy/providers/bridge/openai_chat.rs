//! OpenAI Chat Completions codec for the bridge IR.
//!
//! Implemented: request encode, response decode.

use super::ir::{
    ContentBlock, Message, MessageContent, OutputItemIds, Request, Response, StopReason,
    SystemSource, TokenCounts, ToolCallExt, ToolCallKind, ToolChoice, ToolOutputKind, Usage,
};
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::json_canonical::{
    canonicalize_json_string_if_parseable, canonicalize_tool_arguments,
};
use crate::proxy::providers::bridge_common::openai_finish_reason_to_stop_reason;
use crate::proxy::providers::codex_chat_common::{
    append_reasoning_content, extract_reasoning_field_text, split_leading_think_block,
};
use crate::proxy::providers::transform::{
    clean_schema, inject_openai_stream_include_usage, is_openai_o_series,
    normalize_openai_system_messages, supports_reasoning_effort,
};
use crate::proxy::providers::transform_codex_chat::CodexToolContext;
use serde_json::{json, Value};

mod response;
pub(crate) use response::*;

mod codex_history;
use codex_history::*;

/// Encode an IR request as an OpenAI Chat Completions request body.
///
/// `preserve_reasoning_content` emits the non-standard `reasoning_content`
/// field on assistant tool-call messages (Moonshot/Kimi/DeepSeek/MiMo); the
/// generic OpenAI-compatible path leaves it off.
pub(crate) fn encode_request(req: &Request, preserve_reasoning_content: bool) -> Value {
    let mut result = json!({});

    if let Some(model) = &req.model {
        result["model"] = json!(model);
    }

    let mut messages: Vec<Value> = req
        .system
        .iter()
        .map(|text| json!({"role": "system", "content": text}))
        .collect();
    for msg in &req.messages {
        encode_message(msg, preserve_reasoning_content, &mut messages);
    }
    normalize_openai_system_messages(&mut messages);
    result["messages"] = json!(messages);

    // o-series models require max_completion_tokens.
    let model = req.model.as_deref().unwrap_or("");
    if let Some(v) = &req.max_tokens {
        if is_openai_o_series(model) {
            result["max_completion_tokens"] = v.clone();
        } else {
            result["max_tokens"] = v.clone();
        }
    }
    if let Some(v) = &req.temperature {
        result["temperature"] = v.clone();
    }
    if let Some(v) = &req.top_p {
        result["top_p"] = v.clone();
    }
    if let Some(v) = &req.stop_sequences {
        result["stop"] = v.clone();
    }
    if let Some(v) = &req.stream {
        result["stream"] = v.clone();
    }

    if supports_reasoning_effort(model) {
        if let Some(effort) = req.reasoning_effort {
            result["reasoning_effort"] = json!(effort);
        }
    }

    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": clean_schema(t.input_schema.clone())
                    }
                })
            })
            .collect();
        result["tools"] = json!(tools);
    }

    if let Some(choice) = &req.tool_choice {
        result["tool_choice"] = encode_tool_choice(choice);
    }

    result
}

/// OpenAI Chat has no `any`; it is spelled `required`.
fn encode_tool_choice(choice: &ToolChoice) -> Value {
    match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::Any => json!("required"),
        ToolChoice::None => json!("none"),
        ToolChoice::Tool { name } => json!({
            "type": "function",
            "function": { "name": name }
        }),
        ToolChoice::Passthrough(v) => v.clone(),
    }
}

/// One IR message can become several Chat messages: every `tool_result`
/// block is lifted into its own `role: "tool"` message (emitted before the
/// message carrying the remaining content).
fn encode_message(msg: &Message, preserve_reasoning_content: bool, out: &mut Vec<Value>) {
    let role = msg.role.as_str();
    let blocks = match &msg.content {
        MessageContent::Missing => {
            out.push(json!({"role": role, "content": null}));
            return;
        }
        MessageContent::Text(text) => {
            out.push(json!({"role": role, "content": text}));
            return;
        }
        MessageContent::Opaque(v) => {
            out.push(json!({"role": role, "content": v}));
            return;
        }
        MessageContent::Blocks(blocks) => blocks,
    };

    let mut content_parts = Vec::new();
    let mut tool_calls = Vec::new();
    let mut reasoning_parts: Vec<&str> = Vec::new();

    for block in blocks {
        match block {
            ContentBlock::Text { text } => {
                content_parts.push(json!({"type": "text", "text": text}));
            }
            ContentBlock::Image { source: None } => {}
            ContentBlock::Image {
                source: Some(source),
            } => {
                let media_type = source.media_type.as_deref().unwrap_or("image/png");
                let data = source.data.as_deref().unwrap_or("");
                content_parts.push(json!({
                    "type": "image_url",
                    "image_url": {"url": format!("data:{media_type};base64,{data}")}
                }));
            }
            ContentBlock::ToolUse {
                id, name, input, ..
            } => {
                tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": canonical_json_string(input)
                    }
                }));
            }
            ContentBlock::ToolResult {
                tool_use_id,
                content,
                ..
            } => {
                let content_str = match content {
                    Some(Value::String(s)) => s.clone(),
                    Some(v) => canonical_json_string(v),
                    None => String::new(),
                };
                out.push(json!({
                    "role": "tool",
                    "tool_call_id": tool_use_id,
                    "content": content_str
                }));
            }
            ContentBlock::Thinking { thinking, .. } => {
                if !thinking.is_empty() {
                    reasoning_parts.push(thinking);
                }
            }
            // Claude Code encrypts historical thinking into redacted_thinking.
            // MiMo/DeepSeek require non-empty reasoning_content on assistant
            // tool-call messages, so a placeholder stands in for it.
            ContentBlock::RedactedThinking { .. } if preserve_reasoning_content => {
                reasoning_parts.push("[redacted thinking]");
            }
            ContentBlock::RedactedThinking { .. } => {}
            // Not carried by the Anthropic-client bridge (documents, Responses
            // parts).
            ContentBlock::GenericText { .. }
            | ContentBlock::Refusal { .. }
            | ContentBlock::Document { .. }
            | ContentBlock::Audio { .. }
            | ContentBlock::Unknown { .. } => {}
        }
    }

    if content_parts.is_empty() && tool_calls.is_empty() {
        return;
    }

    let mut message = json!({"role": role});
    message["content"] = match content_parts.as_slice() {
        [] => Value::Null,
        // A single text part collapses to a plain string.
        [only] => only.get("text").cloned().unwrap_or_else(|| json!([only])),
        _ => json!(content_parts),
    };
    if !tool_calls.is_empty() {
        message["tool_calls"] = json!(tool_calls);
    }
    if preserve_reasoning_content && role == "assistant" && !tool_calls.is_empty() {
        let reasoning_content = if reasoning_parts.is_empty() {
            "tool call".to_string()
        } else {
            reasoning_parts.join("\n")
        };
        message["reasoning_content"] = json!(reasoning_content);
    }
    out.push(message);
}

/// Encode an IR request decoded from a Codex Responses request as an OpenAI
/// Chat Completions request.
///
/// Responses carries reasoning and tool calls as separate items; Chat needs
/// them on assistant messages. Consecutive tool calls become one assistant
/// message, and reasoning is attached forward to the next assistant message
/// or tool-call group (see [`ChatHistory`]). `reasoning_config` is the
/// provider's declared Codex Chat reasoning capability, if any.
pub(crate) fn encode_codex_request(
    req: &Request,
    reasoning_config: Option<&CodexChatReasoningConfig>,
) -> Value {
    let mut result = json!({});
    let default_context = CodexToolContext::default();
    let tool_context = req.codex_tools.as_ref().unwrap_or(&default_context);

    if let Some(model) = &req.model {
        result["model"] = json!(model);
    } else if let Some(model) = req.extra.get("model") {
        result["model"] = model.clone();
    }

    let mut history = ChatHistory::default();
    let instructions = match &req.system_source {
        SystemSource::Text(text) => text.clone(),
        SystemSource::Blocks(segments) => segments
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n"),
        SystemSource::Absent | SystemSource::Invalid => String::new(),
    };
    if !instructions.is_empty() {
        history
            .messages
            .push(json!({ "role": "system", "content": instructions }));
    }
    for message in &req.messages {
        history.push(message);
    }
    result["messages"] = json!(collapse_system_messages_to_head(history.finish()));

    let model = req.model.as_deref().unwrap_or("");
    if let Some(max_tokens) = &req.max_tokens {
        if is_openai_o_series(model) {
            result["max_completion_tokens"] = max_tokens.clone();
        } else {
            result["max_tokens"] = max_tokens.clone();
        }
    }
    for key in ["max_tokens", "max_completion_tokens"] {
        if let Some(value) = req.extra.get(key) {
            result[key] = value.clone();
        }
    }
    for (key, value) in [
        ("temperature", &req.temperature),
        ("top_p", &req.top_p),
        ("stream", &req.stream),
    ] {
        if let Some(value) = value {
            result[key] = value.clone();
        }
    }

    apply_reasoning_options(&mut result, req.reasoning.as_ref(), model, reasoning_config);

    let tools = tool_context.chat_tools();
    if !tools.is_empty() {
        result["tools"] = json!(tools);
    }
    if let Some(choice) = &req.tool_choice {
        result["tool_choice"] = encode_tool_choice(choice);
    }
    for (key, value) in &req.extra {
        if !matches!(
            key.as_str(),
            "model" | "max_tokens" | "max_completion_tokens"
        ) {
            result[key.as_str()] = value.clone();
        }
    }

    // Strict OpenAI-compatible upstreams (vLLM, enterprise gateways) reject
    // tool_choice / parallel_tool_calls without a non-empty tools array.
    let has_tools = result
        .get("tools")
        .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()));
    if !has_tools {
        if let Some(obj) = result.as_object_mut() {
            obj.remove("tool_choice");
            obj.remove("parallel_tool_calls");
        }
    }
    // OpenAI-compatible upstreams only report streaming usage when asked
    // (`stream_options.include_usage`); shared with the Claude → Chat path.
    inject_openai_stream_include_usage(&mut result);

    result
}

fn apply_reasoning_options(
    result: &mut Value,
    reasoning: Option<&Value>,
    model: &str,
    config: Option<&CodexChatReasoningConfig>,
) {
    let effort_value = reasoning.and_then(|r| r.get("effort"));
    let effort = effort_value.and_then(|v| v.as_str());
    let Some(config) = config else {
        if supports_reasoning_effort(model) {
            if let Some(effort) = effort_value {
                result["reasoning_effort"] = effort.clone();
            }
        }
        return;
    };

    let supports_effort = config.supports_effort.unwrap_or(false);
    let supports_thinking = config.supports_thinking.unwrap_or(false) || supports_effort;
    // Explicit off (`effort: none|off|disabled`, `reasoning: null`) → false;
    // no reasoning field at all → leave the upstream default.
    let reasoning_enabled = match effort {
        Some(effort) => !matches!(
            effort.trim().to_ascii_lowercase().as_str(),
            "none" | "off" | "disabled"
        ),
        None => match reasoning {
            Some(value) => !value.is_null(),
            None => return,
        },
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
            "enable_thinking" => result["enable_thinking"] = json!(reasoning_enabled),
            "reasoning_split" => result["reasoning_split"] = json!(reasoning_enabled),
            _ => {}
        }
    }

    let effort_param = config
        .effort_param
        .as_deref()
        .unwrap_or("reasoning_effort")
        .trim()
        .to_ascii_lowercase();

    if !reasoning_enabled {
        // OpenRouter's native `reasoning.effort` accepts an explicit "none"
        // (thinking fully off; some models think by default), so an explicit
        // off is forwarded there. Top-level `reasoning_effort` enums have no
        // "none"; those platforms rely on the thinking switch above.
        if effort_param == "reasoning.effort" {
            result["reasoning"] = json!({ "effort": "none" });
        }
        return;
    }
    if !supports_effort {
        return;
    }
    let Some(mapped) =
        effort.and_then(|e| map_reasoning_effort(e, config.effort_value_mode.as_deref()))
    else {
        return;
    };
    match effort_param.as_str() {
        // OpenAI-style top-level field (DeepSeek, OpenAI o-series, …).
        "reasoning_effort" => result["reasoning_effort"] = json!(mapped),
        // OpenRouter's normalized object, translated per underlying model.
        // Built from scratch, so it never coexists with reasoning_effort
        // (which would 400, see openclaw#24119).
        "reasoning.effort" => result["reasoning"] = json!({ "effort": mapped }),
        _ => {}
    }
}

fn map_reasoning_effort(effort: &str, mode: Option<&str>) -> Option<&'static str> {
    let effort = effort.trim().to_ascii_lowercase();
    if matches!(effort.as_str(), "none" | "off" | "disabled") {
        return None;
    }

    match mode.unwrap_or("passthrough") {
        "deepseek" => match effort.as_str() {
            "max" | "xhigh" => Some("max"),
            _ => Some("high"),
        },
        "low_high" => match effort.as_str() {
            "minimal" | "low" => Some("low"),
            _ => Some("high"),
        },
        // OpenRouter's enum is xhigh|high|medium|low|minimal (no max, which
        // 400s with "reasoning_effort: Invalid option", openclaw#77350): clamp
        // max to xhigh and drop unknown values.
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

/// MiniMax only accepts `role=system` as the first message ("invalid message
/// role: system (2013)"), so every system message (e.g. Codex `developer`
/// instructions mid-history) is merged into one at the head. Lossless for
/// OpenAI / DeepSeek and other lenient upstreams.
pub(crate) fn collapse_system_messages_to_head(messages: Vec<Value>) -> Vec<Value> {
    let mut system_chunks: Vec<String> = Vec::new();
    let mut rest: Vec<Value> = Vec::with_capacity(messages.len());

    for msg in messages {
        if msg.get("role").and_then(|v| v.as_str()) == Some("system") {
            if let Some(text) = msg.get("content").and_then(|v| v.as_str()) {
                if !text.trim().is_empty() {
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

fn chat_role(role: &str) -> &'static str {
    match role {
        "system" | "developer" => "system",
        "assistant" => "assistant",
        "tool" => "tool",
        _ => "user",
    }
}
