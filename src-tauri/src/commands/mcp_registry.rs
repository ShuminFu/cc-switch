//! MCP registry browsing and server health checks (PL-12).

use std::collections::HashMap;

use tauri::State;

use crate::error::AppError;
use crate::services::mcp_health::{self, McpHealthResult};
use crate::services::mcp_registry::{self, McpRegistryInfo};
use crate::store::AppState;

/// The registry list (configured URL, else last download, else bundled).
/// Browsing never installs or starts anything.
#[tauri::command]
pub async fn get_mcp_registry(
    refresh: bool,
    state: State<'_, AppState>,
) -> Result<McpRegistryInfo, AppError> {
    mcp_registry::load(&state.db, refresh).await
}

#[tauri::command]
pub async fn get_mcp_registry_url(state: State<'_, AppState>) -> Result<Option<String>, AppError> {
    mcp_registry::get_url(&state.db)
}

#[tauri::command]
pub async fn set_mcp_registry_url(
    url: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    mcp_registry::set_url(&state.db, url.as_deref())
}

/// Start a configured server isolated (10 s limit, process tree killed) or
/// ping its URL, list its tools and cache the result.
#[tauri::command]
pub async fn test_mcp_server(
    id: String,
    state: State<'_, AppState>,
) -> Result<McpHealthResult, AppError> {
    mcp_health::check_configured(&state.db, &id).await
}

/// Cached health results by server id.
#[tauri::command]
pub async fn get_mcp_health(
    state: State<'_, AppState>,
) -> Result<HashMap<String, McpHealthResult>, AppError> {
    mcp_health::cached(&state.db)
}
