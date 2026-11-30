//! Protocol-bridge IR and per-protocol codecs (REF-04).
//!
//! Through the IR (old code kept only as a test oracle):
//! - Anthropic Messages request → OpenAI Chat request
//!   (`transform::anthropic_to_openai_with_reasoning_content`)
//! - OpenAI Chat response → Anthropic Messages response
//!   (`transform::openai_to_anthropic`)
//! - OpenAI Chat SSE → Anthropic SSE and Gemini SSE → Anthropic SSE: the
//!   stream decoders emit [`ir::StreamEvent`]s, encoded by
//!   [`anthropic::encode_stream_event`]; framing uses the shared
//!   `crate::proxy::sse::Codec` (also used by the Responses stream).
//!
//! Shared by every pair: the stop-reason table (`bridge_common::StopReason`,
//! Anthropic / OpenAI Chat / Responses / Gemini) and the tool-schema cleaner
//! ([`schema`]).
//!
//! Not yet through the IR: the Responses SSE converter's event handling (it
//! still builds Anthropic JSON directly) and the non-streaming Responses /
//! Gemini bodies, which keep their point-to-point transforms.
//!
//! Every change is gated by byte-identical differential tests: the
//! hand-written corpus in `differential_tests.rs` and the 589-case generated
//! corpus in `corpus.rs` (oracles: `legacy_oracle.rs`, `legacy_streams/`).

pub(crate) mod anthropic;
pub(crate) mod gemini;
pub(crate) mod ir;
pub(crate) mod openai_chat;
pub(crate) mod openai_responses;
pub(crate) mod schema;

#[cfg(test)]
mod corpus;
#[cfg(test)]
mod differential_tests;
#[cfg(test)]
mod legacy_oracle;
#[cfg(test)]
mod legacy_streams;
