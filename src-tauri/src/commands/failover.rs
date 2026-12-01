//! 故障转移队列命令
//!
//! 管理代理模式下的故障转移队列（基于 providers 表的 in_failover_queue 字段）

use crate::app_config::AppType;
use crate::database::FailoverQueueItem;
use crate::provider::Provider;
use crate::store::AppState;

/// 获取故障转移队列
#[tauri::command]
pub async fn get_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: AppType,
) -> Result<Vec<FailoverQueueItem>, String> {
    state
        .db
        .get_failover_queue(app_type.as_str())
        .map_err(|e| e.to_string())
}

/// 获取可添加到故障转移队列的供应商（不在队列中的）
#[tauri::command]
pub async fn get_available_providers_for_failover(
    state: tauri::State<'_, AppState>,
    app_type: AppType,
) -> Result<Vec<Provider>, String> {
    state
        .db
        .get_available_providers_for_failover(app_type.as_str())
        .map_err(|e| e.to_string())
}

/// 添加供应商到故障转移队列
#[tauri::command]
pub async fn add_to_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: AppType,
    provider_id: String,
) -> Result<(), String> {
    state
        .db
        .add_to_failover_queue(app_type.as_str(), &provider_id)
        .map_err(|e| e.to_string())
}

/// 从故障转移队列移除供应商
#[tauri::command]
pub async fn remove_from_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: AppType,
    provider_id: String,
) -> Result<(), String> {
    state
        .db
        .remove_from_failover_queue(app_type.as_str(), &provider_id)
        .map_err(|e| e.to_string())
}

/// 获取指定应用的自动故障转移开关状态（从 proxy_config 表读取）
#[tauri::command]
pub async fn get_auto_failover_enabled(
    state: tauri::State<'_, AppState>,
    app_type: AppType,
) -> Result<bool, String> {
    state
        .db
        .get_proxy_config_for_app(app_type.as_str())
        .await
        .map(|config| config.auto_failover_enabled)
        .map_err(|e| e.to_string())
}

/// 设置指定应用的自动故障转移开关状态（写入 proxy_config 表）
///
/// 注意：关闭故障转移时不会清除队列，队列内容会保留供下次开启时使用
#[tauri::command]
pub async fn set_auto_failover_enabled(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    app_type: AppType,
    enabled: bool,
) -> Result<(), String> {
    log::info!(
        "[Failover] Setting auto_failover_enabled: app_type={app_type:?}, enabled={enabled}"
    );

    // 读取当前配置
    let mut config = state
        .db
        .get_proxy_config_for_app(app_type.as_str())
        .await
        .map_err(|e| e.to_string())?;

    if enabled && !config.enabled {
        return Err("需要先启用该应用的代理接管，再开启故障转移".to_string());
    }

    // 队列为空时把当前供应商自动加入作为 P1，避免用户陷入"必须先加队列才能开启"的死锁
    let (p1_provider_id, auto_added_provider_id) = if enabled {
        let app_enum = app_type.clone();
        let head =
            crate::services::failover::FailoverService::ensure_queue_head(&state.db, &app_enum)
                .map_err(|e| e.to_string())?;
        (head.provider_id, head.auto_added)
    } else {
        (String::new(), None)
    };

    let previous_provider = crate::settings::get_effective_current_provider(&state.db, &app_type)
        .ok()
        .flatten();

    // 开启前先切到 P1。只有切换成功后才写入 auto_failover_enabled=true，
    // 避免 P1 不可切换（例如 official provider）时留下“开关已开但目标未切”的脏状态。
    if enabled {
        if let Err(e) = state
            .proxy_service
            .switch_proxy_target(app_type.as_str(), &p1_provider_id)
            .await
        {
            if let Some(provider_id) = auto_added_provider_id {
                let _ = state
                    .db
                    .remove_from_failover_queue(app_type.as_str(), &provider_id);
            }
            return Err(e.into());
        }
    }

    // 更新 auto_failover_enabled 字段
    config.auto_failover_enabled = enabled;

    // 写回数据库
    state
        .db
        .update_proxy_config_for_app(config)
        .await
        .map_err(|e| e.to_string())?;

    if enabled {
        // The switch to P1: history entry, provider-switched and the tray
        // menu through the post-switch hook (CCS-1201).
        crate::services::provider::post_switch::after_hot_switch(
            &state,
            &app_type,
            previous_provider,
            &p1_provider_id,
            &crate::services::provider::SwitchContext::new(
                crate::services::switch_history::SwitchSource::Manual,
            ),
        );
        return Ok(());
    }

    // 刷新托盘菜单，确保状态同步
    if let Ok(new_menu) = crate::tray::create_tray_menu(&app, &state) {
        if let Some(tray) = app.tray_by_id(crate::tray::TRAY_ID) {
            let _ = tray.set_menu(Some(new_menu));
        }
    }

    Ok(())
}
