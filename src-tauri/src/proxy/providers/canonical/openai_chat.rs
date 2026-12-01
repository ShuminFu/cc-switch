//! OpenAI Chat Completions codec（REF-13 PR 2）。
//!
//! 已实现：请求编码、响应解码、流解码（OpenAI 兼容上游一侧需要的方向）。
//! 请求解码 / 响应编码 / 流编码留给 PR 3（Codex Responses → Chat 桥接）。
//!
//! 横切处理暂时留在原处：工具 schema 清理调用 `transform::clean_schema`，
//! `prompt_cache_key` 与 `stream_options.include_usage` 仍由 `claude.rs` 注入。

use super::openai_chat_codex;
use super::{
    BlockDelta, BlockStart, ContentPart, ImageSource, Message, MessageContent, ProtocolCodec,
    Request, Response, StopReason, StreamEvent, ToolChoice, ToolResultContent, Usage,
};
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::providers::transform::{
    clean_schema, is_openai_o_series, supports_reasoning_effort,
};
use crate::proxy::sse::SseEvent;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
pub(crate) struct OpenAiChatCodec {
    /// 仅 Moonshot/Kimi/DeepSeek/MiMo 等需要 `reasoning_content` 兼容字段的上游开启
    preserve_reasoning_content: bool,
    stream: StreamState,
    /// `Some` 时按 Codex 桥接的规则处理（见 `openai_chat_codex.rs`）
    codex: Option<CodexProfile>,
}

#[derive(Debug, Default)]
struct CodexProfile {
    /// 供应商声明的 reasoning 能力
    reasoning_config: Option<CodexChatReasoningConfig>,
    stream: openai_chat_codex::StreamDecoder,
}

impl OpenAiChatCodec {
    pub(crate) fn new(preserve_reasoning_content: bool) -> Self {
        Self {
            preserve_reasoning_content,
            stream: StreamState::default(),
            codex: None,
        }
    }

    /// Codex Responses 客户端一侧使用的 Chat codec
    pub(crate) fn for_codex(reasoning_config: Option<CodexChatReasoningConfig>) -> Self {
        Self {
            codex: Some(CodexProfile {
                reasoning_config,
                stream: Default::default(),
            }),
            ..Self::default()
        }
    }
}

impl ProtocolCodec for OpenAiChatCodec {
    const NAME: &'static str = "OpenAI Chat";

