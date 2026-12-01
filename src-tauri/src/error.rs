use std::path::Path;
use std::sync::PoisonError;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("配置错误: {0}")]
    Config(String),
    #[error("无效输入: {0}")]
    InvalidInput(String),
    #[error("IO 错误: {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{context}: {source}")]
    IoContext {
        context: String,
        #[source]
        source: std::io::Error,
    },
    #[error("JSON 解析错误: {path}: {source}")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("JSON 序列化失败: {source}")]
    JsonSerialize {
        #[source]
        source: serde_json::Error,
    },
    #[error("TOML 解析错误: {path}: {source}")]
    Toml {
        path: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("锁获取失败: {0}")]
    Lock(String),
    #[error("MCP 校验失败: {0}")]
    McpValidation(String),
    #[error("{0}")]
    Message(String),
    #[error("HTTP {status}: {body}")]
    HttpStatus { status: u16, body: String },
    #[error("{zh} ({en})")]
    Localized {
        key: &'static str,
        zh: String,
        en: String,
    },
    #[error("数据库错误: {0}")]
    Database(String),
    #[error("OMO 配置文件不存在")]
    OmoConfigNotFound,
    #[error("所有供应商已熔断，无可用渠道")]
    AllProvidersCircuitOpen,
    #[error("未配置供应商")]
    NoProvidersConfigured,
    /// Every eligible provider has reached its daily/monthly spend limit.
    #[error("供应商已达到消费限额: {0}")]
    ProviderLimitExceeded(String),
    /// QA-04: a user-facing error with a stable `code` and interpolation
    /// `params`. The UI renders `backendErrors.<code>` from its locales;
    /// `message` is the English text for logs, the CLI and the local API.
    #[error("{message}")]
    Coded {
        code: &'static str,
        message: String,
        params: serde_json::Value,
    },
}

/// Stable sub-codes for MCP validation errors (REF-03), so the UI maps
/// errors by code instead of matching backend message text.
pub(crate) fn mcp_validation_code(message: &str) -> &'static str {
    let m = message.to_lowercase();
    if m.contains("command") {
        "MCP_COMMAND_REQUIRED"
    } else if m.contains("url") {
        "MCP_URL_REQUIRED"
    } else if m.contains("解析") || m.contains("toml") || m.contains("parse") {
        "MCP_CONFIG_PARSE"
    } else if m.contains("id 不能为空") || m.contains("id is empty") {
        "MCP_ID_REQUIRED"
    } else {
        "MCP_SPEC_INVALID"
    }
}

impl AppError {
    pub fn io(path: impl AsRef<Path>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.as_ref().display().to_string(),
            source,
        }
    }

    pub fn json(path: impl AsRef<Path>, source: serde_json::Error) -> Self {
        Self::Json {
            path: path.as_ref().display().to_string(),
            source,
        }
    }

    pub fn toml(path: impl AsRef<Path>, source: toml::de::Error) -> Self {
        Self::Toml {
            path: path.as_ref().display().to_string(),
            source,
        }
    }

    pub fn localized(key: &'static str, zh: impl Into<String>, en: impl Into<String>) -> Self {
        Self::Localized {
            key,
            zh: zh.into(),
            en: en.into(),
        }
    }

    /// QA-04: user-facing error `code` (an entry of `backendErrors` in the
    /// locales and of docs/dev/error-codes.md) with its English `message`.
    /// `params` must be a JSON object; its values fill the translation.
    pub fn coded(
        code: &'static str,
        message: impl Into<String>,
        params: serde_json::Value,
    ) -> Self {
        debug_assert!(params.is_object(), "params of {code} must be an object");
        Self::Coded {
            code,
            message: message.into(),
            params,
        }
    }

    /// `OPERATION_FAILED`: `action` (a `backendErrors.actions` key) failed
    /// with `detail` (the underlying error, shown as is).
    pub fn failed(action: &'static str, detail: impl std::fmt::Display) -> Self {
        let detail = detail.to_string();
        Self::coded(
            "OPERATION_FAILED",
            format!("{action} failed: {detail}"),
            serde_json::json!({ "action": action, "detail": detail }),
        )
    }

    /// `NOT_FOUND`: no `kind` (a `backendErrors.kinds` key) with this `id`.
    pub fn not_found(kind: &'static str, id: impl Into<String>) -> Self {
        let id = id.into();
        Self::coded(
            "NOT_FOUND",
            format!("{kind} not found: {id}"),
            serde_json::json!({ "kind": kind, "id": id }),
        )
    }
}

impl<T> From<PoisonError<T>> for AppError {
    fn from(err: PoisonError<T>) -> Self {
        Self::Lock(err.to_string())
    }
}

impl From<String> for AppError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl From<&str> for AppError {
    fn from(message: &str) -> Self {
        Self::Message(message.to_string())
    }
}

impl From<anyhow::Error> for AppError {
    fn from(err: anyhow::Error) -> Self {
        Self::Message(format!("{err:#}"))
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Database(err.to_string())
    }
}

impl From<AppError> for String {
    fn from(err: AppError) -> Self {
        err.to_string()
    }
}

