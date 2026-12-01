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
//!   text is preserved byte for byte. The reference is written in the
//!   secret's quote style (basic, literal, multi-line), and opening writes
//!   the secret back in that style; when the style alone would not give the
//!   original text back (unusual escapes), the original text is kept in the
//!   vault next to the secret. The round trip is byte-identical.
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
/// Serializes the first keychain read / key creation (FIX-27) so `KEY` is never held
/// while the OS may show a keychain prompt.
static KEY_INIT: Mutex<()> = Mutex::new(());
/// References sealed by this process. The startup orphan sweep never removes these:
/// their row may not be committed yet (FIX-27).
static SEALED_THIS_RUN: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);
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
    if let Some(known) = cached_key_state() {
        return known;
    }
    // FIX-27: the keychain read below can block on an OS prompt. Hold only the
    // init lock for it, never `KEY`, so other threads' cached lookups stay fast.
    let _init = KEY_INIT.lock().ok()?;
    if let Some(known) = cached_key_state() {
        return known;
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
    let next = match key {
        Some(k) => KeyState::Available(k),
        None => {
            log::warn!(
                "[SecretVault] 系统凭据存储不可用，供应商密钥将继续保存在数据库中（FEAT-01 降级）"
            );
            KeyState::Unavailable
        }
    };
    *KEY.lock().ok()? = next;
    key
}

