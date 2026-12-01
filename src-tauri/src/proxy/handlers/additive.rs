//! 多供应商共存应用（OpenCode / OpenClaw / Hermes）的逐供应商透传入口（FEAT-09）。
//!
//! 路由：`/{opencode|openclaw|hermes}/p/{provider_key}/*rest`，任意 HTTP 方法。
//! 接管时这些应用的每个供应商条目都被改写为指向 `/<app>/p/<provider_key>`，
//! 这里按 app + key 从数据库取出该供应商，把请求转发到它的真实基础地址 + `rest`，
//! 换上真实凭据，流式回传响应，并按该供应商记录用量、熔断健康与消费上限。
//!
//! 没有跨供应商故障转移：请求指明的是具体的供应商与模型，换一家只会把请求发给
//! 用户没有选择的模型。上游失败原样返回给客户端（熔断器仍记录失败）。

use super::super::providers::additive::{protocol_for, AdditiveProtocol};
#[allow(unused_imports)]
use super::*;
use axum::extract::Path;

/// OpenCode：`/opencode/p/{provider_key}/*rest`
pub async fn handle_opencode_provider(
    State(state): State<ProxyState>,
    Path((key, _rest)): Path<(String, String)>,
    uri: axum::http::Uri,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    handle_additive(state, AppType::OpenCode, key, uri, request).await
}

/// OpenClaw：`/openclaw/p/{provider_key}/*rest`
pub async fn handle_openclaw_provider(
    State(state): State<ProxyState>,
    Path((key, _rest)): Path<(String, String)>,
    uri: axum::http::Uri,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    handle_additive(state, AppType::OpenClaw, key, uri, request).await
}

/// Hermes：`/hermes/p/{provider_key}/*rest`
pub async fn handle_hermes_provider(
    State(state): State<ProxyState>,
    Path((key, _rest)): Path<(String, String)>,
    uri: axum::http::Uri,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    handle_additive(state, AppType::Hermes, key, uri, request).await
}

fn additive_labels(app: &AppType) -> (&'static str, &'static str) {
    match app {
        AppType::OpenCode => ("OpenCode", "opencode"),
        AppType::OpenClaw => ("OpenClaw", "openclaw"),
        _ => ("Hermes", "hermes"),
    }
}

/// 请求路径中 `/<app>/p/<key>` 之后的部分（保持原始编码）加上查询串
pub(crate) fn additive_upstream_endpoint(uri: &axum::http::Uri, app_str: &str) -> String {
    let path = uri.path();
    let prefix = format!("/{app_str}/p/");
    let rest = path
        .strip_prefix(&prefix)
        .and_then(|after| after.find('/').map(|idx| &after[idx..]))
        .unwrap_or("");
    match uri.query() {
        Some(query) => format!("{rest}?{query}"),
        None => rest.to_string(),
    }
}

fn provider_not_found(app_str: &str, key: &str) -> axum::response::Response {
    let status = StatusCode::NOT_FOUND;
    let message = format!(
        "CC Switch proxy: no {app_str} provider with key '{key}'. Re-enable proxy takeover for {app_str} so its config points at existing providers."
    );
    (
        status,
        Json(super::super::error::proxy_error_body(status, &message)),
    )
        .into_response()
}

async fn handle_additive(
    state: ProxyState,
    app: AppType,
    key: String,
    uri: axum::http::Uri,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ProxyError> {
    let (tag, app_str) = additive_labels(&app);

    let Some(provider) = state
        .db
        .get_provider_by_id(&key, app_str)
        .map_err(|e| ProxyError::DatabaseError(e.to_string()))?
    else {
        log::warn!("[{tag}] 透传请求的供应商不存在: {key}");
        return Ok(provider_not_found(app_str, &key));
    };
    let protocol = protocol_for(&app, &provider.settings_config).ok_or_else(|| {
        ProxyError::ConfigError(format!(
            "{app_str} provider '{key}' uses a protocol the local proxy cannot forward"
        ))
    })?;

    let (parts, req_body) = request.into_parts();
    let method = parts.method.clone();
    let headers = parts.headers;
    let extensions = parts.extensions;
    let body_bytes = read_request_body_limited(req_body).await?;
    // GET 类只读端点（如 /models）没有请求体
    let body: Value = if body_bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body_bytes)
            .map_err(|e| ProxyError::InvalidRequest(format!("Failed to parse request body: {e}")))?
    };

    let endpoint = additive_upstream_endpoint(&uri, app_str);
    let mut ctx =
        RequestContext::for_provider(&state, &body, &headers, app.clone(), tag, app_str, provider)
            .await?;
    if protocol == AdditiveProtocol::Google {
        ctx = ctx.with_model_from_uri(&uri);
    }

    let is_stream = body
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || endpoint.contains(":streamGenerateContent");

    let forwarder = ctx.create_forwarder(&state);
    let mut result = match forwarder
        .forward_with_retry(
            &app,
            method,
            &endpoint,
            body,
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

    let parser_config = match protocol {
        AdditiveProtocol::Anthropic => &CLAUDE_PARSER_CONFIG,
        AdditiveProtocol::OpenAi => &ADDITIVE_OPENAI_PARSER_CONFIG,
        AdditiveProtocol::Google => &ADDITIVE_GEMINI_PARSER_CONFIG,
    };
    process_response(
        result.response,
        &ctx,
        &state,
        parser_config,
        connection_guard,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::additive_upstream_endpoint;

    #[test]
    fn endpoint_keeps_rest_and_query_after_the_provider_key() {
        let uri: axum::http::Uri = "/opencode/p/my%20key/v1/chat/completions?x=1"
            .parse()
            .unwrap();
        assert_eq!(
            additive_upstream_endpoint(&uri, "opencode"),
            "/v1/chat/completions?x=1"
        );
        let uri: axum::http::Uri = "/hermes/p/k/messages".parse().unwrap();
        assert_eq!(additive_upstream_endpoint(&uri, "hermes"), "/messages");
    }
}
