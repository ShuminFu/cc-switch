//! Commands for the end-to-end sync encryption passphrase (CCS-301).

use crate::services::sync_crypto;

#[derive(serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SyncEncryptionStatus {
    /// A passphrase is configured: new uploads are encrypted.
    pub enabled: bool,
    /// Where the passphrase is stored: "keychain" or "file".
    pub backend: String,
}

fn status() -> Result<SyncEncryptionStatus, String> {
    let enabled = sync_crypto::load_passphrase()
        .map_err(|e| e.to_string())?
        .is_some();
    Ok(SyncEncryptionStatus {
        enabled,
        backend: sync_crypto::passphrase_backend().to_string(),
    })
}

#[tauri::command]
pub async fn get_sync_encryption_status() -> Result<SyncEncryptionStatus, String> {
    tauri::async_runtime::spawn_blocking(status)
        .await
        .map_err(|e| e.to_string())?
}

/// Set (or replace) the sync passphrase. The next upload re-encrypts the
/// remote with it; other devices need the same passphrase to download.
#[tauri::command]
pub async fn set_sync_passphrase(passphrase: String) -> Result<SyncEncryptionStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        sync_crypto::save_passphrase(&passphrase).map_err(|e| e.to_string())?;
        status()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Remove the passphrase: subsequent uploads are plaintext again.
#[tauri::command]
pub async fn clear_sync_passphrase() -> Result<SyncEncryptionStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        sync_crypto::clear_passphrase().map_err(|e| e.to_string())?;
        status()
    })
    .await
    .map_err(|e| e.to_string())?
}
