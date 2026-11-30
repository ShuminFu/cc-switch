//! MCP server health check commands (CCS-720).

use std::collections::HashMap;

use tauri::State;

use crate::services::mcp_health::{self, McpHealth, DEFAULT_TIMEOUT, UNAPPROVED_TAG};
use crate::services::McpService;
use crate::store::AppState;

/// Last known health per server id.
#[tauri::command]
pub fn get_mcp_health() -> HashMap<String, McpHealth> {
    mcp_health::cached()
}

/// Checks one server now (unapproved deep-link servers are not started).
#[tauri::command]
pub async fn check_mcp_server_health(
    state: State<'_, AppState>,
    id: String,
) -> Result<McpHealth, String> {
    let server = state
        .db
        .get_all_mcp_servers()
        .map_err(|e| e.to_string())?
        .shift_remove(&id)
        .ok_or_else(|| format!("MCP server {id} not found"))?;
    Ok(mcp_health::check_server(&server, DEFAULT_TIMEOUT).await)
}

/// Checks every server now.
#[tauri::command]
pub async fn check_all_mcp_health(state: State<'_, AppState>) -> Result<Vec<McpHealth>, String> {
    let servers = state
        .db
        .get_all_mcp_servers()
        .map_err(|e| e.to_string())?
        .into_values()
        .collect();
    Ok(mcp_health::check_all(servers, DEFAULT_TIMEOUT).await)
}

/// Approves a server imported via deep link, so health checks may run it.
#[tauri::command]
pub fn approve_mcp_server(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let mut server = state
        .db
        .get_all_mcp_servers()
        .map_err(|e| e.to_string())?
        .shift_remove(&id)
        .ok_or_else(|| format!("MCP server {id} not found"))?;
    let before = server.tags.len();
    server.tags.retain(|t| t != UNAPPROVED_TAG);
    if server.tags.len() == before {
        return Ok(false);
    }
    McpService::upsert_server(&state, server).map_err(|e| e.to_string())?;
    Ok(true)
}
