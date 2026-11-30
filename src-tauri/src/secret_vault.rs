//! FEAT-01: provider secrets live outside the database.
//!
//! Provider API keys (and other credential-looking fields in provider
//! settings, universal providers, MCP server configs and proxy live backups)
//! are replaced in the database by a `ccs-secret://<id>` reference. The
//! secret itself is kept in `secrets.vault` next to the database, encrypted
//! with XChaCha20-Poly1305 under a 256-bit master key that is stored in the
//! OS credential store (macOS Keychain, Windows Credential Manager, Secret
//! Service on Linux).
//!
//! - References are deterministic (HMAC of the secret under the master key),
//!   so re-saving a provider never grows the vault and backups of the
//!   database keep resolving on this machine.
//! - Secrets are resolved when rows are read back into `Provider` values,
//!   i.e. right before live configs are written or requests are forwarded.
//! - Exports and sync snapshots carry resolved values (protected by the sync
//!   encryption passphrase, FEAT-02); imports are re-sealed.
//! - Without a usable credential store (headless Linux, CI) nothing is
//!   sealed: values stay inline exactly as before, and a warning is logged
//!   once.
//! - Credentials inside TOML documents stored as JSON strings (Codex
//!   `config` with `experimental_bearer_token`, Grok Build `config` with
//!   `api_key`) are sealed in place with `toml_edit`, so the rest of the TOML
//!   text is preserved byte for byte.
//! - Live config files (`~/.claude/settings.json`, `~/.codex/auth.json`, ...)
//!   still contain keys by design: the CLIs read them from there.
#![allow(clippy::unwrap_used, clippy::expect_used)] // QA-03 baseline (scripts/check-rust-unwraps.sh)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use serde_json::Value;
use sha2::Sha256;

use crate::error::AppError;

/// Prefix of a sealed value stored in the database.
pub const REF_PREFIX: &str = "ccs-secret://";
const VAULT_FILE: &str = "secrets.vault";
const VAULT_MAGIC: &[u8; 8] = b"CCSVLT1\0";
const NONCE_LEN: usize = 24;

#[derive(Clone, Copy)]
enum KeyState {
    Unknown,
    Available([u8; 32]),
    Unavailable,
}

static KEY: Mutex<KeyState> = Mutex::new(KeyState::Unknown);
static VAULT: Mutex<Option<(PathBuf, BTreeMap<String, String>)>> = Mutex::new(None);

thread_local! {
    /// Test hook: a master key for the current thread only, so vault tests do
    /// not change behaviour for unrelated tests running in parallel.
    static TEST_KEY: std::cell::Cell<Option<[u8; 32]>> = const { std::cell::Cell::new(None) };
}

/// Use `key` as the master key on this thread (tests only).
#[cfg(test)]
pub fn set_thread_test_key(key: Option<[u8; 32]>) {
    TEST_KEY.with(|k| k.set(key));
}

fn setting_enabled() -> bool {
    crate::settings::get_settings()
        .store_provider_secrets_in_keychain
        .unwrap_or(true)
}

fn master_key() -> Option<[u8; 32]> {
    if let Some(key) = TEST_KEY.with(|k| k.get()) {
        return Some(key);
    }
    let mut state = KEY.lock().ok()?;
    match *state {
        KeyState::Available(k) => return Some(k),
        KeyState::Unavailable => return None,
        KeyState::Unknown => {}
    }
    let loaded = crate::secret_store::load(crate::secret_store::PROVIDER_VAULT_KEY)
        .and_then(|hex_key| decode_key(&hex_key));
    let key = match loaded {
        Some(k) => Some(k),
        None => {
            let mut k = [0u8; 32];
            OsRng.fill_bytes(&mut k);
            if crate::secret_store::store(crate::secret_store::PROVIDER_VAULT_KEY, &encode_key(&k))
            {
                Some(k)
            } else {
                None
            }
        }
    };
    *state = match key {
        Some(k) => KeyState::Available(k),
        None => {
            log::warn!(
                "[SecretVault] 系统凭据存储不可用，供应商密钥将继续保存在数据库中（FEAT-01 降级）"
            );
            KeyState::Unavailable
        }
    };
    key
}

