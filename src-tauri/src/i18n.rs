//! Backend message localization (I18N-03).
//!
//! User-facing backend text (errors returned from commands, dialog text, …)
//! is looked up in the catalogs under `src-tauri/locales/*.json` and rendered
//! in the UI language (`settings.language`, falling back to the system locale
//! the same way the frontend does). Use [`tr!`](crate::tr) to build a message:
//!
//! ```ignore
//! Err(AppError::Config(crate::tr!("common.invalidPath")))
//! Err(crate::tr!("misc.openUrlFailed", e))            // shorthand: e = e
//! Err(crate::tr!("proxy.startFailed", e = err))
//! ```
//!
//! Placeholders in the catalog use `{name}`. A key missing from the current
//! language falls back to English, then to the key itself. Every catalog has
//! the same key set (checked by `pnpm check:i18n` and the tests below), and
//! `scripts/check-backend-i18n.mjs` fails on new Chinese-only literals.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh,
    ZhTw,
    En,
    Ja,
}

impl Lang {
    pub const ALL: [Lang; 4] = [Lang::Zh, Lang::ZhTw, Lang::En, Lang::Ja];

    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::ZhTw => "zh-TW",
            Lang::En => "en",
            Lang::Ja => "ja",
        }
    }

    /// Parse a settings / frontend language code (`zh`, `zh-TW`, `en`, `ja`).
    pub fn from_code(code: &str) -> Option<Lang> {
        match code {
            "zh" => Some(Lang::Zh),
            "zh-TW" => Some(Lang::ZhTw),
            "en" => Some(Lang::En),
            "ja" => Some(Lang::Ja),
            _ => None,
        }
    }

    /// Map an OS locale (`ja-JP`, `zh-Hant-TW`, `en_US`, …) the way the
    /// frontend's `getInitialLanguage` maps `navigator.language`.
    pub fn from_locale(locale: &str) -> Lang {
        let l = locale.to_lowercase().replace('_', "-");
        if l == "zh" {
            Lang::Zh
        } else if l.starts_with("zh-tw")
            || l.starts_with("zh-hk")
            || l.starts_with("zh-mo")
            || l.starts_with("zh-hant")
        {
            Lang::ZhTw
        } else if l.starts_with("zh") {
            Lang::Zh
        } else if l.starts_with("ja") {
            Lang::Ja
        } else if l.starts_with("en") {
            Lang::En
        } else {
            Lang::Zh
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Lang::Zh => 1,
            Lang::ZhTw => 2,
            Lang::En => 3,
            Lang::Ja => 4,
        }
    }

    fn from_u8(v: u8) -> Option<Lang> {
        match v {
            1 => Some(Lang::Zh),
            2 => Some(Lang::ZhTw),
            3 => Some(Lang::En),
            4 => Some(Lang::Ja),
            _ => None,
        }
    }
}

/// 0 = follow the system locale.
static CURRENT: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static OVERRIDE: Cell<Option<Lang>> = const { Cell::new(None) };
}

/// Called whenever settings are loaded or saved.
pub fn set_language(code: Option<&str>) {
    let v = code.and_then(Lang::from_code).map_or(0, Lang::to_u8);
    CURRENT.store(v, Ordering::Relaxed);
}

fn system_lang() -> Lang {
    // Tests must not depend on the machine's locale.
    if cfg!(test) {
        return Lang::Zh;
    }
    static SYSTEM: OnceLock<Lang> = OnceLock::new();
    *SYSTEM.get_or_init(|| {
        // Integration tests (tests/*.rs link the library without cfg(test))
        // pin the language this way so they don't depend on the CI machine's
        // locale. Like CC_SWITCH_TEST_HOME, it is for tests/debugging only.
        if let Some(lang) = std::env::var("CC_SWITCH_TEST_LANG")
            .ok()
            .as_deref()
            .and_then(Lang::from_code)
        {
            return lang;
        }
        sys_locale::get_locale()
            .as_deref()
            .map(Lang::from_locale)
            .unwrap_or(Lang::Zh)
    })
}

/// The language user-facing backend text is rendered in.
pub fn current() -> Lang {
    if let Some(lang) = OVERRIDE.with(Cell::get) {
        return lang;
    }
    Lang::from_u8(CURRENT.load(Ordering::Relaxed)).unwrap_or_else(system_lang)
}

