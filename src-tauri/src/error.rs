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
    /// [`Self::Localized`] whose translation needs values (`{{name}}` in the
    /// frontend locale); they are sent as the command error's `params`.
    #[error("{zh} ({en})")]
    LocalizedWithParams {
        key: &'static str,
        zh: String,
        en: String,
        params: Vec<(&'static str, String)>,
    },
    #[error("数据库错误: {0}")]
    Database(String),
    #[error("OMO 配置文件不存在")]
    OmoConfigNotFound,
    #[error("所有供应商已熔断，无可用渠道")]
    AllProvidersCircuitOpen,
    #[error("未配置供应商")]
    NoProvidersConfigured,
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

    /// [`Self::localized`] with translation parameters.
    pub fn localized_with_params(
        key: &'static str,
        zh: impl Into<String>,
        en: impl Into<String>,
        params: Vec<(&'static str, String)>,
    ) -> Self {
        Self::LocalizedWithParams {
            key,
            zh: zh.into(),
            en: en.into(),
            params,
        }
    }
}

impl<T> From<PoisonError<T>> for AppError {
    fn from(err: PoisonError<T>) -> Self {
        Self::Lock(err.to_string())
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

impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

/// Error returned by Tauri commands as a structured object (CCS-197):
/// `{ code, key?, params, message }`. The frontend translates by `key` (an
/// i18n key) or by `code` + `params`, and shows `message` (already rendered in
/// the UI language) only as a fallback, so rewording a backend message no
/// longer breaks the frontend's translation. `Display` is the message, for logs.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CommandError {
    /// Stable machine-readable category, e.g. `http_status`, `localized`.
    pub code: &'static str,
    /// i18n key of the message, when the backend has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<&'static str>,
    /// Values the translation or the code-based handling needs.
    pub params: serde_json::Map<String, serde_json::Value>,
    /// Human-readable message in the resolved UI language.
    pub message: String,
}

impl CommandError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            key: None,
            params: serde_json::Map::new(),
            message: message.into(),
        }
    }

    pub fn with_param(mut self, name: &str, value: impl Into<serde_json::Value>) -> Self {
        self.params.insert(name.to_string(), value.into());
        self
    }

    /// Convert an [`AppError`], rendering `Localized` messages for `language`.
    pub fn from_app_error(err: AppError, language: &str) -> Self {
        let code = err.code();
        match err {
            AppError::Localized { key, zh, en } => Self {
                key: Some(key),
                ..Self::new(
                    code,
                    crate::settings::localized_text(language, &zh, &en).to_string(),
                )
            },
            AppError::LocalizedWithParams {
                key,
                zh,
                en,
                params,
            } => params.into_iter().fold(
                Self {
                    key: Some(key),
                    ..Self::new(
                        code,
                        crate::settings::localized_text(language, &zh, &en).to_string(),
                    )
                },
                |err, (name, value)| err.with_param(name, value),
            ),
            AppError::HttpStatus { status, body } => {
                Self::new(code, format!("HTTP {status}: {body}")).with_param("status", status)
            }
            other => Self::new(code, other.to_string()),
        }
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CommandError {}

impl From<AppError> for CommandError {
    fn from(err: AppError) -> Self {
        Self::from_app_error(err, &crate::settings::resolve_locale())
    }
}

impl From<String> for CommandError {
    fn from(message: String) -> Self {
        Self::new("message", message)
    }
}

impl AppError {
    /// Stable error category exposed to the frontend via [`CommandError`].
    pub fn code(&self) -> &'static str {
        match self {
            Self::Config(_) => "config",
            Self::InvalidInput(_) => "invalid_input",
            Self::Io { .. } | Self::IoContext { .. } => "io",
            Self::Json { .. } | Self::JsonSerialize { .. } => "json",
            Self::Toml { .. } => "toml",
            Self::Lock(_) => "lock",
            Self::McpValidation(_) => "mcp_validation",
            Self::Message(_) => "message",
            Self::HttpStatus { .. } => "http_status",
            Self::Localized { .. } | Self::LocalizedWithParams { .. } => "localized",
            Self::Database(_) => "database",
            Self::OmoConfigNotFound => "omo_config_not_found",
            Self::AllProvidersCircuitOpen => "all_providers_circuit_open",
            Self::NoProvidersConfigured => "no_providers_configured",
        }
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
mod command_error_tests {
    use super::*;

    #[test]
    fn localized_error_with_params_sends_them() {
        let err = AppError::localized_with_params(
            "provider.universal_child_current",
            "正在使用",
            "in use",
            vec![("app", "claude".into()), ("id", "u-1".into())],
        );
        let value = serde_json::to_value(CommandError::from_app_error(err, "en")).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "code": "localized",
                "key": "provider.universal_child_current",
                "params": { "app": "claude", "id": "u-1" },
                "message": "in use"
            })
        );
    }

    #[test]
    fn localized_error_serializes_as_object_with_its_key() {
        let err = AppError::localized("usage_script.timeout", "脚本超时", "Script timed out");
        let value = serde_json::to_value(CommandError::from_app_error(err, "en")).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "code": "localized",
                "key": "usage_script.timeout",
                "params": {},
                "message": "Script timed out"
            })
        );
    }

    #[test]
    fn japanese_locale_never_gets_the_chinese_text() {
        let err = AppError::localized("usage_script.timeout", "脚本超时", "Script timed out");
        assert_eq!(
            CommandError::from_app_error(err, "ja").message,
            "Script timed out"
        );
        let err = AppError::localized("usage_script.timeout", "脚本超时", "Script timed out");
        assert_eq!(CommandError::from_app_error(err, "zh").message, "脚本超时");
        // No Traditional text in the backend: zh-TW gets English, not Simplified.
        let err = AppError::localized("usage_script.timeout", "脚本超时", "Script timed out");
        assert_eq!(
            CommandError::from_app_error(err, "zh-TW").message,
            "Script timed out"
        );
    }

    #[test]
    fn http_status_carries_the_status_param() {
        let err = AppError::HttpStatus {
            status: 401,
            body: "nope".into(),
        };
        let cmd = CommandError::from_app_error(err, "en");
        assert_eq!(cmd.code, "http_status");
        assert_eq!(cmd.params["status"], 401);
        assert_eq!(cmd.to_string(), "HTTP 401: nope");
        // Other variants keep their Display text as the message.
        let cmd = CommandError::from_app_error(AppError::Config("x".into()), "en");
        assert_eq!((cmd.code, cmd.key), ("config", None));
        assert_eq!(cmd.message, "配置错误: x");
    }
}
