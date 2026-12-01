//! OpenAI Chat Completions codec：请求编码、响应解码、流解码（OpenAI 兼容上游一侧
//! 需要的三个方向）。
//!
//! Claude → Chat 与 Codex → Chat 两条桥接共用这一个 codec。两边仍不同的地方不是
//! 另一条代码路径，而是 [`ChatOptions`] 里的类型化开关（见 [`ChatOptions::claude`] /
//! [`ChatOptions::codex`]）：
//! - `reasoning_content`：给带 `tool_calls` 的 assistant 消息回放 `reasoning_content`
//!   （Moonshot/Kimi/DeepSeek/MiMo 等 thinking 上游要求，缺失时补占位）
//! - `reasoning_config`：供应商声明的 reasoning 能力（只有 Codex 供应商配置里有）
//! - `clean_tool_schema`：清理工具 JSON Schema（Claude Code 的 schema 带 Chat 上游
//!   不接受的关键字；Codex 的工具定义已经是 Chat 形态，原样透传）
//! - `system`：多条 system 消息的合并规则（[`SystemMerge`]）
//! - `stream`：`<think>` 拆分、空增量、工具调用的开始顺序与缺 id / 名字时的兜底、
//!   截断的流如何收尾、SSE 分帧（[`ChatStreamRules`]）
//! - `errors`：响应缺 `choices` / `message` 时的错误文本
//!
//! 横切处理：`prompt_cache_key` 与 Claude 一侧的 `stream_options.include_usage`
//! 由 `claude.rs` 注入，Codex 一侧在 [`super::responses_request_to_chat`] 注入。

use super::codex_tools::EXTRA_CHAT_PASSTHROUGH_FIELDS;
use super::{
    BlockDelta, BlockStart, ContentPart, ImageSource, Message, MessageContent, ProtocolCodec,
    Request, Response, Role, StopReason, StreamEvent, ToolChoice, ToolResultContent, Usage,
};
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::{
    canonical_json_string, canonicalize_tool_arguments, canonicalize_tool_arguments_str,
};
use crate::proxy::providers::codex_chat_common::{
    extract_reasoning_field_text, split_leading_think_block, strip_leading_think_open_tag,
};
use crate::proxy::providers::transform::{
    clean_schema, is_openai_o_series, supports_reasoning_effort,
};
use crate::proxy::sse::SseEvent;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// 上游工具调用缺 id / 名字时的兜底
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ToolCallFallback {
    /// 缺 id 时用 `{id_prefix}{Chat 索引}`
    pub id_prefix: &'static str,
    /// 缺名字时用这个名字；`None` 表示丢弃该调用
    pub nameless_name: Option<&'static str>,
}

/// 流式工具调用何时开始
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ToolStartOrder {
    /// 凑齐 id 与名字就开始；先到的参数作为一个增量补发，本次增量单独再发
    #[default]
    WhenReady,
    /// 按 Chat 索引顺序依次开始（前一个没凑齐时后面的等待），已缓存的参数合成一个
    /// 增量；结束时才补齐的调用不发参数增量
    ChatIndex,
}

/// 流解码的规则
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ChatStreamRules {
    /// 把正文开头的 `<think>…</think>` 拆成推理（非流式响应也适用）
    pub split_inline_think: bool,
    /// 上游的空推理 / 空参数增量也转发
    pub forward_empty_deltas: bool,
    pub tool_start: ToolStartOrder,
    /// 上游缺 id / 名字时的兜底（非流式响应也适用）
    pub tool_fallback: ToolCallFallback,
    /// 没有 `finish_reason` 就结束的流：已有输出时按 `length` 收尾，没有输出时发
    /// `stream_truncated` 错误；为 `false` 时什么都不补（客户端看到不完整的流）
    pub finish_truncated: bool,
    /// 一个 SSE 块里的每行 `data:` 各算一个事件
    pub data_lines_are_events: bool,
}

/// 两条桥接对 Chat 协议的不同处理，见模块注释
#[derive(Debug, Clone)]
pub(crate) struct ChatOptions {
    pub reasoning_content: bool,
    pub reasoning_config: Option<CodexChatReasoningConfig>,
    pub clean_tool_schema: bool,
    pub system: SystemMerge,
    pub stream: ChatStreamRules,
    /// 缺 `choices` / `choices` 为空 / 缺 `message`
    pub errors: [&'static str; 3],
}

impl ChatOptions {
    /// Claude（Anthropic Messages）客户端
    pub(crate) fn claude(preserve_reasoning_content: bool) -> Self {
        Self {
            reasoning_content: preserve_reasoning_content,
            reasoning_config: None,
            clean_tool_schema: true,
            system: SystemMerge {
                joiner: "\n",
                merge_arrays: true,
                lone_as_is: true,
                drop_blank: false,
            },
            stream: ChatStreamRules {
                split_inline_think: false,
                forward_empty_deltas: true,
                tool_start: ToolStartOrder::WhenReady,
                tool_fallback: ToolCallFallback {
                    id_prefix: "tool_call_",
                    nameless_name: Some("unknown_tool"),
                },
                finish_truncated: false,
                data_lines_are_events: true,
            },
            errors: [
                "No choices in response",
                "Empty choices array",
                "No message in choice",
            ],
        }
    }

