#![allow(non_snake_case)]

use indexmap::IndexMap;
use std::str::FromStr;

use tauri::State;

use crate::app_config::{AppType, McpServer};
use crate::error::AppError;
use crate::services::mcp::McpImportResult;
use crate::services::McpService;
use crate::store::AppState;

// ============================================================================
// 统一 MCP 管理命令
// ============================================================================

/// 获取所有 MCP 服务器（统一结构）
#[tauri::command]
pub async fn get_mcp_servers(
    state: State<'_, AppState>,
) -> Result<IndexMap<String, McpServer>, String> {
    McpService::get_all_servers(&state).map_err(|e| e.to_string())
}

/// 添加或更新 MCP 服务器
#[tauri::command]
pub async fn upsert_mcp_server(
    state: State<'_, AppState>,
    server: McpServer,
) -> Result<(), String> {
    McpService::upsert_server(&state, server).map_err(|e| e.to_string())
}

/// 删除 MCP 服务器
#[tauri::command]
pub async fn delete_mcp_server(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    McpService::delete_server(&state, &id).map_err(|e| e.to_string())
}

/// 切换 MCP 服务器在指定应用的启用状态
#[tauri::command]
pub async fn toggle_mcp_app(
    state: State<'_, AppState>,
    server_id: String,
    app: String,
    enabled: bool,
) -> Result<(), String> {
    let app_ty = AppType::from_str(&app).map_err(|e| e.to_string())?;
    McpService::toggle_app(&state, &server_id, app_ty, enabled).map_err(|e| e.to_string())
}

/// 从所有应用导入 MCP 服务器（复用已有的导入逻辑）
#[tauri::command]
pub async fn import_mcp_from_apps(state: State<'_, AppState>) -> Result<usize, String> {
    McpService::import_from_all_apps(&state).map_err(|e| e.to_string())
}

/// 从粘贴的 JSON（`{"mcpServers": {...}}`、`{id: spec}` 或 `"id": {...}` 片段）
/// 批量导入 MCP 服务器，并为所选应用启用
#[tauri::command]
pub async fn import_mcp_servers_from_json(
    state: State<'_, AppState>,
    content: String,
    apps: Vec<String>,
) -> Result<McpImportResult, String> {
    if apps.is_empty() {
        return Err(AppError::InvalidInput("At least one app must be selected".to_string()).into());
    }
    let target_apps = crate::deeplink::parse_mcp_apps(&apps.join(",")).map_err(String::from)?;
    let app_state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        McpService::import_from_json_text(&app_state, &content, &target_apps)
    })
    .await
    .map_err(|e| format!("导入 MCP 服务器失败: {e}"))?
    .map_err(String::from)
}
