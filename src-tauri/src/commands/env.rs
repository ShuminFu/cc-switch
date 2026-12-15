use crate::error::{AppError, CommandError};
use crate::services::env_checker::{check_env_conflicts as check_conflicts, EnvConflict};
use crate::services::env_manager::{
    delete_env_vars as delete_vars, restore_from_backup, BackupInfo,
};

/// Check environment variable conflicts for a specific app
#[tauri::command]
pub fn check_env_conflicts(app: String) -> Result<Vec<EnvConflict>, String> {
    check_conflicts(&app)
}

/// Delete environment variables with backup
#[tauri::command]
pub async fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, CommandError> {
    if let Some(err) = process_env_not_deletable(&conflicts) {
        return Err(err.into());
    }
    // rc-file edits and backups run on the blocking pool (CCS-185).
    tauri::async_runtime::spawn_blocking(move || delete_vars(conflicts))
        .await
        .map_err(|e| CommandError::from(e.to_string()))?
        .map_err(CommandError::from)
}

/// On Unix a variable from the process environment was inherited from the
/// login session and cannot be removed here; refuse with a translatable error
/// before touching any rc file (the service re-checks).
fn process_env_not_deletable(conflicts: &[EnvConflict]) -> Option<AppError> {
    if cfg!(target_os = "windows") {
        return None;
    }
    let conflict = conflicts.iter().find(|c| c.source_type == "system")?;
    let name = &conflict.var_name;
    Some(AppError::localized_with_params(
        "env.error.processEnvNotDeletable",
        format!(
            "{name} 来自进程环境（继承自登录会话），CC Switch 无法删除。请在设置它的位置（如 ~/.profile 或 launchd）移除后重新登录。"
        ),
        format!(
            "{name} comes from the process environment inherited from your login session and cannot be deleted by CC Switch. Remove it where it is set (e.g. ~/.profile or launchd) and sign in again."
        ),
        vec![("name", name.clone())],
    ))
}

#[cfg(all(test, not(target_os = "windows")))]
mod tests {
    use super::*;

    #[test]
    fn process_env_entries_get_a_translatable_error() {
        let conflict = |source_type: &str| EnvConflict {
            var_name: "ANTHROPIC_API_KEY".to_string(),
            var_value: "v".to_string(),
            source_type: source_type.to_string(),
            source_path: "Process Environment".to_string(),
            deletable: false,
            app: None,
        };
        assert!(process_env_not_deletable(&[conflict("file")]).is_none());
        let err = CommandError::from_app_error(
            process_env_not_deletable(&[conflict("file"), conflict("system")]).unwrap(),
            "en",
        );
        assert_eq!(err.key, Some("env.error.processEnvNotDeletable"));
        assert_eq!(err.params["name"], "ANTHROPIC_API_KEY");
        assert!(err.message.contains("cannot be deleted"), "{}", err.message);
    }
}

/// Restore environment variables from backup file
#[tauri::command]
pub fn restore_env_backup(backup_path: String) -> Result<(), String> {
    restore_from_backup(backup_path)
}