    /// Codex（OpenAI Responses）客户端
    pub(crate) fn codex(reasoning_config: Option<CodexChatReasoningConfig>) -> Self {
        Self {
            reasoning_content: true,
            reasoning_config,
            clean_tool_schema: false,
            system: SystemMerge {
                joiner: "\n\n",
                merge_arrays: false,
                lone_as_is: false,
                drop_blank: true,
            },
            stream: ChatStreamRules {
                split_inline_think: true,
                forward_empty_deltas: false,
                tool_start: ToolStartOrder::ChatIndex,
                tool_fallback: ToolCallFallback {
                    id_prefix: "call_",
                    nameless_name: None,
                },
                finish_truncated: true,
                data_lines_are_events: false,
            },
            errors: [
                "No choices in chat response",
                "Empty choices in chat response",
                "No message in chat choice",
            ],
        }
    }
}

impl Default for ChatOptions {
    fn default() -> Self {
        Self::claude(false)
    }
}

#[derive(Debug)]
pub(crate) struct OpenAiChatCodec {
    options: ChatOptions,
    stream: StreamDecoder,
}

impl Default for OpenAiChatCodec {
    fn default() -> Self {
        Self::new(ChatOptions::default())
    }
}

impl OpenAiChatCodec {
    pub(crate) fn new(options: ChatOptions) -> Self {
        Self {
            stream: StreamDecoder::new(options.stream),
            options,
        }
    }
}

impl ProtocolCodec for OpenAiChatCodec {
    const NAME: &'static str = "OpenAI Chat";

    fn encode_request(&self, request: Request) -> Result<Value, ProxyError> {
        let options = &self.options;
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
            encode_message(message, options.reasoning_content, &mut messages);
        }
        if options.reasoning_content {
            // 必须在推理全部归属之后再补占位，过早注入会污染真实思考
            backfill_tool_call_reasoning_placeholders(&mut messages);
        }
        result["messages"] = json!(merge_system_messages(messages, options.system));

        // o-series 模型需要 max_completion_tokens
        let model = request.model.as_ref().and_then(Value::as_str).unwrap_or("");
        if let Some(v) = request.max_tokens {
            let key = if is_openai_o_series(model) {
                "max_completion_tokens"
            } else {
                "max_tokens"
            };
            result[key] = v;
        }
        for key in ["max_tokens", "max_completion_tokens"] {
            if let Some(value) = request.openai_passthrough.get(key) {
                result[key] = value.clone();
            }
        }
        for (key, value) in [
            ("temperature", request.temperature),
            ("top_p", request.top_p),
            ("stop", request.stop_sequences),
            ("stream", request.stream),
        ] {
            if let Some(value) = value {
                result[key] = value;
            }
        }

        if let Some(effort) = request.reasoning_effort {
            if supports_reasoning_effort(model) {
                result["reasoning_effort"] = json!(effort.as_openai());
            }
        }
        let reasoning_body = match &request.reasoning {
            Some(reasoning) => json!({ "reasoning": reasoning }),
            None => json!({}),
        };
        apply_reasoning_options(
            &mut result,
            &reasoning_body,
            model,
            options.reasoning_config.as_ref(),
        );

        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .into_iter()
                .map(|tool| {
                    let function = tool.openai_function.unwrap_or_else(|| {
                        let schema = if options.clean_tool_schema {
                            clean_schema(tool.input_schema)
                        } else {
                            tool.input_schema
                        };
                        let mut function = json!({
                            "name": tool.name,
                            "description": tool.description.unwrap_or(Value::Null),
                            "parameters": schema
                        });
                        if let Some(strict) = tool.strict {
                            function["strict"] = strict;
                        }
                        function
                    });
                    json!({"type": "function", "function": function})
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

        for key in EXTRA_CHAT_PASSTHROUGH_FIELDS {
            let value = if *key == "parallel_tool_calls" {
                request.parallel_tool_calls.clone()
            } else {
                request.openai_passthrough.get(*key).cloned()
            };
            if let Some(value) = value {
                result[*key] = value;
            }
        }

        // Chat 只允许在给了非空 tools 时出现 tool_choice / parallel_tool_calls
        // （OpenAI、vLLM、企业网关都会拒绝）
        let has_tools = result
            .get("tools")
            .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()));
        if !has_tools {
            if let Some(obj) = result.as_object_mut() {
                obj.remove("tool_choice");
                obj.remove("parallel_tool_calls");
            }
        }
        Ok(result)
    }

