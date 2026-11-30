//! OS keychain storage for CC Switch's own credentials (FEAT-01).
//!
//! WebDAV passwords, S3 secret keys and the sync encryption passphrase are
//! kept in the platform credential store (macOS Keychain, Windows Credential
//! Manager, Secret Service on Linux) instead of `settings.json`. When no
//! credential store is available (headless Linux, CI, sandboxed builds) the
//! value stays in `settings.json` (0600) exactly as before.
//!
//! Provider API keys are kept in an encrypted vault whose master key is stored
//! here (see `secret_vault`).

const SERVICE: &str = "cc-switch";

/// Names of the secrets managed here.
pub const WEBDAV_PASSWORD: &str = "webdav-password";
pub const S3_SECRET_ACCESS_KEY: &str = "s3-secret-access-key";
pub const SYNC_PASSPHRASE: &str = "sync-encryption-passphrase";
/// FEAT-01: master key of the provider-secret vault (hex).
pub const PROVIDER_VAULT_KEY: &str = "provider-vault-key";

fn keychain_disabled() -> bool {
    cfg!(any(test, feature = "test-hooks"))
        || std::env::var("CC_SWITCH_DISABLE_KEYCHAIN")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
}

/// Run a keychain operation on a dedicated OS thread.
///
/// Some credential-store backends block on their own async runtime; doing that
/// from inside a tokio worker would panic ("cannot start a runtime from within
/// a runtime"). A plain thread has no runtime context.
fn off_runtime<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::Builder::new()
        .name("cc-switch-keychain".to_string())
        .spawn(f)
        .ok()?
        .join()
        .ok()
}

/// Store a secret. Returns `true` when it is now held by the OS keychain (so
/// the caller may blank it in the settings file).
pub fn store(name: &'static str, value: &str) -> bool {
    if keychain_disabled() {
        return false;
    }
    let value = value.to_string();
    off_runtime(move || {
        let entry = keyring::Entry::new(SERVICE, name).map_err(|e| e.to_string())?;
        entry.set_password(&value).map_err(|e| e.to_string())?;
        // Read back to make sure the store actually persisted it.
        match entry.get_password() {
            Ok(v) if v == value => Ok(()),
            Ok(_) => Err("read-back mismatch".to_string()),
            Err(e) => Err(e.to_string()),
        }
    })
    .map(|r| match r {
        Ok(()) => true,
        Err(e) => {
            log::warn!("[SecretStore] 无法写入系统凭据存储（{name}），将保留在 settings.json: {e}");
            false
        }
    })
    .unwrap_or(false)
}

/// Load a secret from the keychain (None if absent or unavailable).
pub fn load(name: &'static str) -> Option<String> {
    if keychain_disabled() {
        return None;
    }
    off_runtime(move || {
        keyring::Entry::new(SERVICE, name)
            .and_then(|e| e.get_password())
            .ok()
    })
    .flatten()
    .filter(|v| !v.is_empty())
}

/// Remove a secret from the keychain (missing entries are fine).
pub fn delete(name: &'static str) {
    if keychain_disabled() {
        return;
    }
    let _ = off_runtime(move || {
        if let Ok(entry) = keyring::Entry::new(SERVICE, name) {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(e) => log::debug!("[SecretStore] 删除凭据 {name} 失败: {e}"),
            }
        }
    });
}

/// Persist `value` for `name` and return what should be written to the
/// settings file: an empty string when the keychain holds it, otherwise the
/// value itself (fallback).
pub fn externalize(name: &'static str, value: &str) -> String {
    if value.is_empty() {
        delete(name);
        return String::new();
    }
    if store(name, value) {
        String::new()
    } else {
        value.to_string()
    }
}

/// Fill a field loaded from the settings file: keep a non-empty file value
/// (legacy / fallback), otherwise look it up in the keychain.
pub fn internalize(name: &'static str, file_value: &str) -> String {
    if !file_value.is_empty() {
        return file_value.to_string();
    }
    load(name).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_file_value_when_keychain_disabled() {
        assert_eq!(externalize(WEBDAV_PASSWORD, "pw"), "pw");
        assert_eq!(internalize(WEBDAV_PASSWORD, "pw"), "pw");
        assert_eq!(externalize(WEBDAV_PASSWORD, ""), "");
        assert_eq!(internalize(WEBDAV_PASSWORD, ""), "");
    }
}
