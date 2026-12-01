//! 代理服务器模块
//!
//! 提供本地HTTP代理服务，支持多Provider故障转移和请求透传

pub mod access_token;
pub mod body_filter;
pub mod bridge_capture;
pub mod cache_injector;
pub mod circuit_breaker;
pub(crate) mod content_encoding;
pub mod copilot_optimizer;
pub mod error;
pub mod error_mapper;
pub(crate) mod failover_switch;
#[cfg(test)]
mod file_size_guard;
mod forwarder;
pub mod gemini_url;
pub mod handler_config;
pub mod handler_context;
#[allow(clippy::unwrap_used, clippy::expect_used)] // QA-03 baseline (scripts/check-rust-unwraps.sh)
mod handlers;
pub(crate) mod header_case_tap;
pub mod http_client;
pub mod hyper_client;
pub(crate) mod json_canonical;
pub mod lan_tls;
pub mod log_codes;
pub mod media_sanitizer;
pub mod model_mapper;
pub mod provider_router;
pub mod providers;
pub mod request_guard;
pub mod response_processor;
pub(crate) mod server;
#[cfg(test)]
mod server_tests;
pub mod session;
pub(crate) mod sse;
pub(crate) mod switch_lock;
#[cfg(test)]
pub(crate) mod test_upstream;
pub mod thinking_budget_rectifier;
pub mod thinking_optimizer;
pub mod thinking_rectifier;
pub(crate) mod timeout_policy;
pub(crate) mod types;
pub mod usage;

// 公开导出给外部使用（commands, services等模块需要）
pub use circuit_breaker::{CircuitBreakerConfig, CircuitBreakerStats};
pub use error::ProxyError;
pub use session::extract_session_id;
