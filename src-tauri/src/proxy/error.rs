use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("upstream response body exceeds the size limit: {0} bytes")]
    ResponseBodyTooLarge(usize),

    #[error("proxy server is already running")]
    AlreadyRunning,

    #[error("proxy server is not running")]
    NotRunning,

    #[error("failed to bind the listen address: {0}")]
    BindFailed(String),

    #[error("failed to stop the proxy server: {0}")]
    StopFailed(String),

    #[error("failed to forward the request upstream: {0}")]
    ForwardFailed(String),

    #[error("no provider is available for this request")]
    NoAvailableProvider,

    #[error("all providers are temporarily unavailable (circuit breakers open)")]
    AllProvidersCircuitOpen,

    #[error("no provider is configured for this app")]
    NoProvidersConfigured,

    #[allow(dead_code)]
    #[error("provider is unhealthy: {0}")]
    ProviderUnhealthy(String),

    #[error("upstream returned HTTP {status}: {body:?}")]
    UpstreamError {
        status: u16,
        body: Option<String>,
        /// Allow-listed upstream response headers the client must see
        /// (retry-after, rate-limit, request id; CCS-078).
        headers: Option<http::HeaderMap>,
    },

    #[error("maximum number of attempts exceeded")]
    MaxRetriesExceeded,

    #[error("database error: {0}")]
    DatabaseError(String),

    #[error("provider configuration error: {0}")]
    ConfigError(String),

    #[error("protocol conversion error: {0}")]
    TransformError(String),

    #[error("invalid request: {0}")]
    InvalidRequest(String),

    /// The client's request body exceeds the proxy limit (CCS-078 / P2-20).
    #[error("request body exceeds the CC Switch proxy limit")]
    RequestBodyTooLarge,

    #[error("timeout: {0}")]
    Timeout(String),

    /// 流式响应空闲超时
    #[allow(dead_code)]
    #[error("stream idle timeout: no data for {0}s")]
    StreamIdleTimeout(u64),

    /// 认证错误
    #[error("authentication failed: {0}")]
    AuthError(String),

    #[error("internal proxy error: {0}")]
    Internal(String),
}

impl ProxyError {
    /// Stable machine-readable error code used in proxy error bodies.
    pub fn code(&self) -> &'static str {
        match self {
            ProxyError::ForwardFailed(_) => "cc_switch_forward_failed",
            ProxyError::Timeout(_) | ProxyError::StreamIdleTimeout(_) => "cc_switch_timeout",
            ProxyError::NoAvailableProvider => "cc_switch_no_available_provider",
            ProxyError::AllProvidersCircuitOpen => "cc_switch_all_providers_circuit_open",
            ProxyError::NoProvidersConfigured => "cc_switch_no_providers_configured",
            ProxyError::MaxRetriesExceeded => "cc_switch_max_retries_exceeded",
            ProxyError::ProviderUnhealthy(_) => "cc_switch_provider_unhealthy",
            ProxyError::ConfigError(_) => "cc_switch_config_error",
            ProxyError::TransformError(_) => "cc_switch_transform_error",
            ProxyError::InvalidRequest(_) => "cc_switch_invalid_request",
            ProxyError::RequestBodyTooLarge => "cc_switch_request_too_large",
            ProxyError::AuthError(_) => "cc_switch_auth_error",
            ProxyError::UpstreamError { .. } => "cc_switch_upstream_error",
            ProxyError::DatabaseError(_) => "cc_switch_database_error",
            ProxyError::Internal(_) => "cc_switch_internal_error",
            ProxyError::AlreadyRunning
            | ProxyError::NotRunning
            | ProxyError::BindFailed(_)
            | ProxyError::StopFailed(_)
            | ProxyError::ResponseBodyTooLarge(_) => "cc_switch_proxy_error",
        }
    }

    /// Map a client request-body JSON parse failure to a 400 client error.
    ///
    /// The serde error carries line/column, which is enough for the client to
    /// locate the problem. Body *read* failures are 400 too, or 413 past the
    /// size limit (see `pipeline::inbound`).
    pub fn invalid_request_json(err: &serde_json::Error) -> Self {
        ProxyError::InvalidRequest(format!("Request body is not valid JSON: {err}"))
    }
}

