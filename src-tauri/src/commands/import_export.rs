#![allow(non_snake_case)]

use super::{timed_blocking, timed_blocking_with_state};
use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::commands::sync_support::{
    post_sync_warning_from_result, run_post_import_sync, success_payload_with_warning,
};
use crate::database::backup::{BackupEntry, BackupKind};
use crate::database::Database;
use crate::error::AppError;
use crate::services::provider::ProviderService;
use crate::services::skill::skill_state_write_guard;
use crate::services::sync_protocol::sync_mutex;
use crate::store::AppState;

async fn run_with_database_restore_lock<T, Start, Fut>(start_operation: Start) -> T
where
    Start: FnOnce() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let _sync_guard = sync_mutex().lock().await;
    start_operation().await
}

// ─── File import/export ──────────────────────────────────────

/// 导出数据库为 SQL 备份
#[tauri::command]
#[specta::specta]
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
///
/// CCS-068: this device's live-config backups, proxy/takeover state and
/// device settings are always kept; `keepUsageHistory` (default `true`) also
/// keeps this device's usage logs and statistics instead of the file's.
#[tauri::command]
#[specta::specta]
pub async fn import_config_from_file(
    #[allow(non_snake_case)] filePath: String,
    #[allow(non_snake_case)] keepUsageHistory: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    super::instrument::timed("import_config_from_file", async move {
        // Upstream already runs the post-import sync on the managed AppState
        // (the CMD-19 fix), under the database-restore lock.
        let app_state_for_sync = state.inner().clone();
        let db = app_state_for_sync.db.clone();
        run_with_database_restore_lock(move || {
            tauri::async_runtime::spawn_blocking(move || {
                let path_buf = PathBuf::from(&filePath);
                let backup_id = {
                    // SQL restore replaces the `skills` table. Exclude local Skill
                    // mutations while the database image is being swapped.
                    let _skill_state_guard = skill_state_write_guard();
                    db.import_sql_with_options(&path_buf, keepUsageHistory.unwrap_or(true))?
                };
                let warning =
                    post_sync_warning_from_result(Ok(run_post_import_sync(&app_state_for_sync)));
                if let Some(msg) = warning.as_ref() {
                    log::warn!("[Import] post-import sync warning: {msg}");
                }
                Ok::<_, AppError>(success_payload_with_warning(backup_id, warning))
            })
        })
        .await
        .map_err(|e| format!("导入配置失败: {e}"))?
        .map_err(|e: AppError| e.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn sync_current_providers_live(app: tauri::AppHandle) -> Result<Value, String> {
    // Uses the managed AppState: the live sync must see the real ProxyService's
    // takeover state, which a throwaway `AppState::new` would not (CMD-19).
    timed_blocking_with_state("sync_current_providers_live", app, |state: &AppState| {
        ProviderService::sync_current_to_live(state)?;
        Ok::<_, AppError>(json!({
            "success": true,
            "message": "Live configuration synchronized"
        }))
    })
    .await
    .map_err(|e: AppError| format!("同步当前供应商失败: {e}"))
}

// ─── File dialogs ────────────────────────────────────────────

/// 保存文件对话框
#[tauri::command]
pub async fn save_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    #[allow(non_snake_case)] defaultName: String,
) -> Result<Option<String>, String> {
    // The dialog is modal and can stay open for minutes: run it on the blocking
    // pool so it does not park a tokio worker shared with the proxy (CMD-22).
    let result = timed_blocking("save_file_dialog", move || {
        Ok::<_, String>(
            app.dialog()
                .file()
                .add_filter("SQL", &["sql"])
                .set_file_name(&defaultName)
                .blocking_save_file(),
        )
    })
    .await?;

    Ok(result.map(|p| p.to_string()))
}

/// 打开文件对话框
#[tauri::command]
pub async fn open_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    let result = timed_blocking("open_file_dialog", move || {
        Ok::<_, String>(
            app.dialog()
                .file()
                .add_filter("SQL", &["sql"])
                .blocking_pick_file(),
        )
    })
    .await?;

    Ok(result.map(|p| p.to_string()))
}

/// 打开 ZIP 文件选择对话框
#[tauri::command]
pub async fn open_zip_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    let result = timed_blocking("open_zip_file_dialog", move || {
        Ok::<_, String>(
            app.dialog()
                .file()
                .add_filter("ZIP / Skill", &["zip", "skill"])
                .blocking_pick_file(),
        )
    })
    .await?;

    Ok(result.map(|p| p.to_string()))
}

// ─── Database backup management ─────────────────────────────