/// Render `f` with `lang` on this thread (tests, or text for a fixed audience).
pub fn with_lang<R>(lang: Lang, f: impl FnOnce() -> R) -> R {
    let prev = OVERRIDE.with(|o| o.replace(Some(lang)));
    let out = f();
    OVERRIDE.with(|o| o.set(prev));
    out
}

const CATALOG_SOURCES: [(Lang, &str); 4] = [
    (Lang::Zh, include_str!("../locales/zh.json")),
    (Lang::ZhTw, include_str!("../locales/zh-TW.json")),
    (Lang::En, include_str!("../locales/en.json")),
    (Lang::Ja, include_str!("../locales/ja.json")),
];

type Catalog = HashMap<String, String>;

fn catalogs() -> &'static [(Lang, Catalog)] {
    static CATALOGS: OnceLock<Vec<(Lang, Catalog)>> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        CATALOG_SOURCES
            .iter()
            .map(|(lang, src)| {
                let map: Catalog = serde_json::from_str(src).unwrap_or_else(|e| {
                    log::error!("[i18n] invalid backend catalog {}: {e}", lang.code());
                    HashMap::new()
                });
                (*lang, map)
            })
            .collect()
    })
}

fn lookup(lang: Lang, key: &str) -> Option<&'static str> {
    catalogs()
        .iter()
        .find(|(l, _)| *l == lang)
        .and_then(|(_, map)| map.get(key))
        .map(String::as_str)
}

/// Raw template for `key` in `lang` (English, then the key, as fallback).
pub fn template(lang: Lang, key: &str) -> &str {
    lookup(lang, key)
        .or_else(|| lookup(Lang::En, key))
        .unwrap_or_else(|| {
            log::warn!("[i18n] missing backend message key: {key}");
            // Leak-free fallback: the key itself is 'static only when the
            // caller passed a literal, so return a static marker instead.
            "{__key}"
        })
}

