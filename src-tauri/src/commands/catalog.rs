//! Remote preset & pricing catalog commands (FEAT-08).

use tauri::State;

use crate::error::AppError;
use crate::services::catalog::{self, CatalogInfo};
use crate::store::AppState;

/// The active catalog (cached remote copy if verified, else bundled).
#[tauri::command]
pub async fn get_catalog() -> Result<CatalogInfo, AppError> {
    tauri::async_runtime::spawn_blocking(catalog::load)
        .await
        .map_err(|e| AppError::Message(e.to_string()))
}

/// Download and verify the latest catalog now.
#[tauri::command]
pub async fn refresh_catalog(state: State<'_, AppState>) -> Result<CatalogInfo, AppError> {
    catalog::refresh(&state.db, true).await
}
