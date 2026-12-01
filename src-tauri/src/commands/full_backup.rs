//! Complete backups: full export / restore and re-entering keys (CCS-1318).
#![allow(non_snake_case)]

use std::path::PathBuf;

use tauri::State;

use crate::error::AppError;
use crate::services::full_backup::{self, FullExportSummary, FullRestoreReport, UnresolvedKeyRef};
use crate::store::AppState;

use super::sync_support::{post_sync_warning_from_result, run_post_import_sync};

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Writes an encrypted full export. Without `filePath` a save dialog is
/// shown; `None` means it was cancelled.
#[tauri::command]
pub async fn export_full_backup<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    passphrase: String,
    filePath: Option<String>,
) -> Result<Option<FullExportSummary>, String> {
    use tauri_plugin_dialog::DialogExt;
    crate::services::sync_crypto::validate_passphrase(&passphrase).map_err(|e| e.to_string())?;
    let path = match filePath {
        Some(p) => PathBuf::from(p),
        None => {
            let name = format!(
                "cc-switch-full-{}.ccsb",
                chrono::Local::now().format("%Y%m%d_%H%M%S")
            );
            let picked = app
                .dialog()
                .file()
                .set_file_name(name)
                .add_filter("CC Switch backup", &["ccsb"])
                .blocking_save_file();
            match picked.and_then(|p| p.into_path().ok()) {
                Some(p) => p,
                None => return Ok(None),
            }
        }
    };
    let db = state.db.clone();
    blocking(move || full_backup::export_to_file(&db, &path, &passphrase))
        .await
        .map(Some)
}

/// Restores a full export or a remote backup (`*.ccsb`), then re-syncs the
/// live files. `passphrase` defaults to the sync passphrase (remote
/// backups). Without `filePath` a file picker is shown; `None` means it was
/// cancelled.
#[tauri::command]
pub async fn restore_full_backup<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    passphrase: Option<String>,
    filePath: Option<String>,
) -> Result<Option<FullRestoreReport>, String> {
    use tauri_plugin_dialog::DialogExt;
    let path = match filePath {
        Some(p) => PathBuf::from(p),
        None => {
            let picked = app
                .dialog()
                .file()
                .add_filter("CC Switch backup", &["ccsb"])
                .blocking_pick_file();
            match picked.and_then(|p| p.into_path().ok()) {
                Some(p) => p,
                None => return Ok(None),
            }
        }
    };
    let app_state = state.inner().shared_handle();
    blocking(move || {
        let archive = full_backup::open_file(&path, passphrase.as_deref())?;
        if !full_backup::is_full_archive(&archive) {
            return Err(AppError::localized(
                "backup.not_full_export",
                "这是仅含数据库的备份，请用“导入加密备份”恢复",
                "This backup holds only the database; use \"Import encrypted backup\" instead",
            ));
        }
        let report = full_backup::restore_archive(&app_state.db, &archive)?;
        if let Some(msg) =
            post_sync_warning_from_result(Ok(run_post_import_sync(app_state.shared_handle())))
        {
            log::warn!("[FullRestore] post-restore sync warning: {msg}");
        }
        Ok(report)
    })
    .await
    .map(Some)
}

/// Provider keys the keychain cannot resolve (to enter again).
#[tauri::command]
pub async fn list_unresolved_key_refs(
    state: State<'_, AppState>,
) -> Result<Vec<UnresolvedKeyRef>, String> {
    let db = state.db.clone();
    blocking(move || full_backup::unresolved_key_refs(&db)).await
}

/// Enters the key of an unresolved reference again.
#[tauri::command]
pub async fn reenter_provider_key(
    state: State<'_, AppState>,
    app: String,
    providerId: String,
    refId: String,
    key: String,
) -> Result<(), String> {
    let app_state = state.inner().shared_handle();
    blocking(move || full_backup::reenter_provider_key(&app_state, &app, &providerId, &refId, &key))
        .await
}
