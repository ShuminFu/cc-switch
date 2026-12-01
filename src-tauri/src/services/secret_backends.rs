//! Where the secret vault keeps its values (FEAT-12).
//!
//! [`FallbackStore`] is the store the app uses. It prefers the OS keychain
//! ([`crate::services::secret_store::KeyringStore`]) and falls back to
//! [`FileStore`], an encrypted file in the app config directory, when no
//! keychain works (headless Linux or Flatpak without a Secret Service, a
//! keychain that refuses access). References in the database name an account,
//! not a backend, so the same `secret://…` reference resolves from either one.
//!
//! Rules that keep values from getting lost when the keychain comes and goes:
//!
//! - Reads look in the encrypted file first, then in the keychain (when it is
//!   the active backend). A file entry is never older than a keychain entry
//!   with the same name: a keychain write removes the file copy, and a file
//!   write happens only when the keychain is unusable or the value is large.
//! - When the keychain is (again) usable, small file entries are copied into
//!   it, read back, and only then removed from the file ([`FallbackStore`]'s
//!   reconcile step). Failures leave the entry in the file.
//! - A keychain write that fails puts the value in the file instead; the
//!   backend switches to the file only when a fresh keychain probe also fails.
//! - Values over [`KEYCHAIN_MAX_LEN`] always go to the file (Windows Credential
//!   Manager caps a credential at 2560 bytes). One atomic file write is more
//!   robust than splitting a value over several keychain entries: those writes
//!   and deletes are not transactional, a torn set of chunks would need its own
//!   repair logic, and on macOS each entry can show its own access prompt. The
//!   cost is that a large value only gets the file's protection (below).
//!
//! # The encrypted file
//!
//! `secret-vault.bin` holds `CCSVLT1\0` ‖ 24-byte nonce ‖ XChaCha20-Poly1305
//! ciphertext of a JSON map `account → value` (AAD = the magic). A fresh nonce
//! is used for every write; the file is replaced atomically (temp file, fsync,
//! rename) under a cross-process lock (`secret-vault.lock`, the CLI shares the
//! file). A file that fails to authenticate or parse is reported as corrupted
//! and never overwritten, so later writes fall back to the database instead of
//! dropping the other entries.
//!
//! The 32-byte key is random (no passphrase, so no KDF) and lives in
//! `secret-vault.key` (`CCSKEY1\0` ‖ method ‖ payload), created with mode 0600
//! on Unix. On Windows the key is wrapped with DPAPI (`CryptProtectData`, bound
//! to the Windows user account); the config folder under the user profile is
//! only readable by that user by default.
//!
//! What this protects against: copies of the database, its backups, SQL
//! exports and sync uploads no longer contain the keys, and the vault file on
//! its own is useless. What it does not protect against: anything running as
//! the same user (it can read the key file, or ask DPAPI to unwrap it), and a
//! copy of the whole config folder on Unix (key file included).

use crate::services::secret_store::SecretStore;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Encrypted values, in the app config directory.
pub(crate) const VAULT_FILE: &str = "secret-vault.bin";
/// The vault key (DPAPI-wrapped on Windows).
pub(crate) const KEY_FILE: &str = "secret-vault.key";
/// Cross-process lock for read-modify-write of [`VAULT_FILE`].
const LOCK_FILE: &str = "secret-vault.lock";

const VAULT_MAGIC: &[u8; 8] = b"CCSVLT1\0";
const KEY_MAGIC: &[u8; 8] = b"CCSKEY1\0";
/// Key stored as is (protected by file permissions).
const KEY_PLAIN: u8 = 0;
/// Key wrapped with Windows DPAPI.
const KEY_DPAPI: u8 = 1;
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

/// Longest value written to the OS keychain; longer ones go to the encrypted
/// file whatever the active backend (Windows Credential Manager caps a blob at
/// 2560 bytes and keyring stores UTF-16 there).
pub(crate) const KEYCHAIN_MAX_LEN: usize = 1024;

