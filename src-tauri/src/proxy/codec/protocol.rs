//! `ProtocolCodec`: every bridge is `client_codec ∘ upstream_codec` (CCS-201).
//!
//! Each wire protocol (Anthropic Messages, OpenAI Responses, OpenAI Chat,
//! Gemini) implements one codec that decodes its documents into the canonical
//! model and encodes the canonical model back out. The canonical vocabulary is
//! Anthropic Messages (the same choice as [`super::StopReason`] and
//! [`super::CanonicalUsage`]): a canonical request/response body is an
//! Anthropic-shaped document and the canonical stream is Anthropic SSE.
//!
//! Decoding is lazy. A non-Anthropic document keeps its original form as
//! `extras` passthrough and is lifted into the canonical form only when an
//! encoder asks for it, so an encoder with a direct path for a source whose
//! quirks the pivot would lose (Responses ⇄ Chat: Codex tool namespaces,
//! custom tools, reasoning fields) consumes the original instead. That keeps
//! every bridge byte-identical to the dedicated converters it is built from.

use super::stream::{
    chat_completion_from_collected, responses_object_from_collected, ChatStreamDecoder,
    ResponsesStreamDecoder, StreamCollector,
};
use super::tools::CodexToolContext;
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::providers::gemini_shadow::GeminiShadowStore;
use crate::proxy::providers::{
    streaming, streaming_codex_anthropic, streaming_codex_chat, streaming_gemini,
    streaming_responses, transform, transform_codex_anthropic, transform_codex_chat,
    transform_gemini, transform_responses,
};
use bytes::Bytes;
use futures::{Stream, StreamExt};
use serde_json::Value;
use std::pin::Pin;
use std::sync::Arc;

/// A wire protocol spoken by a client or an upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Protocol {
    Anthropic,
    Responses,
    Chat,
    Gemini,
}

/// An SSE byte stream with errors normalised to `io::Error`.
pub(crate) type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>;

/// Boxes an upstream byte stream (the error is carried by its message, which
/// is all the stream bridges ever render).
pub(crate) fn byte_stream<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> ByteStream {
    Box::pin(stream.map(|chunk| chunk.map_err(|e| std::io::Error::other(e.to_string()))))
}

/// Per-call options of the target side of a bridge (and the per-request
/// context some decoders need, such as Codex tool names or Gemini shadows).
#[derive(Default, Clone)]
pub(crate) struct TargetCaps<'a> {
    /// Chat: keep `reasoning_content` for providers that require it.
    pub preserve_reasoning_content: bool,
    /// Chat (from Responses): provider-declared reasoning capabilities.
    pub chat_reasoning: Option<&'a CodexChatReasoningConfig>,
    /// Responses: `prompt_cache_key`, Codex OAuth and fast-mode switches.
    pub prompt_cache_key: Option<&'a str>,
    pub codex_oauth: bool,
    pub codex_fast_mode: bool,
    /// Anthropic (from Responses): `max_tokens` when the request has none.
    pub default_max_tokens: u64,
    /// Responses client: original Codex tool names.
    pub tool_context: Option<&'a CodexToolContext>,
    /// Gemini: thought-signature shadow store (borrowed for documents,
    /// shared for streams), its scope, and Anthropic tool schema hints.
    pub gemini_shadow: Option<&'a GeminiShadowStore>,
    pub gemini_shadow_stream: Option<Arc<GeminiShadowStore>>,
    pub provider_id: Option<&'a str>,
    pub session_id: Option<&'a str>,
    pub tool_schema_hints: Option<&'a transform_gemini::AnthropicToolSchemaHints>,
}

impl TargetCaps<'_> {
    fn tool_context(&self) -> CodexToolContext {
        self.tool_context.cloned().unwrap_or_default()
    }
}

/// A canonical request. `extras` holds the source document until it is
/// lifted into the canonical (Anthropic Messages) form.
pub(crate) struct CanonicalRequest {
    pub source: Protocol,
    pub extras: Value,
}

/// A canonical non-stream response, lazy like [`CanonicalRequest`].
pub(crate) struct CanonicalResponse {
    pub source: Protocol,
    pub extras: Value,
}

