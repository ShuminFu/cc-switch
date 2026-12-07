#![allow(non_snake_case)]

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::State;
use tauri_plugin_dialog::{DialogExt, FilePath};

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
    let app_state = state.inner().clone();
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
    let app_state = state.inner().clone();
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

/// Runs a blocking native file dialog on the blocking thread pool, so an open
/// dialog does not park an async runtime worker (shared with the local proxy)
/// for as long as the user keeps it open. Returns the picked path, or `None`
/// when the dialog is cancelled.
async fn run_dialog<F>(show: F) -> Result<Option<String>, String>
where
    F: FnOnce() -> Option<FilePath> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(show)
        .await
        .map(|picked| picked.map(|p| p.to_string()))
        .map_err(|e| format!("File dialog failed: {e}"))
}

/// 保存文件对话框
#[tauri::command]
pub async fn save_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    #[allow(non_snake_case)] defaultName: String,
) -> Result<Option<String>, String> {
    run_dialog(move || {
        app.dialog()
            .file()
            .add_filter("SQL", &["sql"])
            .set_file_name(&defaultName)
            .blocking_save_file()
    })
    .await
}

/// Upper bound for `save_text_export` payloads.
const MAX_TEXT_EXPORT_BYTES: usize = 50 * 1024 * 1024;

fn ensure_text_export_size(len: usize) -> Result<(), AppError> {
    if len > MAX_TEXT_EXPORT_BYTES {
        return Err(AppError::InvalidInput(format!(
            "export content is {len} bytes, exceeding the {} MB limit",
            MAX_TEXT_EXPORT_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

fn write_export_file(path: &Path, content: &str) -> Result<(), AppError> {
    crate::config::write_text_file(path, content)
}

/// Save-dialog filter (label, extensions) for a `save_text_export` format.
/// A missing format means CSV, the original export format.
fn export_filter(
    format: Option<&str>,
) -> Result<(&'static str, &'static [&'static str]), AppError> {
    match format {
        None | Some("csv") => Ok(("CSV", &["csv"])),
        Some("markdown") => Ok(("Markdown", &["md"])),
        Some(other) => Err(AppError::InvalidInput(format!(
            "unsupported export format: {other}"
        ))),
    }
}

/// Ask the user where to save a CSV or Markdown export, then write `content`
/// there. `format` (`"csv"` or `"markdown"`, CSV when absent) selects the
/// dialog's file-type filter.
///
/// The path always comes from the native save dialog, never from the
/// frontend. Returns `Ok(None)` when the dialog is cancelled.
#[tauri::command]
pub async fn save_text_export<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    #[allow(non_snake_case)] defaultName: String,
    content: String,
    format: Option<String>,
) -> Result<Option<String>, String> {
    let (filter_name, extensions) = export_filter(format.as_deref()).map_err(|e| e.to_string())?;
    ensure_text_export_size(content.len()).map_err(|e| e.to_string())?;

    tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = app
            .dialog()
            .file()
            .add_filter(filter_name, extensions)
            .set_file_name(&defaultName)
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let path = picked
            .simplified()
            .into_path()
            .map_err(|e| AppError::InvalidInput(format!("invalid save path: {e}")))?;
        write_export_file(&path, &content)?;
        Ok::<_, AppError>(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| format!("Export failed: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

/// 打开文件对话框
#[tauri::command]
pub async fn open_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    run_dialog(move || {
        app.dialog()
            .file()
            .add_filter("SQL", &["sql"])
            .blocking_pick_file()
    })
    .await
}

/// 打开 ZIP 文件选择对话框
#[tauri::command]
pub async fn open_zip_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    run_dialog(move || {
        app.dialog()
            .file()
            .add_filter("ZIP / Skill", &["zip", "skill"])
            .blocking_pick_file()
    })
    .await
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

/// Restore database from a backup file
#[tauri::command]
pub async fn restore_db_backup(
    state: State<'_, AppState>,
    filename: String,
) -> Result<String, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.restore_from_backup(&filename))
        .await
        .map_err(|e| format!("Restore failed: {e}"))?
        .map_err(|e: AppError| e.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_export_size_limit_rejects_oversized_content() {
        assert!(ensure_text_export_size(0).is_ok());
        assert!(ensure_text_export_size(MAX_TEXT_EXPORT_BYTES).is_ok());

        let err = ensure_text_export_size(MAX_TEXT_EXPORT_BYTES + 1).unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)), "got {err:?}");
    }

    #[test]
    fn export_filter_defaults_to_csv() {
        assert_eq!(export_filter(None).unwrap(), ("CSV", &["csv"][..]));
        assert_eq!(export_filter(Some("csv")).unwrap(), ("CSV", &["csv"][..]));
    }

    #[test]
    fn export_filter_maps_markdown_to_md() {
        assert_eq!(
            export_filter(Some("markdown")).unwrap(),
            ("Markdown", &["md"][..])
        );
    }

    #[test]
    fn export_filter_rejects_unknown_formats() {
        let err = export_filter(Some("exe")).unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)), "got {err:?}");
    }

    #[tokio::test]
    async fn run_dialog_maps_some_and_none() {
        let path = PathBuf::from("/tmp/x.sql");
        let expected = path.display().to_string();
        let picked = run_dialog(move || Some(FilePath::Path(path))).await;
        assert_eq!(picked, Ok(Some(expected)));

        let cancelled = run_dialog(|| None).await;
        assert_eq!(cancelled, Ok(None));
    }

    #[test]
    fn write_export_file_writes_exact_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("logs.csv");
        let content = "\u{feff}time,model\r\n\"2024-01-01T00:00:00.000Z\",\"a,b\"\r\n";

        write_export_file(&path, content).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), content.as_bytes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "request logs may hold sensitive data");
        }

        write_export_file(&path, "time\r\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"time\r\n");
    }
}
