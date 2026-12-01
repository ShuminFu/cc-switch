//! API keys and tokens in the OS keychain (FEAT-12).
//!
//! When the device-local `secrets_in_keychain` flag is on, secret-looking
//! string fields (the same field names that
//! [`crate::services::sync_secrets::is_secret_key`] strips from unencrypted
//! sync uploads) are written to a [`SecretStore`] and replaced in SQLite by a
//! reference. Four kinds of rows are covered:
//!
//! ```text
//! secret://provider/<app_type>/<provider id>/<json path>   providers.settings_config
//! secret://mcp/<server id>/<json path>                     mcp_servers.server_config
//! secret://universal/<json path>                           settings['universal_providers']
//! secret://live-backup/<app_type>/<json path>              proxy_live_backup.original_config
//! secret://skill-auth/<json path>                          settings['skill_github_auth'] (SKILL-F2)
//! secret://backup/<scope>/<one of the above, without prefix> old backups scrubbed later
//! ```
//!
//! Each segment is percent-encoded and the JSON path is the list of object
//! keys / array indexes leading to the field (`env/ANTHROPIC_AUTH_TOKEN`; for
//! universal providers it starts with the provider id). The whole reference is
//! the keychain account name, under service `cc-switch`.
//!
//! References are resolved at the DAO boundary ([`SecretVault::resolve_value`])
//! with an in-memory cache, so services, the proxy, live-config writers and the
//! frontend keep seeing real values. A reference that cannot be resolved is
//! left in place (and logged once) instead of being replaced by an empty key.
//!
//! "Keychain" above means the app's store, [`SecretVault::system`]: the OS
//! keychain, with an encrypted file in the app config directory when no
//! keychain is usable and for values over 1 KiB
//! ([`crate::services::secret_backends`]).

use crate::services::secret_backends::{BackendInfo, FallbackStore, FileStore, SecretBackend};
use crate::services::sync_secrets::{is_secret_key, MARKER};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Prefix of every reference stored in place of a secret.
pub(crate) const REF_PREFIX: &str = "secret://";

/// Reference kinds (first segment after [`REF_PREFIX`]).
pub(crate) const KIND_PROVIDER: &str = "provider";
pub(crate) const KIND_MCP: &str = "mcp";
pub(crate) const KIND_UNIVERSAL: &str = "universal";
pub(crate) const KIND_LIVE_BACKUP: &str = "live-backup";
/// GitHub token for private skill repositories (SKILL-F2).
pub(crate) const KIND_SKILL_AUTH: &str = "skill-auth";
/// Entries written for old backups whose plaintext was scrubbed (FEAT-12):
/// `secret://backup/<scope>/<kind>/…`, never shared with live rows.
pub(crate) const KIND_BACKUP: &str = "backup";
const REF_KINDS: &[&str] = &[
    KIND_PROVIDER,
    KIND_MCP,
    KIND_UNIVERSAL,
    KIND_LIVE_BACKUP,
    KIND_SKILL_AUTH,
    KIND_BACKUP,
];

/// Collision suffixes tried for one backup scope before giving up.
const MAX_ARCHIVE_SCOPES: usize = 99;

/// Device-local DB setting that turns externalisation on (never synced).
pub(crate) const SECRETS_IN_KEYCHAIN_KEY: &str = "secrets_in_keychain";

/// Keychain service name.
const KEYRING_SERVICE: &str = "cc-switch";

/// Longer values stay in the database. Values over
/// [`crate::services::secret_backends::KEYCHAIN_MAX_LEN`] (1 KiB) are kept in
/// the encrypted file rather than the OS keychain; this cap only keeps that
/// file small (API keys, tokens, PEM keys and service-account JSON fit).
const MAX_SECRET_LEN: usize = 64 * 1024;

/// Backend that stores one secret string per account name.
pub trait SecretStore: Send + Sync {
    /// Check that the store can persist and read back a value right now.
    fn probe(&self) -> Result<(), String>;
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    /// `Ok(None)` when the account has no entry.
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    /// Deleting a missing entry is not an error.
    fn delete(&self, account: &str) -> Result<(), String>;
    /// Which backend holds new values. `select` lets a store that has not
    /// chosen yet choose now (which may probe the OS keychain).
    fn backend_info(&self, _select: bool) -> BackendInfo {
        BackendInfo {
            active: Some(SecretBackend::Keychain),
            ..BackendInfo::default()
        }
    }
}

