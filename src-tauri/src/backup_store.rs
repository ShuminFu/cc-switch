//! One store for the pre-write backups cc-switch keeps of files it rewrites
//! (CCS-610): live config files before a switch, Hermes `config.yaml`,
//! OpenClaw `openclaw.json` and the env-variable cleanup backups.
//!
//! Every namespace is a directory under `~/.cc-switch/` (the historical
//! locations are kept, so existing backups stay listed and restorable). A
//! backup is a plain copy named `<series><timestamp>.<ext>`; a namespace can
//! hold several series (one per live file). All of them:
//! - are written 0600 in a 0700 directory (they can hold API keys),
//! - are pruned to the one user-facing retention setting
//!   ([`crate::settings::effective_backup_retain_count`]) per series,
//! - can be listed, restored and pinned (a pinned backup is never pruned).
//!
//! Namespaces that hold whole live config files (live backups, switch
//! history blobs) are encrypted at rest (CCS-907): XChaCha20-Poly1305 under
//! a random key kept in the OS keychain (0600 file fallback, like the sync
//! passphrase). Reads decrypt transparently, so restores stay byte for byte;
//! plaintext backups written by older versions are still read and are
//! re-encrypted in place the next time the namespace is written.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::error::AppError;

const PINS_FILE: &str = "pins.json";

/// Encryption at rest of backup contents (CCS-907).
pub mod sealed {
    use super::*;
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    use chacha20poly1305::aead::{rand_core::RngCore, Aead, AeadCore, KeyInit, OsRng, Payload};
    use chacha20poly1305::{XChaCha20Poly1305, XNonce};
    use zeroize::Zeroizing;

    /// Header of an encrypted backup: `MAGIC || nonce (24) || ciphertext+tag`.
    pub const MAGIC: &[u8] = b"CCSB1\0";
    const NONCE_LEN: usize = 24;
    /// Keychain account of the key (service `cc-switch`).
    #[cfg_attr(test, allow(dead_code))]
    const KEY_ACCOUNT: &str = "backup-key";
    /// File fallback of the key when no keychain is available.
    #[cfg_attr(test, allow(dead_code))]
    const KEY_FILE: &str = "backup.key";

    /// The data key of encrypted backups.
    pub struct BlobKey(Zeroizing<[u8; 32]>);

    impl BlobKey {
        pub fn random() -> Self {
            let mut key = Zeroizing::new([0u8; 32]);
            OsRng.fill_bytes(key.as_mut());
            Self(key)
        }

        #[cfg_attr(test, allow(dead_code))]
        fn from_b64(text: &str) -> Option<Self> {
            let bytes = Zeroizing::new(B64.decode(text.trim()).ok()?);
            let array: [u8; 32] = bytes.as_slice().try_into().ok()?;
            Some(Self(Zeroizing::new(array)))
        }

        #[cfg_attr(test, allow(dead_code))]
        fn to_b64(&self) -> Zeroizing<String> {
            Zeroizing::new(B64.encode(self.0.as_ref()))
        }

        pub fn seal(&self, plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>, AppError> {
            let cipher = XChaCha20Poly1305::new(self.0.as_ref().into());
            let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
            let ciphertext = cipher
                .encrypt(
                    &nonce,
                    Payload {
                        msg: plaintext,
                        aad,
                    },
                )
                .map_err(|_| AppError::Message("Failed to encrypt a backup".to_string()))?;
            let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + ciphertext.len());
            out.extend_from_slice(MAGIC);
            out.extend_from_slice(&nonce);
            out.extend_from_slice(&ciphertext);
            Ok(out)
        }

        pub fn open(&self, sealed: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
            let body = sealed.strip_prefix(MAGIC)?;
            if body.len() < NONCE_LEN {
                return None;
            }
            let (nonce, ciphertext) = body.split_at(NONCE_LEN);
            XChaCha20Poly1305::new(self.0.as_ref().into())
                .decrypt(
                    XNonce::from_slice(nonce),
                    Payload {
                        msg: ciphertext,
                        aad,
                    },
                )
                .ok()
        }
    }

    /// Whether `bytes` is an encrypted backup.
    pub fn is_sealed(bytes: &[u8]) -> bool {
        bytes.starts_with(MAGIC)
    }

