//! OpenAI Chat Completions codec for the bridge IR.
//!
//! Implemented: request encode, response decode (the directions the
//! Anthropic-client → OpenAI-Chat-upstream bridge needs).

use super::ir::{
    ContentBlock, Message, MessageContent, Request, Response, StopReason, TokenCounts, ToolChoice,
};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::providers::bridge_common::openai_finish_reason_to_stop_reason;
use crate::proxy::providers::transform::{
    clean_schema, is_openai_o_series, normalize_openai_system_messages, supports_reasoning_effort,
};
use serde_json::{json, Value};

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
            ContentBlock::Image { media_type, data } => {
                content_parts.push(json!({
                    "type": "image_url",
                    "image_url": {"url": format!("data:{media_type};base64,{data}")}
                }));
            }
            ContentBlock::ToolUse { id, name, input } => {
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
            ContentBlock::Thinking { thinking, .. } => reasoning_parts.push(thinking),
            // Claude Code encrypts historical thinking into redacted_thinking.
            // MiMo/DeepSeek require non-empty reasoning_content on assistant
            // tool-call messages, so a placeholder stands in for it.
            ContentBlock::RedactedThinking { .. } if preserve_reasoning_content => {
                reasoning_parts.push("[redacted thinking]");
            }
            ContentBlock::RedactedThinking { .. } => {}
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

/// Decode an OpenAI Chat Completions (non-streaming) response body.
pub(crate) fn decode_response(body: &Value) -> Result<Response, ProxyError> {
    let choice = body
        .get("choices")
        .and_then(|c| c.as_array())
        .ok_or_else(|| ProxyError::TransformError("No choices in response".to_string()))?
        .first()
        .ok_or_else(|| ProxyError::TransformError("Empty choices array".to_string()))?;
    let message = choice
        .get("message")
        .ok_or_else(|| ProxyError::TransformError("No message in choice".to_string()))?;

    let mut content = Vec::new();
    let push_text = |content: &mut Vec<ContentBlock>, text: Option<&str>| {
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            content.push(ContentBlock::Text {
                text: text.to_string(),
            });
        }
    };

    // DeepSeek-style providers put reasoning in message.reasoning_content.
    if let Some(reasoning) = message
        .get("reasoning_content")
        .and_then(|r| r.as_str())
        .filter(|r| !r.is_empty())
    {
        content.push(ContentBlock::Thinking {
            thinking: reasoning.to_string(),
            signature: None,
            source: None,
        });
    }

    match message.get("content") {
        Some(Value::String(text)) => push_text(&mut content, Some(text)),
        Some(Value::Array(parts)) => {
            for part in parts {
                match part.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                    "text" | "output_text" => {
                        push_text(&mut content, part.get("text").and_then(|t| t.as_str()))
                    }
                    "refusal" => {
                        push_text(&mut content, part.get("refusal").and_then(|r| r.as_str()))
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    // Some providers put refusal at message level.
    push_text(
        &mut content,
        message.get("refusal").and_then(|r| r.as_str()),
    );

    let mut has_tool_use = false;
    if let Some(tool_calls) = message.get("tool_calls").and_then(|t| t.as_array()) {
        has_tool_use = !tool_calls.is_empty();
        for tc in tool_calls {
            let func = tc.get("function");
            let field = |v: Option<&Value>, name: &str| {
                v.and_then(|v| v.get(name))
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let args = func
                .and_then(|f| f.get("arguments"))
                .and_then(|a| a.as_str())
                .unwrap_or("{}");
            content.push(ContentBlock::ToolUse {
                id: field(Some(tc), "id"),
                name: field(func, "name"),
                input: serde_json::from_str(args).unwrap_or(json!({})),
            });
        }
    }
    // Legacy `function_call`.
    if !has_tool_use {
        if let Some(function_call) = message.get("function_call") {
            let field = |name: &str| {
                function_call
                    .get(name)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let name = field("name");
            let arguments = function_call.get("arguments");
            if !name.is_empty() || arguments.is_some() {
                let input = match arguments {
                    Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(json!({})),
                    Some(v @ Value::Object(_)) | Some(v @ Value::Array(_)) => v.clone(),
                    _ => json!({}),
                };
                content.push(ContentBlock::ToolUse {
                    id: field("id"),
                    name,
                    input,
                });
                has_tool_use = true;
            }
        }
    }

    let stop_reason = choice
        .get("finish_reason")
        .and_then(|r| r.as_str())
        .map(|r| openai_finish_reason_to_stop_reason(r, "Claude/OpenAI"))
        .or(has_tool_use.then_some(StopReason::ToolUse));

    // OpenAI prompt_tokens includes cache hits; the IR keeps the buckets
    // disjoint (see `TokenCounts`).
    let usage = TokenCounts::from_openai_chat_usage_json(
        body.get("usage")
            .unwrap_or(&Value::Object(Default::default())),
    );

    Ok(Response {
        id: body
            .get("id")
            .and_then(|i| i.as_str())
            .unwrap_or("")
            .to_string(),
        model: body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string(),
        content,
        stop_reason,
        usage: super::ir::Usage::Counts(usage),
    })
}
