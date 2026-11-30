//! Installable signed preset / usage-script packs (CCS-735).

use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::packs::{self, PackPreset, PackSummary, VendorKey};
use crate::store::AppState;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, crate::error::AppError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Installed packs (each verified again on read).
#[tauri::command]
pub async fn list_packs() -> Result<Vec<PackSummary>, String> {
    blocking(|| Ok(packs::installed().iter().map(packs::summary).collect())).await
}

/// Presets of every installed pack, for the preset selector.
#[tauri::command]
pub async fn get_pack_presets() -> Result<Vec<PackPreset>, String> {
    blocking(|| {
        Ok(packs::installed()
            .iter()
            .flat_map(packs::presets_of)
            .collect())
    })
    .await
}

/// Download, verify and stage a pack for review (deep link / URL field).
#[tauri::command]
pub async fn preview_pack_url(url: String) -> Result<PackSummary, String> {
    let bytes = packs::fetch::fetch_pack(&url)
        .await
        .map_err(|e| e.to_string())?;
    blocking(move || packs::stage(bytes)).await
}

/// Pick a local `.ccspack`, verify and stage it; `None` when cancelled.
#[tauri::command]
pub async fn preview_pack_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<PackSummary>, String> {
    use tauri_plugin_dialog::DialogExt;
    let Some(path) = app
        .dialog()
        .file()
        .add_filter("CC Switch pack", &["ccspack", "zip"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    blocking(move || {
        let meta = std::fs::metadata(&path).map_err(|e| crate::error::AppError::io(&path, e))?;
        if meta.len() > packs::MAX_ARCHIVE_BYTES as u64 {
            return Err(crate::error::AppError::InvalidInput(
                "Pack is too large".into(),
            ));
        }
        let bytes = std::fs::read(&path).map_err(|e| crate::error::AppError::io(&path, e))?;
        packs::stage(bytes)
    })
    .await
    .map(Some)
}

/// Install the previewed pack (exactly the bytes that were reviewed).
#[tauri::command]
pub async fn install_staged_pack(sha256: String) -> Result<PackSummary, String> {
    blocking(move || packs::install_staged(&sha256)).await
}

#[tauri::command]
pub async fn uninstall_pack(id: String) -> Result<(), String> {
    blocking(move || packs::uninstall_from(&packs::packs_dir(), &id)).await
}

/// The vendor key allowlist (built-in plus user-trusted keys).
#[tauri::command]
pub async fn list_pack_vendor_keys() -> Result<Vec<VendorKey>, String> {
    Ok(packs::configured_vendor_keys())
}

#[tauri::command]
pub async fn add_pack_vendor_key(
    name: String,
    publicKey: String,
) -> Result<Vec<VendorKey>, String> {
    blocking(move || packs::add_trusted_key(&name, &publicKey)).await
}

#[tauri::command]
pub async fn remove_pack_vendor_key(keyId: String) -> Result<Vec<VendorKey>, String> {
    blocking(move || packs::remove_trusted_key(&keyId)).await
}

/// Attach a pack's usage script to a provider. The script keeps the
/// deep-link origin, so the CCS-525 private-network guard applies.
#[tauri::command]
pub async fn apply_pack_usage_script(
    state: State<'_, AppState>,
    packId: String,
    scriptId: String,
    app: String,
    providerId: String,
) -> Result<(), String> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    let db = state.db.clone();
    blocking(move || {
        let code = packs::script_code(&packId, &scriptId)?;
        packs::attach_usage_script(&db, &app_type, &providerId, code)
    })
    .await
}
