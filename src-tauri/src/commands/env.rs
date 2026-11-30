use crate::error::AppError;
use crate::services::env_checker::{check_env_conflicts as check_conflicts, EnvConflict};
use crate::services::env_manager::{
    delete_env_vars as delete_vars, restore_from_backup, BackupInfo,
};

/// Check environment variable conflicts for a specific app
#[tauri::command]
#[specta::specta]
pub fn check_env_conflicts(app: String) -> Result<Vec<EnvConflict>, AppError> {
    // 前端只展示遮蔽后的值
    (check_conflicts(&app).map(crate::services::env_checker::masked)).map_err(AppError::from)
}

/// Delete environment variables with backup
#[tauri::command]
#[specta::specta]
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, AppError> {
    // 前端传回的是遮蔽值：备份前用真实值替换，保证之后可以完整恢复
    let real = crate::services::env_checker::resolve_real_values(conflicts);
    let mut info = delete_vars(real)?;
    info.conflicts = crate::services::env_checker::masked(info.conflicts);
    Ok(info)
}

/// Restore environment variables from backup file
#[tauri::command]
#[specta::specta]
pub fn restore_env_backup(backup_path: String) -> Result<(), AppError> {
    (restore_from_backup(backup_path)).map_err(AppError::from)
}