fn encode_key(k: &[u8; 32]) -> String {
    k.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode_key(s: &str) -> Option<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

/// Whether provider secrets are currently sealed into the vault.
pub fn is_active() -> bool {
    TEST_KEY.with(|k| k.get()).is_some() || (setting_enabled() && master_key().is_some())
}

fn vault_path() -> PathBuf {
    crate::config::get_app_config_dir().join(VAULT_FILE)
}

fn read_vault(path: &Path, key: &[u8; 32]) -> Result<BTreeMap<String, String>, AppError> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(AppError::io(path, e)),
    };
    if bytes.len() < VAULT_MAGIC.len() + NONCE_LEN || &bytes[..VAULT_MAGIC.len()] != VAULT_MAGIC {
        return Err(AppError::Message(
            "secrets.vault is not a CC Switch vault".into(),
        ));
    }
    let (nonce, ciphertext) = bytes[VAULT_MAGIC.len()..].split_at(NONCE_LEN);
    let plain = XChaCha20Poly1305::new(key.into())
        .decrypt(XNonce::from_slice(nonce), ciphertext)
        .map_err(|_| AppError::Message("secrets.vault could not be decrypted".into()))?;
    serde_json::from_slice(&plain).map_err(|e| AppError::Message(format!("secrets.vault: {e}")))
}

fn write_vault(
    path: &Path,
    key: &[u8; 32],
    map: &BTreeMap<String, String>,
) -> Result<(), AppError> {
    let plain = serde_json::to_vec(map).map_err(|e| AppError::Message(e.to_string()))?;
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = XChaCha20Poly1305::new(key.into())
        .encrypt(XNonce::from_slice(&nonce), plain.as_slice())
        .map_err(|_| AppError::Message("secrets.vault encryption failed".into()))?;
    let mut out = Vec::with_capacity(VAULT_MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(VAULT_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    crate::config::atomic_write_private(path, &out)
}

/// Run `f` against the (cached) vault map for the current config directory.
fn with_vault<T>(
    key: &[u8; 32],
    f: impl FnOnce(&mut BTreeMap<String, String>) -> (T, bool),
) -> Result<T, AppError> {
    let path = vault_path();
    let mut guard = VAULT
        .lock()
        .map_err(|_| AppError::Message("vault lock poisoned".into()))?;
    if guard.as_ref().map(|(p, _)| p != &path).unwrap_or(true) {
        *guard = Some((path.clone(), read_vault(&path, key)?));
    }
    let (_, map) = guard.as_mut().expect("vault loaded");
    let (out, dirty) = f(map);
    if dirty {
        write_vault(&path, key, map)?;
    }
    Ok(out)
}

fn reference_for(key: &[u8; 32], secret: &str) -> String {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("hmac accepts any key length");
    mac.update(secret.as_bytes());
    let digest = mac.finalize().into_bytes();
    let id: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("{REF_PREFIX}{id}")
}

/// Whether a JSON key names a credential.
pub fn is_secret_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase().replace('-', "_");
    k.contains("api_key")
        || k.contains("apikey")
        || k.contains("secret")
        || k.contains("password")
        || k.contains("auth_token")
        || k.contains("access_token")
        || k.contains("refresh_token")
        || k.contains("bearer")
        || k == "token"
        || k.ends_with("_token")
        || k == "id_token"
}

fn should_seal(key: &str, value: &str) -> bool {
    let v = value.trim();
    !v.is_empty()
        && is_secret_key(key)
        && !v.starts_with(REF_PREFIX)
        && !v.starts_with('$')
        && !crate::proxy::access_token::is_proxy_token(v)
}

fn walk(value: &mut Value, key: Option<&str>, visit: &mut dyn FnMut(&str, &mut String)) {
    match value {
        Value::Object(map) => {
            for (k, child) in map.iter_mut() {
                walk(child, Some(k), visit);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk(item, key, visit);
            }
        }
        Value::String(s) => {
            if let Some(k) = key {
                visit(k, s);
                if is_toml_document_key(k) {
                    walk_toml(s, visit);
                }
            }
        }
        _ => {}
    }
}

/// JSON keys whose string value is a TOML document that can carry inline
/// credentials (Codex `config`, e.g. `experimental_bearer_token`, and Grok
/// Build `config` with `api_key = "…"`).
fn is_toml_document_key(key: &str) -> bool {
    key == "config"
}

/// Visit every string value of the TOML document in `text`, keyed by its TOML
/// key. When the visitor changes a value, the document is re-rendered with
/// `toml_edit`, so everything except the changed values is preserved byte for
/// byte. Text that is not TOML is left alone.
fn walk_toml(text: &mut String, visit: &mut dyn FnMut(&str, &mut String)) {
    if !text.contains('=') {
        return;
    }
    let Ok(mut doc) = text.parse::<toml_edit::DocumentMut>() else {
        return;
    };
    let mut changed = false;
    walk_toml_table(doc.as_table_mut(), visit, &mut changed);
    if changed {
        *text = doc.to_string();
    }
}

fn walk_toml_table(
    table: &mut toml_edit::Table,
    visit: &mut dyn FnMut(&str, &mut String),
    changed: &mut bool,
) {
    for (k, item) in table.iter_mut() {
        let k = k.get().to_string();
        walk_toml_item(item, &k, visit, changed);
    }
}

fn walk_toml_item(
    item: &mut toml_edit::Item,
    key: &str,
    visit: &mut dyn FnMut(&str, &mut String),
    changed: &mut bool,
) {
    match item {
        toml_edit::Item::Value(v) => walk_toml_value(v, key, visit, changed),
        toml_edit::Item::Table(t) => walk_toml_table(t, visit, changed),
        toml_edit::Item::ArrayOfTables(a) => {
            for t in a.iter_mut() {
                walk_toml_table(t, visit, changed);
            }
        }
        toml_edit::Item::None => {}
    }
}

fn walk_toml_value(
    value: &mut toml_edit::Value,
    key: &str,
    visit: &mut dyn FnMut(&str, &mut String),
    changed: &mut bool,
) {
    match value {
        toml_edit::Value::String(f) => {
            let original = f.value().clone();
            let mut s = original.clone();
            visit(key, &mut s);
            if s != original {
                let decor = f.decor().clone();
                let mut replaced = toml_edit::Formatted::new(s);
                *replaced.decor_mut() = decor;
                *f = replaced;
                *changed = true;
            }
        }
        toml_edit::Value::InlineTable(t) => {
            for (k, v) in t.iter_mut() {
                let k = k.get().to_string();
                walk_toml_value(v, &k, visit, changed);
            }
        }
        toml_edit::Value::Array(a) => {
            for v in a.iter_mut() {
                walk_toml_value(v, key, visit, changed);
            }
        }
        _ => {}
    }
}

/// Replace credential values in `value` with vault references. No-op when the
/// vault is not active.
pub fn seal(value: &Value) -> Value {
    let mut out = value.clone();
    if !is_active() {
        return out;
    }
    let Some(key) = master_key() else {
        return out;
    };
    let mut pending: Vec<(String, String)> = Vec::new();
    walk(&mut out, None, &mut |k, s| {
        if should_seal(k, s) {
            let r = reference_for(&key, s);
            pending.push((r.clone(), std::mem::replace(s, r)));
        }
    });
    if pending.is_empty() {
        return out;
    }
    let stored = with_vault(&key, |map| {
        let mut dirty = false;
        for (r, secret) in pending {
            if map.get(&r) != Some(&secret) {
                map.insert(r, secret);
                dirty = true;
            }
        }
        ((), dirty)
    });
    match stored {
        Ok(()) => out,
        Err(e) => {
            // Never lose a secret: fall back to the inline value.
            log::warn!("[SecretVault] 写入密钥库失败，保留明文: {e}");
            value.clone()
        }
    }
}

/// Resolve vault references in `value`. Unresolvable references (vault from
/// another machine, key lost) become empty strings, with a warning.
pub fn open(value: &Value) -> Value {
    let mut out = value.clone();
    let mut has_refs = false;
    walk(&mut out, None, &mut |_, s| {
        if s.starts_with(REF_PREFIX) {
            has_refs = true;
        }
    });
    if !has_refs {
        return out;
    }
    let Some(key) = master_key() else {
        log::warn!("[SecretVault] 无法解析密钥引用：系统凭据存储不可用");
        return out;
    };
    let resolved = with_vault(&key, |map| {
        let mut missing = 0usize;
        walk(&mut out, None, &mut |_, s| {
            if s.starts_with(REF_PREFIX) {
                match map.get(s.as_str()) {
                    Some(secret) => *s = secret.clone(),
                    None => {
                        missing += 1;
                        s.clear();
                    }
                }
            }
        });
        (missing, false)
    });
    match resolved {
        Ok(0) => {}
        Ok(n) => log::warn!("[SecretVault] {n} 个密钥引用在本机密钥库中不存在"),
        Err(e) => log::warn!("[SecretVault] 读取密钥库失败: {e}"),
    }
    out
}

/// [`seal`] for a JSON document stored as text; non-JSON text is unchanged.
pub fn seal_json_str(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(v) if is_active() => serde_json::to_string(&seal(&v)).unwrap_or_else(|_| text.into()),
        _ => text.to_string(),
    }
}

