//! Passthrough routes for additive and declarative apps (RT-01, RT-02, CA-18).

use crate::error::AppError;
use crate::proxy::passthrough::{PassthroughEntry, PassthroughSettings};
use crate::store::AppState;

/// Passthrough settings of an additive app (per provider) or a declarative
/// app (one switch).
#[tauri::command]
pub async fn get_proxy_passthrough(
    state: tauri::State<'_, AppState>,
    app: String,
) -> Result<PassthroughSettings, AppError> {
    Ok(state.proxy_service.get_passthrough_settings(&app)?)
}

/// Route one additive provider through the proxy and set its fallbacks.
#[tauri::command]
pub async fn set_proxy_passthrough_provider(
    state: tauri::State<'_, AppState>,
    app: String,
    provider_id: String,
    entry: PassthroughEntry,
) -> Result<PassthroughSettings, AppError> {
    Ok(state
        .proxy_service
        .set_passthrough_provider(&app, &provider_id, entry)
        .await?)
}

/// Route a declarative app's current provider through the proxy.
#[tauri::command]
pub async fn set_declarative_proxy_passthrough(
    state: tauri::State<'_, AppState>,
    app: String,
    enabled: bool,
) -> Result<PassthroughSettings, AppError> {
    Ok(state
        .proxy_service
        .set_declarative_passthrough(&app, enabled)
        .await?)
}
