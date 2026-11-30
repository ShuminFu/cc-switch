//! Switch history timeline commands (CCS-715).

use tauri::{AppHandle, Emitter, State};

use crate::app_config::AppType;
use crate::services::switch_history::{
    self, RevertTarget, SwitchHistory, SwitchHistoryEntry, SwitchHistoryFileDiff,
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

/// Restores the files of entry `id` as they were before or after it.
#[tauri::command]
pub async fn revert_switch_history(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    id: String,
    target: RevertTarget,
) -> Result<SwitchHistoryEntry, String> {
    let entry = switch_history::revert(&state, &id, target)
        .await
        .map_err(|e| e.to_string())?;
    let provider_id = entry.to_id.clone().unwrap_or_default();
    let (proxy_enabled, auto_failover_enabled) = state.db.get_proxy_flags_sync(&entry.app);
    if let Err(e) = app_handle.emit(
        "provider-switched",
        serde_json::json!({
            "appType": entry.app,
            "proxyEnabled": proxy_enabled,
            "autoFailoverEnabled": auto_failover_enabled,
            "providerId": provider_id,
        }),
    ) {
        log::error!("Failed to emit provider-switched after a revert: {e}");
    }
    Ok(entry)
}