/// A canonical stream (Anthropic SSE once lifted), lazy like [`CanonicalRequest`].
pub(crate) struct CanonicalStream {
    pub source: Protocol,
    pub extras: ByteStream,
}

impl CanonicalRequest {
    /// The canonical (Anthropic Messages) request body.
    pub(crate) fn into_canonical(self, caps: &TargetCaps) -> Result<Value, ProxyError> {
        codec(self.source).lift_request(self.extras, caps)
    }
}

impl CanonicalResponse {
    /// The canonical (Anthropic Messages) response body.
    pub(crate) fn into_canonical(self, caps: &TargetCaps) -> Result<Value, ProxyError> {
        codec(self.source).lift_response(self.extras, caps)
    }
}

impl CanonicalStream {
    /// The canonical (Anthropic SSE) stream.
    pub(crate) fn into_canonical(self, caps: &TargetCaps) -> Result<ByteStream, ProxyError> {
        codec(self.source).lift_stream(self.extras, caps)
    }
}

fn unsupported<T>(what: &str, protocol: Protocol) -> Result<T, ProxyError> {
    Err(ProxyError::TransformError(format!(
        "{protocol:?} codec cannot {what}"
    )))
}

/// One wire protocol. `decode_*` produce canonical documents, `encode_*`
/// consume them; `lift_*` turn this protocol's own documents into the
/// canonical form (what a lazy canonical value calls when it is consumed).
pub(crate) trait ProtocolCodec: Sync {
    fn protocol(&self) -> Protocol;

    fn decode_request(&self, body: Value) -> Result<CanonicalRequest, ProxyError> {
        Ok(CanonicalRequest {
            source: self.protocol(),
            extras: body,
        })
    }

    fn decode_response(&self, body: Value) -> Result<CanonicalResponse, ProxyError> {
        Ok(CanonicalResponse {
            source: self.protocol(),
            extras: body,
        })
    }

    fn decode_stream(&self, stream: ByteStream) -> CanonicalStream {
        CanonicalStream {
            source: self.protocol(),
            extras: stream,
        }
    }

    fn encode_request(&self, r: CanonicalRequest, caps: &TargetCaps) -> Result<Value, ProxyError>;

    fn encode_response(&self, r: CanonicalResponse, caps: &TargetCaps)
        -> Result<Value, ProxyError>;

    fn encode_stream(
        &self,
        s: CanonicalStream,
        caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError>;

    fn lift_request(&self, body: Value, _caps: &TargetCaps) -> Result<Value, ProxyError> {
        drop(body);
        unsupported("decode a request", self.protocol())
    }

    fn lift_response(&self, body: Value, caps: &TargetCaps) -> Result<Value, ProxyError>;

    fn lift_stream(&self, stream: ByteStream, caps: &TargetCaps) -> Result<ByteStream, ProxyError>;

    /// Non-stream aggregation of an SSE body in this protocol into one
    /// response document of this protocol (stream decoder + collector).
    fn collect_sse(&self, body: &str) -> Result<Value, ProxyError>;
}

/// The codec of `protocol`.
pub(crate) fn codec(protocol: Protocol) -> &'static dyn ProtocolCodec {
    match protocol {
        Protocol::Anthropic => &AnthropicCodec,
        Protocol::Responses => &ResponsesCodec,
        Protocol::Chat => &ChatCodec,
        Protocol::Gemini => &GeminiCodec,
    }
}

/// Client request → upstream request: `upstream.encode ∘ client.decode`.
pub(crate) fn bridge_request(
    client: &dyn ProtocolCodec,
    upstream: &dyn ProtocolCodec,
    body: Value,
    caps: &TargetCaps,
) -> Result<Value, ProxyError> {
    upstream.encode_request(client.decode_request(body)?, caps)
}

/// Upstream response → client response: `client.encode ∘ upstream.decode`.
pub(crate) fn bridge_response(
    upstream: &dyn ProtocolCodec,
    client: &dyn ProtocolCodec,
    body: Value,
    caps: &TargetCaps,
) -> Result<Value, ProxyError> {
    client.encode_response(upstream.decode_response(body)?, caps)
}

