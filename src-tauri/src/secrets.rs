//! OS keychain storage for CC Switch's own secrets (FEAT-06).
//!
//! Secrets in the database (provider `settings_config`, universal providers)
//! and in `settings.json` (WebDAV password, S3 secret key, sync passphrase)
//! are replaced by *references* (`ccs-secret:v1:<account>`) whose value lives
//! in the OS keychain (macOS Keychain, Windows Credential Manager, Secret
//! Service on Linux). The DAO / settings layers resolve references on read,
//! so the rest of the app keeps seeing plaintext. Live CLI config files still
//! get plaintext keys because the CLIs read them.
//!
//! When no keychain is available (e.g. headless Linux without a Secret Service)
//! everything falls back to plaintext and [`status`] reports why.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, RwLock};

use serde::Serialize;
use serde_json::Value;

const SERVICE: &str = "cc-switch";
pub const REF_PREFIX: &str = "ccs-secret:v1:";

/// A place to keep secrets.
pub trait SecretBackend: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn set(&self, account: &str, value: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// The OS keychain via the `keyring` crate.
pub struct KeyringBackend;

impl SecretBackend for KeyringBackend {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(SERVICE, account).map_err(|e| e.to_string())?;
        match entry.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&self, account: &str, value: &str) -> Result<(), String> {
        keyring::Entry::new(SERVICE, account)
            .and_then(|e| e.set_password(value))
            .map_err(|e| e.to_string())
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        match keyring::Entry::new(SERVICE, account).and_then(|e| e.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// In-memory backend for tests.
#[cfg(test)]
#[derive(Default)]
pub struct MemoryBackend {
    map: Mutex<HashMap<String, String>>,
}

#[cfg(test)]
impl SecretBackend for MemoryBackend {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self
            .map
            .lock()
            .map_err(|e| e.to_string())?
            .get(account)
            .cloned())
    }
    fn set(&self, account: &str, value: &str) -> Result<(), String> {
        self.map
            .lock()
            .map_err(|e| e.to_string())?
            .insert(account.to_string(), value.to_string());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.map.lock().map_err(|e| e.to_string())?.remove(account);
        Ok(())
    }
}

/// Current secure-storage state, reported to the UI.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SecretStatus {
    /// The user wants secrets in the keychain (setting, default on).
    pub enabled: bool,
    /// A working keychain was found.
    pub available: bool,
    /// Why the keychain is unavailable, when it is.
    pub reason: Option<String>,
}

impl SecretStatus {
    pub fn active(&self) -> bool {
        self.enabled && self.available
    }
}

struct State {
    backend: Option<Box<dyn SecretBackend>>,
    status: SecretStatus,
    /// Values already read from / written to the keychain, so hot paths
    /// (the proxy reads providers per request) never hit the OS keychain twice.
    cache: Mutex<HashMap<String, String>>,
}

fn uninitialized() -> State {
    State {
        cache: Mutex::new(HashMap::new()),
        backend: None,
        status: SecretStatus {
            enabled: false,
            available: false,
            reason: Some("not initialized".into()),
        },
    }
}

fn global() -> &'static RwLock<State> {
    static STATE: OnceLock<RwLock<State>> = OnceLock::new();
    STATE.get_or_init(|| RwLock::new(uninitialized()))
}

// Tests install a per-thread backend so parallel tests never see each
// other's keychain (production code always uses the global state).
#[cfg(test)]
thread_local! {
    static TEST_STATE: std::cell::RefCell<Option<State>> = const { std::cell::RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&State) -> R) -> R {
    #[cfg(test)]
    {
        let mut f = Some(f);
        let r = TEST_STATE.with(|t| t.borrow().as_ref().map(|st| (f.take().unwrap())(st)));
        if let Some(r) = r {
            return r;
        }
        return f.take().unwrap()(&global().read().unwrap_or_else(|e| e.into_inner()));
    }
    #[cfg(not(test))]
    f(&global().read().unwrap_or_else(|e| e.into_inner()))
}

