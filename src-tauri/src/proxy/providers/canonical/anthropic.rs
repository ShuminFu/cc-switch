//! Anthropic Messages codec（REF-13 PR 2 / PR 3）。
//!
//! 客户端一侧（Claude → Chat 桥接，PR 2）：请求解码、响应编码、流编码，在本文件。
//! 上游一侧（Codex → Anthropic 桥接，PR 3）：请求编码、响应解码、流解码，在
//! `anthropic_upstream.rs`。

use super::anthropic_upstream;
use super::{
    BlockDelta, BlockStart, ContentPart, DocumentSource, ImageSource, Message, MessageContent,
    ProtocolCodec, ReasoningEffort, Request, Response, Role, StreamEvent, Tool, ToolChoice,
    ToolResultContent, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::providers::transform::{
    resolve_reasoning_effort, strip_leading_anthropic_billing_header,
};
use crate::proxy::sse::SseEvent;
use serde_json::{json, Value};

#[derive(Debug, Default)]
pub(crate) struct AnthropicCodec {
    /// Anthropic 要求 `max_tokens`；规范化请求没有给出时使用（请求编码）
    default_max_tokens: u64,
    /// 上游流解码状态
    stream: anthropic_upstream::StreamDecoder,
}

impl AnthropicCodec {
    /// 作为上游（请求编码 / 响应与流解码）使用的 codec
    pub(crate) fn upstream(default_max_tokens: u64) -> Self {
        Self {
            default_max_tokens,
            ..Self::default()
        }
    }

    /// 完整的非流式消息按流事件重放（上游无视 `stream:true` 返回 JSON 时）
    pub(crate) fn decode_message_as_stream(&mut self, body: &Value) -> Vec<StreamEvent> {
        self.stream.decode_message(body, false)
    }
}

impl ProtocolCodec for AnthropicCodec {
    const NAME: &'static str = "Anthropic Messages";

    fn encode_request(&self, request: Request) -> Result<Value, ProxyError> {
        anthropic_upstream::encode_request(request, self.default_max_tokens)
    }

    fn decode_response(&self, body: Value) -> Result<Response, ProxyError> {
        anthropic_upstream::decode_response(body)
    }

    fn decode_stream(&mut self, event: SseEvent) -> Result<Vec<StreamEvent>, ProxyError> {
        Ok(self.stream.on_event(event))
    }

    fn finish_stream(&mut self) -> Result<Vec<StreamEvent>, ProxyError> {
        Ok(self.stream.finish(""))
    }

    fn stream_failed(&self) -> bool {
        self.stream.failed()
    }

    fn hold_stream_buffer(&self, buffer: &str) -> bool {
        anthropic_upstream::StreamDecoder::hold_buffer(buffer)
    }

    fn finish_stream_with_residual(
        &mut self,
        residual: &str,
    ) -> Result<Vec<StreamEvent>, ProxyError> {
        Ok(self.stream.finish(residual))
    }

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
                        strict: None,
                        openai_function: None,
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
            model: body.get("model").filter(|model| model.is_string()).cloned(),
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
            ..Request::default()
        })
    }

    fn encode_response(&self, response: Response) -> Result<Value, ProxyError> {
        let content: Vec<Value> = response.content.iter().map(encode_part).collect();
        Ok(json!({
            "id": response.id.unwrap_or_default(),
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
                    BlockStart::Text { initial } => json!({"type": "text", "text": initial}),
                    BlockStart::Reasoning => json!({"type": "thinking", "thinking": ""}),
                    BlockStart::NativeReasoning { block } => block,
                    // 参数随后以 input_json_delta 到达；与 Anthropic 一样带空的 `input`
                    BlockStart::ToolUse { id, name, .. } => {
                        json!({"type": "tool_use", "id": id, "name": name, "input": {}})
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
                    BlockDelta::Signature(signature) => {
                        json!({"type": "signature_delta", "signature": signature})
                    }
                    // Anthropic 的 tool_use 块开始后不能改名
                    BlockDelta::ToolIdentity { .. } => return Ok(Vec::new()),
                };
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": index, "delta": delta}),
                )
            }
            StreamEvent::Metadata { .. } => return Ok(Vec::new()),
            StreamEvent::BlockStop { index } | StreamEvent::ToolUseStop { index, .. } => (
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
    Message::new(Role::parse(role), content)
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
            source: decode_image_source(source),
        }),
        "tool_use" => Some(ContentPart::ToolUse {
            id: str_field(block, "id").to_string(),
            name: str_field(block, "name").to_string(),
            input: block.get("input").cloned().unwrap_or(json!({})),
            arguments: None,
        }),
        "tool_result" => Some(ContentPart::ToolResult {
            tool_use_id: str_field(block, "tool_use_id").to_string(),
            content: match block.get("content") {
                None => ToolResultContent::Missing,
                Some(Value::String(text)) => ToolResultContent::Text(text.clone()),
                Some(other) => ToolResultContent::Structured(other.clone()),
            },
            is_error: block.get("is_error").and_then(Value::as_bool) == Some(true),
        }),
        // 没有 thinking 文本的块保留原样：只有 Responses 编码器会用它的签名还原推理条目
        "thinking" => Some(match block.get("thinking").and_then(Value::as_str) {
            Some(text) => ContentPart::Reasoning {
                text: text.to_string(),
                signature: block
                    .get("signature")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            },
            None => ContentPart::Opaque {
                block: block.clone(),
            },
        }),
        "redacted_thinking" => Some(ContentPart::RedactedReasoning {
            data: str_field(block, "data").to_string(),
        }),
        // 服务端工具等 Anthropic 原生块：原样保留，非 Anthropic 编码器忽略
        _ => Some(ContentPart::Opaque {
            block: block.clone(),
        }),
    }
}

