//! 协议无关的规范化中间表示（REF-13）。
//!
//! 每个协议实现一个 [`ProtocolCodec`]：把自己的请求 / 响应 / 流事件解码成这里的
//! 规范化类型，或从规范化类型编码回去。任意 A→B 桥接于是变成
//! `A.decode → canonical → B.encode`，新增协议只需要一个 codec。
//!
//! 目前实现了 Anthropic Messages（[`anthropic`]）、OpenAI Chat Completions
//! （[`openai_chat`]）、OpenAI Responses（[`openai_responses`]）与 Gemini Native
//! （[`gemini`]）四个 codec 中 Claude→Chat、Claude→Gemini、Claude→Responses、
//! Codex→Chat、Codex→Anthropic 五条桥接用到的方向；其余方向在 trait 上默认返回
//! [`ProxyError::TransformError`]。
//!
//! 规范化类型刻意保留了旧桥接的“宽松”输入语义（例如采样参数原样透传、
//! 非字符串 `tool_choice` 原样保留）：删除手写转换前，两条路径逐字节一致，
//! 那时的输出被记成快照（`parity_tests` / `codex_parity_tests` /
//! `gemini_parity_tests` / `responses_parity_tests`，见 `snapshot.rs`）。之后只在
//! 新输出按协议更正确时才更新快照，理由记在 `docs/roadmap/ref13-snapshot-review.md`。

pub(crate) mod anthropic;
pub(crate) mod anthropic_upstream;
pub(crate) mod codex_tools;
pub(crate) mod gemini;
pub(crate) mod openai_chat;
pub(crate) mod openai_responses;
pub(crate) mod openai_responses_upstream;
pub(crate) mod stream;

#[cfg(test)]
mod codex_parity_tests;
#[cfg(test)]
mod gemini_parity_tests;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod responses_parity_tests;
#[cfg(test)]
mod snapshot;

use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::sse::SseEvent;
use codex_tools::CodexToolContext;
use serde_json::{Map, Value};

pub(crate) use super::stop_reason::StopReason;

/// Codex 客户端（Responses）请求要发往的上游协议。
///
/// Responses codec 读取 Codex 的扁平 `input` 时，按上游协议的约束合并轮次（见
/// `openai_responses.rs` 的 `chat_reading` / `anthropic_reading`）：Anthropic 不接受
/// 空白文本块、要求 tool_use / tool_result 严格成对、只能回放已签名的 thinking、
/// 工具参数必须是对象；OpenAI 兼容上游需要 Chat 形态的消息与 `reasoning_content`。
///
/// 两条旧 Codex 桥接的输出差异中，与协议有关的已经统一（终止事件之后不再发事件、
/// custom 工具的输入先发 delta，见 `docs/roadmap/ref13-snapshot-review.md`）。剩下的
/// 唯一输出差异是文本 / 推理条目 id 的形态（[`CodexUpstream::indexed_item_ids`]）：
/// 两种都合法，统一只会让一侧的输出“不同”而不是“更对”，所以保留。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodexUpstream {
    /// Codex ⇄ OpenAI Chat 上游（`openai_chat.rs`，`ChatOptions::codex`）
    Chat,
    /// Codex ⇄ Anthropic 上游（`anthropic_upstream.rs`）
    Anthropic,
}

impl CodexUpstream {
    /// 文本 / 推理条目 id 是否带输出序号：Chat 上游每条响应最多一个文本块和一个
    /// 推理块（`{id}_msg` / `rs_{id}`），Anthropic 上游按块产生多条
    /// （`{id}_msg_{n}` / `rs_{id}_{n}`）
    pub(crate) fn indexed_item_ids(self) -> bool {
        self == Self::Anthropic
    }
}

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
    /// 附着在这一轮上的明文推理（OpenAI 兼容上游的 `reasoning_content` 语义）。
    /// 由 Responses 解码器在合并扁平 `input` 时填写；Anthropic 一侧的推理仍以
    /// [`ContentPart::Reasoning`] 块表示。
    pub reasoning: Option<String>,
}

impl Message {
    pub(crate) fn new(role: Role, content: MessageContent) -> Self {
        Self {
            role,
            content,
            reasoning: None,
        }
    }
}

/// 工具结果的内容
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToolResultContent {
    Missing,
    Text(String),
    /// 结构化内容（例如 Anthropic 内容块数组），原样保留
    Structured(Value),
    /// 已解码成规范化内容块的结果（文本 / 图片 / 文档）
    Parts(Vec<ContentPart>),
}

