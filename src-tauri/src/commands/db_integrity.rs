//! Database integrity check and recovery commands (SR-05).

use std::path::PathBuf;

use tauri::State;

use crate::database::integrity::{IntegrityReport, ReadableExport};
use crate::error::AppError;
use crate::store::AppState;

fn db_path() -> PathBuf {
    crate::config::get_app_config_dir().join("cc-switch.db")
}

fn join_err(e: impl std::fmt::Display) -> AppError {
    AppError::Message(e.to_string())
}

/// Result of the background check run at startup (`None` while it is still
/// running).
#[tauri::command]
pub async fn get_db_integrity_status() -> Result<Option<IntegrityReport>, AppError> {
    Ok(crate::init_status::get_db_integrity())
}

/// Run `PRAGMA quick_check` now.
#[tauri::command]
pub async fn check_db_integrity(state: State<'_, AppState>) -> Result<IntegrityReport, AppError> {
    let db = state.db.clone();
    let report = tauri::async_runtime::spawn_blocking(move || db.integrity_report())
        .await
        .map_err(join_err)??;
    crate::init_status::set_db_integrity(report.clone());
    Ok(report)
}

/// Restore the newest healthy backup. The app must restart afterwards.
#[tauri::command]
pub async fn recover_db_from_backup(state: State<'_, AppState>) -> Result<String, AppError> {
    let db = state.db.clone();
    let name =
        tauri::async_runtime::spawn_blocking(move || db.recover_from_latest_backup(&db_path()))
            .await
            .map_err(join_err)??;
    crate::init_status::clear_db_integrity();
    Ok(name)
}

/// Export every readable row to `path` as an importable SQL file.
#[tauri::command]
pub async fn export_readable_db(
    state: State<'_, AppState>,
    path: String,
) -> Result<ReadableExport, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.export_readable(&PathBuf::from(path)))
        .await
        .map_err(join_err)?
}

/// Replace the damaged database by an empty one (a copy is kept in the
/// backups folder; its path is returned). The app must restart afterwards.
#[tauri::command]
pub async fn recover_db_start_fresh(
    state: State<'_, AppState>,
) -> Result<Option<String>, AppError> {
    let db = state.db.clone();
    let kept = tauri::async_runtime::spawn_blocking(move || db.recover_start_fresh(&db_path()))
        .await
        .map_err(join_err)??;
    crate::init_status::clear_db_integrity();
    Ok(kept)
}
