use std::path::Path;
use std::sync::PoisonError;

use thiserror::Error;

/// Backend error. `Display` renders in the UI language (I18N-03): variant
/// prefixes come from the `error.*` keys of `src-tauri/locales/*.json`, and
/// payload strings should themselves be built with [`crate::tr!`].
#[derive(Debug, Error)]
pub enum AppError {
    #[error("{}", crate::tr!("error.config", msg = .0))]
    Config(String),
    #[error("{}", crate::tr!("error.invalidInput", msg = .0))]
    InvalidInput(String),
    #[error("{}", crate::tr!("error.io", path = .path, source = .source))]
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
    #[error("{}", crate::tr!("error.json", path = .path, source = .source))]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("{}", crate::tr!("error.jsonSerialize", source = .source))]
    JsonSerialize {
        #[source]
        source: serde_json::Error,
    },
    #[error("{}", crate::tr!("error.toml", path = .path, source = .source))]
    Toml {
        path: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("{}", crate::tr!("error.lock", msg = .0))]
    Lock(String),
    #[error("{}", crate::tr!("error.mcpValidation", msg = .0))]
    McpValidation(String),
    #[error("{0}")]
    Message(String),
    #[error("HTTP {status}: {body}")]
    HttpStatus { status: u16, body: String },
    /// Legacy two-language message: rendered as `zh` for zh / zh-TW and as
    /// `en` for en / ja. New code should use [`crate::tr!`] instead.
    #[error("{}", localized_text(.zh, .en))]
    Localized {
        key: &'static str,
        zh: String,
        en: String,
    },
    #[error("{}", crate::tr!("error.database", msg = .0))]
    Database(String),
    #[error("{}", crate::tr!("error.omoConfigNotFound"))]
    OmoConfigNotFound,
    #[error("{}", crate::tr!("error.allProvidersCircuitOpen"))]
    AllProvidersCircuitOpen,
    #[error("{}", crate::tr!("error.noProvidersConfigured"))]
    NoProvidersConfigured,
}

fn localized_text<'a>(zh: &'a str, en: &'a str) -> &'a str {
    match crate::i18n::current() {
        crate::i18n::Lang::Zh | crate::i18n::Lang::ZhTw => zh,
        crate::i18n::Lang::En | crate::i18n::Lang::Ja => en,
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
mod tests {
    use super::*;
    use crate::i18n::{with_lang, Lang};

    fn has_han(s: &str) -> bool {
        s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    }

    fn has_kana(s: &str) -> bool {
        s.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c))
    }

    fn config_error() -> AppError {
        AppError::Config(crate::tr!("common.invalidPath"))
    }

    #[test]
    fn app_error_renders_in_english() {
        let s = with_lang(Lang::En, || config_error().to_string());
        assert_eq!(s, "Configuration error: Invalid path");
        let s = with_lang(Lang::En, || {
            let e = "denied";
            AppError::Message(crate::tr!("common.openFolderFailed", e)).to_string()
        });
        assert_eq!(s, "Failed to open folder: denied");
    }

    #[test]
    fn app_error_renders_in_japanese() {
        let s = with_lang(Lang::Ja, || config_error().to_string());
        assert_eq!(s, "設定エラー: 無効なパスです");
        let s = with_lang(Lang::Ja, || AppError::NoProvidersConfigured.to_string());
        assert_eq!(s, "プロバイダーが設定されていません");
    }

    #[test]
    fn app_error_renders_in_chinese_variants() {
        let zh = with_lang(Lang::Zh, || config_error().to_string());
        assert_eq!(zh, "配置错误: 无效的路径");
        let tw = with_lang(Lang::ZhTw, || config_error().to_string());
        assert!(has_han(&tw) && tw != zh, "{tw}");
    }

    #[test]
    fn io_error_renders_path_and_source_in_english() {
        let err = AppError::io(
            "/tmp/x",
            std::io::Error::new(std::io::ErrorKind::NotFound, "missing"),
        );
        let s = with_lang(Lang::En, || err.to_string());
        assert_eq!(s, "I/O error: /tmp/x: missing");
    }

    /// Legacy `AppError::localized(key, zh, en)`: Chinese UIs get `zh`,
    /// English and Japanese UIs get `en` (never Chinese).
    #[test]
    fn legacy_localized_follows_ui_language() {
        let err = AppError::localized("k", "中文消息", "English message");
        assert_eq!(with_lang(Lang::Zh, || err.to_string()), "中文消息");
        assert_eq!(with_lang(Lang::ZhTw, || err.to_string()), "中文消息");
        assert_eq!(with_lang(Lang::En, || err.to_string()), "English message");
        assert_eq!(with_lang(Lang::Ja, || err.to_string()), "English message");
    }

    #[test]
    fn proxy_and_oauth_errors_follow_ui_language() {
        use crate::proxy::providers::copilot_auth::CopilotAuthError;
        use crate::proxy::ProxyError;
        let render = |lang| {
            with_lang(lang, || {
                [
                    ProxyError::AlreadyRunning.to_string(),
                    ProxyError::BindFailed("addr".into()).to_string(),
                    CopilotAuthError::AuthorizationPending.to_string(),
                ]
            })
        };
        for m in render(Lang::En) {
            assert!(!has_han(&m), "{m}");
        }
        for m in render(Lang::Ja) {
            assert!(has_kana(&m), "{m}");
        }
    }
}