/// Whether keyring has a persistent store on `target_os` (on any other target
/// it silently uses a mock store that forgets everything on restart).
fn os_has_keychain(target_os: &str) -> bool {
    matches!(target_os, "macos" | "windows" | "linux")
}

/// keyring's "no such item" (macOS `errSecItemNotFound`, Windows
/// `ERROR_NOT_FOUND`, Secret Service: no matching item) is `Ok(None)`; a
/// locked or denied store (`NoStorageAccess`, e.g. macOS
/// `errSecInteractionNotAllowed` over SSH, or a refused access prompt) and
/// every other error stay errors, so the caller never mistakes them for
/// "no entry".
fn map_get(result: keyring::Result<String>) -> Result<Option<String>, String> {
    match result {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Deleting a missing item succeeds; see [`map_get`].
fn map_delete(result: keyring::Result<()>) -> Result<(), String> {
    match result {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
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
        if !os_has_keychain(std::env::consts::OS) {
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
        map_get(Self::entry(account)?.get_password())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        map_delete(Self::entry(account)?.delete_credential())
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

/// The reference prefix of one owner (row), e.g. `secret://provider/claude/p1`.
pub(crate) fn ref_base(kind: &str, scope: &[&str]) -> String {
    let mut out = format!("{REF_PREFIX}{kind}");
    for s in scope {
        out.push('/');
        out.push_str(&encode_segment(s));
    }
    out
}

/// Reference base of a provider row.
pub(crate) fn provider_ref_base(app_type: &str, id: &str) -> String {
    ref_base(KIND_PROVIDER, &[app_type, id])
}

/// Build the reference for the secret at `path` below `base`.
pub(crate) fn make_reference(base: &str, path: &[String]) -> String {
    let mut out = base.to_string();
    for p in path {
        out.push('/');
        out.push_str(&encode_segment(p));
    }
    out
}

/// A string written by [`make_reference`] (known kind after the prefix).
pub(crate) fn is_reference(s: &str) -> bool {
    s.strip_prefix(REF_PREFIX)
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(kind, _)| REF_KINDS.contains(&kind))
}

/// Every reference anywhere in `value`.
pub(crate) fn collect_references(value: &Value) -> Vec<String> {
    let mut v = value.clone();
    let mut out = Vec::new();
    walk_references(&mut v, &mut |s| {
        out.push(s.to_string());
        None
    });
    out
}

/// References in the stored JSON text `old` that `new` no longer contains
/// (keychain entries to delete after the row was rewritten or removed).
pub(crate) fn dropped_references(old: &str, new: Option<&str>) -> Vec<String> {
    let parse = |s: &str| serde_json::from_str::<Value>(s).ok();
    let Some(old) = parse(old) else {
        return Vec::new();
    };
    let keep: HashSet<String> = new
        .and_then(parse)
        .map(|v| collect_references(&v).into_iter().collect())
        .unwrap_or_default();
    collect_references(&old)
        .into_iter()
        .filter(|r| !keep.contains(r))
        .collect()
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

/// Visit every string that does not sit under a secret-looking key, with its
/// path (candidates for config-file text with embedded secrets).
fn walk_text_fields(
    value: &mut Value,
    path: &mut Vec<String>,
    f: &mut dyn FnMut(&[String], &mut String),
) {
    match value {
        Value::String(s) => f(path, s),
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if matches!(v, Value::String(_)) && is_secret_key(k) {
                    continue;
                }
                path.push(k.clone());
                walk_text_fields(v, path, f);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                path.push(i.to_string());
                walk_text_fields(v, path, f);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Separates an embedded-token index from the field reference. Never produced
/// by [`encode_segment`], so a token's end is unambiguous inside any text.
const TOKEN_MARK: char = '@';
const TOKEN_DIGITS: usize = 4;
const MAX_TOKENS_PER_TEXT: usize = 10_000;

fn is_ref_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '%' | '/' | ':')
}

/// A whole-string reference to a structured field (as made by [`make_reference`]).
fn is_whole_reference(s: &str) -> bool {
    is_reference(s) && s.chars().all(is_ref_char)
}

/// Byte ranges of the embedded tokens (`<field reference>/@NNNN`) in `s`.
fn embedded_tokens(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(off) = s[from..].find(REF_PREFIX) {
        let start = from + off;
        let rest = &s[start..];
        let mut end = None;
        for (i, c) in rest.char_indices().skip(REF_PREFIX.len()) {
            if c == TOKEN_MARK {
                let digits = rest.get(i + 1..i + 1 + TOKEN_DIGITS);
                if digits.is_some_and(|d| d.bytes().all(|b| b.is_ascii_digit())) {
                    end = Some(start + i + 1 + TOKEN_DIGITS);
                }
                break;
            }
            if !is_ref_char(c) {
                break;
            }
        }
        match end {
            Some(e) if is_reference(&s[start..e]) => {
                out.push((start, e));
                from = e;
            }
            // REF_PREFIX starts with an ASCII byte, so `start + 1` is a char boundary.
            _ => from = start + 1,
        }
    }
    out
}

/// Replace each reference in `s` (the whole string, or tokens embedded in a
/// config-file text) by `f`'s result; `None` keeps the reference.
fn map_references(s: &mut String, f: &mut dyn FnMut(&str) -> Option<String>) {
    if !s.contains(REF_PREFIX) {
        return;
    }
    if is_whole_reference(s) {
        if let Some(v) = f(s) {
            *s = v;
        }
        return;
    }
    let tokens = embedded_tokens(s);
    if tokens.is_empty() {
        return;
    }
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (a, b) in tokens {
        out.push_str(&s[last..a]);
        let token = &s[a..b];
        match f(token) {
            Some(v) => out.push_str(&v),
            None => out.push_str(token),
        }
        last = b;
    }
    out.push_str(&s[last..]);
    *s = out;
}

/// Visit every reference anywhere in `value` (see [`map_references`]).
fn walk_references(value: &mut Value, f: &mut dyn FnMut(&str) -> Option<String>) {
    match value {
        Value::String(s) => map_references(s, f),
        Value::Object(map) => map.values_mut().for_each(|v| walk_references(v, f)),
        Value::Array(items) => items.iter_mut().for_each(|v| walk_references(v, f)),
        _ => {}
    }
}

/// Whether a plaintext value should move to the keychain.
fn should_externalize(s: &str) -> bool {
    !s.is_empty()
        && !is_reference(s)
        && s != MARKER
        && s.len() <= MAX_SECRET_LEN
        && !crate::services::mcp_shared_secrets::contains_reference(s)
}

/// Parse a config-file text kept as a string (Codex / Grok `config.toml`, the
/// raw OpenCode / OpenClaw / Hermes files in live backups): JSON / JSON5, TOML
/// or YAML. Only multi-line texts that parse to an object or array count.
fn parse_config_text(text: &str) -> Option<Value> {
    if !text.contains('\n') {
        return None;
    }
    let value = json5::from_str::<Value>(text)
        .ok()
        .or_else(|| {
            toml::from_str::<toml::Value>(text)
                .ok()
                .and_then(|t| serde_json::to_value(t).ok())
        })
        .or_else(|| serde_yaml::from_str::<Value>(text).ok())?;
    matches!(value, Value::Object(_) | Value::Array(_)).then_some(value)
}

/// Secret values (under secret-looking keys) of a config-file text that occur
/// in it verbatim and can move to the keychain. Texts that already contain a
/// reference are left alone, so substitution stays reversible.
fn embedded_secret_values(text: &str) -> Vec<String> {
    if text.contains(REF_PREFIX) {
        return Vec::new();
    }
    let Some(mut parsed) = parse_config_text(text) else {
        return Vec::new();
    };
    let mut found: Vec<String> = Vec::new();
    walk_secret_fields(&mut parsed, &mut Vec::new(), &mut |_, s| {
        if should_externalize(s) && text.contains(s.as_str()) && !found.contains(s) {
            found.push(s.clone());
        }
    });
    if found.len() > MAX_TOKENS_PER_TEXT {
        return Vec::new();
    }
    found
}

/// Replace every occurrence of each secret by its token in one left-to-right
/// pass (longest secret first at each position), so tokens are never rescanned.
fn substitute_secrets(text: &str, pairs: &[(String, String)]) -> String {
    let mut sorted: Vec<&(String, String)> = pairs.iter().collect();
    sorted.sort_by_key(|(secret, _)| std::cmp::Reverse(secret.len()));
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'outer: while i < text.len() {
        for (secret, token) in &sorted {
            if text[i..].starts_with(secret.as_str()) {
                out.push_str(token);
                i += secret.len();
                continue 'outer;
            }
        }
        let c = text[i..].chars().next().unwrap_or_default();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Embedded secrets of a config-file text with their key paths (sync stripping,
/// FEAT-12). Empty when the text isn't a parseable multi-line config.
pub(crate) fn embedded_secrets_with_paths(text: &str) -> Vec<(Vec<String>, String)> {
    let Some(mut parsed) = parse_config_text(text) else {
        return Vec::new();
    };
    let mut found: Vec<(Vec<String>, String)> = Vec::new();
    walk_secret_fields(&mut parsed, &mut Vec::new(), &mut |path, s| {
        if !s.is_empty() && s != MARKER && text.contains(s.as_str()) {
            found.push((path.to_vec(), s.clone()));
        }
    });
    found
}

/// The secret at `path` inside a config-file text, if present.
pub(crate) fn embedded_secret_at(text: &str, path: &[String]) -> Option<String> {
    embedded_secrets_with_paths(text)
        .into_iter()
        .find(|(p, _)| p == path)
        .map(|(_, v)| v)
}

/// Percent-encode a key path for use inside a marker token.
pub(crate) fn encode_path(path: &[String]) -> String {
    path.iter()
        .map(|s| encode_segment(s))
        .collect::<Vec<_>>()
        .join("/")
}

/// Inverse of [`encode_path`].
pub(crate) fn decode_path(encoded: &str) -> Vec<String> {
    encoded
        .split('/')
        .map(|seg| {
            let bytes = seg.as_bytes();
            let mut out = Vec::with_capacity(bytes.len());
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'%' && i + 2 < bytes.len() {
                    if let Ok(b) = u8::from_str_radix(&seg[i + 1..i + 3], 16) {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                }
                out.push(bytes[i]);
                i += 1;
            }
            String::from_utf8_lossy(&out).into_owned()
        })
        .collect()
}

/// [`substitute_secrets`] for other modules.
pub(crate) fn substitute_embedded(text: &str, pairs: &[(String, String)]) -> String {
    substitute_secrets(text, pairs)
}

/// Count of (references, plaintext secrets that would be externalised).
pub(crate) fn count_secrets(value: &Value) -> (usize, usize) {
    let mut v = value.clone();
    let mut refs = 0;
    walk_references(&mut v, &mut |_| {
        refs += 1;
        None
    });
    let mut plain = 0;
    walk_secret_fields(&mut v, &mut Vec::new(), &mut |_, s| {
        if should_externalize(s) {
            plain += 1;
        }
    });
    walk_text_fields(&mut v, &mut Vec::new(), &mut |_, s| {
        plain += embedded_secret_values(s).len();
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

    /// The OS keychain, falling back to an encrypted file in `config_dir`
    /// (see [`crate::services::secret_backends`]).
    pub fn system(config_dir: &std::path::Path) -> Self {
        Self::new(Arc::new(FallbackStore::new(
            Arc::new(KeyringStore),
            FileStore::new(config_dir),
        )))
    }

    /// Check that secrets can be stored right now (re-checks whether the OS
    /// keychain is usable, falling back to the encrypted file).
    pub fn probe(&self) -> Result<(), String> {
        self.store.probe()
    }

    /// Active backend and encrypted-file state (settings page, Doctor).
    pub(crate) fn backend_info(&self, select: bool) -> BackendInfo {
        self.store.backend_info(select)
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
            Ok(Some(secret)) => Some(secret),
            other => {
                unresolved += 1;
                let first = self
                    .warned
                    .lock()
                    .map(|mut w| w.insert(s.to_string()))
                    .unwrap_or(false);
                if first {
                    let why = match other {
                        Err(e) => e,
                        _ => "no keychain entry".to_string(),
                    };
                    log::warn!("无法从系统钥匙串解析密钥引用 {s}: {why}");
                }
                None
            }
        });
        unresolved
    }

    /// Write one secret and verify it reads back.
    fn store_verified(&self, reference: &str, secret: &str) -> Result<(), String> {
        self.store.set(reference, secret)?;
        match self.store.get(reference)? {
            Some(back) if back == secret => Ok(()),
            _ => Err("keychain read-back did not match".to_string()),
        }
    }

    /// Write every plaintext secret of one row to the store, under references
    /// that start with `base` ([`ref_base`]), and verify each by reading it back.
    ///
    /// Secret-looking fields are replaced by a reference as a whole. Secrets
    /// inside config-file text fields (TOML / JSON5 / YAML, e.g. a Grok
    /// `api_key` in `config.toml` or a raw OpenCode file in a live backup) are
    /// replaced in place by `<field reference>/@NNNN` tokens, which
    /// [`Self::resolve_value`] substitutes back byte for byte.
    ///
    /// Returns the value with references in their place, `Ok(None)` when there
    /// was nothing to move, or the first error (the caller then keeps the
    /// plaintext value).
    pub fn externalize(&self, base: &str, value: &Value) -> Result<Option<(Value, usize)>, String> {
        self.externalize_by(value, &mut |suffix, secret| {
            let reference = format!("{base}{suffix}");
            self.store_verified(&reference, secret)?;
            Ok(reference)
        })
    }

    /// [`Self::externalize`] for an archived copy of a row (an old binary
    /// backup or `config.json.migrated`, FEAT-12): each plaintext secret is
    /// replaced by the reference the live database would use for it
    /// (`canonical_base` + path) when the keychain already holds exactly that
    /// value there; otherwise it is written to a backup-scoped entry
    /// `secret://backup/<scope>/<rest>` + path, where `<rest>` is
    /// `canonical_base` without its prefix (or `fallback_rest`). Existing
    /// entries are never overwritten: a scope whose entry holds a different
    /// value is skipped for `<scope>~2`, `<scope>~3`, …
    ///
    /// Returns the rewritten value and the number of secrets replaced, or
    /// `Ok(None)` when there was nothing to move.
    pub fn externalize_archived(
        &self,
        canonical_base: Option<&str>,
        scope: &str,
        fallback_rest: &str,
        value: &Value,
    ) -> Result<Option<(Value, usize)>, String> {
        let rest = canonical_base
            .and_then(|b| b.strip_prefix(REF_PREFIX))
            .unwrap_or(fallback_rest)
            .to_string();
        self.externalize_by(value, &mut |suffix, secret| {
            if let Some(base) = canonical_base {
                let reference = format!("{base}{suffix}");
                if self.store.get(&reference)?.as_deref() == Some(secret) {
                    return Ok(reference);
                }
            }
            for n in 1..=MAX_ARCHIVE_SCOPES {
                let scope_n = if n == 1 {
                    scope.to_string()
                } else {
                    format!("{scope}~{n}")
                };
                let reference = format!("{}/{rest}{suffix}", ref_base(KIND_BACKUP, &[&scope_n]));
                match self.store.get(&reference)? {
                    Some(existing) if existing == secret => return Ok(reference),
                    Some(_) => continue,
                    None => {
                        self.store_verified(&reference, secret)?;
                        return Ok(reference);
                    }
                }
            }
            Err("no free backup-scoped keychain entry name".to_string())
        })
    }

    /// Shared walk of [`Self::externalize`] / [`Self::externalize_archived`]:
    /// `place(suffix, secret)` stores one secret (`suffix` is the encoded
    /// path, `/env/KEY` or `/config/@0000`) and returns the reference to use.
    fn externalize_by(
        &self,
        value: &Value,
        place: &mut dyn FnMut(&str, &str) -> Result<String, String>,
    ) -> Result<Option<(Value, usize)>, String> {
        let mut out = value.clone();
        let mut written: Vec<(String, String)> = Vec::new();
        let mut error: Option<String> = None;
        walk_secret_fields(&mut out, &mut Vec::new(), &mut |path, s| {
            if error.is_some() || !should_externalize(s) {
                return;
            }
            let suffix = make_reference("", path);
            match place(&suffix, s) {
                Ok(reference) => {
                    written.push((reference.clone(), std::mem::replace(s, reference)));
                }
                Err(e) => error = Some(format!("{}: {e}", path.join("."))),
            }
        });
        walk_text_fields(&mut out, &mut Vec::new(), &mut |path, s| {
            if error.is_some() {
                return;
            }
            let secrets = embedded_secret_values(s);
            if secrets.is_empty() {
                return;
            }
            let field = make_reference("", path);
            let mut pairs = Vec::with_capacity(secrets.len());
            for (i, secret) in secrets.into_iter().enumerate() {
                let suffix = format!("{field}/{TOKEN_MARK}{i:0width$}", width = TOKEN_DIGITS);
                match place(&suffix, &secret) {
                    Ok(token) => pairs.push((secret, token)),
                    Err(e) => {
                        error = Some(format!("{}: {e}", path.join(".")));
                        return;
                    }
                }
            }
            *s = substitute_secrets(s, &pairs);
            written.extend(pairs.into_iter().map(|(secret, token)| (token, secret)));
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
    /// plaintext value and the references to [`Self::forget`] afterwards.
    pub fn internalize(&self, value: &Value) -> Result<Option<(Value, Vec<String>)>, String> {
        let mut out = value.clone();
        let mut refs = Vec::new();
        let mut error: Option<String> = None;
        walk_references(&mut out, &mut |s| {
            if error.is_some() {
                return None;
            }
            match self.lookup(s) {
                Ok(Some(secret)) => {
                    refs.push(s.to_string());
                    Some(secret)
                }
                Ok(None) => {
                    error = Some(format!("{s}: no keychain entry"));
                    None
                }
                Err(e) => {
                    error = Some(format!("{s}: {e}"));
                    None
                }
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

    /// Store a raw keychain entry (no reference rewriting), verified by read-back.
    /// Used for user-named shared secrets (MCP-F2).
    pub(crate) fn put_raw(&self, account: &str, secret: &str) -> Result<(), String> {
        self.store_verified(account, secret)?;
        self.cache_put(account, secret);
        Ok(())
    }

    /// Read a raw keychain entry (cached).
    pub(crate) fn get_raw(&self, account: &str) -> Result<Option<String>, String> {
        self.lookup(account)
    }

    /// Delete a raw keychain entry.
    pub(crate) fn delete_raw(&self, account: &str) -> Result<(), String> {
        if let Ok(mut c) = self.cache.lock() {
            c.remove(account);
        }
        self.store.delete(account)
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
            &provider_ref_base("claude", "a/b c"),
            &["env".to_string(), "ANTHROPIC_AUTH_TOKEN".to_string()],
        );
        assert_eq!(
            r,
            "secret://provider/claude/a%2Fb%20c/env/ANTHROPIC_AUTH_TOKEN"
        );
        assert!(is_reference(&r));
        let m = make_reference(&ref_base(KIND_MCP, &["gh"]), &["env".to_string()]);
        assert_eq!(m, "secret://mcp/gh/env");
        assert!(is_reference(&m));
        assert!(is_reference("secret://live-backup/claude/env/X"));
        assert!(is_reference("secret://universal/u1/apiKey"));
        // Strings that merely look similar are user data, not references.
        assert!(!is_reference("secret://other/x"));
        assert!(!is_reference("secret://provider"));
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
            .externalize(&provider_ref_base("claude", "p1"), &original)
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
            .externalize(&provider_ref_base("claude", "p1"), &stored)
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
        assert!(vault
            .externalize(&provider_ref_base("codex", "p"), &original)
            .is_err());
        store.fail.store(false, Ordering::SeqCst);
        store.corrupt_reads.store(true, Ordering::SeqCst);
        assert!(vault
            .externalize(&provider_ref_base("codex", "p"), &original)
            .is_err());
    }

    #[test]
    fn unresolvable_reference_is_left_in_place() {
        let (_store, vault) = vault();
        let mut v = json!({"apiKey": "secret://provider/claude/x/apiKey"});
        assert_eq!(vault.resolve_value(&mut v), 1);
        assert_eq!(v["apiKey"], "secret://provider/claude/x/apiKey");
        assert!(vault.internalize(&v).is_err());
    }

    #[test]
    fn embedded_secrets_round_trip_byte_for_byte() {
        let (store, vault) = vault();
        // Secret at the very start, one secret inside another, the secret
        // repeated in a non-secret context, non-ASCII text around it.
        let toml_text = "api_key = \"sk-ab\"\n# copy: sk-ab/x é\n[x]\nauth_token = \"sk-abc\"\nname = \"ünï\"\n";
        let yaml_text = "custom_providers:\n- api_key: sk-y\n  base_url: secretless\n";
        let original = json!({
            "config": toml_text,
            "raw": yaml_text,
            "plain": "no secrets here\nkey = 1\n",
        });
        let (stored, n) = vault
            .externalize(&ref_base(KIND_LIVE_BACKUP, &["codex"]), &original)
            .unwrap()
            .unwrap();
        assert_eq!(n, 3);
        assert_eq!(store.len(), 3);
        let text = stored.to_string();
        assert!(!text.contains("sk-"), "{text}");
        assert!(text.contains("secret://live-backup/codex/config/@0000"));
        assert_eq!(stored["plain"], original["plain"]);
        assert_eq!(count_secrets(&stored), (4, 0));
        assert_eq!(count_secrets(&original), (0, 3));

        let mut resolved = stored.clone();
        vault.clear_cache();
        assert_eq!(vault.resolve_value(&mut resolved), 0);
        assert_eq!(resolved, original);
        let (back, refs) = vault.internalize(&stored).unwrap().unwrap();
        assert_eq!(back, original);
        vault.forget(&refs);
        assert_eq!(store.len(), 0);

        // Text that already mentions secret:// is left alone (stays reversible).
        let odd = json!({"config": "api_key = \"sk-q\"\nnote = \"secret://mcp/x/@0001\"\n"});
        assert!(vault
            .externalize(&ref_base(KIND_LIVE_BACKUP, &["codex"]), &odd)
            .unwrap()
            .is_none());
    }

    /// macOS paths that do not need a Mac: keyring maps `errSecItemNotFound` to
    /// `NoEntry` and a locked keychain / refused prompt
    /// (`errSecInteractionNotAllowed`, `errSecAuthFailed`) to
    /// `NoStorageAccess` or `PlatformFailure`. Only `NoEntry` may read as
    /// "no value"; the rest must stay errors so references are kept.
    #[test]
    fn keyring_results_keep_access_errors_apart_from_missing_items() {
        #[derive(Debug)]
        struct Denied;
        impl std::fmt::Display for Denied {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("User interaction is not allowed.")
            }
        }
        impl std::error::Error for Denied {}

        assert_eq!(map_get(Ok("sk".into())), Ok(Some("sk".into())));
        assert_eq!(map_get(Err(keyring::Error::NoEntry)), Ok(None));
        let locked = map_get(Err(keyring::Error::NoStorageAccess(Box::new(Denied))));
        assert!(locked.unwrap_err().contains("not allowed"));
        assert!(map_get(Err(keyring::Error::PlatformFailure(Box::new(Denied)))).is_err());
        assert!(map_get(Err(keyring::Error::BadEncoding(vec![0xff]))).is_err());
        assert!(map_get(Err(keyring::Error::TooLong("password".into(), 2560))).is_err());
        assert_eq!(map_delete(Ok(())), Ok(()));
        assert_eq!(map_delete(Err(keyring::Error::NoEntry)), Ok(()));
        assert!(map_delete(Err(keyring::Error::NoStorageAccess(Box::new(Denied)))).is_err());

        assert!(os_has_keychain("macos"));
        assert!(os_has_keychain("windows"));
        assert!(os_has_keychain("linux"));
        // keyring's mock store would forget everything on restart.
        assert!(!os_has_keychain("freebsd"));
        assert!(!os_has_keychain("android"));
    }

    /// A refused macOS access prompt (or a keychain locked over SSH) during a
    /// save: the value goes to the encrypted file instead of plaintext, and
    /// moves into the keychain once it is accessible again.
    #[test]
    fn refused_keychain_access_keeps_keys_out_of_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Arc::new(MemoryStore::default());
        let vault = SecretVault::new(Arc::new(FallbackStore::new(
            keychain.clone(),
            FileStore::new(dir.path()),
        )));
        let base = provider_ref_base("claude", "mac");
        let original = json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-mac"}});
        keychain.fail.store(true, Ordering::SeqCst);
        let (stored, n) = vault.externalize(&base, &original).unwrap().unwrap();
        assert_eq!(n, 1);
        assert!(!stored.to_string().contains("sk-mac"));
        assert_eq!(
            vault.backend_info(false).active,
            Some(SecretBackend::EncryptedFile)
        );
        keychain.fail.store(false, Ordering::SeqCst);
        vault.probe().unwrap();
        assert_eq!(keychain.len(), 1);
        vault.clear_cache();
        let mut resolved = stored.clone();
        assert_eq!(vault.resolve_value(&mut resolved), 0);
        assert_eq!(resolved, original);
    }

    #[test]
    fn dropped_references_lists_only_missing_ones() {
        let old = r#"{"a":"secret://mcp/s/a","b":"secret://mcp/s/b"}"#;
        let new = r#"{"a":"secret://mcp/s/a"}"#;
        assert_eq!(dropped_references(old, Some(new)), vec!["secret://mcp/s/b"]);
        assert_eq!(dropped_references(old, None).len(), 2);
    }
}
