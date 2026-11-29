//! Provider API keys in the OS keychain (CCS-304 follow-up).
//!
//! When the "store provider API keys in the keychain" setting is on, the
//! known secret fields of a provider's `settings_config` (per app, see
//! [`secret_fields`]) are written to a [`SecretVault`] and replaced in SQLite
//! by `keyring:<id>` references. References are resolved again whenever a
//! provider is read through the DAO, so live-config writers, the proxy and
//! the UI keep seeing plaintext values.
//!
//! Reference ids are deterministic (`<app>/<provider id>/<field path>`), so
//! re-saving a provider overwrites its entry instead of leaking new ones.

use std::collections::HashMap;
use std::io;
use std::sync::Mutex;

use serde_json::Value;

use super::keychain::KeychainTokenStore;
use super::token_store::SecureTokenStore;

/// Prefix of a keychain reference stored in place of a secret.
pub const KEY_REF_PREFIX: &str = "keyring:";

/// Keychain account prefix for provider keys (service is `cc-switch`).
const ACCOUNT_PREFIX: &str = "provider-key:";

/// Keyed secret storage for provider keys.
pub trait SecretVault: Send + Sync {
    fn get(&self, id: &str) -> io::Result<Option<String>>;
    fn set(&self, id: &str, value: &str) -> io::Result<()>;
    fn delete(&self, id: &str) -> io::Result<()>;
}

/// OS keychain vault: one keychain entry per secret, memoised in memory so
/// provider reads on the request path do not hit the keychain every time.
#[derive(Default)]
pub struct KeyringVault {
    cache: Mutex<HashMap<String, String>>,
}

impl KeyringVault {
    pub fn new() -> Self {
        Self::default()
    }

