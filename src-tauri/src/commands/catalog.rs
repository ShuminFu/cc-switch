//! Remote preset & pricing catalog commands (FEAT-08).

use tauri::State;

use crate::error::AppError;
use crate::services::catalog::{self, CatalogInfo};
use crate::services::declarative_apps::plugins;
use crate::store::AppState;

/// The active catalog (cached remote copy if verified, else bundled).
#[tauri::command]
/// PL-05: presets of enabled plugins are appended per app.
pub async fn get_catalog(state: State<'_, AppState>) -> Result<CatalogInfo, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut info = catalog::load();
        let enabled = plugins::enabled_ids(&db);
        if !enabled.is_empty() {
            let loaded = crate::services::declarative_apps::scan_plugins();
            plugins::merge_presets(&mut info.presets, &loaded, &enabled);
        }
        info
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))
}

/// Download and verify the latest catalog now.
#[tauri::command]
pub async fn refresh_catalog(state: State<'_, AppState>) -> Result<CatalogInfo, AppError> {
    catalog::refresh(&state.db, true).await
}