/// Fill `{name}` placeholders of `template` from `args`.
pub fn format_template(template: &str, key: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                if name == "__key" {
                    out.push_str(key);
                } else if let Some((_, v)) = args.iter().find(|(n, _)| *n == name) {
                    out.push_str(&v.to_string());
                } else {
                    out.push('{');
                    out.push_str(name);
                    out.push('}');
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Translate `key` into `lang`.
pub fn translate_in(lang: Lang, key: &str, args: &[(&str, &dyn Display)]) -> String {
    format_template(template(lang, key), key, args)
}

/// Translate `key` into the current UI language. Prefer the [`tr!`](crate::tr) macro.
pub fn translate(key: &str, args: &[(&str, &dyn Display)]) -> String {
    translate_in(current(), key, args)
}

/// Build a localized message from the backend catalog (`src-tauri/locales`).
///
/// `tr!("key")`, `tr!("key", e)` (shorthand for `e = e`), `tr!("key", name = expr, …)`.
#[macro_export]
macro_rules! tr {
    ($key:literal $(,)?) => {
        $crate::i18n::translate($key, &[])
    };
    ($key:literal, $($rest:tt)+) => {
        $crate::__tr_args!($key; []; $($rest)+)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tr_args {
    // done
    ($key:literal; [$($acc:tt)*]; ) => {
        $crate::i18n::translate($key, &[$($acc)*])
    };
    ($key:literal; [$($acc:tt)*]; , ) => {
        $crate::i18n::translate($key, &[$($acc)*])
    };
    // name = expr, ...
    ($key:literal; [$($acc:tt)*]; $name:ident = $val:expr, $($rest:tt)*) => {
        $crate::__tr_args!($key; [$($acc)* (stringify!($name), &$val as &dyn ::std::fmt::Display),]; $($rest)*)
    };
    ($key:literal; [$($acc:tt)*]; $name:ident = $val:expr) => {
        $crate::__tr_args!($key; [$($acc)* (stringify!($name), &$val as &dyn ::std::fmt::Display),]; )
    };
    // shorthand ident, ...
    ($key:literal; [$($acc:tt)*]; $name:ident, $($rest:tt)*) => {
        $crate::__tr_args!($key; [$($acc)* (stringify!($name), &$name as &dyn ::std::fmt::Display),]; $($rest)*)
    };
    ($key:literal; [$($acc:tt)*]; $name:ident) => {
        $crate::__tr_args!($key; [$($acc)* (stringify!($name), &$name as &dyn ::std::fmt::Display),]; )
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholders(s: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut rest = s;
        while let Some(start) = rest.find('{') {
            let after = &rest[start + 1..];
            match after.find('}') {
                Some(end) => {
                    out.insert(after[..end].to_string());
                    rest = &after[end + 1..];
                }
                None => break,
            }
        }
        out
    }

    #[test]
    fn catalogs_parse_and_share_keys_and_placeholders() {
        let cats = catalogs();
        assert_eq!(cats.len(), 4);
        let (_, en) = cats.iter().find(|(l, _)| *l == Lang::En).unwrap();
        assert!(!en.is_empty(), "en catalog is empty or failed to parse");
        for (lang, map) in cats {
            for src in CATALOG_SOURCES.iter().filter(|(l, _)| l == lang) {
                serde_json::from_str::<Catalog>(src.1)
                    .unwrap_or_else(|e| panic!("{} catalog invalid: {e}", lang.code()));
            }
            let keys: BTreeSet<_> = map.keys().collect();
            let en_keys: BTreeSet<_> = en.keys().collect();
            assert_eq!(keys, en_keys, "{} key set differs from en", lang.code());
            for (k, v) in map {
                assert_eq!(
                    placeholders(v),
                    placeholders(&en[k]),
                    "{} placeholders differ from en for {k}",
                    lang.code()
                );
            }
        }
    }

    /// Every `tr!("key"…)` / `proxy_err!("key"…)` in the crate source must
    /// exist in the catalogs.
    #[test]
    fn every_used_key_exists() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let (_, en) = catalogs().iter().find(|(l, _)| *l == Lang::En).unwrap();
        let mut missing = Vec::new();
        let mut used = 0;
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            // `proxy_err!` (REF-22) wraps `tr!` with the same key argument.
            let calls = src
                .match_indices("tr!(")
                .chain(src.match_indices("proxy_err!("));
            for (idx, needle) in calls {
                // skip `include_str!(` and friends
                let prev = src[..idx].chars().next_back();
                if prev.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                    continue;
                }
                let rest = src[idx + needle.len()..].trim_start();
                let Some(rest) = rest.strip_prefix('"') else {
                    continue; // the macro definition itself
                };
                let Some(end) = rest.find('"') else { continue };
                let key = &rest[..end];
                if key == "key"
                    || !key
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                {
                    continue; // doc examples / this test's own needle
                }
                used += 1;
                if !en.contains_key(key) {
                    missing.push(format!("{}: {key}", f.display()));
                }
            }
        }
        assert!(used > 0);
        assert!(
            missing.is_empty(),
            "keys missing from locales/en.json:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn locale_mapping_matches_frontend() {
        assert_eq!(Lang::from_locale("ja-JP"), Lang::Ja);
        assert_eq!(Lang::from_locale("en_US"), Lang::En);
        assert_eq!(Lang::from_locale("zh-Hant-TW"), Lang::ZhTw);
        assert_eq!(Lang::from_locale("zh-CN"), Lang::Zh);
        assert_eq!(Lang::from_locale("fr-FR"), Lang::Zh);
        assert_eq!(Lang::from_code("zh-TW"), Some(Lang::ZhTw));
        assert_eq!(Lang::from_code("de"), None);
    }

    #[test]
    fn formats_named_and_shorthand_args() {
        let e = "boom";
        let s = with_lang(Lang::En, || crate::tr!("misc.openUrlFailed", e));
        assert_eq!(s, "Failed to open link: boom");
        let s = with_lang(Lang::Ja, || crate::tr!("misc.openUrlFailed", e = "x"));
        assert!(s.contains('x') && !s.contains("{e}"), "{s}");
        assert!(!s.contains("打开"), "ja must not render Chinese: {s}");
    }

    #[test]
    fn unknown_key_falls_back_to_key() {
        let s = translate_in(Lang::Ja, "no.such.key", &[]);
        assert_eq!(s, "no.such.key");
    }

    #[test]
    fn unknown_placeholder_is_kept() {
        assert_eq!(format_template("a {x} b", "k", &[]), "a {x} b");
    }
}