fn with_state_mut<R>(f: impl FnOnce(&mut State) -> R) -> R {
    #[cfg(test)]
    {
        TEST_STATE.with(|t| {
            let mut slot = t.borrow_mut();
            let st = slot.get_or_insert_with(uninitialized);
            f(st)
        })
    }
    #[cfg(not(test))]
    f(&mut global().write().unwrap_or_else(|e| e.into_inner()))
}

/// Check that a backend can store, read back and delete a value.
pub fn probe(backend: &dyn SecretBackend) -> Result<(), String> {
    let account = format!("probe/{}", uuid::Uuid::new_v4().simple());
    backend.set(&account, "ok")?;
    let read = backend.get(&account);
    let _ = backend.delete(&account);
    match read? {
        Some(v) if v == "ok" => Ok(()),
        _ => Err("keychain did not return the stored value".into()),
    }
}

/// Install `backend` (already probed or `None` = unavailable) and the user's
/// preference. Called once at startup; tests call it with a [`MemoryBackend`].
pub fn install(backend: Result<Box<dyn SecretBackend>, String>, enabled: bool) {
    with_state_mut(|st| match backend {
        Ok(b) => {
            st.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
            st.backend = Some(b);
            st.status = SecretStatus {
                enabled,
                available: true,
                reason: None,
            };
        }
        Err(reason) => {
            st.backend = None;
            st.status = SecretStatus {
                enabled,
                available: false,
                reason: Some(reason),
            };
        }
    })
}

/// Probe the OS keychain and install it (or the plaintext fallback).
pub fn init_os_keychain(enabled: bool) {
    let backend: Box<dyn SecretBackend> = Box::new(KeyringBackend);
    match probe(backend.as_ref()) {
        Ok(()) => install(Ok(backend), enabled),
        Err(e) => {
            log::warn!("[secrets] OS keychain unavailable, storing secrets in plaintext: {e}");
            install(Err(e), enabled);
        }
    }
}

pub fn status() -> SecretStatus {
    with_state(|st| st.status.clone())
}

pub fn set_enabled(enabled: bool) {
    with_state_mut(|st| st.status.enabled = enabled);
}

pub fn is_ref(s: &str) -> bool {
    s.starts_with(REF_PREFIX)
}

/// Store `plain` under `account` and return its reference. When secure
/// storage is off/unavailable the plaintext is returned unchanged.
pub fn protect_str(account: &str, plain: &str) -> String {
    if plain.is_empty() || is_ref(plain) {
        return plain.to_string();
    }
    with_state(|st| {
        if !st.status.active() {
            return plain.to_string();
        }
        let Some(backend) = st.backend.as_ref() else {
            return plain.to_string();
        };
        let cached = st
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(account)
            .cloned();
        if cached.as_deref() == Some(plain) {
            return format!("{REF_PREFIX}{account}");
        }
        match backend.set(account, plain) {
            Ok(()) => {
                st.cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(account.to_string(), plain.to_string());
                format!("{REF_PREFIX}{account}")
            }
            Err(e) => {
                log::warn!("[secrets] keychain write failed for {account}, keeping plaintext: {e}");
                plain.to_string()
            }
        }
    })
}

/// Resolve a reference; plaintext is returned unchanged. When the keychain
/// entry cannot be read the reference itself is returned (and logged), so a
/// later save never overwrites the stored secret with an empty value.
pub fn reveal_str(value: &str) -> String {
    let Some(account) = value.strip_prefix(REF_PREFIX) else {
        return value.to_string();
    };
    with_state(|st| {
        if let Some(v) = st
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(account)
        {
            return v.clone();
        }
        let Some(backend) = st.backend.as_ref() else {
            log::warn!("[secrets] reference {account} found but no keychain is available");
            return value.to_string();
        };
        match backend.get(account) {
            Ok(Some(v)) => {
                st.cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(account.to_string(), v.clone());
                v
            }
            Ok(None) => {
                log::warn!("[secrets] keychain entry {account} is missing");
                value.to_string()
            }
            Err(e) => {
                log::warn!("[secrets] keychain read failed for {account}: {e}");
                value.to_string()
            }
        }
    })
}

