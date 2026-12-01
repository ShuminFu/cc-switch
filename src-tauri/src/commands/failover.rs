//! 故障转移队列命令
//!
//! 管理代理模式下的故障转移队列（基于 providers 表的 in_failover_queue 字段）

use crate::database::FailoverQueueItem;
use crate::error::AppError;
use crate::provider::Provider;
use crate::store::AppState;
use std::str::FromStr;
use tauri::Emitter;

/// 获取故障转移队列
#[tauri::command]
pub async fn get_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<FailoverQueueItem>, AppError> {
    state.db.get_failover_queue(&app_type)
}

/// 获取可添加到故障转移队列的供应商（不在队列中的）
#[tauri::command]
pub async fn get_available_providers_for_failover(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<Provider>, AppError> {
    state.db.get_available_providers_for_failover(&app_type)
}

/// 添加供应商到故障转移队列
#[tauri::command]
pub async fn add_to_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<(), AppError> {
    state.db.add_to_failover_queue(&app_type, &provider_id)?;
    // PX-13: warm a connection to the new failover target.
    if state.proxy_service.is_running().await {
        crate::proxy::prewarm::spawn_app(state.db.clone(), &app_type);
    }
    Ok(())
}

/// 从故障转移队列移除供应商
#[tauri::command]
pub async fn remove_from_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<(), AppError> {
    state.db.remove_from_failover_queue(&app_type, &provider_id)
}

/// 获取指定应用的自动故障转移开关状态（从 proxy_config 表读取）
#[tauri::command]
pub async fn get_auto_failover_enabled(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<bool, AppError> {
    state
        .db
        .get_proxy_config_for_app(&app_type)
        .await
        .map(|config| config.auto_failover_enabled)
}

/// 设置指定应用的自动故障转移开关状态（写入 proxy_config 表）
///
/// 注意：关闭故障转移时不会清除队列，队列内容会保留供下次开启时使用
#[tauri::command]
pub async fn set_auto_failover_enabled(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    app_type: String,
    enabled: bool,
) -> Result<(), AppError> {
    log::info!(
        "[Failover] Setting auto_failover_enabled: app_type='{app_type}', enabled={enabled}"
    );

    // 读取当前配置
    let mut config = state.db.get_proxy_config_for_app(&app_type).await?;

    if enabled && !config.enabled {
        return Err(AppError::coded(
            "failover.proxy_takeover_required",
            "Turn on proxy takeover for this app before enabling failover",
            serde_json::json!({}),
        ));
    }

    // 队列为空时把当前供应商自动加入作为 P1，避免用户陷入"必须先加队列才能开启"的死锁
    let mut auto_added_provider_id: Option<String> = None;
    let p1_provider_id = if enabled {
        let mut queue = state.db.get_failover_queue(&app_type)?;

        if queue.is_empty() {
            let app_enum = crate::app_config::AppType::from_str(&app_type)
                .map_err(|_| crate::commands::invalid_app_error(&app_type))?;

            let current_id = crate::settings::get_effective_current_provider(&state.db, &app_enum)?;

            let Some(current_id) = current_id else {
                return Err(AppError::coded(
                    "failover.queue_empty_no_current",
                    "The failover queue is empty and no current provider is set",
                    serde_json::json!({}),
                ));
            };

            state.db.add_to_failover_queue(&app_type, &current_id)?;
            auto_added_provider_id = Some(current_id);

            queue = state.db.get_failover_queue(&app_type)?;
        }

        queue
            .first()
            .map(|item| item.provider_id.clone())
            .ok_or_else(|| {
                AppError::coded(
                    "failover.queue_empty",
                    "The failover queue is empty",
                    serde_json::json!({}),
                )
            })?
    } else {
        String::new()
    };

    // 开启前先切到 P1。只有切换成功后才写入 auto_failover_enabled=true，
    // 避免 P1 不可切换（例如 official provider）时留下“开关已开但目标未切”的脏状态。
    if enabled {
        if let Err(e) = state
            .proxy_service
            .switch_proxy_target(&app_type, &p1_provider_id)
            .await
        {
            if let Some(provider_id) = auto_added_provider_id {
                let _ = state.db.remove_from_failover_queue(&app_type, &provider_id);
            }
            return Err(AppError::from(e));
        }
    }

    // 更新 auto_failover_enabled 字段
    config.auto_failover_enabled = enabled;

    // 写回数据库
    state.db.update_proxy_config_for_app(config).await?;

    if enabled {
        // PX-13: warm connections to the whole failover queue.
        crate::proxy::prewarm::spawn_app(state.db.clone(), &app_type);
        // 发射 provider-switched 事件（让前端刷新当前供应商）
        let event_data = serde_json::json!({
            "appType": app_type,
            "providerId": p1_provider_id,
            "source": "failoverEnabled"
        });
        let _ = app.emit("provider-switched", event_data);
    }

    // 刷新托盘菜单，确保状态同步
    if let Ok(new_menu) = crate::tray::create_tray_menu(&app, &state) {
        if let Some(tray) = app.tray_by_id(crate::tray::TRAY_ID) {
            let _ = tray.set_menu(Some(new_menu));
        }
    }

    Ok(())
}

/// Failover policy for an app (FEAT-13).
#[tauri::command]
pub async fn get_failover_policy(
    state: tauri::State<'_, crate::store::AppState>,
    app_type: String,
) -> Result<crate::proxy::types::FailoverPolicy, crate::error::AppError> {
    Ok(crate::proxy::types::FailoverPolicy::load(
        &state.db, &app_type,
    ))
}

/// Save the failover policy for an app (values are clamped to safe bounds).
#[tauri::command]
pub async fn set_failover_policy(
    state: tauri::State<'_, crate::store::AppState>,
    app_type: String,
    policy: crate::proxy::types::FailoverPolicy,
) -> Result<crate::proxy::types::FailoverPolicy, crate::error::AppError> {
    let policy = policy.normalized();
    let json = serde_json::to_string(&policy)
        .map_err(|source| crate::error::AppError::JsonSerialize { source })?;
    state.db.set_setting(
        &crate::proxy::types::FailoverPolicy::setting_key(&app_type),
        &json,
    )?;
    Ok(policy)
}
