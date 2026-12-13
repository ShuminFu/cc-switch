//! GitHub Copilot Tauri Commands
//!
//! 登录、账号管理与状态查询通过通用 `auth_*` 命令（参见 `commands::auth`）暴露，
//! 此处定义 State wrapper 以及 Copilot 专属的模型列表与使用量查询命令。

use crate::proxy::providers::copilot_auth::{
    CopilotAuthManager, CopilotModel, CopilotUsageResponse,
};
use std::sync::Arc;
use tauri::State;

/// Copilot 认证状态
///
/// `CopilotAuthManager` is internally synchronised (per-field locks plus
/// per-account refresh/endpoint mutexes), so the managed state holds it
/// directly: a slow login poll can no longer stall proxy requests behind an
/// outer write lock, and a slow token refresh can no longer block the UI.
pub struct CopilotAuthState(pub Arc<CopilotAuthManager>);

// ==================== 模型和使用量 ====================

/// 获取 Copilot 可用模型列表（向后兼容：使用第一个账号）
#[tauri::command]
pub async fn copilot_get_models(
    state: State<'_, CopilotAuthState>,
) -> Result<Vec<CopilotModel>, String> {
    state.0.fetch_models().await.map_err(|e| e.to_string())
}

/// 获取指定账号的 Copilot 可用模型列表
#[tauri::command(rename_all = "camelCase")]
pub async fn copilot_get_models_for_account(
    account_id: String,
    state: State<'_, CopilotAuthState>,
) -> Result<Vec<CopilotModel>, String> {
    state
        .0
        .fetch_models_for_account(&account_id)
        .await
        .map_err(|e| e.to_string())
}

/// 获取 Copilot 使用量信息（向后兼容：使用第一个账号）
#[tauri::command]
pub async fn copilot_get_usage(
    state: State<'_, CopilotAuthState>,
) -> Result<CopilotUsageResponse, String> {
    state.0.fetch_usage().await.map_err(|e| e.to_string())
}

/// 获取指定账号的 Copilot 使用量信息
#[tauri::command(rename_all = "camelCase")]
pub async fn copilot_get_usage_for_account(
    account_id: String,
    state: State<'_, CopilotAuthState>,
) -> Result<CopilotUsageResponse, String> {
    state
        .0
        .fetch_usage_for_account(&account_id)
        .await
        .map_err(|e| e.to_string())
}
