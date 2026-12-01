//! Live-config safety commands: switch preview (LIVE-F1), external-edit
//! detection (LIVE-F2), backup browser (LIVE-F3) and the activity log (UX-F7).

use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::activity_log::{self, ActivityEntry, RevertOutcome};
use crate::services::live_config::{self, ExternalEdit, LiveBackupFile, SwitchPreview};
use crate::services::live_diff::LiveFileDiff;
use crate::store::AppState;

fn app_type(app: &str) -> Result<AppType, AppError> {
    AppType::from_str(app)
}

/// Dry run of a provider switch: redacted per-file diffs, nothing is written
#[tauri::command]
#[specta::specta]
pub fn preview_provider_switch(
    state: State<'_, AppState>,
    app: String,
    id: String,
) -> Result<SwitchPreview, AppError> {
    live_config::preview_switch(&state, &app_type(&app)?, &id)
}

/// Live files of `app` edited outside CC Switch since its last write
#[tauri::command]
#[specta::specta]
pub fn check_live_external_edits(app: String) -> Result<Vec<ExternalEdit>, AppError> {
    Ok(live_config::check_external_edits(&app_type(&app)?))
}

/// Keep the external edits as they are and stop reporting them
#[tauri::command]
#[specta::specta]
pub fn keep_live_external_edits(app: String) -> Result<(), AppError> {
    live_config::acknowledge_external_edits(&app_type(&app)?);
    Ok(())
}

/// Import the external edits into the current provider
#[tauri::command]
#[specta::specta]
pub fn import_live_external_edits(state: State<'_, AppState>, app: String) -> Result<(), AppError> {
    live_config::import_external_edits(&state, &app_type(&app)?)
}

/// Discard the external edits by rewriting the live files from the current provider
#[tauri::command]
#[specta::specta]
pub async fn discard_live_external_edits(
    state: State<'_, AppState>,
    app: String,
) -> Result<Vec<ExternalEdit>, AppError> {
    let app_type = app_type(&app)?;
    let seq = activity_log::begin();
    let remaining = live_config::discard_external_edits(&state, &app_type).await?;
    activity_log::record(
        seq,
        Some(&app_type),
        "externalDiscard",
        "",
        Some(activity_log::RevertOp::RestoreFiles),
    );
    Ok(remaining)
}

#[tauri::command]
#[specta::specta]
pub fn list_live_backups(app: String) -> Result<Vec<LiveBackupFile>, AppError> {
    Ok(live_config::list_live_backups(&app_type(&app)?))
}

/// Redacted diff of what restoring the backup would change
#[tauri::command]
#[specta::specta]
pub fn diff_live_backup(app: String, path: String, id: String) -> Result<LiveFileDiff, AppError> {
    live_config::diff_live_backup(&app_type(&app)?, &path, &id)
}

#[tauri::command]
#[specta::specta]
pub fn restore_live_backup(app: String, path: String, id: String) -> Result<(), AppError> {
    let app_type = app_type(&app)?;
    let seq = activity_log::begin();
    live_config::restore_live_backup(&app_type, &path, &id)?;
    activity_log::record(
        seq,
        Some(&app_type),
        "backupRestore",
        path,
        Some(activity_log::RevertOp::RestoreFiles),
    );
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn list_activity_log(limit: Option<u32>) -> Result<Vec<ActivityEntry>, AppError> {
    Ok(activity_log::list(limit.map(|l| l as usize)))
}

/// Reverts an activity entry. File restores answer `conflict` without changing
/// anything when a file changed afterwards, unless `force` is true.
#[tauri::command]
#[specta::specta]
pub async fn revert_activity(
    state: State<'_, AppState>,
    id: String,
    force: Option<bool>,
) -> Result<RevertOutcome, AppError> {
    activity_log::revert(&state, &id, force.unwrap_or(false)).await
}
