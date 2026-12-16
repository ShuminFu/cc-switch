//! The one place the backend picks a UI language for its own messages
//! (CCS-089 / X4-06, CMD-17).
//!
//! Tray texts, notifications, startup dialogs and the few backend messages that
//! are still rendered in Rust all call [`backend_language`] (or
//! [`language_from_settings`] when they already hold the settings), so a
//! Japanese or Traditional Chinese user gets the same language everywhere and
//! no module reads `settings.language` or the system locale on its own. The
//! `only_i18n_reads_the_language_sources` test enforces that.

/// Map a system locale (`zh-TW`, `zh_CN`, `ja-JP`, ...) to one of the four UI
/// languages, mirroring the frontend's `getInitialLanguage`:
/// Traditional Chinese (zh-TW/HK/MO/Hant) → `zh-TW`, other zh → `zh`,
/// Japanese → `ja`, English and every unknown locale → `en`.
pub(crate) fn map_locale_to_language(locale: &str) -> &'static str {
    // Some platforms return the POSIX form `zh_TW`; use BCP 47 hyphens.
    let locale = locale.to_lowercase().replace('_', "-");
    if locale == "zh" {
        "zh"
    } else if locale.starts_with("zh-tw")
        || locale.starts_with("zh-hk")
        || locale.starts_with("zh-mo")
        || locale.starts_with("zh-hant")
    {
        "zh-TW"
    } else if locale.starts_with("zh") {
        "zh"
    } else if locale.starts_with("ja") {
        "ja"
    } else {
        "en"
    }
}

/// The system locale mapped to a UI language; `en` when it cannot be read.
pub(crate) fn system_language() -> &'static str {
    sys_locale::get_locale()
        .as_deref()
        .map(map_locale_to_language)
        .unwrap_or("en")
}

/// The user's language setting when it is set and non-empty, otherwise the
/// system language (first launch, before the frontend wrote the setting).
pub(crate) fn language_from_settings(settings: &crate::settings::AppSettings) -> String {
    resolve_language(settings.language.as_deref())
}

fn resolve_language(setting: Option<&str>) -> String {
    setting
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| system_language().to_string())
}

/// The backend's UI language from the current settings.
pub(crate) fn backend_language() -> String {
    language_from_settings(&crate::settings::get_settings())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explicit_setting_wins_and_blank_falls_back_to_the_system() {
        assert_eq!(resolve_language(Some("ja")), "ja");
        assert_eq!(resolve_language(Some("zh-TW")), "zh-TW");
        assert_eq!(resolve_language(Some("  ")), system_language());
        assert_eq!(resolve_language(None), system_language());
    }

    fn strip_line_comments(source: &str) -> String {
        source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read src dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }

    /// CCS-089 AC6: only this module reads `settings.language` or the system
    /// locale to pick a message language. `settings.rs` defines and
    /// normalizes the field and is the only other exception.
    #[test]
    fn only_i18n_reads_the_language_sources() {
        let pattern = regex::Regex::new(
            r#"settings\s*\.\s*language\b|get_settings\(\)\s*\.\s*language\b|sys_locale::|"(LANG|LC_ALL|LC_MESSAGES|LANGUAGE)""#,
        )
        .unwrap();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rust_files(&src, &mut files);
        assert!(files.len() > 50, "scanned {} files", files.len());
        let mut offenders = Vec::new();
        for file in files {
            let rel = file
                .strip_prefix(&src)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel == "i18n.rs" || rel == "settings.rs" {
                continue;
            }
            let text = strip_line_comments(&std::fs::read_to_string(&file).unwrap());
            if let Some(found) = pattern.find(&text) {
                offenders.push(format!("{rel}: {}", found.as_str()));
            }
        }
        assert!(
            offenders.is_empty(),
            "read the UI language through crate::i18n instead: {offenders:?}"
        );
    }
}