    /// Key per config directory (tests switch directories).
    static CACHE: Mutex<Option<(PathBuf, Arc<BlobKey>)>> = Mutex::new(None);

    /// The backup key, created on first use. A keychain that exists but
    /// cannot be read is an error: a new key would make every existing
    /// backup unreadable.
    pub fn key() -> Result<Arc<BlobKey>, AppError> {
        let dir = crate::config::get_app_config_dir();
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_dir, key)) = cache.as_ref() {
            if *cached_dir == dir {
                return Ok(key.clone());
            }
        }
        let key = Arc::new(load_or_create(&dir)?);
        *cache = Some((dir, key.clone()));
        Ok(key)
    }

    #[cfg(test)]
    fn load_or_create(_dir: &Path) -> Result<BlobKey, AppError> {
        // Unit tests never touch a keychain or the user's config directory.
        static TEST_KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
        let bytes = *TEST_KEY.get_or_init(|| *BlobKey::random().0);
        Ok(BlobKey(Zeroizing::new(bytes)))
    }

    #[cfg(not(test))]
    fn load_or_create(dir: &Path) -> Result<BlobKey, AppError> {
        let store = crate::auth::open_secret_store(KEY_ACCOUNT, dir.join(KEY_FILE));
        let unreadable = |e: std::io::Error| key_unavailable(&e.to_string());
        match store.load().map_err(unreadable)? {
            Some(text) => BlobKey::from_b64(&text).ok_or_else(|| key_unavailable("malformed key")),
            None => {
                crate::database::private_fs::create_private_dir_all(dir)?;
                let key = BlobKey::random();
                store.save(&key.to_b64()).map_err(unreadable)?;
                // Read back before anything is encrypted with it.
                match store.load().map_err(unreadable)?.as_deref() {
                    Some(text) if text == key.to_b64().as_str() => Ok(key),
                    _ => Err(key_unavailable("read-back mismatch")),
                }
            }
        }
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(crate) fn key_unavailable(detail: &str) -> AppError {
        AppError::localized(
            "backup.key_unavailable",
            format!("无法读取备份加密密钥（系统钥匙串）：{detail}"),
            format!("The backup encryption key (OS keychain) is not available: {detail}"),
        )
    }

    pub(crate) fn undecryptable(id: &str) -> AppError {
        AppError::localized(
            "backup.undecryptable",
            format!("无法解密备份 {id}：加密密钥已更换或文件已损坏。"),
            format!(
                "Backup {id} cannot be decrypted: the encryption key changed or the file is damaged."
            ),
        )
    }
}

/// Directories whose plaintext backups were already re-encrypted by this
/// process.
static MIGRATED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// One stored backup.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    /// File name inside the namespace directory; stable identifier.
    pub id: String,
    pub series: String,
    pub path: PathBuf,
    pub size: u64,
    /// Seconds since the Unix epoch (file modification time).
    pub created_at: i64,
    pub pinned: bool,
}

/// A namespace of backups (one directory).
#[derive(Debug, Clone)]
pub struct BackupStore {
    namespace: String,
    dir: PathBuf,
    /// New backups are encrypted at rest (CCS-907).
    encrypted: bool,
}

impl BackupStore {
    /// Store rooted at an explicit directory (tests, custom locations).
    pub fn at(namespace: impl Into<String>, dir: impl Into<PathBuf>) -> Self {
        Self {
            namespace: namespace.into(),
            dir: dir.into(),
            encrypted: false,
        }
    }

    /// Encrypts new backups at rest (and re-encrypts plaintext ones the
    /// first time this process writes the namespace).
    pub fn encrypted(mut self) -> Self {
        self.encrypted = true;
        self
    }

    /// Live files of an app before a switch overwrites them
    /// (`~/.cc-switch/live-backups/<app>/`, encrypted).
    pub fn live(app: &str) -> Self {
        Self::at(
            format!("live/{app}"),
            crate::config::get_app_config_dir()
                .join("live-backups")
                .join(app),
        )
        .encrypted()
    }

