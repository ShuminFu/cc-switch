//! One trust store for minisign keys (CCS-1204).
//!
//! Team bundles (CCS-723) and preset packs (CCS-735) are both signed with
//! minisign. The keys the user trusts live in one file,
//! `~/.cc-switch/trusted-keys.json` (0600, atomic writes), each with the
//! purposes it is trusted for (`bundle`, `pack`). Removing a key revokes it
//! for every purpose. Key ids and signature checks go through this module
//! only, so bundles and packs agree on what a key id is and how a signature
//! verifies.
//!
//! Older versions kept pack keys in `packs/trusted-keys.json` and bundle
//! keys in `settings.json` (`trustedBundleKeys`); both are folded into the
//! store the first time it is read.

use std::path::PathBuf;
use std::sync::Mutex;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

const STORE_FILE: &str = "trusted-keys.json";
const LEGACY_PACK_FILE: &str = "trusted-keys.json";

/// What a key is trusted to sign.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "TrustPurpose"))]
#[serde(rename_all = "camelCase")]
pub enum KeyPurpose {
    /// Signed team bundles.
    Bundle,
    /// Preset / usage-script packs.
    Pack,
}

/// A key in the trust store.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TrustedSigningKey {
    pub name: String,
    pub key_id: String,
    /// minisign public key line (base64).
    pub public_key: String,
    pub purposes: Vec<KeyPurpose>,
    /// CC Switch's own release key (packs); it cannot be removed.
    #[serde(default)]
    pub builtin: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoreFile {
    #[serde(default)]
    keys: Vec<TrustedSigningKey>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::InvalidInput(msg.into())
}

/// The key line of a minisign public key given as the key line, the `.pub`
/// file text, or that text base64-encoded.
pub fn key_line(encoded: &str) -> Option<String> {
    let text = STANDARD
        .decode(encoded.trim())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| encoded.to_string());
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))
        .map(str::to_string)
}

/// minisign key id (hex, as `minisign` prints it).
pub fn key_id(encoded: &str) -> Option<String> {
    let raw = STANDARD.decode(key_line(encoded)?).ok()?;
    if raw.len() != 42 || &raw[..2] != b"Ed" {
        return None;
    }
    let mut id = [0u8; 8];
    id.copy_from_slice(&raw[2..10]);
    Some(format!("{:016X}", u64::from_le_bytes(id)))
}

pub fn parse_public_key(encoded: &str) -> Result<PublicKey, AppError> {
    let line = key_line(encoded).ok_or_else(|| invalid("Empty minisign public key"))?;
    PublicKey::from_base64(&line).map_err(|e| invalid(format!("Invalid minisign public key: {e}")))
}

/// The one minisign verification path: `signature` (text form) over `data`
/// by `public_key`. The trusted comment is authenticated too; legacy
/// signature formats are refused.
pub fn verify_signature(public_key: &str, data: &[u8], signature: &str) -> Result<(), String> {
    let pk = parse_public_key(public_key).map_err(|e| e.to_string())?;
    let sig = Signature::decode(signature).map_err(|e| e.to_string())?;
    pk.verify(data, &sig, false).map_err(|e| e.to_string())
}

fn store_path() -> PathBuf {
    crate::config::get_app_config_dir().join(STORE_FILE)
}

fn legacy_pack_path() -> PathBuf {
    crate::config::get_app_config_dir()
        .join("packs")
        .join(LEGACY_PACK_FILE)
}

fn read_store() -> Option<Vec<TrustedSigningKey>> {
    let bytes = std::fs::read(store_path()).ok()?;
    match serde_json::from_slice::<StoreFile>(&bytes) {
        Ok(file) => Some(file.keys),
        Err(e) => {
            log::warn!("trusted-keys.json does not parse ({e}); treating it as empty");
            Some(Vec::new())
        }
    }
}

fn write_store(keys: &[TrustedSigningKey]) -> Result<(), AppError> {
    let path = store_path();
    // A preview (CCS-1303) captures the write below; it creates no directory.
    if let Some(parent) = path.parent().filter(|_| !crate::dry_run::active()) {
        crate::database::private_fs::create_private_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&StoreFile {
        keys: keys.to_vec(),
    })
    .map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write_with_mode(&path, &bytes, 0o600)
}

