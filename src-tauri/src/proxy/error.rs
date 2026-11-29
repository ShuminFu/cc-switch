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
    UpstreamError {
        status: u16,
        body: Option<String>,
        /// 需透传给客户端的上游响应头（白名单，PRX-04）。
        headers: Vec<(String, String)>,
    },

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

    /// 请求体（或其解压后内容）超过上限
    #[error("请求体过大: {0}")]
    PayloadTooLarge(String),

    /// 供应商达到消费上限（FEAT-01）
    #[error("已达到消费上限: {0}")]
    BudgetExceeded(String),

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

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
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
                // 单一状态码表（PRX-09）：与日志/Codex 路径共用 map_proxy_error_to_status
                let http_status =
                    StatusCode::from_u16(super::error_mapper::map_proxy_error_to_status(&self))
                        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
                (
                    http_status,
                    proxy_error_body(http_status, &self.to_string()),
                )
            }
        };

        let mut response = (status, Json(body)).into_response();
        if let ProxyError::UpstreamError { headers, .. } = &self {
            append_forwarded_headers(response.headers_mut(), headers);
        }
        response
    }
}

/// 本地代理产生的错误体（PRX-09）。
///
/// 同一个结构同时满足三种客户端协议，无需知道请求来自哪个 CLI：
/// - Anthropic：顶层 `type: "error"`，`error.type` 取官方错误类型；
/// - OpenAI：读取 `error.message` / `error.type` / `error.code`；
/// - Gemini：读取 `error.code`（数字）/ `error.message` / `error.status`。
pub(crate) fn proxy_error_body(status: StatusCode, message: &str) -> serde_json::Value {
    let (anthropic_type, grpc_status) = match status.as_u16() {
        400 | 422 => ("invalid_request_error", "INVALID_ARGUMENT"),
        401 => ("authentication_error", "UNAUTHENTICATED"),
        403 => ("permission_error", "PERMISSION_DENIED"),
        404 => ("not_found_error", "NOT_FOUND"),
        409 => ("invalid_request_error", "ALREADY_EXISTS"),
        413 => ("request_too_large", "INVALID_ARGUMENT"),
        429 => ("rate_limit_error", "RESOURCE_EXHAUSTED"),
        503 | 529 => ("overloaded_error", "UNAVAILABLE"),
        504 => ("api_error", "DEADLINE_EXCEEDED"),
        _ => ("api_error", "INTERNAL"),
    };
    json!({
        "type": "error",
        "error": {
            "type": anthropic_type,
            "message": message,
            "code": status.as_u16(),
            "status": grpc_status,
            "source": "cc-switch-proxy",
        }
    })
}

/// 把白名单内的上游错误响应头（`retry-after`、限流头、request-id）写回客户端响应（PRX-04）。
pub(crate) fn append_forwarded_headers(
    target: &mut axum::http::HeaderMap,
    headers: &[(String, String)],
) {
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (
            axum::http::HeaderName::from_bytes(name.as_bytes()),
            axum::http::HeaderValue::from_str(value),
        ) {
            target.append(name, value);
        }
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
mod protocol_shape_tests {
    use super::*;
    use axum::response::IntoResponse;
    use http_body_util::BodyExt;

    async fn body_of(err: ProxyError) -> (u16, serde_json::Value) {
        let resp = err.into_response();
        let status = resp.status().as_u16();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn every_local_variant_has_a_protocol_neutral_shape() {
        let cases = vec![
            (
                ProxyError::InvalidRequest("x".into()),
                400,
                "invalid_request_error",
            ),
            (ProxyError::AuthError("x".into()), 502, "api_error"),
            (ProxyError::Timeout("x".into()), 504, "api_error"),
            (ProxyError::NoAvailableProvider, 503, "overloaded_error"),
            (
                ProxyError::BudgetExceeded("x".into()),
                429,
                "rate_limit_error",
            ),
            (
                ProxyError::PayloadTooLarge("x".into()),
                413,
                "request_too_large",
            ),
            (ProxyError::Internal("x".into()), 500, "api_error"),
        ];
        for (err, status, kind) in cases {
            let label = format!("{err:?}");
            let (got_status, body) = body_of(err).await;
            assert_eq!(got_status, status, "{label}");
            // Anthropic
            assert_eq!(body["type"], "error", "{label}");
            assert_eq!(body["error"]["type"], kind, "{label}");
            // OpenAI / Gemini
            assert!(body["error"]["message"].is_string(), "{label}");
            assert_eq!(body["error"]["code"], status, "{label}");
            assert!(body["error"]["status"].is_string(), "{label}");
        }
    }
}