    /// Hermes `config.yaml` (`~/.cc-switch/backups/hermes/`).
    pub fn hermes() -> Self {
        Self::at(
            "hermes",
            crate::config::get_app_config_dir()
                .join("backups")
                .join("hermes"),
        )
    }

    /// Env-variable cleanup backups (`<backups>/env/`; they hold the
    /// deleted values, so they live apart from other `*.json` backups).
    pub fn env(backups_root: &Path) -> Self {
        Self::at("env", backups_root.join("env"))
    }

    /// OpenClaw `openclaw.json` (`~/.cc-switch/backups/openclaw/`).
    pub fn openclaw() -> Self {
        Self::at(
            "openclaw",
            crate::config::get_app_config_dir()
                .join("backups")
                .join("openclaw"),
        )
    }

    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Writes `bytes` as a new backup of `series` (`<series><stamp>.<ext>`),
    /// then prunes the series to the retention setting. Never overwrites an
    /// existing backup.
    pub fn save(&self, series: &str, ext: &str, bytes: &[u8]) -> Result<BackupEntry, AppError> {
        self.save_with_retain(series, ext, bytes, retain_count())
    }

    pub(crate) fn save_with_retain(
        &self,
        series: &str,
        ext: &str,
        bytes: &[u8],
        retain: usize,
    ) -> Result<BackupEntry, AppError> {
        self.save_with_inner(series, ext, retain, |_| Ok(bytes.to_vec()))
    }

    /// Like [`Self::save`], for content that has to know its own backup path
    /// (e.g. a manifest recording where it is stored).
    pub fn save_with(
        &self,
        series: &str,
        ext: &str,
        content: impl FnOnce(&Path) -> Result<Vec<u8>, AppError>,
    ) -> Result<BackupEntry, AppError> {
        self.save_with_inner(series, ext, retain_count(), content)
    }

    fn save_with_inner(
        &self,
        series: &str,
        ext: &str,
        retain: usize,
        content: impl FnOnce(&Path) -> Result<Vec<u8>, AppError>,
    ) -> Result<BackupEntry, AppError> {
        if !crate::dry_run::active() {
            crate::database::private_fs::create_private_dir_all(&self.dir)?;
        }
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S%3f");
        let mut id = format!("{series}{stamp}.{ext}");
        let mut counter = 1;
        while self.dir.join(&id).exists() {
            id = format!("{series}{stamp}_{counter}.{ext}");
            counter += 1;
        }
        let path = self.dir.join(&id);
        let bytes = content(&path)?;
        // A switch preview (CCS-716) neither writes nor prunes backups.
        if crate::dry_run::active() {
            return Ok(BackupEntry {
                id,
                series: series.to_string(),
                path,
                size: bytes.len() as u64,
                created_at: chrono::Utc::now().timestamp(),
                pinned: false,
            });
        }
        let stored = if self.encrypted {
            sealed::key()?.seal(&bytes, self.aad(&id).as_bytes())?
        } else {
            bytes
        };
        crate::config::atomic_write_with_mode(&path, &stored, 0o600)?;
        self.prune_series(series, ext, retain);
        if self.encrypted {
            self.encrypt_legacy_once();
        }
        self.entry(&id, series)
            .ok_or_else(|| AppError::Message(format!("backup {} vanished", path.display())))
    }

    /// Associated data of an encrypted backup: the namespace and the file
    /// name, so encrypted files cannot be swapped.
    fn aad(&self, id: &str) -> String {
        format!("cc-switch-backup\0{}\0{id}", self.namespace)
    }

    /// Plain content of a stored backup file.
    fn decode(&self, id: &str, bytes: Vec<u8>) -> Result<Vec<u8>, AppError> {
        if !sealed::is_sealed(&bytes) {
            // Written before encryption existed (or a plain namespace).
            return Ok(bytes);
        }
        sealed::key()?
            .open(&bytes, self.aad(id).as_bytes())
            .ok_or_else(|| sealed::undecryptable(id))
    }

    fn encrypt_legacy_once(&self) {
        let first = MIGRATED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(self.dir.clone());
        if first {
            match self.encrypt_legacy() {
                Ok(0) => {}
                Ok(n) => log::info!("Encrypted {n} plaintext {} backup(s)", self.namespace),
                Err(err) => log::warn!(
                    "Failed to encrypt plaintext {} backups: {err}",
                    self.namespace
                ),
            }
        }
    }

