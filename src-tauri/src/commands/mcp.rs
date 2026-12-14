#![allow(non_snake_case)]

use indexmap::IndexMap;
use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::error::CommandError;
use crate::services::McpService;
use crate::store::AppState;

// ============================================================================
// 统一 MCP 管理命令
// ============================================================================

use crate::app_config::McpServer;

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
) -> Result<(), CommandError> {
    let state = state.inner().clone();
    // Structured error: validation failures reach the form with their i18n key.
    tauri::async_runtime::spawn_blocking(move || McpService::upsert_server(&state, server))
        .await
        .map_err(|e| CommandError::new("internal", e.to_string()))?
        .map_err(CommandError::from)
}

/// 删除 MCP 服务器
#[tauri::command]
pub async fn delete_mcp_server(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let state = state.inner().clone();
    run_blocking(move || McpService::delete_server(&state, &id)).await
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
    let state = state.inner().clone();
    run_blocking(move || McpService::toggle_app(&state, &server_id, app_ty, enabled)).await
}

/// 从所有应用导入 MCP 服务器（复用已有的导入逻辑）
#[tauri::command]
pub async fn import_mcp_from_apps(
    state: State<'_, AppState>,
) -> Result<crate::services::mcp::McpImportReport, String> {
    let state = state.inner().clone();
    run_blocking(move || Ok(McpService::import_from_all_apps_with_report(&state))).await
}

/// Run live-config file I/O off the async runtime's worker threads.
async fn run_blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, crate::error::AppError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