/// [`open`] for a JSON document stored as text; non-JSON text is unchanged.
pub fn open_json_str(text: &str) -> String {
    if !text.contains(REF_PREFIX) {
        return text.to_string();
    }
    match serde_json::from_str::<Value>(text) {
        Ok(v) => serde_json::to_string(&open(&v)).unwrap_or_else(|_| text.into()),
        Err(_) => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    #[serial_test::serial]
    fn seal_and_open_round_trip_with_deterministic_refs() {
        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var("CC_SWITCH_TEST_HOME").ok();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        set_thread_test_key(Some([7u8; 32]));

        let settings = json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-ant-secret-1",
                "ANTHROPIC_BASE_URL": "https://api.example.com",
                "ANTHROPIC_MODEL": "claude",
            },
            "auth": {"OPENAI_API_KEY": "sk-openai-2", "tokens": {"refresh_token": "rt-3"}},
            "proxy": {"apiKey": "PROXY_MANAGED-abc"},
            "envRef": {"api_key": "${MY_KEY}"},
            "max_tokens": 100,
        });
        let sealed = seal(&settings);
        let text = sealed.to_string();
        assert!(!text.contains("sk-ant-secret-1") && !text.contains("sk-openai-2"));
        assert!(!text.contains("rt-3"));
        assert!(
            text.contains("https://api.example.com"),
            "non-secrets untouched"
        );
        assert!(
            text.contains("PROXY_MANAGED-abc"),
            "proxy tokens are not secrets"
        );
        assert!(text.contains("${MY_KEY}"), "env interpolation untouched");
        assert_eq!(seal(&settings), sealed, "refs are deterministic");
        assert_eq!(open(&sealed), settings);

        // The vault file holds ciphertext only.
        let raw = std::fs::read(home.path().join(".cc-switch").join(VAULT_FILE)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("sk-ant-secret-1"));

        // A different key cannot resolve the references.
        set_thread_test_key(Some([9u8; 32]));
        *VAULT.lock().unwrap() = None;
        let other = open(&sealed);
        assert_ne!(other, settings);

        set_thread_test_key(None);
        *VAULT.lock().unwrap() = None;
        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    #[serial_test::serial]
    fn seals_credentials_inside_toml_strings_preserving_the_text() {
        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var("CC_SWITCH_TEST_HOME").ok();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        set_thread_test_key(Some([5u8; 32]));
        *VAULT.lock().unwrap() = None;

        let codex = "model_provider = \"relay\"\n# comment stays\n[model_providers.relay]\nbase_url   = \"https://relay.example/v1\"\nexperimental_bearer_token = \"tok-bearer-1\"   # trailing\nenv_key = \"OPENAI_API_KEY\"\n";
        let grok = "[model.\"g\"]\nmodel = \"g\"\napi_key = 'tok-grok-2'\nproxy = { api_key = \"PROXY_MANAGED\" }\n";
        let settings = json!({
            "auth": {"OPENAI_API_KEY": "tok-json-3"},
            "config": codex,
            "grok": {"config": grok},
            "notes": "api_key = \"not-a-toml-document-key\"",
        });
        let sealed = seal(&settings);
        let text = sealed.to_string();
        assert!(!text.contains("tok-bearer-1"), "{text}");
        assert!(!text.contains("tok-grok-2"), "{text}");
        assert!(!text.contains("tok-json-3"), "{text}");
        assert!(text.contains("PROXY_MANAGED"), "proxy placeholders stay");
        assert!(
            text.contains("not-a-toml-document-key"),
            "only TOML document keys are parsed"
        );
        let sealed_codex = sealed["config"].as_str().unwrap();
        assert!(sealed_codex.contains("# comment stays"));
        assert!(sealed_codex.contains("base_url   = \"https://relay.example/v1\""));
        assert!(sealed_codex.contains("   # trailing"));
        assert!(sealed_codex.contains("experimental_bearer_token = \"ccs-secret://"));

        // Opening restores the credentials; the rest is byte-for-byte.
        let opened = open(&sealed);
        assert_eq!(opened["config"].as_str().unwrap(), codex);
        assert_eq!(opened["auth"], settings["auth"]);
        let opened_grok = opened["grok"]["config"].as_str().unwrap();
        assert!(opened_grok.contains("tok-grok-2"));
        assert!(opened_grok.contains("proxy = { api_key = \"PROXY_MANAGED\" }"));
        // Text form helpers handle the nested TOML too.
        let raw = serde_json::to_string(&settings).unwrap();
        let sealed_raw = seal_json_str(&raw);
        assert!(!sealed_raw.contains("tok-bearer-1"));
        assert_eq!(
            serde_json::from_str::<Value>(&open_json_str(&sealed_raw)).unwrap()["config"],
            settings["config"]
        );

        set_thread_test_key(None);
        *VAULT.lock().unwrap() = None;
        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    fn inactive_vault_keeps_values_inline() {
        // No test key on this thread and the keychain is disabled in tests.
        let settings = json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-inline"}});
        assert_eq!(seal(&settings), settings);
        assert_eq!(open(&settings), settings);
    }

    #[test]
    fn secret_key_detection() {
        for k in [
            "ANTHROPIC_AUTH_TOKEN",
            "OPENAI_API_KEY",
            "apiKey",
            "api-key",
            "GEMINI_API_KEY",
            "refresh_token",
            "client_secret",
            "password",
            "token",
        ] {
            assert!(is_secret_key(k), "{k}");
        }
        for k in [
            "ANTHROPIC_BASE_URL",
            "max_tokens",
            "model",
            "auth_mode",
            "tokenizer",
        ] {
            assert!(!is_secret_key(k), "{k}");
        }
    }
}
