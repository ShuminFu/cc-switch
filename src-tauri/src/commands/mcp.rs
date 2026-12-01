#![allow(non_snake_case)]
use crate::error::AppError;

use indexmap::IndexMap;
use std::collections::HashMap;

use serde::Serialize;
use tauri::State;

use crate::app_config::AppType;
use crate::claude_mcp;
use crate::services::McpService;
use crate::store::AppState;

/// 获取 Claude MCP 状态
#[tauri::command]
#[specta::specta]
pub async fn get_claude_mcp_status() -> Result<claude_mcp::McpStatus, AppError> {
    (claude_mcp::get_mcp_status().map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 读取 mcp.json 文本内容
#[tauri::command]
#[specta::specta]
pub async fn read_claude_mcp_config() -> Result<Option<String>, AppError> {
    (claude_mcp::read_mcp_json().map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 新增或更新一个 MCP 服务器条目
#[tauri::command]
#[specta::specta]
pub async fn upsert_claude_mcp_server(
    id: String,
    spec: serde_json::Value,
) -> Result<bool, AppError> {
    (claude_mcp::upsert_mcp_server(&id, spec).map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 删除一个 MCP 服务器条目
#[tauri::command]
#[specta::specta]
pub async fn delete_claude_mcp_server(id: String) -> Result<bool, AppError> {
    (claude_mcp::delete_mcp_server(&id).map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 校验命令是否在 PATH 中可用（不执行）
#[tauri::command]
#[specta::specta]
pub async fn validate_mcp_command(cmd: String) -> Result<bool, AppError> {
    (claude_mcp::validate_command_in_path(&cmd).map_err(|e| e.to_string())).map_err(AppError::from)
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpConfigResponse {
    pub config_path: String,
    pub servers: HashMap<String, serde_json::Value>,
}

/// 获取 MCP 配置（来自 ~/.cc-switch/config.json）
use std::str::FromStr;

#[tauri::command]
#[specta::specta]
#[allow(deprecated)] // 兼容层命令，内部调用已废弃的 Service 方法
pub async fn get_mcp_config(
    state: State<'_, AppState>,
    app: String,
) -> Result<McpConfigResponse, AppError> {
    let config_path = crate::config::get_app_config_path()
        .to_string_lossy()
        .to_string();
    let app_ty = AppType::from_str(&app).map_err(|e| e.to_string())?;
    let servers = McpService::get_servers(&state, app_ty).map_err(|e| e.to_string())?;
    Ok(McpConfigResponse {
        config_path,
        servers,
    })
}

/// 在 config.json 中新增或更新一个 MCP 服务器定义
/// [已废弃] 该命令仍然使用旧的分应用API，会转换为统一结构
#[tauri::command]
#[specta::specta]
pub async fn upsert_mcp_server_in_config(
    state: State<'_, AppState>,
    app: String,
    id: String,
    spec: serde_json::Value,
    sync_other_side: Option<bool>,
) -> Result<bool, AppError> {
    use crate::app_config::McpServer;

    let app_ty = AppType::from_str(&app).map_err(|e| e.to_string())?;

    // 读取现有的服务器（如果存在）
    let existing_server = {
        let servers = state.db.get_all_mcp_servers().map_err(|e| e.to_string())?;
        servers.get(&id).cloned()
    };

    // 构建新的统一服务器结构
    let mut new_server = if let Some(mut existing) = existing_server {
        // 更新现有服务器
        existing.server = spec.clone();
        existing.apps.set_enabled_for(&app_ty, true);
        existing
    } else {
        // 创建新服务器
        let mut apps = crate::app_config::McpApps::default();
        apps.set_enabled_for(&app_ty, true);

        // 尝试从 spec 中提取 name，否则使用 id
        let name = spec
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(&id)
            .to_string();

        McpServer {
            id: id.clone(),
            name,
            server: spec,
            apps,
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        }
    };

    // 如果 sync_other_side 为 true，也启用其他应用
    if sync_other_side.unwrap_or(false) {
        new_server.apps.claude = true;
        new_server.apps.codex = true;
        new_server.apps.gemini = true;
        new_server.apps.opencode = true;
    }

    (McpService::upsert_server(&state, new_server)
        .map(|_| true)
        .map_err(|e| e.to_string()))
    .map_err(AppError::from)
}

/// 在 config.json 中删除一个 MCP 服务器定义
#[tauri::command]
#[specta::specta]
pub async fn delete_mcp_server_in_config(
    state: State<'_, AppState>,
    _app: String, // 参数保留用于向后兼容，但在统一结构中不再需要
    id: String,
) -> Result<bool, AppError> {
    (McpService::delete_server(&state, &id).map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 设置启用状态并同步到客户端配置
#[tauri::command]
#[specta::specta]
#[allow(deprecated)] // 兼容层命令，内部调用已废弃的 Service 方法
pub async fn set_mcp_enabled(
    state: State<'_, AppState>,
    app: String,
    id: String,
    enabled: bool,
) -> Result<bool, AppError> {
    let app_ty = AppType::from_str(&app).map_err(|e| e.to_string())?;
    (McpService::set_enabled(&state, app_ty, &id, enabled).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

// ============================================================================
// v3.7.0 新增：统一 MCP 管理命令
// ============================================================================

use crate::app_config::McpServer;

/// 获取所有 MCP 服务器（统一结构）
#[tauri::command]
#[specta::specta]
pub async fn get_mcp_servers(
    state: State<'_, AppState>,
) -> Result<IndexMap<String, McpServer>, AppError> {
    (McpService::get_all_servers(&state).map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 添加或更新 MCP 服务器
#[tauri::command]
#[specta::specta]
pub async fn upsert_mcp_server(
    state: State<'_, AppState>,
    server: McpServer,
) -> Result<(), AppError> {
    (McpService::upsert_server(&state, server).map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 删除 MCP 服务器
#[tauri::command]
#[specta::specta]
pub async fn delete_mcp_server(state: State<'_, AppState>, id: String) -> Result<bool, AppError> {
    (McpService::delete_server(&state, &id).map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 切换 MCP 服务器在指定应用的启用状态
#[tauri::command]
#[specta::specta]
pub async fn toggle_mcp_app(
    state: State<'_, AppState>,
    server_id: String,
    app: String,
    enabled: bool,
) -> Result<(), AppError> {
    let app_ty = AppType::from_str(&app).map_err(|e| e.to_string())?;
    let seq = crate::services::activity_log::begin();
    (McpService::toggle_app(&state, &server_id, app_ty.clone(), enabled)
        .map_err(|e| e.to_string()))
    .map_err(AppError::from)?;
    crate::services::activity_log::record(
        seq,
        Some(&app_ty),
        "mcpToggle",
        format!("{server_id}: {}", if enabled { "on" } else { "off" }),
        Some(crate::services::activity_log::RevertOp::McpToggle {
            server_id: server_id.clone(),
            app: app_ty.as_str().to_string(),
            enabled: !enabled,
        }),
    );
    Ok(())
}

/// 从所有应用导入 MCP 服务器（复用已有的导入逻辑）
#[tauri::command]
#[specta::specta]
pub async fn import_mcp_from_apps(state: State<'_, AppState>) -> Result<usize, AppError> {
    (McpService::import_from_all_apps(&state).map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 最近一次 MCP 导入发现的规格冲突（MCP-11）
#[tauri::command]
#[specta::specta]
pub async fn get_mcp_import_conflicts(
) -> Result<Vec<crate::services::mcp::McpImportConflict>, AppError> {
    Ok(crate::services::mcp::last_import_conflicts())
}

/// MCP 健康检查（MCP-F1）：对已保存的服务器执行 initialize + tools/list。
/// stdio 服务器在超时内运行后会被终止（含子进程），远程服务器只发有界请求。
#[tauri::command]
#[specta::specta]
pub async fn check_mcp_server_health(
    state: State<'_, AppState>,
    id: String,
    timeout_secs: Option<u32>,
) -> Result<crate::services::mcp_health::McpHealthReport, AppError> {
    let server = state
        .db
        .get_all_mcp_servers()?
        .get(&id)
        .cloned()
        .ok_or_else(|| AppError::Message(format!("MCP server not found: {id}")))?;
    let timeout = std::time::Duration::from_secs(
        timeout_secs
            .map(u64::from)
            .unwrap_or(crate::services::mcp_health::DEFAULT_TIMEOUT_SECS),
    );
    let client = crate::proxy::http_client::get();
    crate::services::mcp_health::check_spec(&server.server, timeout, &client).await
}

/// 搜索官方 MCP Registry（MCP-F3）。离线或请求失败时返回可读错误，界面仍可使用内置预设。
#[tauri::command]
#[specta::specta]
pub async fn search_mcp_registry(
    query: String,
    cursor: Option<String>,
    limit: Option<u32>,
) -> Result<crate::services::mcp_registry::McpRegistryPage, AppError> {
    use crate::services::mcp_registry::{search, HttpRegistry, OFFICIAL_REGISTRY_URL};
    let source = HttpRegistry {
        base_url: OFFICIAL_REGISTRY_URL.to_string(),
        client: crate::proxy::http_client::get(),
    };
    search(&source, &query, cursor.as_deref(), limit).await
}
