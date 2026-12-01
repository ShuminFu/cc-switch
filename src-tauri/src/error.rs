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
    /// 目标（供应商、文件、条目）不存在；文本原样显示（REF-01）
    #[error("{0}")]
    NotFound(String),
    /// 与现有状态冲突（已存在、正在使用中）
    #[error("{0}")]
    Conflict(String),
    /// 该应用 / 模式不支持此操作
    #[error("{0}")]
    Unsupported(String),
    /// 应用配置文件（config.toml、通用配置片段等）无法解析
    #[error("{0}")]
    ConfigParse(String),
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
    /// `rusqlite::Error` 经 `?` / `From` 转换而来：文本与 `Database` 相同，
    /// 但保留 SQLite 错误类别（`detail`，如 `DATABASE_BUSY`、`CONSTRAINT`），
    /// 前端可据此区分"数据库忙"与真正的失败（REF-01）
    #[error("数据库错误: {message}")]
    Sqlite {
        detail: &'static str,
        message: String,
    },
    #[error("OMO 配置文件不存在")]
    OmoConfigNotFound,
    #[error("所有供应商已熔断，无可用渠道")]
    AllProvidersCircuitOpen,
    #[error("未配置供应商")]
    NoProvidersConfigured,
    /// 技能安装/发现的结构化错误（REF-01）；消息即前端解析的 JSON
    #[error("{0}")]
    Skill(SkillError),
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
        Self::Sqlite {
            detail: sqlite_error_detail(&err),
            message: err.to_string(),
        }
    }
}

/// rusqlite 错误的稳定类别（序列化为 `detail`）。
pub fn sqlite_error_detail(err: &rusqlite::Error) -> &'static str {
    use rusqlite::ErrorCode;
    match err {
        rusqlite::Error::SqliteFailure(e, _) => match e.code {
            ErrorCode::DatabaseBusy => "DATABASE_BUSY",
            ErrorCode::DatabaseLocked => "DATABASE_LOCKED",
            ErrorCode::ConstraintViolation => "CONSTRAINT",
            ErrorCode::ReadOnly => "READ_ONLY",
            ErrorCode::DiskFull => "DISK_FULL",
            ErrorCode::DatabaseCorrupt => "CORRUPT",
            ErrorCode::NotADatabase => "NOT_A_DATABASE",
            ErrorCode::CannotOpen => "CANNOT_OPEN",
            ErrorCode::PermissionDenied => "PERMISSION_DENIED",
            ErrorCode::SystemIoFailure => "IO",
            _ => "SQLITE",
        },
        rusqlite::Error::QueryReturnedNoRows => "NO_ROWS",
        rusqlite::Error::InvalidColumnType(..)
        | rusqlite::Error::FromSqlConversionFailure(..)
        | rusqlite::Error::IntegralValueOutOfRange(..) => "TYPE_MISMATCH",
        _ => "OTHER",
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
            Self::NotFound(_) => "NOT_FOUND",
            Self::Conflict(_) => "CONFLICT",
            Self::Unsupported(_) => "UNSUPPORTED",
            Self::ConfigParse(_) => "CONFIG_PARSE",
            Self::HttpStatus { .. } => "HTTP_STATUS",
            Self::Localized { .. } => "LOCALIZED",
            Self::Database(_) | Self::Sqlite { .. } => "DATABASE",
            Self::OmoConfigNotFound => "OMO_CONFIG_NOT_FOUND",
            Self::AllProvidersCircuitOpen => "ALL_PROVIDERS_CIRCUIT_OPEN",
            Self::NoProvidersConfigured => "NO_PROVIDERS_CONFIGURED",
            Self::Skill(_) => "SKILL",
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
    /// 子类别：目前为 SQLite 错误类别（`DATABASE` 错误）
    detail: Option<String>,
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
            Self::Sqlite { detail, .. } => {
                map.serialize_entry("detail", detail)?;
            }
            _ => {}
        }
        map.end()
    }
}

/// 技能相关的结构化错误（REF-01）：错误码 + 上下文 + 可选建议。
///
/// `Display` 输出与旧版 `format_skill_error` 字符串完全相同的 JSON，前端
/// `parseSkillError` 无需改动；后端则可以按类型匹配，而不是解析字符串。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillError {
    pub code: String,
    pub context: Vec<(String, String)>,
    pub suggestion: Option<String>,
}

impl std::fmt::Display for SkillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use serde_json::json;
        let mut ctx_map = serde_json::Map::new();
        for (key, value) in &self.context {
            ctx_map.insert(key.clone(), json!(value));
        }
        let error_obj = json!({
            "code": self.code,
            "context": ctx_map,
            "suggestion": self.suggestion,
        });
        match serde_json::to_string(&error_obj) {
            Ok(text) => f.write_str(&text),
            // 如果 JSON 序列化失败，返回简单格式
            Err(_) => write!(f, "ERROR:{}", self.code),
        }
    }
}

impl std::error::Error for SkillError {}

impl From<SkillError> for AppError {
    fn from(err: SkillError) -> Self {
        AppError::Skill(err)
    }
}

