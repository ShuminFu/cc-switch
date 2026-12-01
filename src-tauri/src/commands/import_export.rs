#![allow(non_snake_case)]

use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::commands::sync_support::{
    post_sync_warning_from_result, run_post_import_sync, success_payload_with_warning,
};
use crate::database::backup::BackupEntry;
use crate::database::Database;
use crate::error::AppError;
use crate::services::provider::ProviderService;
use crate::store::AppState;

// ─── File import/export ──────────────────────────────────────

/// 导出数据库为 SQL 备份
#[tauri::command]
#[specta::specta]
pub async fn export_config_to_file(
    #[allow(non_snake_case)] filePath: String,
    state: State<'_, AppState>,
) -> Result<crate::bindings::Shaped<crate::bindings::ConfigTransferShape>, AppError> {
    export_config_to_file_impl(filePath, state)
        .await
        .map(crate::bindings::Shaped::new)
}

async fn export_config_to_file_impl(
    #[allow(non_snake_case)] filePath: String,
    state: State<'_, AppState>,
) -> Result<Value, AppError> {
    let db = state.db.clone();
    (tauri::async_runtime::spawn_blocking(move || {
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
    .map_err(|e: AppError| e.to_string()))
    .map_err(AppError::from)
}

/// 从 SQL 备份导入数据库
#[tauri::command]
#[specta::specta]
pub async fn import_config_from_file(
    #[allow(non_snake_case)] filePath: String,
    state: State<'_, AppState>,
) -> Result<crate::bindings::Shaped<crate::bindings::ConfigTransferShape>, AppError> {
    import_config_from_file_impl(filePath, state)
        .await
        .map(crate::bindings::Shaped::new)
}

async fn import_config_from_file_impl(
    #[allow(non_snake_case)] filePath: String,
    state: State<'_, AppState>,
) -> Result<Value, AppError> {
    let db = state.db.clone();
    let db_for_sync = db.clone();
    (tauri::async_runtime::spawn_blocking(move || {
        let path_buf = PathBuf::from(&filePath);
        let backup_id = db.import_sql(&path_buf)?;
        let warning = post_sync_warning_from_result(Ok(run_post_import_sync(db_for_sync)));
        if let Some(msg) = warning.as_ref() {
            log::warn!("[Import] post-import sync warning: {msg}");
        }
        Ok::<_, AppError>(success_payload_with_warning(backup_id, warning))
    })
    .await
    .map_err(|e| format!("导入配置失败: {e}"))?
    .map_err(|e: AppError| e.to_string()))
    .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_current_providers_live(state: State<'_, AppState>) -> Result<Value, AppError> {
    // 与此前一致：使用独立的 AppState（未运行的代理服务）同步 live
    let app_state = AppState::new(state.db.clone());
    ProviderService::sync_current_to_live(&app_state)
        .await
        .map_err(|e| AppError::from(format!("同步当前供应商失败: {e}")))?;
    Ok(json!({
        "success": true,
        "message": "Live configuration synchronized"
    }))
}

// ─── File dialogs ────────────────────────────────────────────

/// 文件对话框过滤器：未指定时为 SQL；扩展名只保留字母数字
fn dialog_filter(name: Option<String>, extensions: Option<Vec<String>>) -> (String, Vec<String>) {
    let exts: Vec<String> = extensions
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.trim_start_matches('.').to_string())
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .collect();
    if exts.is_empty() {
        return ("SQL".to_string(), vec!["sql".to_string()]);
    }
    let name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| exts.join(", ").to_uppercase());
    (name, exts)
}

/// 保存文件对话框
#[tauri::command]
#[specta::specta]
pub async fn save_file_dialog(
    app: tauri::AppHandle,
    #[allow(non_snake_case)] defaultName: String,
    #[allow(non_snake_case)] filterName: Option<String>,
    extensions: Option<Vec<String>>,
) -> Result<Option<String>, AppError> {
    let dialog = app.dialog();
    // 默认仍是 SQL（数据库导出）；会话 / 项目包导出传入各自的过滤器
    let (name, exts) = dialog_filter(filterName, extensions);
    let ext_refs: Vec<&str> = exts.iter().map(String::as_str).collect();
    let result = dialog
        .file()
        .add_filter(&name, &ext_refs)
        .set_file_name(&defaultName)
        .blocking_save_file();

    Ok(result.map(|p| p.to_string()))
}

/// 打开文件对话框
#[tauri::command]
#[specta::specta]
pub async fn open_file_dialog(
    app: tauri::AppHandle,
    #[allow(non_snake_case)] filterName: Option<String>,
    extensions: Option<Vec<String>>,
) -> Result<Option<String>, AppError> {
    let dialog = app.dialog();
    let (name, exts) = dialog_filter(filterName, extensions);
    let ext_refs: Vec<&str> = exts.iter().map(String::as_str).collect();
    let result = dialog
        .file()
        .add_filter(&name, &ext_refs)
        .blocking_pick_file();

    Ok(result.map(|p| p.to_string()))
}

/// 打开 ZIP 文件选择对话框
#[tauri::command]
#[specta::specta]
pub async fn open_zip_file_dialog(app: tauri::AppHandle) -> Result<Option<String>, AppError> {
    let dialog = app.dialog();
    let result = dialog
        .file()
        .add_filter("ZIP / Skill", &["zip", "skill"])
        .blocking_pick_file();

    Ok(result.map(|p| p.to_string()))
}

// ─── Database backup management ─────────────────────────────

/// Database and backup disk usage (DB-05)
#[tauri::command]
#[specta::specta]
pub async fn get_storage_stats(
    state: State<'_, AppState>,
) -> Result<crate::database::backup::StorageStats, AppError> {
    let db = state.db.clone();
    (tauri::async_runtime::spawn_blocking(move || db.storage_stats())
        .await
        .map_err(|e| format!("Storage stats failed: {e}"))?
        .map_err(|e: AppError| e.to_string()))
    .map_err(AppError::from)
}

/// Checkpoint the WAL and VACUUM the database (DB-05)
#[tauri::command]
#[specta::specta]
pub async fn compact_database(
    state: State<'_, AppState>,
) -> Result<crate::database::backup::StorageStats, AppError> {
    let db = state.db.clone();
    (tauri::async_runtime::spawn_blocking(move || db.compact_database())
        .await
        .map_err(|e| format!("Compact failed: {e}"))?
        .map_err(|e: AppError| e.to_string()))
    .map_err(AppError::from)
}

/// Apply the log / rollup retention settings right now instead of waiting for the next maintenance run (DB-F2)
#[tauri::command]
#[specta::specta]
pub async fn run_storage_maintenance(
    state: State<'_, AppState>,
) -> Result<crate::database::backup::MaintenanceReport, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.run_maintenance_now())
        .await
        .map_err(|e| AppError::Message(format!("Maintenance failed: {e}")))?
}

