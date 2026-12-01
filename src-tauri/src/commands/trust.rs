//! The one trust store for team bundles and preset packs (CCS-1204).

use crate::trust::{self, KeyPurpose, TrustedSigningKey};

/// Every trusted key with its purposes, built-in pack keys first.
#[tauri::command]
pub fn list_trusted_keys() -> Vec<TrustedSigningKey> {
    trust_view(trust::list())
}

fn trust_view(stored: Vec<TrustedSigningKey>) -> Vec<TrustedSigningKey> {
    let mut keys: Vec<TrustedSigningKey> = crate::packs::vendor_keys(&[])
        .into_iter()
        .filter(|k| k.builtin)
        .map(|k| TrustedSigningKey {
            name: k.name,
            key_id: k.key_id,
            public_key: k.public_key,
            purposes: vec![KeyPurpose::Pack],
            builtin: true,
        })
        .collect();
    let extra: Vec<TrustedSigningKey> = stored
        .into_iter()
        .filter(|k| !keys.iter().any(|b| b.key_id == k.key_id))
        .collect();
    keys.extend(extra);
    keys
}

/// Trusts a key for `purpose`; returns the updated list.
#[tauri::command]
pub fn add_trusted_key(
    name: String,
    public_key: String,
    purpose: KeyPurpose,
) -> Result<Vec<TrustedSigningKey>, String> {
    if name.trim().is_empty() {
        return Err("A name for the key is required".to_string());
    }
    trust::add(&name, &public_key, purpose)
        .map(trust_view)
        .map_err(|e| e.to_string())
}

/// Removes a key; it is no longer trusted for bundles or packs.
#[tauri::command]
pub fn remove_trusted_key(key_id: String) -> Result<bool, String> {
    trust::remove(&key_id).map_err(|e| e.to_string())
}