    fn decode_response(&self, body: Value) -> Result<Response, ProxyError> {
        let [no_choices, empty_choices, no_message] = self.options.errors;
        let error = |text: &str| ProxyError::TransformError(text.to_string());
        let choice = body
            .get("choices")
            .and_then(Value::as_array)
            .ok_or_else(|| error(no_choices))?
            .first()
            .ok_or_else(|| error(empty_choices))?;
        let message = choice.get("message").ok_or_else(|| error(no_message))?;
        let split_think = self.options.stream.split_inline_think;

        let mut content = Vec::new();
        // 推理：reasoning_content / reasoning / reasoning_details，或正文开头的 <think>
        let think = message
            .get("content")
            .and_then(Value::as_str)
            .filter(|_| split_think)
            .and_then(split_leading_think_block);
        if let Some(text) = extract_reasoning_field_text(message)
            .or_else(|| think.as_ref().map(|(reasoning, _)| reasoning.clone()))
            .filter(|text| !text.is_empty())
        {
            content.push(ContentPart::Reasoning {
                text,
                signature: None,
            });
        }

        let non_empty = |text: Option<&str>| text.filter(|t| !t.is_empty()).map(str::to_string);
        match message.get("content") {
            Some(Value::String(text)) => {
                let text = think.map(|(_, answer)| answer).unwrap_or(text.clone());
                if !text.is_empty() {
                    content.push(ContentPart::Text { text });
                }
            }
            Some(Value::Array(parts)) => {
                for part in parts {
                    let (key, refusal) = match part.get("type").and_then(Value::as_str) {
                        Some("text" | "output_text") => ("text", false),
                        Some("refusal") => ("refusal", true),
                        _ => continue,
                    };
                    if let Some(text) = non_empty(part.get(key).and_then(Value::as_str)) {
                        content.push(if refusal {
                            ContentPart::Refusal { text }
                        } else {
                            ContentPart::Text { text }
                        });
                    }
                }
            }
            _ => {}
        }
        // 有些 provider 把 refusal 放在 message 级别
        if let Some(text) = non_empty(message.get("refusal").and_then(Value::as_str)) {
            content.push(ContentPart::Refusal { text });
        }

        // 没有 tool_calls 时兼容旧格式（function_call）
        let (calls, legacy): (Vec<(&Value, &Value)>, bool) = match message
            .get("tool_calls")
            .and_then(Value::as_array)
            .filter(|calls| !calls.is_empty())
        {
            Some(calls) => (
                calls
                    .iter()
                    .map(|call| (call, call.get("function").unwrap_or(&Value::Null)))
                    .collect(),
                false,
            ),
            None => (
                message
                    .get("function_call")
                    .map(|call| vec![(call, call)])
                    .unwrap_or_default(),
                true,
            ),
        };
        let fallback = self.options.stream.tool_fallback;
        let mut has_tool_use = false;
        for (index, (call, function)) in calls.into_iter().enumerate() {
            let name = function.get("name").and_then(Value::as_str).unwrap_or("");
            let name = match (name, fallback.nameless_name) {
                // 既没有名字也没有参数的旧格式 function_call 不算工具调用
                ("", Some(_)) if legacy && function.get("arguments").is_none() => continue,
                ("", Some(fallback)) => fallback,
                ("", None) => {
                    log::warn!("[Chat] Skipping tool call with missing name");
                    continue;
                }
                (name, _) => name,
            };
            let id = call
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}{index}", fallback.id_prefix));
            let arguments = canonicalize_tool_arguments(function.get("arguments"));
            content.push(ContentPart::ToolUse {
                id,
                name: name.to_string(),
                input: match function.get("arguments") {
                    Some(Value::String(_)) => serde_json::from_str(&arguments).unwrap_or(json!({})),
                    Some(v @ (Value::Object(_) | Value::Array(_))) => v.clone(),
                    _ => json!({}),
                },
                arguments: Some(arguments),
            });
            has_tool_use = true;
        }

        Ok(Response {
            id: body.get("id").and_then(Value::as_str).map(str::to_string),
            model: body
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            created: body.get("created").and_then(Value::as_u64),
            content,
            stop_reason: choice
                .get("finish_reason")
                .and_then(Value::as_str)
                .map(StopReason::from_openai_finish)
                .or(has_tool_use.then_some(StopReason::ToolUse)),
            usage: decode_response_usage(body.get("usage").unwrap_or(&json!({}))),
            openai_usage: body.get("usage").cloned(),
        })
    }

    fn decode_stream(&mut self, event: SseEvent) -> Result<Vec<StreamEvent>, ProxyError> {
        Ok(self.stream.on_event(event))
    }

    fn finish_stream(&mut self) -> Result<Vec<StreamEvent>, ProxyError> {
        Ok(self.stream.finish())
    }

    fn stream_failed(&self) -> bool {
        self.stream.failed
    }

    fn sse_data_lines_are_events(&self) -> bool {
        self.options.stream.data_lines_are_events
    }
}

