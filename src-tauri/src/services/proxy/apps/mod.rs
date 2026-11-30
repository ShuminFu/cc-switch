//! Per-app takeover implementations: one module per takeover-capable app.

mod claude;
mod codex;
mod gemini;
mod grok;

pub(crate) use claude::ClaudeLive;
pub(crate) use codex::CodexLive;
pub(crate) use gemini::GeminiLive;
pub(crate) use grok::GrokLive;
