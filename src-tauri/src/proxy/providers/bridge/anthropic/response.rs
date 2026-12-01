//! Anthropic Messages response encode / decode and stream-event encode.

use super::*;

/// Encode an IR response as an Anthropic Messages response body.
pub(crate) fn encode_response(response: &Response) -> Value {
    json!({
        "id": response.id.as_deref().unwrap_or_default(),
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
        ContentBlock::ToolUse {
            id, name, input, ..
        } => json!({
            "type": "tool_use",
            "id": id,
            "name": name,
            "input": input
        }),
        ContentBlock::Image { source } => json!({
            "type": "image",
            "source": encode_media_source(source.as_ref())
        }),
        ContentBlock::Document { source, title } => {
            let mut out = json!({
                "type": "document",
                "source": encode_media_source(source.as_ref())
            });
            if let Some(title) = title {
                out["title"] = json!(title);
            }
            out
        }
        ContentBlock::ToolResult {
            tool_use_id,
            content,
            is_error,
            ..
        } => {
            let mut out = json!({"type": "tool_result", "tool_use_id": tool_use_id});
            if let Some(content) = content {
                out["content"] = content.clone();
            }
            if *is_error {
                out["is_error"] = json!(true);
            }
            out
        }
        ContentBlock::RedactedThinking { data, .. } => {
            json!({"type": "redacted_thinking", "data": data})
        }
        ContentBlock::GenericText { text } | ContentBlock::Refusal { text } => {
            json!({"type": "text", "text": text})
        }
        ContentBlock::Audio { input_audio } => json!({"type": "text", "text": input_audio}),
        ContentBlock::Unknown { raw } => raw.clone(),
    }
}

/// An Anthropic `source` object: `base64` (the default) or `url`.
pub(super) fn encode_media_source(source: Option<&MediaSource>) -> Value {
    let Some(source) = source else {
        return json!({"type": "base64", "media_type": "image/png", "data": ""});
    };
    match (source.kind.as_deref(), &source.url) {
        (Some("url"), Some(url)) => json!({"type": "url", "url": url}),
        _ => json!({
            "type": "base64",
            "media_type": source.media_type.as_deref().unwrap_or("image/png"),
            "data": source.data.as_deref().unwrap_or("")
        }),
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
                            call: Default::default(),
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
        // An empty id is no id.
        id: field(body, "id").filter(|id| !id.is_empty()),
        model: field(body, "model").unwrap_or_default(),
        created_at: None,
        content,
        stop_reason: body
            .get("stop_reason")
            .and_then(|s| s.as_str())
            .map(StopReason::from_anthropic),
        usage: Usage::AnthropicJson(body.get("usage").cloned().unwrap_or(Value::Null)),
        output_item_ids: OutputItemIds::Indexed,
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
                StreamBlock::Thinking { .. } => json!({ "type": "thinking", "thinking": "" }),
                StreamBlock::ToolUse {
                    id,
                    name,
                    empty_input: false,
                    ..
                } => json!({ "type": "tool_use", "id": id, "name": name }),
                StreamBlock::ToolUse {
                    id,
                    name,
                    empty_input: true,
                    ..
                } => json!({ "type": "tool_use", "id": id, "name": name, "input": {} }),
                StreamBlock::RedactedThinking { data, .. } => {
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
        // Anthropic SSE carries no separate metadata, prefill or final
        // arguments event; the decoders targeting Anthropic never emit them.
        StreamEvent::MessageUpdate { .. }
        | StreamEvent::BlockPrefill { .. }
        | StreamEvent::ToolCallDone { .. } => bytes::Bytes::new(),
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

pub(super) fn block_delta(index: u32, delta: Value) -> bytes::Bytes {
    crate::proxy::sse::Codec::encode(
        "content_block_delta",
        &json!({
            "type": "content_block_delta",
            "index": index,
            "delta": delta
        }),
    )
}
