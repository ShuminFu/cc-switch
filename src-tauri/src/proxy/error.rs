use axum::{
    http::{HeaderMap, HeaderName, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use thiserror::Error;

/// 透传给客户端的上游响应头（过滤后的白名单）
///
/// 仅保留对客户端退避/排障有意义的头：`retry-after`、`retry-after-ms`、
/// `x-should-retry`、`request-id`、`x-request-id`、`anthropic-ratelimit-*`、
/// `x-ratelimit-*`。SDK 依赖这些头决定退避时长，用户依赖 request id 向供应商报障。
#[derive(Debug, Clone, Default)]
pub struct UpstreamHeaders(Option<Box<HeaderMap>>);

impl UpstreamHeaders {
    /// 从上游响应头中提取白名单头；没有命中时不分配内存
    pub fn from_response(headers: &HeaderMap) -> Self {
        let mut kept = HeaderMap::new();
        for (name, value) in headers.iter() {
            if is_relayed_upstream_header(name) {
                kept.append(name.clone(), value.clone());
            }
        }
        if kept.is_empty() {
            Self(None)
        } else {
            Self(Some(Box::new(kept)))
        }
    }

    /// 把白名单头写入客户端响应（覆盖同名头）
    pub fn apply_to(&self, target: &mut HeaderMap) {
        if let Some(map) = self.0.as_deref() {
            for name in map.keys() {
                target.remove(name);
            }
            for (name, value) in map.iter() {
                target.append(name.clone(), value.clone());
            }
        }
    }
}

fn is_relayed_upstream_header(name: &HeaderName) -> bool {
    let name = name.as_str();
    matches!(
        name,
        "retry-after" | "retry-after-ms" | "x-should-retry" | "request-id" | "x-request-id"
    ) || name.starts_with("anthropic-ratelimit-")
        || name.starts_with("x-ratelimit-")
}

/// 上游在 2xx 响应体或流事件中报告的语义失败类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamFailureKind {
    /// 限流 / 配额：429，可重试
    RateLimit,
    /// 过载：529，可重试
    Overloaded,
    /// 上游服务端错误：502，可重试
    ServerError,
    /// 请求本身非法（含上下文超长）：400，不可重试
    InvalidRequest,
    /// 认证失败：401
    Authentication,
    /// 权限不足：403
    Permission,
    /// 无法识别的失败：502，可重试
    Unknown,
}

impl UpstreamFailureKind {
    /// 依据上游错误的 `code` / `type` 标识归类（按顺序取第一个可识别的标识）
    pub fn classify<'a>(identifiers: impl IntoIterator<Item = Option<&'a str>>) -> Self {
        identifiers
            .into_iter()
            .flatten()
            .map(Self::from_identifier)
            .find(|kind| *kind != Self::Unknown)
            .unwrap_or(Self::Unknown)
    }

    fn from_identifier(identifier: &str) -> Self {
        let id = identifier.trim().to_ascii_lowercase();
        match id.as_str() {
            "rate_limit_exceeded"
            | "rate_limit_error"
            | "rate_limit"
            | "rate_limited"
            | "insufficient_quota"
            | "too_many_requests"
            | "resource_exhausted" => Self::RateLimit,
            "overloaded_error"
            | "overloaded"
            | "server_is_overloaded"
            | "slow_down"
            | "service_unavailable"
            | "unavailable" => Self::Overloaded,
            "server_error"
            | "api_error"
            | "internal_error"
            | "internal_server_error"
            | "internal" => Self::ServerError,
            "invalid_request_error"
            | "invalid_request"
            | "context_length_exceeded"
            | "invalid_prompt"
            | "invalid_argument"
            | "string_above_max_length"
            | "bad_request"
            | "request_too_large" => Self::InvalidRequest,
            "authentication_error" | "invalid_api_key" | "unauthenticated" | "unauthorized" => {
                Self::Authentication
            }
            "permission_error" | "permission_denied" | "forbidden" => Self::Permission,
            _ => Self::Unknown,
        }
    }

    /// 依据数字错误码（部分网关用 HTTP 状态码作为 `code`）归类
    pub fn from_status(status: u64) -> Self {
        match status {
            429 => Self::RateLimit,
            503 | 529 => Self::Overloaded,
            400 | 413 | 422 => Self::InvalidRequest,
            401 => Self::Authentication,
            403 => Self::Permission,
            500..=599 => Self::ServerError,
            _ => Self::Unknown,
        }
    }

    /// 返回给客户端的 HTTP 状态码
    pub fn http_status(self) -> u16 {
        match self {
            Self::RateLimit => 429,
            Self::Overloaded => 529,
            Self::ServerError | Self::Unknown => 502,
            Self::InvalidRequest => 400,
            Self::Authentication => 401,
            Self::Permission => 403,
        }
    }

    /// 换一家 provider 是否可能成功
    pub fn is_retryable(self) -> bool {
        !matches!(self, Self::InvalidRequest)
    }

    /// Anthropic 协议的错误类型名（客户端错误体使用）
    pub fn error_type(self) -> &'static str {
        match self {
            Self::RateLimit => "rate_limit_error",
            Self::Overloaded => "overloaded_error",
            Self::ServerError | Self::Unknown => "api_error",
            Self::InvalidRequest => "invalid_request_error",
            Self::Authentication => "authentication_error",
            Self::Permission => "permission_error",
        }
    }
}

