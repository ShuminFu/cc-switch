#![allow(non_snake_case)]

use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::commands::sync_support::{
    attach_warning, post_sync_warning_from_result, run_post_import_sync,
    success_payload_with_warning,
};
use crate::database::backup::BackupEntry;
use crate::database::Database;
use crate::error::AppError;
use crate::services::provider::ProviderService;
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
        let path_buf = PathBuf::from(&filePath);
        let backup_id = app_state.db.import_sql(&path_buf)?;
        let warning = post_sync_warning_from_result(Ok(run_post_import_sync(&app_state)));
        if let Some(msg) = warning.as_ref() {
            log::warn!("[Import] post-import sync warning: {msg}");
        }
        Ok::<_, AppError>(success_payload_with_warning(backup_id, warning))
    })
    .await
    .map_err(|e| format!("导入配置失败: {e}"))?
    .map_err(|e: AppError| e.to_string())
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
/// Returns `{ success, safetyBackupId, warning? }`; a failed live re-sync does not fail
/// the restore (the DB is already restored) but is reported as `warning`.
#[tauri::command]
pub async fn restore_db_backup(
    state: State<'_, AppState>,
    filename: String,
) -> Result<Value, String> {
    let app_state = (*state).clone();
    tauri::async_runtime::spawn_blocking(move || {
        restore_db_backup_and_resync(&app_state, &filename)
    })
    .await
    .map_err(|e| format!("Restore failed: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

/// 恢复备份并立即把恢复后的数据库投影到 live 配置，避免 live 文件仍停留在恢复前的
/// 供应商（下一次切换时会被回填到错误的供应商记录中）。
pub fn restore_db_backup_and_resync(state: &AppState, filename: &str) -> Result<Value, AppError> {
    // 恢复与后续 live 同步期间都不触发自动上传
    let _webdav_suppression = crate::services::webdav_auto_sync::AutoSyncSuppressionGuard::new();
    let _s3_suppression = crate::services::s3_auto_sync::AutoSyncSuppressionGuard::new();

    // 记录恢复前的 MCP 服务器：恢复后不再存在的服务器需要从 live 配置中移除，
    // 否则 sync_all_enabled 只投影数据库中已知的服务器，它们会一直残留生效。
    let mcp_before = crate::services::McpService::get_all_servers(state).unwrap_or_default();
    // 同理：追加模式应用（OpenCode/OpenClaw/Hermes）的 live 文件会保留恢复后已不存在的供应商。
    let additive_before =
        crate::services::ProviderService::managed_additive_provider_ids(state).unwrap_or_default();

    let safety_backup_id = state.db.restore_from_backup(filename)?;

    let mut failures: Vec<String> = Vec::new();
    if let Err(err) = run_post_import_sync(state) {
        failures.push(err.to_string());
    }
    match crate::services::McpService::get_all_servers(state) {
        Ok(mcp_after) => {
            for (id, server) in &mcp_before {
                if mcp_after.contains_key(id) {
                    continue;
                }
                if let Err(err) =
                    crate::services::McpService::remove_server_from_live(state, server)
                {
                    failures.push(format!("MCP {id}: {err}"));
                }
            }
        }
        Err(err) => failures.push(err.to_string()),
    }
    failures.extend(
        crate::services::ProviderService::remove_dropped_additive_providers_from_live(
            state,
            &additive_before,
        ),
    );
    let sync_result = if failures.is_empty() {
        Ok(())
    } else {
        Err(AppError::Message(failures.join("; ")))
    };
    let warning = post_sync_warning_from_result(Ok(sync_result));
    if let Some(msg) = warning.as_ref() {
        log::warn!("[Backup] post-restore live sync warning: {msg}");
    }
    Ok(attach_warning(
        json!({
            "success": true,
            "safetyBackupId": safety_backup_id,
        }),
        warning,
    ))
}

/// Rename a database backup file
#[tauri::command]
pub fn rename_db_backup(
    #[allow(non_snake_case)] oldFilename: String,
    #[allow(non_snake_case)] newName: String,
) -> Result<String, String> {
    Database::rename_backup(&oldFilename, &newName).map_err(|e| e.to_string())
}

/// Delete a database backup file
#[tauri::command]
pub fn delete_db_backup(filename: String) -> Result<(), String> {
    Database::delete_backup(&filename).map_err(|e| e.to_string())
}
