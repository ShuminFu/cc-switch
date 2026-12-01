//! Secret redaction shared by session transcripts (CCS-306/915) and by the
//! switch preview and history diffs (CCS-907).
//!
//! Three layers, applied in order:
//! 1. exact matches of the keys of configured providers ([`set_known_secrets`]),
//! 2. well-known token shapes (`sk-…`, `AIza…`, `ghp_…`/`github_pat_…`,
//!    `xai-…`, `AKIA…`, JWTs, `Bearer …`),
//! 3. for config files only: the value of any field whose name says it is a
//!    secret (`*api_key*`, `*token*`, `*secret*`, `*password*`).

use std::borrow::Cow;
use std::sync::{LazyLock, RwLock};

use regex::{Captures, Regex};
use serde_json::Value;

/// How a secret is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskStyle {
    /// Vendor prefix plus `****` (`sk-ant-****`), transcripts.
    Stars,
    /// First three and last four characters (`sk-…abcd`), config diffs.
    Tail,
}

/// Shortest value treated as a known secret (avoids masking `"1"` etc.).
const MIN_KNOWN_LEN: usize = 8;
const STARS: &str = "****";

static TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"\bsk-[A-Za-z0-9][A-Za-z0-9_\-]{11,}",
        r"|\bAIza[0-9A-Za-z_\-]{30,}",
        r"|\bgh[pousr]_[A-Za-z0-9]{30,}",
        r"|\bgithub_pat_[A-Za-z0-9_]{20,}",
        r"|\bxai-[A-Za-z0-9]{20,}",
        r"|\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"|\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}",
    ))
    .expect("valid regex")
});

/// `Bearer <token>` (Authorization headers, curl snippets).
static BEARER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(bearer)(\s+)[A-Za-z0-9._~+/\-]{8,}=*").expect("valid regex")
});

/// `"name": "value"`, `name = "value"`, `NAME=value`, `name: value` where the
/// name marks a secret.
static SECRET_FIELD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(["']?[A-Za-z0-9_.\-]*(?:api[_\-]?key|token|secret|password)[A-Za-z0-9_.\-]*["']?\s*[:=]\s*["']?)([^"'\s,{}\[\]]{6,})"#,
    )
    .expect("valid regex")
});

static KNOWN: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Replaces the set of known secrets (keys of the configured providers).
pub fn set_known_secrets(secrets: impl IntoIterator<Item = String>) {
    let mut list: Vec<String> = secrets
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| s.chars().count() >= MIN_KNOWN_LEN)
        .collect();
    // Longest first, so a key that contains another is replaced whole.
    list.sort_by_key(|s| std::cmp::Reverse(s.len()));
    list.dedup();
    *KNOWN.write().unwrap_or_else(|e| e.into_inner()) = list;
}

fn known_secrets() -> Vec<String> {
    KNOWN.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Secret values of one provider's `settings_config`: the known secret
/// fields of its app, inline TOML secrets, and any string under a field
/// whose name marks a secret.
pub fn provider_secrets(app_type: &str, settings: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for path in super::provider_keys::secret_fields(app_type) {
        let value = path
            .iter()
            .try_fold(settings, |node, key| node.as_object()?.get(*key));
        if let Some(Value::String(s)) = value {
            out.push(s.clone());
        }
    }
    collect_named_secrets(settings, &mut out);
    if let Some(text) = settings.get("config").and_then(Value::as_str) {
        if let Ok(doc) = text.parse::<toml_edit::DocumentMut>() {
            for path in super::provider_keys::toml_secret_paths(app_type, &doc) {
                let mut item = doc.as_item();
                let mut found = true;
                for key in &path {
                    match item.get(key.as_str()) {
                        Some(next) => item = next,
                        None => {
                            found = false;
                            break;
                        }
                    }
                }
                if let (true, Some(s)) = (found, item.as_str()) {
                    out.push(s.to_string());
                }
            }
        }
    }
    out.retain(|s| super::provider_keys::ref_id(s).is_none());
    out
}

fn is_secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.contains("api_key")
        || lower.contains("apikey")
        || lower.contains("api-key")
        || lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password"))
        && !lower.contains("max_tokens")
        && !lower.ends_with("_env")
}

fn collect_named_secrets(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                match child {
                    Value::String(s) if is_secret_name(key) => out.push(s.clone()),
                    _ => collect_named_secrets(child, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| collect_named_secrets(v, out)),
        _ => {}
    }
}