    /// Re-encrypts every plaintext backup of an encrypted namespace in place
    /// (same name, same modification time, so listing order and pruning are
    /// unchanged). Returns how many were converted. No-op for plain
    /// namespaces; the key is only loaded when there is something to do.
    pub fn encrypt_legacy(&self) -> Result<usize, AppError> {
        if !self.encrypted || crate::dry_run::active() {
            return Ok(0);
        }
        let Ok(read) = fs::read_dir(&self.dir) else {
            return Ok(0);
        };
        let mut converted = 0;
        for entry in read.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let path = entry.path();
            if name == PINS_FILE || name.starts_with('.') || !path.is_file() {
                continue;
            }
            let bytes = fs::read(&path).map_err(|e| AppError::io(&path, e))?;
            if sealed::is_sealed(&bytes) {
                continue;
            }
            let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
            let sealed_bytes = sealed::key()?.seal(&bytes, self.aad(&name).as_bytes())?;
            crate::config::atomic_write_with_mode(&path, &sealed_bytes, 0o600)?;
            if let Some(modified) = modified {
                if let Ok(file) = fs::File::options().write(true).open(&path) {
                    let _ = file.set_modified(modified);
                }
            }
            converted += 1;
        }
        Ok(converted)
    }

    fn entry(&self, id: &str, series: &str) -> Option<BackupEntry> {
        let path = self.dir.join(id);
        let meta = fs::metadata(&path).ok()?;
        let created_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or_default();
        Some(BackupEntry {
            id: id.to_string(),
            series: series.to_string(),
            path,
            size: meta.len(),
            created_at,
            pinned: self.pins().contains(id),
        })
    }

    /// Backups of `series` with extension `ext`, oldest first.
    fn series_entries(&self, series: &str, exts: &[&str]) -> Vec<BackupEntry> {
        let Ok(read) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut entries: Vec<BackupEntry> = read
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| {
                name.starts_with(series)
                    && exts
                        .iter()
                        .any(|ext| name.len() > series.len() && name.ends_with(&format!(".{ext}")))
            })
            .filter_map(|name| self.entry(&name, series))
            .collect();
        entries.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        entries
    }

    /// Every backup of `series`, newest first.
    pub fn list(&self, series: &str, ext: &str) -> Vec<BackupEntry> {
        let mut entries = self.series_entries(series, &[ext]);
        entries.reverse();
        entries
    }

    /// Deletes the oldest unpinned backups of a series beyond `retain`.
    pub(crate) fn prune_series(&self, series: &str, ext: &str, retain: usize) {
        self.prune_series_exts(series, &[ext], retain);
    }

    pub(crate) fn prune_series_exts(&self, series: &str, exts: &[&str], retain: usize) {
        let retain = retain.max(1);
        let unpinned: Vec<BackupEntry> = self
            .series_entries(series, exts)
            .into_iter()
            .filter(|e| !e.pinned)
            .collect();
        if unpinned.len() <= retain {
            return;
        }
        let excess = unpinned.len() - retain;
        for entry in unpinned.into_iter().take(excess) {
            if let Err(err) = fs::remove_file(&entry.path) {
                log::warn!(
                    "Failed to prune {} backup {}: {err}",
                    self.namespace,
                    entry.path.display()
                );
            }
        }
    }

    fn checked_path(&self, id: &str) -> Result<PathBuf, AppError> {
        let valid = !id.is_empty()
            && id != PINS_FILE
            && !id.contains(['/', '\\'])
            && !id.starts_with('.')
            && Path::new(id).file_name().and_then(|n| n.to_str()) == Some(id);
        if !valid {
            return Err(AppError::InvalidInput(format!("invalid backup id: {id}")));
        }
        let path = self.dir.join(id);
        if !path.is_file() {
            return Err(AppError::Message(format!(
                "backup {id} not found in {}",
                self.namespace
            )));
        }
        Ok(path)
    }

    /// Copies backup `id` over `target` (atomic replace, keeps a symlinked
    /// target a symlink).
    pub fn restore(&self, id: &str, target: &Path) -> Result<(), AppError> {
        let bytes = self.read(id)?;
        crate::config::atomic_write(target, &bytes)
    }

    /// Deletes backup `id` (and its pin).
    pub fn remove(&self, id: &str) -> Result<(), AppError> {
        let path = self.checked_path(id)?;
        fs::remove_file(&path).map_err(|e| AppError::io(&path, e))?;
        if self.pins().contains(id) {
            self.set_pinned_unchecked(id, false)?;
        }
        Ok(())
    }

    /// Stores `bytes` as backup `id`, encrypted with this device's key when
    /// the namespace is encrypted. Used to bring back the backups of a full
    /// export (CCS-1318); an existing backup of that name is left alone and
    /// `false` returned.
    pub(crate) fn put_exact(&self, id: &str, bytes: &[u8]) -> Result<bool, AppError> {
        let valid = !id.is_empty()
            && id != PINS_FILE
            && !id.starts_with('.')
            && Path::new(id).file_name().and_then(|n| n.to_str()) == Some(id);
        if !valid {
            return Err(AppError::InvalidInput(format!("invalid backup id: {id}")));
        }
        let path = self.dir.join(id);
        if path.exists() {
            return Ok(false);
        }
        crate::database::private_fs::create_private_dir_all(&self.dir)?;
        let stored = if self.encrypted {
            sealed::key()?.seal(bytes, self.aad(id).as_bytes())?
        } else {
            bytes.to_vec()
        };
        crate::config::atomic_write_with_mode(&path, &stored, 0o600)?;
        Ok(true)
    }

    /// Reads backup `id` (decrypted).
    pub fn read(&self, id: &str) -> Result<Vec<u8>, AppError> {
        let path = self.checked_path(id)?;
        let bytes = fs::read(&path).map_err(|e| AppError::io(&path, e))?;
        self.decode(id, bytes)
    }

    fn pins(&self) -> BTreeSet<String> {
        fs::read_to_string(self.dir.join(PINS_FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Pins (never pruned) or unpins backup `id`.
    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<(), AppError> {
        self.checked_path(id)?;
        self.set_pinned_unchecked(id, pinned)
    }

    fn set_pinned_unchecked(&self, id: &str, pinned: bool) -> Result<(), AppError> {
        let mut pins = self.pins();
        let changed = if pinned {
            pins.insert(id.to_string())
        } else {
            pins.remove(id)
        };
        if !changed {
            return Ok(());
        }
        // Drop pins of backups that no longer exist.
        pins.retain(|p| self.dir.join(p).is_file());
        let json = serde_json::to_string_pretty(&pins)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        crate::config::atomic_write_with_mode(&self.dir.join(PINS_FILE), json.as_bytes(), 0o600)
    }
}

/// The one retention setting (Settings → backups), shared by every namespace.
pub fn retain_count() -> usize {
    crate::settings::effective_backup_retain_count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, BackupStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = BackupStore::at("test", dir.path().join("ns"));
        (dir, store)
    }

    #[test]
    fn save_is_private_unique_and_listed_newest_first() {
        let (_tmp, store) = store();
        let a = store
            .save_with_retain("settings.json.", "bak", b"a", 10)
            .unwrap();
        let b = store
            .save_with_retain("settings.json.", "bak", b"b", 10)
            .unwrap();
        assert_ne!(a.id, b.id);
        assert!(a.id.starts_with("settings.json.") && a.id.ends_with(".bak"));
        let listed = store.list("settings.json.", "bak");
        assert_eq!(listed.len(), 2);
        assert_eq!(store.read(&listed[0].id).unwrap(), b"b");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&a.path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            let dir_mode = fs::metadata(store.dir()).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
        }
    }

    #[test]
    fn retention_is_per_series_and_skips_pinned() {
        let (_tmp, store) = store();
        let first = store
            .save_with_retain("config.toml.", "bak", b"0", 100)
            .unwrap();
        store.set_pinned(&first.id, true).unwrap();
        for i in 1..6 {
            store
                .save_with_retain("config.toml.", "bak", format!("{i}").as_bytes(), 100)
                .unwrap();
        }
        store
            .save_with_retain("auth.json.", "bak", b"x", 100)
            .unwrap();
        store.prune_series("config.toml.", "bak", 2);

        let left = store.list("config.toml.", "bak");
        let contents: Vec<Vec<u8>> = left.iter().map(|e| store.read(&e.id).unwrap()).collect();
        assert_eq!(contents, vec![b"5".to_vec(), b"4".to_vec(), b"0".to_vec()]);
        assert!(left.iter().any(|e| e.pinned && e.id == first.id));
        assert_eq!(
            store.list("auth.json.", "bak").len(),
            1,
            "other series kept"
        );

        store.set_pinned(&first.id, false).unwrap();
        store.prune_series("config.toml.", "bak", 2);
        assert_eq!(store.list("config.toml.", "bak").len(), 2);
    }

    #[test]
    fn restore_copies_back_and_rejects_bad_ids() {
        let (tmp, store) = store();
        let entry = store
            .save_with_retain("hermes_", "yaml", b"old: 1\n", 10)
            .unwrap();
        let target = tmp.path().join("config.yaml");
        fs::write(&target, "new: 2\n").unwrap();
        store.restore(&entry.id, &target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "old: 1\n");

        for bad in ["", "../x", "a/b", PINS_FILE, ".hidden", "missing.yaml"] {
            assert!(store.restore(bad, &target).is_err(), "{bad}");
        }
    }

    fn files_containing(dir: &Path, needle: &[u8]) -> Vec<PathBuf> {
        let mut hits = Vec::new();
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                hits.extend(files_containing(&path, needle));
            } else if fs::read(&path)
                .unwrap()
                .windows(needle.len())
                .any(|w| w == needle)
            {
                hits.push(path);
            }
        }
        hits
    }

    /// CCS-907: encrypted namespaces never hold plaintext; reads and
    /// restores return the exact bytes.
    #[test]
    fn encrypted_store_round_trips_without_plaintext_on_disk() {
        let (tmp, store) = store();
        let store = store.encrypted();
        let secret = b"{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"sk-planted-907-key\"}}\r\n\x00";
        let entry = store
            .save_with_retain("settings.json.", "bak", secret, 10)
            .unwrap();
        assert!(files_containing(store.dir(), b"sk-planted-907-key").is_empty());
        assert!(sealed::is_sealed(&fs::read(&entry.path).unwrap()));
        assert_eq!(store.read(&entry.id).unwrap(), secret);
        let target = tmp.path().join("settings.json");
        store.restore(&entry.id, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), secret);

        // A file moved to another name does not decrypt (bound to its id).
        let moved = store.dir().join("settings.json.moved.bak");
        fs::copy(&entry.path, &moved).unwrap();
        assert!(store.read("settings.json.moved.bak").is_err());
    }

    /// CCS-907: plaintext backups of older versions stay readable and are
    /// encrypted in place (same name and time) on the next write.
    #[test]
    fn legacy_plaintext_backups_are_read_and_migrated() {
        let (_tmp, plain) = store();
        let old = plain
            .save_with_retain(
                "auth.json.",
                "bak",
                b"{\"OPENAI_API_KEY\":\"sk-legacy-plain-1\"}",
                10,
            )
            .unwrap();
        let mtime = fs::metadata(&old.path).unwrap().modified().unwrap();
        let store = plain.clone().encrypted();
        assert_eq!(
            store.read(&old.id).unwrap(),
            b"{\"OPENAI_API_KEY\":\"sk-legacy-plain-1\"}"
        );

        assert_eq!(store.encrypt_legacy().unwrap(), 1);
        assert!(files_containing(store.dir(), b"sk-legacy-plain-1").is_empty());
        assert_eq!(fs::metadata(&old.path).unwrap().modified().unwrap(), mtime);
        assert_eq!(
            store.read(&old.id).unwrap(),
            b"{\"OPENAI_API_KEY\":\"sk-legacy-plain-1\"}"
        );
        assert_eq!(store.encrypt_legacy().unwrap(), 0, "idempotent");
        // Pins stay a readable list.
        store.set_pinned(&old.id, true).unwrap();
        assert_eq!(store.encrypt_legacy().unwrap(), 0);
        assert!(store.list("auth.json.", "bak")[0].pinned);
    }
}
