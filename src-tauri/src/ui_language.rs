//! 后端界面语言解析（托盘、启动原生对话框等无前端参与的文本）。
//!
//! 判定顺序与前端 `i18n/getInitialLanguage` 保持一致：显式且可识别的
//! `settings.language` 优先，其次是系统区域（`sys_locale`），都无法识别时
//! 使用调用方给定的回退语言（托盘为 `zh`，与前端默认一致；启动对话框为 `en`）。

use std::path::Path;

/// 将区域/语言标识映射为界面支持的语言码（`zh` / `zh-TW` / `ja` / `en`）。
///
/// 输入既可以是 BCP-47（`zh-Hant-TW`），也可以是 POSIX 形式（`zh_TW.UTF-8`、
/// `de_DE@euro`）：先去掉首尾空白、`.charset` 与 `@modifier`，再把 `_` 统一为 `-`。
/// 繁中（TW/HK/MO/Hant）→ `zh-TW`，其余 zh → `zh`，日文 → `ja`，英文 → `en`，
/// 其它（含空串）→ `None`，由调用方决定回退值。
pub(crate) fn map_locale_to_ui_language(locale: &str) -> Option<&'static str> {
    let trimmed = locale.trim();
    let without_suffix = trimmed
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .replace('_', "-")
        .to_lowercase();
    let locale = without_suffix.as_str();

    if locale == "zh" {
        Some("zh")
    } else if locale.starts_with("zh-tw")
        || locale.starts_with("zh-hk")
        || locale.starts_with("zh-mo")
        || locale.starts_with("zh-hant")
    {
        Some("zh-TW")
    } else if locale.starts_with("zh") {
        Some("zh")
    } else if locale.starts_with("ja") {
        Some("ja")
    } else if locale.starts_with("en") {
        Some("en")
    } else {
        None
    }
}

/// 解析界面语言：可识别的显式设置优先，其次系统区域，最后使用 `fallback`。
pub(crate) fn resolve_ui_language(
    setting: Option<&str>,
    system_locale: Option<&str>,
    fallback: &'static str,
) -> &'static str {
    setting
        .and_then(map_locale_to_ui_language)
        .or_else(|| system_locale.and_then(map_locale_to_ui_language))
        .unwrap_or(fallback)
}

/// 在只有简体中文与英文两种文本时（如 `AppError::Localized`）按界面语言取其一：
/// `zh*`（含 `zh-TW`，暂无繁体文本）→ 中文，其它（`en`、`ja` 等）→ 英文。
pub(crate) fn pick_localized<'a>(lang: &str, zh: &'a str, en: &'a str) -> &'a str {
    if lang.starts_with("zh") {
        zh
    } else {
        en
    }
}

