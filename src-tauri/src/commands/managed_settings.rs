//! Managed / enterprise settings detection (CCS-719).

use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::managed_settings::{self, ManagedOverview};
use crate::store::AppState;

/// Managed settings files of `app` found on this machine and, per provider,
/// the keys they override (for the "managed by your organisation" badge).
#[tauri::command]
pub async fn get_managed_settings_overview(
    state: State<'_, AppState>,
    app: String,
) -> Result<ManagedOverview, String> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    let providers = state
        .db
        .get_all_providers(app_type.as_str())
        .map_err(|e| e.to_string())?;
    let sources = tauri::async_runtime::spawn_blocking(managed_settings::detect)
        .await
        .map_err(|e| e.to_string())?;
    Ok(managed_settings::overrides_for_providers(
        &app_type,
        providers.values(),
        sources,
    ))
}
