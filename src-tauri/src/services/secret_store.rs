//! Provider API keys in the OS keychain (FEAT-12).
//!
//! When the device-local `secrets_in_keychain` flag is on, secret-looking
//! string fields of `providers.settings_config` (the same field names that
//! [`crate::services::sync_secrets::is_secret_key`] strips from unencrypted
//! sync uploads) are written to a [`SecretStore`] and replaced in SQLite by a
//! reference:
//!
//! ```text
//! secret://provider/<app_type>/<provider id>/<json path>
//! ```
//!
//! Each segment is percent-encoded and the JSON path is the list of object
//! keys / array indexes leading to the field (`env/ANTHROPIC_AUTH_TOKEN`). The
//! whole reference is the keychain account name, under service `cc-switch`.
//!
//! References are resolved at the DAO boundary ([`SecretVault::resolve_value`])
//! with an in-memory cache, so services, the proxy, live-config writers and the
//! frontend keep seeing real values. A reference that cannot be resolved is
//! left in place (and logged once) instead of being replaced by an empty key.

use crate::services::sync_secrets::{is_secret_key, MARKER};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Prefix of every reference stored in place of a provider secret.
pub(crate) const REF_PREFIX: &str = "secret://provider/";

/// Device-local DB setting that turns externalisation on (never synced).
pub(crate) const SECRETS_IN_KEYCHAIN_KEY: &str = "secrets_in_keychain";

/// Keychain service name.
const KEYRING_SERVICE: &str = "cc-switch";

/// Longer values stay in the database: Windows Credential Manager caps a
/// credential blob at 2560 bytes, and API keys are far shorter than this.
const MAX_SECRET_LEN: usize = 1024;

/// Backend that stores one secret string per account name.
pub trait SecretStore: Send + Sync {
    /// Check that the store can persist and read back a value right now.
    fn probe(&self) -> Result<(), String>;
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    /// `Ok(None)` when the account has no entry.
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    /// Deleting a missing entry is not an error.
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// The OS keychain through the `keyring` crate: macOS Keychain, Windows
/// Credential Manager, or the freedesktop Secret Service (zbus, pure Rust).
pub struct KeyringStore;

impl KeyringStore {
    fn entry(account: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(KEYRING_SERVICE, account).map_err(|e| e.to_string())
    }
}

impl SecretStore for KeyringStore {
    fn probe(&self) -> Result<(), String> {
        // On any other target keyring falls back to a non-persistent mock store,
        // which would silently lose every key on restart.
        if !cfg!(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux"
        )) {
            return Err("no supported OS keychain on this platform".to_string());
        }
        let account = format!("probe/{}", uuid::Uuid::new_v4());
        let token = uuid::Uuid::new_v4().to_string();
        self.set(&account, &token)?;
        let back = self.get(&account);
        let _ = self.delete(&account);
        match back {
            Ok(Some(v)) if v == token => Ok(()),
            Ok(_) => Err("keychain did not return the value just written".to_string()),
            Err(e) => Err(e),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        Self::entry(account)?
            .set_password(secret)
            .map_err(|e| e.to_string())
    }