/// 编码一条消息，可能产生多条 Chat 消息：工具结果各成一条 `tool` 消息，
/// 排在该消息其余内容之前。
fn encode_message(message: &Message, reasoning_content: bool, out: &mut Vec<Value>) {
    let role = message.role.as_str();
    let mut msg = json!({"role": role});
    let parts = match &message.content {
        MessageContent::Missing => None,
        MessageContent::Text(text) => Some(json!(text)),
        MessageContent::Opaque(value) => Some(value.clone()),
        MessageContent::Parts(parts) => {
            let mut content_parts = Vec::new();
            let mut tool_calls = Vec::new();
            // 只在兼容 thinking tool-call 路径时生成 reasoning_content；
            // 通用 OpenAI-compatible 路径不发送该非标准字段。
            let mut reasoning_parts: Vec<&str> = Vec::new();
            for part in parts {
                match part {
                    ContentPart::Text { text } | ContentPart::Refusal { text } => {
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
                    ContentPart::File { file } => {
                        content_parts.push(json!({"type": "file", "file": file}));
                    }
                    ContentPart::Audio { input_audio } => {
                        content_parts
                            .push(json!({"type": "input_audio", "input_audio": input_audio}));
                    }
                    ContentPart::ToolUse {
                        id,
                        name,
                        input,
                        arguments,
                    } => tool_calls.push(json!({
                        "id": id,
                        "type": "function",
                        "function": {
                            "name": name,
                            "arguments": arguments
                                .clone()
                                .unwrap_or_else(|| canonical_json_string(input))
                        }
                    })),
                    ContentPart::ToolResult {
                        tool_use_id,
                        content,
                        ..
                    } => out.push(json!({
                        "role": "tool",
                        "tool_call_id": tool_use_id,
                        "content": tool_result_text(content)
                    })),
                    ContentPart::Reasoning { text, .. } if !text.is_empty() => {
                        reasoning_parts.push(text)
                    }
                    // Claude Code 把历史 thinking 加密成 redacted_thinking。MiMo/DeepSeek 要求
                    // assistant tool-call 消息带非空 reasoning_content，真实内容不可得时用占位符。
                    ContentPart::RedactedReasoning { .. } => {
                        reasoning_parts.push("[redacted thinking]")
                    }
                    // Chat 没有对应字段（服务端工具块、文档等）
                    _ => {}
                }
            }
            if content_parts.is_empty() && tool_calls.is_empty() {
                return;
            }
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
                if reasoning_content
                    && message.role == Role::Assistant
                    && !reasoning_parts.is_empty()
                {
                    msg["reasoning_content"] = json!(reasoning_parts.join("\n"));
                }
            }
            None
        }
    };
    if let Some(content) = parts {
        msg["content"] = content;
    } else if msg.get("content").is_none() {
        msg["content"] = Value::Null;
    }
    if let Some(reasoning) = &message.reasoning {
        msg["reasoning_content"] = json!(reasoning);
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

/// system 消息的合并规则（MiniMax 只接受首条 system，返回
/// `invalid message role: system (2013)`；合并对其它兼容层无损）
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SystemMerge {
    /// 多段文本之间的分隔符
    pub joiner: &'static str,
    /// 内容块数组形式的 system 也压成文本合并；为 `false` 时它们（可能带图片）原地保留
    pub merge_arrays: bool,
    /// 只有一条 system 时原样前移，不做合并
    pub lone_as_is: bool,
    /// 只含空白的文本也算空（丢弃）
    pub drop_blank: bool,
}

/// 把 system 消息合并成一条放在最前（规则见 [`SystemMerge`]）。`merge_arrays`
/// 时内容既不是文本也不是数组的 system 消息被丢弃，否则原地保留。
pub(crate) fn merge_system_messages(messages: Vec<Value>, rule: SystemMerge) -> Vec<Value> {
    let is_system = |m: &Value| m.get("role").and_then(Value::as_str) == Some("system");
    let mut out: Vec<Value> = Vec::with_capacity(messages.len());
    if rule.lone_as_is && messages.iter().filter(|m| is_system(m)).count() == 1 {
        let (system, rest): (Vec<Value>, Vec<Value>) = messages.into_iter().partition(is_system);
        out.extend(system);
        out.extend(rest);
        return out;
    }
    let mut text: Vec<String> = Vec::new();
    for message in messages {
        let content = match message.get("content") {
            Some(Value::String(text)) if is_system(&message) => Some(text.clone()),
            Some(Value::Array(parts)) if is_system(&message) && rule.merge_arrays => Some(
                parts
                    .iter()
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ if is_system(&message) && rule.merge_arrays => continue,
            _ => {
                out.push(message);
                continue;
            }
        };
        text.extend(content.filter(|t| {
            !if rule.drop_blank {
                t.trim()
            } else {
                t.as_str()
            }
            .is_empty()
        }));
    }
    if !text.is_empty() {
        out.insert(
            0,
            json!({"role": "system", "content": text.join(rule.joiner)}),
        );
    }
    out
}

/// kimi/Moonshot、DeepSeek 等 thinking 模型要求每条带 `tool_calls` 的 assistant
/// 消息都携带非空 `reasoning_content`。真实推理不可得（历史恢复 miss、上游某轮没有
/// 产出思考）时补一个占位，避免上游返回
/// `reasoning_content is missing in assistant tool call message`。
pub(crate) fn backfill_tool_call_reasoning_placeholders(messages: &mut [Value]) {
    for message in messages.iter_mut() {
        let is_assistant_tool_call = message.get("role").and_then(Value::as_str)
            == Some("assistant")
            && message
                .get("tool_calls")
                .and_then(Value::as_array)
                .is_some_and(|calls| !calls.is_empty());
        let has_reasoning = message
            .get("reasoning_content")
            .and_then(Value::as_str)
            .is_some_and(|text| !text.trim().is_empty());
        if is_assistant_tool_call && !has_reasoning {
            message["reasoning_content"] = json!("tool call");
        }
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
        .or_else(|| u64_at("/prompt_tokens_details/cache_write_tokens"))
        .or_else(|| u64_at("/input_tokens_details/cache_write_tokens"))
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
        ..Usage::default()
    }
}

/// 流式 usage：宽松解析（`null` / 非数字按 0，超出 u32 截到上限），直传的
/// Anthropic 风格字段优先（即使为 0），否则取嵌套 details
fn decode_stream_usage(usage: &Value) -> Option<Usage> {
    let number = |pointer: &str| {
        usage.pointer(pointer).map(|n| {
            u64::from(
                n.as_u64()
                    .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX)),
            )
        })
    };
    let details = |key: &str| {
        usage
            .get("prompt_tokens_details")
            .filter(|d| d.is_object())
            .map(|_| number(&format!("/prompt_tokens_details/{key}")).unwrap_or(0))
    };
    usage.is_object().then(|| {
        let cache_read = number("/cache_read_input_tokens")
            .or_else(|| details("cached_tokens"))
            .unwrap_or(0);
        let cache_creation = number("/cache_creation_input_tokens")
            .or_else(|| details("cache_write_tokens"))
            .unwrap_or(0);
        Usage {
            input_tokens: number("/prompt_tokens")
                .unwrap_or(0)
                .saturating_sub(cache_read)
                .saturating_sub(cache_creation),
            output_tokens: number("/completion_tokens").unwrap_or(0),
            cache_read_input_tokens: cache_read,
            cache_creation_input_tokens: cache_creation,
            ..Usage::default()
        }
    })
}

// ---------------------------------------------------------------------------
// reasoning 参数
// ---------------------------------------------------------------------------

/// 按供应商声明的 reasoning 能力，把 Responses 的 `reasoning` 请求对象改写成
/// Chat 上游认识的参数（`thinking` / `enable_thinking` / `reasoning_effort` …）
pub(crate) fn apply_reasoning_options(
    result: &mut Value,
    body: &Value,
    model: &str,
    config: Option<&CodexChatReasoningConfig>,
) {
    let Some(config) = config else {
        if supports_reasoning_effort(model) {
            if let Some(effort) = body.pointer("/reasoning/effort") {
                result["reasoning_effort"] = effort.clone();
            }
        }
        return;
    };

    let supports_effort = config.supports_effort.unwrap_or(false);
    let supports_thinking = config.supports_thinking.unwrap_or(false) || supports_effort;
    let Some(reasoning_enabled) = reasoning_requested(body) else {
        return;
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
            "enable_thinking" => {
                result["enable_thinking"] = json!(reasoning_enabled);
            }
            "reasoning_split" => {
                result["reasoning_split"] = json!(reasoning_enabled);
            }
            _ => {}
        }
    }

    // effort_param 在 early return 之前算出：reasoning.effort 形态的「显式关闭」分支要用到。
    let effort_param = config
        .effort_param
        .as_deref()
        .unwrap_or("reasoning_effort")
        .trim()
        .to_ascii_lowercase();

    if !reasoning_enabled {
        // OpenRouter 原生 reasoning.effort 支持显式 "none"（语义：彻底关闭推理）。
        // 上游显式发 effort=none/off/disabled（或 reasoning=null）时 reasoning_enabled 为 false，
        // 直接 return 会丢失关闭意图——OpenRouter 部分模型默认开思考，不带字段无法关闭，
        // 造成行为与成本偏差；故对该形态忠实转发 {"reasoning":{"effort":"none"}}。
        // 顶层 reasoning_effort 平台的枚举不含 none，仍走上方 thinking 关闭路径、不发 effort。
        // 注意：完全不带 reasoning 字段时 reasoning_requested 返回 None 已提前 return，
        // 不会走到这里，故只有上游「显式」表达关闭才透传 none。
        if effort_param == "reasoning.effort" {
            result["reasoning"] = json!({ "effort": "none" });
        }
        return;
    }

    if !supports_effort {
        return;
    }

    let Some(effort) = body.pointer("/reasoning/effort").and_then(|v| v.as_str()) else {
        return;
    };
    let Some(mapped) = map_reasoning_effort(effort, config.effort_value_mode.as_deref()) else {
        return;
    };

    match effort_param.as_str() {
        // OpenAI 风格顶层字段（DeepSeek 官方、OpenAI o-series 等）。
        "reasoning_effort" => {
            result["reasoning_effort"] = json!(mapped);
        }
        // OpenRouter 原生归一化对象：reasoning.effort 会被 OpenRouter 翻译成各底层模型
        // （OpenAI/Grok/Gemini/Anthropic）的正确推理参数，覆盖面比顶层 OpenAI 别名更全。
        // 本转换从空对象构造、不残留原始 reasoning 对象，故不会出现 reasoning 与
        // reasoning_effort 并存触发 400 的情况（参见 openclaw#24119）。
        "reasoning.effort" => {
            result["reasoning"] = json!({ "effort": mapped });
        }
        _ => {}
    }
}