/// 图片来源
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ImageSource {
    Base64 {
        media_type: String,
        data: String,
    },
    Url {
        url: String,
    },
    /// OpenAI 的 `image_url` 载荷（可能带 `detail` 等字段），原样交给 OpenAI 系编码器
    OpenAi(Value),
}

/// 文档来源（Anthropic `document` 块 / Responses `input_file`）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DocumentSource {
    Base64 { media_type: String, data: String },
    Url { url: String },
}

/// 内容块
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ContentPart {
    Text {
        text: String,
    },
    /// 模型拒答文本（Chat `refusal` / Responses `refusal` 内容块）
    Refusal {
        text: String,
    },
    Image {
        source: ImageSource,
    },
    Document {
        source: DocumentSource,
        title: Option<String>,
    },
    /// OpenAI 文件引用（`{file_id | file_data, filename}`），原样保留
    File {
        file: Value,
    },
    /// OpenAI `input_audio` 载荷，原样保留
    Audio {
        input_audio: Value,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
        /// 源协议给出的参数 JSON 文本（已规范化）。以字符串发送参数的编码器
        /// （OpenAI 系）优先使用它，缺失时序列化 `input`。
        arguments: Option<String>,
    },
    ToolResult {
        tool_use_id: String,
        content: ToolResultContent,
        is_error: bool,
    },
    /// 明文推理内容；`signature` 是 Anthropic 回放 thinking 块所需的签名
    Reasoning {
        text: String,
        signature: Option<String>,
    },
    /// 加密 / 被隐藏的推理内容（Anthropic `redacted_thinking` 的 `data`）
    RedactedReasoning {
        data: String,
    },
    /// 只有 Anthropic 能理解的原生块，原样携带：服务端工具块
    /// （`server_tool_use`、`web_search_tool_result` …）以及经 Responses
    /// `encrypted_content` 往返回来的已签名 thinking 块
    Opaque {
        block: Value,
    },
}

/// 工具定义
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tool {
    pub name: String,
    /// 原样保留（旧桥接不校验类型；缺失时编码为 `null`）
    pub description: Option<Value>,
    /// 参数 JSON Schema；源没有给出时为 `null`
    pub input_schema: Value,
    /// `strict`，原样保留
    pub strict: Option<Value>,
    /// 源请求里已经是 OpenAI Chat 形态的 `function` 定义时原样保留，
    /// OpenAI Chat 编码器直接发出它（保留厂商扩展字段与键顺序）
    pub openai_function: Option<Value>,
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

impl ReasoningEffort {
    /// OpenAI `reasoning_effort` / `reasoning.effort`（`Max` 对应 `xhigh`）
    pub(crate) fn as_openai(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Max => "xhigh",
        }
    }
}

/// 规范化请求
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Request {
    /// 模型名，原样保留（OpenAI 系旧桥接连非字符串也透传）
    pub model: Option<Value>,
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
    /// OpenAI 风格的 `reasoning` 请求对象（`{effort, summary}`），原样保留：
    /// 两条 Codex 桥接对它的解读不同（见各自编码器）
    pub reasoning: Option<Value>,
    pub tools: Vec<Tool>,
    pub tool_choice: Option<ToolChoice>,
    /// `parallel_tool_calls`，原样保留
    pub parallel_tool_calls: Option<Value>,
    /// 没有规范化含义、只在 OpenAI 系协议之间透传的字段（`seed`、`user`、
    /// `max_completion_tokens` …），按源顺序保留
    pub openai_passthrough: Map<String, Value>,
}

/// token 用量（Anthropic 语义：`input_tokens` 不含缓存读写，三桶互斥）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    /// 输出中推理（thinking）所占的 token
    pub reasoning_tokens: u64,
    /// 解码端已经按 Anthropic 形态整理好的 `usage` 对象（保留为 0 的缓存桶与
    /// `cache_creation` 明细），Anthropic 编码器原样发出它
    pub anthropic: Option<Value>,
}

/// 规范化（非流式）响应
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Response {
    /// 上游消息 id；`None` 表示上游没有给出
    pub id: Option<String>,
    pub model: String,
    /// 创建时间（Unix 秒）
    pub created: Option<u64>,
    pub content: Vec<ContentPart>,
    pub stop_reason: Option<StopReason>,
    pub usage: Usage,
    /// OpenAI 系上游的原始 `usage` 对象，供 OpenAI 系编码器透传厂商明细
    /// （`completion_tokens_details` 等）
    pub openai_usage: Option<Value>,
}

