#![allow(non_snake_case)]

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::commands::sync_support::{
    attach_live_cleanup, attach_warning, post_sync_warning_from_result, run_post_restore_sync,
    success_payload_with_warning, LiveCleanup, PreRestoreState,
};
use crate::database::backup::BackupEntry;
use crate::database::Database;
use crate::error::{AppError, CommandError};
use crate::services::provider::ProviderService;
use crate::services::skill::SkillService;
use crate::store::AppState;

// ─── File import/export ──────────────────────────────────────

/// 导出数据库为 SQL 备份
#[tauri::command]
pub async fn export_config_to_file(
    #[allow(non_snake_case)] filePath: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let target_path = PathBuf::from(&filePath);
        db.export_sql(&target_path)?;
        Ok::<_, AppError>(json!({
            "success": true,
            "message": "SQL exported successfully",
            "filePath": filePath
        }))
    })
    .await
    .map_err(|e| format!("导出配置失败: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

/// 从 SQL 备份导入数据库
#[tauri::command]
pub async fn import_config_from_file(
    #[allow(non_snake_case)] filePath: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let app_state = (*state).clone();
    tauri::async_runtime::spawn_blocking(move || {
        import_sql_and_resync(&app_state, &PathBuf::from(&filePath))
    })
    .await
    .map_err(|e| format!("导入配置失败: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

/// 导入 SQL 备份后把数据库重新投影到 live 配置，并移除导入数据里已不存在的
/// MCP 服务器与追加模式供应商（与恢复 .db 备份、云同步下载共用同一收尾，CCS-205）。
/// 导入数据中完全没有的类别（没有 MCP 服务器、某应用没有供应商）视为未包含，不做移除。
///
/// Returns `{ success, message, backupId, warning?, liveCleanup? }`; a failed live
/// re-sync does not fail the import (the DB is already replaced) but is reported
/// as `warning`.
pub fn import_sql_and_resync(state: &AppState, path: &Path) -> Result<Value, AppError> {
    let before = PreRestoreState::capture(state);
    let backup_id = {
        // The import replaces the installed-skill rows (CCS-230). Released before
        // the re-sync below, which takes the lock itself.
        let _skills_lock = SkillService::lock_mutations();
        state.db.import_sql(path)?
    };
    let (cleanup, sync_result) =
        run_post_restore_sync(state, before, LiveCleanup::IncludedCategories);
    let warning = post_sync_warning_from_result(Ok(sync_result));
    if let Some(msg) = warning.as_ref() {
        log::warn!("[Import] post-import sync warning: {msg}");
    }
    Ok(attach_live_cleanup(
        success_payload_with_warning(backup_id, warning),
        &cleanup,
    ))
}

#[tauri::command]
pub async fn sync_current_providers_live(state: State<'_, AppState>) -> Result<Value, String> {
    let app_state = (*state).clone();
    tauri::async_runtime::spawn_blocking(move || {
        ProviderService::sync_current_to_live(&app_state)?;
        Ok::<_, AppError>(json!({
            "success": true,
            "message": "Live configuration synchronized"
        }))
    })
    .await
    .map_err(|e| format!("同步当前供应商失败: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

// ─── File dialogs ────────────────────────────────────────────

/// 保存文件对话框
#[tauri::command]
pub async fn save_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    #[allow(non_snake_case)] defaultName: String,
) -> Result<Option<String>, String> {
    let dialog = app.dialog();
    let result = dialog
        .file()
        .add_filter("SQL", &["sql"])
        .set_file_name(&defaultName)
        .blocking_save_file();

    Ok(result.map(|p| p.to_string()))
}

/// 打开文件对话框
#[tauri::command]
pub async fn open_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    let dialog = app.dialog();
    let result = dialog
        .file()
        .add_filter("SQL", &["sql"])
        .blocking_pick_file();

    Ok(result.map(|p| p.to_string()))
}

/// 打开 ZIP 文件选择对话框
#[tauri::command]
pub async fn open_zip_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    let dialog = app.dialog();
    let result = dialog
        .file()
        .add_filter("ZIP / Skill", &["zip", "skill"])
        .blocking_pick_file();

    Ok(result.map(|p| p.to_string()))
}

// ─── Database backup management ─────────────────────────────

/// Manually create a database backup
#[tauri::command]
pub async fn create_db_backup(state: State<'_, AppState>) -> Result<String, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || match db.backup_database_file()? {
        Some(path) => Ok(path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default()),
        None => Err(AppError::Config(
            "Database file not found, backup skipped".to_string(),
        )),
    })
    .await
    .map_err(|e| format!("Backup failed: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

/// List all database backup files
#[tauri::command]
pub fn list_db_backups() -> Result<Vec<BackupEntry>, String> {
    Database::list_backups().map_err(|e| e.to_string())
}

/// Restore database from a backup file, then re-sync live app configs.
///
/// Returns `{ success, safetyBackupId, warning?, liveCleanup? }`; a failed live re-sync
/// does not fail the restore (the DB is already restored) but is reported as `warning`.
#[tauri::command]
pub async fn restore_db_backup(
    state: State<'_, AppState>,
    filename: String,
) -> Result<Value, CommandError> {
    let app_state = (*state).clone();
    tauri::async_runtime::spawn_blocking(move || {
        restore_db_backup_and_resync(&app_state, &filename)
    })
    .await
    .map_err(|e| CommandError::from(format!("Restore failed: {e}")))?
    .map_err(CommandError::from)
}

/// 恢复备份并立即把恢复后的数据库投影到 live 配置，避免 live 文件仍停留在恢复前的
/// 供应商（下一次切换时会被回填到错误的供应商记录中）。
pub fn restore_db_backup_and_resync(state: &AppState, filename: &str) -> Result<Value, AppError> {
    // 恢复与后续 live 同步期间都不触发自动上传
    let _webdav_suppression = crate::services::webdav_auto_sync::AutoSyncSuppressionGuard::new();
    let _s3_suppression = crate::services::s3_auto_sync::AutoSyncSuppressionGuard::new();

    // 恢复后不再存在的 MCP 服务器与追加模式供应商要从 live 配置中移除（CCS-146），
    // 移除前先备份涉及的 live 文件，并把移除的条目返回给界面（CCS-205）
    let before = PreRestoreState::capture(state);
    let safety_backup_id = {
        // The restore replaces the installed-skill rows (CCS-230). Released before
        // the re-sync below, which takes the lock itself.
        let _skills_lock = SkillService::lock_mutations();
        state.db.restore_from_backup(filename)?
    };
    let (cleanup, sync_result) = run_post_restore_sync(state, before, LiveCleanup::AllDropped);
    let warning = post_sync_warning_from_result(Ok(sync_result));
    if let Some(msg) = warning.as_ref() {
        log::warn!("[Backup] post-restore live sync warning: {msg}");
    }
    Ok(attach_live_cleanup(
        attach_warning(
            json!({
                "success": true,
                "safetyBackupId": safety_backup_id,
            }),
            warning,
        ),
        &cleanup,
    ))
}

/// Rename a database backup file
#[tauri::command]
pub async fn rename_db_backup(
    #[allow(non_snake_case)] oldFilename: String,
    #[allow(non_snake_case)] newName: String,
) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || Database::rename_backup(&oldFilename, &newName))
        .await
        .map_err(|e| CommandError::from(format!("Rename failed: {e}")))?
        .map_err(CommandError::from)
}

/// Delete a database backup file
#[tauri::command]
pub async fn delete_db_backup(filename: String) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || Database::delete_backup(&filename))
        .await
        .map_err(|e| CommandError::from(format!("Delete failed: {e}")))?
        .map_err(CommandError::from)
}
