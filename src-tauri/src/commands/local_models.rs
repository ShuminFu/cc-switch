//! Local model runtimes (PL-07): discovery and one-click providers.

use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::local_models::{self, LocalRuntime, LocalServer};
use crate::services::ProviderService;
use crate::store::AppState;

/// Running Ollama / LM Studio / llama.cpp servers on their default ports.
/// Only runs when the UI asks (never at startup); bounded to 200 ms.
#[tauri::command]
pub async fn discover_local_models() -> Result<Vec<LocalServer>, AppError> {
    Ok(local_models::discover().await)
}

/// Zero-cost health probe of a local server (lists models, runs none).
#[tauri::command]
pub async fn probe_local_model_server(
    runtime: LocalRuntime,
    base_url: String,
) -> Result<Option<LocalServer>, AppError> {
    Ok(local_models::probe(runtime, &base_url, local_models::PROBE_TIMEOUT).await)
}

/// Create a provider for `model` on a local server (added like a provider
/// from the form, through `ProviderService::add`).
#[tauri::command]
pub async fn add_local_model_provider(
    state: State<'_, AppState>,
    app: String,
    runtime: LocalRuntime,
    base_url: String,
    model: String,
) -> Result<Provider, AppError> {
    let app_type = AppType::from_str(&app)?;
    let provider = local_models::build_provider(&app_type, runtime, &base_url, &model)?;
    let state = state.inner().clone();
    let saved = provider.clone();
    tauri::async_runtime::spawn_blocking(move || {
        ProviderService::add(&state, app_type, provider, true)
    })
    .await
    .map_err(|e| AppError::Message(format!("background task failed: {e}")))??;
    Ok(saved)
}
