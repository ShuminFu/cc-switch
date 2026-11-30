//! OpenAI Responses codec for the bridge IR (REF-04).
//!
//! Implemented: response decode (Responses upstream → Anthropic client) and
//! response encode (any upstream → Codex client).

use super::ir::{ContentBlock, Response, Usage};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::providers::bridge_common::StopReason;
use crate::proxy::providers::reasoning_bridge::anthropic_block_from_openai_reasoning_item;
use crate::proxy::providers::transform_codex_anthropic::{
    build_responses_usage_from_anthropic, responses_reasoning_item_from_anthropic_block,
};
use crate::proxy::providers::transform_codex_chat::{
    response_tool_call_item_from_chat_name, response_tool_call_item_id_from_chat_name,
    CodexToolContext,
};
use crate::proxy::providers::transform_responses::{
    build_anthropic_usage_from_responses, sanitize_anthropic_tool_use_input,
    validate_responses_terminal_status,
};
use serde_json::{json, Value};

/// Decode a non-streaming Responses API response body.
///
/// A Responses failure can arrive inside an HTTP 2xx response object; it is
/// rejected before `output` is read, otherwise `{status:"failed", output:[]}`
/// would become a successful empty turn and hide the upstream error.
pub(crate) fn decode_response(body: &Value) -> Result<Response, ProxyError> {
    validate_responses_terminal_status(body)?;

    let output = body
        .get("output")
        .and_then(|o| o.as_array())
        .ok_or_else(|| ProxyError::TransformError("No output in response".to_string()))?;

    let mut content = Vec::new();
    let response_completed = body.get("status").and_then(Value::as_str) == Some("completed");

    let mut has_tool_use = false;
    for item in output {
        match item.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "message" => decode_message_item(item, &mut content),
            "function_call" => {
                content.push(decode_function_call(item, response_completed)?);
                has_tool_use = true;
            }
            "reasoning" => {
                if let Some(block) = decode_reasoning_item(item) {
                    content.push(block);
                }
            }
            _ => {}
        }
    }

    let stop_reason = StopReason::from_responses_status(
        body.get("status").and_then(|s| s.as_str()),
        has_tool_use,
        body.pointer("/incomplete_details/reason")
            .and_then(|r| r.as_str()),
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
        usage: Usage::AnthropicJson(build_anthropic_usage_from_responses(body.get("usage"))),
    })
}

/// `output_text` and `refusal` parts become text blocks (empty ones dropped).
fn decode_message_item(item: &Value, content: &mut Vec<ContentBlock>) {
    let Some(parts) = item.get("content").and_then(|c| c.as_array()) else {
        return;
    };
    for part in parts {
        let field = match part.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "output_text" => "text",
            "refusal" => "refusal",
            _ => continue,
        };
        if let Some(text) = part.get(field).and_then(|t| t.as_str()) {
            if !text.is_empty() {
                content.push(ContentBlock::Text {
                    text: text.to_string(),
                });
            }
        }
    }
}

fn decode_function_call(
    item: &Value,
    response_completed: bool,
) -> Result<ContentBlock, ProxyError> {
    let call_id = item.get("call_id").and_then(|i| i.as_str()).unwrap_or("");
    let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let tool_use = |input: Value| ContentBlock::ToolUse {
        id: call_id.to_string(),
        name: name.to_string(),
        input,
    };
    let args_str = item
        .get("arguments")
        .and_then(|a| a.as_str())
        .unwrap_or("{}");
    let input: Value = if args_str.trim().is_empty() {
        json!({})
    } else {
        match serde_json::from_str(args_str) {
            Ok(value) => value,
            Err(error) if !response_completed => {
                log::warn!(
                    "[Responses] Replacing incomplete function_call '{name}' arguments with an empty object: {error}"
                );
                json!({})
            }
            Err(error) => {
                return Err(ProxyError::TransformError(format!(
                    "Invalid function_call arguments for '{name}': {error}"
                )))
            }
        }
    };
    if !input.is_object() {
        if !response_completed {
            log::warn!(
                "[Responses] Replacing incomplete function_call '{name}' non-object arguments with an empty object"
            );
            return Ok(tool_use(json!({})));
        }
        return Err(ProxyError::TransformError(format!(
            "Function call arguments for '{name}' must be a JSON object"
        )));
    }
    Ok(tool_use(sanitize_anthropic_tool_use_input(name, input)))
}

