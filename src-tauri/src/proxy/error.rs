use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("服务器已在运行")]
    AlreadyRunning,

    #[error("服务器未运行")]
    NotRunning,

    #[error("地址绑定失败: {0}")]
    BindFailed(String),

    #[error("停止超时")]
    StopTimeout,

    #[error("停止失败: {0}")]
    StopFailed(String),

    #[error("请求转发失败: {0}")]
    ForwardFailed(String),

    #[error("无可用的Provider")]
    NoAvailableProvider,

    /// Every provider is unavailable (breaker open or rate limited). Rendered
    /// in the client's own protocol with the providers tried and the next
    /// probe time (PX-14).
    #[error("{}", all_providers_down_message(providers, *retry_after_secs))]
    AllProvidersCircuitOpen {
        providers: Vec<String>,
        retry_after_secs: Option<u64>,
        protocol: ErrorProtocol,
    },

    #[error("未配置供应商")]
    NoProvidersConfigured,

    /// Provider spend limit reached (FEAT-02).
    #[error("供应商已达到消费限额: {0}")]
    ProviderLimitExceeded(String),

    /// A session or project budget blocks the request (OB-01). Rendered in
    /// the client's own protocol, naming the budget(s).
    #[error("{}", budget_exceeded_message(budgets))]
    BudgetExceeded {
        budgets: Vec<String>,
        protocol: ErrorProtocol,
    },

    #[error("上游错误 (状态码 {status}): {body:?}")]
    UpstreamError { status: u16, body: Option<String> },

    #[error("超过最大重试次数")]
    MaxRetriesExceeded,

    #[error("数据库错误: {0}")]
    DatabaseError(String),

    #[error("配置错误: {0}")]
    ConfigError(String),

    #[error("格式转换错误: {0}")]
    TransformError(String),

    #[error("无效的请求: {0}")]
    InvalidRequest(String),

    #[error("超时: {0}")]
    Timeout(String),

    /// 认证错误
    #[error("认证失败: {0}")]
    AuthError(String),

    #[error("内部错误: {0}")]
    Internal(String),
}

/// Wire protocol of the client, used to shape proxy-generated errors (PX-14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ErrorProtocol {
    /// Anthropic Messages (Claude Code, Claude Desktop).
    #[default]
    Anthropic,
    /// OpenAI Chat / Responses (Codex, Grok Build).
    OpenAi,
    /// Gemini generateContent.
    Gemini,
}

impl ErrorProtocol {
    pub fn from_app(app_type: &str) -> Self {
        match app_type {
            // Additive apps default to OpenAI-compatible providers; their
            // passthrough requests pass the protocol's app type (RT-01).
            "codex" | "grokbuild" | "opencode" | "openclaw" | "hermes" => Self::OpenAi,
            "gemini" => Self::Gemini,
            _ => Self::Anthropic,
        }
    }
}

/// Human-readable all-down message naming the providers and next probe.
pub fn all_providers_down_message(providers: &[String], retry_after_secs: Option<u64>) -> String {
    let mut msg = String::from(
        "CC Switch: all providers are unavailable (circuit breaker open or rate limited)",
    );
    if !providers.is_empty() {
        msg.push_str(&format!("; tried: {}", providers.join(", ")));
    }
    match retry_after_secs {
        Some(secs) => msg.push_str(&format!(". Next probe in {secs}s.")),
        None => msg.push('.'),
    }
    msg
}

/// OB-01: "budget exceeded" message naming the budget(s).
pub fn budget_exceeded_message(budgets: &[String]) -> String {
    format!(
        "CC Switch: budget exceeded ({}). Raise or disable the budget in CC Switch → Usage → Budgets to continue.",
        budgets.join(", ")
    )
}

/// 402 in the client's protocol: clients do not auto-retry it.
fn budget_exceeded_response(message: String, protocol: ErrorProtocol) -> Response {
    let body = match protocol {
        ErrorProtocol::Anthropic => json!({
            "type": "error",
            "error": { "type": "billing_error", "message": message },
        }),
        ErrorProtocol::OpenAi => json!({
            "error": {
                "message": message,
                "type": "insufficient_quota",
                "code": "cc_switch_budget_exceeded",
                "param": null,
            }
        }),
        ErrorProtocol::Gemini => json!({
            "error": { "code": 402, "message": message, "status": "RESOURCE_EXHAUSTED" }
        }),
    };
    (StatusCode::PAYMENT_REQUIRED, Json(body)).into_response()
}