// ─── API keys and tokens in the OS keychain (FEAT-12) ──────────────

/// Where API keys and tokens are stored on this device
#[tauri::command]
#[specta::specta]
pub async fn get_secret_storage_status(
    state: State<'_, AppState>,
) -> Result<crate::database::SecretStorageStatus, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.secret_storage_status())
        .await
        .map_err(|e| AppError::Message(format!("Secret storage status failed: {e}")))?
}

/// Opt in: move API keys and tokens (providers, MCP servers, universal providers, takeover backups) into the OS keychain (refuses if unavailable)
#[tauri::command]
#[specta::specta]
pub async fn migrate_secrets_to_keychain(
    state: State<'_, AppState>,
) -> Result<crate::database::SecretMigrationReport, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let report = db.migrate_secrets_to_keychain()?;
        // Old backups and config.json.migrated still hold plaintext: scrub them
        // now (best effort; the Doctor reports what is left).
        match db.scrub_backup_secrets() {
            Ok(r) if !r.failures.is_empty() => {
                log::warn!("旧备份中仍有 {} 个文件含明文密钥", r.failures.len())
            }
            Ok(_) => {}
            Err(e) => log::warn!("清理旧备份中的明文密钥失败: {e}"),
        }
        Ok(report)
    })
    .await
    .map_err(|e| AppError::Message(format!("Keychain migration failed: {e}")))?
}

