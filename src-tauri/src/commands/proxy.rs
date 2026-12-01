//! 代理服务相关的 Tauri 命令
//!
//! 提供前端调用的 API 接口

use crate::error::AppError;
use crate::proxy::types::*;
use crate::proxy::{CircuitBreakerConfig, CircuitBreakerStats};
use crate::store::AppState;
use std::str::FromStr;

/// 启动代理服务器（仅启动服务，不接管 Live 配置）
#[tauri::command]
pub async fn start_proxy_server(
    state: tauri::State<'_, AppState>,
) -> Result<ProxyServerInfo, String> {
    state.proxy_service.start().await.map_err(String::from)
}

/// 停止代理服务器（仅停止服务，不恢复/清理 Live 接管状态）
#[tauri::command]
pub async fn stop_proxy_server(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let takeover = state.proxy_service.get_takeover_status().await?;
    if takeover.claude
        || takeover.codex
        || takeover.gemini
        || takeover.grokbuild
        || takeover.opencode
        || takeover.openclaw
    {
        return Err(crate::tr!("proxy.takeoverStillActive"));
    }

    state.proxy_service.stop().await.map_err(String::from)
}

/// 停止代理服务器（恢复 Live 配置）
#[tauri::command]
pub async fn stop_proxy_with_restore(state: tauri::State<'_, AppState>) -> Result<(), String> {
    state
        .proxy_service
        .stop_with_restore()
        .await
        .map_err(String::from)
}

/// 获取各应用接管状态
#[tauri::command]
pub async fn get_proxy_takeover_status(
    state: tauri::State<'_, AppState>,
) -> Result<ProxyTakeoverStatus, String> {
    state
        .proxy_service
        .get_takeover_status()
        .await
        .map_err(String::from)
}

/// 为指定应用开启/关闭接管
#[tauri::command]
pub async fn set_proxy_takeover_for_app(
    state: tauri::State<'_, AppState>,
    app_type: String,
    enabled: bool,
) -> Result<(), String> {
    state
        .proxy_service
        .set_takeover_for_app(&app_type, enabled)
        .await
        .map_err(String::from)
}

/// 获取代理服务器状态
#[tauri::command]
pub async fn get_proxy_status(state: tauri::State<'_, AppState>) -> Result<ProxyStatus, String> {
    state.proxy_service.get_status().await.map_err(String::from)
}

/// 获取代理配置
#[tauri::command]
pub async fn get_proxy_config(state: tauri::State<'_, AppState>) -> Result<ProxyConfig, String> {
    state.proxy_service.get_config().await.map_err(String::from)
}

/// 更新代理配置
#[tauri::command]
pub async fn update_proxy_config(
    state: tauri::State<'_, AppState>,
    config: ProxyConfig,
) -> Result<(), String> {
    state
        .proxy_service
        .update_config(&config)
        .await
        .map_err(String::from)
}

// ==================== Global & Per-App Config ====================

/// 获取全局代理配置
///
/// 返回统一的全局配置字段（代理开关、监听地址、端口、日志开关）
#[tauri::command]
pub async fn get_global_proxy_config(
    state: tauri::State<'_, AppState>,
) -> Result<GlobalProxyConfig, String> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.get_global_proxy_config()).map_err(|e| e.to_string())
}

/// 更新全局代理配置
///
/// 更新统一的全局配置字段，会同时更新三行（claude/codex/gemini）
#[tauri::command]
pub async fn update_global_proxy_config(
    state: tauri::State<'_, AppState>,
    config: GlobalProxyConfig,
) -> Result<(), String> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.update_global_proxy_config(config))
        .map_err(|e| e.to_string())
}

/// 获取指定应用的代理配置
///
/// 返回应用级配置（enabled、auto_failover、超时、熔断器等）
#[tauri::command]
pub async fn get_proxy_config_for_app(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<AppProxyConfig, String> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.get_proxy_config_for_app(&app_type))
        .map_err(|e| e.to_string())
}

/// 更新指定应用的代理配置
///
/// 更新应用级配置（enabled、auto_failover、超时、熔断器等）
#[tauri::command]
pub async fn update_proxy_config_for_app(
    state: tauri::State<'_, AppState>,
    config: AppProxyConfig,
) -> Result<(), String> {
    let db = &state.db;
    let app_type = config.app_type.clone();
    let circuit_config = CircuitBreakerConfig::from(&config);

    crate::commands::run_blocking(|| db.update_proxy_config_for_app(config))
        .map_err(|e| e.to_string())?;

    state
        .proxy_service
        .update_circuit_breaker_config_for_app(&app_type, circuit_config)
        .await
        .map_err(String::from)
}