    fn get(&self, account: &str) -> Result<Option<String>, String> {
        match Self::entry(account)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// In-memory store for tests and in-memory databases, with failure injection.
#[derive(Default)]
pub struct MemoryStore {
    map: Mutex<HashMap<String, String>>,
    /// Every operation fails (keychain unavailable / locked).
    pub(crate) fail: std::sync::atomic::AtomicBool,
    /// Writes succeed but reads return a different value (read-back mismatch).
    pub(crate) corrupt_reads: std::sync::atomic::AtomicBool,
}

impl MemoryStore {
    fn check(&self) -> Result<(), String> {
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            Err("secret store unavailable".to_string())
        } else {
            Ok(())
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.lock().map(|m| m.len()).unwrap_or(0)
    }
}

impl SecretStore for MemoryStore {
    fn probe(&self) -> Result<(), String> {
        self.check()
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.check()?;
        self.map
            .lock()
            .map_err(|e| e.to_string())?
            .insert(account.to_string(), secret.to_string());
        Ok(())
    }

    fn get(&self, account: &str) -> Result<Option<String>, String> {
        self.check()?;
        let v = self
            .map
            .lock()
            .map_err(|e| e.to_string())?
            .get(account)
            .cloned();
        if self.corrupt_reads.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(v.map(|s| format!("{s}-corrupted")));
        }
        Ok(v)
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        self.check()?;
        self.map.lock().map_err(|e| e.to_string())?.remove(account);
        Ok(())
    }
}

/// Percent-encode one reference segment (RFC 3986 unreserved characters kept).
fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Build the reference for the secret at `path` of provider `app_type`/`id`.
pub(crate) fn make_reference(app_type: &str, id: &str, path: &[String]) -> String {
    let path: Vec<String> = path.iter().map(|p| encode_segment(p)).collect();
    format!(
        "{REF_PREFIX}{}/{}/{}",
        encode_segment(app_type),
        encode_segment(id),
        path.join("/")
    )
}

pub(crate) fn is_reference(s: &str) -> bool {
    s.starts_with(REF_PREFIX)
}

/// Visit every string that sits directly under a secret-looking key, with its path.
fn walk_secret_fields(
    value: &mut Value,
    path: &mut Vec<String>,
    f: &mut dyn FnMut(&[String], &mut String),
) {
    match value {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                path.push(k.clone());
                match v {
                    Value::String(s) if is_secret_key(k) => f(path, s),
                    _ => walk_secret_fields(v, path, f),
                }
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                path.push(i.to_string());
                walk_secret_fields(v, path, f);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Visit every reference string anywhere in `value`.
fn walk_references(value: &mut Value, f: &mut dyn FnMut(&mut String)) {
    match value {
        Value::String(s) if is_reference(s) => f(s),
        Value::Object(map) => map.values_mut().for_each(|v| walk_references(v, f)),
        Value::Array(items) => items.iter_mut().for_each(|v| walk_references(v, f)),
        _ => {}
    }
}

/// Whether a plaintext value should move to the keychain.
fn should_externalize(s: &str) -> bool {
    !s.is_empty() && !is_reference(s) && s != MARKER && s.len() <= MAX_SECRET_LEN
}

/// Count of (references, plaintext secrets that would be externalised).
pub(crate) fn count_secrets(value: &Value) -> (usize, usize) {
    let mut v = value.clone();
    let mut refs = 0;
    walk_references(&mut v, &mut |_| refs += 1);
    let mut plain = 0;
    walk_secret_fields(&mut v, &mut Vec::new(), &mut |_, s| {
        if should_externalize(s) {
            plain += 1;
        }
    });
    (refs, plain)
}

/// A [`SecretStore`] plus the in-memory cache of resolved references.
pub struct SecretVault {
    store: Arc<dyn SecretStore>,
    cache: Mutex<HashMap<String, String>>,
    /// References already reported as unresolvable (log once, not per request).
    warned: Mutex<HashSet<String>>,
}

impl SecretVault {
    pub fn new(store: Arc<dyn SecretStore>) -> Self {
        Self {
            store,
            cache: Mutex::new(HashMap::new()),
            warned: Mutex::new(HashSet::new()),
        }
    }

    /// The OS keychain.
    pub fn keyring() -> Self {
        Self::new(Arc::new(KeyringStore))
    }

    pub fn probe(&self) -> Result<(), String> {
        self.store.probe()
    }

    fn cache_put(&self, reference: &str, value: &str) {
        if let Ok(mut c) = self.cache.lock() {
            c.insert(reference.to_string(), value.to_string());
        }
    }

    /// Cached value, else the store's (then cached).
    fn lookup(&self, reference: &str) -> Result<Option<String>, String> {
        if let Some(v) = self
            .cache
            .lock()
            .ok()
            .and_then(|c| c.get(reference).cloned())
        {
            return Ok(Some(v));
        }
        let v = self.store.get(reference)?;
        if let Some(v) = &v {
            self.cache_put(reference, v);
        }
        Ok(v)
    }

    /// Replace every resolvable reference in `value` with its secret. Returns the
    /// number of references that could not be resolved (left unchanged).
    pub fn resolve_value(&self, value: &mut Value) -> usize {
        let mut unresolved = 0;
        walk_references(value, &mut |s| match self.lookup(s) {
            Ok(Some(secret)) => *s = secret,
            other => {
                unresolved += 1;
                let first = self
                    .warned
                    .lock()
                    .map(|mut w| w.insert(s.clone()))
                    .unwrap_or(false);
                if first {
                    let why = match other {
                        Err(e) => e,
                        _ => "no keychain entry".to_string(),
                    };
                    log::warn!("无法从系统钥匙串解析供应商密钥引用 {s}: {why}");
                }
            }
        });
        unresolved
    }

    /// Write every plaintext secret of one provider to the store and verify each
    /// by reading it back. Returns the settings with references in their place,
    /// `Ok(None)` when there was nothing to move, or the first error (the caller
    /// then keeps the plaintext settings).
    pub fn externalize(
        &self,
        app_type: &str,
        provider_id: &str,
        value: &Value,
    ) -> Result<Option<(Value, usize)>, String> {
        let mut out = value.clone();
        let mut written: Vec<(String, String)> = Vec::new();
        let mut error: Option<String> = None;
        walk_secret_fields(&mut out, &mut Vec::new(), &mut |path, s| {
            if error.is_some() || !should_externalize(s) {
                return;
            }
            let reference = make_reference(app_type, provider_id, path);
            let result =
                self.store
                    .set(&reference, s)
                    .and_then(|()| match self.store.get(&reference)? {
                        Some(back) if back == *s => Ok(()),
                        _ => Err("keychain read-back did not match".to_string()),
                    });
            match result {
                Ok(()) => {
                    written.push((reference.clone(), std::mem::replace(s, reference)));
                }
                Err(e) => error = Some(format!("{}: {e}", path.join("."))),
            }
        });
        if let Some(e) = error {
            return Err(e);
        }
        if written.is_empty() {
            return Ok(None);
        }
        for (reference, secret) in &written {
            self.cache_put(reference, secret);
        }
        Ok(Some((out, written.len())))
    }

    /// Replace every reference with its secret for moving back into the DB.
    /// Fails (changing nothing) if any reference cannot be resolved. Returns the
    /// plaintext settings and the references to [`Self::forget`] afterwards.
    pub fn internalize(&self, value: &Value) -> Result<Option<(Value, Vec<String>)>, String> {
        let mut out = value.clone();
        let mut refs = Vec::new();
        let mut error: Option<String> = None;
        walk_references(&mut out, &mut |s| {
            if error.is_some() {
                return;
            }
            match self.lookup(s) {
                Ok(Some(secret)) => refs.push(std::mem::replace(s, secret)),
                Ok(None) => error = Some(format!("{s}: no keychain entry")),
                Err(e) => error = Some(format!("{s}: {e}")),
            }
        });
        if let Some(e) = error {
            return Err(e);
        }
        if refs.is_empty() {
            return Ok(None);
        }
        Ok(Some((out, refs)))
    }

    /// Drop the cache, as after a restart.
    #[cfg(test)]
    pub(crate) fn clear_cache(&self) {
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
    }

    /// Delete entries that the database no longer references (best effort).
    pub fn forget(&self, refs: &[String]) {
        for r in refs {
            if let Err(e) = self.store.delete(r) {
                log::warn!("删除钥匙串条目失败 {r}: {e}");
            }
            if let Ok(mut c) = self.cache.lock() {
                c.remove(r);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::Ordering;

    fn vault() -> (Arc<MemoryStore>, SecretVault) {
        let store = Arc::new(MemoryStore::default());
        (store.clone(), SecretVault::new(store))
    }

    #[test]
    fn reference_encodes_segments() {
        let r = make_reference(
            "claude",
            "a/b c",
            &["env".to_string(), "ANTHROPIC_AUTH_TOKEN".to_string()],
        );
        assert_eq!(
            r,
            "secret://provider/claude/a%2Fb%20c/env/ANTHROPIC_AUTH_TOKEN"
        );
    }

    #[test]
    fn externalize_then_resolve_round_trips() {
        let (store, vault) = vault();
        let original = json!({
            "env": {"ANTHROPIC_AUTH_TOKEN": "sk-one", "ANTHROPIC_BASE_URL": "https://x"},
            "headers": [{"Authorization": "Bearer sk-two"}],
            "max_tokens": "100",
            "apiKey": ""
        });
        let (stored, n) = vault
            .externalize("claude", "p1", &original)
            .unwrap()
            .unwrap();
        assert_eq!(n, 2);
        assert_eq!(store.len(), 2);
        let text = stored.to_string();
        assert!(!text.contains("sk-"), "{text}");
        assert_eq!(stored["env"]["ANTHROPIC_BASE_URL"], "https://x");
        assert_eq!(stored["apiKey"], "");
        assert_eq!(count_secrets(&stored), (2, 0));

        let mut resolved = stored.clone();
        assert_eq!(vault.resolve_value(&mut resolved), 0);
        assert_eq!(resolved, original);

        // Already-externalised settings have nothing left to move.
        assert!(vault
            .externalize("claude", "p1", &stored)
            .unwrap()
            .is_none());

        let (back, refs) = vault.internalize(&stored).unwrap().unwrap();
        assert_eq!(back, original);
        vault.forget(&refs);
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn failures_are_reported_not_applied() {
        let (store, vault) = vault();
        let original = json!({"env": {"OPENAI_API_KEY": "sk-x"}});
        store.fail.store(true, Ordering::SeqCst);
        assert!(vault.externalize("codex", "p", &original).is_err());
        store.fail.store(false, Ordering::SeqCst);
        store.corrupt_reads.store(true, Ordering::SeqCst);
        assert!(vault.externalize("codex", "p", &original).is_err());
    }

    #[test]
    fn unresolvable_reference_is_left_in_place() {
        let (_store, vault) = vault();
        let mut v = json!({"apiKey": "secret://provider/claude/x/apiKey"});
        assert_eq!(vault.resolve_value(&mut v), 1);
        assert_eq!(v["apiKey"], "secret://provider/claude/x/apiKey");
        assert!(vault.internalize(&v).is_err());
    }
}
