//! Switch history timeline commands (CCS-715).

use tauri::State;

use crate::app_config::AppType;
use crate::services::switch_history::{
    self, RevertResult, RevertTarget, SwitchHistory, SwitchHistoryEntry, SwitchHistoryFileDiff,
};
use crate::store::AppState;

/// Entries, newest first (all apps when `app` is omitted).
#[tauri::command]
pub fn list_switch_history(app: Option<AppType>) -> Vec<SwitchHistoryEntry> {
    SwitchHistory::default_store().list(app.as_ref().map(AppType::as_str))
}

/// Per-file before/after text and unified diff of an entry.
#[tauri::command]
pub fn get_switch_history_diff(id: String) -> Result<Vec<SwitchHistoryFileDiff>, String> {
    SwitchHistory::default_store()
        .diff(&id)
        .map_err(|e| e.to_string())
}

/// Goes back to the state before or after entry `id`, through the switch
/// pipeline (CCS-1015); the post-switch hook emits `provider-switched` and
/// refreshes the tray.
#[tauri::command]
pub async fn revert_switch_history(
    state: State<'_, AppState>,
    id: String,
    target: RevertTarget,
) -> Result<RevertResult, String> {
    let state = state.inner().shared_handle();
    tauri::async_runtime::spawn_blocking(move || switch_history::revert(&state, &id, target))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Reverts every entry of one operation (a profile apply, an import) at
/// once (CCS-1304).
#[tauri::command]
pub async fn revert_switch_history_group(
    state: State<'_, AppState>,
    group_id: String,
    target: RevertTarget,
) -> Result<RevertResult, String> {
    let state = state.inner().shared_handle();
    tauri::async_runtime::spawn_blocking(move || {
        switch_history::revert_group(&state, &group_id, target)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
