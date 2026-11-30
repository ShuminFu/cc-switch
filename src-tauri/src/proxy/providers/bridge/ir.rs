//! Protocol-neutral intermediate representation for the bridges (REF-04).
//!
//! A pairwise transform `A → B` becomes `B::encode(A::decode(x))`. Decoders
//! normalise everything that is a property of the *source* protocol (defaults,
//! dropped block types, the Claude Code billing header); encoders apply the
//! *target* protocol's rules (schema cleaning, o-series parameter names,
//! single-text collapsing, …).
//!
//! Scalar sampling parameters are carried as raw JSON so values the target
//! accepts but we do not interpret (e.g. a string `temperature` some gateways
//! tolerate) survive unchanged — the old transforms cloned them verbatim too.
//!
//! Some state only matters to one bridge but must survive the round trip for
//! the output to stay byte-identical with the established wire format (Codex
//! tool namespaces and custom tools, per-tool-call reasoning, Responses item
//! ids, …). It is carried in typed extension fields (`ToolCallExt`,
//! `MessageMeta`, `Request::codex_tools`, `Request::extra`) rather than as
//! source JSON, so encoders never parse another protocol's wire format.

use serde_json::{Map, Value};

pub(crate) use super::super::bridge_common::{StopReason, TokenCounts};
use crate::proxy::providers::transform_codex_chat::CodexToolContext;

/// A media source (image or document), as far as the source protocol told us.
///
/// Fields are kept optional so each target can apply its own defaults and
/// validity rules (OpenAI Chat defaults the media type, Gemini rejects
/// non-base64 sources, Responses drops empty data, …).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct MediaSource {
    /// Source kind: `base64`, `url`, or anything else the client sent
    /// (`None`: not stated).
    pub kind: Option<String>,
    pub media_type: Option<String>,
    pub data: Option<String>,
    pub url: Option<String>,
    /// OpenAI Responses only: the `image_url` value / `input_file` part as
    /// sent, which OpenAI Chat forwards verbatim (it accepts the same shapes).
    pub openai_part: Option<Value>,
}

/// Which kind of tool call a `ToolUse` block is (Codex distinguishes them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ToolCallKind {
    #[default]
    Function,
    /// Freeform tool taking a raw string (`custom_tool_call`).
    Custom,
    /// Codex client-side tool search (`tool_search_call`).
    ToolSearch,
}

/// Per-tool-call state beyond id / name / input.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ToolCallExt {
    pub kind: ToolCallKind,
    /// Arguments exactly as the source sent them (an OpenAI arguments
    /// string, or a Responses `arguments` value), when the target must
    /// re-serialize them itself instead of using the parsed `input`.
    pub raw_arguments: Option<Value>,
    /// The client-facing tool name before Codex namespace flattening
    /// (`name` holds the flat upstream name).
    pub original_name: Option<String>,
    /// Responses item `status` (`incomplete` calls are dropped by targets
    /// that cannot replay a partial call).
    pub status: Option<String>,
    /// Reasoning attached to this call (OpenAI-compatible thinking models
    /// require it to be replayed with the call).
    pub reasoning: Option<String>,
}

/// Which Responses item a tool result came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ToolOutputKind {
    #[default]
    Function,
    Custom,
    ToolSearch,
}

/// One content block of a message.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ContentBlock {
    Text {
        text: String,
    },
    /// A text part tagged with the generic `text` type rather than the
    /// source protocol's own part type (Responses `input_text` /
    /// `output_text`). Targets that only accept the canonical types skip it.
    GenericText {
        text: String,
    },
    /// A refusal. Protocols without a refusal part render it as text.
    Refusal {
        text: String,
    },
    /// `source` is `None` when the block carried no source at all.
    Image {
        source: Option<MediaSource>,
    },
    Document {
        source: Option<MediaSource>,
        /// `title` (or `filename`).
        title: Option<String>,
    },
    /// OpenAI audio input, passed through opaquely (`input_audio` object).
    Audio {
        input_audio: Value,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
        call: ToolCallExt,
    },
    /// `content` is the raw tool output: a string, structured JSON, or absent.
    ToolResult {
        tool_use_id: String,
        content: Option<Value>,
        is_error: bool,
        /// The output decoded into blocks when it was a list of parts, each
        /// with the part as sent (targets that cannot carry a block fall
        /// back to serializing the part as text).
        blocks: Option<Vec<(ContentBlock, Value)>>,
        kind: ToolOutputKind,
        /// Responses custom / tool-search outputs: the whole item, which
        /// OpenAI Chat forwards as the tool message text.
        item: Option<Value>,
    },
    /// Reasoning text, with the upstream's opaque signature when it has one
    /// (Anthropic `signature`, or a Responses reasoning item wrapped by
    /// `reasoning_bridge`).
    Thinking {
        thinking: String,
        signature: Option<String>,
        /// The source protocol's block verbatim, when a target must carry it
        /// opaquely (Anthropic thinking is replayed to Codex as the
        /// `encrypted_content` of a Responses reasoning item, and restored
        /// from it).
        source: Option<Value>,
    },
    /// Encrypted / redacted reasoning whose text is not available. `data` is
    /// the opaque payload (empty when the source did not carry one).
    RedactedThinking {
        data: String,
        /// See `Thinking::source`.
        source: Option<Value>,
    },
    /// A block the decoder does not model (only kept inside tool results).
    Unknown {
        raw: Value,
    },
}

