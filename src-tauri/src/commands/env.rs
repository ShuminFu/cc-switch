use crate::services::env_checker::{check_env_conflicts as check_conflicts, EnvConflict};
use crate::services::env_manager::{
    delete_env_vars as delete_vars, restore_from_backup, BackupInfo,
};

/// Check environment variable conflicts for a specific app
#[tauri::command]
pub async fn check_env_conflicts(app: String) -> Result<Vec<EnvConflict>, String> {
    super::run_blocking(|| check_conflicts(&app).map_err(String::from))
}

/// Delete environment variables with backup
#[tauri::command]
pub async fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    super::run_blocking(|| delete_vars(conflicts).map_err(String::from))
}

/// Restore environment variables from backup file
#[tauri::command]
pub async fn restore_env_backup(backup_path: String) -> Result<(), String> {
    super::run_blocking(|| restore_from_backup(backup_path).map_err(String::from))
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![check_env_conflicts, delete_env_vars, restore_env_backup,]
}
