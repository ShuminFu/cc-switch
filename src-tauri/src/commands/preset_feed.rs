//! Signed remote preset feed commands (FEAT-05).

use crate::error::AppError;
use crate::services::preset_feed::{self, PresetFeedStatus};
use crate::store::AppState;
use tauri::State;

/// Feed status plus the verified payload the frontend merges into the bundled
/// presets. `payload` is `None` when updates are off or no feed has verified.
#[tauri::command]
#[specta::specta]
pub fn get_preset_feed_status() -> Result<PresetFeedStatus, AppError> {
    Ok(preset_feed::status())
}

/// "Check now": fetch, verify and activate the feed. A failed check keeps the
/// current presets and reports the reason in `lastError`.
#[tauri::command]
#[specta::specta]
pub async fn check_preset_feed_now(
    state: State<'_, AppState>,
) -> Result<PresetFeedStatus, AppError> {
    if !preset_feed::feed_enabled() {
        return Err(AppError::InvalidInput(
            "Preset updates are turned off".to_string(),
        ));
    }
    Ok(preset_feed::check_now(Some(state.db.clone())).await)
}