/// 流式内容块的类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BlockStart {
    /// 文本块；`initial` 是开始事件里已经携带的文本（通常为空）
    Text {
        initial: String,
    },
    Reasoning,
    /// Anthropic 原生 thinking / redacted_thinking 开始块，原样携带以便回放签名
    NativeReasoning {
        block: Value,
    },
    ToolUse {
        id: String,
        name: String,
        /// 归属于该工具调用的推理（OpenAI 兼容 thinking 上游）
        reasoning: Option<String>,
    },
}

/// 流式内容块增量
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BlockDelta {
    Text(String),
    Reasoning(String),
    /// 工具参数 JSON 片段
    ToolInputJson(String),
    /// Anthropic thinking 签名
    Signature(String),
    /// 工具块开始后上游又改了调用 id / 名字（OpenAI Chat 增量允许）
    ToolIdentity {
        id: String,
        name: String,
    },
}

/// 规范化流事件：块结构的消息流（块索引由解码端分配）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StreamEvent {
    MessageStart {
        id: String,
        model: String,
        usage: Usage,
    },
    /// 更新消息元数据（不开始新消息）；缺失字段保持不变，用量整体替换
    Metadata {
        id: Option<String>,
        model: Option<String>,
        created: Option<u64>,
        usage: Option<Usage>,
        /// 见 [`Response::openai_usage`]
        openai_usage: Option<Value>,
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
    /// 工具块结束，附带解码端确定的最终参数与推理；`truncated` 表示上游在
    /// 该调用完成前就中断了
    ToolUseStop {
        index: u32,
        arguments: String,
        reasoning: Option<String>,
        truncated: bool,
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

/// `value[key]` as a string, `""` when missing or not a string
pub(crate) fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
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

    /// 块语义驱动（[`stream::bridge_sse_block_stream`]）：解码器遇到上游错误事件后
    /// 返回 `true`，驱动停止读取并且不再调用收尾
    fn stream_failed(&self) -> bool {
        false
    }

    /// 块语义驱动：上游传输出错时返回 `true` 则把错误原样交给客户端（`Err`），
    /// 否则发一个 `stream_error` 事件
    fn propagate_transport_error(&self) -> bool {
        false
    }

    /// 块语义驱动：返回 `true` 时一个 SSE 块里的每行 `data:` 各算一个事件（容忍把
    /// 多个 chunk 塞进同一块的 OpenAI 兼容上游），否则按 SSE 规范以换行拼接
    fn sse_data_lines_are_events(&self) -> bool {
        false
    }

    /// 块语义驱动：返回 `true` 时暂不从缓冲里切 SSE 块（缓冲看起来是一份 JSON 文档）
    fn hold_stream_buffer(&self, _buffer: &str) -> bool {
        false
    }

    /// 块语义驱动：上游正常结束时调用，`residual` 是没有切成完整块的剩余缓冲
    fn finish_stream_with_residual(
        &mut self,
        _residual: &str,
    ) -> Result<Vec<StreamEvent>, ProxyError> {
        self.finish_stream()
    }
}

/// Anthropic Messages 请求 → OpenAI Chat Completions 请求
pub(crate) fn anthropic_request_to_chat(
    body: Value,
    preserve_reasoning_content: bool,
) -> Result<Value, ProxyError> {
    let request = anthropic::AnthropicCodec::default().decode_request(body)?;
    chat_codec(openai_chat::ChatOptions::claude(preserve_reasoning_content)).encode_request(request)
}

/// OpenAI Chat Completions 响应 → Anthropic Messages 响应
pub(crate) fn chat_response_to_anthropic(body: Value) -> Result<Value, ProxyError> {
    let response = openai_chat::OpenAiChatCodec::default().decode_response(body)?;
    anthropic::AnthropicCodec::default().encode_response(response)
}

/// OpenAI Chat SSE → Anthropic SSE
pub(crate) fn chat_stream_to_anthropic<E: std::error::Error + Send + 'static>(
    upstream: impl futures::Stream<Item = Result<bytes::Bytes, E>> + Send + 'static,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    stream::bridge_sse_block_stream(
        upstream,
        openai_chat::OpenAiChatCodec::default(),
        anthropic::AnthropicCodec::default(),
    )
}

fn chat_codec(options: openai_chat::ChatOptions) -> openai_chat::OpenAiChatCodec {
    openai_chat::OpenAiChatCodec::new(options)
}

fn responses_codec(
    upstream: CodexUpstream,
    tool_context: CodexToolContext,
) -> openai_responses::OpenAiResponsesCodec {
    openai_responses::OpenAiResponsesCodec::new(upstream, tool_context)
}