/// A message's content as the source protocol sent it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MessageContent {
    /// `content` key absent.
    Missing,
    /// Plain string content.
    Text(String),
    /// Structured content blocks (unknown block types already dropped).
    Blocks(Vec<ContentBlock>),
    /// Any other JSON shape (object, number, null, …); passed through verbatim.
    Opaque(Value),
}

/// Message-level state some sources carry.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct MessageMeta {
    /// The source item had no role (`role` then holds the default).
    pub role_missing: bool,
    /// Responses: a bare content item (`input_text`, `input_image`, …) in
    /// `input` rather than a message.
    pub bare: bool,
    /// Responses: reasoning carried on the item itself (`reasoning_content`,
    /// `reasoning`, `reasoning_details`).
    pub reasoning: Option<String>,
    /// Anthropic `system`-role messages: the `text` of every block, whatever
    /// its type (Gemini folds them into the system instruction).
    pub system_texts: Option<Vec<String>>,
}

/// One message. Sources with a flat item list (OpenAI Responses `input`)
/// produce one message per item; targets regroup them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Message {
    pub role: String,
    pub content: MessageContent,
    pub meta: MessageMeta,
}

impl Message {
    pub(crate) fn new(role: impl Into<String>, content: MessageContent) -> Self {
        Self {
            role: role.into(),
            content,
            meta: MessageMeta::default(),
        }
    }

    /// The blocks of a structured message (empty for other content shapes).
    pub(crate) fn blocks(&self) -> &[ContentBlock] {
        match &self.content {
            MessageContent::Blocks(blocks) => blocks,
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tool {
    pub name: String,
    /// Raw description (`None` when absent; encoders decide how to render it).
    pub description: Option<Value>,
    pub input_schema: Value,
    /// Raw `strict` flag, when the source has one.
    pub strict: Option<Value>,
    /// The tool's OpenAI Chat definition, when the source already has one
    /// (Codex tools flattened by `CodexToolContext`).
    pub chat_definition: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToolChoice {
    Auto,
    /// Model must call some tool (Anthropic `any`, OpenAI `required`).
    Any,
    None,
    /// Force one named tool.
    Tool {
        name: String,
    },
    /// A shape we do not understand; forwarded verbatim.
    Passthrough(Value),
}

/// Reasoning effort requested by the client, already resolved to the OpenAI
/// vocabulary (`low` / `medium` / `high` / `xhigh`).
pub(crate) type ReasoningEffort = &'static str;

/// The system prompt as the source sent it (some targets keep the Claude Code
/// billing header or reject invalid shapes, so the stripped `Request::system`
/// is not enough).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum SystemSource {
    #[default]
    Absent,
    Text(String),
    /// The `text` of every block that has one (empty ones included).
    Blocks(Vec<String>),
    /// Neither a string nor an array.
    Invalid,
}

/// The JSON shape of a Responses `input`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum InputShape {
    #[default]
    Absent,
    String,
    Array,
    Object,
    Other,
}

/// A chat-style generation request.
#[derive(Debug, Clone, Default)]
pub(crate) struct Request {
    pub model: Option<String>,
    /// System prompt segments, in order (billing header stripped, empty
    /// segments dropped).
    pub system: Vec<String>,
    pub system_source: SystemSource,
    pub messages: Vec<Message>,
    pub max_tokens: Option<Value>,
    pub temperature: Option<Value>,
    pub top_p: Option<Value>,
    pub stop_sequences: Option<Value>,
    pub stream: Option<Value>,
    /// Resolved regardless of model support; encoders gate on the model.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// OpenAI Responses `reasoning` object as sent (`Some(Null)` for an
    /// explicit `null`).
    pub reasoning: Option<Value>,
    pub tools: Vec<Tool>,
    pub tool_choice: Option<ToolChoice>,
    /// `tool_choice` was a bare string (`"any"`), not an object.
    pub tool_choice_shorthand: bool,
    /// Codex tool table (namespaces, custom tools, tool search) of a
    /// Responses request: upstream flat names ↔ Codex tool specs.
    pub codex_tools: Option<CodexToolContext>,
    pub include: Option<Value>,
    pub input_shape: InputShape,
    /// Other request parameters forwarded verbatim, in source order.
    pub extra: Map<String, Value>,
}

/// Token usage of a response.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Usage {
    /// Disjoint token buckets; encoders render them in the target shape.
    Counts(TokenCounts),
    /// Already rendered in the Anthropic shape by the decoder, for protocols
    /// whose usage carries more than the four buckets (the Responses decoder
    /// copies direct cache fields verbatim and passes the `cache_creation`
    /// breakdown through, see `build_anthropic_usage_from_responses`).
    AnthropicJson(Value),
    /// OpenAI Chat usage: the buckets, plus the upstream object for targets
    /// that keep its totals and detail objects verbatim (Responses).
    OpenAiChat {
        counts: TokenCounts,
        raw: Option<Value>,
    },
}

impl Usage {
    pub(crate) fn to_anthropic_json(&self) -> Value {
        match self {
            Usage::Counts(counts) | Usage::OpenAiChat { counts, .. } => counts.to_anthropic_json(),
            Usage::AnthropicJson(value) => value.clone(),
        }
    }
}

/// How Responses output item ids are formed. Codex persists them, so each
/// bridge keeps the format it has always used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum OutputItemIds {
    /// `{response}_msg_{n}` / `rs_{response}_{n}` (one per output index).
    #[default]
    Indexed,
    /// `{response}_msg` / `rs_{response}` (sources with a single message).
    PerResponse,
}