/// Replace plaintext API keys in old database backups and `config.json.migrated` with keychain references (keychain mode only)
#[tauri::command]
#[specta::specta]
pub async fn scrub_backup_secrets(
    state: State<'_, AppState>,
) -> Result<crate::database::BackupScrubReport, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.scrub_backup_secrets())
        .await
        .map_err(|e| AppError::Message(format!("Backup scrub failed: {e}")))?
}

/// Opt out: move API keys and tokens from the OS keychain back into the database
#[tauri::command]
#[specta::specta]
pub async fn restore_secrets_from_keychain(
    state: State<'_, AppState>,
) -> Result<crate::database::SecretMigrationReport, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.restore_secrets_from_keychain())
        .await
        .map_err(|e| AppError::Message(format!("Keychain restore failed: {e}")))?
}

/// Manually create a database backup
#[tauri::command]
#[specta::specta]
pub async fn create_db_backup(state: State<'_, AppState>) -> Result<String, AppError> {
    let db = state.db.clone();
    (tauri::async_runtime::spawn_blocking(move || match db.backup_database_file()? {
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
    .map_err(|e: AppError| e.to_string()))
    .map_err(AppError::from)
}

/// Codex 会话迁移留下的备份目录（DB-02）
#[tauri::command]
#[specta::specta]
pub fn list_codex_migration_backups(
) -> Result<Vec<crate::codex_history_migration::CodexMigrationBackup>, AppError> {
    Ok(crate::codex_history_migration::list_codex_migration_backups())
}

/// 删除一个 Codex 迁移备份目录（DB-02）
#[tauri::command]
#[specta::specta]
pub fn delete_codex_migration_backup(migration: String, name: String) -> Result<(), AppError> {
    crate::codex_history_migration::delete_codex_migration_backup(&migration, &name)
}

/// List all database backup files
#[tauri::command]
#[specta::specta]
pub fn list_db_backups() -> Result<Vec<BackupEntry>, AppError> {
    (Database::list_backups().map_err(|e| e.to_string())).map_err(AppError::from)
}

/// Restore database from a backup file
#[tauri::command]
#[specta::specta]
pub async fn restore_db_backup(
    state: State<'_, AppState>,
    filename: String,
) -> Result<String, AppError> {
    let db = state.db.clone();
    let safety_id = tauri::async_runtime::spawn_blocking(move || {
        let id = db.restore_from_backup(&filename)?;
        // 与导入一致：恢复后把当前供应商重新写入 live 配置并重新加载设置，
        // 否则 live 文件仍停留在恢复前的状态（DB-01）
        if let Err(e) = run_post_import_sync(db.clone()) {
            log::warn!("恢复备份后同步 live 配置失败: {e}");
        }
        Ok::<String, AppError>(id)
    })
    .await
    .map_err(|e| format!("Restore failed: {e}"))?
    .map_err(|e: AppError| e.to_string())?;
    Ok(safety_id)
}

/// Rename a database backup file
#[tauri::command]
#[specta::specta]
pub fn rename_db_backup(
    #[allow(non_snake_case)] oldFilename: String,
    #[allow(non_snake_case)] newName: String,
) -> Result<String, AppError> {
    (Database::rename_backup(&oldFilename, &newName).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

/// Pin a backup (exempt from automatic rotation) and/or attach a note to it (DB-F1)
#[tauri::command]
#[specta::specta]
pub fn set_db_backup_meta(
    filename: String,
    pinned: bool,
    note: Option<String>,
) -> Result<(), AppError> {
    Database::set_backup_meta(&filename, pinned, note)
}

/// Provider / MCP / prompt / skill / profile counts of the current database, for comparing with a backup before restoring (DB-F1)
#[tauri::command]
#[specta::specta]
pub async fn get_content_summary(
    state: State<'_, AppState>,
) -> Result<crate::database::content_summary::ContentSummary, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.content_summary())
        .await
        .map_err(|e| AppError::Message(format!("Content summary failed: {e}")))?
}

/// Delete a database backup file
#[tauri::command]
#[specta::specta]
pub fn delete_db_backup(filename: String) -> Result<(), AppError> {
    (Database::delete_backup(&filename).map_err(|e| e.to_string())).map_err(AppError::from)
}