pub(crate) fn reasoning_requested(body: &Value) -> Option<bool> {
    if let Some(effort) = body.pointer("/reasoning/effort").and_then(|v| v.as_str()) {
        return Some(!matches!(
            effort.trim().to_ascii_lowercase().as_str(),
            "none" | "off" | "disabled"
        ));
    }

    body.get("reasoning").map(|value| !value.is_null())
}

/// effort 取值表：`(模式, [(输入, 输出)…], 其它输入的输出)`；`none` / `off` /
/// `disabled` 总是不发
type EffortValueMode = (
    &'static str,
    &'static [(&'static str, &'static str)],
    Option<&'static str>,
);

const EFFORT_VALUE_MODES: &[EffortValueMode] = &[
    (
        "deepseek",
        &[("max", "max"), ("xhigh", "max")],
        Some("high"),
    ),
    (
        "low_high",
        &[("minimal", "low"), ("low", "low")],
        Some("high"),
    ),
    // OpenRouter effort 枚举为 xhigh|high|medium|low|minimal（无 max）。max 是
    // Codex / 部分模型的扩展档位，对 OpenRouter 非法，会触发
    // `400 reasoning_effort: Invalid option`（见 openclaw#77350）；钳到最高合法档
    // xhigh，其余合法值透传，未知值丢弃以免被上游拒绝。
    (
        "openrouter",
        &[
            ("max", "xhigh"),
            ("xhigh", "xhigh"),
            ("high", "high"),
            ("medium", "medium"),
            ("low", "low"),
            ("minimal", "minimal"),
        ],
        None,
    ),
    (
        "passthrough",
        &[
            ("minimal", "minimal"),
            ("low", "low"),
            ("medium", "medium"),
            ("high", "high"),
            ("xhigh", "xhigh"),
            ("max", "max"),
        ],
        None,
    ),
];

pub(crate) fn map_reasoning_effort(effort: &str, mode: Option<&str>) -> Option<&'static str> {
    let effort = effort.trim().to_ascii_lowercase();
    if matches!(effort.as_str(), "none" | "off" | "disabled") {
        return None;
    }
    let mode = mode.unwrap_or("passthrough");
    let (_, table, other) = EFFORT_VALUE_MODES
        .iter()
        .find(|(name, ..)| *name == mode)
        .unwrap_or(&EFFORT_VALUE_MODES[EFFORT_VALUE_MODES.len() - 1]);
    table
        .iter()
        .find(|(input, _)| *input == effort)
        .map(|(_, output)| *output)
        .or(*other)
}

// ---------------------------------------------------------------------------
// 流解码
// ---------------------------------------------------------------------------

