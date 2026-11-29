use std::path::Path;
use std::sync::PoisonError;

use thiserror::Error;

/// # Error codes on the wire (CCS-129)
///
/// Tauri commands return errors as strings (`e.to_string()`). Errors that
/// carry a stable code render as `"[<code>] <message>"`, e.g.
/// `"[mcp.id_empty] MCP 服务器 ID 不能为空"` or
/// `"[sync.wrong_passphrase] 同步加密口令错误… (Wrong sync … passphrase…)"`.
/// The frontend (`src/utils/errorUtils.ts`) strips the prefix for display
/// (`extractErrorMessage`), recovers it with `extractErrorCode`, and maps
/// codes to i18n keys (`translateBackendError`). Codes are lowercase dotted
/// identifiers (`[a-z0-9_.-]+`) and are part of the frontend contract:
/// renaming one is a breaking change.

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
    #[error("[{key}] {zh} ({en})")]
    Localized {
        key: &'static str,
        zh: String,
        en: String,
    },
    #[error("数据库错误: {0}")]
    Database(String),
    /// An error with a stable machine-readable code (see module docs).
    #[error("[{code}] {message}")]
    Coded { code: &'static str, message: String },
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

    /// Error with a stable code for the frontend (CCS-129).
    pub fn coded(code: &'static str, message: String) -> Self {
        Self::Coded { code, message }
    }

    /// Stable machine-readable code, when the error has one.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Localized { key, .. } => Some(key),
            Self::Coded { code, .. } => Some(code),
            Self::McpValidation(_) => Some("mcp.invalid"),
            _ => None,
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
mod code_tests {
    use super::*;

    /// Wire contract with `src/utils/errorUtils.ts` (CCS-129).
    #[test]
    fn coded_errors_render_with_a_parsable_prefix() {
        let re = regex::Regex::new(r"^\[([a-z0-9_.-]+)\] (.+)$").unwrap();
        let cases = [
            AppError::coded("mcp.id_empty", "MCP 服务器 ID 不能为空".into()),
            AppError::localized("sync.wrong_passphrase", "口令错误", "Wrong passphrase"),
        ];
        for err in cases {
            let rendered = err.to_string();
            let caps = re.captures(&rendered).expect("prefix");
            assert_eq!(Some(&caps[1]), err.code());
        }
        assert_eq!(
            AppError::localized("a.b", "中", "en").to_string(),
            "[a.b] 中 (en)"
        );
        assert_eq!(AppError::Config("x".into()).code(), None);
        assert_eq!(
            AppError::McpValidation("x".into()).code(),
            Some("mcp.invalid")
        );
    }

    #[test]
    fn mcp_validation_uses_stable_codes() {
        let cases = [
            (serde_json::json!("x"), "mcp.spec_not_object"),
            (serde_json::json!({"type": "ws"}), "mcp.type_invalid"),
            (serde_json::json!({"type": "stdio"}), "mcp.command_missing"),
            (serde_json::json!({"type": "http"}), "mcp.url_missing"),
            (serde_json::json!({"type": "sse"}), "mcp.url_missing"),
        ];
        for (spec, code) in cases {
            let err = crate::mcp::validation::validate_server_spec(&spec).unwrap_err();
            assert_eq!(err.code(), Some(code), "{spec}");
        }
        let err = crate::mcp::validation::extract_server_spec(&serde_json::json!({})).unwrap_err();
        assert_eq!(err.code(), Some("mcp.entry_invalid"));
    }
}