async fn get_default_cost_multiplier_internal(
    state: &AppState,
    app_type: &str,
) -> Result<String, AppError> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.get_default_cost_multiplier(app_type))
}

#[cfg_attr(not(feature = "test-hooks"), doc(hidden))]
pub async fn get_default_cost_multiplier_test_hook(
    state: &AppState,
    app_type: &str,
) -> Result<String, AppError> {
    get_default_cost_multiplier_internal(state, app_type).await
}

/// 获取默认成本倍率
#[tauri::command]
pub async fn get_default_cost_multiplier(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<String, String> {
    get_default_cost_multiplier_internal(&state, &app_type)
        .await
        .map_err(|e| e.to_string())
}

async fn set_default_cost_multiplier_internal(
    state: &AppState,
    app_type: &str,
    value: &str,
) -> Result<(), AppError> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.set_default_cost_multiplier(app_type, value))
}

#[cfg_attr(not(feature = "test-hooks"), doc(hidden))]
pub async fn set_default_cost_multiplier_test_hook(
    state: &AppState,
    app_type: &str,
    value: &str,
) -> Result<(), AppError> {
    set_default_cost_multiplier_internal(state, app_type, value).await
}

/// 设置默认成本倍率
#[tauri::command]
pub async fn set_default_cost_multiplier(
    state: tauri::State<'_, AppState>,
    app_type: String,
    value: String,
) -> Result<(), String> {
    set_default_cost_multiplier_internal(&state, &app_type, &value)
        .await
        .map_err(|e| e.to_string())
}

async fn get_pricing_model_source_internal(
    state: &AppState,
    app_type: &str,
) -> Result<String, AppError> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.get_pricing_model_source(app_type))
}

#[cfg_attr(not(feature = "test-hooks"), doc(hidden))]
pub async fn get_pricing_model_source_test_hook(
    state: &AppState,
    app_type: &str,
) -> Result<String, AppError> {
    get_pricing_model_source_internal(state, app_type).await
}

/// 获取计费模式来源
#[tauri::command]
pub async fn get_pricing_model_source(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<String, String> {
    get_pricing_model_source_internal(&state, &app_type)
        .await
        .map_err(|e| e.to_string())
}

async fn set_pricing_model_source_internal(
    state: &AppState,
    app_type: &str,
    value: &str,
) -> Result<(), AppError> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.set_pricing_model_source(app_type, value))
}

#[cfg_attr(not(feature = "test-hooks"), doc(hidden))]
pub async fn set_pricing_model_source_test_hook(
    state: &AppState,
    app_type: &str,
    value: &str,
) -> Result<(), AppError> {
    set_pricing_model_source_internal(state, app_type, value).await
}

/// 设置计费模式来源
#[tauri::command]
pub async fn set_pricing_model_source(
    state: tauri::State<'_, AppState>,
    app_type: String,
    value: String,
) -> Result<(), String> {
    set_pricing_model_source_internal(&state, &app_type, &value)
        .await
        .map_err(|e| e.to_string())
}

/// 检查代理服务器是否正在运行
#[tauri::command]
pub async fn is_proxy_running(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    Ok(state.proxy_service.is_running().await)
}

/// 检查是否处于 Live 接管模式
#[tauri::command]
pub async fn is_live_takeover_active(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    state
        .proxy_service
        .is_takeover_active()
        .await
        .map_err(String::from)
}

/// 代理模式下切换供应商（热切换）
#[tauri::command]
pub async fn switch_proxy_provider(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<(), String> {
    // Codex's built-in official provider can use the client's native OpenAI
    // login through takeover. Other official providers remain blocked.
    let provider = state
        .db
        .get_provider_by_id(&provider_id, &app_type)
        .map_err(|e| crate::tr!("provider.readFailed", e))?
        .ok_or_else(|| crate::tr!("provider.notFoundColon", provider_id))?;
    let app = crate::app_config::AppType::from_str(&app_type)
        .map_err(|e| crate::tr!("common.invalidAppType", e))?;
    if provider.category.as_deref() == Some("official")
        && !crate::services::provider::official_provider_supports_proxy_takeover(&app, &provider)
    {
        return Err(crate::tr!("proxy.cannotSwitchToOfficial"));
    }

    state
        .proxy_service
        .switch_proxy_target(&app_type, &provider_id)
        .await
        .map_err(String::from)
}

// ==================== 故障转移相关命令 ====================

/// 获取供应商健康状态
#[tauri::command]
pub async fn get_provider_health(
    state: tauri::State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<ProviderHealth, String> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.get_provider_health(&provider_id, &app_type))
        .map_err(|e| e.to_string())
}

