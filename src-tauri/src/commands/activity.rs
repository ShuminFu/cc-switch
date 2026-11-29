//! Activity center commands (FEAT-15).

use tauri::State;

use crate::database::ActivityEvent;
use crate::error::AppError;
use crate::store::AppState;

#[tauri::command]
pub async fn list_activity(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Result<Vec<ActivityEvent>, AppError> {
    state.db.list_activity(limit.unwrap_or(100))
}

#[tauri::command]
pub async fn get_unread_activity_count(state: State<'_, AppState>) -> Result<i64, AppError> {
    state.db.unread_activity_count()
}

#[tauri::command]
pub async fn mark_all_activity_read(state: State<'_, AppState>) -> Result<usize, AppError> {
    state.db.mark_all_activity_read()
}

#[tauri::command]
pub async fn clear_activity(state: State<'_, AppState>) -> Result<usize, AppError> {
    state.db.clear_activity()
}
