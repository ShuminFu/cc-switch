//! OS keychain backend for [`SecureTokenStore`] (CCS-304).
//!
//! macOS Keychain, Windows Credential Manager and the Secret Service on Linux
//! (via the `keyring` crate). When no keychain is reachable (headless Linux,
//! Flatpak without portal, CI) everything transparently falls back to the
//! 0600 file store.
//!
//! [`KeychainWithFileFallback`] keeps at most one copy of a secret: the file
//! exists only while the keychain could not take the value (e.g. a value too
//! large for Windows Credential Manager), and every successful keychain write
//! removes the plaintext file. Opening a store therefore performs the
//! one-time migration of existing token files into the keychain.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use super::token_store::{FileTokenStore, SecureTokenStore};

/// Keychain service name for every cc-switch secret.
pub const KEYCHAIN_SERVICE: &str = "cc-switch";

/// Environment variable that forces the file backend.
pub const DISABLE_KEYCHAIN_ENV: &str = "CC_SWITCH_DISABLE_KEYCHAIN";

/// A single keychain entry (`service`, `account`).
pub struct KeychainTokenStore {
    account: String,
}

impl KeychainTokenStore {
    pub fn new(account: impl Into<String>) -> Self {
        Self {
            account: account.into(),
        }
    }

    fn entry(&self) -> io::Result<keyring::Entry> {
        keyring::Entry::new(KEYCHAIN_SERVICE, &self.account).map_err(to_io)
    }
}

fn to_io(e: keyring::Error) -> io::Error {
    io::Error::other(e.to_string())
}

impl SecureTokenStore for KeychainTokenStore {
    fn backend(&self) -> &'static str {
        "keychain"
    }

    fn load(&self) -> io::Result<Option<String>> {
        match self.entry()?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(to_io(e)),
        }
    }

    fn save(&self, content: &str) -> io::Result<()> {
        self.entry()?.set_password(content).map_err(to_io)
    }

    fn delete(&self) -> io::Result<()> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(to_io(e)),
        }
    }
}

/// Keychain-first store that falls back to a 0600 file per operation.
pub struct KeychainWithFileFallback<K: SecureTokenStore> {
    keychain: K,
    file: FileTokenStore,
}

impl<K: SecureTokenStore> KeychainWithFileFallback<K> {
    pub fn new(keychain: K, file: FileTokenStore) -> Self {
        Self { keychain, file }
    }

    /// Move an existing plaintext file into the keychain (one-time
    /// migration). Returns whether the file was migrated.
    pub fn migrate_file(&self) -> io::Result<bool> {
        let Some(content) = self.file.load()? else {
            return Ok(false);
        };
        self.keychain.save(&content)?;
        // Verify before deleting the only other copy.
        if self.keychain.load()?.as_deref() != Some(content.as_str()) {
            return Err(io::Error::other("keychain read-back mismatch"));
        }
        self.file.delete()?;
        Ok(true)
    }
}

impl<K: SecureTokenStore> SecureTokenStore for KeychainWithFileFallback<K> {
    fn backend(&self) -> &'static str {
        if self.file.path().exists() {
            "file"
        } else {
            "keychain"
        }
    }

    fn load(&self) -> io::Result<Option<String>> {
        // A fallback file is only ever written when the keychain refused the
        // value, so when present it is the authoritative copy.
        if let Some(content) = self.file.load()? {
            return Ok(Some(content));
        }
        match self.keychain.load() {
            Ok(value) => Ok(value),
            Err(e) => {
                log::warn!("[auth] keychain read failed, no file fallback present: {e}");
                Err(e)
            }
        }
    }

    fn save(&self, content: &str) -> io::Result<()> {
        match self.keychain.save(content) {
            Ok(()) => {
                // Never leave a plaintext copy next to the keychain entry.
                self.file.delete()
            }
            Err(e) => {
                log::warn!("[auth] keychain write failed, falling back to file: {e}");
                self.file.save(content)?;
                let _ = self.keychain.delete();
                Ok(())
            }
        }
    }

    fn delete(&self) -> io::Result<()> {
        let keychain = self.keychain.delete();
        self.file.delete()?;
        if let Err(e) = keychain {
            log::warn!("[auth] failed to delete keychain entry: {e}");
        }
        Ok(())
    }
}

/// Whether the platform keychain is usable. Probed once (with a timeout so a
/// hung D-Bus cannot block start-up); always false in unit tests or when
/// `CC_SWITCH_DISABLE_KEYCHAIN` is set.
pub fn keychain_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        if cfg!(test) || std::env::var_os(DISABLE_KEYCHAIN_ENV).is_some() {
            return false;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let probe = KeychainTokenStore::new("__cc_switch_probe__");
            let _ = tx.send(probe.load().is_ok());
        });
        let available = rx.recv_timeout(Duration::from_secs(3)).unwrap_or(false);
        if available {
            log::info!("[auth] OS keychain available; secrets are stored in the keychain");
        } else {
            log::info!("[auth] OS keychain unavailable; using 0600 files for secrets");
        }
        available
    })
}