/// A complete (non-streaming) model response.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Response {
    /// `None`: the source had no (usable) id.
    pub id: Option<String>,
    pub model: String,
    /// Creation time (Unix seconds), when the source reports one.
    pub created_at: Option<u64>,
    pub content: Vec<ContentBlock>,
    pub stop_reason: Option<StopReason>,
    pub usage: Usage,
    pub output_item_ids: OutputItemIds,
}

/// The kind of content block a stream opens.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StreamBlock {
    Text,
    /// `source`: the source protocol's start block verbatim, when a target
    /// must carry the finished block opaquely (see `ContentBlock::Thinking`).
    Thinking {
        source: Option<Value>,
    },
    /// `empty_input`: the start event carries an explicit `input: {}` (as
    /// Anthropic's own API does); arguments always follow as input-JSON
    /// deltas.
    ToolUse {
        id: String,
        name: String,
        empty_input: bool,
        /// Per-call state known when the call opens (its reasoning).
        call: ToolCallExt,
    },
    /// Encrypted reasoning; `data` is the opaque payload.
    RedactedThinking {
        data: String,
        source: Option<Value>,
    },
}

/// One protocol-neutral streaming event (REF-04 stream IR).
///
/// Stream decoders (OpenAI Chat SSE, Responses SSE, Gemini SSE, Anthropic
/// SSE) turn upstream chunks into these; a target encoder
/// (`anthropic::encode_stream_event`, `openai_responses::StreamEncoder`)
/// frames them. Usage payloads are already in the target's JSON shape
/// because the per-protocol cache-token accounting differs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StreamEvent {
    /// Starts the message. Targets that start lazily (Responses) treat a
    /// repeated start as a no-op and ignore empty fields.
    MessageStart {
        id: String,
        model: String,
        usage: Value,
    },
    /// Message metadata learned mid-stream (OpenAI Chat repeats id / model /
    /// created on every chunk and may report usage at any point). Produces no
    /// output by itself.
    MessageUpdate {
        id: Option<String>,
        /// Only non-empty models are reported.
        model: Option<String>,
        created_at: Option<u64>,
        usage: Option<Value>,
    },
    BlockStart {
        index: u32,
        block: StreamBlock,
    },
    /// Content the source put on the block's start event itself (a
    /// prefilled text / thinking); it is part of the block but no delta is
    /// streamed for it.
    BlockPrefill {
        index: u32,
        text: String,
    },
    TextDelta {
        index: u32,
        text: String,
    },
    ThinkingDelta {
        index: u32,
        thinking: String,
    },
    InputJsonDelta {
        index: u32,
        partial_json: String,
    },
    /// The signature of a thinking block (sent after its text).
    SignatureDelta {
        index: u32,
        signature: String,
    },
    /// The final, normalized arguments of a tool call (sent before its
    /// `BlockStop` by decoders whose targets need the complete arguments),
    /// with the call's reasoning at that point. `incomplete`: the stream
    /// was cut off before the call finished.
    ToolCallDone {
        index: u32,
        arguments: String,
        reasoning: Option<String>,
        incomplete: bool,
    },
    BlockStop {
        index: u32,
    },
    MessageDelta {
        stop_reason: Option<StopReason>,
        usage: Value,
    },
    MessageStop,
    Error {
        error_type: String,
        message: String,
    },
}
