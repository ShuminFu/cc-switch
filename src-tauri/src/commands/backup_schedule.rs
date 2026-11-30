//! Scheduled and remote backups (CCS-721).

use tauri::State;

use crate::services::backup_schedule::{self, BackupStatus};
use crate::store::AppState;

/// Outcome of the last scheduled backup / upload and the next due time.
#[tauri::command]
pub async fn get_backup_schedule_status() -> Result<BackupStatus, String> {
    Ok(backup_schedule::load_status())
}

/// Create a backup now and, when `backupRemoteUpload` is on, upload an
/// encrypted copy to the sync remote.
#[tauri::command]
pub async fn run_scheduled_backup_now(state: State<'_, AppState>) -> Result<BackupStatus, String> {
    backup_schedule::run_now(state.db.clone())
        .await
        .map_err(|e| e.to_string())
}

/// Decrypt a downloaded remote backup (`*.ccsb`) into the local backup list.
/// Without `filePath` a file picker is shown; `None` means it was cancelled.
#[tauri::command]
pub async fn import_encrypted_backup<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    filePath: Option<String>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let path = match filePath {
        Some(p) => std::path::PathBuf::from(p),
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
    tauri::async_runtime::spawn_blocking(move || backup_schedule::import_encrypted_file(&path))
        .await
        .map_err(|e| e.to_string())?
        .map(Some)
        .map_err(|e| e.to_string())
}
