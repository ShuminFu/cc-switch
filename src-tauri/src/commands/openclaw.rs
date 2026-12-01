use std::collections::HashMap;
use tauri::State;

use crate::openclaw_config;
use crate::store::AppState;

// ============================================================================
// OpenClaw Provider Commands (migrated from provider.rs)
// ============================================================================

/// Import providers from OpenClaw live config to database.
///
/// OpenClaw uses additive mode — users may already have providers
/// configured in openclaw.json.
#[tauri::command]
pub async fn import_openclaw_providers_from_live(
    state: State<'_, AppState>,
) -> Result<usize, String> {
    super::run_blocking(|| {
        crate::services::provider::import_openclaw_providers_from_live(state.inner())
            .map_err(|e| e.to_string())
    })
}

/// Get provider IDs in the OpenClaw live config.
#[tauri::command]
pub async fn get_openclaw_live_provider_ids() -> Result<Vec<String>, String> {
    super::run_blocking(|| {
        openclaw_config::get_providers()
            .map(|providers| providers.keys().cloned().collect())
            .map_err(|e| e.to_string())
    })
}

/// Get a single OpenClaw provider fragment from live config.
#[tauri::command]
pub async fn get_openclaw_live_provider(
    #[allow(non_snake_case)] providerId: String,
) -> Result<Option<serde_json::Value>, String> {
    super::run_blocking(|| openclaw_config::get_provider(&providerId).map_err(|e| e.to_string()))
}

/// Scan openclaw.json for known configuration hazards.
#[tauri::command]
pub async fn scan_openclaw_config_health(
) -> Result<Vec<openclaw_config::OpenClawHealthWarning>, String> {
    super::run_blocking(|| {
        openclaw_config::scan_openclaw_config_health().map_err(|e| e.to_string())
    })
}

// ============================================================================
// Agents Configuration Commands
// ============================================================================

/// Get OpenClaw default model config (agents.defaults.model)
#[tauri::command]
pub async fn get_openclaw_default_model(
) -> Result<Option<openclaw_config::OpenClawDefaultModel>, String> {
    super::run_blocking(|| openclaw_config::get_default_model().map_err(|e| e.to_string()))
}

/// Set OpenClaw default model config (agents.defaults.model)
#[tauri::command]
pub async fn set_openclaw_default_model(
    model: openclaw_config::OpenClawDefaultModel,
) -> Result<openclaw_config::OpenClawWriteOutcome, String> {
    super::run_blocking(|| openclaw_config::set_default_model(&model).map_err(|e| e.to_string()))
}

/// Get OpenClaw model catalog/allowlist (agents.defaults.models)
#[tauri::command]
pub async fn get_openclaw_model_catalog(
) -> Result<Option<HashMap<String, openclaw_config::OpenClawModelCatalogEntry>>, String> {
    super::run_blocking(|| openclaw_config::get_model_catalog().map_err(|e| e.to_string()))
}

/// Set OpenClaw model catalog/allowlist (agents.defaults.models)
#[tauri::command]
pub async fn set_openclaw_model_catalog(
    catalog: HashMap<String, openclaw_config::OpenClawModelCatalogEntry>,
) -> Result<openclaw_config::OpenClawWriteOutcome, String> {
    super::run_blocking(|| openclaw_config::set_model_catalog(&catalog).map_err(|e| e.to_string()))
}

/// Get full agents.defaults config (all fields)
#[tauri::command]
pub async fn get_openclaw_agents_defaults(
) -> Result<Option<openclaw_config::OpenClawAgentsDefaults>, String> {
    super::run_blocking(|| openclaw_config::get_agents_defaults().map_err(|e| e.to_string()))
}

/// Set full agents.defaults config (all fields)
#[tauri::command]
pub async fn set_openclaw_agents_defaults(
    defaults: openclaw_config::OpenClawAgentsDefaults,
) -> Result<openclaw_config::OpenClawWriteOutcome, String> {
    super::run_blocking(|| {
        openclaw_config::set_agents_defaults(&defaults).map_err(|e| e.to_string())
    })
}

// ============================================================================
// Env Configuration Commands
// ============================================================================

/// Get OpenClaw env config (env section of openclaw.json)
#[tauri::command]
pub async fn get_openclaw_env() -> Result<openclaw_config::OpenClawEnvConfig, String> {
    super::run_blocking(|| openclaw_config::get_env_config().map_err(|e| e.to_string()))
}

/// Set OpenClaw env config (env section of openclaw.json)
#[tauri::command]
pub async fn set_openclaw_env(
    env: openclaw_config::OpenClawEnvConfig,
) -> Result<openclaw_config::OpenClawWriteOutcome, String> {
    super::run_blocking(|| openclaw_config::set_env_config(&env).map_err(|e| e.to_string()))
}

// ============================================================================
// Tools Configuration Commands
// ============================================================================

/// Get OpenClaw tools config (tools section of openclaw.json)
#[tauri::command]
pub async fn get_openclaw_tools() -> Result<openclaw_config::OpenClawToolsConfig, String> {
    super::run_blocking(|| openclaw_config::get_tools_config().map_err(|e| e.to_string()))
}

/// Set OpenClaw tools config (tools section of openclaw.json)
#[tauri::command]
pub async fn set_openclaw_tools(
    tools: openclaw_config::OpenClawToolsConfig,
) -> Result<openclaw_config::OpenClawWriteOutcome, String> {
    super::run_blocking(|| openclaw_config::set_tools_config(&tools).map_err(|e| e.to_string()))
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        import_openclaw_providers_from_live,
        get_openclaw_live_provider_ids,
        get_openclaw_live_provider,
        scan_openclaw_config_health,
        get_openclaw_default_model,
        set_openclaw_default_model,
        get_openclaw_model_catalog,
        set_openclaw_model_catalog,
        get_openclaw_agents_defaults,
        set_openclaw_agents_defaults,
        get_openclaw_env,
        set_openclaw_env,
        get_openclaw_tools,
        set_openclaw_tools,
    ]
}