/// Collects the keys of every configured provider and installs them as the
/// known secrets.
pub fn refresh_known_secrets(db: &crate::database::Database) {
    let mut secrets = Vec::new();
    for app in crate::app_config::AppType::all() {
        if let Ok(providers) = db.get_all_providers(app.as_str()) {
            for provider in providers.values() {
                secrets.extend(provider_secrets(app.as_str(), &provider.settings_config));
            }
        }
    }
    set_known_secrets(secrets);
}

/// Visible, non-secret prefix of a token (`sk-ant-`, `AIza`, `ghp_`, …).
fn vendor_prefix(token: &str) -> &str {
    if let Some(rest) = token.strip_prefix("sk-") {
        // Keep "sk-" plus a short vendor tag (e.g. "sk-ant-").
        let visible = rest
            .find('-')
            .map(|i| i + 4)
            .filter(|i| *i <= 8)
            .unwrap_or(3);
        return &token[..visible];
    }
    for prefix in [
        "github_pat_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "xai-",
        "AIza",
        "AKIA",
        "ASIA",
        "eyJ",
    ] {
        if token.starts_with(prefix) {
            return prefix;
        }
    }
    ""
}

/// One secret, masked in `style`.
pub fn mask_value(value: &str, style: MaskStyle) -> String {
    match style {
        MaskStyle::Stars => format!("{}{STARS}", vendor_prefix(value)),
        MaskStyle::Tail => {
            let chars: Vec<char> = value.chars().collect();
            if chars.len() < 12 {
                return "••••".to_string();
            }
            let head: String = chars[..3].iter().collect();
            let tail: String = chars[chars.len() - 4..].iter().collect();
            format!("{head}…{tail}")
        }
    }
}

fn replace_known(text: &str, known: &[String], style: MaskStyle) -> Option<String> {
    let mut out: Option<String> = None;
    for secret in known {
        let current = out.as_deref().unwrap_or(text);
        if current.contains(secret.as_str()) {
            out = Some(current.replace(secret.as_str(), &mask_value(secret, style)));
        }
    }
    out
}

fn mask_tokens(text: &str, style: MaskStyle) -> Cow<'_, str> {
    let masked = TOKEN_RE.replace_all(text, |caps: &Captures| mask_value(&caps[0], style));
    let tokens_changed = matches!(masked, Cow::Owned(_));
    let bearer = match BEARER_RE.replace_all(&masked, |caps: &Captures| {
        let token = &caps[0][caps[1].len() + caps[2].len()..];
        let shown = match style {
            MaskStyle::Stars => STARS.to_string(),
            MaskStyle::Tail => mask_value(token, style),
        };
        format!("{}{}{shown}", &caps[1], &caps[2])
    }) {
        Cow::Owned(s) => Some(s),
        Cow::Borrowed(_) => None,
    };
    match bearer {
        Some(s) => Cow::Owned(s),
        None if tokens_changed => Cow::Owned(masked.into_owned()),
        None => Cow::Borrowed(text),
    }
}

/// Free text (transcripts): known keys and well-known token shapes.
pub fn mask_text(text: &str, style: MaskStyle) -> Cow<'_, str> {
    let known = known_secrets();
    match replace_known(text, &known, style) {
        Some(replaced) => Cow::Owned(mask_tokens(&replaced, style).into_owned()),
        None => mask_tokens(text, style),
    }
}

/// Config file text (switch preview, history diff): known keys (plus
/// `extra`), well-known token shapes and secret-named fields.
pub fn redact_config_text(text: &str, extra: &[String]) -> String {
    let mut known = known_secrets();
    known.extend(
        extra
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| s.chars().count() >= MIN_KNOWN_LEN),
    );
    known.sort_by_key(|s| std::cmp::Reverse(s.len()));
    known.dedup();
    let replaced = replace_known(text, &known, MaskStyle::Tail);
    let text = replaced.as_deref().unwrap_or(text);
    let fields = SECRET_FIELD_RE.replace_all(text, |caps: &Captures| {
        let value = &caps[2];
        let plain = value.contains('…')
            || value.contains('•')
            || value.starts_with(super::provider_keys::KEY_REF_PREFIX)
            || value.chars().all(|c| c.is_ascii_digit() || c == '.')
            || matches!(value, "true" | "false" | "null" | "None");
        if plain {
            caps[0].to_string()
        } else {
            format!("{}{}", &caps[1], mask_value(value, MaskStyle::Tail))
        }
    });
    mask_tokens(&fields, MaskStyle::Tail).into_owned()
}