/// Remove the keychain entry behind a reference (no-op for plaintext).
pub fn forget(value: &str) {
    let Some(account) = value.strip_prefix(REF_PREFIX) else {
        return;
    };
    with_state(|st| {
        st.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(account);
        if let Some(backend) = st.backend.as_ref() {
            if let Err(e) = backend.delete(account) {
                log::warn!("[secrets] keychain delete failed for {account}: {e}");
            }
        }
    })
}

/// Whether a JSON / TOML key name holds a secret.
pub fn is_secret_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase().replace('-', "_");
    k.contains("api_key")
        || k.contains("apikey")
        || k.contains("secret")
        || k.contains("password")
        || k.ends_with("token")
        || k == "authorization"
        || k == "proxy_authorization"
}

/// Callback of [`walk_strings`]: JSON path, holding key, string.
type StringVisitor<'a> = dyn FnMut(&[String], Option<&str>, &mut String) + 'a;

/// Visit every string in `value`. `f` gets the JSON path, the key that holds
/// the string (`None` for array items) and the string itself.
fn walk_strings(
    value: &mut Value,
    path: &mut Vec<String>,
    key: Option<&str>,
    f: &mut StringVisitor,
) {
    match value {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                path.push(k.clone());
                walk_strings(v, path, Some(k), f);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                path.push(i.to_string());
                walk_strings(v, path, None, f);
                path.pop();
            }
        }
        Value::String(s) => f(path, key, s),
        _ => {}
    }
}

/// Visit the strings that hold a secret directly: values under a secret key
/// and references.
fn walk(value: &mut Value, path: &mut Vec<String>, f: &mut dyn FnMut(&[String], &mut String)) {
    walk_strings(value, path, None, &mut |p, key, s| {
        if key.is_some_and(is_secret_key) || is_ref(s) {
            f(p, s);
        }
    });
}

// ---------------------------------------------------------------------------
// Secrets embedded in TOML text (SR-01): Codex keeps its `config.toml` as a
// string in `settings_config.config`, where `experimental_bearer_token` and
// `http_headers.Authorization` hold credentials.
// ---------------------------------------------------------------------------

/// Cheap pre-filter before trying to parse a string as TOML.
fn may_be_toml(s: &str) -> bool {
    s.contains('=') && (s.contains('\n') || s.contains('['))
}

fn toml_walk_item(
    item: &mut toml_edit::Item,
    path: &mut Vec<String>,
    f: &mut dyn FnMut(&[String], &mut String) -> bool,
) -> bool {
    match item {
        toml_edit::Item::Table(t) => toml_walk_table(t, path, f),
        toml_edit::Item::Value(v) => toml_walk_value(v, path, None, f),
        toml_edit::Item::ArrayOfTables(arr) => {
            let mut changed = false;
            for (i, t) in arr.iter_mut().enumerate() {
                path.push(i.to_string());
                changed |= toml_walk_table(t, path, f);
                path.pop();
            }
            changed
        }
        toml_edit::Item::None => false,
    }
}

fn toml_walk_table(
    t: &mut toml_edit::Table,
    path: &mut Vec<String>,
    f: &mut dyn FnMut(&[String], &mut String) -> bool,
) -> bool {
    let mut changed = false;
    for (k, item) in t.iter_mut() {
        let key = k.get().to_string();
        path.push(key.clone());
        changed |= match item {
            toml_edit::Item::Value(v) => toml_walk_value(v, path, Some(&key), f),
            other => toml_walk_item(other, path, f),
        };
        path.pop();
    }
    changed
}