/// Copilot 无限换行 bug：工具参数中连续空白字符达到该阈值时中止该 tool call
const INFINITE_WHITESPACE_THRESHOLD: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NonToolBlock {
    Text,
    Reasoning,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum InlineThinkMode {
    /// 还不知道正文是否以 `<think>` 开头
    #[default]
    Detecting,
    Reasoning,
    Text,
}

#[derive(Debug, Default)]
struct ToolCallState {
    /// 首次见到该调用的顺序
    order: usize,
    index: Option<u32>,
    call_id: String,
    name: String,
    arguments: String,
    reasoning: String,
    consecutive_whitespace: usize,
    aborted: bool,
    done: bool,
}

/// Chat SSE → 规范化块事件。
///
/// 文本 / 推理块按出现顺序依次开始，切换种类或遇到工具调用时关闭当前块；工具
/// 调用凑齐 id 与名字后开始（[`ToolStartOrder`]，参数先到的先缓存），每个工具调用
/// 记录归属于它的推理。第一个 `finish_reason`（OpenRouter 的 kimi 等会发多个）关闭
/// 所有块并补齐从未凑齐的调用（[`ToolCallFallback`]）；`message_delta` 等到
/// `[DONE]` 或流末尾再发，带上最后一次的 usage。
#[derive(Debug, Default)]
struct StreamDecoder {
    rules: ChatStreamRules,
    started: bool,
    completed: bool,
    failed: bool,
    id: Option<String>,
    model: Option<String>,
    next_index: u32,
    open: Option<(NonToolBlock, u32)>,
    /// 至今为止的全部推理 / 正文（判断截断时是否已有输出、工具调用的推理归属）
    reasoning_text: String,
    text: String,
    think_mode: InlineThinkMode,
    think_buffer: String,
    tools: BTreeMap<usize, ToolCallState>,
    next_tool_to_start: usize,
    /// 是否已有块完成
    has_output: bool,
    finish_reason: Option<StopReason>,
    usage: Option<Usage>,
}

impl StreamDecoder {
    fn new(rules: ChatStreamRules) -> Self {
        Self {
            rules,
            think_mode: if rules.split_inline_think {
                InlineThinkMode::Detecting
            } else {
                InlineThinkMode::Text
            },
            ..Self::default()
        }
    }

    fn next_index(&mut self) -> u32 {
        let index = self.next_index;
        self.next_index += 1;
        index
    }

    fn on_event(&mut self, event: SseEvent) -> Vec<StreamEvent> {
        if event.data.trim() == "[DONE]" {
            return self.finalize();
        }
        let Ok(chunk) = serde_json::from_str::<Value>(&event.data) else {
            return Vec::new();
        };
        if self.completed {
            return Vec::new();
        }
        if event.event.as_deref() == Some("error") || chunk.get("error").is_some() {
            let (message, error_type) = extract_chat_sse_error(&chunk);
            self.failed = true;
            self.completed = true;
            return vec![StreamEvent::Error {
                kind: error_type.unwrap_or_default(),
                message,
            }];
        }
        let mut out = Vec::new();
        self.on_chunk(&chunk, &mut out);
        out
    }

    fn finish(&mut self) -> Vec<StreamEvent> {
        if self.completed || self.finish_reason.is_some() {
            return self.finalize();
        }
        if !self.rules.finish_truncated {
            return Vec::new();
        }
        if self.has_substantive_output() {
            // 上游中途截断但已有输出：按 length 收尾，避免客户端把截断当正常完成
            self.finish_reason = Some(StopReason::from_openai_finish("length"));
            return self.finalize();
        }
        self.completed = true;
        vec![StreamEvent::Error {
            kind: "stream_truncated".to_string(),
            message: "Upstream Chat Completions stream ended before sending finish_reason"
                .to_string(),
        }]
    }

    fn ensure_started(&mut self, start_usage: Option<Usage>, out: &mut Vec<StreamEvent>) {
        if !self.started {
            self.started = true;
            out.push(StreamEvent::MessageStart {
                id: self.id.clone().unwrap_or_default(),
                model: self.model.clone().unwrap_or_default(),
                usage: start_usage
                    .map(|usage| Usage {
                        output_tokens: 0,
                        ..usage
                    })
                    .unwrap_or_default(),
            });
        }
    }

    fn on_chunk(&mut self, chunk: &Value, out: &mut Vec<StreamEvent>) {
        let str_at = |key: &str| chunk.get(key).and_then(Value::as_str).map(str::to_string);
        let (id, model) = (str_at("id"), str_at("model").filter(|m| !m.is_empty()));
        let created = chunk.get("created").and_then(Value::as_u64);
        if self.id.is_none() {
            self.id = id.clone().filter(|id| !id.is_empty());
        }
        if self.model.is_none() {
            self.model = model.clone();
        }
        if id.is_some() || model.is_some() || created.is_some() {
            out.push(StreamEvent::Metadata {
                id,
                model,
                created,
                usage: None,
                openai_usage: None,
            });
        }

        let chunk_usage = chunk.get("usage").and_then(decode_stream_usage);
        let choice = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first());
        if choice.is_some() {
            self.ensure_started(chunk_usage.clone(), out);
        }
        if let Some(usage) = chunk.get("usage").filter(|v| !v.is_null()) {
            self.usage = chunk_usage.or(self.usage.take());
            out.push(StreamEvent::Metadata {
                id: None,
                model: None,
                created: None,
                usage: None,
                openai_usage: Some(usage.clone()),
            });
        }
        let Some(choice) = choice else {
            return;
        };

        if let Some(delta) = choice.get("delta") {
            let empty_reasoning = self.rules.forward_empty_deltas
                && ["reasoning", "reasoning_content"]
                    .iter()
                    .any(|key| delta.get(*key).and_then(Value::as_str) == Some(""));
            if let Some(reasoning) =
                extract_reasoning_field_text(delta).or_else(|| empty_reasoning.then(String::new))
            {
                self.push(NonToolBlock::Reasoning, &reasoning, out);
                self.append_reasoning_to_active_tools(&reasoning);
            }
            if let Some(content) = delta.get("content").and_then(Value::as_str) {
                if !content.is_empty() {
                    self.push_content(content, out);
                }
            }
            if let Some(tool_calls) = delta
                .get("tool_calls")
                .and_then(Value::as_array)
                .filter(|calls| !calls.is_empty())
            {
                self.flush_inline_think(out);
                let reasoning_for_tool_call = (!self.reasoning_text.trim().is_empty())
                    .then(|| self.reasoning_text.trim().to_string());
                self.close_open(out);
                for tool_call in tool_calls {
                    self.push_tool_call(tool_call, reasoning_for_tool_call.as_deref(), out);
                }
            }
        }

        if self.finish_reason.is_none() {
            if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                self.finish_reason = Some(StopReason::from_openai_finish(reason));
                self.close_all(out);
            }
        }
    }

    fn close_open(&mut self, out: &mut Vec<StreamEvent>) {
        if let Some((_, index)) = self.open.take() {
            self.has_output = true;
            out.push(StreamEvent::BlockStop { index });
        }
    }

    /// 结束所有块（含工具调用）
    fn close_all(&mut self, out: &mut Vec<StreamEvent>) {
        self.flush_inline_think(out);
        self.close_open(out);
        self.finalize_tools(out);
    }

    /// 把增量发往 `kind` 类型的当前块（种类不同时先关闭当前块、开始新块）
    fn push(&mut self, kind: NonToolBlock, delta: &str, out: &mut Vec<StreamEvent>) {
        let index = match self.open {
            Some((open, index)) if open == kind => index,
            _ => {
                self.close_open(out);
                let index = self.next_index();
                out.push(StreamEvent::BlockStart {
                    index,
                    block: match kind {
                        NonToolBlock::Text => BlockStart::Text {
                            initial: String::new(),
                        },
                        NonToolBlock::Reasoning => BlockStart::Reasoning,
                    },
                });
                self.open = Some((kind, index));
                index
            }
        };
        let delta = delta.to_string();
        out.push(StreamEvent::BlockDelta {
            index,
            delta: match kind {
                NonToolBlock::Text => {
                    self.text.push_str(&delta);
                    BlockDelta::Text(delta)
                }
                NonToolBlock::Reasoning => {
                    self.reasoning_text.push_str(&delta);
                    BlockDelta::Reasoning(delta)
                }
            },
        });
    }

    fn push_content(&mut self, delta: &str, out: &mut Vec<StreamEvent>) {
        if self.think_mode == InlineThinkMode::Text {
            return self.push(NonToolBlock::Text, delta, out);
        }
        self.think_buffer.push_str(delta);
        if self.think_mode == InlineThinkMode::Detecting {
            let trimmed = self.think_buffer.trim_start();
            if trimmed.starts_with("<think>") {
                self.think_mode = InlineThinkMode::Reasoning;
            } else if trimmed.is_empty() || "<think>".starts_with(trimmed) {
                return;
            } else {
                self.think_mode = InlineThinkMode::Text;
                let text = std::mem::take(&mut self.think_buffer);
                return self.push(NonToolBlock::Text, &text, out);
            }
        }
        if let Some((reasoning, answer)) = split_leading_think_block(&self.think_buffer) {
            self.think_mode = InlineThinkMode::Text;
            self.think_buffer.clear();
            self.emit_think_split(&reasoning, &answer, out);
        }
    }

    fn emit_think_split(&mut self, reasoning: &str, answer: &str, out: &mut Vec<StreamEvent>) {
        if !reasoning.is_empty() {
            self.push(NonToolBlock::Reasoning, reasoning, out);
            self.close_open(out);
        }
        if !answer.is_empty() {
            self.push(NonToolBlock::Text, answer, out);
        }
    }

    fn flush_inline_think(&mut self, out: &mut Vec<StreamEvent>) {
        let mode = std::mem::replace(&mut self.think_mode, InlineThinkMode::Text);
        let buffered = std::mem::take(&mut self.think_buffer);
        match mode {
            InlineThinkMode::Text => {}
            InlineThinkMode::Detecting => {
                if !buffered.is_empty() {
                    self.push(NonToolBlock::Text, &buffered, out);
                }
            }
            InlineThinkMode::Reasoning => {
                if let Some((reasoning, answer)) = split_leading_think_block(&buffered) {
                    return self.emit_think_split(&reasoning, &answer, out);
                }
                let reasoning = strip_leading_think_open_tag(&buffered).unwrap_or(buffered);
                if !reasoning.is_empty() {
                    self.push(NonToolBlock::Reasoning, &reasoning, out);
                    self.close_open(out);
                }
            }
        }
    }

    fn push_tool_call(
        &mut self,
        tool_call: &Value,
        reasoning: Option<&str>,
        out: &mut Vec<StreamEvent>,
    ) {
        let chat_index = tool_call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let function = tool_call.get("function").unwrap_or(&Value::Null);
        let args_delta = function.get("arguments").and_then(Value::as_str);
        let forward_empty = self.rules.forward_empty_deltas;

        let order = self.tools.len();
        let state = self
            .tools
            .entry(chat_index)
            .or_insert_with(|| ToolCallState {
                order,
                ..ToolCallState::default()
            });
        if state.aborted || state.done {
            return;
        }
        let mut identity_changed = false;
        if let Some(id) = non_empty_str(tool_call.get("id")) {
            identity_changed |= state.call_id != id;
            state.call_id = id.to_string();
        }
        if let Some(name) = non_empty_str(function.get("name")) {
            identity_changed |= state.name != name;
            state.name = name.to_string();
        }
        for ch in args_delta.unwrap_or("").chars() {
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
            return;
        }
        let buffered = state.arguments.len();
        state.arguments.push_str(args_delta.unwrap_or(""));
        if state.reasoning.is_empty() {
            if let Some(reasoning) = reasoning.map(str::trim).filter(|value| !value.is_empty()) {
                state.reasoning = reasoning.to_string();
            }
        }
        let forward = args_delta.filter(|args| forward_empty || !args.is_empty());
        let ready = !state.call_id.is_empty() && !state.name.is_empty();
        match (state.index, self.rules.tool_start) {
            (Some(index), _) => {
                if identity_changed {
                    out.push(StreamEvent::BlockDelta {
                        index,
                        delta: BlockDelta::ToolIdentity {
                            id: state.call_id.clone(),
                            name: state.name.clone(),
                        },
                    });
                }
                if let Some(args) = forward {
                    out.push(StreamEvent::BlockDelta {
                        index,
                        delta: BlockDelta::ToolInputJson(args.to_string()),
                    });
                }
            }
            (None, ToolStartOrder::WhenReady) if ready => {
                let index = self.start_tool(chat_index, buffered, out);
                if let Some(args) = forward {
                    out.push(StreamEvent::BlockDelta {
                        index,
                        delta: BlockDelta::ToolInputJson(args.to_string()),
                    });
                }
            }
            _ => {}
        }
        if self.rules.tool_start == ToolStartOrder::ChatIndex {
            // 按 Chat 索引连续放行已凑齐 id 与名字的工具调用
            while let Some(state) = self.tools.get(&self.next_tool_to_start) {
                let key = self.next_tool_to_start;
                if state.index.is_none() && !state.aborted {
                    if state.call_id.is_empty() || state.name.is_empty() {
                        break;
                    }
                    self.start_tool(key, usize::MAX, out);
                }
                self.next_tool_to_start += 1;
            }
        }
    }

    /// 开始工具块，先发出缓存参数的前 `buffered` 字节，返回块索引
    fn start_tool(&mut self, key: usize, buffered: usize, out: &mut Vec<StreamEvent>) -> u32 {
        let index = self.next_index();
        let Some(state) = self.tools.get_mut(&key) else {
            return index;
        };
        state.index = Some(index);
        out.push(StreamEvent::BlockStart {
            index,
            block: BlockStart::ToolUse {
                id: state.call_id.clone(),
                name: state.name.clone(),
                reasoning: Some(state.reasoning.clone()),
            },
        });
        let pending = &state.arguments[..buffered.min(state.arguments.len())];
        if !pending.is_empty() {
            out.push(StreamEvent::BlockDelta {
                index,
                delta: BlockDelta::ToolInputJson(pending.to_string()),
            });
        }
        index
    }

    fn append_reasoning_to_active_tools(&mut self, delta: &str) {
        if delta.trim().is_empty() {
            return;
        }
        for state in self.tools.values_mut().filter(|state| !state.done) {
            if state.reasoning.is_empty() {
                state.reasoning = delta.trim_start().to_string();
            } else {
                state.reasoning.push_str(delta);
            }
        }
    }

    fn has_substantive_output(&self) -> bool {
        !self.text.trim().is_empty()
            || !self.reasoning_text.trim().is_empty()
            || !self.think_buffer.trim().is_empty()
            || self.has_output
            || self.tools.values().any(|state| {
                state.index.is_some()
                    || !state.call_id.trim().is_empty()
                    || !state.name.trim().is_empty()
                    || !state.arguments.trim().is_empty()
                    || !state.reasoning.trim().is_empty()
            })
    }

    fn finalize(&mut self) -> Vec<StreamEvent> {
        if self.completed {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.ensure_started(None, &mut out);
        self.close_all(&mut out);
        out.push(StreamEvent::MessageDelta {
            stop_reason: self.finish_reason,
            usage: self.usage.clone(),
        });
        out.push(StreamEvent::MessageStop);
        self.completed = true;
        out
    }

    /// 结束所有工具调用：从未凑齐 id / 名字的按 [`ToolCallFallback`] 补齐后开始。
    /// [`ToolStartOrder::ChatIndex`] 按 Chat 索引逐个开始并结束；`WhenReady` 按首次
    /// 出现的顺序补齐开始，再按块索引结束所有工具块。
    fn finalize_tools(&mut self, out: &mut Vec<StreamEvent>) {
        let fallback = self.rules.tool_fallback;
        let in_chat_order = self.rules.tool_start == ToolStartOrder::ChatIndex;
        let mut keys: Vec<(usize, usize)> = self
            .tools
            .iter()
            .filter(|(_, state)| !state.done)
            .map(|(key, state)| (if in_chat_order { *key } else { state.order }, *key))
            .collect();
        keys.sort_unstable();
        let mut stops = Vec::new();
        for (_, key) in keys {
            let Some(state) = self.tools.get_mut(&key) else {
                continue;
            };
            state.done = true;
            if state.index.is_none() {
                let blank =
                    state.call_id.is_empty() && state.name.is_empty() && state.arguments.is_empty();
                if state.aborted || blank {
                    continue;
                }
                if state.name.is_empty() {
                    let Some(name) = fallback.nameless_name else {
                        log::warn!("[Chat] Skipping streaming tool call with missing name");
                        continue;
                    };
                    state.name = name.to_string();
                }
                if state.call_id.is_empty() {
                    state.call_id = format!("{}{key}", fallback.id_prefix);
                }
                // `ChatIndex` 补齐的调用不发参数增量，参数只随结束事件给出
                let buffered = if in_chat_order { 0 } else { usize::MAX };
                self.start_tool(key, buffered, out);
            }
            let Some(state) = self.tools.get(&key) else {
                continue;
            };
            self.has_output = true;
            stops.push(StreamEvent::ToolUseStop {
                index: state.index.unwrap_or(0),
                arguments: canonicalize_tool_arguments_str(&state.arguments),
                reasoning: Some(state.reasoning.clone()),
                truncated: false,
            });
            if in_chat_order {
                out.append(&mut stops);
            }
        }
        stops.sort_by_key(|stop| match stop {
            StreamEvent::ToolUseStop { index, .. } => *index,
            _ => 0,
        });
        out.extend(stops);
    }
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|s| !s.is_empty())
}

pub(crate) fn extract_chat_sse_error(value: &Value) -> (String, Option<String>) {
    let error = value.get("error").unwrap_or(value);
    let message = error
        .as_str()
        .map(ToString::to_string)
        .or_else(|| {
            error
                .get("message")
                .or_else(|| error.get("detail"))
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| error.to_string());
    let error_type = error
        .get("type")
        .or_else(|| error.get("code"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    (message, error_type)
}
