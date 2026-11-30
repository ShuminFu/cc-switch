//! OpenAI Chat Completions encoding of the typed canonical model (CCS-201).

use super::model::{Block, BlockKind, CanonicalRequest, CanonicalResponse, Content, Tool};
use super::{data_url, push_text_block, str_at, CanonicalUsage, StopReason};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::providers::transform::{
    chat_max_tokens_field, clean_schema, strip_leading_anthropic_billing_header,
    supports_reasoning_effort,
};
use serde_json::{json, Value};

/// Canonical `system` (string or text blocks) as non-empty texts, each with a
/// leading Claude Code billing-header line stripped.
pub(crate) fn system_texts(r: &CanonicalRequest) -> Vec<&str> {
    let texts: Vec<&str> = match &r.system {
        Some(Content::Text(text)) => vec![text],
        Some(Content::Blocks(blocks)) => blocks.iter().filter_map(|b| b.text_field()).collect(),
        _ => Vec::new(),
    };
    texts
        .into_iter()
        .map(strip_leading_anthropic_billing_header)
        .filter(|text| !text.is_empty())
        .collect()
}

/// Tool definitions without `BatchTool` entries.
pub(crate) fn function_tools(r: &CanonicalRequest) -> impl Iterator<Item = &Tool> {
    r.tools()
        .iter()
        .filter(|tool| tool.kind.as_deref() != Some("BatchTool"))
}

/// Canonical request → OpenAI Chat Completions request.
///
/// `preserve_reasoning_content` is only for providers that require the
/// Moonshot/Kimi/DeepSeek `reasoning_content` compatibility field; the default
/// keeps a generic OpenAI-compatible body without unknown fields.
pub(crate) fn encode_request(r: &CanonicalRequest, preserve_reasoning_content: bool) -> Value {
    let mut result = json!({});

    // Model mapping happens upstream (proxy::model_mapper); this is structural only.
    if let Some(model) = &r.model {
        result["model"] = json!(model);
    }

    let mut messages: Vec<Value> = system_texts(r)
        .into_iter()
        .map(|text| json!({"role": "system", "content": text}))
        .collect();
    for msg in r.messages() {
        messages.extend(convert_message(
            msg.role(),
            msg.content.as_ref(),
            preserve_reasoning_content,
        ));
    }
    normalize_system_messages(&mut messages);
    result["messages"] = json!(messages);

    // o-series models need max_completion_tokens.
    let model = r.model.as_deref().unwrap_or("");
    let passthrough = [
        ("max_tokens", chat_max_tokens_field(model)),
        ("temperature", "temperature"),
        ("top_p", "top_p"),
        ("stop_sequences", "stop"),
        ("stream", "stream"),
    ];
    for (from, to) in passthrough {
        if let Some(value) = r.field(from) {
            result[to] = value;
        }
    }

    if supports_reasoning_effort(model) {
        if let Some(effort) = r.reasoning.openai_effort() {
            result["reasoning_effort"] = json!(effort);
        }
    }

    let tools: Vec<Value> = function_tools(r)
        .map(|tool| {
            let function = json!({
                "name": tool.name.as_deref().unwrap_or(""),
                "description": tool.description_json(),
                "parameters": clean_schema(tool.schema())
            });
            json!({ "type": "function", "function": function })
        })
        .collect();
    if !tools.is_empty() {
        result["tools"] = json!(tools);
    }

    if let Some(choice) = &r.tool_choice {
        result["tool_choice"] = choice.choice.to_chat(None);
    }

    result
}

