//! 协议无关的规范化中间表示（REF-13 PR 2）。
//!
//! 每个协议实现一个 [`ProtocolCodec`]：把自己的请求 / 响应 / 流事件解码成这里的
//! 规范化类型，或从规范化类型编码回去。任意 A→B 桥接于是变成
//! `A.decode → canonical → B.encode`，新增协议只需要一个 codec。
//!
//! 目前实现了 Anthropic Messages（[`anthropic`]）与 OpenAI Chat Completions
//! （[`openai_chat`]）两侧中 Claude→Chat 桥接用到的方向；其余方向在 trait 上
//! 默认返回 [`ProxyError::TransformError`]，由 PR 3（Responses）/ PR 4（Gemini）补齐。
//!
//! 规范化类型刻意保留了旧桥接的“宽松”输入语义（例如采样参数原样透传、
//! 非字符串 `tool_choice` 原样保留），这样新旧路径能逐字节一致（见 `parity_tests`）。

pub(crate) mod anthropic;
pub(crate) mod openai_chat;
pub(crate) mod stream;

#[cfg(test)]
mod parity_tests;

use crate::proxy::error::ProxyError;
use crate::proxy::sse::SseEvent;
use serde_json::Value;

pub(crate) use super::stop_reason::StopReason;

/// Claude 客户端 ⇄ OpenAI Chat 上游桥接是否走规范化路径
/// （`Anthropic.decode → canonical → Chat.encode`，响应与流反向）。
///
/// `false` 时走 `transform.rs` / `streaming.rs` 中的旧实现。
/// 两条路径的输出由 `parity_tests` 逐字节比对。
pub(crate) const CANONICAL_CHAT_BRIDGE: bool = true;

/// 消息角色。旧桥接接受任意字符串角色并原样转发，`Other` 保留这一行为。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Role {
    System,
    User,
    Assistant,
    Tool,
    Other(String),
}

impl Role {
    pub(crate) fn parse(role: &str) -> Self {
        match role {
            "system" => Self::System,
            "user" => Self::User,
            "assistant" => Self::Assistant,
            "tool" => Self::Tool,
            other => Self::Other(other.to_string()),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
            Self::Other(role) => role,
        }
    }
}

/// 一条消息的内容
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MessageContent {
    /// 没有 `content` 字段
    Missing,
    /// 纯字符串内容
    Text(String),
    /// 内容块数组（多模态 / 工具调用）
    Parts(Vec<ContentPart>),
    /// 既不是字符串也不是数组的内容，原样透传
    Opaque(Value),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Message {
    pub role: Role,
    pub content: MessageContent,
}

/// 工具结果的内容
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToolResultContent {
    Missing,
    Text(String),
    /// 结构化内容（例如 Anthropic 内容块数组）
    Structured(Value),
}

/// 内容块
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ContentPart {
    Text {
        text: String,
    },
    /// base64 图片
    Image {
        media_type: String,
        data: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        content: ToolResultContent,
    },
    /// 明文推理内容
    Reasoning {
        text: String,
    },
    /// 加密 / 被隐藏的推理内容（Anthropic `redacted_thinking` 的 `data`）
    RedactedReasoning {
        data: String,
    },
}

/// 工具定义
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tool {
    pub name: String,
    /// 原样保留（旧桥接不校验类型；缺失时编码为 `null`）
    pub description: Option<Value>,
    pub input_schema: Value,
}

/// 工具选择
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToolChoice {
    Auto,
    /// 必须调用某个工具（Anthropic `any` / OpenAI `required`）
    Any,
    None,
    Tool {
        name: String,
    },
    /// 无法识别的形式，原样透传
    Other(Value),
}

/// 推理强度
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReasoningEffort {
    Low,
    Medium,
    High,
    Max,
}

/// 规范化请求
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Request {
    pub model: Option<String>,
    /// 系统提示片段（已去掉空串），按出现顺序
    pub system: Vec<String>,
    pub messages: Vec<Message>,
    /// 采样参数原样透传（旧桥接从不校验它们的类型）
    pub max_tokens: Option<Value>,
    pub temperature: Option<Value>,
    pub top_p: Option<Value>,
    pub stop_sequences: Option<Value>,
    pub stream: Option<Value>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub tools: Vec<Tool>,
    pub tool_choice: Option<ToolChoice>,
}

/// token 用量（Anthropic 语义：`input_tokens` 不含缓存读写，三桶互斥）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cache_creation_input_tokens: u64,
}