    fn entry(id: &str) -> KeychainTokenStore {
        KeychainTokenStore::new(format!("{ACCOUNT_PREFIX}{id}"))
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl SecretVault for KeyringVault {
    fn get(&self, id: &str) -> io::Result<Option<String>> {
        if let Some(value) = self.cache().get(id) {
            return Ok(Some(value.clone()));
        }
        let value = Self::entry(id).load()?;
        if let Some(v) = &value {
            self.cache().insert(id.to_string(), v.clone());
        }
        Ok(value)
    }

    fn set(&self, id: &str, value: &str) -> io::Result<()> {
        let entry = Self::entry(id);
        entry.save(value)?;
        // Read back before the caller drops its only other copy.
        if entry.load()?.as_deref() != Some(value) {
            return Err(io::Error::other("keychain read-back mismatch"));
        }
        self.cache().insert(id.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, id: &str) -> io::Result<()> {
        self.cache().remove(id);
        Self::entry(id).delete()
    }
}

/// In-memory vault used by tests (and as a fake keychain).
#[cfg(test)]
#[derive(Default)]
pub(crate) struct MemoryVault {
    pub entries: Mutex<HashMap<String, String>>,
    pub fail: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
impl MemoryVault {
    pub fn len(&self) -> usize {
        self.entries.lock().unwrap().len()
    }

    fn check(&self) -> io::Result<()> {
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            Err(io::Error::other("keychain unavailable"))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
impl SecretVault for MemoryVault {
    fn get(&self, id: &str) -> io::Result<Option<String>> {
        self.check()?;
        Ok(self.entries.lock().unwrap().get(id).cloned())
    }
    fn set(&self, id: &str, value: &str) -> io::Result<()> {
        self.check()?;
        self.entries
            .lock()
            .unwrap()
            .insert(id.to_string(), value.to_string());
        Ok(())
    }
    fn delete(&self, id: &str) -> io::Result<()> {
        self.check()?;
        self.entries.lock().unwrap().remove(id);
        Ok(())
    }
}

/// Known secret fields of `settings_config`, per app, as JSON paths.
///
/// Keys embedded in TOML text (Codex and Grok Build `config`) are handled
/// separately, see [`toml_secret_paths`].
pub fn secret_fields(app_type: &str) -> &'static [&'static [&'static str]] {
    match app_type {
        "claude" | "claude-desktop" => &[
            &["env", "ANTHROPIC_AUTH_TOKEN"],
            &["env", "ANTHROPIC_API_KEY"],
            &["env", "OPENROUTER_API_KEY"],
            &["env", "GOOGLE_API_KEY"],
        ],
        "codex" => &[&["auth", "OPENAI_API_KEY"]],
        "gemini" => &[&["env", "GEMINI_API_KEY"], &["env", "GOOGLE_API_KEY"]],
        "opencode" => &[&["options", "apiKey"]],
        "openclaw" => &[&["apiKey"]],
        "hermes" => &[&["api_key"]],
        _ => &[],
    }
}

/// Vault id of one secret field of one provider.
pub fn key_id(app_type: &str, provider_id: &str, path: &[&str]) -> String {
    format!("{app_type}/{provider_id}/{}", path.join("."))
}

/// The vault id when `value` is a keychain reference.
pub fn ref_id(value: &str) -> Option<&str> {
    value
        .strip_prefix(KEY_REF_PREFIX)
        .filter(|id| !id.is_empty())
}

fn field_mut<'a>(settings: &'a mut Value, path: &[&str]) -> Option<&'a mut Value> {
    path.iter()
        .try_fold(settings, |node, key| node.as_object_mut()?.get_mut(*key))
}

/// Move the plaintext secrets of `settings` into `vault`, replacing them by
/// references. A field the vault refuses keeps its plaintext value (logged),
/// so saving a provider never fails because of the keychain. Returns the
/// number of fields moved.
pub fn externalize(
    vault: &dyn SecretVault,
    app_type: &str,
    provider_id: &str,
    settings: &mut Value,
) -> usize {
    let mut moved = 0;
    for path in secret_fields(app_type) {
        let Some(Value::String(value)) = field_mut(settings, path) else {
            continue;
        };
        if value.trim().is_empty() || ref_id(value).is_some() {
            continue;
        }
        let id = key_id(app_type, provider_id, path);
        match vault.set(&id, value) {
            Ok(()) => {
                *value = format!("{KEY_REF_PREFIX}{id}");
                moved += 1;
            }
            Err(e) => log::warn!("[provider-keys] keychain refused {id}, kept in database: {e}"),
        }
    }
    moved += externalize_toml(vault, app_type, provider_id, settings);
    moved
}

/// Settings field that holds TOML text with inline secrets.
const TOML_FIELD: &str = "config";

fn is_codex_secret_key(key: &str) -> bool {
    matches!(key, "api_key" | "token" | "experimental_bearer_token")
        || key.ends_with("_api_key")
        || key.ends_with("_token")
}

/// Paths (within the TOML document) of inline secrets, per app:
/// Codex `experimental_bearer_token` and the key/token fields of each
/// `[model_providers.<name>]`; Grok Build `[model.<name>].api_key`.
/// `env_key` is not a secret (it names an environment variable).
pub fn toml_secret_paths(app_type: &str, doc: &toml_edit::DocumentMut) -> Vec<Vec<String>> {
    fn scan(
        root: &toml_edit::Table,
        table: &str,
        is_secret: fn(&str) -> bool,
        out: &mut Vec<Vec<String>>,
    ) {
        let Some(entries) = root.get(table).and_then(|i| i.as_table_like()) else {
            return;
        };
        for (name, entry) in entries.iter() {
            let Some(fields) = entry.as_table_like() else {
                continue;
            };
            for (key, value) in fields.iter() {
                if value.as_str().is_some() && is_secret(key) {
                    out.push(vec![table.to_string(), name.to_string(), key.to_string()]);
                }
            }
        }
    }
    let root = doc.as_table();
    let mut out = Vec::new();
    match app_type {
        "codex" => {
            if root
                .get("experimental_bearer_token")
                .and_then(|i| i.as_str())
                .is_some()
            {
                out.push(vec!["experimental_bearer_token".to_string()]);
            }
            scan(root, "model_providers", is_codex_secret_key, &mut out);
        }
        "grokbuild" => scan(root, "model", |k| k == "api_key", &mut out),
        _ => {}
    }
    out
}

fn toml_value_mut<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    path: &[String],
) -> Option<&'a mut toml_edit::Value> {
    let mut item = doc.as_item_mut();
    for key in path {
        item = item.get_mut(key.as_str())?;
    }
    item.as_value_mut()
}

/// Replace a TOML string value, keeping its surrounding whitespace/comments.
fn set_toml_str(value: &mut toml_edit::Value, new: &str) {
    let decor = value.decor().clone();
    *value = toml_edit::Value::from(new);
    *value.decor_mut() = decor;
}

fn externalize_toml(
    vault: &dyn SecretVault,
    app_type: &str,
    provider_id: &str,
    settings: &mut Value,
) -> usize {
    let Some(Value::String(text)) = field_mut(settings, &[TOML_FIELD]) else {
        return 0;
    };
    let Ok(mut doc) = text.parse::<toml_edit::DocumentMut>() else {
        return 0;
    };
    let mut moved = 0;
    for path in toml_secret_paths(app_type, &doc) {
        let Some(value) = toml_value_mut(&mut doc, &path) else {
            continue;
        };
        let Some(secret) = value.as_str().map(str::to_string) else {
            continue;
        };
        if secret.trim().is_empty() || ref_id(&secret).is_some() {
            continue;
        }
        let id = format!("{app_type}/{provider_id}/{TOML_FIELD}.{}", path.join("."));
        match vault.set(&id, &secret) {
            Ok(()) => {
                set_toml_str(value, &format!("{KEY_REF_PREFIX}{id}"));
                moved += 1;
            }
            Err(e) => log::warn!("[provider-keys] keychain refused {id}, kept in database: {e}"),
        }
    }
    if moved > 0 {
        *text = doc.to_string();
    }
    moved
}

/// Every TOML scalar value in `item` (tables, inline tables, arrays).
fn visit_toml_values(item: &mut toml_edit::Item, f: &mut dyn FnMut(&mut toml_edit::Value)) {
    fn visit_value(value: &mut toml_edit::Value, f: &mut dyn FnMut(&mut toml_edit::Value)) {
        match value {
            toml_edit::Value::InlineTable(t) => t.iter_mut().for_each(|(_, v)| visit_value(v, f)),
            toml_edit::Value::Array(a) => a.iter_mut().for_each(|v| visit_value(v, f)),
            other => f(other),
        }
    }
    match item {
        toml_edit::Item::Value(v) => visit_value(v, f),
        toml_edit::Item::Table(t) => t.iter_mut().for_each(|(_, i)| visit_toml_values(i, f)),
        toml_edit::Item::ArrayOfTables(a) => a
            .iter_mut()
            .for_each(|t| t.iter_mut().for_each(|(_, i)| visit_toml_values(i, f))),
        toml_edit::Item::None => {}
    }
}

/// TOML text that may contain references (cheap pre-check before parsing).
fn as_toml_with_refs(text: &str) -> Option<toml_edit::DocumentMut> {
    if ref_id(text).is_some() || !text.contains(KEY_REF_PREFIX) {
        return None;
    }
    text.parse().ok()
}

fn resolve_id(vault: &dyn SecretVault, id: &str, out: &mut Resolved) -> Option<String> {
    match vault.get(id) {
        Ok(Some(secret)) => {
            out.resolved += 1;
            Some(secret)
        }
        Ok(None) => {
            log::warn!("[provider-keys] no keychain entry for {id}");
            out.unresolved += 1;
            None
        }
        Err(e) => {
            log::warn!("[provider-keys] keychain read failed for {id}: {e}");
            out.unresolved += 1;
            None
        }
    }
}

/// Every keychain reference anywhere in `settings`.
pub fn collect_refs(settings: &Value) -> Vec<String> {
    fn walk(node: &Value, out: &mut Vec<String>) {
        match node {
            Value::String(s) => {
                if let Some(id) = ref_id(s) {
                    out.push(id.to_string());
                } else if let Some(mut doc) = as_toml_with_refs(s) {
                    visit_toml_values(doc.as_item_mut(), &mut |v| {
                        if let Some(id) = v.as_str().and_then(ref_id) {
                            out.push(id.to_string());
                        }
                    });
                }
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(settings, &mut out);
    out
}

/// Outcome of resolving the references of one settings document.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Resolved {
    pub resolved: usize,
    pub unresolved: usize,
}

/// Replace every keychain reference in `settings` by its secret. References
/// the vault cannot resolve are left in place (and counted).
pub fn resolve(vault: &dyn SecretVault, settings: &mut Value) -> Resolved {
    fn walk(vault: &dyn SecretVault, node: &mut Value, out: &mut Resolved) {
        match node {
            Value::String(s) => {
                if let Some(id) = ref_id(s) {
                    if let Some(secret) = resolve_id(vault, id, out) {
                        *s = secret;
                    }
                } else if let Some(mut doc) = as_toml_with_refs(s) {
                    let before = out.resolved;
                    visit_toml_values(doc.as_item_mut(), &mut |v| {
                        let Some(id) = v.as_str().and_then(ref_id).map(str::to_string) else {
                            return;
                        };
                        if let Some(secret) = resolve_id(vault, &id, out) {
                            set_toml_str(v, &secret);
                        }
                    });
                    if out.resolved > before {
                        *s = doc.to_string();
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|v| walk(vault, v, out)),
            Value::Object(map) => map.values_mut().for_each(|v| walk(vault, v, out)),
            _ => {}
        }
    }
    let mut out = Resolved::default();
    walk(vault, settings, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn externalize_then_resolve_round_trips_known_fields() {
        let vault = MemoryVault::default();
        let mut settings = json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-ant-secret",
                "ANTHROPIC_BASE_URL": "https://api.example.com",
                "ANTHROPIC_API_KEY": ""
            }
        });
        let original = settings.clone();
        assert_eq!(externalize(&vault, "claude", "p1", &mut settings), 1);
        assert_eq!(
            settings["env"]["ANTHROPIC_AUTH_TOKEN"],
            "keyring:claude/p1/env.ANTHROPIC_AUTH_TOKEN"
        );
        // Non-secret and empty fields are untouched.
        assert_eq!(
            settings["env"]["ANTHROPIC_BASE_URL"],
            "https://api.example.com"
        );
        assert_eq!(settings["env"]["ANTHROPIC_API_KEY"], "");
        assert!(!settings.to_string().contains("sk-ant-secret"));
        assert_eq!(collect_refs(&settings).len(), 1);

        // Idempotent: references are not externalized again.
        assert_eq!(externalize(&vault, "claude", "p1", &mut settings), 0);

        let out = resolve(&vault, &mut settings);
        assert_eq!(
            out,
            Resolved {
                resolved: 1,
                unresolved: 0
            }
        );
        assert_eq!(settings, original);
    }

    #[test]
    fn every_app_has_its_key_fields_covered() {
        let cases = [
            (
                "codex",
                json!({"auth": {"OPENAI_API_KEY": "k"}, "config": "model = \"x\""}),
            ),
            (
                "gemini",
                json!({"env": {"GEMINI_API_KEY": "k", "GOOGLE_API_KEY": "k2"}}),
            ),
            (
                "opencode",
                json!({"options": {"apiKey": "k", "baseURL": "u"}}),
            ),
            ("openclaw", json!({"apiKey": "k", "baseUrl": "u"})),
            ("hermes", json!({"api_key": "k", "base_url": "u"})),
            ("claude-desktop", json!({"env": {"ANTHROPIC_API_KEY": "k"}})),
        ];
        for (app, mut settings) in cases {
            let vault = MemoryVault::default();
            let original = settings.clone();
            assert!(externalize(&vault, app, "id", &mut settings) >= 1, "{app}");
            assert!(!settings.to_string().contains("\"k\""), "{app}: {settings}");
            resolve(&vault, &mut settings);
            assert_eq!(settings, original, "{app}");
        }
    }

    #[test]
    fn refused_writes_keep_plaintext_and_missing_entries_stay_references() {
        let vault = MemoryVault::default();
        vault.fail.store(true, std::sync::atomic::Ordering::SeqCst);
        let mut settings = json!({"apiKey": "k"});
        assert_eq!(externalize(&vault, "openclaw", "p", &mut settings), 0);
        assert_eq!(settings["apiKey"], "k");

        let vault = MemoryVault::default();
        let mut settings = json!({"apiKey": "keyring:openclaw/other/apiKey"});
        let out = resolve(&vault, &mut settings);
        assert_eq!(out.unresolved, 1);
        assert_eq!(settings["apiKey"], "keyring:openclaw/other/apiKey");
    }

    const CODEX_TOML: &str = r#"# Codex provider
model_provider = "acme"   # trailing comment
model = "gpt-5"
experimental_bearer_token = "sk-bearer"

[model_providers.acme]
name = "Acme"
base_url = "https://acme.example/v1"
env_key = "ACME_API_KEY"   # env var name, not a secret
api_key = "sk-acme"   # inline key
wire_api = "responses"

[model_providers.other]
query_token = "tok-other"
max_output_tokens = 100
"#;

    #[test]
    fn codex_toml_keys_round_trip_byte_for_byte() {
        let vault = MemoryVault::default();
        let mut settings = json!({"auth": {}, "config": CODEX_TOML});
        assert_eq!(externalize(&vault, "codex", "p1", &mut settings), 3);

        let stored = settings["config"].as_str().unwrap().to_string();
        let expected = CODEX_TOML
            .replace(
                "\"sk-bearer\"",
                "\"keyring:codex/p1/config.experimental_bearer_token\"",
            )
            .replace(
                "\"sk-acme\"",
                "\"keyring:codex/p1/config.model_providers.acme.api_key\"",
            )
            .replace(
                "\"tok-other\"",
                "\"keyring:codex/p1/config.model_providers.other.query_token\"",
            );
        assert_eq!(stored, expected, "only the key values change");
        assert!(stored.contains("env_key = \"ACME_API_KEY\""));
        assert_eq!(collect_refs(&settings).len(), 3);
        assert_eq!(vault.len(), 3);

        // Idempotent.
        assert_eq!(externalize(&vault, "codex", "p1", &mut settings), 0);

        let out = resolve(&vault, &mut settings);
        assert_eq!(
            out,
            Resolved {
                resolved: 3,
                unresolved: 0
            }
        );
        assert_eq!(settings["config"].as_str().unwrap(), CODEX_TOML);
    }

    #[test]
    fn grok_toml_keys_round_trip_byte_for_byte() {
        let toml = r#"[models]
default = "grok"

# selected model
[model.grok]
model = "grok-4"
base_url = "https://api.x.ai/v1"
api_key = "xai-secret"

[model.alt]
model = "grok-3"
env_key = "XAI_API_KEY"
"#;
        let vault = MemoryVault::default();
        let mut settings = json!({"config": toml});
        assert_eq!(externalize(&vault, "grokbuild", "g", &mut settings), 1);
        assert_eq!(
            settings["config"].as_str().unwrap(),
            toml.replace(
                "\"xai-secret\"",
                "\"keyring:grokbuild/g/config.model.grok.api_key\""
            )
        );
        resolve(&vault, &mut settings);
        assert_eq!(settings["config"].as_str().unwrap(), toml);
    }

    #[test]
    fn unparsable_or_keyless_toml_is_left_alone() {
        let vault = MemoryVault::default();
        let mut broken = json!({"config": "api_key = \"x\" [[[ not toml"});
        let before = broken.clone();
        assert_eq!(externalize(&vault, "codex", "p", &mut broken), 0);
        assert_eq!(broken, before);
        let mut plain = json!({"config": "model = \"gpt\"\n"});
        assert_eq!(externalize(&vault, "codex", "p", &mut plain), 0);
        assert_eq!(resolve(&vault, &mut plain), Resolved::default());
        assert_eq!(plain["config"], "model = \"gpt\"\n");
    }
}
