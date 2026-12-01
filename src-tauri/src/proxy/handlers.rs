//! 请求处理器
//!
//! 处理各种API端点的HTTP请求
//!
//! REF-20: the handlers are split by protocol — `claude`, `codex`,
//! `codex_transform` (Responses ↔ Chat / Anthropic bridges), `gemini`,
//! `errors` (errors in the client's protocol) and `aggregate` (SSE → JSON for
//! upstreams that stream a `stream:false` request, on `sse::Codec` /
//! `SseFrame`). This file keeps the shared helpers and re-exports them all.

use super::{
    content_encoding::{decompress_body, get_content_encoding, is_supported_content_encoding},
    error_mapper::{get_error_message, map_proxy_error_to_status},
    forwarder::ActiveConnectionGuard,
    handler_config::{
        claude_stream_usage_event_filter, codex_stream_usage_event_filter, CLAUDE_PARSER_CONFIG,
        CODEX_PARSER_CONFIG, GEMINI_PARSER_CONFIG, OPENAI_PARSER_CONFIG,
    },
    handler_context::RequestContext,
    providers::{
        codex_chat_common::extract_reasoning_field_text,
        codex_chat_history::record_responses_sse_stream,
        get_adapter, get_claude_api_format,
        streaming::create_anthropic_sse_stream,
        streaming_codex_anthropic::{
            create_responses_sse_stream_from_anthropic_with_context,
            responses_sse_events_from_anthropic_message,
        },
        streaming_codex_chat::create_responses_sse_stream_from_chat_with_context,
        streaming_gemini::create_anthropic_sse_stream_from_gemini,
        streaming_responses::create_anthropic_sse_stream_from_responses,
        transform, transform_codex_anthropic, transform_codex_chat, transform_gemini,
        transform_responses,
    },
    response_processor::{
        create_logged_passthrough_stream, process_response, read_decoded_body,
        strip_entity_headers_for_rebuilt_body, strip_hop_by_hop_response_headers,
        usage_logging_enabled, SseUsageCollector,
    },
    server::ProxyState,
    types::*,
    usage::parser::TokenUsage,
    ProxyError,
};
use crate::app_config::AppType;
// REF-21: one usage-logging path, shared with the response processor.
use super::response_processor::log_usage;
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use bytes::Bytes;
use http_body_util::BodyExt;
use serde_json::{json, Value};

mod aggregate;
#[cfg(test)]
mod aggregate_oracle;
mod claude;
mod codex;
mod codex_transform;
mod errors;
mod gemini;

#[allow(unused_imports)]
pub(crate) use self::{
    aggregate::*, claude::*, codex::*, codex_transform::*, errors::*, gemini::*,
};

// ============================================================================
// 健康检查和状态查询（简单端点）
// ============================================================================

/// 健康检查
/// FIX-32: a client body that is not valid JSON is the client's error (400),
/// not an internal one.
fn invalid_request_body(e: serde_json::Error) -> ProxyError {
    ProxyError::InvalidRequest(crate::tr!("proxy.invalidRequestBody", e))
}

/// A body the client did not finish sending (disconnect, or over the size
/// limit for its peer — SEC-09) is a client error as well.
fn unreadable_request_body(e: axum::Error) -> ProxyError {
    ProxyError::InvalidRequest(format!("Failed to read request body: {e}"))
}

pub async fn health_check() -> (StatusCode, Json<Value>) {
    (
        StatusCode::OK,
        Json(json!({
            "status": "healthy",
            "timestamp": chrono::Utc::now().to_rfc3339(),
        })),
    )
}

/// 获取服务状态
pub async fn get_status(State(state): State<ProxyState>) -> Result<Json<ProxyStatus>, ProxyError> {
    let status = state.status.read().await.clone();
    Ok(Json(status))
}

/// GET /v1/models — Codex model list (reachability check)
///
/// Codex CLI probes this endpoint at startup and deserializes the response as a
/// catalog with a top-level `models` field.  Return the cc-switch–managed model
/// catalog file directly so the format always matches what the current version
/// of Codex expects.
///
/// Only serves the catalog when the live config.toml still references the
/// cc-switch–owned `model_catalog_json`, using the same path ownership rules as
/// Codex live-setting import.
pub async fn handle_models() -> Result<Json<Value>, ProxyError> {
    let generated_path = crate::codex_config::get_codex_model_catalog_path();
    let active_catalog_path = match crate::codex_config::read_codex_config_text() {
        Ok(config_text) => {
            crate::codex_config::resolve_cc_switch_catalog_path(&config_text, &generated_path)
        }
        Err(_) => None,
    };

    let catalog = if let Some(catalog_path) =
        active_catalog_path.as_ref().filter(|path| path.exists())
    {
        let text = std::fs::read_to_string(catalog_path).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or(json!({"models": []}))
    } else {
        if active_catalog_path.is_none() {
            log::debug!(
                "[models] stale guard: catalog not served (model_catalog_json not set to cc-switch catalog)"
            );
        }
        json!({"models": []})
    };
    Ok(Json(catalog))
}

// ============================================================================
// Claude API 处理器（包含格式转换逻辑）
// ============================================================================

fn log_forward_error(
    state: &ProxyState,
    ctx: &RequestContext,
    is_streaming: bool,
    error: &ProxyError,
) {
    use super::usage::logger::UsageLogger;

    let status_code = map_proxy_error_to_status(error);
    let error_message = get_error_message(error);
    let request_id = uuid::Uuid::new_v4().to_string();
    let db = state.db.clone();
    let provider_id = ctx.provider.id.clone();
    let app_type = ctx.app_type_str.to_string();
    let model = ctx.request_model.clone();
    let latency_ms = ctx.latency_ms();
    let session_id = Some(ctx.session_id.clone());

    // FIX-04: SQLite work stays off the tokio workers.
    tokio::task::spawn_blocking(move || {
        if let Err(e) = UsageLogger::new(&db).log_error_with_context(
            request_id,
            provider_id,
            app_type,
            model,
            status_code,
            error_message,
            latency_ms,
            is_streaming,
            session_id,
            None,
        ) {
            log::warn!("记录失败请求日志失败: {e}");
        }
    });
}

#[cfg(test)]
mod tests;
