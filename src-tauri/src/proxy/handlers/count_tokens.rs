//! `POST /v1/messages/count_tokens` (RT-03).
//!
//! Claude Code asks for token counts through the proxy. An Anthropic-format
//! upstream answers them itself (the request is forwarded with the
//! provider's credentials and model mapping); a bridged provider (OpenAI
//! Chat / Responses, Gemini, Copilot, Codex OAuth) has no such endpoint, so
//! the proxy answers with a local estimate in the same shape, marked
//! `x-cc-switch-estimate: 1`. An Anthropic-format upstream that does not
//! know the endpoint (404/405/501) or cannot be reached gets the estimate
//! too. Token counts are never logged as usage.

#[allow(unused_imports)]
use super::*;
use crate::provider::Provider;
use axum::response::Response;

/// Header that marks a locally estimated count.
pub const ESTIMATE_HEADER: &str = "x-cc-switch-estimate";

const COUNT_TOKENS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

pub async fn handle_count_tokens(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> Result<Response, ProxyError> {
    let (parts, body) = request.into_parts();
    let body: Value = crate::proxy::inbound_json::read_required_json_body(body).await?;
    let app_type = "claude";
    let policy = FailoverPolicy::load(&state.db, app_type);
    let provider = state
        .provider_router
        .select_providers_dry_run(app_type, &policy, None)
        .await
        .ok()
        .and_then(|providers| providers.into_iter().next());

    if let Some(provider) = provider.filter(forwards_count_tokens) {
        match forward_count_tokens(&provider, &parts, &body).await {
            Ok(response) => return Ok(response),
            Err(e) => log::info!(
                "[Claude] [RT-03] count_tokens not served by {} ({e}); estimating locally",
                provider.name
            ),
        }
    }
    Ok(estimated_response(&body))
}

/// Anthropic-format providers that are reached directly can count tokens.
fn forwards_count_tokens(provider: &Provider) -> bool {
    let meta = provider.meta.as_ref();
    let provider_type = meta.and_then(|m| m.provider_type.as_deref());
    get_claude_api_format(provider) == "anthropic"
        && !matches!(provider_type, Some("github_copilot") | Some("codex_oauth"))
}

/// The local estimate, shaped like Anthropic's answer.
pub(crate) fn estimated_response(body: &Value) -> Response {
    let tokens = crate::proxy::token_estimate::estimate_input_tokens(body);
    let mut response = Json(json!({ "input_tokens": tokens })).into_response();
    response
        .headers_mut()
        .insert(ESTIMATE_HEADER, axum::http::HeaderValue::from_static("1"));
    response
}

/// Forward to the provider's `/v1/messages/count_tokens`.
async fn forward_count_tokens(
    provider: &Provider,
    parts: &axum::http::request::Parts,
    body: &Value,
) -> Result<Response, ProxyError> {
    let adapter = get_adapter(&AppType::Claude);
    let base_url = adapter.extract_base_url(provider)?;
    let query = parts
        .uri
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let is_full_url = provider
        .meta
        .as_ref()
        .and_then(|m| m.is_full_url)
        .unwrap_or(false);
    let url = if is_full_url {
        match base_url.trim_end_matches('/').strip_suffix("/messages") {
            Some(prefix) => format!("{prefix}/messages/count_tokens{query}"),
            None => {
                return Err(ProxyError::ConfigError(
                    "full-URL provider without a /messages endpoint".into(),
                ))
            }
        }
    } else {
        adapter.build_url(&base_url, &format!("/v1/messages/count_tokens{query}"))
    };

    // Same model the messages request would send.
    let mut outbound = body.clone();
    if let Some(model) = outbound.get("model").and_then(Value::as_str) {
        let mapped =
            crate::proxy::model_mapper::ModelMapping::from_provider(provider).map_model(model);
        let mapped =
            crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(&mapped).to_string();
        outbound["model"] = Value::String(mapped);
    }

    let route = crate::proxy::outbound_route::OutboundRoute::for_provider(provider);
    let client = crate::proxy::http_client::client_for(&route)?;
    let mut request = client
        .post(&url)
        .timeout(COUNT_TOKENS_TIMEOUT)
        .header("content-type", "application/json");
    for name in ["anthropic-version", "anthropic-beta", "user-agent"] {
        if let Some(value) = parts.headers.get(name) {
            request = request.header(name, value);
        }
    }
    if !parts.headers.contains_key("anthropic-version") {
        request = request.header("anthropic-version", "2023-06-01");
    }
    if let Some(auth) = adapter.extract_auth(provider) {
        for (name, value) in adapter.get_auth_headers(&auth)? {
            request = request.header(name, value);
        }
    }
    let upstream = request
        .body(serde_json::to_vec(&outbound).map_err(|e| ProxyError::Internal(e.to_string()))?)
        .send()
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("count_tokens: {e}")))?;
    let status = upstream.status();
    if matches!(status.as_u16(), 404 | 405 | 501) {
        return Err(ProxyError::UpstreamError {
            status: status.as_u16(),
            body: None,
        });
    }
    let content_type = upstream.headers().get("content-type").cloned();
    let encoding = upstream.headers().get("content-encoding").cloned();
    let bytes = upstream
        .bytes()
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("count_tokens: {e}")))?;
    let mut response = Response::builder().status(status.as_u16());
    if let Some(content_type) = content_type {
        response = response.header("content-type", content_type);
    }
    if let Some(encoding) = encoding {
        response = response.header("content-encoding", encoding);
    }
    response
        .body(axum::body::Body::from(bytes))
        .map_err(|e| ProxyError::Internal(e.to_string()))
}