fn toml_walk_value(
    v: &mut toml_edit::Value,
    path: &mut Vec<String>,
    key: Option<&str>,
    f: &mut dyn FnMut(&[String], &mut String) -> bool,
) -> bool {
    match v {
        toml_edit::Value::String(formatted) => {
            let mut s = formatted.value().clone();
            if !(key.is_some_and(is_secret_key) || is_ref(&s)) {
                return false;
            }
            if !f(path, &mut s) {
                return false;
            }
            let decor = formatted.decor().clone();
            let mut replacement = toml_edit::Formatted::new(s);
            *replacement.decor_mut() = decor;
            *formatted = replacement;
            true
        }
        toml_edit::Value::InlineTable(t) => {
            let mut changed = false;
            for (k, v) in t.iter_mut() {
                let key = k.get().to_string();
                path.push(key.clone());
                changed |= toml_walk_value(v, path, Some(&key), f);
                path.pop();
            }
            changed
        }
        toml_edit::Value::Array(arr) => {
            let mut changed = false;
            for (i, v) in arr.iter_mut().enumerate() {
                path.push(i.to_string());
                changed |= toml_walk_value(v, path, None, f);
                path.pop();
            }
            changed
        }
        _ => false,
    }
}

/// Apply `f` to every secret string inside TOML `text`. `f` returns whether it
/// changed the value. Returns the new text when anything changed (formatting
/// and comments are preserved), `None` otherwise or when `text` is not TOML.
fn transform_toml_text(
    text: &str,
    f: &mut dyn FnMut(&[String], &mut String) -> bool,
) -> Option<String> {
    let mut doc: toml_edit::DocumentMut = text.parse().ok()?;
    let changed = toml_walk_table(doc.as_table_mut(), &mut Vec::new(), f);
    changed.then(|| doc.to_string())
}

/// Visit strings that are not secrets themselves but may embed secrets
/// (TOML documents).
fn walk_embedded(value: &mut Value, f: &mut dyn FnMut(&[String], &mut String)) {
    walk_strings(value, &mut Vec::new(), None, &mut |p, key, s| {
        if !(key.is_some_and(is_secret_key) || is_ref(s)) {
            f(p, s);
        }
    });
}

/// Replace secret strings in `value` by keychain references under
/// `<scope>/<json path>` (and `<scope>/<json path>#<toml path>` for secrets
/// inside embedded TOML documents).
pub fn protect_json(value: &mut Value, scope: &str) {
    if !status().active() {
        return;
    }
    walk(value, &mut Vec::new(), &mut |path, s| {
        if !s.is_empty() && !is_ref(s) {
            let account = format!("{scope}/{}", path.join("."));
            *s = protect_str(&account, s);
        }
    });
    walk_embedded(value, &mut |path, s| {
        if !may_be_toml(s) {
            return;
        }
        let base = format!("{scope}/{}", path.join("."));
        if let Some(new_text) = transform_toml_text(s, &mut |tpath, secret| {
            if secret.is_empty() || is_ref(secret) {
                return false;
            }
            let account = format!("{base}#{}", tpath.join("."));
            let protected = protect_str(&account, secret);
            let changed = protected != *secret;
            *secret = protected;
            changed
        }) {
            *s = new_text;
        }
    });
}

/// Replace references in `value` by their secrets.
pub fn reveal_json(value: &mut Value) {
    walk(value, &mut Vec::new(), &mut |_, s| {
        if is_ref(s) {
            *s = reveal_str(s);
        }
    });
    walk_embedded(value, &mut |_, s| {
        if !s.contains(REF_PREFIX) {
            return;
        }
        if let Some(new_text) = transform_toml_text(s, &mut |_, secret| {
            if !is_ref(secret) {
                return false;
            }
            let revealed = reveal_str(secret);
            let changed = revealed != *secret;
            *secret = revealed;
            changed
        }) {
            *s = new_text;
        }
    });
}

/// Blank out secrets and references, including inside embedded TOML
/// (exports without secrets).
pub fn strip_json(value: &mut Value) {
    walk(value, &mut Vec::new(), &mut |_, s| s.clear());
    walk_embedded(value, &mut |_, s| {
        if !may_be_toml(s) {
            return;
        }
        if let Some(new_text) = transform_toml_text(s, &mut |_, secret| {
            let changed = !secret.is_empty();
            secret.clear();
            changed
        }) {
            *s = new_text;
        }
    });
}