fn upsert(keys: &mut Vec<TrustedSigningKey>, name: &str, public_key: &str, purpose: KeyPurpose) {
    let Some(id) = key_id(public_key) else {
        return;
    };
    let line = key_line(public_key).unwrap_or_else(|| public_key.trim().to_string());
    match keys.iter_mut().find(|k| k.key_id == id) {
        Some(existing) => {
            if !existing.purposes.contains(&purpose) {
                existing.purposes.push(purpose);
                existing.purposes.sort();
            }
            if !name.trim().is_empty() {
                existing.name = name.trim().to_string();
            }
        }
        None => keys.push(TrustedSigningKey {
            name: name.trim().to_string(),
            key_id: id,
            public_key: line,
            purposes: vec![purpose],
            builtin: false,
        }),
    }
}

/// Keys of the older per-feature stores.
fn legacy_keys() -> Vec<TrustedSigningKey> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct LegacyPackKey {
        name: String,
        public_key: String,
    }
    let mut keys = Vec::new();
    let packs: Vec<LegacyPackKey> = std::fs::read(legacy_pack_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    for key in packs {
        upsert(&mut keys, &key.name, &key.public_key, KeyPurpose::Pack);
    }
    for key in crate::settings::get_settings().trusted_bundle_keys {
        upsert(&mut keys, "", &key.public_key, KeyPurpose::Bundle);
    }
    for key in &mut keys {
        if key.name.is_empty() {
            key.name = key.key_id.clone();
        }
    }
    keys
}

/// Loads the store, folding in the legacy stores the first time.
fn load_locked() -> Vec<TrustedSigningKey> {
    if let Some(keys) = read_store() {
        return keys;
    }
    let keys = legacy_keys();
    if keys.is_empty() {
        return keys;
    }
    if crate::dry_run::active() {
        return keys;
    }
    match write_store(&keys) {
        Ok(()) => {
            let _ = std::fs::remove_file(legacy_pack_path());
            if let Err(e) = crate::settings::set_trusted_bundle_keys(Vec::new()) {
                log::warn!("Failed to clear the legacy trusted bundle keys: {e}");
            }
        }
        Err(e) => log::warn!("Failed to migrate trusted keys: {e}"),
    }
    keys
}

fn guard() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Every trusted key, for both purposes.
pub fn list() -> Vec<TrustedSigningKey> {
    let _guard = guard();
    load_locked()
}

/// Keys trusted for `purpose`.
pub fn list_for(purpose: KeyPurpose) -> Vec<TrustedSigningKey> {
    list()
        .into_iter()
        .filter(|k| k.purposes.contains(&purpose))
        .collect()
}

/// Whether `public_key` is trusted for `purpose`.
pub fn is_trusted(public_key: &str, purpose: KeyPurpose) -> bool {
    let Some(id) = key_id(public_key) else {
        return false;
    };
    list_for(purpose).iter().any(|k| k.key_id == id)
}

/// Trusts `public_key` for `purpose` (a key already trusted for the other
/// purpose gains this one). Returns the updated store.
pub fn add(
    name: &str,
    public_key: &str,
    purpose: KeyPurpose,
) -> Result<Vec<TrustedSigningKey>, AppError> {
    parse_public_key(public_key)?;
    if key_id(public_key).is_none() {
        return Err(invalid("Invalid minisign public key"));
    }
    let _guard = guard();
    let mut keys = load_locked();
    upsert(&mut keys, name, public_key, purpose);
    if let Some(key) = keys.iter_mut().find(|k| k.name.is_empty()) {
        key.name = key.key_id.clone();
    }
    write_store(&keys)?;
    Ok(keys)
}

/// Removes a key: it is no longer trusted for any purpose. Returns whether
/// the key was in the store.
pub fn remove(key_id: &str) -> Result<bool, AppError> {
    let _guard = guard();
    let mut keys = load_locked();
    let before = keys.len();
    keys.retain(|k| !k.key_id.eq_ignore_ascii_case(key_id));
    if keys.len() == before {
        return Ok(false);
    }
    write_store(&keys)?;
    Ok(true)
}

