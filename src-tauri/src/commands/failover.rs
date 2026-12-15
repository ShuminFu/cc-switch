//! 故障转移队列命令
//!
//! 管理代理模式下的故障转移队列（基于 providers 表的 in_failover_queue 字段）

use crate::database::FailoverQueueItem;
use crate::provider::Provider;
use crate::store::AppState;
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
    state
        .db
        .get_proxy_config_for_app(&app_type)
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
    app_type: String,
    enabled: bool,
) -> Result<(), String> {
    let p1_provider_id =
        apply_auto_failover_enabled(&state.db, &state.proxy_service, &app_type, enabled).await?;

    if let Some(p1_provider_id) = p1_provider_id {
        // 发射 provider-switched 事件（让前端刷新当前供应商）
        let event_data = serde_json::json!({
            "appType": app_type,
            "providerId": p1_provider_id,
            "source": "failoverEnabled"
        });
        let _ = app.emit("provider-switched", event_data);
    }

    // 刷新托盘菜单，确保状态同步
    crate::tray::refresh_tray_menu(&app);

    Ok(())
}

/// 开关自动故障转移的核心逻辑（不依赖 AppHandle，便于测试）。
///
/// 开启时返回已切换到的 P1 供应商 ID。
pub(crate) async fn apply_auto_failover_enabled(
    db: &crate::database::Database,
    proxy_service: &crate::services::ProxyService,
    app_type: &str,
    enabled: bool,
) -> Result<Option<String>, String> {
    log::info!(
        "[Failover] Setting auto_failover_enabled: app_type='{app_type}', enabled={enabled}"
    );
    if enabled {
        crate::services::failover::FailoverService::enable(db, proxy_service, app_type)
            .await
            .map(Some)
    } else {
        crate::services::failover::FailoverService::disable(db, app_type).map(|()| None)
    }
}

#[cfg(test)]
mod tests {
    use super::apply_auto_failover_enabled;
    use crate::app_config::AppType;
    use crate::database::Database;
    use crate::provider::Provider;
    use crate::services::ProxyService;
    use crate::test_support::TestHome;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    async fn fixture(provider: Provider) -> (TestHome, Arc<Database>, ProxyService) {
        let home = TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        db.save_provider("claude", &provider)
            .expect("save provider");
        db.set_current_provider("claude", &provider.id)
            .expect("set db current");
        crate::settings::set_current_provider(&AppType::Claude, Some(&provider.id))
            .expect("set local current");
        // A takeover has its flag and a live backup; a flag alone is what a
        // teardown that keeps the flag leaves behind (CCS-217).
        db.set_takeover_enabled("claude", true)
            .expect("mark claude as taken over");
        db.save_live_backup("claude", "{\"env\":{}}")
            .await
            .expect("seed live backup");
        let service = ProxyService::new(db.clone());
        (home, db, service)
    }

    fn claude_provider(id: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({"env": {
                "ANTHROPIC_BASE_URL": "https://claude.example.com",
                "ANTHROPIC_AUTH_TOKEN": "sk-test"
            }}),
            None,
        )
    }

    fn queue_ids(db: &Database) -> Vec<String> {
        db.get_failover_queue("claude")
            .unwrap()
            .into_iter()
            .map(|item| item.provider_id)
            .collect()
    }

    #[tokio::test]
    #[serial]
    async fn enabling_with_an_empty_queue_adds_the_current_provider_as_p1() {
        let (_home, db, service) = fixture(claude_provider("current")).await;
        assert!(queue_ids(&db).is_empty());

        let p1 = apply_auto_failover_enabled(&db, &service, "claude", true)
            .await
            .expect("enable failover");

        assert_eq!(p1.as_deref(), Some("current"));
        assert_eq!(queue_ids(&db), ["current"]);
        assert!(
            db.get_proxy_config_for_app("claude")
                .await
                .unwrap()
                .auto_failover_enabled
        );
    }

    #[tokio::test]
    #[serial]
    async fn failed_p1_switch_removes_the_auto_added_provider_and_leaves_failover_off() {
        let mut official = claude_provider("official");
        official.category = Some("official".to_string());
        let (_home, db, service) = fixture(official).await;

        let error = apply_auto_failover_enabled(&db, &service, "claude", true)
            .await
            .expect_err("official providers cannot be a proxy target");

        assert!(error.contains("official"), "{error}");
        assert!(
            queue_ids(&db).is_empty(),
            "the auto-added P1 is removed again"
        );
        assert!(
            !db.get_proxy_config_for_app("claude")
                .await
                .unwrap()
                .auto_failover_enabled
        );
    }

    #[tokio::test]
    #[serial]
    async fn enabling_requires_takeover() {
        let (_home, db, service) = fixture(claude_provider("current")).await;
        db.set_takeover_enabled("claude", false).unwrap();

        assert!(apply_auto_failover_enabled(&db, &service, "claude", true)
            .await
            .is_err());
        assert!(queue_ids(&db).is_empty());
    }
}
