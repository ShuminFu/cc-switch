//! Protocol-neutral intermediate representation for the bridges (REF-04 step 2).
//!
//! A pairwise transform `A → B` becomes `B::encode(A::decode(x))`. Decoders
//! normalise everything that is a property of the *source* protocol (defaults,
//! dropped block types, the Claude Code billing header); encoders apply the
//! *target* protocol's rules (schema cleaning, o-series parameter names,
//! single-text collapsing, …).
//!
//! The IR intentionally models only what the migrated pair (Anthropic Messages
//! ↔ OpenAI Chat, non-streaming) needs. Scalar sampling parameters are carried
//! as raw JSON so values the target accepts but we do not interpret (e.g. a
//! string `temperature` some gateways tolerate) survive unchanged — the old
//! transforms cloned them verbatim too.

use serde_json::Value;

pub(crate) use super::super::bridge_common::{StopReason, TokenCounts};

/// One content block of a message.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ContentBlock {
    Text {
        text: String,
    },
    /// Base64 image. Decoders fill the protocol defaults (`image/png`, empty
    /// data) so encoders never need to.
    Image {
        media_type: String,
        data: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    /// `content` is the raw tool output: a string, structured JSON, or absent.
    ToolResult {
        tool_use_id: String,
        content: Option<Value>,
    },
    /// Reasoning text, with the upstream's opaque signature when it has one
    /// (Anthropic `signature`, or a Responses reasoning item wrapped by
    /// `reasoning_bridge`).
    Thinking {
        thinking: String,
        signature: Option<String>,
        /// The source protocol's block verbatim, when a target must carry it
        /// opaquely (Anthropic thinking is replayed to Codex as the
        /// `encrypted_content` of a Responses reasoning item).
        source: Option<Value>,
    },
    /// Encrypted / redacted reasoning whose text is not available. `data` is
    /// the opaque payload (empty when the source did not carry one).
    RedactedThinking {
        data: String,
        /// See `Thinking::source`.
        source: Option<Value>,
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

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Message {
    pub role: String,
    pub content: MessageContent,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tool {
    pub name: String,
    /// Raw description (`None` when absent; encoders decide how to render it).
    pub description: Option<Value>,
    pub input_schema: Value,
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

/// A chat-style generation request.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Request {
    pub model: Option<String>,
    /// System prompt segments, in order (empty segments already dropped).
    pub system: Vec<String>,
    pub messages: Vec<Message>,
    pub max_tokens: Option<Value>,
    pub temperature: Option<Value>,
    pub top_p: Option<Value>,
    pub stop_sequences: Option<Value>,
    pub stream: Option<Value>,
    /// Resolved regardless of model support; encoders gate on the model.
    pub reasoning_effort: Option<ReasoningEffort>,
    pub tools: Vec<Tool>,
    pub tool_choice: Option<ToolChoice>,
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
}

impl Usage {
    pub(crate) fn to_anthropic_json(&self) -> Value {
        match self {
            Usage::Counts(counts) => counts.to_anthropic_json(),
            Usage::AnthropicJson(value) => value.clone(),
        }
    }
}

/// A complete (non-streaming) model response.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Response {
    pub id: String,
    pub model: String,
    pub content: Vec<ContentBlock>,
    pub stop_reason: Option<StopReason>,
    pub usage: Usage,
}

/// The kind of content block a stream opens.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StreamBlock {
    Text,
    Thinking,
    /// `empty_input`: the start event carries an explicit `input: {}` (as
    /// Anthropic's own API does); arguments always follow as input-JSON
    /// deltas.
    ToolUse {
        id: String,
        name: String,
        empty_input: bool,
    },
    /// Encrypted reasoning; `data` is the opaque payload.
    RedactedThinking {
        data: String,
    },
}

/// One protocol-neutral streaming event (REF-04 stream IR).
///
/// Stream decoders (OpenAI Chat SSE, Gemini SSE) turn upstream chunks into
/// these; a target encoder (`anthropic::encode_stream_event`) frames them.
/// Usage payloads are already in the target's JSON shape because the
/// per-protocol cache-token accounting differs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StreamEvent {
    MessageStart {
        id: String,
        model: String,
        usage: Value,
    },
    BlockStart {
        index: u32,
        block: StreamBlock,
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
