//! OpenAI Responses codec（REF-13 PR 3）。
//!
//! 已实现：请求解码、响应编码、流编码（Codex 客户端一侧需要的方向）。
//!
//! Responses 的 `input` 是扁平的条目列表（消息、函数调用、调用结果、推理 …）。
//! 解码时把它合并成规范化的“轮次”（[`Message`]）：连续的工具调用归入一条
//! assistant 消息、推理归属到相邻的 assistant 轮次。合并规则取决于上游协议，
//! 见 [`CodexUpstream`]：
//! - `Chat`：按 OpenAI Chat 的消息形态合并（工具调用一条 assistant 消息，
//!   推理挂在 `reasoning`），保留空白文本、`type: "text"` 内容块与未完成的调用；
//! - `Anthropic`：按 Anthropic 的轮次合并（同角色相邻内容块并入一条消息，
//!   `tool_result` 排在用户轮次最前，已签名 thinking 排在 assistant 轮次最前），
//!   丢弃空白文本与未完成的调用，严格解析函数参数。
//!
//! 工具名的扁平化（namespace / custom / tool_search → 函数工具）沿用
//! [`CodexToolContext`]；编码响应时再用它把名字还原成 Codex 的工具形态。

use super::codex_tools::{
    build_codex_tool_context_from_request, chat_usage_to_responses_usage,
    custom_tool_input_from_chat_arguments, decode_anthropic_thinking_block, instruction_text,
    is_meaningful_text, response_tool_call_item_from_chat_name,
    response_tool_call_item_id_from_chat_name, responses_input_file_to_chat_file,
    responses_reasoning_item_from_anthropic_block, responses_system_text, CodexToolContext,
    CUSTOM_TOOL_INPUT_FIELD, EXTRA_CHAT_PASSTHROUGH_FIELDS, TOOL_SEARCH_PROXY_NAME,
};
use super::openai_responses_upstream as upstream;
use super::openai_responses_upstream::{
    sanitize_anthropic_tool_use_input, TOOL_RESULT_ERROR_MARKER,
};
use super::{
    BlockDelta, BlockStart, CodexUpstream, ContentPart, DocumentSource, ImageSource, Message,
    MessageContent, ProtocolCodec, Request, Response, Role, StopReason, StreamEvent, Tool,
    ToolChoice, ToolResultContent, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::{
    canonical_json_string, canonicalize_json_string_if_parseable, canonicalize_tool_arguments,
};
use crate::proxy::providers::codex_chat_common::{
    extract_reasoning_field_text, extract_reasoning_summary_text,
};
use crate::proxy::providers::codex_responses_sse as sse;
use crate::proxy::sse::SseEvent;
use bytes::Bytes;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub(crate) struct OpenAiResponsesCodec {
    /// Codex 请求要发往的上游协议（决定 `input` 的读法与条目 id 形态）
    target: CodexUpstream,
    /// 原始 Responses 请求的工具上下文，用于把上游工具名还原成 Codex 形态
    tool_context: CodexToolContext,
    stream: StreamEncoder,
    /// 作为上游（Claude → Responses）时的流解码状态
    upstream: upstream::StreamDecoder,
}

impl OpenAiResponsesCodec {
    pub(crate) fn new(target: CodexUpstream, tool_context: CodexToolContext) -> Self {
        Self {
            target,
            tool_context,
            stream: StreamEncoder::default(),
            upstream: upstream::StreamDecoder::default(),
        }
    }

    /// 作为上游（Claude → Responses：请求编码 / 响应与流解码）使用的 codec；
    /// 这些方向不读 [`CodexUpstream`]
    pub(crate) fn upstream() -> Self {
        Self::new(CodexUpstream::Chat, CodexToolContext::default())
    }

    fn message_item_id(&self, response_id: &str, output_index: u32) -> String {
        self.item_id(format!("{response_id}_msg"), output_index)
    }

    fn reasoning_item_id(&self, response_id: &str, output_index: u32) -> String {
        self.item_id(format!("rs_{response_id}"), output_index)
    }

    /// 条目 id 带输出序号（`{plain}_{n}`）：Anthropic 上游总是带；Chat 上游只在
    /// 这条流里已有同 id 的条目时带，保证一个响应里的条目 id 互不相同
    fn item_id(&self, plain: String, output_index: u32) -> String {
        let taken = self
            .stream
            .blocks
            .values()
            .any(|block| block.item_id == plain);
        if self.target.indexed_item_ids() || taken {
            format!("{plain}_{output_index}")
        } else {
            plain
        }
    }
}

impl ProtocolCodec for OpenAiResponsesCodec {
    const NAME: &'static str = "OpenAI Responses";

    fn decode_request(&self, body: Value) -> Result<Request, ProxyError> {
        let tool_context = build_codex_tool_context_from_request(&body);
        let mut openai_passthrough = Map::new();
        for key in ["max_tokens", "max_completion_tokens"]
            .into_iter()
            .chain(EXTRA_CHAT_PASSTHROUGH_FIELDS.iter().copied())
            .filter(|key| *key != "parallel_tool_calls")
        {
            if let Some(value) = body.get(key) {
                openai_passthrough.insert(key.to_string(), value.clone());
            }
        }

        let mut request = Request {
            model: body.get("model").cloned(),
            max_tokens: body.get("max_output_tokens").cloned(),
            temperature: body.get("temperature").cloned(),
            top_p: body.get("top_p").cloned(),
            stream: body.get("stream").cloned(),
            reasoning: body.get("reasoning").cloned(),
            tools: tool_context
                .chat_tools()
                .iter()
                .map(tool_from_chat_tool)
                .collect(),
            tool_choice: body
                .get("tool_choice")
                .map(|choice| decode_tool_choice(choice, &tool_context)),
            parallel_tool_calls: body.get("parallel_tool_calls").cloned(),
            openai_passthrough,
            ..Request::default()
        };

        match self.target {
            CodexUpstream::Chat => chat_reading::decode_input(&body, &tool_context, &mut request),
            CodexUpstream::Anthropic => {
                anthropic_reading::decode_input(&body, &tool_context, &mut request)?
            }
        }
        Ok(request)
    }

    fn encode_response(&self, response: Response) -> Result<Value, ProxyError> {
        let response_id = response_id(response.id.as_deref());
        // OpenAI 兼容 thinking 上游要求工具调用回放时带上同一轮的推理
        let reasoning = response.content.iter().find_map(|part| match part {
            ContentPart::Reasoning {
                text,
                signature: None,
            } if !text.is_empty() => Some(text.as_str()),
            _ => None,
        });

        let mut output: Vec<Value> = Vec::new();
        let mut message_parts: Vec<Value> = Vec::new();
        let flush = |output: &mut Vec<Value>, message_parts: &mut Vec<Value>| {
            if !message_parts.is_empty() {
                let index = output.len() as u32;
                output.push(json!({
                    "id": self.message_item_id(&response_id, index),
                    "type": "message",
                    "status": "completed",
                    "role": "assistant",
                    "content": std::mem::take(message_parts)
                }));
            }
        };

        for part in &response.content {
            match part {
                ContentPart::Text { text } => message_parts.push(json!({
                    "type": "output_text",
                    "text": text,
                    "annotations": []
                })),
                ContentPart::Refusal { text } => {
                    message_parts.push(json!({"type": "refusal", "refusal": text}))
                }
                ContentPart::ToolUse {
                    id,
                    name,
                    input,
                    arguments,
                } => {
                    flush(&mut output, &mut message_parts);
                    let arguments = arguments
                        .clone()
                        .unwrap_or_else(|| canonical_json_string(input));
                    let item_id =
                        response_tool_call_item_id_from_chat_name(id, name, &self.tool_context);
                    output.push(response_tool_call_item_from_chat_name(
                        &item_id,
                        "completed",
                        id,
                        name,
                        &arguments,
                        reasoning,
                        &self.tool_context,
                    ));
                }
                ContentPart::Reasoning { .. }
                | ContentPart::RedactedReasoning { .. }
                | ContentPart::Opaque { .. } => {
                    let Some(block) = reasoning_block(part) else {
                        continue;
                    };
                    flush(&mut output, &mut message_parts);
                    let item_id = self.reasoning_item_id(&response_id, output.len() as u32);
                    match block {
                        ReasoningBlock::Plain(text) => {
                            if !text.is_empty() {
                                output.push(sse::reasoning_item(&item_id, text));
                            }
                        }
                        ReasoningBlock::Anthropic(block) => {
                            if let Some(item) =
                                responses_reasoning_item_from_anthropic_block(&item_id, &block)
                            {
                                output.push(item);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        flush(&mut output, &mut message_parts);

        let (status, incomplete_reason) = response
            .stop_reason
            .map(StopReason::to_responses_status)
            .unwrap_or(("completed", None));
        let usage = match &response.openai_usage {
            Some(raw) => chat_usage_to_responses_usage(Some(raw)),
            None => usage_json(&response.usage),
        };
        let mut result = json!({
            "id": response_id,
            "object": "response",
            "created_at": response.created.unwrap_or(0),
            "status": status,
            "model": response.model,
            "output": output,
            "usage": usage
        });
        if let Some(reason) = incomplete_reason {
            result["incomplete_details"] = json!({ "reason": reason });
        }
        Ok(result)
    }

    fn encode_stream(&mut self, event: StreamEvent) -> Result<Vec<SseEvent>, ProxyError> {
        let bytes = self.encode_stream_bytes(event);
        Ok(bytes.into_iter().map(bytes_to_sse).collect())
    }

    fn encode_request(&self, request: Request) -> Result<Value, ProxyError> {
        upstream::encode_request(request)
    }

    fn decode_response(&self, body: Value) -> Result<Response, ProxyError> {
        upstream::decode_response(body)
    }

    fn decode_stream(&mut self, event: SseEvent) -> Result<Vec<StreamEvent>, ProxyError> {
        Ok(self.upstream.on_event(event))
    }

    fn hold_stream_buffer(&self, buffer: &str) -> bool {
        upstream::looks_like_json(buffer)
    }

    fn finish_stream_with_residual(
        &mut self,
        residual: &str,
    ) -> Result<Vec<StreamEvent>, ProxyError> {
        Ok(self.upstream.finish(residual))
    }
}

/// 推理块在 Responses 里的两种形态
enum ReasoningBlock<'a> {
    /// 明文摘要（OpenAI 兼容上游）
    Plain(&'a str),
    /// 可回放的 Anthropic thinking / redacted_thinking 块（编码进 `encrypted_content`）
    Anthropic(Value),
}

fn reasoning_block(part: &ContentPart) -> Option<ReasoningBlock<'_>> {
    match part {
        ContentPart::Reasoning {
            text,
            signature: None,
        } => Some(ReasoningBlock::Plain(text)),
        ContentPart::Reasoning {
            text,
            signature: Some(signature),
        } => Some(ReasoningBlock::Anthropic(
            json!({"type": "thinking", "thinking": text, "signature": signature}),
        )),
        ContentPart::RedactedReasoning { data } => Some(ReasoningBlock::Anthropic(
            json!({"type": "redacted_thinking", "data": data}),
        )),
        ContentPart::Opaque { block }
            if matches!(
                block.get("type").and_then(Value::as_str),
                Some("thinking" | "redacted_thinking")
            ) =>
        {
            Some(ReasoningBlock::Anthropic(block.clone()))
        }
        _ => None,
    }
}

/// Responses 响应 id：上游 id 缺失时用 `resp_ccswitch`，否则补 `resp_` 前缀
fn response_id(id: Option<&str>) -> String {
    match id {
        None => "resp_ccswitch".to_string(),
        Some(id) if id.starts_with("resp_") => id.to_string(),
        Some(id) => format!("resp_{id}"),
    }
}

/// 规范化用量 → Responses `usage`：`input_tokens` 是含缓存读写的总输入，
/// 缓存读写作为其子集出现在 `input_tokens_details`
fn usage_json(usage: &Usage) -> Value {
    let input_tokens = usage
        .input_tokens
        .saturating_add(usage.cache_read_input_tokens)
        .saturating_add(usage.cache_creation_input_tokens);
    let mut result = json!({
        "input_tokens": input_tokens,
        "output_tokens": usage.output_tokens,
        "total_tokens": input_tokens.saturating_add(usage.output_tokens),
        "output_tokens_details": { "reasoning_tokens": usage.reasoning_tokens }
    });
    if usage.cache_read_input_tokens > 0 || usage.cache_creation_input_tokens > 0 {
        result["input_tokens_details"] = json!({
            "cached_tokens": usage.cache_read_input_tokens,
            "cache_write_tokens": usage.cache_creation_input_tokens
        });
    }
    // 兼容窗口内保留旧的顶层别名
    if usage.cache_creation_input_tokens > 0 {
        result["cache_creation_input_tokens"] = json!(usage.cache_creation_input_tokens);
    }
    result
}

/// `codex_responses_sse` 的构造器产出线格式字节；拆回 [`SseEvent`]
/// （`event: X\ndata: Y\n\n`，JSON 里不会出现裸换行）
fn bytes_to_sse(bytes: Bytes) -> SseEvent {
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_suffix("\n\n").unwrap_or(&text);
    match text
        .strip_prefix("event: ")
        .and_then(|rest| rest.split_once("\ndata: "))
    {
        Some((event, data)) => SseEvent::named(event, data.to_string()),
        None => SseEvent {
            event: None,
            data: text.strip_prefix("data: ").unwrap_or(text).to_string(),
        },
    }
}

fn tool_from_chat_tool(chat_tool: &Value) -> Tool {
    let function = chat_tool.get("function");
    let field = |key: &str| function.and_then(|f| f.get(key)).cloned();
    Tool {
        name: function
            .and_then(|f| f.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        description: field("description"),
        input_schema: field("parameters").unwrap_or(Value::Null),
        strict: field("strict"),
        openai_function: function.cloned(),
    }
}

fn decode_tool_choice(choice: &Value, tool_context: &CodexToolContext) -> ToolChoice {
    match choice {
        Value::String(s) => match s.as_str() {
            "auto" => ToolChoice::Auto,
            "required" => ToolChoice::Any,
            "none" => ToolChoice::None,
            _ => ToolChoice::Other(choice.clone()),
        },
        Value::Object(obj) => {
            let name = obj.get("name").and_then(Value::as_str).unwrap_or("");
            match obj.get("type").and_then(Value::as_str) {
                Some("function") => ToolChoice::Tool {
                    name: tool_context.chat_name_for_response_function(
                        name,
                        obj.get("namespace").and_then(Value::as_str),
                    ),
                },
                Some("tool_search") => ToolChoice::Tool {
                    name: TOOL_SEARCH_PROXY_NAME.to_string(),
                },
                Some("custom") => ToolChoice::Tool {
                    name: name.to_string(),
                },
                _ => ToolChoice::Other(choice.clone()),
            }
        }
        _ => ToolChoice::Other(choice.clone()),
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn custom_tool_input(item: &Value) -> Value {
    json!({ CUSTOM_TOOL_INPUT_FIELD: item.get("input").cloned().unwrap_or_else(|| json!("")) })
}

// ---------------------------------------------------------------------------
// Chat 桥接的读法
// ---------------------------------------------------------------------------

mod chat_reading {
    use super::*;

    pub(super) fn decode_input(
        body: &Value,
        tool_context: &CodexToolContext,
        request: &mut Request,
    ) {
        if let Some(instructions) = body.get("instructions") {
            let instructions = instruction_text(instructions);
            if !instructions.is_empty() {
                request.system.push(instructions);
            }
        }

        let mut builder = Builder::default();
        match body.get("input") {
            Some(Value::String(text)) => builder
                .messages
                .push(Message::new(Role::User, MessageContent::Text(text.clone()))),
            Some(Value::Array(items)) => {
                for item in items {
                    builder.item(item, tool_context);
                }
            }
            Some(input @ Value::Object(_)) => builder.item(input, tool_context),
            _ => {}
        }
        // 尾部剩余的推理回溯附挂到最后一条 assistant
        builder.flush_tool_calls();
        builder.attach_pending_to_previous();
        request.messages = builder.messages;
    }

    /// 旧 Chat 桥接的调用 id 读法：`call_id` 存在（即使不是字符串）时不回退到 `id`
    fn call_id(item: &Value) -> String {
        item.get("call_id")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    fn role(role: &str) -> Role {
        match role {
            "system" | "developer" => Role::System,
            "assistant" => Role::Assistant,
            "tool" => Role::Tool,
            _ => Role::User,
        }
    }

    /// Responses 内容 → Chat 消息内容：纯文本内容块列表压成以换行拼接的字符串，
    /// 含图片 / 文件 / 音频时保留为内容块
    fn content(content: &Value) -> MessageContent {
        let parts = match content {
            Value::Null => return MessageContent::Missing,
            Value::String(text) => return MessageContent::Text(text.clone()),
            Value::Array(parts) => parts,
            other => return MessageContent::Opaque(other.clone()),
        };

        let mut out = Vec::new();
        let mut has_non_text_part = false;
        for part in parts {
            let text_key = match str_of(part, "type") {
                "input_text" | "output_text" | "text" => Some("text"),
                "refusal" => Some("refusal"),
                _ => None,
            };
            if let Some(key) = text_key {
                if let Some(text) = part.get(key).and_then(Value::as_str) {
                    if !text.is_empty() {
                        out.push(ContentPart::Text {
                            text: text.to_string(),
                        });
                    }
                }
                continue;
            }
            match str_of(part, "type") {
                "input_image" => {
                    if let Some(image_url) = part.get("image_url") {
                        let image_url = if image_url.is_object() {
                            image_url.clone()
                        } else {
                            json!({ "url": image_url.as_str().unwrap_or_default() })
                        };
                        out.push(ContentPart::Image {
                            source: ImageSource::OpenAi(image_url),
                        });
                        has_non_text_part = true;
                    }
                }
                "input_file" => {
                    if let Some(file) = responses_input_file_to_chat_file(part) {
                        out.push(ContentPart::File { file });
                        has_non_text_part = true;
                    }
                }
                "input_audio" => {
                    if let Some(input_audio) = part.get("input_audio") {
                        out.push(ContentPart::Audio {
                            input_audio: input_audio.clone(),
                        });
                        has_non_text_part = true;
                    }
                }
                _ => {}
            }
        }

        if has_non_text_part {
            return MessageContent::Parts(out);
        }
        MessageContent::Text(
            out.iter()
                .filter_map(|part| match part {
                    ContentPart::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    /// `reasoning_content` 的追加规则：已有非空内容时以空行分隔追加
    fn append_reasoning(message: &mut Message, reasoning: &str) {
        let reasoning = reasoning.trim();
        if reasoning.is_empty() {
            return;
        }
        match message.reasoning.as_mut() {
            Some(existing) if !existing.is_empty() => {
                existing.push_str("\n\n");
                existing.push_str(reasoning);
            }
            _ => message.reasoning = Some(reasoning.to_string()),
        }
    }

    fn append_pending(pending: &mut Option<String>, reasoning: Option<String>, unique: bool) {
        let Some(reasoning) = reasoning else {
            return;
        };
        let reasoning = reasoning.trim();
        if reasoning.is_empty() {
            return;
        }
        match pending {
            Some(existing) if unique && existing.contains(reasoning) => {}
            Some(existing) if !existing.is_empty() => {
                existing.push_str("\n\n");
                existing.push_str(reasoning);
            }
            _ => *pending = Some(reasoning.to_string()),
        }
    }

    /// 扁平 `input` → Chat 形态的轮次。推理先进入 `pending_reasoning`，前向附挂到其后的
    /// assistant 消息 / 工具调用；遇到回合边界（user 等）或输入结束时回溯附挂到上一条
    /// assistant，绝不跨 user 回合泄漏。
    #[derive(Default)]
    struct Builder {
        messages: Vec<Message>,
        pending_tool_calls: Vec<ContentPart>,
        pending_reasoning: Option<String>,
        last_assistant_index: Option<usize>,
    }

    impl Builder {
        fn item(&mut self, item: &Value, tool_context: &CodexToolContext) {
            match item.get("type").and_then(Value::as_str) {
                Some("function_call") => {
                    append_pending(
                        &mut self.pending_reasoning,
                        extract_reasoning_field_text(item),
                        true,
                    );
                    let name = str_of(item, "name");
                    let arguments = canonicalize_tool_arguments(item.get("arguments"));
                    self.pending_tool_calls.push(ContentPart::ToolUse {
                        id: call_id(item),
                        name: tool_context.chat_name_for_response_function(
                            name,
                            item.get("namespace").and_then(Value::as_str),
                        ),
                        input: serde_json::from_str(&arguments).unwrap_or(Value::Null),
                        arguments: Some(arguments),
                    });
                }
                Some("custom_tool_call") => {
                    append_pending(
                        &mut self.pending_reasoning,
                        extract_reasoning_field_text(item),
                        true,
                    );
                    self.pending_tool_calls.push(ContentPart::ToolUse {
                        id: call_id(item),
                        name: str_of(item, "name").to_string(),
                        input: custom_tool_input(item),
                        arguments: None,
                    });
                }
                Some("tool_search_call") => {
                    append_pending(
                        &mut self.pending_reasoning,
                        extract_reasoning_field_text(item),
                        true,
                    );
                    let arguments = item.get("arguments");
                    self.pending_tool_calls.push(ContentPart::ToolUse {
                        id: call_id(item),
                        name: TOOL_SEARCH_PROXY_NAME.to_string(),
                        input: arguments
                            .filter(|value| value.is_object())
                            .cloned()
                            .unwrap_or_else(|| json!({})),
                        arguments: Some(
                            arguments
                                .map(canonical_json_string)
                                .unwrap_or_else(|| "{}".to_string()),
                        ),
                    });
                }
                Some(
                    kind @ ("function_call_output"
                    | "custom_tool_call_output"
                    | "tool_search_output"),
                ) => {
                    self.flush_tool_calls();
                    let output = if kind == "function_call_output" {
                        match item.get("output") {
                            Some(Value::String(s)) => canonicalize_json_string_if_parseable(s),
                            Some(v) => canonical_json_string(v),
                            None => String::new(),
                        }
                    } else {
                        // Chat 没有 custom / tool_search 结果的概念：整个条目序列化为文本
                        canonical_json_string(item)
                    };
                    self.messages.push(Message::new(
                        Role::Tool,
                        MessageContent::Parts(vec![ContentPart::ToolResult {
                            tool_use_id: str_of(item, "call_id").to_string(),
                            content: ToolResultContent::Text(output),
                            is_error: false,
                        }]),
                    ));
                }
                Some("reasoning") => append_pending(
                    &mut self.pending_reasoning,
                    extract_reasoning_summary_text(item),
                    false,
                ),
                Some("input_text" | "input_image" | "input_file" | "input_audio") => {
                    self.flush_tool_calls();
                    let role = item
                        .get("role")
                        .and_then(Value::as_str)
                        .map(role)
                        .unwrap_or(Role::User);
                    let mut message =
                        Message::new(role, content(&Value::Array(vec![item.clone()])));
                    if message.role == Role::Assistant {
                        self.attach_pending_to(&mut message);
                    } else {
                        self.attach_pending_to_previous();
                    }
                    self.push_message(message);
                }
                _ => {
                    self.flush_tool_calls();
                    if item.get("role").is_some() || item.get("content").is_some() {
                        let role = role(item.get("role").and_then(Value::as_str).unwrap_or("user"));
                        let content = item
                            .get("content")
                            .map(content)
                            .unwrap_or(MessageContent::Missing);
                        let mut message = Message::new(role, content);
                        if message.role == Role::Assistant {
                            append_pending(
                                &mut self.pending_reasoning,
                                extract_reasoning_field_text(item),
                                false,
                            );
                            self.attach_pending_to(&mut message);
                        } else {
                            self.attach_pending_to_previous();
                        }
                        self.push_message(message);
                    }
                }
            }
        }

        fn push_message(&mut self, message: Message) {
            match message.role {
                Role::Assistant => self.last_assistant_index = Some(self.messages.len()),
                Role::Tool => {}
                _ => self.last_assistant_index = None,
            }
            self.messages.push(message);
        }

        fn flush_tool_calls(&mut self) {
            if self.pending_tool_calls.is_empty() {
                return;
            }
            let mut message = Message::new(
                Role::Assistant,
                MessageContent::Parts(std::mem::take(&mut self.pending_tool_calls)),
            );
            self.attach_pending_to(&mut message);
            self.last_assistant_index = Some(self.messages.len());
            self.messages.push(message);
        }

        fn attach_pending_to(&mut self, message: &mut Message) {
            if let Some(reasoning) = self.pending_reasoning.take() {
                append_reasoning(message, &reasoning);
            }
        }

        fn attach_pending_to_previous(&mut self) {
            let Some(reasoning) = self.pending_reasoning.take() else {
                return;
            };
            if let Some(message) = self
                .last_assistant_index
                .and_then(|index| self.messages.get_mut(index))
                .filter(|message| message.role == Role::Assistant)
            {
                append_reasoning(message, &reasoning);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Anthropic 桥接的读法
// ---------------------------------------------------------------------------

mod anthropic_reading {
    use super::*;

    pub(super) fn decode_input(
        body: &Value,
        tool_context: &CodexToolContext,
        request: &mut Request,
    ) -> Result<(), ProxyError> {
        // instructions 与历史 system / developer 条目 → system（Anthropic 消息只有
        // user / assistant 两种角色）
        if let Some(instructions) = body.get("instructions").and_then(Value::as_str) {
            if is_meaningful_text(instructions) {
                request.system.push(instructions.trim().to_string());
            }
        }
        let items = body.get("input").and_then(Value::as_array);
        for item in items.into_iter().flatten() {
            if matches!(
                item.get("role").and_then(Value::as_str),
                Some("system" | "developer")
            ) {
                request.system.extend(responses_system_text(item));
            }
        }

        let mut builder = Builder::default();
        match body.get("input") {
            Some(Value::Array(items)) => {
                for item in items {
                    builder.item(item, tool_context)?;
                }
            }
            Some(Value::String(text)) if is_meaningful_text(text) => {
                builder.push_part(Role::User, ContentPart::Text { text: text.clone() })
            }
            _ => {}
        }
        request.messages = builder.messages;
        Ok(())
    }

    /// 旧 Anthropic 桥接的调用 id 读法：`call_id` 不是字符串时回退到 `id`
    fn call_id(item: &Value) -> String {
        item.get("call_id")
            .and_then(Value::as_str)
            .or_else(|| item.get("id").and_then(Value::as_str))
            .unwrap_or("")
            .to_string()
    }

    fn meaningful_text(part: &Value, key: &str) -> Option<ContentPart> {
        part.get(key)
            .and_then(Value::as_str)
            .filter(|text| is_meaningful_text(text))
            .map(|text| ContentPart::Text {
                text: text.to_string(),
            })
    }

    /// Responses `input_image` → 图片（data URL → base64，http(s) → URL，其余丢弃）
    pub(super) fn image(part: &Value) -> Option<ContentPart> {
        let url = part.get("image_url").and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.get("url").and_then(|u| u.as_str()).map(str::to_string))
        })?;
        let source = if let Some(rest) = url.strip_prefix("data:") {
            let (meta, data) = rest.split_once(',')?;
            ImageSource::Base64 {
                media_type: meta.split(';').next().unwrap_or("image/png").to_string(),
                data: data.to_string(),
            }
        } else if url.starts_with("http://") || url.starts_with("https://") {
            ImageSource::Url { url }
        } else {
            return None;
        };
        Some(ContentPart::Image { source })
    }

    /// Responses `input_file` → 文档（http(s) `file_url` 或 data URL `file_data`）
    pub(super) fn document(part: &Value) -> Option<ContentPart> {
        let title = part
            .get("filename")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let source = if let Some(url) = part
            .get("file_url")
            .and_then(Value::as_str)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
        {
            DocumentSource::Url {
                url: url.to_string(),
            }
        } else {
            let rest = part
                .get("file_data")
                .and_then(Value::as_str)?
                .strip_prefix("data:")?;
            let (meta, data) = rest.split_once(',')?;
            if data.is_empty() {
                return None;
            }
            DocumentSource::Base64 {
                media_type: meta
                    .split(';')
                    .next()
                    .unwrap_or("application/pdf")
                    .to_string(),
                data: data.to_string(),
            }
        };
        Some(ContentPart::Document { source, title })
    }

    fn text_fallback(part: &Value) -> ContentPart {
        ContentPart::Text {
            text: canonical_json_string(part),
        }
    }

    /// 工具结果内容；`TOOL_RESULT_ERROR_MARKER` 文本块表示 `is_error`
    fn tool_result(item: &Value) -> (ToolResultContent, bool) {
        match item.get("output") {
            Some(Value::String(text)) => (ToolResultContent::Text(text.clone()), false),
            Some(Value::Array(parts)) => {
                let mut content = Vec::new();
                let mut is_error = false;
                for part in parts {
                    match part.get("type").and_then(Value::as_str) {
                        Some("input_text" | "output_text") => {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                if text == TOOL_RESULT_ERROR_MARKER {
                                    is_error = true;
                                } else {
                                    content.push(ContentPart::Text {
                                        text: text.to_string(),
                                    });
                                }
                            }
                        }
                        Some("input_image") => {
                            content.push(image(part).unwrap_or_else(|| text_fallback(part)))
                        }
                        Some("input_file") => {
                            content.push(document(part).unwrap_or_else(|| text_fallback(part)))
                        }
                        _ => content.push(text_fallback(part)),
                    }
                }
                (ToolResultContent::Parts(content), is_error)
            }
            Some(value) => (ToolResultContent::Text(canonical_json_string(value)), false),
            None => (ToolResultContent::Text(canonical_json_string(item)), false),
        }
    }

    fn is_thinking(part: &ContentPart) -> bool {
        match part {
            ContentPart::Reasoning { .. } | ContentPart::RedactedReasoning { .. } => true,
            ContentPart::Opaque { block } => matches!(
                block.get("type").and_then(Value::as_str),
                Some("thinking" | "redacted_thinking")
            ),
            _ => false,
        }
    }

    /// 扁平 `input` → Anthropic 形态的轮次（同角色相邻内容并入一条消息）
    #[derive(Default)]
    struct Builder {
        messages: Vec<Message>,
    }

    impl Builder {
        fn item(
            &mut self,
            item: &Value,
            tool_context: &CodexToolContext,
        ) -> Result<(), ProxyError> {
            let item_type = item.get("type").and_then(Value::as_str);
            if matches!(
                item_type,
                Some("function_call" | "custom_tool_call" | "tool_search_call")
            ) && item.get("status").and_then(Value::as_str) == Some("incomplete")
            {
                log::warn!(
                    "[Codex/Anthropic] Dropping incomplete historical tool call: type={}, call_id={}",
                    item_type.unwrap_or("unknown"),
                    call_id(item)
                );
                return Ok(());
            }

            match item_type {
                Some("function_call") => {
                    let name = str_of(item, "name");
                    let upstream_name = tool_context.chat_name_for_response_function(
                        name,
                        item.get("namespace").and_then(Value::as_str),
                    );
                    let args = str_of(item, "arguments");
                    let input: Value = if args.trim().is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(args).map_err(|error| {
                            ProxyError::InvalidRequest(format!(
                                "Invalid function_call arguments for '{name}': {error}"
                            ))
                        })?
                    };
                    if !input.is_object() {
                        return Err(ProxyError::InvalidRequest(format!(
                            "Function call arguments for '{name}' must be a JSON object"
                        )));
                    }
                    self.push_part(
                        Role::Assistant,
                        ContentPart::ToolUse {
                            id: call_id(item),
                            name: upstream_name,
                            input: sanitize_anthropic_tool_use_input(name, input),
                            arguments: None,
                        },
                    );
                }
                Some("custom_tool_call") => self.push_part(
                    Role::Assistant,
                    ContentPart::ToolUse {
                        id: call_id(item),
                        name: str_of(item, "name").to_string(),
                        input: custom_tool_input(item),
                        arguments: None,
                    },
                ),
                Some("tool_search_call") => self.push_part(
                    Role::Assistant,
                    ContentPart::ToolUse {
                        id: call_id(item),
                        name: TOOL_SEARCH_PROXY_NAME.to_string(),
                        input: item
                            .get("arguments")
                            .cloned()
                            .filter(Value::is_object)
                            .unwrap_or_else(|| json!({})),
                        arguments: None,
                    },
                ),
                Some("function_call_output" | "custom_tool_call_output" | "tool_search_output") => {
                    let (content, is_error) = tool_result(item);
                    self.push_tool_result(ContentPart::ToolResult {
                        tool_use_id: str_of(item, "call_id").to_string(),
                        content,
                        is_error,
                    });
                }
                Some("input_text") => {
                    if let Some(part) = meaningful_text(item, "text") {
                        self.push_part(Role::User, part);
                    }
                }
                Some("input_image") => {
                    if let Some(part) = image(item) {
                        self.push_part(Role::User, part);
                    }
                }
                Some("reasoning") => {
                    // 只有经本桥接编码过的已签名 thinking 能回放；明文推理摘要丢弃
                    if let Some(block) = item
                        .get("encrypted_content")
                        .and_then(Value::as_str)
                        .and_then(decode_anthropic_thinking_block)
                    {
                        self.push_thinking(ContentPart::Opaque { block });
                    }
                }
                // message 条目或带角色的条目
                _ => {
                    let role = item.get("role").and_then(Value::as_str).unwrap_or("user");
                    if matches!(role, "system" | "developer") {
                        return Ok(());
                    }
                    let role = if role == "assistant" {
                        Role::Assistant
                    } else {
                        Role::User
                    };
                    match item.get("content") {
                        Some(Value::String(text)) if is_meaningful_text(text) => {
                            self.push_part(role, ContentPart::Text { text: text.clone() })
                        }
                        Some(Value::Array(parts)) => {
                            for part in parts {
                                let converted = match str_of(part, "type") {
                                    "input_text" | "output_text" => meaningful_text(part, "text"),
                                    "refusal" => meaningful_text(part, "refusal"),
                                    "input_image" => image(part),
                                    "input_file" => document(part),
                                    _ => None,
                                };
                                if let Some(part) = converted {
                                    self.push_part(role.clone(), part);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(())
        }

        /// 末条消息同角色则并入，否则新开一条
        fn push_part(&mut self, role: Role, part: ContentPart) {
            if let Some(last) = self.messages.last_mut() {
                if last.role == role {
                    if let MessageContent::Parts(parts) = &mut last.content {
                        parts.push(part);
                        return;
                    }
                }
            }
            self.messages
                .push(Message::new(role, MessageContent::Parts(vec![part])));
        }

        /// 用户轮次里所有 tool_result 必须排在文本 / 图片之前
        fn push_tool_result(&mut self, part: ContentPart) {
            if let Some(last) = self.messages.last_mut() {
                if last.role == Role::User {
                    if let MessageContent::Parts(parts) = &mut last.content {
                        let at = parts
                            .iter()
                            .position(|p| !matches!(p, ContentPart::ToolResult { .. }))
                            .unwrap_or(parts.len());
                        parts.insert(at, part);
                        return;
                    }
                }
            }
            self.messages
                .push(Message::new(Role::User, MessageContent::Parts(vec![part])));
        }

        /// 已签名 thinking 排在 assistant 轮次最前（其它 thinking 之后）
        fn push_thinking(&mut self, part: ContentPart) {
            if let Some(last) = self.messages.last_mut() {
                if last.role == Role::Assistant {
                    if let MessageContent::Parts(parts) = &mut last.content {
                        let at = parts.iter().take_while(|p| is_thinking(p)).count();
                        parts.insert(at, part);
                        return;
                    }
                }
            }
            self.push_part(Role::Assistant, part);
        }
    }
}

// ---------------------------------------------------------------------------
// 流式编码
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Reasoning,
    NativeReasoning,
    Tool,
}

#[derive(Debug)]
struct EncodedBlock {
    kind: BlockKind,
    output_index: u32,
    item_id: String,
    /// 该块收到的全部增量（按到达顺序拼接，不区分增量类型）
    accum: String,
    /// Anthropic 原生 thinking 块（随 thinking / 签名增量更新），用于回放
    source: Value,
    visible_summary: bool,
    call_id: String,
    name: String,
    done: bool,
}

/// 规范化事件 → Responses SSE 生命周期
/// （`response.created` → 条目 added / delta / done → `response.completed` / `failed`）
#[derive(Debug)]
struct StreamEncoder {
    started: bool,
    completed: bool,
    response_id: String,
    model: String,
    created_at: u64,
    usage: Option<Value>,
    next_output_index: u32,
    blocks: HashMap<u32, EncodedBlock>,
    output_items: Vec<(u32, Value)>,
    stop_reason: Option<StopReason>,
}

impl Default for StreamEncoder {
    fn default() -> Self {
        Self {
            started: false,
            completed: false,
            response_id: "resp_ccswitch".to_string(),
            model: String::new(),
            created_at: 0,
            usage: None,
            next_output_index: 0,
            blocks: HashMap::new(),
            output_items: Vec::new(),
            stop_reason: None,
        }
    }
}

impl StreamEncoder {
    fn base_response(&self, status: &str, output: Vec<Value>) -> Value {
        json!({
            "id": self.response_id,
            "object": "response",
            "created_at": self.created_at,
            "status": status,
            "model": self.model,
            "output": output,
            "usage": self.usage.clone().unwrap_or_else(|| usage_json(&Usage::default()))
        })
    }

    fn sorted_output(&self) -> Vec<Value> {
        let mut output = self.output_items.clone();
        output.sort_by_key(|(output_index, _)| *output_index);
        output.into_iter().map(|(_, item)| item).collect()
    }

    fn ensure_started(&mut self) -> Vec<Bytes> {
        if self.started {
            return Vec::new();
        }
        self.started = true;
        let response = self.base_response("in_progress", Vec::new());
        vec![
            sse::response_created(&response),
            sse::response_in_progress(&response),
        ]
    }
}

impl OpenAiResponsesCodec {
    fn encode_stream_bytes(&mut self, event: StreamEvent) -> Vec<Bytes> {
        // 一个响应只有一个生命周期：终止事件（completed / failed）之后什么都不再发
        if self.stream.completed {
            return Vec::new();
        }
        match event {
            StreamEvent::Metadata {
                id,
                model,
                created,
                usage,
                openai_usage,
            } => {
                let state = &mut self.stream;
                if let Some(id) = id {
                    state.response_id = response_id(Some(&id));
                }
                if let Some(model) = model.filter(|model| !model.is_empty()) {
                    state.model = model;
                }
                if let Some(created) = created {
                    state.created_at = created;
                }
                if let Some(raw) = openai_usage {
                    state.usage = Some(chat_usage_to_responses_usage(Some(&raw)));
                } else if let Some(usage) = usage {
                    state.usage = Some(usage_json(&usage));
                }
                Vec::new()
            }
            StreamEvent::MessageStart { .. } => self.stream.ensure_started(),
            StreamEvent::BlockStart { index, block } => self.start_block(index, block),
            StreamEvent::BlockDelta { index, delta } => self.block_delta(index, delta),
            StreamEvent::BlockStop { index } => self.close_block(index, None),
            StreamEvent::ToolUseStop {
                index,
                arguments,
                reasoning,
                truncated,
            } => self.close_block(index, Some((arguments, reasoning, truncated))),
            StreamEvent::MessageDelta { stop_reason, .. } => {
                self.stream.stop_reason = stop_reason;
                Vec::new()
            }
            StreamEvent::MessageStop => {
                let mut events = self.stream.ensure_started();
                let (status, incomplete_reason) = self
                    .stream
                    .stop_reason
                    .map(StopReason::to_responses_status)
                    .unwrap_or(("completed", None));
                let mut response = self
                    .stream
                    .base_response(status, self.stream.sorted_output());
                if let Some(reason) = incomplete_reason {
                    response["incomplete_details"] = json!({ "reason": reason });
                }
                events.push(sse::response_completed(&response));
                self.stream.completed = true;
                events
            }
            StreamEvent::Error { kind, message } => {
                self.stream.completed = true;
                let mut error = json!({ "message": message });
                if !kind.is_empty() {
                    error["type"] = json!(kind);
                }
                let mut response = self
                    .stream
                    .base_response("failed", self.stream.sorted_output());
                response["error"] = error;
                vec![sse::response_failed(&response)]
            }
        }
    }

    fn start_block(&mut self, index: u32, block: BlockStart) -> Vec<Bytes> {
        let output_index = self.stream.next_output_index;
        self.stream.next_output_index += 1;
        let response_id = self.stream.response_id.clone();
        let mut events = Vec::new();
        let mut state = EncodedBlock {
            kind: BlockKind::Text,
            output_index,
            item_id: String::new(),
            accum: String::new(),
            source: Value::Null,
            visible_summary: true,
            call_id: String::new(),
            name: String::new(),
            done: false,
        };
        match block {
            BlockStart::Text { initial } => {
                state.item_id = self.message_item_id(&response_id, output_index);
                state.accum = initial;
                events.push(sse::message_item_added(output_index, &state.item_id));
                events.push(sse::message_content_part_added(
                    output_index,
                    &state.item_id,
                ));
            }
            BlockStart::Reasoning => {
                state.kind = BlockKind::Reasoning;
                state.item_id = self.reasoning_item_id(&response_id, output_index);
                events.push(sse::reasoning_item_added(output_index, &state.item_id));
                events.push(sse::reasoning_summary_part_added(
                    output_index,
                    &state.item_id,
                ));
            }
            BlockStart::NativeReasoning { block } => {
                state.kind = BlockKind::NativeReasoning;
                state.item_id = self.reasoning_item_id(&response_id, output_index);
                // redacted_thinking 没有可见摘要
                state.visible_summary =
                    block.get("type").and_then(Value::as_str) == Some("thinking");
                state.accum = str_of(&block, "thinking").to_string();
                state.source = block;
                events.push(sse::reasoning_item_added(output_index, &state.item_id));
                if state.visible_summary {
                    events.push(sse::reasoning_summary_part_added(
                        output_index,
                        &state.item_id,
                    ));
                }
            }
            BlockStart::ToolUse {
                id,
                name,
                reasoning,
            } => {
                state.kind = BlockKind::Tool;
                state.item_id =
                    response_tool_call_item_id_from_chat_name(&id, &name, &self.tool_context);
                let item = response_tool_call_item_from_chat_name(
                    &state.item_id,
                    "in_progress",
                    &id,
                    &name,
                    "",
                    reasoning.as_deref(),
                    &self.tool_context,
                );
                events.push(sse::output_item_added(output_index, &item));
                state.call_id = id;
                state.name = name;
            }
        }
        self.stream.blocks.insert(index, state);
        events
    }

    fn block_delta(&mut self, index: u32, delta: BlockDelta) -> Vec<Bytes> {
        let Some(block) = self.stream.blocks.get_mut(&index) else {
            return Vec::new();
        };
        let (output_index, item_id) = (block.output_index, block.item_id.as_str());
        match delta {
            BlockDelta::Text(text) => {
                block.accum.push_str(&text);
                vec![sse::output_text_delta(output_index, item_id, &text)]
            }
            BlockDelta::ToolInputJson(partial) => {
                block.accum.push_str(&partial);
                // custom 工具的输入在结束时一次性给出
                if self.tool_context.is_custom_tool_chat_name(&block.name) {
                    return Vec::new();
                }
                vec![sse::function_call_arguments_delta(
                    output_index,
                    item_id,
                    &partial,
                )]
            }
            BlockDelta::Reasoning(text) => {
                block.accum.push_str(&text);
                block.source["thinking"] = json!(block.accum);
                vec![sse::reasoning_summary_text_delta(
                    output_index,
                    item_id,
                    &text,
                )]
            }
            BlockDelta::Signature(signature) => {
                block.source["signature"] = json!(signature);
                Vec::new()
            }
            BlockDelta::ToolIdentity { id, name } => {
                block.call_id = id;
                block.name = name;
                Vec::new()
            }
        }
    }

    fn close_block(
        &mut self,
        index: u32,
        tool_end: Option<(String, Option<String>, bool)>,
    ) -> Vec<Bytes> {
        let Some(block) = self.stream.blocks.get_mut(&index) else {
            return Vec::new();
        };
        if block.done {
            return Vec::new();
        }
        block.done = true;
        let output_index = block.output_index;
        let item_id = block.item_id.clone();
        let text = block.accum.clone();

        let (events, item) = match block.kind {
            BlockKind::Text => sse::message_close(output_index, &item_id, &text),
            BlockKind::Reasoning => sse::reasoning_close(output_index, &item_id, &text),
            BlockKind::NativeReasoning => {
                let mut source = block.source.clone();
                if source.get("type").and_then(Value::as_str) == Some("thinking") {
                    source["thinking"] = json!(text);
                }
                let Some(item) = responses_reasoning_item_from_anthropic_block(&item_id, &source)
                else {
                    return Vec::new();
                };
                let events = sse::reasoning_close_with_item(
                    output_index,
                    &item_id,
                    &text,
                    &item,
                    block.visible_summary,
                );
                (events, item)
            }
            BlockKind::Tool => {
                let (arguments, reasoning, truncated) = tool_end.unwrap_or_else(|| {
                    (
                        crate::proxy::json_canonical::canonicalize_tool_arguments_str(&text),
                        None,
                        false,
                    )
                });
                let (call_id, name) = (block.call_id.clone(), block.name.clone());
                let item = response_tool_call_item_from_chat_name(
                    &item_id,
                    if truncated { "incomplete" } else { "completed" },
                    &call_id,
                    &name,
                    &arguments,
                    reasoning.as_deref(),
                    &self.tool_context,
                );
                let mut events = Vec::new();
                if !truncated {
                    if self.tool_context.is_custom_tool_chat_name(&name) {
                        let input = custom_tool_input_from_chat_arguments(&arguments);
                        // 流式期间压住了 custom 工具的增量：结束时把完整输入作为一次
                        // delta 发出，再发 done（与官方事件顺序一致）
                        if !input.is_empty() {
                            events.push(sse::custom_tool_call_input_delta(
                                output_index,
                                &item_id,
                                &input,
                            ));
                        }
                        events.push(sse::custom_tool_call_input_done(
                            output_index,
                            &item_id,
                            &input,
                        ));
                    } else {
                        events.push(sse::function_call_arguments_done(
                            output_index,
                            &item_id,
                            &arguments,
                        ));
                    }
                }
                events.push(sse::output_item_done(output_index, &item));
                (events, item)
            }
        };
        self.stream.output_items.push((output_index, item));
        events
    }
}