/// `Some(result)` when the key state is already known.
fn cached_key_state() -> Option<Option<[u8; 32]>> {
    let state = KEY.lock().ok()?;
    match *state {
        KeyState::Available(k) => Some(Some(k)),
        KeyState::Unavailable => Some(None),
        KeyState::Unknown => None,
    }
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

/// What [`walk`] does with each string value.
trait Visitor {
    /// Visit the string `value` found under `key`; may replace it.
    fn visit(&mut self, key: &str, value: &mut String);

    /// A TOML string holding `old`, written as `old_raw` in quote style
    /// `quote`, is being replaced by `new`. Returns the exact TOML text to
    /// write for `new` when there is a preferred one; otherwise `new` is
    /// written in the same quote style as `old`.
    fn toml_raw(
        &mut self,
        _old: &str,
        _old_raw: Option<&str>,
        _new: &str,
        _quote: Option<TomlQuote>,
    ) -> Option<String> {
        None
    }
}

/// A [`Visitor`] from a closure, for walks that do not care about TOML text.
struct FnVisitor<F>(F);

impl<F: FnMut(&str, &mut String)> Visitor for FnVisitor<F> {
    fn visit(&mut self, key: &str, value: &mut String) {
        (self.0)(key, value)
    }
}

fn walk(value: &mut Value, key: Option<&str>, visitor: &mut dyn Visitor) {
    match value {
        Value::Object(map) => {
            for (k, child) in map.iter_mut() {
                walk(child, Some(k), visitor);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk(item, key, visitor);
            }
        }
        Value::String(s) => {
            if let Some(k) = key {
                visitor.visit(k, s);
                if is_toml_document_key(k) {
                    walk_toml(s, visitor);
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

/// How a TOML string was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TomlQuote {
    /// `"…"`
    Basic,
    /// `'…'`
    Literal,
    /// `"""…"""`
    MultiLineBasic,
    /// `'''…'''`
    MultiLineLiteral,
}

impl TomlQuote {
    fn of(raw: &str) -> Option<Self> {
        if raw.starts_with("\"\"\"") {
            Some(Self::MultiLineBasic)
        } else if raw.starts_with("'''") {
            Some(Self::MultiLineLiteral)
        } else if raw.starts_with('"') {
            Some(Self::Basic)
        } else if raw.starts_with('\'') {
            Some(Self::Literal)
        } else {
            None
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Basic => "basic",
            Self::Literal => "literal",
            Self::MultiLineBasic => "ml-basic",
            Self::MultiLineLiteral => "ml-literal",
        }
    }

    /// `value` written in this quote style, the way a person would usually
    /// write it, or `None` when the style cannot hold it (a `'` in a literal
    /// string, say).
    fn render(self, value: &str) -> Option<String> {
        // A newline right after the opening delimiter is not part of a
        // multi-line string, so a value starting with one needs another.
        let lead = if value.starts_with('\n') { "\n" } else { "" };
        let raw = match self {
            Self::Basic => format!("\"{}\"", escape_basic(value, false)),
            Self::MultiLineBasic => format!("\"\"\"{lead}{}\"\"\"", escape_basic(value, true)),
            Self::Literal => format!("'{value}'"),
            Self::MultiLineLiteral => format!("'''{lead}{value}'''"),
        };
        toml_string_from_raw(&raw, value).map(|_| raw)
    }
}

fn escape_basic(value: &str, multi_line: bool) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' if multi_line => out.push('\n'),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c < ' ' || c == '\u{7f}' => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The TOML string written as `raw`, if `raw` is one and holds `expected`.
fn toml_string_from_raw(raw: &str, expected: &str) -> Option<toml_edit::Formatted<String>> {
    match raw.parse::<toml_edit::Value>().ok()? {
        toml_edit::Value::String(f) if f.value() == expected => Some(f),
        _ => None,
    }
}

/// Vault entry recording how a TOML-embedded secret was written, for the
/// rare text that its quote style alone does not reproduce (escapes such as
/// `A`, a literal tab in a basic string, line-ending backslashes).
fn toml_raw_entry(reference: &str, quote: TomlQuote) -> String {
    format!("{reference}#toml-{}", quote.tag())
}

/// Visit every string value of the TOML document in `text`, keyed by its TOML
/// key. When the visitor changes a value, the document is re-rendered with
/// `toml_edit`, so everything except the changed values is preserved byte for
/// byte, and the changed values keep their quote style. Text that is not TOML
/// is left alone.
fn walk_toml(text: &mut String, visitor: &mut dyn Visitor) {
    if !text.contains('=') {
        return;
    }
    let Ok(mut doc) = text.parse::<toml_edit::DocumentMut>() else {
        return;
    };
    let mut changed = false;
    walk_toml_table(doc.as_table_mut(), visitor, &mut changed);
    if changed {
        *text = doc.to_string();
    }
}

fn walk_toml_table(table: &mut toml_edit::Table, visitor: &mut dyn Visitor, changed: &mut bool) {
    for (k, item) in table.iter_mut() {
        let k = k.get().to_string();
        walk_toml_item(item, &k, visitor, changed);
    }
}

fn walk_toml_item(
    item: &mut toml_edit::Item,
    key: &str,
    visitor: &mut dyn Visitor,
    changed: &mut bool,
) {
    match item {
        toml_edit::Item::Value(v) => walk_toml_value(v, key, visitor, changed),
        toml_edit::Item::Table(t) => walk_toml_table(t, visitor, changed),
        toml_edit::Item::ArrayOfTables(a) => {
            for t in a.iter_mut() {
                walk_toml_table(t, visitor, changed);
            }
        }
        toml_edit::Item::None => {}
    }
}

fn walk_toml_value(
    value: &mut toml_edit::Value,
    key: &str,
    visitor: &mut dyn Visitor,
    changed: &mut bool,
) {
    match value {
        toml_edit::Value::String(f) => {
            let original = f.value().clone();
            let mut s = original.clone();
            visitor.visit(key, &mut s);
            if s != original {
                let raw = f
                    .as_repr()
                    .and_then(|r| r.as_raw().as_str())
                    .map(str::to_owned);
                let quote = raw.as_deref().and_then(TomlQuote::of);
                let preferred = visitor.toml_raw(&original, raw.as_deref(), &s, quote);
                let mut replaced = preferred
                    .and_then(|r| toml_string_from_raw(&r, &s))
                    .or_else(|| {
                        quote
                            .and_then(|q| q.render(&s))
                            .and_then(|r| toml_string_from_raw(&r, &s))
                    })
                    .unwrap_or_else(|| toml_edit::Formatted::new(s));
                *replaced.decor_mut() = f.decor().clone();
                *f = replaced;
                *changed = true;
            }
        }
        toml_edit::Value::InlineTable(t) => {
            for (k, v) in t.iter_mut() {
                let k = k.get().to_string();
                walk_toml_value(v, &k, visitor, changed);
            }
        }
        toml_edit::Value::Array(a) => {
            for v in a.iter_mut() {
                walk_toml_value(v, key, visitor, changed);
            }
        }
        _ => {}
    }
}

/// Replaces credentials with references and collects the vault entries.
struct SealVisitor<'k> {
    key: &'k [u8; 32],
    pending: Vec<(String, String)>,
}

impl Visitor for SealVisitor<'_> {
    fn visit(&mut self, key: &str, value: &mut String) {
        if should_seal(key, value) {
            let r = reference_for(self.key, value);
            self.pending.push((r.clone(), std::mem::replace(value, r)));
        }
    }

    fn toml_raw(
        &mut self,
        old: &str,
        old_raw: Option<&str>,
        new: &str,
        quote: Option<TomlQuote>,
    ) -> Option<String> {
        if let (Some(raw), Some(quote)) = (old_raw, quote) {
            if new.starts_with(REF_PREFIX) && quote.render(old).as_deref() != Some(raw) {
                self.pending
                    .push((toml_raw_entry(new, quote), raw.to_string()));
            }
        }
        // The reference itself is written in the secret's quote style.
        None
    }
}

/// Resolves references against the vault map.
struct OpenVisitor<'m> {
    map: &'m BTreeMap<String, String>,
    missing: usize,
}

impl Visitor for OpenVisitor<'_> {
    fn visit(&mut self, _key: &str, value: &mut String) {
        if value.starts_with(REF_PREFIX) {
            match self.map.get(value.as_str()) {
                Some(secret) => *value = secret.clone(),
                // FIX-27: keep the reference; blanking it would let a later save
                // persist an empty key. The caller marks the provider instead.
                None => self.missing += 1,
            }
        }
    }

    fn toml_raw(
        &mut self,
        old: &str,
        _old_raw: Option<&str>,
        _new: &str,
        quote: Option<TomlQuote>,
    ) -> Option<String> {
        // Checked against the resolved value by the caller.
        let quote = quote?;
        if !old.starts_with(REF_PREFIX) {
            return None;
        }
        self.map.get(&toml_raw_entry(old, quote)).cloned()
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
    let mut visitor = SealVisitor {
        key: &key,
        pending: Vec::new(),
    };
    walk(&mut out, None, &mut visitor);
    let pending = visitor.pending;
    if pending.is_empty() {
        return out;
    }
    if let Ok(mut set) = SEALED_THIS_RUN.lock() {
        let set = set.get_or_insert_with(Default::default);
        for (r, _) in &pending {
            set.insert(base_reference(r).to_string());
        }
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
/// another machine, key lost) are kept as-is, with a warning (FIX-27).
#[cfg(test)]
pub fn open(value: &Value) -> Value {
    open_checked(value).0
}

/// [`open`], also reporting whether some reference stayed unresolved (FIX-27).
pub fn open_checked(value: &Value) -> (Value, bool) {
    let mut out = value.clone();
    let mut has_refs = false;
    walk(
        &mut out,
        None,
        &mut FnVisitor(|_: &str, s: &mut String| {
            if s.starts_with(REF_PREFIX) {
                has_refs = true;
            }
        }),
    );
    if !has_refs {
        return (out, false);
    }
    let Some(key) = master_key() else {
        log::warn!("[SecretVault] 无法解析密钥引用：系统凭据存储不可用");
        return (out, true);
    };
    let resolved = with_vault(&key, |map| {
        let mut visitor = OpenVisitor {
            map: &*map,
            missing: 0,
        };
        walk(&mut out, None, &mut visitor);
        (visitor.missing, false)
    });
    let unresolved = match resolved {
        Ok(0) => false,
        Ok(n) => {
            log::warn!("[SecretVault] {n} 个密钥引用在本机密钥库中不存在");
            true
        }
        Err(e) => {
            log::warn!("[SecretVault] 读取密钥库失败: {e}");
            true
        }
    };
    (out, unresolved)
}

/// The reference a vault entry belongs to (`ccs-secret://<id>#toml-…` → `ccs-secret://<id>`).
fn base_reference(entry: &str) -> &str {
    entry.split('#').next().unwrap_or(entry)
}

/// Every `ccs-secret://<id>` reference found anywhere in `text` (FIX-27).
pub fn references_in(text: &str) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let mut rest = text;
    while let Some(pos) = rest.find(REF_PREFIX) {
        let after = &rest[pos + REF_PREFIX.len()..];
        let id_len = after.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
        if id_len > 0 {
            out.insert(format!("{REF_PREFIX}{}", &after[..id_len]));
        }
        rest = &after[id_len..];
    }
    out
}

/// Remove vault entries no longer referenced by the database (FIX-27).
///
/// `referenced` is every reference the database still holds. With `candidates`, only
/// those references are considered (a provider was just deleted); without, every entry
/// is, except references sealed by this process (startup sweep: their rows may not be
/// committed yet). Returns the number of references removed. No-op without a vault key.
pub fn forget_unreferenced(
    referenced: &std::collections::HashSet<String>,
    candidates: Option<&std::collections::HashSet<String>>,
) -> Result<usize, AppError> {
    if candidates.is_some_and(|c| c.is_empty()) {
        return Ok(0);
    }
    if TEST_KEY.with(|k| k.get()).is_none() && !setting_enabled() {
        return Ok(0);
    }
    let Some(key) = master_key() else {
        return Ok(0);
    };
    let protected: std::collections::HashSet<String> = if candidates.is_none() {
        SEALED_THIS_RUN
            .lock()
            .ok()
            .and_then(|s| s.clone())
            .unwrap_or_default()
    } else {
        Default::default()
    };
    with_vault(&key, |map| {
        let doomed: std::collections::HashSet<String> = map
            .keys()
            .map(|entry| base_reference(entry).to_string())
            .filter(|r| !referenced.contains(r))
            .filter(|r| candidates.is_none_or(|c| c.contains(r)))
            .filter(|r| !protected.contains(r))
            .collect();
        if doomed.is_empty() {
            return (0, false);
        }
        map.retain(|entry, _| !doomed.contains(base_reference(entry)));
        (doomed.len(), true)
    })
}

/// Whether the vault currently holds `reference` (tests / diagnostics).
/// Drop the cached vault map and the "sealed by this process" set (tests only).
#[cfg(test)]
pub fn reset_caches_for_tests() {
    *VAULT.lock().unwrap() = None;
    *SEALED_THIS_RUN.lock().unwrap() = None;
}

#[cfg(test)]
pub fn contains_reference(reference: &str) -> bool {
    let Some(key) = master_key() else {
        return false;
    };
    with_vault(&key, |map| (map.contains_key(reference), false)).unwrap_or(false)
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
    open_json_str_checked(text).0
}

/// [`open_json_str`], also reporting whether some reference stayed unresolved (FIX-27).
pub fn open_json_str_checked(text: &str) -> (String, bool) {
    if !text.contains(REF_PREFIX) {
        return (text.to_string(), false);
    }
    match serde_json::from_str::<Value>(text) {
        Ok(v) => {
            let (opened, unresolved) = open_checked(&v);
            (
                serde_json::to_string(&opened).unwrap_or_else(|_| text.into()),
                unresolved,
            )
        }
        Err(_) => (text.to_string(), false),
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
        // The single-quoted literal stays single-quoted, sealed and opened.
        assert!(
            sealed["grok"]["config"]
                .as_str()
                .unwrap()
                .contains("api_key = 'ccs-secret://"),
            "{sealed}"
        );
        assert_eq!(opened["grok"]["config"].as_str().unwrap(), grok);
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
    #[serial_test::serial]
    fn toml_secrets_round_trip_byte_identical_in_every_quote_style() {
        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var("CC_SWITCH_TEST_HOME").ok();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        set_thread_test_key(Some([6u8; 32]));
        *VAULT.lock().unwrap() = None;

        // (TOML line, secret it holds, how the sealed reference is quoted)
        let cases: &[(&str, &str, &str)] = &[
            ("api_key = 'sk-single-1'", "sk-single-1", "'ccs-secret://"),
            (
                "api_key = \"sk-double-2\"",
                "sk-double-2",
                "\"ccs-secret://",
            ),
            (
                r#"api_key = "sk-\"quoted\"-\\back\\-\ttab-3""#,
                "sk-\"quoted\"-\\back\\-\ttab-3",
                "\"ccs-secret://",
            ),
            (
                r"api_key = 'C:\keys\sk-literal-backslash-4'",
                r"C:\keys\sk-literal-backslash-4",
                "'ccs-secret://",
            ),
            // Escapes the quote style alone would not reproduce.
            (
                r#"api_key = "sk-\u0041\u00e9-unicode-5""#,
                "sk-Aé-unicode-5",
                "\"ccs-secret://",
            ),
            (
                "api_key = \"sk-raw\ttab-6\"",
                "sk-raw\ttab-6",
                "\"ccs-secret://",
            ),
            // Multi-line strings, with and without the trimmed first newline.
            (
                "api_key = '''sk-ml-literal-7'''",
                "sk-ml-literal-7",
                "'''ccs-secret://",
            ),
            (
                "api_key = '''\nsk-ml-literal-8'''",
                "sk-ml-literal-8",
                "'''ccs-secret://",
            ),
            (
                "api_key = \"\"\"\nsk-ml-basic-\\\n    9\"\"\"",
                "sk-ml-basic-9",
                "\"\"\"ccs-secret://",
            ),
            (
                "api_key = \"\"\"sk-ml-\"quoted\"-10\"\"\"",
                "sk-ml-\"quoted\"-10",
                "\"\"\"ccs-secret://",
            ),
        ];
        for (line, secret, sealed_quote) in cases {
            let doc = format!(
                "# leading comment\n[model_providers.relay]\nbase_url = 'https://relay.example'\n{line}   # trailing\nproxy = {{ api_key = \"PROXY_MANAGED\", password = 'pw-{secret}' }}\n"
            );
            // The fixture must hold the secret it claims to.
            let parsed: toml::Value = toml::from_str(&doc).unwrap();
            assert_eq!(
                parsed["model_providers"]["relay"]["api_key"].as_str(),
                Some(*secret),
                "{line}"
            );
            let settings = json!({ "config": doc });
            let sealed = seal(&settings);
            let sealed_doc = sealed["config"].as_str().unwrap();
            assert!(!sealed_doc.contains("sk-"), "{sealed_doc}");
            assert!(
                sealed_doc.contains(&format!("api_key = {sealed_quote}")),
                "{line} sealed as {sealed_doc}"
            );
            assert!(
                sealed_doc.contains("password = 'ccs-secret://"),
                "{sealed_doc}"
            );
            assert!(sealed_doc.contains("   # trailing\n"), "{sealed_doc}");
            assert_eq!(seal(&settings), sealed, "refs are deterministic");

            let opened = open(&sealed);
            assert_eq!(opened["config"].as_str().unwrap(), doc, "{line}");
            // Also through the text helpers and a fresh vault read.
            *VAULT.lock().unwrap() = None;
            let raw = serde_json::to_string(&settings).unwrap();
            assert_eq!(open_json_str(&seal_json_str(&raw)), raw, "{line}");
        }

        // References sealed before quote styles were kept (always basic)
        // still open, in basic quotes.
        let sealed = seal(&json!({ "config": "api_key = 'sk-old-11'\n" }));
        let legacy = sealed["config"].as_str().unwrap().replace('\'', "\"");
        let opened = open(&json!({ "config": legacy }));
        assert_eq!(opened["config"], "api_key = \"sk-old-11\"\n");

        set_thread_test_key(None);
        *VAULT.lock().unwrap() = None;
        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    fn toml_quote_render_round_trips_or_declines() {
        for value in [
            "plain",
            "with \"quotes\"",
            "back\\slash",
            "tab\there",
            "nl\nline",
        ] {
            for quote in [
                TomlQuote::Basic,
                TomlQuote::Literal,
                TomlQuote::MultiLineBasic,
                TomlQuote::MultiLineLiteral,
            ] {
                if let Some(raw) = quote.render(value) {
                    assert_eq!(TomlQuote::of(&raw), Some(quote), "{raw}");
                    assert!(toml_string_from_raw(&raw, value).is_some(), "{raw}");
                }
            }
        }
        assert_eq!(TomlQuote::Literal.render("it's"), None);
        assert_eq!(TomlQuote::Literal.render("a\nb"), None);
        assert_eq!(
            TomlQuote::MultiLineLiteral.render("\nlead").as_deref(),
            Some("'''\n\nlead'''")
        );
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