/// Upstream SSE → client SSE: `client.encode ∘ upstream.decode`.
pub(crate) fn bridge_stream(
    upstream: &dyn ProtocolCodec,
    client: &dyn ProtocolCodec,
    stream: ByteStream,
    caps: &TargetCaps,
) -> Result<ByteStream, ProxyError> {
    client.encode_stream(upstream.decode_stream(stream), caps)
}

// ---------------------------------------------------------------------------
// Anthropic Messages (the canonical vocabulary: lifting is the identity)
// ---------------------------------------------------------------------------

pub(crate) struct AnthropicCodec;

impl ProtocolCodec for AnthropicCodec {
    fn protocol(&self) -> Protocol {
        Protocol::Anthropic
    }

    fn encode_request(&self, r: CanonicalRequest, caps: &TargetCaps) -> Result<Value, ProxyError> {
        r.into_canonical(caps)
    }

    fn encode_response(
        &self,
        r: CanonicalResponse,
        caps: &TargetCaps,
    ) -> Result<Value, ProxyError> {
        r.into_canonical(caps)
    }

    fn encode_stream(
        &self,
        s: CanonicalStream,
        caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError> {
        s.into_canonical(caps)
    }

    fn lift_request(&self, body: Value, _caps: &TargetCaps) -> Result<Value, ProxyError> {
        Ok(body)
    }

    fn lift_response(&self, body: Value, _caps: &TargetCaps) -> Result<Value, ProxyError> {
        Ok(body)
    }

    fn lift_stream(
        &self,
        stream: ByteStream,
        _caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError> {
        Ok(stream)
    }

    fn collect_sse(&self, body: &str) -> Result<Value, ProxyError> {
        super::anthropic_sse::collect_message(body)
    }
}

// ---------------------------------------------------------------------------
// OpenAI Responses
// ---------------------------------------------------------------------------

pub(crate) struct ResponsesCodec;

impl ProtocolCodec for ResponsesCodec {
    fn protocol(&self) -> Protocol {
        Protocol::Responses
    }

    fn encode_request(&self, r: CanonicalRequest, caps: &TargetCaps) -> Result<Value, ProxyError> {
        transform_responses::anthropic_to_responses(
            r.into_canonical(caps)?,
            caps.prompt_cache_key,
            caps.codex_oauth,
            caps.codex_fast_mode,
        )
    }

    /// Chat completions take the direct path: the Anthropic pivot would lose
    /// Chat-only fields (reasoning_content, refusal, legacy function_call).
    fn encode_response(
        &self,
        r: CanonicalResponse,
        caps: &TargetCaps,
    ) -> Result<Value, ProxyError> {
        let tool_context = caps.tool_context();
        match r.source {
            Protocol::Chat => transform_codex_chat::chat_completion_to_response_with_context(
                r.extras,
                &tool_context,
            ),
            _ => transform_codex_anthropic::anthropic_response_to_responses_with_context(
                r.into_canonical(caps)?,
                &tool_context,
            ),
        }
    }

    fn encode_stream(
        &self,
        s: CanonicalStream,
        caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError> {
        let tool_context = caps.tool_context();
        Ok(match s.source {
            Protocol::Chat => Box::pin(
                streaming_codex_chat::create_responses_sse_stream_from_chat_with_context(
                    s.extras,
                    tool_context,
                ),
            ),
            _ => Box::pin(
                streaming_codex_anthropic::create_responses_sse_stream_from_anthropic_with_context(
                    s.into_canonical(caps)?,
                    tool_context,
                ),
            ),
        })
    }

    fn lift_request(&self, body: Value, caps: &TargetCaps) -> Result<Value, ProxyError> {
        transform_codex_anthropic::responses_request_to_anthropic(body, caps.default_max_tokens)
    }

    fn lift_response(&self, body: Value, _caps: &TargetCaps) -> Result<Value, ProxyError> {
        transform_responses::responses_to_anthropic(body)
    }

    fn lift_stream(
        &self,
        stream: ByteStream,
        _caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError> {
        Ok(Box::pin(
            streaming_responses::create_anthropic_sse_stream_from_responses(stream),
        ))
    }

    fn collect_sse(&self, body: &str) -> Result<Value, ProxyError> {
        StreamCollector::collect(&mut ResponsesStreamDecoder::default(), body)
            .and_then(responses_object_from_collected)
    }
}

// ---------------------------------------------------------------------------
// OpenAI Chat Completions
// ---------------------------------------------------------------------------

pub(crate) struct ChatCodec;

impl ProtocolCodec for ChatCodec {
    fn protocol(&self) -> Protocol {
        Protocol::Chat
    }

    /// Responses requests take the direct path: Codex tool namespaces,
    /// custom/tool_search tools and reasoning config have no canonical form.
    fn encode_request(&self, r: CanonicalRequest, caps: &TargetCaps) -> Result<Value, ProxyError> {
        match r.source {
            Protocol::Responses => {
                transform_codex_chat::responses_to_chat_completions_with_reasoning(
                    r.extras,
                    caps.chat_reasoning,
                )
            }
            _ => transform::anthropic_to_openai_with_reasoning_content(
                r.into_canonical(caps)?,
                caps.preserve_reasoning_content,
            ),
        }
    }

    fn encode_response(
        &self,
        r: CanonicalResponse,
        _caps: &TargetCaps,
    ) -> Result<Value, ProxyError> {
        drop(r);
        unsupported("encode a response", Protocol::Chat)
    }

    fn encode_stream(
        &self,
        s: CanonicalStream,
        _caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError> {
        drop(s);
        unsupported("encode a stream", Protocol::Chat)
    }

    fn lift_response(&self, body: Value, _caps: &TargetCaps) -> Result<Value, ProxyError> {
        transform::openai_to_anthropic(body)
    }

    fn lift_stream(
        &self,
        stream: ByteStream,
        _caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError> {
        Ok(Box::pin(streaming::create_anthropic_sse_stream(stream)))
    }

    fn collect_sse(&self, body: &str) -> Result<Value, ProxyError> {
        StreamCollector::collect(&mut ChatStreamDecoder, body)
            .and_then(chat_completion_from_collected)
    }
}

// ---------------------------------------------------------------------------
// Gemini
// ---------------------------------------------------------------------------

pub(crate) struct GeminiCodec;

impl ProtocolCodec for GeminiCodec {
    fn protocol(&self) -> Protocol {
        Protocol::Gemini
    }

    fn encode_request(&self, r: CanonicalRequest, caps: &TargetCaps) -> Result<Value, ProxyError> {
        transform_gemini::anthropic_to_gemini_with_shadow(
            r.into_canonical(caps)?,
            caps.gemini_shadow,
            caps.provider_id,
            caps.session_id,
        )
    }

    fn encode_response(
        &self,
        r: CanonicalResponse,
        _caps: &TargetCaps,
    ) -> Result<Value, ProxyError> {
        drop(r);
        unsupported("encode a response", Protocol::Gemini)
    }

    fn encode_stream(
        &self,
        s: CanonicalStream,
        _caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError> {
        drop(s);
        unsupported("encode a stream", Protocol::Gemini)
    }

    fn lift_response(&self, body: Value, caps: &TargetCaps) -> Result<Value, ProxyError> {
        transform_gemini::gemini_to_anthropic_with_shadow_and_hints(
            body,
            caps.gemini_shadow,
            caps.provider_id,
            caps.session_id,
            caps.tool_schema_hints,
        )
    }

    fn lift_stream(&self, stream: ByteStream, caps: &TargetCaps) -> Result<ByteStream, ProxyError> {
        Ok(Box::pin(
            streaming_gemini::create_anthropic_sse_stream_from_gemini(
                stream,
                caps.gemini_shadow_stream.clone(),
                caps.provider_id.map(str::to_string),
                caps.session_id.map(str::to_string),
                caps.tool_schema_hints.cloned(),
            ),
        ))
    }

    fn collect_sse(&self, _body: &str) -> Result<Value, ProxyError> {
        unsupported("aggregate an SSE body", Protocol::Gemini)
    }
}
