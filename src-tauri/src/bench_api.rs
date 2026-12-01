//! DX-05: hot paths exposed to the criterion benches in `benches/` only
//! (`cargo bench --features bench`). Not part of the app's API.

pub use crate::proxy::handler_config::claude_stream_usage_event_filter;
pub use crate::proxy::handler_context::StreamingTimeoutConfig;
pub use crate::proxy::providers::streaming::{
    create_anthropic_sse_stream, create_anthropic_sse_stream_with_usage,
};
// NX-01: passthrough vs converted streaming overhead (benches/sse_overhead.rs).
pub use crate::proxy::response_processor::SseUsageCollector;
// CA-17: the Responses and Gemini converters, fed usage like the chat one.
pub use crate::proxy::providers::converter_usage::feed_converter_usage;
pub use crate::proxy::providers::streaming_responses::create_anthropic_sse_stream_from_responses;

/// The Gemini → Anthropic converter without shadow store or tool hints.
pub fn gemini_to_anthropic_sse_stream(
    stream: impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    crate::proxy::providers::streaming_gemini::create_anthropic_sse_stream_from_gemini(
        stream, None, None, None, None,
    )
}

/// RT-08: secret scan of a request body's prompt (benches/secret_scan.rs).
pub use crate::proxy::secret_scan::scan_body as secret_scan_body;

/// The proxy's logged SSE passthrough without a connection guard.
pub fn logged_passthrough_stream(
    stream: impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
    usage_collector: Option<SseUsageCollector>,
    timeout_config: StreamingTimeoutConfig,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    crate::proxy::response_processor::create_logged_passthrough_stream(
        stream,
        "bench",
        usage_collector,
        timeout_config,
        None,
    )
}
pub use crate::proxy::providers::transform::{
    anthropic_to_openai_with_reasoning_content, openai_to_anthropic,
};
pub use crate::proxy::providers::transform_codex_anthropic::anthropic_sse_to_message_value;
pub use crate::proxy::providers::transform_responses::{
    anthropic_to_responses, responses_to_anthropic,
};
pub use crate::session_manager::scan_sessions;
// UX-11 / UX-12 performance budgets (benches/sessions.rs).
pub use crate::database::Database;
pub use crate::session_manager::export::{render as render_export, ExportFormat, ExportHeader};
pub use crate::session_manager::search::{search as search_sessions, sync as sync_search_index};
pub use crate::session_manager::{SessionMessage, SessionMeta};