    fn encode_request(&self, request: Request) -> Result<Value, ProxyError> {
        if let Some(codex) = &self.codex {
            return openai_chat_codex::encode_request(request, codex.reasoning_config.as_ref());
        }
        let mut result = json!({});
        // NOTE: 模型映射由上游统一处理（proxy::model_mapper），这里只做结构转换。
        if let Some(model) = &request.model {
            result["model"] = model.clone();
        }

        let mut messages: Vec<Value> = request
            .system
            .iter()
            .map(|text| json!({"role": "system", "content": text}))
            .collect();
        for message in &request.messages {
            encode_message(message, self.preserve_reasoning_content, &mut messages);
        }
        normalize_system_messages(&mut messages);
        result["messages"] = json!(messages);

        // o-series 模型需要 max_completion_tokens
        let model = request.model.as_ref().and_then(Value::as_str).unwrap_or("");
        if let Some(v) = request.max_tokens {
            if is_openai_o_series(model) {
                result["max_completion_tokens"] = v;
            } else {
                result["max_tokens"] = v;
            }
        }
        if let Some(v) = request.temperature {
            result["temperature"] = v;
        }
        if let Some(v) = request.top_p {
            result["top_p"] = v;
        }
        if let Some(v) = request.stop_sequences {
            result["stop"] = v;
        }
        if let Some(v) = request.stream {
            result["stream"] = v;
        }

        if supports_reasoning_effort(model) {
            if let Some(effort) = request.reasoning_effort {
                result["reasoning_effort"] = json!(effort.as_openai());
            }
        }

        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .into_iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": clean_schema(tool.input_schema)
                        }
                    })
                })
                .collect();
            result["tools"] = json!(tools);
        }

        if let Some(choice) = request.tool_choice {
            result["tool_choice"] = match choice {
                ToolChoice::Auto => json!("auto"),
                ToolChoice::Any => json!("required"),
                ToolChoice::None => json!("none"),
                ToolChoice::Tool { name } => {
                    json!({"type": "function", "function": {"name": name}})
                }
                ToolChoice::Other(value) => value,
            };
        }

        Ok(result)
    }

    fn decode_response(&self, body: Value) -> Result<Response, ProxyError> {
        if self.codex.is_some() {
            return openai_chat_codex::decode_response(body);
        }
        let choice = body
            .get("choices")
            .and_then(Value::as_array)
            .ok_or_else(|| ProxyError::TransformError("No choices in response".to_string()))?
            .first()
            .ok_or_else(|| ProxyError::TransformError("Empty choices array".to_string()))?;
        let message = choice
            .get("message")
            .ok_or_else(|| ProxyError::TransformError("No message in choice".to_string()))?;

        let mut content = Vec::new();
        let push_text = |content: &mut Vec<ContentPart>, text: Option<&str>| {
            if let Some(text) = text.filter(|t| !t.is_empty()) {
                content.push(ContentPart::Text {
                    text: text.to_string(),
                });
            }
        };

        // DeepSeek 等把思考内容放在 message.reasoning_content
        if let Some(reasoning) = message
            .get("reasoning_content")
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty())
        {
            content.push(ContentPart::Reasoning {
                text: reasoning.to_string(),
                signature: None,
            });
        }

        match message.get("content") {
            Some(Value::String(text)) => push_text(&mut content, Some(text)),
            Some(Value::Array(parts)) => {
                for part in parts {
                    match part.get("type").and_then(Value::as_str).unwrap_or("") {
                        "text" | "output_text" => {
                            push_text(&mut content, part.get("text").and_then(Value::as_str))
                        }
                        "refusal" => {
                            push_text(&mut content, part.get("refusal").and_then(Value::as_str))
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        // 有些 provider 把 refusal 放在 message 级别
        push_text(&mut content, message.get("refusal").and_then(Value::as_str));

        let mut has_tool_use = false;
        if let Some(tool_calls) = message.get("tool_calls").and_then(Value::as_array) {
            has_tool_use = !tool_calls.is_empty();
            for tc in tool_calls {
                let func = tc.get("function");
                let field = |key: &str| {
                    func.and_then(|f| f.get(key))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                };
                let args = field("arguments").unwrap_or_else(|| "{}".to_string());
                content.push(ContentPart::ToolUse {
                    id: tc
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    name: field("name").unwrap_or_default(),
                    input: serde_json::from_str(&args).unwrap_or(json!({})),
                    arguments: None,
                });
            }
        }
        // 兼容旧格式（function_call）
        if !has_tool_use {
            if let Some(function_call) = message.get("function_call") {
                let str_of = |key: &str| {
                    function_call
                        .get(key)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string()
                };
                let name = str_of("name");
                let has_arguments = function_call.get("arguments").is_some();
                let input = match function_call.get("arguments") {
                    Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(json!({})),
                    Some(v @ Value::Object(_)) | Some(v @ Value::Array(_)) => v.clone(),
                    _ => json!({}),
                };
                if !name.is_empty() || has_arguments {
                    content.push(ContentPart::ToolUse {
                        id: str_of("id"),
                        name,
                        input,
                        arguments: None,
                    });
                    has_tool_use = true;
                }
            }
        }

        let stop_reason = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .map(StopReason::from_openai_finish)
            .or(has_tool_use.then_some(StopReason::ToolUse));

        Ok(Response {
            id: Some(str_or_empty(&body, "id")),
            model: str_or_empty(&body, "model"),
            created: None,
            content,
            stop_reason,
            usage: decode_response_usage(body.get("usage").unwrap_or(&json!({}))),
            openai_usage: None,
        })
    }

    fn decode_stream(&mut self, event: SseEvent) -> Result<Vec<StreamEvent>, ProxyError> {
        if let Some(codex) = &mut self.codex {
            return Ok(codex.stream.on_event(event));
        }
        let mut out = Vec::new();
        self.stream.on_data(&event.data, &mut out);
        Ok(out)
    }

    fn finish_stream(&mut self) -> Result<Vec<StreamEvent>, ProxyError> {
        if let Some(codex) = &mut self.codex {
            return Ok(codex.stream.finish());
        }
        let mut out = Vec::new();
        self.stream.finish(&mut out);
        Ok(out)
    }

    fn stream_failed(&self) -> bool {
        self.codex
            .as_ref()
            .is_some_and(|codex| codex.stream.failed())
    }
}

fn str_or_empty(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// 编码一条消息，可能产生多条 Chat 消息：工具结果各成一条 `tool` 消息，
/// 排在该消息其余内容之前。
fn encode_message(message: &Message, preserve_reasoning_content: bool, out: &mut Vec<Value>) {
    let role = message.role.as_str();
    let parts = match &message.content {
        MessageContent::Missing => {
            out.push(json!({"role": role, "content": null}));
            return;
        }
        MessageContent::Text(text) => {
            out.push(json!({"role": role, "content": text}));
            return;
        }
        MessageContent::Opaque(value) => {
            out.push(json!({"role": role, "content": value}));
            return;
        }
        MessageContent::Parts(parts) => parts,
    };

    let mut content_parts = Vec::new();
    let mut tool_calls = Vec::new();
    // 仅在兼容 thinking tool-call 路径时生成 reasoning_content；
    // 通用 OpenAI-compatible 路径不发送该非标准字段。
    let mut reasoning_parts: Vec<&str> = Vec::new();

    for part in parts {
        match part {
            ContentPart::Text { text } => {
                content_parts.push(json!({"type": "text", "text": text}));
            }
            ContentPart::Image { source } => {
                let image_url = match source {
                    ImageSource::Base64 { media_type, data } => {
                        json!({"url": format!("data:{media_type};base64,{data}")})
                    }
                    ImageSource::Url { url } => json!({"url": url}),
                    ImageSource::OpenAi(image_url) => image_url.clone(),
                };
                content_parts.push(json!({"type": "image_url", "image_url": image_url}));
            }
            ContentPart::ToolUse {
                id, name, input, ..
            } => {
                tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": {"name": name, "arguments": canonical_json_string(input)}
                }));
            }
            ContentPart::ToolResult {
                tool_use_id,
                content,
                ..
            } => {
                let content = tool_result_text(content);
                out.push(json!({
                    "role": "tool",
                    "tool_call_id": tool_use_id,
                    "content": content
                }));
            }
            ContentPart::Reasoning { text, .. } => {
                if !text.is_empty() {
                    reasoning_parts.push(text);
                }
            }
            // Claude Code 把历史 thinking 加密成 redacted_thinking。MiMo/DeepSeek 要求
            // assistant tool-call 消息带非空 reasoning_content，真实内容不可得时用占位符。
            ContentPart::RedactedReasoning { .. } if preserve_reasoning_content => {
                reasoning_parts.push("[redacted thinking]");
            }
            ContentPart::RedactedReasoning { .. } => {}
            // Chat 没有对应字段（服务端工具块、文档等）
            ContentPart::Refusal { .. }
            | ContentPart::Document { .. }
            | ContentPart::File { .. }
            | ContentPart::Audio { .. }
            | ContentPart::Opaque { .. } => {}
        }
    }

    if content_parts.is_empty() && tool_calls.is_empty() {
        return;
    }
    let mut msg = json!({"role": role});
    msg["content"] = match content_parts.as_slice() {
        [] => Value::Null,
        // 单 text block 简化为纯字符串
        [single] => single
            .get("text")
            .cloned()
            .unwrap_or_else(|| json!(content_parts)),
        _ => json!(content_parts),
    };
    if !tool_calls.is_empty() {
        msg["tool_calls"] = json!(tool_calls);
        if preserve_reasoning_content && role == "assistant" {
            msg["reasoning_content"] = json!(if reasoning_parts.is_empty() {
                "tool call".to_string()
            } else {
                reasoning_parts.join("\n")
            });
        }
    }
    out.push(msg);
}

/// 工具结果压成 Chat `tool` 消息需要的字符串
pub(super) fn tool_result_text(content: &ToolResultContent) -> String {
    match content {
        ToolResultContent::Missing => String::new(),
        ToolResultContent::Text(text) => text.clone(),
        ToolResultContent::Structured(value) => canonical_json_string(value),
        ToolResultContent::Parts(parts) => parts
            .iter()
            .filter_map(|part| match part {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// 只保留一条 system 消息并放在最前：一条时前移，多条时按顺序以换行合并。
fn normalize_system_messages(messages: &mut Vec<Value>) {
    let is_system = |m: &Value| m.get("role").and_then(Value::as_str) == Some("system");
    let system_count = messages.iter().filter(|m| is_system(m)).count();
    if system_count == 0 {
        return;
    }
    if system_count == 1 {
        if let Some(index) = messages.iter().position(is_system) {
            if index > 0 {
                let message = messages.remove(index);
                messages.insert(0, message);
            }
        }
        return;
    }

    let mut parts = Vec::new();
    messages.retain(|message| {
        if !is_system(message) {
            return true;
        }
        match message.get("content") {
            Some(Value::String(text)) if !text.is_empty() => parts.push(text.clone()),
            Some(Value::Array(content_parts)) => {
                let text = content_parts
                    .iter()
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.is_empty() {
                    parts.push(text);
                }
            }
            _ => {}
        }
        false
    });
    if !parts.is_empty() {
        messages.insert(0, json!({"role": "system", "content": parts.join("\n")}));
    }
}

/// 非流式 usage：`prompt_tokens` 含缓存，换算成互斥的三桶
/// （input + cache_read + cache_creation == prompt_tokens）。
/// 直传的 Anthropic 风格字段优先于 OpenAI 嵌套 details。
fn decode_response_usage(usage: &Value) -> Usage {
    let u64_at = |pointer: &str| usage.pointer(pointer).and_then(Value::as_u64);
    let cache_read = u64_at("/cache_read_input_tokens")
        .or_else(|| u64_at("/prompt_tokens_details/cached_tokens"))
        .unwrap_or(0);
    let cache_creation = u64_at("/cache_creation_input_tokens")
        .or_else(|| {
            usage
                .pointer("/prompt_tokens_details/cache_write_tokens")
                .or_else(|| usage.pointer("/input_tokens_details/cache_write_tokens"))
                .and_then(Value::as_u64)
        })
        .unwrap_or(0);
    let input = u64_at("/prompt_tokens")
        .unwrap_or(0)
        .saturating_sub(cache_read)
        .saturating_sub(cache_creation);
    Usage {
        // 旧桥接把 input/output 截断为 u32，这里保持一致
        input_tokens: u64::from(input as u32),
        output_tokens: u64::from(u64_at("/completion_tokens").unwrap_or(0) as u32),
        cache_read_input_tokens: cache_read,
        cache_creation_input_tokens: cache_creation,
        reasoning_tokens: 0,
        anthropic: None,
    }
}

// ---------------------------------------------------------------------------
// 流式解码
// ---------------------------------------------------------------------------

/// OpenAI 流式响应 chunk。内容字段类型不符时整块被忽略；`usage` 宽松解析
/// （字段为 `null` / 非数字按 0，超出 u32 截到上限），不会连带丢掉同一块里的内容。
#[derive(Debug, Deserialize)]
struct StreamChunk {
    #[serde(default)]
    id: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    choices: Vec<StreamChoice>,
    #[serde(default, deserialize_with = "lenient_usage")]
    usage: Option<StreamUsage>,
}

fn lenient_usage<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<StreamUsage>, D::Error> {
    let usage = Option::<Value>::deserialize(deserializer)?;
    let number = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_u64)
            .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
    };
    Ok(usage.filter(Value::is_object).map(|u| StreamUsage {
        prompt_tokens: number(&u, "prompt_tokens").unwrap_or(0),
        completion_tokens: number(&u, "completion_tokens").unwrap_or(0),
        prompt_tokens_details: u
            .get("prompt_tokens_details")
            .filter(|d| d.is_object())
            .map(|d| PromptTokensDetails {
                cached_tokens: number(d, "cached_tokens").unwrap_or(0),
                cache_write_tokens: number(d, "cache_write_tokens").unwrap_or(0),
            }),
        cache_read_input_tokens: number(&u, "cache_read_input_tokens"),
        cache_creation_input_tokens: number(&u, "cache_creation_input_tokens"),
    }))
}

#[derive(Debug, Deserialize)]
struct StreamChoice {
    delta: Delta,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Delta {
    #[serde(default)]
    content: Option<String>,
    // OpenRouter/Kimi/其它 使用 reasoning，DeepSeek 使用 reasoning_content
    #[serde(default, alias = "reasoning_content")]
    reasoning: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<DeltaToolCall>>,
}

#[derive(Debug, Deserialize)]
struct DeltaToolCall {
    index: usize,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<DeltaFunction>,
}

#[derive(Debug, Deserialize)]
struct DeltaFunction {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

#[derive(Debug)]
struct StreamUsage {
    prompt_tokens: u32,
    completion_tokens: u32,
    prompt_tokens_details: Option<PromptTokensDetails>,
    /// 部分兼容服务直接返回 Anthropic 风格的缓存字段
    cache_read_input_tokens: Option<u32>,
    cache_creation_input_tokens: Option<u32>,
}

#[derive(Debug)]
struct PromptTokensDetails {
    cached_tokens: u32,
    cache_write_tokens: u32,
}

impl StreamUsage {
    /// 直传字段优先（即使为 0）；否则取非零的嵌套 details
    fn cache_read(&self) -> u32 {
        self.cache_read_input_tokens
            .or_else(|| self.prompt_tokens_details.as_ref().map(|d| d.cached_tokens))
            .unwrap_or(0)
    }

    fn cache_write(&self) -> u32 {
        self.cache_creation_input_tokens
            .or_else(|| {
                self.prompt_tokens_details
                    .as_ref()
                    .map(|d| d.cache_write_tokens)
            })
            .unwrap_or(0)
    }

    fn to_canonical(&self) -> Usage {
        let cache_read = self.cache_read();
        let cache_creation = self.cache_write();
        Usage {
            input_tokens: u64::from(
                self.prompt_tokens
                    .saturating_sub(cache_read)
                    .saturating_sub(cache_creation),
            ),
            output_tokens: u64::from(self.completion_tokens),
            cache_read_input_tokens: u64::from(cache_read),
            cache_creation_input_tokens: u64::from(cache_creation),
            reasoning_tokens: 0,
            anthropic: None,
        }
    }
}

/// Copilot 无限换行 bug：工具参数中连续空白字符达到该阈值时中止该 tool call
const INFINITE_WHITESPACE_THRESHOLD: usize = 500;

#[derive(Debug)]
struct ToolBlockState {
    /// 首次见到该 tool call 的顺序；块索引在块真正开始时才分配，被中止或从未
    /// 开始的调用不占索引（Anthropic 的块索引连续且按开始顺序递增）
    order: u32,
    block_index: u32,
    id: String,
    name: String,
    started: bool,
    pending_args: String,
    consecutive_whitespace: usize,
    aborted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NonToolBlock {
    Text,
    Reasoning,
}

/// Chat 流 → 规范化块事件的状态机。
#[derive(Debug, Default)]
struct StreamState {
    message_id: Option<String>,
    model: Option<String>,
    next_block_index: u32,
    sent_message_start: bool,
    // 某些上游（如 OpenRouter 的 kimi-k2.6）会发送多个带 finish_reason 的 chunk，
    // 而 Anthropic 每条消息只允许一个 message_delta（重复会让 Claude Code 断开）：
    // 只处理第一个 finish_reason，并把 message_delta 缓存到 [DONE] / 流末尾再发，
    // 以便带上最终 usage。
    finish_seen: bool,
    pending_delta: Option<(Option<StopReason>, Option<Usage>)>,
    sent_message_stop: bool,
    latest_usage: Option<Usage>,
    open_non_tool: Option<(NonToolBlock, u32)>,
    tools: HashMap<usize, ToolBlockState>,
    open_tool_blocks: HashSet<u32>,
}

impl StreamState {
    fn on_data(&mut self, data: &str, out: &mut Vec<StreamEvent>) {
        if data.trim() == "[DONE]" {
            log::debug!("[Claude/OpenRouter] <<< OpenAI SSE: [DONE]");
            if let Some((stop_reason, usage)) = self.pending_delta.take() {
                out.push(StreamEvent::MessageDelta { stop_reason, usage });
            }
            out.push(StreamEvent::MessageStop);
            self.sent_message_stop = true;
            return;
        }
        let Ok(chunk) = serde_json::from_str::<StreamChunk>(data) else {
            return;
        };
        self.on_chunk(chunk, out);
    }

    fn finish(&mut self, out: &mut Vec<StreamEvent>) {
        // 流自然结束但未收到 [DONE]：补发缓存的 message_delta 与 message_stop
        if let Some((stop_reason, usage)) = self.pending_delta.take() {
            out.push(StreamEvent::MessageDelta { stop_reason, usage });
            if !self.sent_message_stop {
                out.push(StreamEvent::MessageStop);
            }
        }
    }

    fn close_non_tool(&mut self, out: &mut Vec<StreamEvent>) {
        if let Some((_, index)) = self.open_non_tool.take() {
            out.push(StreamEvent::BlockStop { index });
        }
    }

    /// 确保当前非工具块是 `kind`，返回其索引
    fn ensure_non_tool(&mut self, kind: NonToolBlock, out: &mut Vec<StreamEvent>) -> u32 {
        if let Some((open, index)) = self.open_non_tool {
            if open == kind {
                return index;
            }
        }
        self.close_non_tool(out);
        let index = self.next_block_index;
        self.next_block_index += 1;
        out.push(StreamEvent::BlockStart {
            index,
            block: match kind {
                NonToolBlock::Text => BlockStart::Text {
                    initial: String::new(),
                },
                NonToolBlock::Reasoning => BlockStart::Reasoning,
            },
        });
        self.open_non_tool = Some((kind, index));
        index
    }

    fn on_chunk(&mut self, chunk: StreamChunk, out: &mut Vec<StreamEvent>) {
        if self.message_id.is_none() && !chunk.id.is_empty() {
            self.message_id = Some(chunk.id.clone());
        }
        if self.model.is_none() && !chunk.model.is_empty() {
            self.model = Some(chunk.model.clone());
        }

        let chunk_usage = chunk.usage.as_ref().map(StreamUsage::to_canonical);
        if let Some(usage) = &chunk_usage {
            self.latest_usage = Some(usage.clone());
            if let Some((_, pending_usage)) = self.pending_delta.as_mut() {
                *pending_usage = Some(usage.clone());
            }
        }

        let Some(choice) = chunk.choices.first() else {
            return;
        };

        if !self.sent_message_start {
            let usage = chunk_usage
                .clone()
                .map(|u| Usage {
                    output_tokens: 0,
                    ..u
                })
                .unwrap_or_default();
            out.push(StreamEvent::MessageStart {
                id: self.message_id.clone().unwrap_or_default(),
                model: self.model.clone().unwrap_or_default(),
                usage,
            });
            self.sent_message_start = true;
        }

        if let Some(reasoning) = &choice.delta.reasoning {
            let index = self.ensure_non_tool(NonToolBlock::Reasoning, out);
            out.push(StreamEvent::BlockDelta {
                index,
                delta: BlockDelta::Reasoning(reasoning.clone()),
            });
        }

        if let Some(content) = choice.delta.content.as_ref().filter(|c| !c.is_empty()) {
            let index = self.ensure_non_tool(NonToolBlock::Text, out);
            out.push(StreamEvent::BlockDelta {
                index,
                delta: BlockDelta::Text(content.clone()),
            });
        }

        if let Some(tool_calls) = choice.delta.tool_calls.as_ref().filter(|t| !t.is_empty()) {
            self.close_non_tool(out);
            for tool_call in tool_calls {
                self.on_tool_call_delta(tool_call, out);
            }
        }

        if let Some(finish_reason) = &choice.finish_reason {
            self.on_finish(finish_reason, chunk_usage, out);
        }
    }

    fn on_tool_call_delta(&mut self, tool_call: &DeltaToolCall, out: &mut Vec<StreamEvent>) {
        let order = self.tools.len() as u32;
        let state = self
            .tools
            .entry(tool_call.index)
            .or_insert_with(|| ToolBlockState {
                order,
                block_index: 0,
                id: String::new(),
                name: String::new(),
                started: false,
                pending_args: String::new(),
                consecutive_whitespace: 0,
                aborted: false,
            });
        if state.aborted {
            return;
        }
        if let Some(id) = &tool_call.id {
            state.id = id.clone();
        }
        if let Some(name) = tool_call.function.as_ref().and_then(|f| f.name.as_ref()) {
            state.name = name.clone();
        }

        let should_start = !state.started && !state.id.is_empty() && !state.name.is_empty();
        if should_start {
            state.started = true;
            state.block_index = self.next_block_index;
            self.next_block_index += 1;
        }
        let pending_after_start = (should_start && !state.pending_args.is_empty())
            .then(|| std::mem::take(&mut state.pending_args));

        let mut immediate = None;
        if let Some(args) = tool_call
            .function
            .as_ref()
            .and_then(|f| f.arguments.clone())
        {
            for ch in args.chars() {
                if ch.is_whitespace() {
                    state.consecutive_whitespace += 1;
                } else {
                    state.consecutive_whitespace = 0;
                }
            }
            if state.consecutive_whitespace >= INFINITE_WHITESPACE_THRESHOLD {
                log::warn!(
                    "[Copilot] 检测到无限空白 bug (tool: {}), 中止此 tool call 流",
                    state.name
                );
                state.aborted = true;
            } else if state.started {
                immediate = Some(args);
            } else {
                state.pending_args.push_str(&args);
            }
        }

        let index = state.block_index;
        if should_start {
            out.push(StreamEvent::BlockStart {
                index,
                block: BlockStart::ToolUse {
                    id: state.id.clone(),
                    name: state.name.clone(),
                    reasoning: None,
                },
            });
            self.open_tool_blocks.insert(index);
        }
        for args in [pending_after_start, immediate].into_iter().flatten() {
            out.push(StreamEvent::BlockDelta {
                index,
                delta: BlockDelta::ToolInputJson(args),
            });
        }
    }

    fn on_finish(
        &mut self,
        finish_reason: &str,
        chunk_usage: Option<Usage>,
        out: &mut Vec<StreamEvent>,
    ) {
        let stop_reason = Some(StopReason::from_openai_finish(finish_reason));
        let usage = chunk_usage.or_else(|| self.latest_usage.clone());

        if self.finish_seen {
            // 重复的 finish_reason：只用更完整的 usage 更新缓存的 message_delta
            if let (Some((_, pending_usage)), Some(usage)) = (&mut self.pending_delta, usage) {
                *pending_usage = Some(usage);
            }
            return;
        }
        self.finish_seen = true;

        self.close_non_tool(out);

        // 参数先于 id/name 到达的工具块：用兜底 id/name 补发开始事件
        let mut late_starts: Vec<(u32, String, String, String)> = self
            .tools
            .iter_mut()
            .filter(|(_, state)| {
                !state.started
                    && (!state.pending_args.is_empty()
                        || !state.id.is_empty()
                        || !state.name.is_empty())
            })
            .map(|(tool_index, state)| {
                state.started = true;
                let id = if state.id.is_empty() {
                    format!("tool_call_{tool_index}")
                } else {
                    state.id.clone()
                };
                let name = if state.name.is_empty() {
                    "unknown_tool".to_string()
                } else {
                    state.name.clone()
                };
                (
                    state.order,
                    id,
                    name,
                    std::mem::take(&mut state.pending_args),
                )
            })
            .collect();
        late_starts.sort_unstable_by_key(|(order, ..)| *order);
        for (order, id, name, pending) in late_starts {
            let index = self.next_block_index;
            self.next_block_index += 1;
            if let Some(state) = self.tools.values_mut().find(|state| state.order == order) {
                state.block_index = index;
            }
            out.push(StreamEvent::BlockStart {
                index,
                block: BlockStart::ToolUse {
                    id,
                    name,
                    reasoning: None,
                },
            });
            self.open_tool_blocks.insert(index);
            if !pending.is_empty() {
                out.push(StreamEvent::BlockDelta {
                    index,
                    delta: BlockDelta::ToolInputJson(pending),
                });
            }
        }

        let mut open: Vec<u32> = self.open_tool_blocks.drain().collect();
        open.sort_unstable();
        out.extend(
            open.into_iter()
                .map(|index| StreamEvent::BlockStop { index }),
        );

        self.pending_delta = Some((stop_reason, usage));
    }
}