/// Open the secret store for `account`, migrating `file_path` into the
/// keychain when possible. Falls back to the plain file store otherwise.
pub fn open_secret_store(account: &str, file_path: PathBuf) -> Arc<dyn SecureTokenStore> {
    let file = FileTokenStore::new(file_path);
    if !keychain_available() {
        return Arc::new(file);
    }
    let store = KeychainWithFileFallback::new(KeychainTokenStore::new(account), file);
    match store.migrate_file() {
        Ok(true) => log::info!("[auth] migrated {account} secrets into the OS keychain"),
        Ok(false) => {}
        Err(e) => log::warn!("[auth] could not migrate {account} into the keychain: {e}"),
    }
    log::debug!("[auth] {account} secrets stored in: {}", store.backend());
    Arc::new(store)
}

/// Name of the secret backend currently in use (for the settings UI).
pub fn secret_backend_name() -> &'static str {
    if keychain_available() {
        "keychain"
    } else {
        "file"
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    /// In-memory keychain double; `fail` simulates an unavailable keychain or
    /// a value rejected by it.
    #[derive(Default)]
    pub(crate) struct MockKeychain {
        pub value: Mutex<Option<String>>,
        pub fail: std::sync::atomic::AtomicBool,
    }

    impl SecureTokenStore for MockKeychain {
        fn backend(&self) -> &'static str {
            "keychain"
        }
        fn load(&self) -> io::Result<Option<String>> {
            if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(io::Error::other("unavailable"));
            }
            Ok(self.value.lock().unwrap().clone())
        }
        fn save(&self, content: &str) -> io::Result<()> {
            if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(io::Error::other("unavailable"));
            }
            *self.value.lock().unwrap() = Some(content.to_string());
            Ok(())
        }
        fn delete(&self) -> io::Result<()> {
            *self.value.lock().unwrap() = None;
            Ok(())
        }
    }

    #[test]
    fn migration_moves_plaintext_file_into_keychain() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copilot_auth.json");
        std::fs::write(&path, "{\"token\":\"gho_x\"}").unwrap();
        let store =
            KeychainWithFileFallback::new(MockKeychain::default(), FileTokenStore::new(&path));

        assert!(store.migrate_file().unwrap());
        assert!(
            !path.exists(),
            "plaintext file must be removed after migration"
        );
        assert_eq!(
            store.load().unwrap().as_deref(),
            Some("{\"token\":\"gho_x\"}")
        );
        assert_eq!(store.backend(), "keychain");
        // Idempotent.
        assert!(!store.migrate_file().unwrap());
    }

    #[test]
    fn failed_migration_keeps_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.json");
        std::fs::write(&path, "secret").unwrap();
        let keychain = MockKeychain::default();
        keychain
            .fail
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let store = KeychainWithFileFallback::new(keychain, FileTokenStore::new(&path));
        assert!(store.migrate_file().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "secret");
        assert_eq!(store.load().unwrap().as_deref(), Some("secret"));
    }

    #[test]
    fn save_falls_back_to_file_and_recovers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.json");
        let store =
            KeychainWithFileFallback::new(MockKeychain::default(), FileTokenStore::new(&path));

        store
            .keychain
            .fail
            .store(true, std::sync::atomic::Ordering::SeqCst);
        store.save("v1").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "v1");
        assert_eq!(store.load().unwrap().as_deref(), Some("v1"));
        assert_eq!(store.backend(), "file");

        // Keychain comes back: next save moves the value and removes the file.
        store
            .keychain
            .fail
            .store(false, std::sync::atomic::Ordering::SeqCst);
        store.save("v2").unwrap();
        assert!(!path.exists());
        assert_eq!(store.load().unwrap().as_deref(), Some("v2"));

        store.delete().unwrap();
        assert_eq!(store.load().unwrap(), None);
    }

    /// Manual check against the real platform keychain:
    /// `cargo test real_keychain_probe -- --ignored`. On a headless Linux box
    /// without a Secret Service this must return an error quickly (and the
    /// app then falls back to files), not hang or panic.
    #[test]
    #[ignore]
    fn real_keychain_probe() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(KeychainTokenStore::new("__cc_switch_probe__").load());
        });
        let result = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("probe must not hang");
        eprintln!("keychain probe result: {result:?}");
    }

    #[test]
    fn keychain_is_never_used_in_unit_tests() {
        assert!(!keychain_available());
        let dir = tempfile::tempdir().unwrap();
        let store = open_secret_store("unit-test", dir.path().join("s.json"));
        assert_eq!(store.backend(), "file");
        store.save("x").unwrap();
        assert!(dir.path().join("s.json").exists());
    }
}
