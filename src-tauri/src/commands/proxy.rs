//! 代理服务相关的 Tauri 命令
//!
//! 提供前端调用的 API 接口

use crate::error::AppError;
use crate::proxy::types::*;
use crate::proxy::{CircuitBreakerConfig, CircuitBreakerStats};
use crate::store::AppState;

/// 启动代理服务器（仅启动服务，不接管 Live 配置）
#[tauri::command]
pub async fn start_proxy_server(
    state: tauri::State<'_, AppState>,
) -> Result<ProxyServerInfo, String> {
    state.proxy_service.start().await
}

/// 停止代理服务器（仅停止服务，不恢复/清理 Live 接管状态）。仍有应用处于接管
/// 状态时拒绝；检查与停止都在生命周期锁内完成（CCS-223 follow-up）。
#[tauri::command]
pub async fn stop_proxy_server(state: tauri::State<'_, AppState>) -> Result<(), String> {
    state.proxy_service.stop_server_unless_taken_over().await
}

/// 停止代理服务器（恢复 Live 配置）
#[tauri::command]
pub async fn stop_proxy_with_restore(state: tauri::State<'_, AppState>) -> Result<(), String> {
    state.proxy_service.stop_with_restore().await
}

/// 获取各应用接管状态
#[tauri::command]
pub async fn get_proxy_takeover_status(
    state: tauri::State<'_, AppState>,
) -> Result<ProxyTakeoverStatus, String> {
    state.proxy_service.get_takeover_status().await
}