/// 规范化（非流式）响应
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Response {
    pub id: String,
    pub model: String,
    pub content: Vec<ContentPart>,
    pub stop_reason: Option<StopReason>,
    pub usage: Usage,
}

/// 流式内容块的类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BlockStart {
    Text,
    Reasoning,
    ToolUse { id: String, name: String },
}

/// 流式内容块增量
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BlockDelta {
    Text(String),
    Reasoning(String),
    /// 工具参数 JSON 片段
    ToolInputJson(String),
}

/// 规范化流事件：块结构的消息流（块索引由解码端分配）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StreamEvent {
    MessageStart {
        id: String,
        model: String,
        usage: Usage,
    },
    BlockStart {
        index: u32,
        block: BlockStart,
    },
    BlockDelta {
        index: u32,
        delta: BlockDelta,
    },
    BlockStop {
        index: u32,
    },
    /// 停止原因与最终用量；`usage` 缺失时按 0 编码
    MessageDelta {
        stop_reason: Option<StopReason>,
        usage: Option<Usage>,
    },
    MessageStop,
    Error {
        kind: String,
        message: String,
    },
}

fn unsupported<T>(codec: &str, what: &str) -> Result<T, ProxyError> {
    Err(ProxyError::TransformError(format!(
        "{codec} codec does not {what} yet"
    )))
}

/// 一个协议的编解码器。未实现的方向返回 `TransformError`。
///
/// 流式方法以 [`SseEvent`] 为单位；同一实例的流状态只用于一条流。
pub(crate) trait ProtocolCodec {
    const NAME: &'static str;

    fn decode_request(&self, _body: Value) -> Result<Request, ProxyError> {
        unsupported(Self::NAME, "decode requests")
    }

    fn encode_request(&self, _request: Request) -> Result<Value, ProxyError> {
        unsupported(Self::NAME, "encode requests")
    }

    fn decode_response(&self, _body: Value) -> Result<Response, ProxyError> {
        unsupported(Self::NAME, "decode responses")
    }

    fn encode_response(&self, _response: Response) -> Result<Value, ProxyError> {
        unsupported(Self::NAME, "encode responses")
    }

    fn decode_stream(&mut self, _event: SseEvent) -> Result<Vec<StreamEvent>, ProxyError> {
        unsupported(Self::NAME, "decode streams")
    }

    /// 上游流正常结束（未出错）时调用，补发收尾事件
    fn finish_stream(&mut self) -> Result<Vec<StreamEvent>, ProxyError> {
        unsupported(Self::NAME, "decode streams")
    }

    fn encode_stream(&mut self, _event: StreamEvent) -> Result<Vec<SseEvent>, ProxyError> {
        unsupported(Self::NAME, "encode streams")
    }
}

/// Anthropic Messages 请求 → OpenAI Chat Completions 请求
pub(crate) fn anthropic_request_to_chat(
    body: Value,
    preserve_reasoning_content: bool,
) -> Result<Value, ProxyError> {
    let request = anthropic::AnthropicCodec.decode_request(body)?;
    openai_chat::OpenAiChatCodec::new(preserve_reasoning_content).encode_request(request)
}

/// OpenAI Chat Completions 响应 → Anthropic Messages 响应
pub(crate) fn chat_response_to_anthropic(body: Value) -> Result<Value, ProxyError> {
    let response = openai_chat::OpenAiChatCodec::default().decode_response(body)?;
    anthropic::AnthropicCodec.encode_response(response)
}

/// OpenAI Chat SSE → Anthropic SSE
pub(crate) fn chat_stream_to_anthropic<E: std::error::Error + Send + 'static>(
    upstream: impl futures::Stream<Item = Result<bytes::Bytes, E>> + Send + 'static,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    stream::bridge_sse_stream(
        upstream,
        openai_chat::OpenAiChatCodec::default(),
        anthropic::AnthropicCodec,
    )
}