#[cfg(test)]
pub(crate) fn known_secrets_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CCS-915 masking corpus: every shape is masked, ordinary text is not.
    #[test]
    fn masking_corpus() {
        let _guard = known_secrets_lock();
        set_known_secrets(["relay-key-0123456789abcdef".to_string()]);
        let secrets = [
            "sk-proj-abcdefghijklmnop1234",
            "sk-ant-api03-AAAAAAAAAAAAAAAAAAAA",
            "AIzaSyD-1234567890abcdefghijklmnopqrstu",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
            "xai-abcdefghijklmnopqrstuvwxyz012345",
            "AKIAIOSFODNN7EXAMPLE",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
            "relay-key-0123456789abcdef",
        ];
        for secret in secrets {
            let text = format!("key: {secret} end");
            for style in [MaskStyle::Stars, MaskStyle::Tail] {
                let masked = mask_text(&text, style);
                assert!(
                    !masked.contains(secret),
                    "{style:?} leaked {secret}: {masked}"
                );
                assert!(masked.starts_with("key: ") && masked.ends_with(" end"));
            }
        }
        let bearer = mask_text("Authorization: Bearer abcdefgh12345678", MaskStyle::Stars);
        assert_eq!(bearer, "Authorization: Bearer ****");
        for text in [
            "ask-me anything",
            "the task-list is done",
            "sk-short",
            "a bearer of good news",
            "AKIA is a prefix",
            "relay-key",
        ] {
            assert_eq!(mask_text(text, MaskStyle::Stars), text);
        }
        set_known_secrets(Vec::new());
    }

    #[test]
    fn config_text_hides_secret_fields_but_keeps_structure() {
        let _guard = known_secrets_lock();
        set_known_secrets(Vec::new());
        let json = r#"{
  "env": {
    "ANTHROPIC_AUTH_TOKEN": "custom-token-abcdefghijkl1234",
    "ANTHROPIC_BASE_URL": "https://relay.example",
    "max_tokens": 128000
  }
}"#;
        let red = redact_config_text(json, &[]);
        assert!(!red.contains("custom-token-abcdefghijkl1234"), "{red}");
        assert!(
            red.contains("\"ANTHROPIC_AUTH_TOKEN\": \"cus…1234\""),
            "{red}"
        );
        assert!(red.contains("https://relay.example"));
        assert!(red.contains("128000"));

        let toml = "model_provider = \"r\"\n[model_providers.r]\nenv_key = \"OPENAI_API_KEY\"\nexperimental_bearer_token = \"opaque-value-xyz-98765\"\n";
        let red = redact_config_text(toml, &[]);
        assert!(!red.contains("opaque-value-xyz-98765"), "{red}");
        assert!(red.contains("env_key = \"OPENAI_API_KEY\""), "{red}");

        let env = "GEMINI_API_KEY=plainvalue12345678\nGEMINI_MODEL=gemini-2.5-pro\n";
        let red = redact_config_text(env, &[]);
        assert!(!red.contains("plainvalue12345678"), "{red}");
        assert!(red.contains("GEMINI_MODEL=gemini-2.5-pro"));

        // Extra known values are masked wherever they appear.
        let red = redact_config_text(
            "url?k=opaque-extra-secret-1",
            &["opaque-extra-secret-1".into()],
        );
        assert!(!red.contains("opaque-extra-secret-1"), "{red}");
    }

    #[test]
    fn provider_secrets_cover_fields_and_toml() {
        let codex = serde_json::json!({
            "auth": { "OPENAI_API_KEY": "sk-codex-0123456789" },
            "config": "[model_providers.r]\nexperimental_bearer_token = \"tok-0123456789\"\n"
        });
        let secrets = provider_secrets("codex", &codex);
        assert!(secrets.contains(&"sk-codex-0123456789".to_string()));
        assert!(secrets.contains(&"tok-0123456789".to_string()));
        let claude = serde_json::json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "keyring:claude/p/env.ANTHROPIC_AUTH_TOKEN" } });
        assert!(
            provider_secrets("claude", &claude).is_empty(),
            "references are not secrets"
        );
    }
}