/// Codex Responses 请求 → OpenAI Chat Completions 请求
pub(crate) fn responses_request_to_chat(
    body: Value,
    reasoning_config: Option<&CodexChatReasoningConfig>,
) -> Result<Value, ProxyError> {
    let request =
        responses_codec(CodexUpstream::Chat, CodexToolContext::default()).decode_request(body)?;
    let mut result = chat_codec(openai_chat::ChatOptions::codex(reasoning_config.cloned()))
        .encode_request(request)?;
    // 流式下显式要求末尾的 usage chunk（Claude 一侧由 claude.rs 注入）
    super::transform::inject_openai_stream_include_usage(&mut result);
    Ok(result)
}

/// OpenAI Chat Completions 响应 → Codex Responses 响应
pub(crate) fn chat_response_to_responses(
    body: Value,
    tool_context: &CodexToolContext,
) -> Result<Value, ProxyError> {
    let response = chat_codec(openai_chat::ChatOptions::codex(None)).decode_response(body)?;
    responses_codec(CodexUpstream::Chat, tool_context.clone()).encode_response(response)
}

/// OpenAI Chat SSE → Codex Responses SSE
pub(crate) fn chat_stream_to_responses<E: std::error::Error + Send + 'static>(
    upstream: impl futures::Stream<Item = Result<bytes::Bytes, E>> + Send + 'static,
    tool_context: CodexToolContext,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    stream::bridge_sse_block_stream(
        upstream,
        chat_codec(openai_chat::ChatOptions::codex(None)),
        responses_codec(CodexUpstream::Chat, tool_context),
    )
}

/// Codex Responses 请求 → Anthropic Messages 请求
pub(crate) fn responses_request_to_anthropic(
    body: Value,
    default_max_tokens: u64,
) -> Result<Value, ProxyError> {
    let request = responses_codec(CodexUpstream::Anthropic, CodexToolContext::default())
        .decode_request(body)?;
    anthropic::AnthropicCodec::upstream(default_max_tokens).encode_request(request)
}

/// Anthropic Messages 响应 → Codex Responses 响应
pub(crate) fn anthropic_response_to_responses(
    body: Value,
    tool_context: &CodexToolContext,
) -> Result<Value, ProxyError> {
    let response = anthropic::AnthropicCodec::default().decode_response(body)?;
    responses_codec(CodexUpstream::Anthropic, tool_context.clone()).encode_response(response)
}

/// Anthropic Messages SSE → Codex Responses SSE
pub(crate) fn anthropic_stream_to_responses<E: std::error::Error + Send + 'static>(
    upstream: impl futures::Stream<Item = Result<bytes::Bytes, E>> + Send + 'static,
    tool_context: CodexToolContext,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    stream::bridge_sse_block_stream(
        upstream,
        anthropic::AnthropicCodec::default(),
        responses_codec(CodexUpstream::Anthropic, tool_context),
    )
}

/// 完整的非流式 Anthropic 消息（或错误信封）→ Codex Responses SSE 事件序列
/// （上游无视 `stream:true` 直接返回 JSON 时使用）
pub(crate) fn anthropic_message_to_responses_sse(
    body: &Value,
    tool_context: CodexToolContext,
) -> Vec<bytes::Bytes> {
    let events = anthropic::AnthropicCodec::default().decode_message_as_stream(body);
    stream::encode_all(
        &mut responses_codec(CodexUpstream::Anthropic, tool_context),
        events,
    )
}

/// Anthropic Messages 请求 → OpenAI Responses 请求。
///
/// `cache_key` 写入 `prompt_cache_key`；`is_codex_oauth`（ChatGPT Plus/Pro 反代）时套用
/// [`openai_responses_upstream::apply_codex_oauth_constraints`]，`codex_fast_mode` 只在
/// 这时生效。
pub(crate) fn anthropic_request_to_responses(
    body: Value,
    cache_key: Option<&str>,
    is_codex_oauth: bool,
    codex_fast_mode: bool,
) -> Result<Value, ProxyError> {
    let include = body.get("include").cloned();
    let has_messages = body.get("messages").is_some_and(Value::is_array);
    let request = anthropic::AnthropicCodec::default().decode_request(body)?;
    let mut result = openai_responses::OpenAiResponsesCodec::upstream().encode_request(request)?;
    if !has_messages {
        // 没有 messages 数组时不发 `input`（规范化请求分不出缺失与空数组）
        if let Some(obj) = result.as_object_mut() {
            obj.shift_remove("input");
        }
    }
    if let Some(key) = cache_key {
        result["prompt_cache_key"] = Value::String(key.to_string());
    }
    if is_codex_oauth {
        openai_responses_upstream::apply_codex_oauth_constraints(
            &mut result,
            include.as_ref(),
            codex_fast_mode,
        );
    }
    Ok(result)
}