fn all_providers_down_response(
    message: String,
    retry_after_secs: Option<u64>,
    protocol: ErrorProtocol,
) -> Response {
    let body = match protocol {
        ErrorProtocol::Anthropic => json!({
            "type": "error",
            "error": { "type": "overloaded_error", "message": message },
        }),
        ErrorProtocol::OpenAi => json!({
            "error": {
                "message": message,
                "type": "server_error",
                "code": "cc_switch_all_providers_circuit_open",
                "param": null,
            }
        }),
        ErrorProtocol::Gemini => json!({
            "error": { "code": 503, "message": message, "status": "UNAVAILABLE" }
        }),
    };
    let mut response = (StatusCode::SERVICE_UNAVAILABLE, Json(body)).into_response();
    if let Some(secs) = retry_after_secs {
        if let Ok(value) = axum::http::HeaderValue::from_str(&secs.max(1).to_string()) {
            response
                .headers_mut()
                .insert(axum::http::header::RETRY_AFTER, value);
        }
    }
    response
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
        if let ProxyError::AllProvidersCircuitOpen {
            retry_after_secs,
            protocol,
            ..
        } = &self
        {
            return all_providers_down_response(self.to_string(), *retry_after_secs, *protocol);
        }
        if let ProxyError::BudgetExceeded { protocol, .. } = &self {
            return budget_exceeded_response(self.to_string(), *protocol);
        }
        let (status, body) = match &self {
            ProxyError::UpstreamError {
                status: upstream_status,
                body: upstream_body,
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
                let (http_status, message) = match &self {
                    ProxyError::AlreadyRunning => (StatusCode::CONFLICT, self.to_string()),
                    ProxyError::NotRunning => (StatusCode::SERVICE_UNAVAILABLE, self.to_string()),
                    ProxyError::BindFailed(_) => {
                        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string())
                    }
                    ProxyError::StopTimeout => {
                        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string())
                    }
                    ProxyError::StopFailed(_) => {
                        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string())
                    }
                    ProxyError::ForwardFailed(_) => (StatusCode::BAD_GATEWAY, self.to_string()),
                    ProxyError::NoAvailableProvider => {
                        (StatusCode::SERVICE_UNAVAILABLE, self.to_string())
                    }
                    ProxyError::AllProvidersCircuitOpen { .. } => {
                        (StatusCode::SERVICE_UNAVAILABLE, self.to_string())
                    }
                    ProxyError::NoProvidersConfigured => {
                        (StatusCode::SERVICE_UNAVAILABLE, self.to_string())
                    }
                    // 402 rather than 429: clients retry 429 automatically,
                    // which would hammer a budget that will not reset soon.
                    ProxyError::ProviderLimitExceeded(_) | ProxyError::BudgetExceeded { .. } => {
                        (StatusCode::PAYMENT_REQUIRED, self.to_string())
                    }
                    ProxyError::MaxRetriesExceeded => {
                        (StatusCode::SERVICE_UNAVAILABLE, self.to_string())
                    }
                    ProxyError::DatabaseError(_) => {
                        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string())
                    }
                    ProxyError::ConfigError(_) => (StatusCode::BAD_REQUEST, self.to_string()),
                    ProxyError::TransformError(_) => {
                        (StatusCode::UNPROCESSABLE_ENTITY, self.to_string())
                    }
                    ProxyError::InvalidRequest(_) => (StatusCode::BAD_REQUEST, self.to_string()),
                    ProxyError::Timeout(_) => (StatusCode::GATEWAY_TIMEOUT, self.to_string()),
                    ProxyError::AuthError(_) => (StatusCode::UNAUTHORIZED, self.to_string()),
                    ProxyError::Internal(_) => {
                        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string())
                    }
                    // Handled by the outer match arm; keep a safe fallback
                    // instead of panicking if the arms are ever reordered.
                    ProxyError::UpstreamError { .. } => (StatusCode::BAD_GATEWAY, self.to_string()),
                };

                let error_type = match &self {
                    ProxyError::InvalidRequest(_) => "invalid_request_error",
                    ProxyError::AuthError(_) => "authentication_error",
                    ProxyError::ProviderLimitExceeded(_) => "billing_error",
                    _ => "proxy_error",
                };
                let error_body = json!({
                    "error": {
                        "message": message,
                        "type": error_type,
                    }
                });

                (http_status, error_body)
            }
        };

        (status, Json(body)).into_response()
    }
}

