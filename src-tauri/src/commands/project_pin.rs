//! Per-project provider pins (AG-01).

use std::str::FromStr;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::project_pin::{self, PinOutcome, ProjectPin};
use crate::store::AppState;

#[tauri::command]
pub async fn list_project_pins(project_dir: String) -> Result<Vec<ProjectPin>, AppError> {
    project_pin::list(&project_dir)
}

#[tauri::command]
pub async fn pin_project_provider(
    state: tauri::State<'_, AppState>,
    project_dir: String,
    app: String,
    provider: String,
) -> Result<PinOutcome, AppError> {
    let app = AppType::from_str(&app)?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        project_pin::pin(&state, &project_dir, &app, &provider)
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))?
}

#[tauri::command]
pub async fn unpin_project_provider(
    state: tauri::State<'_, AppState>,
    project_dir: String,
    app: String,
) -> Result<(), AppError> {
    let app = AppType::from_str(&app)?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || project_pin::unpin(&state, &project_dir, &app))
        .await
        .map_err(|e| AppError::Message(e.to_string()))?
}
