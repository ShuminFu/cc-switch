//! Protocol-bridge IR and per-protocol codecs (REF-04).
//!
//! Every pairwise transform is `encode_B(decode_A(x))` over [`ir`]:
//!
//! | source → IR | IR → target | used by |
//! | --- | --- | --- |
//! | `anthropic::decode_request` | `openai_chat::encode_request` | `transform::anthropic_to_openai*` |
//! | `anthropic::decode_request` | `openai_responses::encode_request` | `transform_responses::anthropic_to_responses` |
//! | `anthropic::decode_request` | `gemini::encode_request` (+ shadow replay) | `transform_gemini::anthropic_to_gemini_with_shadow` |
//! | `openai_responses::decode_request` | `openai_chat::encode_codex_request` | `transform_codex_chat::responses_to_chat_completions*` |
//! | `openai_responses::decode_request` | `anthropic::encode_request` | `transform_codex_anthropic::responses_request_to_anthropic` |
//! | `openai_chat::decode_response` | `anthropic::encode_response` / `openai_responses::encode_response` | `transform::openai_to_anthropic`, `transform_codex_chat::chat_completion_to_response*` |
//! | `openai_responses::decode_response` | `anthropic::encode_response` | `transform_responses::responses_to_anthropic` |
//! | `gemini::decode_response` | `anthropic::encode_response` | `transform_gemini::gemini_to_anthropic*` |
//! | `anthropic::decode_response` | `openai_responses::encode_response` | `transform_codex_anthropic::anthropic_response_to_responses*` |
//!
//! Streams: every SSE converter is a decoder emitting [`ir::StreamEvent`]s
//! plus a target encoder:
//!
//! | decoder | encoder |
//! | --- | --- |
//! | OpenAI Chat SSE (`streaming.rs`), Responses SSE (`streaming_responses.rs`), Gemini SSE (`streaming_gemini.rs`) | [`anthropic::encode_stream_event`] (framing: `crate::proxy::sse::Codec`) |
//! | OpenAI Chat SSE, Codex reading (`streaming_codex_chat.rs`), Anthropic SSE (`streaming_codex_anthropic.rs`) | [`openai_responses_stream::StreamEncoder`] |
//!
//! Shared by every pair: the stop-reason table (`bridge_common::StopReason`,
//! Anthropic / OpenAI Chat / Responses / Gemini) and the tool-schema cleaner
//! ([`schema`]).
//!
//! Where two bridges into the same protocol have always differed on wire
//! details (e.g. how a Chat response's reasoning is read for Anthropic vs
//! Codex clients, Responses item-id formats), the difference is an explicit,
//! documented option of the codec, not a second converter.
//!
//! Every change is gated by byte-identical differential tests: the
//! hand-written corpus in `differential_tests.rs` and the generated corpus in
//! `corpus.rs` (oracles: `legacy_oracle.rs`, `tests/fixtures/bridge/legacy_streams/`, and outputs
//! recorded from the point-to-point code before each migration).

pub(crate) mod anthropic;
pub(crate) mod gemini;
pub(crate) mod ir;
pub(crate) mod openai_chat;
pub(crate) mod openai_responses;
pub(crate) mod openai_responses_stream;
pub(crate) mod schema;
pub(crate) mod stream_fold;

#[cfg(test)]
mod corpus;
#[cfg(test)]
mod differential_tests;
#[cfg(test)]
mod legacy_oracle;
#[cfg(test)]
#[allow(dead_code, clippy::all)]
// Justified: verbatim pre-refactor oracle code, kept unedited on purpose. It
// is a frozen test fixture, so it lives with the corpus it checks (outside
// `src/proxy` and its REF-20 line limit: a verbatim copy cannot be split).
#[path = "../../../../tests/fixtures/bridge/legacy_streams/mod.rs"]
mod legacy_streams;
#[cfg(test)]
mod recorded_corpus;