// ---------------------------------------------------------------------------
// MCP server specs (EX-01): secret-looking `env` / `headers` values.
// ---------------------------------------------------------------------------

/// Sections of an MCP server spec whose values may hold credentials.
const MCP_SECRET_SECTIONS: [&str; 3] = ["env", "headers", "http_headers"];

/// Visit the secret-looking string values (key rule of [`is_secret_key`]) and
/// references in the `env` / `headers` sections of an MCP server spec.
fn walk_mcp(spec: &mut Value, f: &mut dyn FnMut(&str, &str, &mut String)) {
    let Some(obj) = spec.as_object_mut() else {
        return;
    };
    for section in MCP_SECRET_SECTIONS {
        let Some(map) = obj.get_mut(section).and_then(Value::as_object_mut) else {
            continue;
        };
        for (k, v) in map.iter_mut() {
            if let Value::String(s) = v {
                if is_secret_key(k) || is_ref(s) {
                    f(section, k, s);
                }
            }
        }
    }
}

/// Keychain scope of an MCP server's secrets.
pub fn mcp_scope(server_id: &str) -> String {
    format!("mcp/{server_id}")
}

/// Replace secret `env` / `headers` values of an MCP server spec by keychain
/// references (no-op when secure storage is inactive).
pub fn protect_mcp_spec(spec: &mut Value, server_id: &str) {
    if !status().active() {
        return;
    }
    let scope = mcp_scope(server_id);
    walk_mcp(spec, &mut |section, key, s| {
        if !s.is_empty() && !is_ref(s) {
            *s = protect_str(&format!("{scope}/{section}.{key}"), s);
        }
    });
}

/// Resolve the references in an MCP server spec.
pub fn reveal_mcp_spec(spec: &mut Value) {
    walk_mcp(spec, &mut |_, _, s| {
        if is_ref(s) {
            *s = reveal_str(s);
        }
    });
}

/// Blank secret `env` / `headers` values and references of an MCP server
/// spec (exports without secrets).
pub fn strip_mcp_spec(spec: &mut Value) {
    walk_mcp(spec, &mut |_, _, s| s.clear());
}

/// References held by an MCP server spec.
pub fn mcp_refs(spec: &Value) -> Vec<String> {
    let mut refs = Vec::new();
    walk_mcp(&mut spec.clone(), &mut |_, _, s| {
        if is_ref(s) {
            refs.push(s.clone());
        }
    });
    refs
}

/// Provider `meta` keeps usage-script credentials (`usage_script.apiKey`,
/// `usage_script.accessToken`). Only that subtree is protected: other meta
/// keys such as `apiKeyField` name a field, they are not secrets.
pub fn protect_provider_meta(meta: &mut Value, scope: &str) {
    if let Some(us) = meta.get_mut("usage_script") {
        protect_json(us, &format!("{scope}/meta.usage_script"));
    }
}

/// Resolve references in a provider `meta` value.
pub fn reveal_provider_meta(meta: &mut Value) {
    if let Some(us) = meta.get_mut("usage_script") {
        reveal_json(us);
    }
}

/// Blank usage-script credentials in a provider `meta` value.
pub fn strip_provider_meta(meta: &mut Value) {
    if let Some(us) = meta.get_mut("usage_script") {
        strip_json(us);
    }
}

/// Serialize `value`, protect its secrets under `scope` and return the
/// document (managed-auth token stores, SR-01).
pub fn protected_value<T: Serialize>(value: &T, scope: &str) -> Result<Value, String> {
    let mut v = serde_json::to_value(value).map_err(|e| e.to_string())?;
    protect_json(&mut v, scope);
    Ok(v)
}

/// Parse a JSON document written with [`protected_value`], resolving
/// references. Also returns whether the document still holds plaintext
/// secrets that [`protect_json`] would move into the keychain, so callers can
/// rewrite (migrate) the file.
pub fn revealed_document<T: serde::de::DeserializeOwned>(text: &str) -> Result<(T, bool), String> {
    let mut v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut plaintext = false;
    if status().active() {
        walk(&mut v.clone(), &mut Vec::new(), &mut |_, s| {
            plaintext |= !s.is_empty() && !is_ref(s)
        });
    }
    reveal_json(&mut v);
    let parsed = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok((parsed, plaintext))
}

