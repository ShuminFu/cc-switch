//! API key pool rotation (PRODUCT-32, first increment).
//!
//! A provider may list extra keys in `meta.apiKeyPool`. Its own key (from
//! `settings_config`) is the `primary` entry. For each request the proxy
//! starts at the next key in round-robin order, skipping keys that recently
//! answered 429 or 401 (they move to the end for [`COOLDOWN`]). When an
//! attempt fails with 429/401 the same provider is retried with the next key
//! before the request fails over to another provider.
//!
//! Keys never appear in logs or traces: only their labels do.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::ProxyError;
use crate::provider::Provider;

/// How long a key that answered 429/401 is tried last.
pub const COOLDOWN: Duration = Duration::from_secs(60);

/// Label used for the provider's own key.
pub const PRIMARY_LABEL: &str = "primary";

/// Key fields, in the order the proxy adapters read them.
const KEY_FIELDS: &[(&str, &str)] = &[
    ("env", "ANTHROPIC_AUTH_TOKEN"),
    ("env", "ANTHROPIC_API_KEY"),
    ("env", "OPENROUTER_API_KEY"),
    ("env", "OPENAI_API_KEY"),
    ("auth", "OPENAI_API_KEY"),
    ("env", "GEMINI_API_KEY"),
    ("", "apiKey"),
    ("", "api_key"),
];

/// One key the proxy may use for a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PooledKey {
    pub label: String,
    pub key: String,
}

fn field<'a>(settings: &'a Value, section: &str, name: &str) -> Option<&'a str> {
    let holder = if section.is_empty() {
        Some(settings)
    } else {
        settings.get(section)
    };
    holder?
        .get(name)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Where a provider keeps its own key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyLocation {
    /// A JSON string field (`section` empty = top level).
    Field(&'static str, &'static str),
    /// `config.api_key` / `config.apiKey` inside a `config` JSON object.
    ConfigObject(&'static str),
    /// Grok Build `config` TOML: the default model's `api_key`.
    GrokConfig,
    /// Codex `config` TOML: `experimental_bearer_token`.
    CodexBearer,
}

fn config_str(provider: &Provider) -> Option<&str> {
    provider.settings_config.get("config")?.as_str()
}

/// The provider's own key and where it lives, in the order the proxy
/// adapters read it (see `CodexAdapter::extract_key`).
fn primary(provider: &Provider) -> Option<(KeyLocation, String)> {
    let settings = &provider.settings_config;
    if let Some(found) = KEY_FIELDS.iter().find_map(|(section, name)| {
        field(settings, section, name).map(|k| (KeyLocation::Field(section, name), k.to_string()))
    }) {
        return Some(found);
    }
    if let Some(config) = settings.get("config").filter(|c| c.is_object()) {
        for name in ["api_key", "apiKey"] {
            if let Some(k) = field(config, "", name) {
                return Some((KeyLocation::ConfigObject(name), k.to_string()));
            }
        }
    }
    let text = config_str(provider)?;
    if let Some((_, key)) = crate::grok_config::extract_credentials(text) {
        return Some((KeyLocation::GrokConfig, key));
    }
    crate::codex_config::extract_codex_experimental_bearer_token(text)
        .map(|key| (KeyLocation::CodexBearer, key))
}

/// Write `key` at `location` in a copy of `provider`. `None` when the key
/// cannot be placed there (the adapter would keep sending the old key).
fn rewrite(provider: &Provider, location: KeyLocation, key: &str) -> Option<Provider> {
    let mut p = provider.clone();
    match location {
        KeyLocation::Field(section, name) => {
            let target = if section.is_empty() {
                Some(&mut p.settings_config)
            } else {
                p.settings_config.get_mut(section)
            };
            let Some(Value::Object(map)) = target else {
                return None;
            };
            map.insert(name.to_string(), Value::String(key.to_string()));
        }
        KeyLocation::ConfigObject(name) => {
            let Some(Value::Object(map)) = p.settings_config.get_mut("config") else {
                return None;
            };
            map.insert(name.to_string(), Value::String(key.to_string()));
        }
        KeyLocation::GrokConfig | KeyLocation::CodexBearer => {
            let text = config_str(provider)?;
            let updated = if location == KeyLocation::GrokConfig {
                crate::grok_config::update_api_key(text, key).ok()?
            } else {
                crate::codex_config::set_codex_experimental_bearer_token(text, key).ok()?
            };
            p.settings_config["config"] = Value::String(updated);
        }
    }
    // Only report success when the adapter would now read `key`.
    match primary(&p) {
        Some((_, read)) if read == key => Some(p),
        _ => None,
    }
}

/// Where pool keys go: the primary key's location, or `env.ANTHROPIC_AUTH_TOKEN`
/// for a provider without its own key that has an `env` object.
fn target_location(provider: &Provider) -> Option<KeyLocation> {
    match primary(provider) {
        Some((location, _)) => Some(location),
        None if provider
            .settings_config
            .get("env")
            .is_some_and(Value::is_object) =>
        {
            Some(KeyLocation::Field("env", "ANTHROPIC_AUTH_TOKEN"))
        }
        None => None,
    }
}

/// All keys of `provider`: `primary` first, then the pool (deduplicated,
/// empty keys dropped). Empty when the provider has no pool, or when its key
/// lives somewhere the pool cannot rewrite (the pool is then disabled rather
/// than faked: every "rotation" would resend the same key).
pub fn keys_of(provider: &Provider) -> Vec<PooledKey> {
    let pool = provider
        .meta
        .as_ref()
        .map(|m| m.api_key_pool.as_slice())
        .unwrap_or_default();
    if pool.is_empty() {
        return Vec::new();
    }
    let rewritable = target_location(provider)
        .and_then(|location| rewrite(provider, location, "cc-switch-key-pool-probe"))
        .is_some();
    if !rewritable {
        log::debug!(
            "[KeyPool] provider {} keeps its key in an unsupported location; key pool disabled",
            provider.id
        );
        return Vec::new();
    }
    let mut keys: Vec<PooledKey> = Vec::new();
    if let Some((_, key)) = primary(provider) {
        keys.push(PooledKey {
            label: PRIMARY_LABEL.to_string(),
            key,
        });
    }
    for (i, entry) in pool.iter().enumerate() {
        let key = entry.key.trim();
        if key.is_empty() || keys.iter().any(|k| k.key == key) {
            continue;
        }
        let label = if entry.label.trim().is_empty() {
            format!("key{}", i + 1)
        } else {
            entry.label.trim().to_string()
        };
        keys.push(PooledKey {
            label,
            key: key.to_string(),
        });
    }
    keys
}

/// A copy of `provider` that authenticates with `key`. Unchanged when the
/// key location cannot be rewritten ([`keys_of`] is empty for such providers).
pub fn with_key(provider: &Provider, key: &str) -> Provider {
    target_location(provider)
        .and_then(|location| rewrite(provider, location, key))
        .unwrap_or_else(|| provider.clone())
}

/// Whether an attempt error should move to the provider's next key.
pub fn should_rotate(error: &ProxyError) -> bool {
    matches!(
        error,
        ProxyError::UpstreamError {
            status: 401 | 429,
            ..
        }
    )
}

#[derive(Default)]
struct PoolState {
    cursor: HashMap<String, usize>,
    cooling: HashMap<(String, String), Instant>,
}

fn state() -> &'static Mutex<PoolState> {
    static STATE: OnceLock<Mutex<PoolState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(PoolState::default()))
}

