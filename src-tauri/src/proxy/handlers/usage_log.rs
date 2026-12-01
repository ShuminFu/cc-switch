//! Forward-error and usage logging helpers.

#[allow(unused_imports)]
use super::*;

// ============================================================================
// 使用量记录（保留用于 Claude 转换逻辑）
// ============================================================================

pub(super) fn log_forward_error(
    state: &ProxyState,
    ctx: &RequestContext,
    is_streaming: bool,
    error: &ProxyError,
) {
    use crate::proxy::usage::logger::UsageLogger;

    let status_code = map_proxy_error_to_status(error);
    let error_message = get_error_message(error);
    // PX-04/05: failed side requests go to the tagged log, never the usage log.
    if let Some(side) = ctx.meta.side.as_ref() {
        crate::proxy::side_request::record_side_error(
            &state.db,
            &ctx.meta,
            side,
            ctx.app_type_str,
            &ctx.request_model,
            status_code,
            &error_message,
            ctx.latency_ms(),
        );
        return;
    }
    let logger = UsageLogger::new(&state.db);
    let request_id = uuid::Uuid::new_v4().to_string();

    if let Err(e) = logger.log_error_with_context(
        request_id,
        ctx.provider.id.clone(),
        ctx.app_type_str.to_string(),
        ctx.request_model.clone(),
        status_code,
        error_message,
        ctx.latency_ms(),
        is_streaming,
        Some(ctx.session_id.clone()),
        None,
        &ctx.meta.log_extras(),
    ) {
        log::warn!("记录失败请求日志失败: {e}");
    }
}

/// 记录请求使用量
///
/// `outbound_model` 是「按请求计价」模式的锚点：实际发往上游的模型
/// （路由接管映射后的真值，无映射时等于 request_model）。
#[allow(clippy::too_many_arguments)]
pub(super) async fn log_usage(
    state: &ProxyState,
    provider_id: &str,
    app_type: &str,
    model: &str,
    request_model: &str,
    outbound_model: &str,
    usage: TokenUsage,
    latency_ms: u64,
    first_token_ms: Option<u64>,
    is_streaming: bool,
    status_code: u16,
    session_id: Option<String>,
    meta: Option<std::sync::Arc<crate::proxy::request_meta::RequestMeta>>,
) {
    if !usage_logging_enabled(state) {
        return;
    }
    // Single implementation shared with the passthrough path (PRX-14).
    crate::proxy::response_processor::log_usage_internal(
        state,
        provider_id,
        app_type,
        model,
        request_model,
        outbound_model,
        usage,
        latency_ms,
        first_token_ms,
        is_streaming,
        status_code,
        session_id,
        meta,
    )
    .await;
}

/// Answer a request from the response cache (PX-09): logged with the
/// `cache_hit` tag, no tokens and cost 0; the avoided cost goes to
/// `saved_cost_usd` (OB-05).
pub(super) fn serve_cache_hit(
    state: &ProxyState,
    ctx: &RequestContext,
    hit: crate::proxy::response_cache::CachedResponse,
) -> axum::response::Response {
    log::info!(
        "[{}] [PX-09] response cache hit (provider={}, model={})",
        ctx.tag,
        ctx.provider.id,
        ctx.request_model
    );
    ctx.meta.set_tag(crate::proxy::request_meta::TAG_CACHE_HIT);
    if usage_logging_enabled(state) {
        let state = state.clone();
        let provider_id = ctx.provider.id.clone();
        let app_type = ctx.app_type_str;
        let model = ctx.request_model.clone();
        let latency_ms = ctx.latency_ms();
        let session_id = ctx.session_id.clone();
        let meta = ctx.meta.clone();
        // OB-05: the cached response's usage prices what the hit saved.
        let saved_usage = crate::proxy::response_cache::cached_usage(app_type, &hit.body);
        tokio::spawn(async move {
            crate::proxy::response_processor::log_usage_internal(
                &state,
                &provider_id,
                app_type,
                &model,
                &model,
                &model,
                saved_usage,
                latency_ms,
                None,
                false,
                200,
                Some(session_id),
                Some(meta),
            )
            .await;
        });
    }
    crate::proxy::response_cache::hit_response(hit)
}
