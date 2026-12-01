//! Gemini native API handler.

#[allow(unused_imports)]
use super::*;

// ============================================================================
// Gemini API 处理器
// ============================================================================

/// 处理 Gemini API 请求（透传，包括查询参数）
pub async fn handle_gemini(
    State(state): State<ProxyState>,
    uri: axum::http::Uri,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    let (parts, req_body) = request.into_parts();
    let method = parts.method.clone();
    let headers = parts.headers;
    let extensions = parts.extensions;
    // GET 类只读端点（/v1beta/models、/v1beta/models/<model> 等）没有请求体，
    // 不能强制 parse 为 JSON —— 否则空 body 会被拒绝。
    // NX-01: large bodies are parsed from the frames without a second copy.
    let mut body: Value = crate::proxy::inbound_json::read_json_body(req_body)
        .await?
        .unwrap_or(Value::Null);
    // RT-08: opt-in secret scanning of the outbound prompt.
    if let Some(blocked) =
        crate::proxy::secret_scan::apply_to_request(&state.db, "gemini", &extensions, &mut body)
    {
        return Ok(blocked);
    }

    // Gemini 的模型名称在 URI 中
    let mut ctx = RequestContext::new(
        &state,
        &body,
        &headers,
        &extensions,
        AppType::Gemini,
        "Gemini",
        "gemini",
    )
    .await?
    .with_model_from_uri(&uri);

    // 提取完整的路径和查询参数
    let endpoint = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());

    let is_stream = body
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let cache_key = if method == http::Method::POST {
        crate::proxy::response_cache::prepare(
            &state.db,
            ctx.app_type_str,
            &ctx.request_model,
            &body,
            is_stream || endpoint.contains(":streamGenerateContent"),
            ctx.meta.side.is_some(),
        )
    } else {
        None
    };
    if let Some(key) = &cache_key {
        if let Some(hit) = state.response_cache.get(key, &ctx.provider.id) {
            return Ok(serve_cache_hit(&state, &ctx, hit));
        }
    }

    let forwarder = ctx.create_forwarder(&state);
    let mut result = match forwarder
        .forward_with_retry(
            &AppType::Gemini,
            method,
            endpoint,
            &body,
            headers,
            extensions,
            ctx.get_providers(),
        )
        .await
    {
        Ok(result) => result,
        Err(mut err) => {
            if let Some(provider) = err.provider.take() {
                ctx.provider = provider;
            }
            log_forward_error(&state, &ctx, is_stream, &err.error);
            return Err(err.error);
        }
    };

    let connection_guard = result.connection_guard.take();
    ctx.outbound_model = result.outbound_model.take();
    ctx.provider = result.provider;
    let response = result.response;

    let response = process_response(
        response,
        &ctx,
        &state,
        &GEMINI_PARSER_CONFIG,
        connection_guard,
    )
    .await?;
    Ok(crate::proxy::response_cache::store_response(
        &state.response_cache,
        cache_key,
        &ctx.provider.id,
        response,
    )
    .await)
}
