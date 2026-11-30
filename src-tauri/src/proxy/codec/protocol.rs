//! `ProtocolCodec`: every bridge is `client_codec ∘ upstream_codec` (CCS-201).
//!
//! Each wire protocol (Anthropic Messages, OpenAI Responses, OpenAI Chat,
//! Gemini) implements one codec that decodes its documents into the typed
//! canonical model ([`CanonicalRequest`] / [`CanonicalResponse`], Anthropic
//! vocabulary) and encodes the model back out. The canonical stream is
//! Anthropic SSE.
//!
//! Decoding is target-aware (`TargetCaps::target`, set by the bridges): the
//! Responses ⇄ Chat directions keep the source document as typed
//! [`SourceDocument`] extras instead of lifting it through the lossy (and
//! fallible) Anthropic pivot, because Codex tool namespaces, custom /
//! tool_search tools, reasoning config and Chat-only response fields have no
//! canonical form. Every other direction encodes from the typed model.

pub(crate) use super::model::{CanonicalRequest, CanonicalResponse, SourceDocument};
use super::stream::{
    chat_completion_from_collected, responses_object_from_collected, ChatStreamDecoder,
    ResponsesStreamDecoder, StreamCollector,
};
use super::tools::CodexToolContext;
use super::{chat, gemini, responses};
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::providers::gemini_shadow::GeminiShadowStore;
use crate::proxy::providers::{
    streaming, streaming_codex_anthropic, streaming_codex_chat, streaming_gemini,
    streaming_responses, transform_codex_anthropic, transform_codex_chat, transform_gemini,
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
    /// The protocol being encoded to (set by the `bridge_*` functions).
    pub target: Option<Protocol>,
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

    fn targets(&self, protocol: Protocol) -> bool {
        self.target == Some(protocol)
    }

    fn with_target(&self, target: &dyn ProtocolCodec) -> Self {
        Self {
            target: Some(target.protocol()),
            ..self.clone()
        }
    }
}

/// A canonical stream: the upstream SSE, lifted to Anthropic SSE when an
/// encoder consumes it (or consumed directly by the Chat → Responses stream).
pub(crate) struct CanonicalStream {
    pub source: Protocol,
    pub extras: ByteStream,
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

/// One wire protocol: `decode_*` produce the canonical model, `encode_*`
/// consume it; `lift_stream` turns this protocol's SSE into Anthropic SSE.
pub(crate) trait ProtocolCodec: Sync {
    fn protocol(&self) -> Protocol;

    fn decode_request(
        &self,
        body: Value,
        _caps: &TargetCaps,
    ) -> Result<CanonicalRequest, ProxyError> {
        drop(body);
        unsupported("decode a request", self.protocol())
    }

    fn decode_response(
        &self,
        body: Value,
        caps: &TargetCaps,
    ) -> Result<CanonicalResponse, ProxyError>;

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
    let caps = caps.with_target(upstream);
    upstream.encode_request(client.decode_request(body, &caps)?, &caps)
}

/// Upstream response → client response: `client.encode ∘ upstream.decode`.
pub(crate) fn bridge_response(
    upstream: &dyn ProtocolCodec,
    client: &dyn ProtocolCodec,
    body: Value,
    caps: &TargetCaps,
) -> Result<Value, ProxyError> {
    let caps = caps.with_target(client);
    client.encode_response(upstream.decode_response(body, &caps)?, &caps)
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

    fn decode_request(
        &self,
        body: Value,
        _caps: &TargetCaps,
    ) -> Result<CanonicalRequest, ProxyError> {
        Ok(CanonicalRequest::from_anthropic(body))
    }

    fn decode_response(
        &self,
        body: Value,
        _caps: &TargetCaps,
    ) -> Result<CanonicalResponse, ProxyError> {
        Ok(CanonicalResponse::from_anthropic(body))
    }

    fn encode_request(&self, r: CanonicalRequest, _caps: &TargetCaps) -> Result<Value, ProxyError> {
        Ok(r.to_anthropic())
    }

    fn encode_response(
        &self,
        r: CanonicalResponse,
        _caps: &TargetCaps,
    ) -> Result<Value, ProxyError> {
        Ok(r.to_anthropic())
    }

    fn encode_stream(
        &self,
        s: CanonicalStream,
        caps: &TargetCaps,
    ) -> Result<ByteStream, ProxyError> {
        s.into_canonical(caps)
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

    /// For a Chat upstream the request stays the source document (see the
    /// module docs); otherwise it is lifted to the canonical model.
    fn decode_request(
        &self,
        body: Value,
        caps: &TargetCaps,
    ) -> Result<CanonicalRequest, ProxyError> {
        if caps.targets(Protocol::Chat) {
            return Ok(SourceDocument::request(Protocol::Responses, body));
        }
        let anthropic = transform_codex_anthropic::responses_request_to_anthropic(
            body,
            caps.default_max_tokens,
        )?;
        Ok(CanonicalRequest::from_anthropic(anthropic))
    }

    fn decode_response(
        &self,
        body: Value,
        _caps: &TargetCaps,
    ) -> Result<CanonicalResponse, ProxyError> {
        responses::decode_response(&body)
    }

    fn encode_request(&self, r: CanonicalRequest, caps: &TargetCaps) -> Result<Value, ProxyError> {
        Ok(responses::encode_request(
            &r,
            caps.prompt_cache_key,
            caps.codex_oauth,
            caps.codex_fast_mode,
        ))
    }

    /// Chat completions take the direct path from their source document.
    fn encode_response(
        &self,
        r: CanonicalResponse,
        caps: &TargetCaps,
    ) -> Result<Value, ProxyError> {
        let tool_context = caps.tool_context();
        match r.source {
            Some(SourceDocument {
                protocol: Protocol::Chat,
                body,
            }) => {
                transform_codex_chat::chat_completion_to_response_with_context(body, &tool_context)
            }
            _ => responses::encode_response(&r, &tool_context),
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

    /// For a Responses client the completion stays the source document (Chat-only
    /// fields such as reasoning_content, refusal and legacy function_call).
    fn decode_response(
        &self,
        body: Value,
        caps: &TargetCaps,
    ) -> Result<CanonicalResponse, ProxyError> {
        if caps.targets(Protocol::Responses) {
            return Ok(SourceDocument::response(Protocol::Chat, body));
        }
        chat::decode_response(&body)
    }

    /// Responses requests take the direct path from their source document.
    fn encode_request(&self, r: CanonicalRequest, caps: &TargetCaps) -> Result<Value, ProxyError> {
        match r.source {
            Some(SourceDocument {
                protocol: Protocol::Responses,
                body,
            }) => transform_codex_chat::responses_to_chat_completions_with_reasoning(
                body,
                caps.chat_reasoning,
            ),
            _ => Ok(chat::encode_request(&r, caps.preserve_reasoning_content)),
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

    fn decode_response(
        &self,
        body: Value,
        caps: &TargetCaps,
    ) -> Result<CanonicalResponse, ProxyError> {
        let shadow = (caps.gemini_shadow, caps.provider_id, caps.session_id);
        gemini::decode_response(&body, shadow, caps.tool_schema_hints)
    }

    fn encode_request(&self, r: CanonicalRequest, caps: &TargetCaps) -> Result<Value, ProxyError> {
        gemini::encode_request(&r, caps.gemini_shadow, caps.provider_id, caps.session_id)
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