/// Every reference in `value`, including those inside embedded TOML.
pub(crate) fn collect_refs(value: &Value) -> Vec<String> {
    let mut refs = Vec::new();
    let mut v = value.clone();
    walk(&mut v, &mut Vec::new(), &mut |_, s| {
        if is_ref(s) {
            refs.push(s.clone());
        }
    });
    walk_embedded(&mut v, &mut |_, s| {
        if s.contains(REF_PREFIX) {
            transform_toml_text(s, &mut |_, secret| {
                if is_ref(secret) {
                    refs.push(secret.clone());
                }
                false
            });
        }
    });
    refs
}

/// Delete every keychain entry referenced from `value`.
pub fn forget_json(value: &Value) {
    for r in collect_refs(value) {
        forget(&r);
    }
}

/// A protected copy of `value` (for writing to the database).
pub fn protected(value: &Value, scope: &str) -> Value {
    let mut v = value.clone();
    protect_json(&mut v, scope);
    v
}

/// Read the `secureStorage` preference straight from settings.json (the
/// settings store itself resolves references, so it must load after this).
pub fn init_from_settings_file() {
    init_from_settings(true);
}

/// PL-01: the CLI runs often and only reads entries the app wrote, so it
/// skips the write/read/delete probe (a failing read falls back as usual).
pub fn init_from_settings_file_without_probe() {
    init_from_settings(false);
}

fn init_from_settings(probe_keychain: bool) {
    let path = crate::config::cc_switch_data_dir().join("settings.json");
    let enabled = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("secureStorage").and_then(Value::as_bool))
        .unwrap_or(true);
    // PL-09: a portable install must not leave keychain entries on the host.
    if crate::portable::is_portable() {
        install(
            Err(crate::portable::KEYCHAIN_DISABLED_REASON.to_string()),
            enabled,
        );
        return;
    }
    if probe_keychain {
        init_os_keychain(enabled);
    } else {
        install(Ok(Box::new(KeyringBackend)), enabled);
    }
}

/// Whether `value` contains any reference.
#[cfg(test)]
pub fn contains_ref(value: &Value) -> bool {
    !collect_refs(value).is_empty()
}