/// A reasoning item becomes thinking (summary text, with the encrypted item
/// wrapped as its signature) or redacted thinking (encrypted, no summary).
fn decode_reasoning_item(item: &Value) -> Option<ContentBlock> {
    let block = anthropic_block_from_openai_reasoning_item(item)?;
    let field = |key: &str| block.get(key).and_then(Value::as_str).map(str::to_string);
    match block.get("type").and_then(Value::as_str) {
        Some("redacted_thinking") => Some(ContentBlock::RedactedThinking {
            data: field("data").unwrap_or_default(),
            source: None,
        }),
        Some("thinking") => Some(ContentBlock::Thinking {
            thinking: field("thinking").unwrap_or_default(),
            signature: field("signature"),
            source: None,
        }),
        _ => None,
    }
}

/// Encode an IR response as a non-streaming Responses API response (Codex
/// client). `tool_context` maps upstream tool names back to the Codex tool
/// namespaces / custom tools of the original request.
pub(crate) fn encode_response(response: &Response, tool_context: &CodexToolContext) -> Value {
    let id = response.id.as_str();
    let response_id = if id.is_empty() {
        "resp_ccswitch".to_string()
    } else if id.starts_with("resp_") {
        id.to_string()
    } else {
        format!("resp_{id}")
    };

    let mut output: Vec<Value> = Vec::new();
    let mut text_parts: Vec<Value> = Vec::new();
    let flush_text = |output: &mut Vec<Value>, text_parts: &mut Vec<Value>| {
        if !text_parts.is_empty() {
            let idx = output.len();
            output.push(json!({
                "id": format!("{response_id}_msg_{idx}"),
                "type": "message",
                "status": "completed",
                "role": "assistant",
                "content": std::mem::take(text_parts)
            }));
        }
    };

    for block in &response.content {
        match block {
            ContentBlock::Text { text } => text_parts.push(json!({
                "type": "output_text",
                "text": text,
                "annotations": []
            })),
            ContentBlock::ToolUse { id, name, input } => {
                flush_text(&mut output, &mut text_parts);
                let input = sanitize_anthropic_tool_use_input(name, input.clone());
                let item_id = response_tool_call_item_id_from_chat_name(id, name, tool_context);
                output.push(response_tool_call_item_from_chat_name(
                    &item_id,
                    "completed",
                    id,
                    name,
                    &canonical_json_string(&input),
                    None,
                    tool_context,
                ));
            }
            ContentBlock::Thinking { .. } | ContentBlock::RedactedThinking { .. } => {
                flush_text(&mut output, &mut text_parts);
                let idx = output.len();
                if let Some(item) = responses_reasoning_item_from_anthropic_block(
                    &format!("rs_{response_id}_{idx}"),
                    &anthropic_thinking_block(block),
                ) {
                    output.push(item);
                }
            }
            ContentBlock::Image { .. } | ContentBlock::ToolResult { .. } => {}
        }
    }
    flush_text(&mut output, &mut text_parts);

    let stop_reason = response.stop_reason;
    // pause_turn is unreachable on this path (Codex requests do not declare
    // Anthropic server-side tools); if it does occur, warn and complete.
    if stop_reason == Some(StopReason::PauseTurn) {
        log::warn!("[Codex] Received unexpected Anthropic stop_reason=pause_turn, treating it as completed");
    }
    let (status, incomplete_reason) = stop_reason
        .map(StopReason::responses_status)
        .unwrap_or(("completed", None));
    let usage = match &response.usage {
        Usage::AnthropicJson(usage) => build_responses_usage_from_anthropic(Some(usage)),
        Usage::Counts(counts) => {
            build_responses_usage_from_anthropic(Some(&counts.to_anthropic_json()))
        }
    };

    let mut result = json!({
        "id": response_id,
        "object": "response",
        "created_at": 0,
        "status": status,
        "model": response.model,
        "output": output,
        "usage": usage
    });
    if let Some(reason) = incomplete_reason {
        result["incomplete_details"] = json!({ "reason": reason });
    }
    result
}

/// The Anthropic block a reasoning item wraps: the source block verbatim
/// when the IR came from Anthropic, otherwise rebuilt from the IR fields.
fn anthropic_thinking_block(block: &ContentBlock) -> Value {
    match block {
        ContentBlock::Thinking {
            source: Some(source),
            ..
        }
        | ContentBlock::RedactedThinking {
            source: Some(source),
            ..
        } => source.clone(),
        other => super::anthropic::encode_block(other),
    }
}
