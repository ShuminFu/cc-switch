use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::borrow::Cow;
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

    /// Display 只展示截断后的上游响应体（最多 500 字符），
    /// 不使用 Debug 格式；完整响应体仍保留在 `body` 字段中供透传与错误识别使用。
    #[error("上游错误 (状态码 {status}){}", fmt_upstream_body(.body))]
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

    /// 客户端请求体超过本地代理的大小上限
    #[error("请求体过大")]
    PayloadTooLarge,

    #[error("超时: {0}")]
    Timeout(String),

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
}

/// `ProxyError::UpstreamError` 的 Display 中最多展示的上游响应体字符数。
///
/// 该文本会进入 `ProxyStatus.last_error`、provider 健康度和日志，上游 body 可能很大
/// （例如 HTML 错误页），这里只保留足以定位问题的前缀。
const UPSTREAM_BODY_DISPLAY_MAX_CHARS: usize = 500;

/// 渲染 `UpstreamError` Display 的响应体后缀：有内容时为 `": <截断后的 body>"`，否则为空。
fn fmt_upstream_body(body: &Option<String>) -> String {
    match body.as_deref().map(str::trim) {
        Some(body) if !body.is_empty() => format!(
            ": {}",
            truncate_chars_with_ellipsis(body, UPSTREAM_BODY_DISPLAY_MAX_CHARS)
        ),
        _ => String::new(),
    }
}

/// 按字符（而非字节）截断文本，保证不会切在 UTF-8 多字节字符中间。
///
/// 超出 `max_chars` 时保留前 `max_chars - 1` 个字符并追加 `…`，
/// 因此结果的字符数始终不超过 `max_chars`；未超出时原样返回。
pub(crate) fn truncate_chars_with_ellipsis(text: &str, max_chars: usize) -> Cow<'_, str> {
    if text.char_indices().nth(max_chars).is_none() {
        return Cow::Borrowed(text);
    }
    if max_chars == 0 {
        return Cow::Borrowed("");
    }
    let cut = text
        .char_indices()
        .nth(max_chars - 1)
        .map_or(text.len(), |(idx, _)| idx);
    Cow::Owned(format!("{}…", &text[..cut]))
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
                    ProxyError::PayloadTooLarge => {
                        (StatusCode::PAYLOAD_TOO_LARGE, self.to_string())
                    }
                    ProxyError::Timeout(_) => (StatusCode::GATEWAY_TIMEOUT, self.to_string()),
                    ProxyError::StreamIdleTimeout(_) => {
                        (StatusCode::GATEWAY_TIMEOUT, self.to_string())
                    }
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

    #[test]
    fn payload_too_large_into_response_is_413() {
        let response = ProxyError::PayloadTooLarge.into_response();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[test]
    fn invalid_request_into_response_is_400() {
        let response = ProxyError::InvalidRequest("bad json".into()).into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn upstream_error_display_is_bounded_and_not_debug() {
        // 超长 body（含多字节字符）：Display 截断且不走 Debug 格式
        let huge_body = format!("{}{}", "错".repeat(300), "x\"y\n".repeat(20_000));
        let error = ProxyError::UpstreamError {
            status: 502,
            body: Some(huge_body.clone()),
        };
        let display = error.to_string();
        assert!(
            display.starts_with("上游错误 (状态码 502): 错错"),
            "{display}"
        );
        assert!(display.ends_with('…'), "{display}");
        assert!(
            display.chars().count() <= 550,
            "{}",
            display.chars().count()
        );
        assert!(!display.contains("Some("), "{display}");
        assert!(
            !display.contains("\\\""),
            "Debug escaping leaked: {display}"
        );

        // 短 body 原样展示
        let error = ProxyError::UpstreamError {
            status: 429,
            body: Some(r#"{"error":{"message":"rate limited"}}"#.to_string()),
        };
        assert_eq!(
            error.to_string(),
            r#"上游错误 (状态码 429): {"error":{"message":"rate limited"}}"#
        );

        // 无 body / 空白 body：不带后缀
        let error = ProxyError::UpstreamError {
            status: 500,
            body: None,
        };
        assert_eq!(error.to_string(), "上游错误 (状态码 500)");
        let error = ProxyError::UpstreamError {
            status: 500,
            body: Some("  \n".to_string()),
        };
        assert_eq!(error.to_string(), "上游错误 (状态码 500)");

        // 透传给客户端的响应体不受 Display 截断影响
        let error = ProxyError::UpstreamError {
            status: 502,
            body: Some(huge_body),
        };
        assert_eq!(error.into_response().status(), StatusCode::BAD_GATEWAY);
    }

    #[test]
    fn truncate_chars_with_ellipsis_is_char_safe() {
        assert_eq!(truncate_chars_with_ellipsis("abc", 3), "abc");
        assert_eq!(truncate_chars_with_ellipsis("abcd", 3), "ab…");
        assert_eq!(truncate_chars_with_ellipsis("错误信息", 3), "错误…");
        assert_eq!(truncate_chars_with_ellipsis("错误信息", 4), "错误信息");
        assert_eq!(truncate_chars_with_ellipsis("", 0), "");
        assert_eq!(truncate_chars_with_ellipsis("a", 0), "");
        assert!(matches!(
            truncate_chars_with_ellipsis("short", 10),
            Cow::Borrowed("short")
        ));
    }
}