/// OpenAI Responses 响应 → Anthropic Messages 响应
pub(crate) fn responses_response_to_anthropic(body: Value) -> Result<Value, ProxyError> {
    let response = openai_responses::OpenAiResponsesCodec::upstream().decode_response(body)?;
    anthropic::AnthropicCodec::default().encode_response(response)
}

/// OpenAI Responses SSE → Anthropic SSE
pub(crate) fn responses_stream_to_anthropic<E: std::error::Error + Send + 'static>(
    upstream: impl futures::Stream<Item = Result<bytes::Bytes, E>> + Send + 'static,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    stream::bridge_sse_block_stream(
        upstream,
        openai_responses::OpenAiResponsesCodec::upstream(),
        anthropic::AnthropicCodec::default(),
    )
}

fn gemini_shadow_session<'a>(
    store: Option<gemini::ShadowStoreRef<'a>>,
    provider_id: Option<&str>,
    session_id: Option<&str>,
) -> Option<gemini::ShadowSession<'a>> {
    match (store, provider_id, session_id) {
        (Some(store), Some(provider_id), Some(session_id)) => Some(gemini::ShadowSession {
            store,
            provider_id: provider_id.to_string(),
            session_id: session_id.to_string(),
        }),
        _ => None,
    }
}

/// Anthropic Messages 请求 → Gemini `generateContent` 请求（按会话回放影子存储）
pub(crate) fn anthropic_request_to_gemini(
    body: Value,
    shadow_store: Option<&crate::proxy::providers::gemini_shadow::GeminiShadowStore>,
    provider_id: Option<&str>,
    session_id: Option<&str>,
) -> Result<Value, ProxyError> {
    // Gemini 桥接拒绝非字符串 / 数组的 system（其它桥接忽略它）
    if body
        .get("system")
        .is_some_and(|system| !system.is_string() && !system.is_array())
    {
        return Err(ProxyError::TransformError(
            "Anthropic system must be a string or an array".to_string(),
        ));
    }
    let request = anthropic::AnthropicCodec::default().decode_request(body)?;
    let shadow = gemini_shadow_session(
        shadow_store.map(gemini::ShadowStoreRef::Borrowed),
        provider_id,
        session_id,
    );
    gemini::GeminiCodec::new(shadow, None).encode_request(request)
}

/// Gemini `GenerateContentResponse` → Anthropic Messages 响应（记录影子轮次）
pub(crate) fn gemini_response_to_anthropic(
    body: Value,
    shadow_store: Option<&crate::proxy::providers::gemini_shadow::GeminiShadowStore>,
    provider_id: Option<&str>,
    session_id: Option<&str>,
    tool_schema_hints: Option<&crate::proxy::providers::transform_gemini::AnthropicToolSchemaHints>,
) -> Result<Value, ProxyError> {
    let shadow = gemini_shadow_session(
        shadow_store.map(gemini::ShadowStoreRef::Borrowed),
        provider_id,
        session_id,
    );
    let codec = gemini::GeminiCodec::new(shadow, tool_schema_hints.map(std::borrow::Cow::Borrowed));
    let response = codec.decode_response(body)?;
    anthropic::AnthropicCodec::default().encode_response(response)
}

/// Gemini `streamGenerateContent?alt=sse` → Anthropic SSE（流结束时记录影子轮次）
pub(crate) fn gemini_stream_to_anthropic<E: std::error::Error + Send + 'static>(
    upstream: impl futures::Stream<Item = Result<bytes::Bytes, E>> + Send + 'static,
    shadow_store: Option<std::sync::Arc<crate::proxy::providers::gemini_shadow::GeminiShadowStore>>,
    provider_id: Option<String>,
    session_id: Option<String>,
    tool_schema_hints: Option<crate::proxy::providers::transform_gemini::AnthropicToolSchemaHints>,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    let shadow = gemini_shadow_session(
        shadow_store.map(gemini::ShadowStoreRef::Shared),
        provider_id.as_deref(),
        session_id.as_deref(),
    );
    stream::bridge_sse_block_stream(
        upstream,
        gemini::GeminiCodec::new(shadow, tool_schema_hints.map(std::borrow::Cow::Owned)),
        anthropic::AnthropicCodec::default(),
    )
}