impl AppError {
    /// Stable, machine-readable error code (REF-03). The frontend maps these
    /// to i18n keys instead of matching message text.
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Config(_) => "CONFIG",
            AppError::InvalidInput(_) => "INVALID_INPUT",
            AppError::Io { .. } | AppError::IoContext { .. } => "IO",
            AppError::Json { .. } => "JSON_PARSE",
            AppError::JsonSerialize { .. } => "JSON_SERIALIZE",
            AppError::Toml { .. } => "TOML_PARSE",
            AppError::Lock(_) => "LOCK",
            AppError::McpValidation(msg) => mcp_validation_code(msg),
            AppError::Message(_) => "MESSAGE",
            AppError::HttpStatus { .. } => "HTTP_STATUS",
            AppError::Localized { key, .. } => key,
            AppError::Database(_) => "DATABASE",
            AppError::OmoConfigNotFound => "OMO_CONFIG_NOT_FOUND",
            AppError::AllProvidersCircuitOpen => "ALL_PROVIDERS_CIRCUIT_OPEN",
            AppError::NoProvidersConfigured => "NO_PROVIDERS_CONFIGURED",
            AppError::ProviderLimitExceeded(_) => "PROVIDER_LIMIT_EXCEEDED",
            AppError::Coded { code, .. } => code,
        }
    }

    /// Structured parameters for interpolation in localized messages.
    pub fn params(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            AppError::Io { path, .. }
            | AppError::Json { path, .. }
            | AppError::Toml { path, .. } => {
                json!({ "path": path })
            }
            AppError::HttpStatus { status, .. } => json!({ "status": status }),
            AppError::Localized { zh, en, .. } => json!({ "zh": zh, "en": en }),
            AppError::ProviderLimitExceeded(providers) => json!({ "providers": providers }),
            AppError::Coded { params, .. } => params.clone(),
            _ => json!({}),
        }
    }
}

/// Serialized as `{ "code", "message", "params" }` so the frontend can branch
/// on `code` (see `src/lib/tauri.ts`); `message` keeps the human text.
impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("AppError", 3)?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.to_string())?;
        state.serialize_field("params", &self.params())?;
        state.end()
    }
}

/// 格式化为 JSON 错误字符串，前端可解析为结构化错误
pub fn format_skill_error(
    code: &str,
    context: &[(&str, &str)],
    suggestion: Option<&str>,
) -> String {
    use serde_json::json;

    let mut ctx_map = serde_json::Map::new();
    for (key, value) in context {
        ctx_map.insert(key.to_string(), json!(value));
    }

    let error_obj = json!({
        "code": code,
        "context": ctx_map,
        "suggestion": suggestion,
    });

    serde_json::to_string(&error_obj).unwrap_or_else(|_| {
        // 如果 JSON 序列化失败，返回简单格式
        format!("ERROR:{code}")
    })
}

#[cfg(test)]
mod serialize_tests {
    use super::*;

    #[test]
    fn serializes_code_message_and_params() {
        let v = serde_json::to_value(AppError::InvalidInput("bad".into())).unwrap();
        assert_eq!(v["code"], "INVALID_INPUT");
        assert_eq!(v["message"], "无效输入: bad");
        assert!(v["params"].is_object());

        let v = serde_json::to_value(AppError::localized(
            "usage_script.timeout",
            "超时",
            "timeout",
        ))
        .unwrap();
        assert_eq!(v["code"], "usage_script.timeout");
        assert_eq!(v["params"]["en"], "timeout");
    }
}

#[cfg(test)]
mod mcp_code_tests {
    use super::*;

    #[test]
    fn mcp_validation_errors_have_stable_codes() {
        let cases = [
            (
                "stdio 类型的 MCP 服务器缺少 command 字段",
                "MCP_COMMAND_REQUIRED",
            ),
            ("http 类型的 MCP 服务器缺少 url 字段", "MCP_URL_REQUIRED"),
            ("sse 类型的 MCP 服务器缺少 url 字段", "MCP_URL_REQUIRED"),
            ("解析 ~/.codex/config.toml 失败: x", "MCP_CONFIG_PARSE"),
            ("MCP 服务器连接定义必须为 JSON 对象", "MCP_SPEC_INVALID"),
            (
                "MCP 服务器 type 必须是 'stdio'、'http' 或 'sse'",
                "MCP_SPEC_INVALID",
            ),
            ("MCP 服务器 ID 不能为空", "MCP_ID_REQUIRED"),
        ];
        for (msg, code) in cases {
            assert_eq!(AppError::McpValidation(msg.into()).code(), code, "{msg}");
        }
        // Every MCP validation message in the validator maps to a known code.
        for spec in [
            serde_json::json!(1),
            serde_json::json!({"type": "ws"}),
            serde_json::json!({"type": "stdio"}),
            serde_json::json!({"type": "http"}),
        ] {
            let err = crate::mcp::validate_server_spec(&spec).unwrap_err();
            assert!(err.code().starts_with("MCP_"), "{err}");
        }
    }
}
