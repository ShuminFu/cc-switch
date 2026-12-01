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

/// Per-file before/after text and unified diff of an entry; secrets are
/// masked unless `reveal` (CCS-907).
#[tauri::command]
pub fn get_switch_history_diff(
    state: State<'_, AppState>,
    id: String,
    reveal: Option<bool>,
) -> Result<Vec<SwitchHistoryFileDiff>, String> {
    history_diff_for_display(
        &SwitchHistory::default_store(),
        &state,
        &id,
        reveal.unwrap_or(false),
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn history_diff_for_display(
    history: &SwitchHistory,
    state: &AppState,
    id: &str,
    reveal: bool,
) -> Result<Vec<SwitchHistoryFileDiff>, crate::error::AppError> {
    let mut files = history.diff(id)?;
    if !reveal {
        crate::auth::redact::refresh_known_secrets(&state.db);
        let redact = |text: &str| crate::auth::redact::redact_config_text(text, &[]);
        for file in &mut files {
            file.before = file.before.as_deref().map(redact);
            file.after = file.after.as_deref().map(redact);
            if !file.diff.is_empty() {
                file.diff = crate::services::provider::unified_diff(
                    &file.path,
                    file.before.as_deref().unwrap_or(""),
                    file.after.as_deref().unwrap_or(""),
                );
            }
        }
    }
    Ok(files)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::switch_history::{FilesState, SwitchHistoryKind};
    use std::sync::Arc;

    /// CCS-907: the history diff sent to the webview masks keys unless
    /// revealed.
    #[test]
    fn history_diff_masks_planted_keys_unless_revealed() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("auth.json");
        let paths = vec![file.clone()];
        std::fs::write(&file, "{\"OPENAI_API_KEY\": \"plantedAAAA-before-0001\"}").unwrap();
        let before = FilesState::capture(&paths);
        std::fs::write(&file, "{\"OPENAI_API_KEY\": \"plantedBBBB-after-0002\"}").unwrap();
        let after = FilesState::capture(&paths);
        let history = SwitchHistory::at(tmp.path().join("history"));
        let entry = history
            .record(
                "codex",
                SwitchHistoryKind::Switch,
                (None, None),
                (Some("p".into()), None),
                &before,
                &after,
                10,
            )
            .unwrap()
            .unwrap();
        let state = AppState::new(Arc::new(crate::database::Database::memory().unwrap()));

        let masked = history_diff_for_display(&history, &state, &entry.id, false).unwrap();
        let text = serde_json::to_string(&masked).unwrap();
        assert!(
            !text.contains("plantedAAAA") && !text.contains("plantedBBBB"),
            "{text}"
        );
        assert!(masked[0].diff.contains("pla…0002"), "{}", masked[0].diff);

        let revealed = history_diff_for_display(&history, &state, &entry.id, true).unwrap();
        assert!(revealed[0].diff.contains("plantedBBBB-after-0002"));
    }
}