/// 重置熔断器
///
/// 重置后会检查是否应该切回队列中优先级更高的供应商：
/// 1. 检查自动故障转移是否开启
/// 2. 如果恢复的供应商在队列中优先级更高（queue_order 更小），则自动切换
#[tauri::command]
pub async fn reset_circuit_breaker(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<(), String> {
    let Some(target) = reset_circuit_breaker_state(&state, &provider_id, &app_type).await? else {
        return Ok(());
    };

    // 创建故障转移切换管理器并执行切换
    let switch_manager =
        crate::proxy::failover_switch::FailoverSwitchManager::new(state.db.clone());
    if let Err(e) = switch_manager
        .try_switch(
            Some(&app_handle),
            &app_type,
            &target.provider_id,
            &target.provider_name,
        )
        .await
    {
        log::error!("[Recovery] 自动切换失败: {e}");
    }

    Ok(())
}

/// The provider `reset_circuit_breaker` should switch back to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecoverySwitch {
    pub provider_id: String,
    pub provider_name: String,
}

/// `reset_circuit_breaker` without the Tauri handle (QA-04: testable with a
/// plain `AppState`): resets the stored health and the in-memory breaker,
/// then returns the provider to switch back to, if any — only when the app
/// is taken over, auto failover is on, the proxy runs and the recovered
/// provider ranks above the current one in the failover queue.
pub(crate) async fn reset_circuit_breaker_state(
    state: &AppState,
    provider_id: &str,
    app_type: &str,
) -> Result<Option<RecoverySwitch>, String> {
    // 1. 重置数据库健康状态
    let db = &state.db;
    crate::commands::run_blocking(|| db.update_provider_health(provider_id, app_type, true, None))
        .map_err(|e| e.to_string())?;

    // 2. 如果代理正在运行，重置内存中的熔断器状态
    state
        .proxy_service
        .reset_provider_circuit_breaker(provider_id, app_type)
        .await?;

    // 3. 检查是否应该切回优先级更高的供应商（从 proxy_config 表读取）
    // 只有当该应用已被代理接管（enabled=true）且开启了自动故障转移时才执行
    let (app_enabled, auto_failover_enabled) = match crate::commands::run_blocking(|| {
        db.get_proxy_config_for_app(app_type)
    }) {
        Ok(config) => (config.enabled, config.auto_failover_enabled),
        Err(e) => {
            log::error!("[{app_type}] Failed to read proxy_config: {e}, defaulting to disabled");
            (false, false)
        }
    };
    if !(app_enabled && auto_failover_enabled && state.proxy_service.is_running().await) {
        return Ok(None);
    }

    // 获取当前供应商 ID
    let Some(current_id) = db
        .get_current_provider(app_type)
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };

    // 找到恢复的供应商和当前供应商在队列中的位置（使用 sort_index）
    let queue = db.get_failover_queue(app_type).map_err(|e| e.to_string())?;
    let order_of = |id: &str| {
        queue
            .iter()
            .find(|item| item.provider_id == id)
            .and_then(|item| item.sort_index)
    };

    // 如果恢复的供应商优先级更高（sort_index 更小），则切换
    match (order_of(provider_id), order_of(&current_id)) {
        (Some(restored), Some(current)) if restored < current => {
            log::info!(
                "[Recovery] 供应商 {provider_id} 已恢复且优先级更高 (P{restored} vs P{current})，自动切换"
            );
            // 获取供应商名称用于日志和事件
            let provider_name = db
                .get_all_providers(app_type)
                .ok()
                .and_then(|providers| providers.get(provider_id).map(|p| p.name.clone()))
                .unwrap_or_else(|| provider_id.to_string());
            Ok(Some(RecoverySwitch {
                provider_id: provider_id.to_string(),
                provider_name,
            }))
        }
        _ => Ok(None),
    }
}

/// 获取熔断器配置
#[tauri::command]
pub async fn get_circuit_breaker_config(
    state: tauri::State<'_, AppState>,
) -> Result<CircuitBreakerConfig, String> {
    let db = &state.db;
    crate::commands::run_blocking(|| db.get_circuit_breaker_config()).map_err(|e| e.to_string())
}

/// 更新熔断器配置
#[tauri::command]
pub async fn update_circuit_breaker_config(
    state: tauri::State<'_, AppState>,
    config: CircuitBreakerConfig,
) -> Result<(), String> {
    let db = &state.db;

    // 1. 更新数据库配置
    crate::commands::run_blocking(|| db.update_circuit_breaker_config(&config))
        .map_err(|e| e.to_string())?;

    // 2. 如果代理正在运行，热更新内存中的熔断器配置
    state
        .proxy_service
        .update_circuit_breaker_configs(config)
        .await?;

    Ok(())
}

