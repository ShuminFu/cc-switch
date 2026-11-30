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

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Database(err.to_string())
    }
}

/// 旧的字符串错误（REF-01 迁移期间）：原样作为消息，显示文本不变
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

impl From<AppError> for String {
    fn from(err: AppError) -> Self {
        err.to_string()
    }
}

impl AppError {
    /// 稳定的错误码（REF-01）：前端据此分支与本地化，不必匹配消息文本。
    pub fn code(&self) -> &'static str {
        match self {
            Self::Config(_) => "CONFIG",
            Self::InvalidInput(_) => "INVALID_INPUT",
            Self::Io { .. } | Self::IoContext { .. } => "IO",
            Self::Json { .. } => "JSON_PARSE",
            Self::JsonSerialize { .. } => "JSON_SERIALIZE",
            Self::Toml { .. } => "TOML_PARSE",
            Self::Lock(_) => "LOCK",
            Self::McpValidation(_) => "MCP_VALIDATION",
            Self::Message(_) => "MESSAGE",
            Self::HttpStatus { .. } => "HTTP_STATUS",
            Self::Localized { .. } => "LOCALIZED",
            Self::Database(_) => "DATABASE",
            Self::OmoConfigNotFound => "OMO_CONFIG_NOT_FOUND",
            Self::AllProvidersCircuitOpen => "ALL_PROVIDERS_CIRCUIT_OPEN",
            Self::NoProvidersConfigured => "NO_PROVIDERS_CONFIGURED",
        }
    }
}

/// `AppError` 序列化后的形状，供 specta 生成 TS 类型（REF-02）
#[derive(serde::Serialize, specta::Type)]
#[allow(dead_code)]
#[serde(rename = "CommandErrorPayload")]
struct CommandErrorShape {
    code: String,
    message: String,
    key: Option<String>,
    en: Option<String>,
    status: Option<u16>,
}

impl specta::Type for AppError {
    fn inline(
        type_map: &mut specta::TypeCollection,
        generics: specta::Generics,
    ) -> specta::datatype::DataType {
        <CommandErrorShape as specta::Type>::inline(type_map, generics)
    }

    fn reference(
        type_map: &mut specta::TypeCollection,
        generics: &[specta::datatype::DataType],
    ) -> specta::datatype::reference::Reference {
        <CommandErrorShape as specta::Type>::reference(type_map, generics)
    }
}

/// 命令错误序列化为 `{ code, message, key?, en?, status? }`（REF-01）。
/// `message` 与旧版的字符串表示完全相同；前端的 invoke 包装把它还原成
/// `CommandError`，`String(err)` / `err.message` 的行为保持不变。
impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("code", self.code())?;
        map.serialize_entry("message", &self.to_string())?;
        match self {
            Self::Localized { key, en, .. } => {
                map.serialize_entry("key", key)?;
                map.serialize_entry("en", en)?;
            }
            Self::HttpStatus { status, .. } => {
                map.serialize_entry("status", status)?;
            }
            _ => {}
        }
        map.end()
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
    use super::AppError;

    #[test]
    fn errors_serialize_with_a_stable_code_and_the_old_message() {
        let v = serde_json::to_value(AppError::InvalidInput("x".into())).unwrap();
        assert_eq!(v["code"], "INVALID_INPUT");
        assert_eq!(v["message"], "无效输入: x");

        let v = serde_json::to_value(AppError::localized(
            "usage.invalidPrice",
            "价格无效",
            "Invalid price",
        ))
        .unwrap();
        assert_eq!(v["code"], "LOCALIZED");
        assert_eq!(v["key"], "usage.invalidPrice");
        assert_eq!(v["en"], "Invalid price");

        let v = serde_json::to_value(AppError::HttpStatus {
            status: 429,
            body: "slow".into(),
        })
        .unwrap();
        assert_eq!(v["status"], 429);
    }
}
