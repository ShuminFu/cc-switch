//! 代理服务器模块
//!
//! 提供本地HTTP代理服务，支持多Provider故障转移和请求透传

pub mod body_filter;
pub mod cache_injector;
pub mod circuit_breaker;
pub mod claude_desktop_mapping;
pub mod codec;
pub mod conn_limit;
pub(crate) mod content_encoding;
pub mod copilot_optimizer;
#[cfg(test)]
mod e2e_tests;
pub mod error;
pub mod error_mapper;
pub(crate) mod failover_switch;
mod forwarder;
pub mod gateway_auth;
pub mod gemini_url;
#[cfg(test)]
mod golden_cache_tests;
#[cfg(test)]
mod golden_stream_tests;
#[cfg(test)]
mod golden_tests;
pub mod handler_config;
pub mod handler_context;
mod handlers;
pub mod header_case_tap;
pub mod health_probe;
pub mod http_client;
pub mod hyper_client;
pub mod inbound_keys;
pub mod ingress;
pub mod inspector;
pub(crate) mod json_canonical;
pub mod kinds;
pub mod log_codes;
pub mod media_sanitizer;
pub mod metrics;
pub mod model_mapper;
pub(crate) mod models_catalog;
pub mod otel;
pub mod provider_router;
pub mod providers;
pub mod quota_poller;
pub mod redact;
pub mod response_processor;
pub mod routing;
pub(crate) mod server;
pub mod session;
pub(crate) mod sse;
pub mod stream_health;
pub(crate) mod switch_lock;
pub mod thinking_budget_rectifier;
pub mod thinking_optimizer;
pub mod thinking_rectifier;
pub mod timeout_policy;
pub mod token_estimate;
pub mod trace;
pub(crate) mod types;
pub mod usage;

// 公开导出给外部使用（commands, services等模块需要）
#[allow(unused_imports)]
pub use circuit_breaker::{
    CircuitBreaker, CircuitBreakerConfig, CircuitBreakerStats, CircuitState,
};
#[allow(unused_imports)]
pub use error::ProxyError;
#[allow(unused_imports)]
pub use provider_router::ProviderRouter;
#[allow(unused_imports)]
pub use session::{
    extract_session_id, ClientFormat, ProxySession, SessionIdResult, SessionIdSource,
};
#[allow(unused_imports)]
pub use types::{ProxyConfig, ProxyServerInfo, ProxyStatus};

// 内部模块间共享（供子模块使用）
// 注意：这个导出用于模块内部，编译器可能警告未使用但实际被子模块使用
#[allow(unused_imports)]
pub(crate) use types::*;
