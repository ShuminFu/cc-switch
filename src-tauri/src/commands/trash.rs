//! Trash commands (FEAT-16): list, restore and permanently delete snapshots
//! of deleted providers and MCP servers.

use tauri::State;

use crate::error::AppError;
use crate::services::trash::{self, TrashItem};
use crate::store::AppState;

#[tauri::command]
pub async fn list_trash() -> Result<Vec<TrashItem>, AppError> {
    tauri::async_runtime::spawn_blocking(trash::list)
        .await
        .map_err(|e| AppError::Message(e.to_string()))
}

#[tauri::command]
pub async fn restore_trash_item(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || trash::restore(&state, &id))
        .await
        .map_err(|e| AppError::Message(e.to_string()))?
}

#[tauri::command]
pub async fn delete_trash_item(id: String) -> Result<(), AppError> {
    trash::delete_permanently(&id)
}

#[tauri::command]
pub async fn empty_trash() -> Result<usize, AppError> {
    trash::empty()
}
