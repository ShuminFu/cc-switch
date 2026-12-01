//! Anthropic Messages codec（REF-13 PR 2）。
//!
//! 已实现：请求解码、响应编码、流编码（Claude 客户端一侧需要的方向）。
//! 请求编码 / 响应解码 / 流解码留给 PR 3（Responses → Anthropic 桥接）。

use super::{
    BlockDelta, BlockStart, ContentPart, Message, MessageContent, ProtocolCodec, ReasoningEffort,
    Request, Response, Role, StreamEvent, Tool, ToolChoice, ToolResultContent, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::providers::transform::{
    resolve_reasoning_effort, strip_leading_anthropic_billing_header,
};
use crate::proxy::sse::SseEvent;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AnthropicCodec;

impl ProtocolCodec for AnthropicCodec {
    const NAME: &'static str = "Anthropic Messages";

    fn decode_request(&self, body: Value) -> Result<Request, ProxyError> {
        let mut system = Vec::new();
        match body.get("system") {
            Some(Value::String(text)) => push_system_text(&mut system, text),
            Some(Value::Array(blocks)) => {
                for block in blocks {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        push_system_text(&mut system, text);
                    }
                }
            }
            _ => {}
        }

        let messages = body
            .get("messages")
            .and_then(Value::as_array)
            .map(|msgs| msgs.iter().map(decode_message).collect())
            .unwrap_or_default();

        // Claude Code 的 BatchTool 是客户端内部工具，不转发
        let tools = body
            .get("tools")
            .and_then(Value::as_array)
            .map(|tools| {
                tools
                    .iter()
                    .filter(|t| t.get("type").and_then(Value::as_str) != Some("BatchTool"))
                    .map(|t| Tool {
                        name: t
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        description: t.get("description").cloned(),
                        input_schema: t.get("input_schema").cloned().unwrap_or(json!({})),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let reasoning_effort = resolve_reasoning_effort(&body).map(|effort| match effort {
            "low" => ReasoningEffort::Low,
            "medium" => ReasoningEffort::Medium,
            "high" => ReasoningEffort::High,
            _ => ReasoningEffort::Max,
        });

        Ok(Request {
            model: body
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_string),
            system,
            messages,
            max_tokens: body.get("max_tokens").cloned(),
            temperature: body.get("temperature").cloned(),
            top_p: body.get("top_p").cloned(),
            stop_sequences: body.get("stop_sequences").cloned(),
            stream: body.get("stream").cloned(),
            reasoning_effort,
            tools,
            tool_choice: body.get("tool_choice").map(decode_tool_choice),
        })
    }

    fn encode_response(&self, response: Response) -> Result<Value, ProxyError> {
        let content: Vec<Value> = response.content.iter().map(encode_part).collect();
        Ok(json!({
            "id": response.id,
            "type": "message",
            "role": "assistant",
            "content": content,
            "model": response.model,
            "stop_reason": response.stop_reason.map(|r| r.as_anthropic()),
            "stop_sequence": null,
            "usage": usage_json(&response.usage)
        }))
    }

    fn encode_stream(&mut self, event: StreamEvent) -> Result<Vec<SseEvent>, ProxyError> {
        let (name, payload) = match event {
            StreamEvent::MessageStart { id, model, usage } => (
                "message_start",
                json!({
                    "type": "message_start",
                    "message": {
                        "id": id,
                        "type": "message",
                        "role": "assistant",
                        "model": model,
                        "usage": usage_json(&usage)
                    }
                }),
            ),
            StreamEvent::BlockStart { index, block } => {
                let content_block = match block {
                    BlockStart::Text => json!({"type": "text", "text": ""}),
                    BlockStart::Reasoning => json!({"type": "thinking", "thinking": ""}),
                    BlockStart::ToolUse { id, name } => {
                        json!({"type": "tool_use", "id": id, "name": name})
                    }
                };
                (
                    "content_block_start",
                    json!({
                        "type": "content_block_start",
                        "index": index,
                        "content_block": content_block
                    }),
                )
            }
            StreamEvent::BlockDelta { index, delta } => {
                let delta = match delta {
                    BlockDelta::Text(text) => json!({"type": "text_delta", "text": text}),
                    BlockDelta::Reasoning(thinking) => {
                        json!({"type": "thinking_delta", "thinking": thinking})
                    }
                    BlockDelta::ToolInputJson(partial_json) => {
                        json!({"type": "input_json_delta", "partial_json": partial_json})
                    }
                };
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": index, "delta": delta}),
                )
            }
            StreamEvent::BlockStop { index } => (
                "content_block_stop",
                json!({"type": "content_block_stop", "index": index}),
            ),
            StreamEvent::MessageDelta { stop_reason, usage } => (
                "message_delta",
                json!({
                    "type": "message_delta",
                    "delta": {
                        "stop_reason": stop_reason.map(|r| r.as_anthropic()),
                        "stop_sequence": null
                    },
                    "usage": usage_json(&usage.unwrap_or_default())
                }),
            ),
            StreamEvent::MessageStop => ("message_stop", json!({"type": "message_stop"})),
            StreamEvent::Error { kind, message } => (
                "error",
                json!({"type": "error", "error": {"type": kind, "message": message}}),
            ),
        };
        Ok(vec![SseEvent::named(
            name,
            serde_json::to_string(&payload).unwrap_or_default(),
        )])
    }
}

/// 去掉 Claude Code 的动态计费头（#2350），空串不计入
fn push_system_text(system: &mut Vec<String>, text: &str) {
    let text = strip_leading_anthropic_billing_header(text);
    if !text.is_empty() {
        system.push(text.to_string());
    }
}

fn decode_message(msg: &Value) -> Message {
    let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
    let content = match msg.get("content") {
        None => MessageContent::Missing,
        Some(Value::String(text)) => MessageContent::Text(text.clone()),
        Some(Value::Array(blocks)) => {
            MessageContent::Parts(blocks.iter().filter_map(decode_block).collect())
        }
        Some(other) => MessageContent::Opaque(other.clone()),
    };
    Message {
        role: Role::parse(role),
        content,
    }
}

fn str_field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn decode_block(block: &Value) -> Option<ContentPart> {
    match str_field(block, "type") {
        "text" => block
            .get("text")
            .and_then(Value::as_str)
            .map(|text| ContentPart::Text {
                text: text.to_string(),
            }),
        "image" => block.get("source").map(|source| ContentPart::Image {
            media_type: source
                .get("media_type")
                .and_then(Value::as_str)
                .unwrap_or("image/png")
                .to_string(),
            data: str_field(source, "data").to_string(),
        }),
        "tool_use" => Some(ContentPart::ToolUse {
            id: str_field(block, "id").to_string(),
            name: str_field(block, "name").to_string(),
            input: block.get("input").cloned().unwrap_or(json!({})),
        }),
        "tool_result" => Some(ContentPart::ToolResult {
            tool_use_id: str_field(block, "tool_use_id").to_string(),
            content: match block.get("content") {
                None => ToolResultContent::Missing,
                Some(Value::String(text)) => ToolResultContent::Text(text.clone()),
                Some(other) => ToolResultContent::Structured(other.clone()),
            },
        }),
        "thinking" => {
            block
                .get("thinking")
                .and_then(Value::as_str)
                .map(|text| ContentPart::Reasoning {
                    text: text.to_string(),
                })
        }
        "redacted_thinking" => Some(ContentPart::RedactedReasoning {
            data: str_field(block, "data").to_string(),
        }),
        _ => None,
    }
}

/// Anthropic forms: `"auto" | "any" | "none"`, `{"type": "auto" | "any" | "none"}`,
/// `{"type": "tool", "name": "<X>"}`. Anything else is kept verbatim.
fn decode_tool_choice(tool_choice: &Value) -> ToolChoice {
    let kind = match tool_choice {
        Value::String(s) => s.as_str(),
        Value::Object(obj) => obj.get("type").and_then(Value::as_str).unwrap_or(""),
        _ => "",
    };
    match kind {
        "any" => ToolChoice::Any,
        "auto" => ToolChoice::Auto,
        "none" => ToolChoice::None,
        "tool" if tool_choice.is_object() => ToolChoice::Tool {
            name: str_field(tool_choice, "name").to_string(),
        },
        _ => ToolChoice::Other(tool_choice.clone()),
    }
}

fn encode_part(part: &ContentPart) -> Value {
    match part {
        ContentPart::Text { text } => json!({"type": "text", "text": text}),
        ContentPart::Reasoning { text } => json!({"type": "thinking", "thinking": text}),
        ContentPart::RedactedReasoning { data } => {
            json!({"type": "redacted_thinking", "data": data})
        }
        ContentPart::ToolUse { id, name, input } => {
            json!({"type": "tool_use", "id": id, "name": name, "input": input})
        }
        ContentPart::Image { media_type, data } => json!({
            "type": "image",
            "source": {"type": "base64", "media_type": media_type, "data": data}
        }),
        ContentPart::ToolResult {
            tool_use_id,
            content,
        } => {
            let mut block = json!({"type": "tool_result", "tool_use_id": tool_use_id});
            match content {
                ToolResultContent::Missing => {}
                ToolResultContent::Text(text) => block["content"] = json!(text),
                ToolResultContent::Structured(value) => block["content"] = value.clone(),
            }
            block
        }
    }
}

/// Anthropic `usage`：缓存桶只在非零时出现
fn usage_json(usage: &Usage) -> Value {
    let mut json = json!({
        "input_tokens": usage.input_tokens,
        "output_tokens": usage.output_tokens
    });
    if usage.cache_read_input_tokens > 0 {
        json["cache_read_input_tokens"] = json!(usage.cache_read_input_tokens);
    }
    if usage.cache_creation_input_tokens > 0 {
        json["cache_creation_input_tokens"] = json!(usage.cache_creation_input_tokens);
    }
    json
}
