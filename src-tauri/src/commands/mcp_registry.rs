//! MCP registry browsing and server health checks (PL-12).

use std::collections::HashMap;

use tauri::State;

use crate::error::AppError;
use crate::services::mcp_health::{self, McpHealthResult};
use crate::services::mcp_project::{self, ProjectMcpApp, ProjectMcpState};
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

/// EX-02: the MCP servers in a project's `.mcp.json` / `.gemini/settings.json`.
#[tauri::command]
pub async fn get_project_mcp(
    project_dir: String,
    state: State<'_, AppState>,
) -> Result<ProjectMcpState, AppError> {
    mcp_project::status(&state.db, &project_dir)
}

/// EX-02: write exactly `server_ids` into the project file of `app`
/// (secrets as `${VAR}` references; hand-written entries are kept).
#[tauri::command]
pub async fn set_project_mcp(
    project_dir: String,
    app: ProjectMcpApp,
    server_ids: Vec<String>,
    state: State<'_, AppState>,
) -> Result<ProjectMcpState, AppError> {
    mcp_project::set_servers(&state.db, &project_dir, app, &server_ids)
}
