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
            AppError::McpValidation(_) => "MCP_VALIDATION",
            AppError::Message(_) => "MESSAGE",
            AppError::HttpStatus { .. } => "HTTP_STATUS",
            AppError::Localized { key, .. } => key,
            AppError::Database(_) => "DATABASE",
            AppError::OmoConfigNotFound => "OMO_CONFIG_NOT_FOUND",
            AppError::AllProvidersCircuitOpen => "ALL_PROVIDERS_CIRCUIT_OPEN",
            AppError::NoProvidersConfigured => "NO_PROVIDERS_CONFIGURED",
            AppError::ProviderLimitExceeded(_) => "PROVIDER_LIMIT_EXCEEDED",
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