/// Manually create a database backup
#[tauri::command]
#[specta::specta]
pub async fn create_db_backup(state: State<'_, AppState>) -> Result<String, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        match db.backup_database_file_of_kind(BackupKind::Manual, None)? {
            Some(path) => Ok(path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()),
            None => Err(AppError::Config(
                "Database file not found, backup skipped".to_string(),
            )),
        }
    })
    .await
    .map_err(|e| format!("Backup failed: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

/// List all database backup files
#[tauri::command]
pub async fn list_db_backups() -> Result<Vec<BackupEntry>, String> {
    timed_blocking("list_db_backups", move || {
        Database::list_backups().map_err(|e| e.to_string())
    })
    .await
}

/// Restore database from a backup file
#[tauri::command]
#[specta::specta]
pub async fn restore_db_backup(
    state: State<'_, AppState>,
    filename: String,
) -> Result<String, String> {
    super::instrument::timed("restore_db_backup", async move {
        let app_state_for_sync = state.inner().clone();
        let db = app_state_for_sync.db.clone();
        run_with_database_restore_lock(move || {
            tauri::async_runtime::spawn_blocking(move || {
                let restored = {
                    let _skill_state_guard = skill_state_write_guard();
                    db.restore_from_backup(&filename)?
                };
                let warning =
                    post_sync_warning_from_result(Ok(run_post_import_sync(&app_state_for_sync)));
                if let Some(message) = warning {
                    // This legacy command returns only the restored filename, so keep
                    // restore success and surface incomplete projection in the log.
                    log::warn!("[Restore] post-import sync warning: {message}");
                }
                Ok::<_, AppError>(restored)
            })
        })
        .await
        .map_err(|e| format!("Restore failed: {e}"))?
        .map_err(|e: AppError| e.to_string())
    })
    .await
}

/// Restore a database backup; `keep_usage_history = false` restores the
/// backup's own usage logs and statistics instead of keeping this device's
/// (DB-42). Same locking and post-restore projection as [`restore_db_backup`].
#[tauri::command]
#[specta::specta]
pub async fn restore_db_backup_with_options(
    state: State<'_, AppState>,
    filename: String,
    #[allow(non_snake_case)] keepUsageHistory: bool,
) -> Result<String, String> {
    super::instrument::timed("restore_db_backup_with_options", async move {
        let app_state_for_sync = state.inner().clone();
        let db = app_state_for_sync.db.clone();
        run_with_database_restore_lock(move || {
            tauri::async_runtime::spawn_blocking(move || {
                let restored = {
                    let _skill_state_guard = skill_state_write_guard();
                    db.restore_from_backup_with_options(&filename, keepUsageHistory)?
                };
                let warning =
                    post_sync_warning_from_result(Ok(run_post_import_sync(&app_state_for_sync)));
                if let Some(message) = warning {
                    log::warn!("[Restore] post-import sync warning: {message}");
                }
                Ok::<_, AppError>(restored)
            })
        })
        .await
        .map_err(|e| format!("Restore failed: {e}"))?
        .map_err(|e: AppError| e.to_string())
    })
    .await
}

/// Rename a database backup file
#[tauri::command]
#[specta::specta]
pub async fn rename_db_backup(
    #[allow(non_snake_case)] oldFilename: String,
    #[allow(non_snake_case)] newName: String,
) -> Result<String, String> {
    timed_blocking("rename_db_backup", move || {
        Database::rename_backup(&oldFilename, &newName).map_err(|e| e.to_string())
    })
    .await
}

/// Delete a database backup file
#[tauri::command]
#[specta::specta]
pub async fn delete_db_backup(filename: String) -> Result<(), String> {
    timed_blocking("delete_db_backup", move || {
        Database::delete_backup(&filename).map_err(|e| e.to_string())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::run_with_database_restore_lock;
    use crate::services::sync_protocol::sync_mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn manual_restore_starts_blocking_work_after_global_lock_acquisition() {
        let guard = sync_mutex().lock().await;
        let entered = Arc::new(AtomicBool::new(false));
        let entered_in_task = Arc::clone(&entered);
        let restore = run_with_database_restore_lock(move || {
            tokio::task::spawn_blocking(move || {
                entered_in_task.store(true, Ordering::SeqCst);
            })
        });
        tokio::pin!(restore);

        assert!(
            tokio::time::timeout(Duration::from_millis(40), restore.as_mut())
                .await
                .is_err(),
            "restore must wait while another sync operation holds the global lock"
        );
        assert!(!entered.load(Ordering::SeqCst));

        drop(guard);
        tokio::time::timeout(Duration::from_secs(1), restore.as_mut())
            .await
            .expect("restore should start after lock release")
            .expect("blocking restore task should complete");
        assert!(entered.load(Ordering::SeqCst));
    }
}
