//! Protocol-bridge IR and per-protocol codecs (REF-04 step 2).
//!
//! Migrated pairs (old transform kept only as a test oracle):
//! - Anthropic Messages request → OpenAI Chat request
//!   (`transform::anthropic_to_openai_with_reasoning_content`)
//! - OpenAI Chat response → Anthropic Messages response
//!   (`transform::openai_to_anthropic`)
//!
//! Every migration is gated by a byte-identical differential test against the
//! pre-IR implementation (`differential_tests.rs`, oracle in
//! `legacy_oracle.rs`). Streaming and the Responses/Gemini pairs still use the
//! point-to-point transforms.

pub(crate) mod anthropic;
pub(crate) mod ir;
pub(crate) mod openai_chat;
pub(crate) mod schema;

#[cfg(test)]
mod corpus;
#[cfg(test)]
mod differential_tests;
#[cfg(test)]
mod legacy_oracle;
#[cfg(test)]
mod legacy_streams;