/// Take the launch takeover-restore failures the UI has not shown yet
/// (CCS-223 follow-up). The UI calls it on mount and on each
/// `proxy-takeover-restore-failed` hint, so failures from before it listened
/// are shown too, each once.
#[tauri::command]
pub async fn take_takeover_restore_failures(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<crate::services::proxy::TakeoverRestoreFailure>, String> {
    Ok(state.proxy_service.take_restore_failures())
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
}

/// The per-install caller token for hand-configured clients (LAN, Docker, scripts).
#[tauri::command]
pub async fn get_proxy_caller_token(state: tauri::State<'_, AppState>) -> Result<String, String> {
    state.proxy_service.caller_token()
}

/// Rotate the caller token and rewrite every taken-over live config.
#[tauri::command]
pub async fn rotate_proxy_caller_token(
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    state.proxy_service.rotate_caller_token().await
}

/// 获取代理服务器状态
#[tauri::command]
pub async fn get_proxy_status(state: tauri::State<'_, AppState>) -> Result<ProxyStatus, String> {
    state.proxy_service.get_status().await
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
    db.get_global_proxy_config()
        .await
        .map_err(|e| e.to_string())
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
    db.update_global_proxy_config(config)
        .await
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
    // The values that take effect: a tuning stored out of range is clamped (CCS-284).
    db.get_proxy_config_for_app(&app_type)
        .await
        .map(AppProxyConfig::with_sanitized_tuning)
        .map_err(|e| e.to_string())
}

/// 更新指定应用的调优项（重试、超时、熔断器）
///
/// 接管（enabled）与自动故障转移开关不在此处修改，见
/// `set_takeover_for_app` / `set_auto_failover_enabled`。
#[tauri::command]
pub async fn update_proxy_config_for_app(
    state: tauri::State<'_, AppState>,
    config: FailoverTuning,
) -> Result<(), String> {
    save_failover_tuning(&state, config).await
}

/// Store the tuning clamped to the auto-failover panel's ranges (CCS-284), so
/// no client can save a value outside them, and hot-apply its breaker part.
async fn save_failover_tuning(state: &AppState, config: FailoverTuning) -> Result<(), String> {
    let config = config.sanitized();
    let app_type = config.app_type.clone();
    let circuit_config = CircuitBreakerConfig::from(&config);

    state
        .db
        .update_proxy_config_for_app(config)
        .await
        .map_err(|e| e.to_string())?;

    state
        .proxy_service
        .update_circuit_breaker_config_for_app(&app_type, circuit_config)
        .await
}

async fn get_default_cost_multiplier_internal(
    state: &AppState,
    app_type: &str,
) -> Result<String, AppError> {
    let db = &state.db;
    db.get_default_cost_multiplier(app_type).await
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
    db.set_default_cost_multiplier(app_type, value).await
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
    db.get_pricing_model_source(app_type).await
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
    db.set_pricing_model_source(app_type, value).await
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

// ==================== 故障转移相关命令 ====================

/// 获取供应商健康状态
#[tauri::command]
pub async fn get_provider_health(
    state: tauri::State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<ProviderHealth, String> {
    let db = &state.db;
    db.get_provider_health(&provider_id, &app_type)
        .await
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
    // 1. 重置数据库健康状态
    let db = &state.db;
    db.update_provider_health(&provider_id, &app_type, true, None)
        .await
        .map_err(|e| e.to_string())?;

    // 2. 如果代理正在运行，重置内存中的熔断器状态
    state
        .proxy_service
        .reset_provider_circuit_breaker(&provider_id, &app_type)
        .await?;

    // 3. 若该应用已接管且开启自动故障转移，且恢复的供应商在队列中排在当前供应商之前，
    //    则通过运行中服务器的切换管理器切回（队列位置而非原始 sort_index）。
    crate::services::failover::FailoverService::on_circuit_reset(
        db,
        &state.proxy_service,
        Some(&app_handle),
        &app_type,
        &provider_id,
    )
    .await?;

    Ok(())
}

/// 获取熔断器配置
#[tauri::command]
pub async fn get_circuit_breaker_config(
    state: tauri::State<'_, AppState>,
) -> Result<CircuitBreakerConfig, String> {
    effective_circuit_breaker_config(&state.db).await
}

/// The breaker config that takes effect: one stored out of range is clamped,
/// as the tuning read is (CCS-284 follow-up).
async fn effective_circuit_breaker_config(
    db: &crate::database::Database,
) -> Result<CircuitBreakerConfig, String> {
    db.get_circuit_breaker_config()
        .await
        .map(|config| config.sanitized())
        .map_err(|e| e.to_string())
}

/// 更新熔断器配置
#[tauri::command]
pub async fn update_circuit_breaker_config(
    state: tauri::State<'_, AppState>,
    config: CircuitBreakerConfig,
) -> Result<(), String> {
    let db = &state.db;
    let config = config.sanitized();

    // 1. 更新数据库配置
    db.update_circuit_breaker_config(&config)
        .await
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
    Ok(state
        .proxy_service
        .get_circuit_breaker_stats(&provider_id, &app_type)
        .await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use std::sync::Arc;

    /// CCS-284: whatever a client sends, the stored tuning stays in the ranges
    /// the auto-failover panel enforces.
    #[tokio::test]
    async fn tuning_saves_are_clamped_to_the_panel_ranges() {
        let db = Arc::new(Database::memory().expect("memory db"));
        let state = AppState::new(db.clone());
        let mut tuning = FailoverTuning::from(db.get_proxy_config_for_app("claude").await.unwrap());
        tuning.max_retries = 100;
        tuning.streaming_idle_timeout = 5;
        tuning.non_streaming_timeout = 5000;
        tuning.circuit_min_requests = 0;

        save_failover_tuning(&state, tuning).await.unwrap();

        let stored = db.get_proxy_config_for_app("claude").await.unwrap();
        assert_eq!(stored.max_retries, 10);
        assert_eq!(stored.streaming_idle_timeout, 60);
        assert_eq!(stored.non_streaming_timeout, 1200);
        assert_eq!(stored.circuit_min_requests, 5);
        // In-range values and the state flags are kept.
        assert_eq!(stored.streaming_first_byte_timeout, 90);
        assert!(!stored.enabled);
    }

    /// CCS-284 follow-up: a breaker config stored out of range (before the
    /// clamp on save, or by another client) reads back as the clamped values
    /// that take effect.
    #[tokio::test]
    async fn breaker_config_reads_are_clamped_to_the_panel_ranges() {
        let db = Database::memory().expect("memory db");
        db.update_circuit_breaker_config(&CircuitBreakerConfig {
            failure_threshold: 0,
            success_threshold: 50,
            timeout_seconds: 9_999,
            error_rate_threshold: 1.5,
            min_requests: 1,
        })
        .await
        .unwrap();

        let config = effective_circuit_breaker_config(&db).await.unwrap();

        assert_eq!(config.failure_threshold, 1);
        assert_eq!(config.success_threshold, 10);
        assert_eq!(config.timeout_seconds, 300);
        assert_eq!(config.error_rate_threshold, 1.0);
        assert_eq!(config.min_requests, 5);
    }
}