fn pool_key(app_type: &str, provider: &Provider) -> String {
    format!("{app_type}:{}", provider.id)
}

/// Keys in the order this request should try them.
pub fn ordered_keys(app_type: &str, provider: &Provider) -> Vec<PooledKey> {
    let keys = keys_of(provider);
    if keys.len() <= 1 {
        return keys;
    }
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    let id = pool_key(app_type, provider);
    let cursor = st.cursor.entry(id.clone()).or_insert(0);
    let start = *cursor % keys.len();
    *cursor = cursor.wrapping_add(1);
    let mut rotated: Vec<PooledKey> = keys[start..]
        .iter()
        .chain(&keys[..start])
        .cloned()
        .collect();
    let now = Instant::now();
    st.cooling.retain(|_, until| *until > now);
    let cooling = |k: &PooledKey| st.cooling.contains_key(&(id.clone(), k.label.clone()));
    rotated.sort_by_key(cooling);
    rotated
}

/// Put a key that answered 429/401 at the end for [`COOLDOWN`].
pub fn mark_failed(app_type: &str, provider: &Provider, label: &str) {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    st.cooling.insert(
        (pool_key(app_type, provider), label.to_string()),
        Instant::now() + COOLDOWN,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{ApiKeyPoolEntry, ProviderMeta};
    use serde_json::json;

    fn pooled(id: &str, settings: Value, pool: &[(&str, &str)]) -> Provider {
        let mut p = Provider::with_id(id.to_string(), id.to_string(), settings, None);
        p.meta = Some(ProviderMeta {
            api_key_pool: pool
                .iter()
                .map(|(label, key)| ApiKeyPoolEntry {
                    label: label.to_string(),
                    key: key.to_string(),
                })
                .collect(),
            ..Default::default()
        });
        p
    }

    #[test]
    fn no_pool_means_no_rotation() {
        let p = Provider::with_id(
            "x".into(),
            "x".into(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "a"}}),
            None,
        );
        assert!(keys_of(&p).is_empty());
        assert!(ordered_keys("claude", &p).is_empty());
    }

    #[test]
    fn primary_comes_first_and_duplicates_are_dropped() {
        let p = pooled(
            "kp-dedupe",
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-a"}}),
            &[("B", "sk-b"), ("dup", "sk-a"), ("", "sk-c"), ("empty", " ")],
        );
        let keys = keys_of(&p);
        let labels: Vec<&str> = keys.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["primary", "B", "key3"]);
    }

    #[test]
    fn with_key_rewrites_the_field_the_adapter_reads() {
        let claude = pooled(
            "c",
            json!({"env": {"ANTHROPIC_API_KEY": "old", "ANTHROPIC_BASE_URL": "u"}}),
            &[],
        );
        let swapped = with_key(&claude, "new");
        assert_eq!(swapped.settings_config["env"]["ANTHROPIC_API_KEY"], "new");
        assert_eq!(swapped.settings_config["env"]["ANTHROPIC_BASE_URL"], "u");
        assert_eq!(claude.settings_config["env"]["ANTHROPIC_API_KEY"], "old");

        let codex = pooled("x", json!({"auth": {"OPENAI_API_KEY": "old"}}), &[]);
        assert_eq!(
            with_key(&codex, "new").settings_config["auth"]["OPENAI_API_KEY"],
            "new"
        );
        let gemini = pooled("g", json!({"env": {"GEMINI_API_KEY": "old"}}), &[]);
        assert_eq!(
            with_key(&gemini, "new").settings_config["env"]["GEMINI_API_KEY"],
            "new"
        );
    }

    #[test]
    fn codex_bearer_token_in_config_is_rotated() {
        let config = r#"model_provider = "acme"
model = "gpt-5"

[model_providers.acme]
name = "Acme"
base_url = "https://acme.example/v1"
wire_api = "responses"
experimental_bearer_token = "sk-config"
"#;
        let p = pooled(
            "kp-codex-bearer",
            json!({"auth": {}, "config": config}),
            &[("B", "sk-b")],
        );
        let keys = keys_of(&p);
        let pairs: Vec<(&str, &str)> = keys
            .iter()
            .map(|k| (k.label.as_str(), k.key.as_str()))
            .collect();
        assert_eq!(pairs, [("primary", "sk-config"), ("B", "sk-b")]);

        let swapped = with_key(&p, "sk-b");
        let text = swapped.settings_config["config"].as_str().unwrap();
        assert_eq!(
            crate::codex_config::extract_codex_experimental_bearer_token(text).as_deref(),
            Some("sk-b")
        );
        assert!(text.contains("base_url = \"https://acme.example/v1\""));
        assert!(swapped.settings_config.get("env").is_none());
        // The original provider is untouched.
        assert!(p.settings_config["config"]
            .as_str()
            .unwrap()
            .contains("sk-config"));
    }

    #[test]
    fn grok_build_api_key_in_config_is_rotated() {
        let config = r#"[models]
default = "grok-main"

[model."grok-main"]
model = "grok-4.5"
base_url = "https://api.x.ai/v1"
name = "xAI"
api_key = "xai-config"
api_backend = "responses"
context_window = 500000
"#;
        let p = pooled(
            "kp-grok",
            json!({"config": config}),
            &[("second", "xai-second")],
        );
        let labels: Vec<String> = keys_of(&p).into_iter().map(|k| k.label).collect();
        assert_eq!(labels, ["primary", "second"]);

        let swapped = with_key(&p, "xai-second");
        let text = swapped.settings_config["config"].as_str().unwrap();
        assert_eq!(
            crate::grok_config::extract_credentials(text),
            Some(("https://api.x.ai/v1".to_string(), "xai-second".to_string()))
        );
    }

    #[test]
    fn unsupported_key_location_disables_the_pool() {
        // No key anywhere the proxy reads, and no `env` object to put one in.
        let p = pooled(
            "kp-unsupported",
            json!({"config": "model = \"gpt-5\"\n"}),
            &[("B", "sk-b"), ("C", "sk-c")],
        );
        assert!(keys_of(&p).is_empty());
        assert!(ordered_keys("codex", &p).is_empty());
        assert_eq!(with_key(&p, "sk-b").settings_config, p.settings_config);

        // An `env` object without a key still takes pool keys.
        let empty_env = pooled("kp-env", json!({"env": {}}), &[("B", "sk-b")]);
        assert_eq!(keys_of(&empty_env).len(), 1);
        assert_eq!(
            with_key(&empty_env, "sk-b").settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-b"
        );
    }

    #[test]
    fn rotation_is_round_robin_and_failed_keys_go_last() {
        let p = pooled(
            "kp-rr",
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-a"}}),
            &[("B", "sk-b")],
        );
        let first: Vec<String> = (0..4)
            .map(|_| ordered_keys("claude", &p)[0].label.clone())
            .collect();
        assert_eq!(first, ["primary", "B", "primary", "B"]);
        mark_failed("claude", &p, "primary");
        for _ in 0..2 {
            let order = ordered_keys("claude", &p);
            assert_eq!(order[0].label, "B");
            assert_eq!(order[1].label, "primary");
        }
        // Other apps keep their own state.
        assert_eq!(ordered_keys("codex", &p)[0].label, "primary");
    }

    #[test]
    fn only_429_and_401_rotate() {
        let e = |status| ProxyError::UpstreamError {
            status,
            body: None,
            headers: None,
        };
        assert!(should_rotate(&e(429)));
        assert!(should_rotate(&e(401)));
        assert!(!should_rotate(&e(500)));
        assert!(!should_rotate(&e(400)));
    }
}