/// Which store new secrets go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SecretBackend {
    /// macOS Keychain, Windows Credential Manager or the Secret Service.
    Keychain,
    /// The encrypted file in the app config directory (no usable keychain).
    EncryptedFile,
}

/// State of a store for the settings page and the Doctor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BackendInfo {
    /// `None` until the backend has been chosen (nothing used the vault yet).
    pub active: Option<SecretBackend>,
    /// Values currently held by the encrypted file.
    pub file_entries: usize,
    /// The encrypted file, when the store has one.
    pub file_path: Option<PathBuf>,
    /// Why the encrypted file cannot be read (corrupted, key missing, …).
    pub file_error: Option<String>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct VaultDoc {
    version: u32,
    entries: BTreeMap<String, String>,
}

/// Values in one encrypted file (see the module docs).
pub struct FileStore {
    dir: PathBuf,
    /// In-process half of the lock (the file lock covers other processes).
    guard: Mutex<()>,
}

impl FileStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            guard: Mutex::new(()),
        }
    }

    pub(crate) fn vault_path(&self) -> PathBuf {
        self.dir.join(VAULT_FILE)
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join(KEY_FILE)
    }

    /// Run `f` holding the in-process mutex and an exclusive lock on
    /// [`LOCK_FILE`].
    fn locked<T>(&self, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let _g = self.guard.lock().map_err(|e| e.to_string())?;
        fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let lock_path = self.dir.join(LOCK_FILE);
        let mut opts = fs::OpenOptions::new();
        opts.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let lock = opts
            .open(&lock_path)
            .map_err(|e| format!("{}: {e}", lock_path.display()))?;
        lock.lock()
            .map_err(|e| format!("{}: {e}", lock_path.display()))?;
        let out = f();
        let _ = lock.unlock();
        out
    }

    /// The vault key; `create` makes a new one when neither the key nor the
    /// vault exist yet (a vault without its key is never given a new key).
    fn load_key(&self, create: bool) -> Result<Option<Key>, String> {
        let path = self.key_path();
        match fs::read(&path) {
            Ok(bytes) => {
                tighten_permissions(&path);
                decode_key_file(&bytes).map(Some)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if self.vault_path().exists() {
                    return Err(format!(
                        "{} is missing, so {} cannot be decrypted",
                        path.display(),
                        self.vault_path().display()
                    ));
                }
                if !create {
                    return Ok(None);
                }
                let key = XChaCha20Poly1305::generate_key(&mut OsRng);
                let encoded = encode_key_file(&key)?;
                match write_new_private(&path, &encoded) {
                    Ok(()) => Ok(Some(key)),
                    // Another process created it first: use theirs.
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                        let bytes =
                            fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                        decode_key_file(&bytes).map(Some)
                    }
                    Err(e) => Err(format!("{}: {e}", path.display())),
                }
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// The decrypted vault (empty when the file does not exist).
    fn read_doc(&self, key: Option<&Key>) -> Result<VaultDoc, String> {
        let path = self.vault_path();
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(VaultDoc::default()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let key = key.ok_or_else(|| format!("no key for {}", path.display()))?;
        decrypt_vault(&bytes, key).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn write_doc(&self, key: &Key, doc: &VaultDoc) -> Result<(), String> {
        let path = self.vault_path();
        let bytes = encrypt_vault(doc, key)?;
        write_atomic_private(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Load (creating the key when needed), apply `f`, and write back when it
    /// reports a change.
    fn modify<T>(&self, f: impl FnOnce(&mut VaultDoc) -> (bool, T)) -> Result<T, String> {
        self.locked(|| {
            let key = self
                .load_key(true)?
                .ok_or_else(|| "vault key unavailable".to_string())?;
            let mut doc = self.read_doc(Some(&key))?;
            let (changed, out) = f(&mut doc);
            if changed {
                doc.version = 1;
                self.write_doc(&key, &doc)?;
            }
            Ok(out)
        })
    }

    /// Every stored value (for moving them into the keychain).
    pub(crate) fn entries(&self) -> Result<BTreeMap<String, String>, String> {
        if !self.vault_path().exists() {
            return Ok(BTreeMap::new());
        }
        self.locked(|| {
            let key = self.load_key(false)?;
            Ok(self.read_doc(key.as_ref())?.entries)
        })
    }

    /// Remove several entries with one write.
    pub(crate) fn remove_many(&self, accounts: &[String]) -> Result<(), String> {
        if accounts.is_empty() || !self.vault_path().exists() {
            return Ok(());
        }
        self.modify(|doc| {
            let before = doc.entries.len();
            for a in accounts {
                doc.entries.remove(a);
            }
            (doc.entries.len() != before, ())
        })
    }

    pub(crate) fn info(&self) -> BackendInfo {
        let (file_entries, file_error) = match self.entries() {
            Ok(e) => (e.len(), None),
            Err(e) => (0, Some(e)),
        };
        BackendInfo {
            active: Some(SecretBackend::EncryptedFile),
            file_entries,
            file_path: Some(self.vault_path()),
            file_error,
        }
    }
}

impl SecretStore for FileStore {
    /// The key loads (or is created), the vault decrypts and can be rewritten.
    fn probe(&self) -> Result<(), String> {
        self.modify(|_| (true, ()))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.modify(|doc| {
            let changed = doc.entries.get(account).map(String::as_str) != Some(secret);
            if changed {
                doc.entries.insert(account.to_string(), secret.to_string());
            }
            (changed, ())
        })
    }

    fn get(&self, account: &str) -> Result<Option<String>, String> {
        if !self.vault_path().exists() {
            return Ok(None);
        }
        self.locked(|| {
            let key = self.load_key(false)?;
            Ok(self.read_doc(key.as_ref())?.entries.remove(account))
        })
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        if !self.vault_path().exists() {
            return Ok(());
        }
        self.modify(|doc| (doc.entries.remove(account).is_some(), ()))
    }

    fn backend_info(&self, _select: bool) -> BackendInfo {
        self.info()
    }
}

fn encrypt_vault(doc: &VaultDoc, key: &Key) -> Result<Vec<u8>, String> {
    let plain = serde_json::to_vec(doc).map_err(|e| e.to_string())?;
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let ct = XChaCha20Poly1305::new(key)
        .encrypt(
            &nonce,
            Payload {
                msg: &plain,
                aad: VAULT_MAGIC,
            },
        )
        .map_err(|_| "encryption failed".to_string())?;
    let mut out = Vec::with_capacity(VAULT_MAGIC.len() + NONCE_LEN + ct.len());
    out.extend_from_slice(VAULT_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

fn decrypt_vault(bytes: &[u8], key: &Key) -> Result<VaultDoc, String> {
    const CORRUPT: &str = "the encrypted secrets file is corrupted or does not match its key";
    if bytes.len() < VAULT_MAGIC.len() + NONCE_LEN + TAG_LEN || !bytes.starts_with(VAULT_MAGIC) {
        return Err(CORRUPT.to_string());
    }
    let (nonce, ct) = bytes[VAULT_MAGIC.len()..].split_at(NONCE_LEN);
    let plain = XChaCha20Poly1305::new(key)
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ct,
                aad: VAULT_MAGIC,
            },
        )
        .map_err(|_| CORRUPT.to_string())?;
    serde_json::from_slice(&plain).map_err(|_| CORRUPT.to_string())
}

fn encode_key_file(key: &Key) -> Result<Vec<u8>, String> {
    let (method, payload) = protect_key(key.as_slice())?;
    let mut out = Vec::with_capacity(KEY_MAGIC.len() + 1 + payload.len());
    out.extend_from_slice(KEY_MAGIC);
    out.push(method);
    out.extend_from_slice(&payload);
    Ok(out)
}

fn decode_key_file(bytes: &[u8]) -> Result<Key, String> {
    let bad = || "the vault key file is damaged".to_string();
    if bytes.len() <= KEY_MAGIC.len() || !bytes.starts_with(KEY_MAGIC) {
        return Err(bad());
    }
    let method = bytes[KEY_MAGIC.len()];
    let payload = &bytes[KEY_MAGIC.len() + 1..];
    let raw = match method {
        KEY_PLAIN => payload.to_vec(),
        KEY_DPAPI => unprotect_key(payload)?,
        _ => return Err(bad()),
    };
    if raw.len() != KEY_LEN {
        return Err(bad());
    }
    Ok(*Key::from_slice(&raw))
}

#[cfg(windows)]
fn protect_key(raw: &[u8]) -> Result<(u8, Vec<u8>), String> {
    dpapi::protect(raw).map(|p| (KEY_DPAPI, p))
}

#[cfg(not(windows))]
fn protect_key(raw: &[u8]) -> Result<(u8, Vec<u8>), String> {
    Ok((KEY_PLAIN, raw.to_vec()))
}

#[cfg(windows)]
fn unprotect_key(payload: &[u8]) -> Result<Vec<u8>, String> {
    dpapi::unprotect(payload)
}

#[cfg(not(windows))]
fn unprotect_key(_payload: &[u8]) -> Result<Vec<u8>, String> {
    Err("the vault key is protected with Windows DPAPI and cannot be read here".to_string())
}

/// Windows DPAPI (`CryptProtectData`): the wrapped key only unwraps for the
/// same Windows user.
#[cfg(windows)]
mod dpapi {
    use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        }
    }

    /// Copy and free a buffer DPAPI allocated with `LocalAlloc`.
    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if out.pbData.is_null() {
            return Vec::new();
        }
        // SAFETY: DPAPI returned `cbData` bytes at `pbData`; freed right after.
        let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        // SAFETY: the buffer was allocated by DPAPI with LocalAlloc.
        unsafe { LocalFree(out.pbData as HLOCAL) };
        v
    }

    pub(super) fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(data);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: all pointers are valid for the call; optional ones are null.
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(format!(
                "DPAPI protect failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(take(out))
    }

    pub(super) fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(data);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: all pointers are valid for the call; optional ones are null.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(format!(
                "DPAPI unprotect failed (different Windows user?): {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(take(out))
    }
}

/// Make an existing key or vault file owner-only (Unix); best effort.
fn tighten_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            if meta.permissions().mode() & 0o077 != 0 {
                if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(0o600)) {
                    log::warn!("收紧密钥文件权限失败 {}: {e}", path.display());
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn private_options() -> fs::OpenOptions {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts
}

/// Create `path` (failing with `AlreadyExists` if it exists), owner-only.
fn write_new_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut f = private_options().open(path)?;
    let written = f.write_all(data).and_then(|_| f.sync_all());
    if written.is_err() {
        drop(f);
        let _ = fs::remove_file(path);
    }
    written
}

/// Replace `path` atomically: owner-only temp file, fsync, rename, fsync dir.
/// (Not `config::atomic_write_secret`, whose dry-run capture must never
/// swallow a vault write.)
fn write_atomic_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.tmp.{}", uuid::Uuid::new_v4().simple()));
    let result = (|| {
        let mut f = private_options().open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
        return result;
    }
    #[cfg(unix)]
    if let Some(dir) = path.parent().and_then(|p| fs::File::open(p).ok()) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// The OS keychain with the encrypted file as fallback (module docs).
pub struct FallbackStore {
    keychain: Arc<dyn SecretStore>,
    file: FileStore,
    /// `None` until first use; then the backend new values go to.
    active: Mutex<Option<SecretBackend>>,
    /// Serialises writes, deletes and the reconcile step.
    ops: Mutex<()>,
}

impl FallbackStore {
    pub fn new(keychain: Arc<dyn SecretStore>, file: FileStore) -> Self {
        Self {
            keychain,
            file,
            active: Mutex::new(None),
            ops: Mutex::new(()),
        }
    }

    fn current(&self) -> Option<SecretBackend> {
        self.active.lock().ok().and_then(|a| *a)
    }

    fn set_active(&self, backend: SecretBackend) {
        let prev = self
            .active
            .lock()
            .map(|mut a| a.replace(backend))
            .unwrap_or(None);
        if prev != Some(backend) {
            match backend {
                SecretBackend::Keychain => log::info!("密钥存储后端：系统钥匙串"),
                SecretBackend::EncryptedFile => log::warn!(
                    "系统钥匙串不可用，密钥改存加密文件 {}",
                    self.file.vault_path().display()
                ),
            }
        }
    }

    /// The backend, chosen on first use.
    fn ensure_selected(&self) -> SecretBackend {
        if let Some(b) = self.current() {
            return b;
        }
        let _g = self.ops.lock();
        if let Some(b) = self.current() {
            return b;
        }
        self.reselect_locked()
    }

    /// Probe the keychain again (caller holds `ops`) and, when it works, move
    /// the file's small entries into it.
    fn reselect_locked(&self) -> SecretBackend {
        let backend = match self.keychain.probe() {
            Ok(()) => SecretBackend::Keychain,
            Err(e) => {
                log::info!("系统钥匙串探测失败: {e}");
                SecretBackend::EncryptedFile
            }
        };
        self.set_active(backend);
        if backend == SecretBackend::Keychain {
            self.reconcile_locked();
        }
        backend
    }

    /// Copy each small file entry to the keychain, verify it, then drop it
    /// from the file; drop keychain duplicates of large entries. Returns the
    /// number of entries moved. Nothing is removed from the file unless the
    /// keychain returned exactly the same value.
    fn reconcile_locked(&self) -> usize {
        let entries = match self.file.entries() {
            Ok(e) => e,
            Err(e) => {
                log::warn!("读取加密密钥文件失败，无法迁回系统钥匙串: {e}");
                return 0;
            }
        };
        let mut moved = Vec::new();
        for (account, value) in entries {
            if value.len() > KEYCHAIN_MAX_LEN {
                // Lives in the file for good; a keychain copy would be stale.
                let _ = self.keychain.delete(&account);
                continue;
            }
            let copied = self
                .keychain
                .set(&account, &value)
                .and_then(|_| self.keychain.get(&account));
            match copied {
                Ok(Some(back)) if back == value => moved.push(account),
                Ok(_) => log::warn!("迁回钥匙串后读回不一致，保留在加密文件中: {account}"),
                Err(e) => log::warn!("迁回钥匙串失败，保留在加密文件中 {account}: {e}"),
            }
        }
        if let Err(e) = self.file.remove_many(&moved) {
            // The keychain copies are identical, so reads stay correct.
            log::warn!("从加密文件移除已迁回的条目失败: {e}");
            return 0;
        }
        if !moved.is_empty() {
            log::info!("已把 {} 个密钥从加密文件迁回系统钥匙串", moved.len());
        }
        moved.len()
    }
}

impl SecretStore for FallbackStore {
    /// Re-checks the keychain (it may have become available or gone away),
    /// then checks the chosen backend.
    fn probe(&self) -> Result<(), String> {
        let backend = {
            let _g = self.ops.lock();
            self.reselect_locked()
        };
        match backend {
            SecretBackend::Keychain => Ok(()),
            SecretBackend::EncryptedFile => self.file.probe(),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.ensure_selected();
        let _g = self.ops.lock();
        let backend = self.current().unwrap_or(SecretBackend::EncryptedFile);
        if secret.len() > KEYCHAIN_MAX_LEN {
            self.file.set(account, secret)?;
            if backend == SecretBackend::Keychain {
                let _ = self.keychain.delete(account);
            }
            return Ok(());
        }
        if backend == SecretBackend::EncryptedFile {
            return self.file.set(account, secret);
        }
        match self.keychain.set(account, secret) {
            Ok(()) => {
                // A file copy (written while the keychain was away) is now stale.
                if let Err(e) = self.file.delete(account) {
                    log::warn!("删除加密文件中的旧副本失败 {account}: {e}");
                }
                Ok(())
            }
            Err(e) => {
                self.file
                    .set(account, secret)
                    .map_err(|fe| format!("{e}; encrypted file: {fe}"))?;
                log::warn!("写入系统钥匙串失败，改存加密文件 {account}: {e}");
                if self.keychain.probe().is_err() {
                    self.set_active(SecretBackend::EncryptedFile);
                }
                Ok(())
            }
        }
    }

    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let backend = self.ensure_selected();
        let file_error = match self.file.get(account) {
            Ok(Some(v)) => return Ok(Some(v)),
            Ok(None) => None,
            Err(e) => Some(e),
        };
        match (backend, file_error) {
            (SecretBackend::EncryptedFile, Some(e)) => Err(e),
            (SecretBackend::EncryptedFile, None) => Ok(None),
            (SecretBackend::Keychain, None) => self.keychain.get(account),
            // Not "no entry": the value may be in the unreadable file.
            (SecretBackend::Keychain, Some(e)) => match self.keychain.get(account) {
                Ok(None) => Err(e),
                other => other,
            },
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let backend = self.ensure_selected();
        let _g = self.ops.lock();
        let file = self.file.delete(account);
        let keychain = match backend {
            SecretBackend::Keychain => self.keychain.delete(account),
            // An unreachable keychain may keep an orphaned copy; nothing
            // references it any more.
            SecretBackend::EncryptedFile => Ok(()),
        };
        file.and(keychain)
    }

    fn backend_info(&self, select: bool) -> BackendInfo {
        let active = if select {
            Some(self.ensure_selected())
        } else {
            self.current()
        };
        BackendInfo {
            active,
            ..self.file.info()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::secret_store::MemoryStore;
    use std::sync::atomic::Ordering;

    fn fallback(dir: &Path) -> (Arc<MemoryStore>, FallbackStore) {
        let keychain = Arc::new(MemoryStore::default());
        let store = FallbackStore::new(keychain.clone(), FileStore::new(dir));
        (keychain, store)
    }

    fn contains(path: &Path, needle: &str) -> bool {
        let bytes = fs::read(path).unwrap();
        bytes.windows(needle.len()).any(|w| w == needle.as_bytes())
    }

    #[test]
    fn file_store_round_trips_encrypted_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileStore::new(dir.path());
        assert_eq!(store.get("a").unwrap(), None);
        store.delete("a").unwrap();
        // Reads and deletes on a missing vault create nothing.
        assert!(!dir.path().join(KEY_FILE).exists());

        store
            .set("secret://provider/claude/p/apiKey", "sk-file-1")
            .unwrap();
        store.set("b", &"x".repeat(5000)).unwrap();
        assert_eq!(
            store
                .get("secret://provider/claude/p/apiKey")
                .unwrap()
                .as_deref(),
            Some("sk-file-1")
        );
        let vault = dir.path().join(VAULT_FILE);
        assert!(!contains(&vault, "sk-file-1"));
        assert!(!contains(&vault, "secret://"));
        let key = fs::read(dir.path().join(KEY_FILE)).unwrap();
        assert!(key.starts_with(KEY_MAGIC));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for f in [VAULT_FILE, KEY_FILE] {
                let mode = fs::metadata(dir.path().join(f))
                    .unwrap()
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o777, 0o600, "{f}");
            }
        }
        // A fresh nonce per write: same content, different bytes.
        let before = fs::read(&vault).unwrap();
        store.set("c", "v").unwrap();
        store.delete("c").unwrap();
        assert_ne!(fs::read(&vault).unwrap(), before);

        // A second instance (another process) reads the same values.
        let other = FileStore::new(dir.path());
        assert_eq!(other.entries().unwrap().len(), 2);
        other.delete("b").unwrap();
        assert_eq!(store.get("b").unwrap(), None);
        // No temp files left behind.
        let names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp."))
            .collect();
        assert!(names.is_empty(), "{names:?}");
    }

    #[test]
    fn corrupted_vault_is_detected_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileStore::new(dir.path());
        store.set("a", "sk-keep").unwrap();
        let vault = dir.path().join(VAULT_FILE);
        let mut bytes = fs::read(&vault).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        fs::write(&vault, &bytes).unwrap();

        assert!(store.get("a").unwrap_err().contains("corrupted"));
        assert!(store.set("b", "v").is_err());
        assert!(store.delete("a").is_err());
        assert!(store.probe().is_err());
        assert_eq!(
            fs::read(&vault).unwrap(),
            bytes,
            "corrupt file was rewritten"
        );
        assert!(store.info().file_error.is_some());

        // Truncated file and a missing key are reported too.
        fs::write(&vault, b"CCSVLT1\0short").unwrap();
        assert!(store.get("a").is_err());
        let ok = tempfile::tempdir().unwrap();
        let fresh = FileStore::new(ok.path());
        fresh.set("a", "v").unwrap();
        fs::remove_file(ok.path().join(KEY_FILE)).unwrap();
        assert!(fresh.get("a").unwrap_err().contains("missing"));
        // No new key is invented for an existing vault.
        assert!(fresh.set("b", "v").is_err());
        assert!(!ok.path().join(KEY_FILE).exists());
        // A damaged key file is an error, not a new key.
        fs::write(ok.path().join(KEY_FILE), b"CCSKEY1\0\0short").unwrap();
        assert!(fresh.get("a").unwrap_err().contains("damaged"));
    }

    #[test]
    fn falls_back_to_the_file_when_the_keychain_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let (keychain, store) = fallback(dir.path());
        keychain.fail.store(true, Ordering::SeqCst);
        store.probe().unwrap();
        assert_eq!(
            store.backend_info(false).active,
            Some(SecretBackend::EncryptedFile)
        );
        store.set("k1", "sk-headless").unwrap();
        assert_eq!(store.get("k1").unwrap().as_deref(), Some("sk-headless"));
        assert_eq!(keychain.len(), 0);
        assert_eq!(store.backend_info(false).file_entries, 1);
        store.delete("k1").unwrap();
        assert_eq!(store.get("k1").unwrap(), None);
    }

    #[test]
    fn keychain_coming_back_moves_file_entries_without_losing_any() {
        let dir = tempfile::tempdir().unwrap();
        let (keychain, store) = fallback(dir.path());
        // Written while the keychain worked.
        store.set("old", "sk-old").unwrap();
        assert_eq!(keychain.len(), 1);

        // Keychain goes away (locked, Secret Service stopped): a write fails,
        // lands in the file, and the backend switches.
        keychain.fail.store(true, Ordering::SeqCst);
        store.set("new", "sk-new").unwrap();
        store.set("old", "sk-old-edited").unwrap();
        assert_eq!(
            store.backend_info(false).active,
            Some(SecretBackend::EncryptedFile)
        );
        assert_eq!(store.get("new").unwrap().as_deref(), Some("sk-new"));
        assert_eq!(store.get("old").unwrap().as_deref(), Some("sk-old-edited"));
        // A restart while it is still away keeps reading from the file.
        let restarted = FallbackStore::new(keychain.clone(), FileStore::new(dir.path()));
        assert_eq!(restarted.get("new").unwrap().as_deref(), Some("sk-new"));

        // Keychain back: the next selection moves both, newest value wins over
        // the stale keychain copy, and the file empties.
        keychain.fail.store(false, Ordering::SeqCst);
        let back = FallbackStore::new(keychain.clone(), FileStore::new(dir.path()));
        assert_eq!(back.get("old").unwrap().as_deref(), Some("sk-old-edited"));
        assert_eq!(
            back.backend_info(false).active,
            Some(SecretBackend::Keychain)
        );
        assert_eq!(back.backend_info(false).file_entries, 0);
        assert_eq!(
            keychain.get("old").unwrap().as_deref(),
            Some("sk-old-edited")
        );
        assert_eq!(keychain.get("new").unwrap().as_deref(), Some("sk-new"));
        // The running instance notices on its next probe.
        store.probe().unwrap();
        assert_eq!(
            store.backend_info(false).active,
            Some(SecretBackend::Keychain)
        );
        assert_eq!(store.get("new").unwrap().as_deref(), Some("sk-new"));
    }

    #[test]
    fn reconcile_keeps_entries_the_keychain_did_not_return_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let (keychain, store) = fallback(dir.path());
        keychain.fail.store(true, Ordering::SeqCst);
        store.set("k", "sk-only-copy").unwrap();
        keychain.fail.store(false, Ordering::SeqCst);
        keychain.corrupt_reads.store(true, Ordering::SeqCst);
        store.probe().unwrap();
        // Read-back mismatch: still in the file, and the file copy wins.
        assert_eq!(store.backend_info(false).file_entries, 1);
        assert_eq!(store.get("k").unwrap().as_deref(), Some("sk-only-copy"));
        keychain.corrupt_reads.store(false, Ordering::SeqCst);
        store.probe().unwrap();
        assert_eq!(store.backend_info(false).file_entries, 0);
        assert_eq!(store.get("k").unwrap().as_deref(), Some("sk-only-copy"));
    }

    #[test]
    fn large_values_always_go_to_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let (keychain, store) = fallback(dir.path());
        let small = "s".repeat(KEYCHAIN_MAX_LEN);
        let large = "L".repeat(KEYCHAIN_MAX_LEN + 1);
        store.set("small", &small).unwrap();
        store.set("big", &small).unwrap();
        assert_eq!(keychain.len(), 2);
        // Growing past the limit moves it to the file and drops the keychain copy.
        store.set("big", &large).unwrap();
        assert_eq!(keychain.get("big").unwrap(), None);
        assert_eq!(store.get("big").unwrap().as_deref(), Some(large.as_str()));
        // Shrinking moves it back.
        store.set("big", "tiny").unwrap();
        assert_eq!(store.backend_info(false).file_entries, 0);
        assert_eq!(store.get("big").unwrap().as_deref(), Some("tiny"));
        store.set("big", &large).unwrap();
        // Reconcile never moves a large value into the keychain.
        store.probe().unwrap();
        assert_eq!(store.backend_info(false).file_entries, 1);
        store.delete("big").unwrap();
        assert_eq!(store.get("big").unwrap(), None);
        assert_eq!(store.backend_info(false).file_entries, 0);
    }

    #[test]
    fn unreadable_file_is_not_reported_as_missing_entry() {
        let dir = tempfile::tempdir().unwrap();
        let (keychain, store) = fallback(dir.path());
        store.set("big", &"L".repeat(2000)).unwrap();
        store.set("small", "sk-k").unwrap();
        fs::write(
            dir.path().join(VAULT_FILE),
            b"garbage garbage garbage garbage garbage!!",
        )
        .unwrap();
        // Keychain values still resolve; the file's one is an error, not None.
        assert_eq!(store.get("small").unwrap().as_deref(), Some("sk-k"));
        assert!(store.get("big").is_err());
        assert!(store.backend_info(false).file_error.is_some());
        // Keychain writes keep working; the corrupt file is left as it is.
        store.set("small", "sk-k2").unwrap();
        assert_eq!(keychain.get("small").unwrap().as_deref(), Some("sk-k2"));
    }

    #[test]
    fn nothing_is_chosen_or_created_before_first_use() {
        let dir = tempfile::tempdir().unwrap();
        let (_keychain, store) = fallback(dir.path());
        assert_eq!(store.backend_info(false).active, None);
        assert!(!dir.path().join(KEY_FILE).exists());
        assert_eq!(
            store.backend_info(true).active,
            Some(SecretBackend::Keychain)
        );
        assert!(!dir.path().join(KEY_FILE).exists());
    }
}