/// URL 图片只有在不带 base64 字段时才按 URL 解读；其余一律按 base64 读取
/// （缺省 `image/png` / 空数据，与旧桥接一致）。
fn decode_image_source(source: &Value) -> ImageSource {
    if source.get("type").and_then(Value::as_str) == Some("url")
        && source.get("media_type").is_none()
        && source.get("data").is_none()
    {
        if let Some(url) = source.get("url").and_then(Value::as_str) {
            return ImageSource::Url {
                url: url.to_string(),
            };
        }
    }
    ImageSource::Base64 {
        media_type: source
            .get("media_type")
            .and_then(Value::as_str)
            .unwrap_or("image/png")
            .to_string(),
        data: str_field(source, "data").to_string(),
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

pub(super) fn encode_part(part: &ContentPart) -> Value {
    match part {
        ContentPart::Text { text } | ContentPart::Refusal { text } => {
            json!({"type": "text", "text": text})
        }
        ContentPart::Reasoning { text, signature } => {
            let mut block = json!({"type": "thinking", "thinking": text});
            if let Some(signature) = signature {
                block["signature"] = json!(signature);
            }
            block
        }
        ContentPart::RedactedReasoning { data } => {
            json!({"type": "redacted_thinking", "data": data})
        }
        ContentPart::ToolUse {
            id, name, input, ..
        } => {
            json!({"type": "tool_use", "id": id, "name": name, "input": input})
        }
        ContentPart::Image { source } => json!({
            "type": "image",
            "source": encode_image_source(source)
        }),
        ContentPart::Document { source, title } => {
            let source = match source {
                DocumentSource::Base64 { media_type, data } => {
                    json!({"type": "base64", "media_type": media_type, "data": data})
                }
                DocumentSource::Url { url } => json!({"type": "url", "url": url}),
            };
            let mut block = json!({"type": "document", "source": source});
            if let Some(title) = title {
                block["title"] = json!(title);
            }
            block
        }
        ContentPart::ToolResult {
            tool_use_id,
            content,
            is_error,
        } => {
            let mut block = json!({"type": "tool_result", "tool_use_id": tool_use_id});
            match content {
                ToolResultContent::Missing => {}
                ToolResultContent::Text(text) => block["content"] = json!(text),
                ToolResultContent::Structured(value) => block["content"] = value.clone(),
                ToolResultContent::Parts(parts) => {
                    block["content"] = Value::Array(parts.iter().map(encode_part).collect())
                }
            }
            if *is_error {
                block["is_error"] = json!(true);
            }
            block
        }
        ContentPart::Opaque { block } => block.clone(),
        // Anthropic 没有对应的块：退化成文本，避免静默丢失
        ContentPart::File { file: value } | ContentPart::Audio { input_audio: value } => {
            json!({"type": "text", "text": canonical_json_string(value)})
        }
    }
}

fn encode_image_source(source: &ImageSource) -> Value {
    match source {
        ImageSource::Base64 { media_type, data } => {
            json!({"type": "base64", "media_type": media_type, "data": data})
        }
        ImageSource::Url { url } => json!({"type": "url", "url": url}),
        ImageSource::OpenAi(image_url) => json!({
            "type": "url",
            "url": image_url
                .as_str()
                .or_else(|| image_url.get("url").and_then(Value::as_str))
                .unwrap_or("")
        }),
    }
}

/// Anthropic `usage`：缓存桶只在非零时出现
fn usage_json(usage: &Usage) -> Value {
    if let Some(json) = &usage.anthropic {
        return json.clone();
    }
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