#[cfg(test)]
pub(crate) fn install_memory_for_tests() {
    install(Ok(Box::new(MemoryBackend::default())), true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secret_key_detection() {
        for k in [
            "ANTHROPIC_AUTH_TOKEN",
            "OPENAI_API_KEY",
            "apiKey",
            "password",
            "secret_access_key",
            "x-api-key",
        ] {
            assert!(is_secret_key(k), "{k}");
        }
        for k in ["ANTHROPIC_BASE_URL", "model", "max_tokens", "name"] {
            assert!(!is_secret_key(k), "{k}");
        }
    }

    #[test]
    fn protect_and_reveal_round_trip() {
        install_memory_for_tests();
        let original = json!({
            "env": {"ANTHROPIC_AUTH_TOKEN": "sk-1", "ANTHROPIC_BASE_URL": "https://x"},
            "options": {"apiKey": "sk-2", "headers": [{"x-api-key": "sk-3"}]},
        });
        let mut v = original.clone();
        protect_json(&mut v, "provider/claude/p1");
        let text = v.to_string();
        assert!(!text.contains("sk-1") && !text.contains("sk-2") && !text.contains("sk-3"));
        assert_eq!(v["env"]["ANTHROPIC_BASE_URL"], "https://x");
        assert!(contains_ref(&v));
        reveal_json(&mut v);
        assert_eq!(v, original);
    }

    #[test]
    fn disabled_or_unavailable_keeps_plaintext() {
        install(Err("no secret service (headless)".into()), true);
        let mut v = json!({"apiKey": "sk"});
        protect_json(&mut v, "s");
        assert_eq!(v["apiKey"], "sk");
        let st = status();
        assert!(!st.available && st.reason.is_some());

        install(Ok(Box::new(MemoryBackend::default())), false);
        protect_json(&mut v, "s");
        assert_eq!(v["apiKey"], "sk");
    }

    #[test]
    fn toml_secrets_are_protected_in_place() {
        install_memory_for_tests();
        let toml = r#"# comment
[model_providers.x]
experimental_bearer_token = "sk-bearer" # keep
http_headers = { Authorization = "Bearer sk-h" }
env_key = "X_API_KEY"
"#;
        let original = json!({"config": toml, "note": "a = b"});
        let mut v = original.clone();
        protect_json(&mut v, "provider/codex/p");
        let text = v["config"].as_str().unwrap();
        assert!(
            !text.contains("sk-bearer") && !text.contains("sk-h"),
            "{text}"
        );
        assert!(text.contains("# comment") && text.contains("# keep"));
        assert!(text.contains(r#"env_key = "X_API_KEY""#));
        assert!(contains_ref(&v));
        let mut stripped = v.clone();
        strip_json(&mut stripped);
        assert!(!stripped.to_string().contains(REF_PREFIX));
        reveal_json(&mut v);
        assert_eq!(v, original);
    }

    #[test]
    fn dangling_reference_is_kept() {
        install_memory_for_tests();
        let r = format!("{REF_PREFIX}missing");
        assert_eq!(reveal_str(&r), r);
    }

    #[test]
    fn forget_removes_entries() {
        install_memory_for_tests();
        let mut v = json!({"apiKey": "sk"});
        protect_json(&mut v, "s");
        forget_json(&v);
        let r = v["apiKey"].as_str().unwrap().to_string();
        reveal_json(&mut v);
        assert_eq!(
            v["apiKey"],
            r.as_str(),
            "forgotten secret stays a reference"
        );
    }

    #[test]
    fn probe_detects_broken_backend() {
        struct Broken;
        impl SecretBackend for Broken {
            fn get(&self, _: &str) -> Result<Option<String>, String> {
                Err("org.freedesktop.DBus.Error.ServiceUnknown".into())
            }
            fn set(&self, _: &str, _: &str) -> Result<(), String> {
                Err("org.freedesktop.DBus.Error.ServiceUnknown".into())
            }
            fn delete(&self, _: &str) -> Result<(), String> {
                Ok(())
            }
        }
        assert!(probe(&Broken).is_err());
        assert!(probe(&MemoryBackend::default()).is_ok());
    }

    /// NX-10: round-trips a real secret through the OS keychain. Needs a
    /// usable keychain, so it only runs when `CC_SWITCH_KEYCHAIN_TESTS=1`
    /// (set by CI on macOS, and on Linux inside `dbus-run-session` with an
    /// unlocked gnome-keyring); elsewhere it returns immediately.
    #[test]
    fn os_keychain_round_trip() {
        if std::env::var("CC_SWITCH_KEYCHAIN_TESTS").as_deref() != Ok("1") {
            eprintln!("skipped: set CC_SWITCH_KEYCHAIN_TESTS=1 to use the OS keychain");
            return;
        }
        let backend = KeyringBackend;
        probe(&backend).expect("keychain probe");

        let account = format!("ci-test/{}", uuid::Uuid::new_v4().simple());
        assert_eq!(backend.get(&account).expect("get missing"), None);
        backend.set(&account, "sk-ant-ü-🔑").expect("set");
        assert_eq!(
            backend.get(&account).expect("get").as_deref(),
            Some("sk-ant-ü-🔑")
        );
        backend.set(&account, "rotated").expect("overwrite");
        assert_eq!(
            backend.get(&account).expect("get rotated").as_deref(),
            Some("rotated")
        );
        backend.delete(&account).expect("delete");
        assert_eq!(backend.get(&account).expect("get deleted"), None);
        // Deleting a missing entry is not an error.
        backend.delete(&account).expect("delete again");
    }
}