/// Raw store file, for the full export (CCS-1318).
pub(crate) fn export_file() -> Option<Vec<u8>> {
    let _guard = guard();
    let keys = load_locked();
    serde_json::to_vec_pretty(&StoreFile { keys }).ok()
}

/// Merges keys of a full export into the store (CCS-1318).
pub(crate) fn import_file(bytes: &[u8]) -> Result<usize, AppError> {
    let incoming: StoreFile =
        serde_json::from_slice(bytes).map_err(|e| invalid(format!("trusted keys: {e}")))?;
    let _guard = guard();
    let mut keys = load_locked();
    let mut added = 0;
    for key in incoming.keys {
        if key_id(&key.public_key).as_deref() != Some(key.key_id.as_str()) {
            continue;
        }
        if !keys.iter().any(|k| k.key_id == key.key_id) {
            added += 1;
        }
        for purpose in key.purposes {
            upsert(&mut keys, &key.name, &key.public_key, purpose);
        }
    }
    write_store(&keys)?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public_key() -> String {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        pair.pk.to_base64()
    }

    fn with_home<T>(f: impl FnOnce(&std::path::Path) -> T) -> T {
        let home = tempfile::tempdir().unwrap();
        let old = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let out = f(home.path());
        match old {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        out
    }

    #[test]
    #[serial_test::serial]
    fn one_key_trusted_for_both_purposes_is_revoked_for_both() {
        with_home(|_| {
            let pk = public_key();
            add("Acme", &pk, KeyPurpose::Pack).unwrap();
            assert!(is_trusted(&pk, KeyPurpose::Pack));
            assert!(!is_trusted(&pk, KeyPurpose::Bundle));
            let keys = add("Acme", &pk, KeyPurpose::Bundle).unwrap();
            assert_eq!(keys.len(), 1, "one entry per key");
            assert_eq!(keys[0].purposes, vec![KeyPurpose::Bundle, KeyPurpose::Pack]);
            assert!(remove(&keys[0].key_id).unwrap());
            assert!(!is_trusted(&pk, KeyPurpose::Pack));
            assert!(!is_trusted(&pk, KeyPurpose::Bundle));
            assert!(list().is_empty());
        });
    }

    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn store_is_private() {
        with_home(|_| {
            add("Acme", &public_key(), KeyPurpose::Bundle).unwrap();
            assert_eq!(
                crate::database::private_fs::mode_of(&store_path()) & 0o777,
                0o600
            );
        });
    }

    #[test]
    #[serial_test::serial]
    fn legacy_pack_keys_are_migrated() {
        with_home(|_| {
            let pk = public_key();
            let legacy = legacy_pack_path();
            std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
            std::fs::write(
                &legacy,
                serde_json::json!([{ "name": "Old vendor", "publicKey": pk }]).to_string(),
            )
            .unwrap();
            let keys = list();
            assert_eq!(keys.len(), 1);
            assert_eq!(keys[0].name, "Old vendor");
            assert_eq!(keys[0].purposes, vec![KeyPurpose::Pack]);
            assert!(!legacy.exists(), "legacy file folded into the store");
            assert!(store_path().exists());
        });
    }

    #[test]
    fn signatures_verify_through_the_shared_path() {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let data = b"payload";
        let sig = minisign::sign(
            Some(&pair.pk),
            &pair.sk,
            std::io::Cursor::new(&data[..]),
            Some("trusted"),
            None,
        )
        .unwrap()
        .into_string();
        let pk = pair.pk.to_base64();
        assert!(verify_signature(&pk, data, &sig).is_ok());
        assert!(verify_signature(&pk, b"tampered", &sig).is_err());
        assert_eq!(
            key_id(&pk).unwrap(),
            pair.pk
                .keynum()
                .iter()
                .rev()
                .map(|b| format!("{b:02X}"))
                .collect::<String>()
        );
    }
}
