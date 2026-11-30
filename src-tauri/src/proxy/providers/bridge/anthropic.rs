//! Anthropic Messages codec for the bridge IR.
//!
//! Implemented: request decode, response decode / encode, stream-event
//! encode.

use super::ir::{
    ContentBlock, Message, MessageContent, Request, Response, StreamBlock, StreamEvent, Tool,
    ToolChoice, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::providers::bridge_common::StopReason;
use crate::proxy::providers::transform::{
    resolve_reasoning_effort, strip_leading_anthropic_billing_header,
};
use serde_json::{json, Value};

/// Decode an Anthropic Messages request body.
pub(crate) fn decode_request(body: &Value) -> Request {
    Request {
        model: body
            .get("model")
            .and_then(|m| m.as_str())
            .map(str::to_string),
        system: decode_system(body.get("system")),
        messages: body
            .get("messages")
            .and_then(|m| m.as_array())
            .map(|msgs| msgs.iter().map(decode_message).collect())
            .unwrap_or_default(),
        max_tokens: body.get("max_tokens").cloned(),
        temperature: body.get("temperature").cloned(),
        top_p: body.get("top_p").cloned(),
        stop_sequences: body.get("stop_sequences").cloned(),
        stream: body.get("stream").cloned(),
        reasoning_effort: resolve_reasoning_effort(body),
        tools: body
            .get("tools")
            .and_then(|t| t.as_array())
            .map(|tools| {
                tools
                    .iter()
                    .filter(|t| t.get("type").and_then(|v| v.as_str()) != Some("BatchTool"))
                    .map(decode_tool)
                    .collect()
            })
            .unwrap_or_default(),
        tool_choice: body.get("tool_choice").map(decode_tool_choice),
    }
}

/// `system` may be a string or an array of text blocks. The leading Claude
/// Code billing header is stripped (#2350) and empty segments are dropped.
fn decode_system(system: Option<&Value>) -> Vec<String> {
    let keep = |text: &str| {
        let text = strip_leading_anthropic_billing_header(text);
        (!text.is_empty()).then(|| text.to_string())
    };
    match system {
        Some(Value::String(text)) => keep(text).into_iter().collect(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
            .filter_map(keep)
            .collect(),
        _ => Vec::new(),
    }
}

fn decode_message(msg: &Value) -> Message {
    let role = msg
        .get("role")
        .and_then(|r| r.as_str())
        .unwrap_or("user")
        .to_string();
    let content = match msg.get("content") {
        None => MessageContent::Missing,
        Some(Value::String(text)) => MessageContent::Text(text.clone()),
        Some(Value::Array(blocks)) => {
            MessageContent::Blocks(blocks.iter().filter_map(decode_block).collect())
        }
        Some(other) => MessageContent::Opaque(other.clone()),
    };
    Message { role, content }
}

fn decode_block(block: &Value) -> Option<ContentBlock> {
    let str_field = |name: &str| {
        block
            .get(name)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    match block.get("type").and_then(|t| t.as_str()).unwrap_or("") {
        "text" => block
            .get("text")
            .and_then(|t| t.as_str())
            .map(|text| ContentBlock::Text {
                text: text.to_string(),
            }),
        "image" => block.get("source").map(|source| ContentBlock::Image {
            media_type: source
                .get("media_type")
                .and_then(|m| m.as_str())
                .unwrap_or("image/png")
                .to_string(),
            data: source
                .get("data")
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .to_string(),
        }),
        "tool_use" => Some(ContentBlock::ToolUse {
            id: str_field("id"),
            name: str_field("name"),
            input: block.get("input").cloned().unwrap_or(json!({})),
        }),
        "tool_result" => Some(ContentBlock::ToolResult {
            tool_use_id: str_field("tool_use_id"),
            content: block.get("content").cloned(),
        }),
        "thinking" => block
            .get("thinking")
            .and_then(|t| t.as_str())
            .filter(|t| !t.is_empty())
            .map(|thinking| ContentBlock::Thinking {
                thinking: thinking.to_string(),
                signature: block
                    .get("signature")
                    .and_then(|s| s.as_str())
                    .map(str::to_string),
                source: None,
            }),
        "redacted_thinking" => Some(ContentBlock::RedactedThinking {
            data: block
                .get("data")
                .and_then(|d| d.as_str())
                .unwrap_or_default()
                .to_string(),
            source: None,
        }),
        _ => None,
    }
}

fn decode_tool(tool: &Value) -> Tool {
    Tool {
        name: tool
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string(),
        description: tool.get("description").cloned(),
        input_schema: tool.get("input_schema").cloned().unwrap_or(json!({})),
    }
}

/// Anthropic forms: `"auto" | "any" | "none"`, `{"type": "auto"|"any"|"none"}`,
/// `{"type": "tool", "name": X}`. Anything else is passed through verbatim.
fn decode_tool_choice(tool_choice: &Value) -> ToolChoice {
    match tool_choice {
        Value::String(s) => match s.as_str() {
            "any" => ToolChoice::Any,
            "auto" => ToolChoice::Auto,
            "none" => ToolChoice::None,
            _ => ToolChoice::Passthrough(tool_choice.clone()),
        },
        Value::Object(obj) => match obj.get("type").and_then(|t| t.as_str()) {
            Some("any") => ToolChoice::Any,
            Some("auto") => ToolChoice::Auto,
            Some("none") => ToolChoice::None,
            Some("tool") => ToolChoice::Tool {
                name: obj
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string(),
            },
            _ => ToolChoice::Passthrough(tool_choice.clone()),
        },
        _ => ToolChoice::Passthrough(tool_choice.clone()),
    }
}

/// Encode an IR response as an Anthropic Messages response body.
pub(crate) fn encode_response(response: &Response) -> Value {
    json!({
        "id": response.id,
        "type": "message",
        "role": "assistant",
        "content": response.content.iter().map(encode_block).collect::<Vec<_>>(),
        "model": response.model,
        "stop_reason": response.stop_reason.map(|r| r.as_anthropic()),
        "stop_sequence": null,
        "usage": response.usage.to_anthropic_json()
    })
}

pub(crate) fn encode_block(block: &ContentBlock) -> Value {
    match block {
        ContentBlock::Text { text } => json!({"type": "text", "text": text}),
        ContentBlock::Thinking {
            thinking,
            signature: None,
            ..
        } => json!({"type": "thinking", "thinking": thinking}),
        ContentBlock::Thinking {
            thinking,
            signature: Some(signature),
            ..
        } => json!({"type": "thinking", "thinking": thinking, "signature": signature}),
        ContentBlock::ToolUse { id, name, input } => json!({
            "type": "tool_use",
            "id": id,
            "name": name,
            "input": input
        }),
        ContentBlock::Image { media_type, data } => json!({
            "type": "image",
            "source": {"type": "base64", "media_type": media_type, "data": data}
        }),
        ContentBlock::ToolResult {
            tool_use_id,
            content,
        } => {
            let mut out = json!({"type": "tool_result", "tool_use_id": tool_use_id});
            if let Some(content) = content {
                out["content"] = content.clone();
            }
            out
        }
        ContentBlock::RedactedThinking { data, .. } => {
            json!({"type": "redacted_thinking", "data": data})
        }
    }
}

/// Decode a non-streaming Anthropic Messages response body.
///
/// An error envelope (`type: "error"` or an `error` field) is rejected.
/// Thinking blocks keep their source block verbatim (`source`), because the
/// Responses encoder replays it as the reasoning item's `encrypted_content`.
pub(crate) fn decode_response(body: &Value) -> Result<Response, ProxyError> {
    if body.get("type").and_then(Value::as_str) == Some("error") || body.get("error").is_some() {
        let error = body.get("error").unwrap_or(body);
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

    let field =
        |block: &Value, key: &str| block.get(key).and_then(Value::as_str).map(str::to_string);
    let content = body
        .get("content")
        .and_then(|c| c.as_array())
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| {
                    match block.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                        "text" => field(block, "text").map(|text| ContentBlock::Text { text }),
                        "tool_use" => Some(ContentBlock::ToolUse {
                            id: field(block, "id").unwrap_or_default(),
                            name: field(block, "name").unwrap_or_default(),
                            input: block.get("input").cloned().unwrap_or(json!({})),
                        }),
                        "thinking" => Some(ContentBlock::Thinking {
                            thinking: field(block, "thinking").unwrap_or_default(),
                            signature: field(block, "signature"),
                            source: Some(block.clone()),
                        }),
                        "redacted_thinking" => Some(ContentBlock::RedactedThinking {
                            data: field(block, "data").unwrap_or_default(),
                            source: Some(block.clone()),
                        }),
                        _ => None,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(Response {
        id: field(body, "id").unwrap_or_default(),
        model: field(body, "model").unwrap_or_default(),
        content,
        stop_reason: body
            .get("stop_reason")
            .and_then(|s| s.as_str())
            .map(StopReason::from_anthropic),
        usage: Usage::AnthropicJson(body.get("usage").cloned().unwrap_or(Value::Null)),
    })
}

/// Encode one stream IR event as an Anthropic Messages SSE event.
pub(crate) fn encode_stream_event(event: &StreamEvent) -> bytes::Bytes {
    use crate::proxy::sse::Codec;
    match event {
        StreamEvent::MessageStart { id, model, usage } => Codec::encode(
            "message_start",
            &json!({
                "type": "message_start",
                "message": {
                    "id": id,
                    "type": "message",
                    "role": "assistant",
                    "model": model,
                    "usage": usage
                }
            }),
        ),
        StreamEvent::BlockStart { index, block } => {
            let content_block = match block {
                StreamBlock::Text => json!({ "type": "text", "text": "" }),
                StreamBlock::Thinking => json!({ "type": "thinking", "thinking": "" }),
                StreamBlock::ToolUse {
                    id,
                    name,
                    empty_input: false,
                } => json!({ "type": "tool_use", "id": id, "name": name }),
                StreamBlock::ToolUse {
                    id,
                    name,
                    empty_input: true,
                } => json!({ "type": "tool_use", "id": id, "name": name, "input": {} }),
                StreamBlock::RedactedThinking { data } => {
                    json!({ "type": "redacted_thinking", "data": data })
                }
            };
            Codec::encode(
                "content_block_start",
                &json!({
                    "type": "content_block_start",
                    "index": index,
                    "content_block": content_block
                }),
            )
        }
        StreamEvent::TextDelta { index, text } => {
            block_delta(*index, json!({ "type": "text_delta", "text": text }))
        }
        StreamEvent::ThinkingDelta { index, thinking } => block_delta(
            *index,
            json!({ "type": "thinking_delta", "thinking": thinking }),
        ),
        StreamEvent::InputJsonDelta {
            index,
            partial_json,
        } => block_delta(
            *index,
            json!({ "type": "input_json_delta", "partial_json": partial_json }),
        ),
        StreamEvent::SignatureDelta { index, signature } => block_delta(
            *index,
            json!({ "type": "signature_delta", "signature": signature }),
        ),
        StreamEvent::BlockStop { index } => Codec::encode(
            "content_block_stop",
            &json!({ "type": "content_block_stop", "index": index }),
        ),
        StreamEvent::MessageDelta { stop_reason, usage } => Codec::encode(
            "message_delta",
            &json!({
                "type": "message_delta",
                "delta": {
                    "stop_reason": stop_reason.map(|r| r.as_anthropic()),
                    "stop_sequence": Value::Null
                },
                "usage": usage
            }),
        ),
        StreamEvent::MessageStop => {
            Codec::encode("message_stop", &json!({ "type": "message_stop" }))
        }
        StreamEvent::Error {
            error_type,
            message,
        } => Codec::encode(
            "error",
            &json!({
                "type": "error",
                "error": { "type": error_type, "message": message }
            }),
        ),
    }
}

fn block_delta(index: u32, delta: Value) -> bytes::Bytes {
    crate::proxy::sse::Codec::encode(
        "content_block_delta",
        &json!({
            "type": "content_block_delta",
            "index": index,
            "delta": delta
        }),
    )
}
