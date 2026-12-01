//! 故障转移队列命令
//!
//! 管理代理模式下的故障转移队列（基于 providers 表的 in_failover_queue 字段）

use crate::database::{lock_conn, Database, FailoverQueueItem};
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::types::ProviderHealth;
use crate::store::AppState;
use std::str::FromStr;
use tauri::Emitter;

/// 获取故障转移队列
#[tauri::command]
pub async fn get_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<FailoverQueueItem>, String> {
    state
        .db
        .get_failover_queue(&app_type)
        .map_err(|e| e.to_string())
}

/// 获取可添加到故障转移队列的供应商（不在队列中的）
#[tauri::command]
pub async fn get_available_providers_for_failover(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<Provider>, String> {
    state
        .db
        .get_available_providers_for_failover(&app_type)
        .map_err(|e| e.to_string())
}

/// 添加供应商到故障转移队列
#[tauri::command]
pub async fn add_to_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<(), String> {
    state
        .db
        .add_to_failover_queue(&app_type, &provider_id)
        .map_err(|e| e.to_string())
}

/// 从故障转移队列移除供应商
#[tauri::command]
pub async fn remove_from_failover_queue(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<(), String> {
    state
        .db
        .remove_from_failover_queue(&app_type, &provider_id)
        .map_err(|e| e.to_string())
}

/// 获取指定应用的自动故障转移开关状态（从 proxy_config 表读取）
#[tauri::command]
pub async fn get_auto_failover_enabled(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<bool, String> {
    crate::commands::run_blocking(|| state.db.get_proxy_config_for_app(&app_type))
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
    app_type: String,
    enabled: bool,
) -> Result<(), String> {
    log::info!(
        "[Failover] Setting auto_failover_enabled: app_type='{app_type}', enabled={enabled}"
    );

    // 读取当前配置
    let mut config = crate::commands::run_blocking(|| state.db.get_proxy_config_for_app(&app_type))
        .map_err(|e| e.to_string())?;

    if enabled && !config.enabled {
        return Err(crate::tr!("failover.needsTakeover"));
    }

    // 队列为空时把当前供应商自动加入作为 P1，避免用户陷入"必须先加队列才能开启"的死锁
    let mut auto_added_provider_id: Option<String> = None;
    let p1_provider_id = if enabled {
        let mut queue = state
            .db
            .get_failover_queue(&app_type)
            .map_err(|e| e.to_string())?;

        if queue.is_empty() {
            let app_enum = crate::app_config::AppType::from_str(&app_type)
                .map_err(|_| crate::tr!("common.invalidAppTypeNamed", app_type))?;

            let current_id = crate::settings::get_effective_current_provider(&state.db, &app_enum)
                .map_err(|e| e.to_string())?;

            let Some(current_id) = current_id else {
                return Err(crate::tr!("failover.emptyQueueNoCurrent"));
            };

            state
                .db
                .add_to_failover_queue(&app_type, &current_id)
                .map_err(|e| e.to_string())?;
            auto_added_provider_id = Some(current_id);

            queue = state
                .db
                .get_failover_queue(&app_type)
                .map_err(|e| e.to_string())?;
        }

        queue
            .first()
            .map(|item| item.provider_id.clone())
            .ok_or_else(|| crate::tr!("failover.emptyQueue"))?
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
            return Err(e.into());
        }
    }

    // 更新 auto_failover_enabled 字段
    config.auto_failover_enabled = enabled;

    // 写回数据库
    crate::commands::run_blocking(|| state.db.update_proxy_config_for_app(config))
        .map_err(|e| e.to_string())?;

    if enabled {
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

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
/// PERF-11：一次返回某应用所有已记录的熔断健康状态，替代每张供应商卡片
/// 各自轮询 `get_provider_health`。未出现在结果中的供应商视为健康。
#[tauri::command]
pub async fn get_providers_health(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<ProviderHealth>, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || query_providers_health(&db, &app_type))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn query_providers_health(db: &Database, app_type: &str) -> Result<Vec<ProviderHealth>, AppError> {
    let conn = lock_conn!(db.conn);
    let mut stmt = conn.prepare(
        "SELECT provider_id, app_type, is_healthy, consecutive_failures,
                last_success_at, last_failure_at, last_error, updated_at
         FROM provider_health
         WHERE app_type = ?1
         ORDER BY provider_id",
    )?;
    let rows = stmt.query_map([app_type], |row| {
        Ok(ProviderHealth {
            provider_id: row.get(0)?,
            app_type: row.get(1)?,
            is_healthy: row.get::<_, i64>(2)? != 0,
            consecutive_failures: row.get::<_, i64>(3)?.max(0) as u32,
            last_success_at: row.get(4)?,
            last_failure_at: row.get(5)?,
            last_error: row.get(6)?,
            updated_at: row.get(7)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        get_failover_queue,
        get_available_providers_for_failover,
        add_to_failover_queue,
        remove_from_failover_queue,
        get_auto_failover_enabled,
        set_auto_failover_enabled,
        get_providers_health,
    ]
}

#[cfg(test)]
mod providers_health_tests {
    use super::*;

    #[test]
    fn batched_health_returns_only_this_apps_rows() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
            for (id, app, healthy, failures) in [
                ("a", "claude", 1, 0),
                ("b", "claude", 0, 6),
                ("c", "codex", 0, 9),
            ] {
                conn.execute(
                    "INSERT INTO provider_health (provider_id, app_type, is_healthy,
                        consecutive_failures, last_error, updated_at)
                     VALUES (?1, ?2, ?3, ?4, 'boom', '2026-01-01T00:00:00Z')",
                    rusqlite::params![id, app, healthy, failures],
                )?;
            }
        }
        let rows = query_providers_health(&db, "claude")?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].provider_id, "a");
        assert!(rows[0].is_healthy);
        assert_eq!(rows[1].provider_id, "b");
        assert!(!rows[1].is_healthy);
        assert_eq!(rows[1].consecutive_failures, 6);
        assert!(query_providers_health(&db, "gemini")?.is_empty());
        Ok(())
    }
}
