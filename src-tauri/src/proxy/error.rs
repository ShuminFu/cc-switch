use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("{}", crate::tr!("proxyError.alreadyRunning"))]
    AlreadyRunning,

    #[error("{}", crate::tr!("proxyError.notRunning"))]
    NotRunning,

    #[error("{}", crate::tr!("proxyError.bindFailed", msg = .0))]
    BindFailed(String),

    #[error("{}", crate::tr!("proxyError.stopTimeout"))]
    StopTimeout,

    #[error("{}", crate::tr!("proxyError.stopFailed", msg = .0))]
    StopFailed(String),

    #[error("{}", crate::tr!("proxyError.forwardFailed", msg = .0))]
    ForwardFailed(String),

    #[error("{}", crate::tr!("proxyError.noAvailableProvider"))]
    NoAvailableProvider,

    #[error("{}", crate::tr!("proxyError.allProvidersCircuitOpen"))]
    AllProvidersCircuitOpen,

    /// FEAT-11: the provider (every provider, with failover) has reached a
    /// configured spend limit; the message names the provider and limit.
    #[error("{0}")]
    SpendLimitReached(String),

    #[error("{}", crate::tr!("proxyError.noProvidersConfigured"))]
    NoProvidersConfigured,

    #[error("{}", crate::tr!("proxyError.upstream", status = .status, body = format!("{:?}", .body)))]
    UpstreamError { status: u16, body: Option<String> },

    #[error("{}", crate::tr!("proxyError.maxRetriesExceeded"))]
    MaxRetriesExceeded,

    #[error("{}", crate::tr!("proxyError.database", msg = .0))]
    DatabaseError(String),

    #[error("{}", crate::tr!("proxyError.config", msg = .0))]
    ConfigError(String),

    #[error("{}", crate::tr!("proxyError.transform", msg = .0))]
    TransformError(String),

    #[error("{}", crate::tr!("proxyError.invalidRequest", msg = .0))]
    InvalidRequest(String),

    #[error("{}", crate::tr!("proxyError.timeout", msg = .0))]
    Timeout(String),

    /// 认证错误
    #[error("{}", crate::tr!("proxyError.auth", msg = .0))]
    AuthError(String),

    #[error("{}", crate::tr!("proxyError.internal", msg = .0))]
    Internal(String),
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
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
                    ProxyError::SpendLimitReached(_) => {
                        (StatusCode::TOO_MANY_REQUESTS, self.to_string())
                    }
                    ProxyError::NoProvidersConfigured => {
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
                    ProxyError::AuthError(_) => (StatusCode::UNAUTHORIZED, self.to_string()),
                    ProxyError::Internal(_) => {
                        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string())
                    }
                    ProxyError::UpstreamError { .. } => unreachable!(),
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
}