/// 获取熔断器统计信息（仅当代理服务器运行时）
#[tauri::command]
pub async fn get_circuit_breaker_stats(
    state: tauri::State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<Option<CircuitBreakerStats>, String> {
    // FIX-32: live stats from the running server's breaker (None when the
    // proxy is stopped or the provider has not been routed yet).
    Ok(state
        .proxy_service
        .get_circuit_breaker_stats(&provider_id, &app_type)
        .await)
}

// ==================== FEAT-03: proxy access tokens ====================

/// The per-install token every proxy request must carry.
#[tauri::command]
pub async fn get_proxy_access_token(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<String, String> {
    crate::proxy::access_token::get_or_create_install_token(state.db.as_ref())
        .map_err(|e| e.to_string())
}

/// Rotate the install token (the old one stops working immediately) and
/// rewrite the live config of every taken-over app with the new value.
#[tauri::command]
pub async fn regenerate_proxy_access_token(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<String, String> {
    let token = crate::proxy::access_token::regenerate_install_token(state.db.as_ref())
        .map_err(|e| e.to_string())?;
    state
        .proxy_service
        .reapply_takeover_for_active_apps()
        .await?;
    Ok(token)
}

#[tauri::command]
pub async fn get_proxy_lan_clients_enabled(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<bool, String> {
    Ok(crate::proxy::access_token::lan_clients_enabled(
        state.db.as_ref(),
    ))
}

#[tauri::command]
pub async fn set_proxy_lan_clients_enabled(
    state: tauri::State<'_, crate::store::AppState>,
    enabled: bool,
) -> Result<(), String> {
    crate::proxy::access_token::set_lan_clients_enabled(state.db.as_ref(), enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_proxy_client_tokens(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<Vec<crate::proxy::access_token::ClientToken>, String> {
    crate::proxy::access_token::list_client_tokens_with_usage(state.db.as_ref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_proxy_client_token(
    state: tauri::State<'_, crate::store::AppState>,
    name: String,
) -> Result<crate::proxy::access_token::ClientToken, String> {
    crate::proxy::access_token::create_client_token(state.db.as_ref(), &name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn revoke_proxy_client_token(
    state: tauri::State<'_, crate::store::AppState>,
    id: String,
) -> Result<(), String> {
    crate::proxy::access_token::revoke_client_token(state.db.as_ref(), &id)
        .map_err(|e| e.to_string())
}

/// SEC-09: the LAN TLS listener's state and certificate pins.
#[tauri::command]
pub async fn get_proxy_lan_tls_info(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<crate::proxy::lan_tls::LanTlsInfo, String> {
    super::run_blocking(|| {
        let listen_port = state.db.get_global_proxy_config()?.listen_port;
        crate::proxy::lan_tls::info(state.db.as_ref(), listen_port)
    })
    .map_err(|e| e.to_string())
}

/// SEC-09: turn the LAN TLS listener on or off (the certificate is created
/// on first use); it takes effect when the proxy next starts.
#[tauri::command]
pub async fn set_proxy_lan_tls_enabled(
    state: tauri::State<'_, crate::store::AppState>,
    enabled: bool,
) -> Result<crate::proxy::lan_tls::LanTlsInfo, String> {
    super::run_blocking(|| {
        crate::proxy::lan_tls::set_enabled(state.db.as_ref(), enabled)?;
        let listen_port = state.db.get_global_proxy_config()?.listen_port;
        crate::proxy::lan_tls::info(state.db.as_ref(), listen_port)
    })
    .map_err(|e| e.to_string())
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        start_proxy_server,
        stop_proxy_server,
        stop_proxy_with_restore,
        get_proxy_takeover_status,
        set_proxy_takeover_for_app,
        get_proxy_status,
        get_proxy_access_token,
        regenerate_proxy_access_token,
        get_proxy_lan_clients_enabled,
        set_proxy_lan_clients_enabled,
        list_proxy_client_tokens,
        create_proxy_client_token,
        revoke_proxy_client_token,
        get_proxy_lan_tls_info,
        set_proxy_lan_tls_enabled,
        get_proxy_config,
        update_proxy_config,
        get_global_proxy_config,
        update_global_proxy_config,
        get_proxy_config_for_app,
        update_proxy_config_for_app,
        get_default_cost_multiplier,
        set_default_cost_multiplier,
        get_pricing_model_source,
        set_pricing_model_source,
        is_proxy_running,
        is_live_takeover_active,
        switch_proxy_provider,
        get_provider_health,
        reset_circuit_breaker,
        get_circuit_breaker_config,
        update_circuit_breaker_config,
        get_circuit_breaker_stats,
    ]
}