impl std::fmt::Display for UpstreamFailureKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.error_type())
    }
}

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
        /// 需要透传给客户端的上游响应头（白名单）
        headers: UpstreamHeaders,
    },

    /// 上游在 2xx 响应体或流事件中报告的语义失败（限流、过载、请求非法等）
    #[error("上游返回失败 ({kind}): {message}")]
    UpstreamFailure {
        kind: UpstreamFailureKind,
        /// 上游原始错误码 / 类型（如 `rate_limit_exceeded`）
        code: Option<String>,
        message: String,
        headers: UpstreamHeaders,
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

    /// 请求体超过本地代理允许的最大长度
    #[error("请求体过大: {0}")]
    PayloadTooLarge(String),

    /// 流式响应空闲超时
    #[allow(dead_code)]
    #[error("流式响应空闲超时: {0}秒无数据")]
    StreamIdleTimeout(u64),

    /// 认证错误
    #[error("认证失败: {0}")]
    AuthError(String),

    /// 请求来源不被允许（浏览器来源 / Host 不匹配）
    #[error("禁止访问: {0}")]
    Forbidden(String),

    #[allow(dead_code)]
    #[error("内部错误: {0}")]
    Internal(String),
}

impl ProxyError {
    /// 根据上游错误对象（`{type, code, message}` 形状）构造结构化语义失败
    pub fn upstream_failure(
        error: &Value,
        fallback_code: Option<&str>,
        fallback_message: &str,
        headers: UpstreamHeaders,
    ) -> Self {
        let type_id = error.get("type").and_then(Value::as_str);
        let code_id = error
            .get("code")
            .and_then(Value::as_str)
            .filter(|code| !code.trim().is_empty());
        let mut kind = UpstreamFailureKind::classify([code_id, type_id, fallback_code]);
        if kind == UpstreamFailureKind::Unknown {
            if let Some(numeric) = error.get("code").and_then(Value::as_u64) {
                kind = UpstreamFailureKind::from_status(numeric);
            }
        }
        // "error" 是事件名而非错误类型，不作为错误码回显
        let code = code_id
            .or(type_id.filter(|t| *t != "error"))
            .or(fallback_code)
            .map(str::to_string);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.as_str())
            .filter(|message| !message.trim().is_empty())
            .unwrap_or(fallback_message)
            .to_string();
        ProxyError::UpstreamFailure {
            kind,
            code,
            message,
            headers,
        }
    }

    /// 需要透传给客户端的上游响应头
    pub fn upstream_headers(&self) -> Option<&UpstreamHeaders> {
        match self {
            ProxyError::UpstreamError { headers, .. }
            | ProxyError::UpstreamFailure { headers, .. } => Some(headers),
            _ => None,
        }
    }
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
        let relayed_headers = self.upstream_headers().cloned();
        let (status, body) = match &self {
            ProxyError::UpstreamFailure {
                kind,
                code,
                message,
                ..
            } => {
                let http_status =
                    StatusCode::from_u16(kind.http_status()).unwrap_or(StatusCode::BAD_GATEWAY);
                let mut error = json!({
                    "type": kind.error_type(),
                    "message": message,
                });
                if let Some(code) = code {
                    error["code"] = Value::String(code.clone());
                }
                (http_status, json!({ "type": "error", "error": error }))
            }
            ProxyError::InvalidRequest(message) => (
                StatusCode::BAD_REQUEST,
                json!({
                    "type": "error",
                    "error": {
                        "type": "invalid_request_error",
                        "message": message,
                    }
                }),
            ),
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
                    ProxyError::Timeout(_) => (StatusCode::GATEWAY_TIMEOUT, self.to_string()),
                    ProxyError::PayloadTooLarge(_) => {
                        (StatusCode::PAYLOAD_TOO_LARGE, self.to_string())
                    }
                    ProxyError::StreamIdleTimeout(_) => {
                        (StatusCode::GATEWAY_TIMEOUT, self.to_string())
                    }
                    ProxyError::AuthError(_) => (StatusCode::UNAUTHORIZED, self.to_string()),
                    ProxyError::Forbidden(_) => (StatusCode::FORBIDDEN, self.to_string()),
                    ProxyError::Internal(_) => {
                        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string())
                    }
                    ProxyError::UpstreamError { .. }
                    | ProxyError::UpstreamFailure { .. }
                    | ProxyError::InvalidRequest(_) => unreachable!(),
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

        let mut response = (status, Json(body)).into_response();
        if let Some(headers) = relayed_headers {
            headers.apply_to(response.headers_mut());
        }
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