fn normalize_system_messages(messages: &mut Vec<Value>) {
    let is_system = |m: &Value| m.get("role").and_then(Value::as_str) == Some("system");
    match messages.iter().filter(|m| is_system(m)).count() {
        0 => {}
        1 => {
            if let Some(index) = messages.iter().position(is_system).filter(|i| *i > 0) {
                let message = messages.remove(index);
                messages.insert(0, message);
            }
        }
        _ => {
            let mut parts = Vec::new();
            messages.retain(|message| {
                if !is_system(message) {
                    return true;
                }
                let text = match message.get("content") {
                    Some(Value::String(text)) => text.clone(),
                    Some(Value::Array(content_parts)) => content_parts
                        .iter()
                        .filter_map(|part| str_at(part, "text"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                if !text.is_empty() {
                    parts.push(text);
                }
                false
            });
            if !parts.is_empty() {
                messages.insert(0, json!({"role": "system", "content": parts.join("\n")}));
            }
        }
    }
}

/// One canonical message as Chat messages (each `tool_result` becomes its own
/// `tool` message).
fn convert_message(
    role: &str,
    content: Option<&Content>,
    preserve_reasoning_content: bool,
) -> Vec<Value> {
    // String, missing (null) and other content pass through.
    let Some(Content::Blocks(blocks)) = content else {
        return vec![json!({"role": role, "content": content.map(Content::to_anthropic)})];
    };
    let mut result = Vec::new();
    let mut content_parts = Vec::new();
    let mut tool_calls = Vec::new();
    // reasoning_content is only sent on the Moonshot/Kimi/DeepSeek thinking
    // tool-call path; the generic OpenAI-compatible path omits the field.
    let mut reasoning_parts = Vec::new();
    for block in blocks {
        match &block.kind {
            BlockKind::Text { text: Some(text) } => {
                content_parts.push(json!({"type": "text", "text": text}));
            }
            BlockKind::Image {
                source: Some(source),
            } => {
                let media_type = source.media_type.as_deref().unwrap_or("image/png");
                let url = data_url(media_type, source.data.as_deref().unwrap_or(""));
                content_parts.push(json!({"type": "image_url", "image_url": {"url": url}}));
            }
            BlockKind::ToolUse { id, name, input } => {
                let input = input.clone().unwrap_or(json!({}));
                tool_calls.push(json!({
                    "id": id.as_deref().unwrap_or(""),
                    "type": "function",
                    "function": {
                        "name": name.as_deref().unwrap_or(""),
                        "arguments": canonical_json_string(&input)
                    }
                }));
            }
            BlockKind::ToolResult {
                tool_use_id,
                content,
                ..
            } => {
                let content = match content {
                    Some(Content::Text(s)) => s.clone(),
                    Some(other) => canonical_json_string(&other.to_anthropic()),
                    None => String::new(),
                };
                result.push(json!({
                    "role": "tool",
                    "tool_call_id": tool_use_id.as_deref().unwrap_or(""),
                    "content": content
                }));
            }
            // Thinking text can be replayed as reasoning_content upstream.
            BlockKind::Thinking {
                thinking: Some(thinking),
                ..
            } if !thinking.is_empty() => reasoning_parts.push(thinking.clone()),
            // Claude Code encrypts historical thinking into redacted_thinking
            // blocks. MiMo/DeepSeek require non-empty reasoning_content on
            // assistant tool-call messages, so inject a minimal placeholder
            // when the real content is unavailable (reasoning-content path only).
            BlockKind::RedactedThinking { .. } if preserve_reasoning_content => {
                reasoning_parts.push("[redacted thinking]".to_string());
            }
            _ => {}
        }
    }
    if content_parts.is_empty() && tool_calls.is_empty() {
        return result;
    }
    // A single text part collapses to a plain string.
    let content = match content_parts.as_slice() {
        [] => Value::Null,
        [single] => single
            .get("text")
            .cloned()
            .unwrap_or_else(|| json!(content_parts)),
        _ => json!(content_parts),
    };
    let mut msg = json!({"role": role, "content": content});
    if !tool_calls.is_empty() {
        msg["tool_calls"] = json!(tool_calls);
        if preserve_reasoning_content && role == "assistant" {
            let reasoning_content = if reasoning_parts.is_empty() {
                "tool call".to_string()
            } else {
                reasoning_parts.join("\n")
            };
            msg["reasoning_content"] = json!(reasoning_content);
        }
    }
    result.push(msg);
    result
}

/// OpenAI Chat completion → canonical response.
pub(crate) fn decode_response(body: &Value) -> Result<CanonicalResponse, ProxyError> {
    let choice = body
        .get("choices")
        .and_then(|c| c.as_array())
        .ok_or_else(|| ProxyError::TransformError("No choices in response".to_string()))?
        .first()
        .ok_or_else(|| ProxyError::TransformError("Empty choices array".to_string()))?;
    let message = choice
        .get("message")
        .ok_or_else(|| ProxyError::TransformError("No message in choice".to_string()))?;

    // DeepSeek-style providers put the reasoning in message.reasoning_content.
    let mut content = Vec::new();
    if let Some(reasoning) = str_at(message, "reasoning_content").filter(|r| !r.is_empty()) {
        content.push(Block::thinking(reasoning, None));
    }
    // Text / refusal content.
    match message.get("content") {
        Some(Value::String(text)) => push_text_block(&mut content, Some(text)),
        Some(Value::Array(parts)) => {
            for part in parts {
                let text = match part.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text" | "output_text" => str_at(part, "text"),
                    "refusal" => str_at(part, "refusal"),
                    _ => None,
                };
                push_text_block(&mut content, text);
            }
        }
        _ => {}
    }
    // Some providers put refusal at message-level.
    push_text_block(&mut content, str_at(message, "refusal"));

    let mut has_tool_use = false;
    if let Some(tool_calls) = message.get("tool_calls").and_then(|t| t.as_array()) {
        has_tool_use = !tool_calls.is_empty();
        for tc in tool_calls {
            let func = tc.get("function").cloned().unwrap_or_else(|| json!({}));
            let args = str_at(&func, "arguments").unwrap_or("{}");
            content.push(Block::tool_use(
                str_at(tc, "id").unwrap_or(""),
                str_at(&func, "name").unwrap_or(""),
                serde_json::from_str::<Value>(args).unwrap_or(json!({})),
            ));
        }
    }
    // Legacy `function_call`.
    if let Some(function_call) = message.get("function_call").filter(|_| !has_tool_use) {
        let name = str_at(function_call, "name").unwrap_or("");
        let input = match function_call.get("arguments") {
            Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(json!({})),
            Some(v @ Value::Object(_)) | Some(v @ Value::Array(_)) => v.clone(),
            _ => json!({}),
        };
        if !name.is_empty() || function_call.get("arguments").is_some() {
            let id = str_at(function_call, "id").unwrap_or("");
            content.push(Block::tool_use(id, name, input));
            has_tool_use = true;
        }
    }

    let stop_reason = str_at(choice, "finish_reason")
        .map(|r| StopReason::from_openai_finish(r).as_anthropic())
        .or(has_tool_use.then_some("tool_use"));
    // prompt_tokens includes cache hits while Anthropic input_tokens does not:
    // the codec subtracts cache read and creation (three disjoint buckets).
    let usage = CanonicalUsage::from_chat(body.get("usage").unwrap_or(&Value::Null));
    Ok(CanonicalResponse::message(
        str_at(body, "id").unwrap_or(""),
        str_at(body, "model").unwrap_or(""),
        content,
        stop_reason,
        usage.into(),
    ))
}