/// 只读地从 `settings.json` 中取出 `language` 字段。
///
/// 用于设置存储尚未初始化的启动早期（如数据目录不可用对话框）：不能调用
/// `settings::get_settings()`，否则其惰性初始化会在文件损坏时向 `~/.cc-switch`
/// 写入 `.invalid-`/`.corrupt-` 备份。文件缺失、不可读、JSON 损坏或字段不是
/// 字符串时一律返回 `None`，绝不写入任何文件。
pub(crate) fn read_language_from_settings_file(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&content).ok()?;
    value
        .get("language")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::{
        map_locale_to_ui_language, pick_localized, read_language_from_settings_file,
        resolve_ui_language,
    };

    #[test]
    fn pick_localized_uses_chinese_only_for_zh_languages() {
        assert_eq!(pick_localized("zh", "中文", "English"), "中文");
        assert_eq!(pick_localized("zh-TW", "中文", "English"), "中文");
        assert_eq!(pick_localized("ja", "中文", "English"), "English");
        assert_eq!(pick_localized("en", "中文", "English"), "English");
    }

    #[test]
    fn resolve_ui_language_with_frontend_default_fallback() {
        // 未设置语言（首次安装）时按系统区域，未知区域回退到前端默认 zh
        assert_eq!(resolve_ui_language(None, Some("en-US"), "zh"), "en");
        assert_eq!(resolve_ui_language(None, Some("zh-CN"), "zh"), "zh");
        let ja = resolve_ui_language(None, Some("ja-JP"), "zh");
        assert_eq!(ja, "ja");
        assert_eq!(pick_localized(ja, "中文", "English"), "English");
        assert_eq!(resolve_ui_language(None, Some("fr-FR"), "zh"), "zh");
        // 显式设置优先于系统区域
        assert_eq!(resolve_ui_language(Some("en"), Some("zh-CN"), "zh"), "en");
        assert_eq!(resolve_ui_language(Some("zh"), Some("en-US"), "zh"), "zh");
    }

    #[test]
    fn map_locale_normalizes_posix_forms() {
        assert_eq!(map_locale_to_ui_language("zh_TW.UTF-8"), Some("zh-TW"));
        assert_eq!(map_locale_to_ui_language("zh_CN.GB18030"), Some("zh"));
        assert_eq!(
            map_locale_to_ui_language("ja_JP.eucJP@modifier"),
            Some("ja")
        );
        assert_eq!(map_locale_to_ui_language("en_US@euro"), Some("en"));
        assert_eq!(map_locale_to_ui_language("  en-GB  "), Some("en"));
    }

    #[test]
    fn map_locale_unknown_or_empty_is_none() {
        for locale in ["", "C", "POSIX", "de-DE", "fr_FR.UTF-8", "ko-KR"] {
            assert_eq!(
                map_locale_to_ui_language(locale),
                None,
                "expected {locale:?} -> None"
            );
        }
    }

    #[test]
    fn resolve_ui_language_explicit_setting_wins() {
        assert_eq!(resolve_ui_language(Some("en"), Some("zh-CN"), "zh"), "en");
        assert_eq!(resolve_ui_language(Some("ja"), Some("en-US"), "en"), "ja");
        assert_eq!(
            resolve_ui_language(Some("zh-TW"), Some("ja-JP"), "en"),
            "zh-TW"
        );
        assert_eq!(resolve_ui_language(Some("zh"), None, "en"), "zh");
    }

    #[test]
    fn resolve_ui_language_unrecognised_setting_falls_through_to_locale() {
        assert_eq!(resolve_ui_language(Some("xx"), Some("ja-JP"), "en"), "ja");
        assert_eq!(resolve_ui_language(Some(""), Some("en-US"), "zh"), "en");
        assert_eq!(resolve_ui_language(Some("xx"), None, "zh"), "zh");
    }

    #[test]
    fn resolve_ui_language_maps_traditional_chinese_locales() {
        for locale in ["zh-HK", "zh-Hant", "zh_TW.UTF-8", "zh-MO", "zh-Hant-TW"] {
            assert_eq!(
                resolve_ui_language(None, Some(locale), "en"),
                "zh-TW",
                "expected {locale} -> zh-TW"
            );
        }
    }

    #[test]
    fn resolve_ui_language_maps_system_locales() {
        assert_eq!(resolve_ui_language(None, Some("zh-CN"), "en"), "zh");
        assert_eq!(resolve_ui_language(None, Some("ja-JP"), "zh"), "ja");
        assert_eq!(resolve_ui_language(None, Some("en-US"), "zh"), "en");
    }

    #[test]
    fn resolve_ui_language_unknown_or_missing_locale_uses_fallback() {
        assert_eq!(resolve_ui_language(None, Some("de-DE"), "en"), "en");
        assert_eq!(resolve_ui_language(None, Some("de-DE"), "zh"), "zh");
        assert_eq!(resolve_ui_language(None, None, "en"), "en");
        assert_eq!(resolve_ui_language(None, None, "zh"), "zh");
    }

    #[test]
    fn read_language_from_settings_file_valid() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"showInTray":true,"language":"ja"}"#).expect("write");
        assert_eq!(
            read_language_from_settings_file(&path).as_deref(),
            Some("ja")
        );
    }

    #[test]
    fn read_language_from_settings_file_missing_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"showInTray":true}"#).expect("write");
        assert_eq!(read_language_from_settings_file(&path), None);

        // 非字符串值同样视为未设置
        std::fs::write(&path, r#"{"language":42}"#).expect("write");
        assert_eq!(read_language_from_settings_file(&path), None);
    }

    #[test]
    fn read_language_from_settings_file_corrupt_json_is_none_and_read_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").expect("write");
        assert_eq!(read_language_from_settings_file(&path), None);

        // 只读：不得生成任何备份文件，原文件保持不变
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("settings.json")]);
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "{ not json");
    }

    #[test]
    fn read_language_from_settings_file_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        assert_eq!(read_language_from_settings_file(&path), None);
        assert!(!path.exists());
    }
}
