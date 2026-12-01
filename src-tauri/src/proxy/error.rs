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

    #[error("所有供应商已熔断，无可用渠道")]
    AllProvidersCircuitOpen,

    #[error("未配置供应商")]
    NoProvidersConfigured,

    #[allow(dead_code)]
    #[error("Provider不健康: {0}")]
    ProviderUnhealthy(String),

    #[error("上游错误 (状态码 {status}): {body:?}")]
    UpstreamError { status: u16, body: Option<String> },

    #[error("超过最大重试次数")]
    MaxRetriesExceeded,

    #[error("数据库错误: {0}")]
    DatabaseError(String),

    #[error("配置错误: {0}")]
    ConfigError(String),

    #[allow(dead_code)]
    #[error("格式转换错误: {0}")]
    TransformError(String),

    #[allow(dead_code)]
    #[error("无效的请求: {0}")]
    InvalidRequest(String),

    #[error("超时: {0}")]
    Timeout(String),

    /// 客户端请求本身有误（如请求体不是合法 JSON），重试无意义（CCS-508）
    #[error("无效的客户端请求: {0}")]
    BadRequest(String),

    /// 请求体超过本地代理的大小上限（CCS-402）
    #[error("请求体超过本地代理上限 ({0} 字节)")]
    PayloadTooLarge(usize),

    /// 流式响应空闲超时
    #[allow(dead_code)]
    #[error("流式响应空闲超时: {0}秒无数据")]
    StreamIdleTimeout(u64),

    /// 认证错误
    #[error("认证失败: {0}")]
    AuthError(String),

    #[allow(dead_code)]
    #[error("内部错误: {0}")]
    Internal(String),

    /// Routing policy excluded every provider (all rate limited, budget
    /// blocked …); answered locally (CCS-704, CCS-701).
    #[error("{message}")]
    RouteUnavailable {
        status: u16,
        message: String,
        retry_after_secs: Option<u64>,
        /// The exhausted budget, sent as `x-cc-switch-budget` (CCS-1011).
        budget_scope: Option<String>,
    },
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
        if let ProxyError::RouteUnavailable {
            status,
            message,
            retry_after_secs,
            budget_scope,
        } = &self
        {
            let http_status =
                StatusCode::from_u16(*status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
            let body = json!({
                "error": {
                    "message": message,
                    "type": if *status == 429 { "rate_limit_error" } else { "proxy_error" },
                }
            });
            let mut response = (http_status, Json(body)).into_response();
            if let Some(secs) = retry_after_secs {
                if let Ok(value) = axum::http::HeaderValue::from_str(&secs.to_string()) {
                    response
                        .headers_mut()
                        .insert(axum::http::header::RETRY_AFTER, value);
                }
            }
            if let Some(scope) = budget_scope {
                if let Ok(value) = axum::http::HeaderValue::from_str(scope) {
                    response
                        .headers_mut()
                        .insert(crate::proxy::routing::budget::BUDGET_HEADER, value);
                }
            }
            return response;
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
                    ProxyError::AllProvidersCircuitOpen => {
                        (StatusCode::SERVICE_UNAVAILABLE, self.to_string())
                    }
                    ProxyError::NoProvidersConfigured => {
                        (StatusCode::SERVICE_UNAVAILABLE, self.to_string())
                    }
                    ProxyError::ProviderUnhealthy(_) => {
                        (StatusCode::SERVICE_UNAVAILABLE, self.to_string())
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
                    ProxyError::BadRequest(_) => (StatusCode::BAD_REQUEST, self.to_string()),
                    ProxyError::PayloadTooLarge(_) => {
                        (StatusCode::PAYLOAD_TOO_LARGE, self.to_string())
                    }
                    ProxyError::StreamIdleTimeout(_) => {
                        (StatusCode::GATEWAY_TIMEOUT, self.to_string())
                    }
                    ProxyError::AuthError(_) => (StatusCode::UNAUTHORIZED, self.to_string()),
                    ProxyError::Internal(_) => {
                        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string())
                    }
                    ProxyError::UpstreamError { .. } | ProxyError::RouteUnavailable { .. } => {
                        unreachable!()
                    }
                };

                let error_body = json!({
                    "error": {
                        "message": message,
                        "type": "proxy_error",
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
    #[allow(dead_code)]
    ClientAbort, // 客户端主动中断
}

/// 判断错误是否可重试
#[allow(dead_code)]
pub fn categorize_error(error: &reqwest::Error) -> ErrorCategory {
    if error.is_timeout() || error.is_connect() {
        return ErrorCategory::Retryable;
    }

    if let Some(status) = error.status() {
        if status.is_server_error() {
            ErrorCategory::Retryable
        } else if status.is_client_error() {
            ErrorCategory::NonRetryable
        } else {
            ErrorCategory::Retryable
        }
    } else {
        ErrorCategory::Retryable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn parts(err: ProxyError) -> (StatusCode, serde_json::Value) {
        let resp = err.into_response();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn maps_proxy_errors_to_http_status() {
        let cases = [
            (ProxyError::AlreadyRunning, StatusCode::CONFLICT),
            (ProxyError::NotRunning, StatusCode::SERVICE_UNAVAILABLE),
            (
                ProxyError::BindFailed("x".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
            (
                ProxyError::ForwardFailed("x".into()),
                StatusCode::BAD_GATEWAY,
            ),
            (
                ProxyError::NoAvailableProvider,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            (
                ProxyError::AllProvidersCircuitOpen,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            (
                ProxyError::MaxRetriesExceeded,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            (ProxyError::ConfigError("x".into()), StatusCode::BAD_REQUEST),
            (
                ProxyError::InvalidRequest("x".into()),
                StatusCode::BAD_REQUEST,
            ),
            (
                ProxyError::TransformError("x".into()),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (ProxyError::Timeout("x".into()), StatusCode::GATEWAY_TIMEOUT),
            (
                ProxyError::PayloadTooLarge(1),
                StatusCode::PAYLOAD_TOO_LARGE,
            ),
            (ProxyError::BadRequest("x".into()), StatusCode::BAD_REQUEST),
            (
                ProxyError::StreamIdleTimeout(5),
                StatusCode::GATEWAY_TIMEOUT,
            ),
            (ProxyError::AuthError("x".into()), StatusCode::UNAUTHORIZED),
            (
                ProxyError::Internal("x".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ];
        for (err, expected) in cases {
            let message = err.to_string();
            let (status, body) = parts(err).await;
            assert_eq!(status, expected, "{message}");
            assert_eq!(body["error"]["type"], "proxy_error");
            assert_eq!(body["error"]["message"], message);
        }
    }

    #[tokio::test]
    async fn upstream_json_errors_are_passed_through() {
        let body = r#"{"error":{"type":"rate_limit_error","message":"slow down"}}"#;
        let (status, json) = parts(ProxyError::UpstreamError {
            status: 429,
            body: Some(body.into()),
        })
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(json["error"]["type"], "rate_limit_error");
    }

    #[tokio::test]
    async fn upstream_non_json_and_invalid_status_are_wrapped() {
        let (status, json) = parts(ProxyError::UpstreamError {
            status: 502,
            body: Some("<html>bad gateway</html>".into()),
        })
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(json["error"]["type"], "upstream_error");
        assert_eq!(json["error"]["message"], "<html>bad gateway</html>");

        // Out-of-range status codes fall back to 502.
        let (status, json) = parts(ProxyError::UpstreamError {
            status: 1000,
            body: None,
        })
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert!(json["error"]["message"].as_str().unwrap().contains("1000"));
    }

    #[tokio::test]
    async fn connection_errors_are_retryable() {
        // Nothing listens on port 9 (discard) on the loopback interface.
        let err = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get("http://127.0.0.1:9/")
            .timeout(std::time::Duration::from_secs(2))
            .send()
            .await
            .unwrap_err();
        assert_eq!(categorize_error(&err), ErrorCategory::Retryable);
    }
}
