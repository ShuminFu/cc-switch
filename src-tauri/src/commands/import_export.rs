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
///
/// SEC-12: with a non-empty `passphrase` the file is encrypted (FEAT-02
/// format); `import_config_from_file` detects it and asks for the passphrase.
#[tauri::command]
pub async fn export_config_to_file(
    #[allow(non_snake_case)] filePath: String,
    passphrase: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let target_path = PathBuf::from(&filePath);
        let passphrase = passphrase.filter(|p| !p.is_empty());
        db.export_sql_with_passphrase(&target_path, passphrase.as_deref())?;
        Ok::<_, AppError>(json!({
            "success": true,
            "message": crate::tr!("importExport.exported"),
            "filePath": filePath,
            "encrypted": passphrase.is_some(),
        }))
    })
    .await
    .map_err(|e| crate::tr!("importExport.exportFailed", e))?
    .map_err(|e: AppError| e.to_string())
}

/// 从 SQL 备份导入数据库
///
/// SEC-12: an encrypted export without (or with a wrong) `passphrase` is not
/// an error but `{ success: false, passphraseRequired | wrongPassphrase }`,
/// so the UI can ask for the passphrase and call again.
#[tauri::command]
pub async fn import_config_from_file(
    #[allow(non_snake_case)] filePath: String,
    passphrase: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let db = state.db.clone();
    let db_for_sync = db.clone();
    let imported = tauri::async_runtime::spawn_blocking(move || {
        let path_buf = PathBuf::from(&filePath);
        db.import_sql_with_passphrase(&path_buf, passphrase.as_deref())
    })
    .await
    .map_err(|e| crate::tr!("importExport.importFailed", e))?;
    let backup_id = match imported {
        Ok(id) => id,
        Err(e) => return passphrase_prompt(&e).ok_or_else(|| e.to_string()),
    };
    let warning = post_sync_warning_from_result(Ok(run_post_import_sync(db_for_sync).await));
    if let Some(msg) = warning.as_ref() {
        log::warn!("[Import] post-import sync warning: {msg}");
    }
    Ok(success_payload_with_warning(backup_id, warning))
}

/// SEC-12: the result body that asks the UI for the export's passphrase.
fn passphrase_prompt(err: &AppError) -> Option<Value> {
    use crate::database::backup::{EXPORT_PASSPHRASE_REQUIRED, EXPORT_WRONG_PASSPHRASE};
    let AppError::Localized { key, message } = err else {
        return None;
    };
    let flag = match *key {
        EXPORT_PASSPHRASE_REQUIRED => "passphraseRequired",
        EXPORT_WRONG_PASSPHRASE => "wrongPassphrase",
        _ => return None,
    };
    let mut body = json!({ "success": false, "message": message });
    body[flag] = json!(true);
    Some(body)
}

#[tauri::command]
pub async fn sync_current_providers_live(state: State<'_, AppState>) -> Result<Value, String> {
    ProviderService::sync_current_to_live(state.inner())
        .await
        .map_err(|e: AppError| e.to_string())?;
    Ok(json!({
        "success": true,
        "message": crate::tr!("importExport.liveSynced")
    }))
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
        None => Err(AppError::Config(crate::tr!("importExport.backupDbMissing"))),
    })
    .await
    .map_err(|e| crate::tr!("importExport.backupFailed", e))?
    .map_err(|e: AppError| e.to_string())
}

/// List all database backup files
#[tauri::command]
pub async fn list_db_backups() -> Result<Vec<BackupEntry>, String> {
    super::run_blocking(|| Database::list_backups().map_err(|e| e.to_string()))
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
        .map_err(|e| crate::tr!("importExport.restoreFailed", e))?
        .map_err(|e: AppError| e.to_string())
}

/// Rename a database backup file
#[tauri::command]
pub async fn rename_db_backup(
    #[allow(non_snake_case)] oldFilename: String,
    #[allow(non_snake_case)] newName: String,
) -> Result<String, String> {
    super::run_blocking(|| {
        Database::rename_backup(&oldFilename, &newName).map_err(|e| e.to_string())
    })
}

/// Delete a database backup file
#[tauri::command]
pub async fn delete_db_backup(filename: String) -> Result<(), String> {
    super::run_blocking(|| Database::delete_backup(&filename).map_err(|e| e.to_string()))
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        export_config_to_file,
        import_config_from_file,
        save_file_dialog,
        open_file_dialog,
        open_zip_file_dialog,
        create_db_backup,
        list_db_backups,
        restore_db_backup,
        rename_db_backup,
        delete_db_backup,
        sync_current_providers_live,
    ]
}