/// 错误分类
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCategory {
    /// 可重试错误（网络问题、5xx）
    Retryable, // 网络超时、5xx 错误
    /// 不可重试错误（4xx、认证失败）
    NonRetryable, // 认证失败、参数错误、4xx 错误
}

#[cfg(test)]
mod response_tests {
    use super::*;

    async fn status_and_body(err: ProxyError) -> (StatusCode, serde_json::Value) {
        let resp = err.into_response();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn invalid_request_maps_to_400() {
        let (status, body) = status_and_body(ProxyError::InvalidRequest("bad json".into())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["type"], "invalid_request_error");
    }

    #[tokio::test]
    async fn upstream_error_passes_status_and_json_body() {
        let (status, body) = status_and_body(ProxyError::UpstreamError {
            status: 429,
            body: Some(r#"{"error":{"message":"slow down"}}"#.into()),
        })
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(body["error"]["message"], "slow down");
    }

    #[tokio::test]
    async fn all_providers_down_is_protocol_correct_for_each_client() {
        let make = |protocol| ProxyError::AllProvidersCircuitOpen {
            providers: vec!["Alpha".into(), "Beta".into()],
            retry_after_secs: Some(42),
            protocol,
        };

        let resp = make(ErrorProtocol::Anthropic).into_response();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(resp.headers()["retry-after"], "42");
        let (_, body) = status_and_body(make(ErrorProtocol::Anthropic)).await;
        assert_eq!(body["type"], "error");
        assert_eq!(body["error"]["type"], "overloaded_error");
        let msg = body["error"]["message"].as_str().unwrap();
        assert!(msg.contains("Alpha, Beta") && msg.contains("42s"), "{msg}");

        let (_, body) = status_and_body(make(ErrorProtocol::OpenAi)).await;
        assert_eq!(
            body["error"]["code"],
            "cc_switch_all_providers_circuit_open"
        );
        assert!(body["error"]["message"].as_str().unwrap().contains("Alpha"));

        let (status, body) = status_and_body(make(ErrorProtocol::Gemini)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["error"]["code"], 503);
        assert_eq!(body["error"]["status"], "UNAVAILABLE");
        assert!(body["error"]["message"].as_str().unwrap().contains("Beta"));
    }

    #[test]
    fn all_down_message_without_probe_time() {
        assert_eq!(
            all_providers_down_message(&[], None),
            "CC Switch: all providers are unavailable (circuit breaker open or rate limited)."
        );
        assert_eq!(ErrorProtocol::from_app("codex"), ErrorProtocol::OpenAi);
        assert_eq!(ErrorProtocol::from_app("gemini"), ErrorProtocol::Gemini);
        assert_eq!(
            ErrorProtocol::from_app("claude-desktop"),
            ErrorProtocol::Anthropic
        );
    }

    #[tokio::test]
    async fn common_errors_map_to_expected_status() {
        for (err, expected) in [
            (
                ProxyError::ForwardFailed("x".into()),
                StatusCode::BAD_GATEWAY,
            ),
            (ProxyError::Timeout("x".into()), StatusCode::GATEWAY_TIMEOUT),
            (ProxyError::AuthError("x".into()), StatusCode::UNAUTHORIZED),
            (
                ProxyError::NoProvidersConfigured,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            (
                ProxyError::Internal("x".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ] {
            assert_eq!(status_and_body(err).await.0, expected);
        }
    }
}