impl AppError {
    /// 命令边界把服务层的 anyhow 错误转为 `AppError`：链路中有 `SkillError`
    /// 时保留结构化类型，否则退回为纯文本消息（与旧行为一致）。
    pub fn from_anyhow_skill(err: anyhow::Error) -> Self {
        match err.downcast_ref::<SkillError>() {
            Some(skill) => AppError::Skill(skill.clone()),
            None => AppError::Message(err.to_string()),
        }
    }
}

/// 构造技能结构化错误（保留旧函数名，调用方无需改动）
pub fn format_skill_error(
    code: &str,
    context: &[(&str, &str)],
    suggestion: Option<&str>,
) -> SkillError {
    SkillError {
        code: code.to_string(),
        context: context
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        suggestion: suggestion.map(str::to_string),
    }
}

#[cfg(test)]
mod serialize_tests {
    use super::{format_skill_error, AppError};

    /// REF-01：`?` 转换的 rusqlite 错误保留 SQLite 类别，文本与旧的
    /// `Database(e.to_string())` 完全相同
    #[test]
    fn sqlite_errors_keep_their_kind() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY)")
            .unwrap();
        conn.execute("INSERT INTO t VALUES (1)", []).unwrap();
        let raw = conn.execute("INSERT INTO t VALUES (1)", []).unwrap_err();
        let legacy = AppError::Database(raw.to_string()).to_string();
        let err = AppError::from(raw);
        assert_eq!(err.to_string(), legacy);
        assert_eq!(err.code(), "DATABASE");
        let value = serde_json::to_value(&err).unwrap();
        assert_eq!(value["code"], "DATABASE");
        assert_eq!(value["detail"], "CONSTRAINT");

        let none = conn
            .query_row("SELECT id FROM t WHERE id = 2", [], |r| r.get::<_, i64>(0))
            .unwrap_err();
        assert_eq!(
            serde_json::to_value(AppError::from(none)).unwrap()["detail"],
            "NO_ROWS"
        );
        assert!(serde_json::to_value(AppError::Database("x".into()))
            .unwrap()
            .get("detail")
            .is_none());
    }

    /// REF-01：SkillError 的文本与旧版 JSON 字符串逐字节一致（前端据此解析）；
    /// serde_json 启用了 preserve_order，context 保持传入顺序
    #[test]
    fn skill_error_text_matches_legacy_json() {
        let err = format_skill_error(
            "DOWNLOAD_FAILED",
            &[("status", "404"), ("repo", "o/r")],
            Some("http404"),
        );
        assert_eq!(
            err.to_string(),
            r#"{"code":"DOWNLOAD_FAILED","context":{"status":"404","repo":"o/r"},"suggestion":"http404"}"#
        );
        let no_suggestion = format_skill_error("EMPTY_ARCHIVE", &[], None);
        assert_eq!(
            no_suggestion.to_string(),
            r#"{"code":"EMPTY_ARCHIVE","context":{},"suggestion":null}"#
        );
    }

    #[test]
    fn skill_errors_serialize_with_a_stable_code() {
        let app_err: AppError =
            format_skill_error("SKILL_NOT_FOUND", &[("directory", "x")], None).into();
        let value = serde_json::to_value(&app_err).unwrap();
        assert_eq!(value["code"], "SKILL");
        let parsed: serde_json::Value =
            serde_json::from_str(value["message"].as_str().unwrap()).unwrap();
        assert_eq!(parsed["code"], "SKILL_NOT_FOUND");
        assert_eq!(parsed["context"]["directory"], "x");
    }

    #[test]
    fn anyhow_boundary_keeps_skill_errors_even_behind_context() {
        use anyhow::Context;
        let wrapped: anyhow::Result<()> = Err(anyhow::Error::new(format_skill_error(
            "NO_SKILLS_IN_ZIP",
            &[],
            None,
        )))
        .context("installing from zip");
        let app_err = AppError::from_anyhow_skill(wrapped.unwrap_err());
        assert!(matches!(&app_err, AppError::Skill(e) if e.code == "NO_SKILLS_IN_ZIP"));

        let plain = AppError::from_anyhow_skill(anyhow::anyhow!("disk full"));
        assert!(matches!(&plain, AppError::Message(m) if m == "disk full"));
        assert_eq!(plain.code(), "MESSAGE");

        // REF-01: typed variants keep the exact old text but carry a stable code
        for (err, code) in [
            (AppError::NotFound("供应商 x 不存在".into()), "NOT_FOUND"),
            (
                AppError::Conflict("Provider 'a' already exists".into()),
                "CONFLICT",
            ),
            (
                AppError::Unsupported("App x does not support it".into()),
                "UNSUPPORTED",
            ),
            (
                AppError::ConfigParse("TOML parse error: bad".into()),
                "CONFIG_PARSE",
            ),
        ] {
            let text = match &err {
                AppError::NotFound(m)
                | AppError::Conflict(m)
                | AppError::Unsupported(m)
                | AppError::ConfigParse(m) => m.clone(),
                _ => unreachable!(),
            };
            assert_eq!(err.to_string(), text);
            assert_eq!(err.code(), code);
        }
    }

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