/// Upstream response headers a client needs on an error (CCS-078): retry
/// scheduling (`retry-after`, `retry-after-ms`, `x-should-retry`), rate-limit
/// state (`anthropic-ratelimit-*`, `x-ratelimit-*`) and the provider's request
/// id for support tickets. Everything else (cookies, hop-by-hop, entity
/// headers of the original body) stays behind.
pub fn forwardable_upstream_headers(headers: &http::HeaderMap) -> Option<http::HeaderMap> {
    let mut out = http::HeaderMap::new();
    for (name, value) in headers {
        let lower = name.as_str();
        let allowed = matches!(
            lower,
            "retry-after" | "retry-after-ms" | "x-should-retry" | "request-id" | "x-request-id"
        ) || lower.starts_with("anthropic-ratelimit-")
            || lower.starts_with("x-ratelimit-");
        if allowed {
            out.append(name.clone(), value.clone());
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Anthropic `error.type` for an HTTP status.
fn anthropic_error_type(status: u16) -> &'static str {
    match status {
        400 | 422 => "invalid_request_error",
        401 => "authentication_error",
        402 => "billing_error",
        403 => "permission_error",
        404 => "not_found_error",
        408 | 504 => "timeout_error",
        413 => "request_too_large",
        429 => "rate_limit_error",
        529 | 503 => "overloaded_error",
        s if s >= 500 => "api_error",
        _ => "invalid_request_error",
    }
}

/// Render an upstream error body in Anthropic's shape (CCS-078): Claude
/// clients only parse `{"type":"error","error":{"type","message"}}`. An
/// Anthropic envelope is kept as is; OpenAI (`error.message`), Gemini
/// (`error.message`/`error.status`) and other JSON or text bodies are mapped,
/// with the message kept.
pub fn anthropic_error_body(status: u16, body: Option<&str>) -> serde_json::Value {
    let parsed = body.and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok());
    if let Some(value) = &parsed {
        let is_anthropic = value.get("type").and_then(|t| t.as_str()) == Some("error")
            && value
                .get("error")
                .and_then(|e| e.get("type"))
                .and_then(|t| t.as_str())
                .is_some();
        if is_anthropic {
            return value.clone();
        }
    }
    let message = parsed
        .as_ref()
        .and_then(|value| {
            let error = value.get("error");
            error
                .and_then(|e| e.get("message"))
                .or_else(|| error.filter(|e| e.is_string()))
                .or_else(|| value.get("message"))
                .or_else(|| value.get("detail"))
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .or_else(|| {
            body.map(str::trim)
                .filter(|b| !b.is_empty())
                .map(|b| b.chars().take(2000).collect())
        })
        .unwrap_or_else(|| format!("Upstream error (status {status})"));
    json!({
        "type": "error",
        "error": {
            "type": anthropic_error_type(status),
            "message": message,
        }
    })
}

/// Copy allow-listed upstream headers onto an error response (CCS-078).
pub fn apply_upstream_headers(response: &mut Response, headers: Option<&http::HeaderMap>) {
    if let Some(headers) = headers {
        for (name, value) in headers {
            response.headers_mut().append(name.clone(), value.clone());
        }
    }
}

impl ProxyError {
    /// The error response for a Claude (Anthropic Messages) client: upstream
    /// errors in Anthropic's shape with their allow-listed headers, every
    /// other error as [`IntoResponse`] renders it (CCS-078).
    pub fn into_anthropic_response(self) -> Response {
        match self {
            ProxyError::UpstreamError {
                status,
                body,
                headers,
            } => {
                let http_status = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
                let mut response = (
                    http_status,
                    Json(anthropic_error_body(status, body.as_deref())),
                )
                    .into_response();
                apply_upstream_headers(&mut response, headers.as_ref());
                response
            }
            other => other.into_response(),
        }
    }
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
        let upstream_headers = match &self {
            ProxyError::UpstreamError { headers, .. } => headers.clone(),
            _ => None,
        };
        let (status, body) = match &self {
            ProxyError::UpstreamError {
                status: upstream_status,
                body: upstream_body,
                ..
            } => {
                let http_status =
                    StatusCode::from_u16(*upstream_status).unwrap_or(StatusCode::BAD_GATEWAY);

                // 尝试解析上游响应体为 JSON，如果失败则包装为字符串
                let error_body = if let Some(body_str) = upstream_body {
                    if let Ok(json_body) = serde_json::from_str::<serde_json::Value>(body_str) {
                        // 上游返回的是 JSON，直接透传
                        json_body
                    } else {
                        // 上游返回的不是 JSON，包装为错误消息
                        json!({
                            "error": {
                                "message": body_str,
                                "type": "upstream_error",
                            }
                        })
                    }
                } else {
                    json!({
                        "error": {
                            "message": format!("Upstream error (status {})", upstream_status),
                            "type": "upstream_error",
                        }
                    })
                };

                (http_status, error_body)
            }
            _ => {
                // One status table for responses and logs (PROXY-28).
                let http_status = StatusCode::from_u16(
                    crate::proxy::error_mapper::map_proxy_error_to_status(&self),
                )
                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
                let message = self.to_string();

                // Anthropic-style envelope (`type: "error"`) with a stable
                // machine-readable `code` so clients and the error-rate statistics
                // can tell proxy-side failures from client mistakes.
                // Client mistakes use the type Anthropic clients expect
                // (CCS-078 / B2-20); proxy-side failures stay `proxy_error`.
                let error_type = match &self {
                    ProxyError::InvalidRequest(_) => "invalid_request_error",
                    ProxyError::RequestBodyTooLarge => "request_too_large",
                    _ => "proxy_error",
                };
                let error_body = json!({
                    "type": "error",
                    "error": {
                        "message": message,
                        "type": error_type,
                        "code": self.code(),
                    }
                });

                (http_status, error_body)
            }
        };

        let mut response = (status, Json(body)).into_response();
        apply_upstream_headers(&mut response, upstream_headers.as_ref());
        response
    }
}

/// 错误分类
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCategory {
    /// 可重试错误（网络问题、5xx）
    Retryable, // 网络超时、5xx 错误
    /// 不可重试错误（4xx、认证失败）
    NonRetryable, // 认证失败、参数错误、4xx 错误
    #[allow(dead_code)]
    ClientAbort, // 客户端主动中断
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn proxy_error_body_is_anthropic_style_with_code() {
        let response = ProxyError::InvalidRequest("bad".to_string()).into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["type"], "error");
        // CCS-078: client mistakes carry Anthropic's invalid_request_error.
        assert_eq!(body["error"]["type"], "invalid_request_error");
        assert_eq!(body["error"]["code"], "cc_switch_invalid_request");
    }

    #[test]
    fn invalid_request_json_keeps_serde_position() {
        let err = serde_json::from_slice::<serde_json::Value>(b"{").unwrap_err();
        let proxy_error = ProxyError::invalid_request_json(&err);
        assert!(matches!(proxy_error, ProxyError::InvalidRequest(_)));
        assert!(proxy_error.to_string().contains("column"));
    }

    fn every_variant() -> Vec<ProxyError> {
        vec![
            ProxyError::AlreadyRunning,
            ProxyError::NotRunning,
            ProxyError::BindFailed("x".into()),
            ProxyError::StopFailed("x".into()),
            ProxyError::ForwardFailed("x".into()),
            ProxyError::NoAvailableProvider,
            ProxyError::AllProvidersCircuitOpen,
            ProxyError::NoProvidersConfigured,
            ProxyError::ProviderUnhealthy("x".into()),
            ProxyError::UpstreamError {
                status: 500,
                body: None,
                headers: None,
            },
            ProxyError::MaxRetriesExceeded,
            ProxyError::DatabaseError("x".into()),
            ProxyError::ConfigError("x".into()),
            ProxyError::TransformError("x".into()),
            ProxyError::InvalidRequest("x".into()),
            ProxyError::Timeout("x".into()),
            ProxyError::StreamIdleTimeout(5),
            ProxyError::AuthError("x".into()),
            ProxyError::Internal("x".into()),
            ProxyError::ResponseBodyTooLarge(1),
            ProxyError::RequestBodyTooLarge,
        ]
    }

    #[test]
    fn display_strings_are_ascii_for_api_clients() {
        // PROXY-31: these messages reach API clients verbatim.
        for error in every_variant() {
            assert!(error.to_string().is_ascii(), "{error}");
            assert!(error.code().starts_with("cc_switch_"));
        }
    }

    fn has_cjk(text: &str) -> bool {
        text.chars().any(|c| {
            matches!(c as u32,
                0x3040..=0x30FF // kana
                | 0x3400..=0x4DBF
                | 0x4E00..=0x9FFF
                | 0xF900..=0xFAFF
                | 0xFF00..=0xFFEF) // full-width forms
        })
    }

    /// CCS-089 AC5 (X4-08): the bodies CLI clients receive, in both the
    /// generic and the Anthropic rendering, carry no CJK text.
    #[tokio::test]
    async fn error_response_bodies_contain_no_cjk() {
        assert!(has_cjk("配置"), "detector sanity");
        for render in [0, 1] {
            for error in every_variant() {
                let label = error.to_string();
                let response = if render == 0 {
                    error.into_response()
                } else {
                    error.into_anthropic_response()
                };
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                let body = String::from_utf8(bytes.to_vec()).unwrap();
                assert!(!has_cjk(&body), "{label} (render {render}): {body}");
            }
        }
    }

    #[tokio::test]
    async fn messages_route_error_body_carries_status_and_code() {
        let response = ProxyError::AllProvidersCircuitOpen.into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body["error"]["code"],
            "cc_switch_all_providers_circuit_open"
        );
    }

    /// CCS-078: retry and rate-limit headers are forwarded, others stay.
    #[test]
    fn forwardable_upstream_headers_keep_only_client_relevant_ones() {
        let mut headers = http::HeaderMap::new();
        headers.insert("retry-after", "7".parse().unwrap());
        headers.insert("x-should-retry", "false".parse().unwrap());
        headers.insert(
            "anthropic-ratelimit-requests-remaining",
            "0".parse().unwrap(),
        );
        headers.insert("x-ratelimit-reset-tokens", "6s".parse().unwrap());
        headers.insert("request-id", "req_1".parse().unwrap());
        headers.insert("set-cookie", "a=b".parse().unwrap());
        headers.insert("content-length", "12".parse().unwrap());
        headers.insert("connection", "close".parse().unwrap());
        let kept = forwardable_upstream_headers(&headers).expect("some headers");
        assert_eq!(kept.len(), 5);
        assert!(kept.get("set-cookie").is_none());
        assert!(kept.get("content-length").is_none());
        assert!(forwardable_upstream_headers(&http::HeaderMap::new()).is_none());
    }

    /// CCS-078: an OpenAI-shaped error becomes an Anthropic envelope.
    #[test]
    fn anthropic_error_body_maps_other_shapes() {
        let openai = r#"{"error":{"message":"Rate limit reached","type":"requests","code":"rate_limit_exceeded"}}"#;
        let body = anthropic_error_body(429, Some(openai));
        assert_eq!(body["type"], "error");
        assert_eq!(body["error"]["type"], "rate_limit_error");
        assert_eq!(body["error"]["message"], "Rate limit reached");

        let body = anthropic_error_body(502, Some("<html>Bad gateway</html>"));
        assert_eq!(body["error"]["type"], "api_error");
        assert_eq!(body["error"]["message"], "<html>Bad gateway</html>");

        let native = r#"{"type":"error","error":{"type":"overloaded_error","message":"busy"}}"#;
        let body = anthropic_error_body(529, Some(native));
        assert_eq!(body["error"]["type"], "overloaded_error");
        assert_eq!(body["error"]["message"], "busy");
    }

    /// CCS-078: the Claude rendering carries status and forwarded headers.
    #[tokio::test]
    async fn anthropic_response_keeps_status_and_headers() {
        let mut headers = http::HeaderMap::new();
        headers.insert("retry-after", "7".parse().unwrap());
        let err = ProxyError::UpstreamError {
            status: 500,
            body: Some(r#"{"error":{"message":"boom"}}"#.into()),
            headers: Some(headers),
        };
        let response = err.into_anthropic_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(response.headers()["retry-after"], "7");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["type"], "error");
        assert_eq!(body["error"]["type"], "api_error");
        assert_eq!(body["error"]["message"], "boom");
    }

    /// CCS-078: RequestBodyTooLarge renders as Anthropic's request_too_large.
    #[tokio::test]
    async fn request_body_too_large_renders_413() {
        let response = ProxyError::RequestBodyTooLarge.into_response();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["type"], "request_too_large");
    }
}
