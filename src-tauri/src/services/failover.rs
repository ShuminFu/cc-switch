//! Auto-failover enabling shared by the settings command and the tray
//! (CCS-612: the tray used to carry its own copy of the proxy start /
//! takeover / queue logic).

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::store::AppState;

/// Head of an app's failover queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueHead {
    /// Provider at P1.
    pub provider_id: String,
    /// Set when the queue was empty and the current provider was added as P1
    /// (callers that abort afterwards remove it again).
    pub auto_added: Option<String>,
}

pub struct FailoverService;

impl FailoverService {
    /// P1 of the failover queue. An empty queue gets the current provider as
    /// P1, so turning failover on never dead-ends on "add a provider first".
    pub fn ensure_queue_head(db: &Database, app_type: &AppType) -> Result<QueueHead, AppError> {
        let app = app_type.as_str();
        let mut queue = db.get_failover_queue(app)?;
        let mut auto_added = None;
        if queue.is_empty() {
            let current_id = crate::settings::get_effective_current_provider(db, app_type)?
                .ok_or_else(|| {
                    AppError::Message(
                        "故障转移队列为空，且未设置当前供应商，无法开启故障转移".to_string(),
                    )
                })?;
            db.add_to_failover_queue(app, &current_id)?;
            auto_added = Some(current_id);
            queue = db.get_failover_queue(app)?;
        }
        let provider_id = queue
            .first()
            .map(|item| item.provider_id.clone())
            .ok_or_else(|| AppError::Message("故障转移队列为空，无法开启故障转移".to_string()))?;
        Ok(QueueHead {
            provider_id,
            auto_added,
        })
    }

    /// The tray's one-click "Auto": make sure the proxy runs and has taken
    /// over the app's live config, turn proxy + auto-failover on and switch
    /// to queue P1 (hot switch). Returns the P1 provider id.
    pub async fn enable_auto_mode(
        state: &AppState,
        app_type: &AppType,
    ) -> Result<String, AppError> {
        let app = app_type.as_str();
        let head = Self::ensure_queue_head(&state.db, app_type)?;
        let proxy_service = &state.proxy_service;

        // 1) The proxy must run (start() also sets proxy_enabled = true).
        if !proxy_service.is_running().await {
            log::info!("[Failover] Auto mode: starting the proxy");
            proxy_service
                .start()
                .await
                .map_err(|e| AppError::Message(format!("启动代理服务失败: {e}")))?;
        }

        // 2) Take over the app's live config.
        log::info!("[Failover] Auto mode: taking over {app}");
        proxy_service
            .set_takeover_for_app(app, true)
            .await
            .map_err(|e| AppError::Message(format!("执行接管失败: {e}")))?;

        // 3) proxy_enabled + auto_failover_enabled.
        state.db.set_proxy_flags_sync(app, true, true)?;

        // 4) Switch to P1 right away (hot switch: DB/settings/backup only).
        proxy_service
            .switch_proxy_target(app, &head.provider_id)
            .await
            .map_err(|e| AppError::Message(format!("Auto 模式切换到队列 P1 失败: {e}")))?;

        Ok(head.provider_id)
    }
}

/// Result of [`FailoverService::manual_switch`].
#[derive(Debug)]
pub struct ManualSwitchOutcome {
    pub proxy_enabled: bool,
    pub warnings: Vec<String>,
}

impl FailoverService {
    /// A manual provider pick (tray): turn auto-failover off (the pick
    /// overrides the queue), then switch through the same service call as the
    /// UI. If the switch fails the previous failover state is restored, so a
    /// failed click does not silently disable failover (CCS-524).
    pub fn manual_switch(
        state: &AppState,
        app_type: &AppType,
        provider_id: &str,
        source: crate::services::switch_history::SwitchSource,
    ) -> Result<ManualSwitchOutcome, AppError> {
        let app = app_type.as_str();
        let (proxy_enabled, auto_failover_enabled) = state.db.get_proxy_flags_sync(app);
        state.db.set_proxy_flags_sync(app, proxy_enabled, false)?;

        // The post-switch hook records the recent provider (CCS-729), emits
        // the event and refreshes the tray (CCS-1201).
        match crate::services::ProviderService::switch_with(
            state,
            app_type.clone(),
            provider_id,
            &crate::services::provider::SwitchContext::new(source),
        ) {
            Ok(result) => Ok(ManualSwitchOutcome {
                proxy_enabled,
                warnings: result.warnings,
            }),
            Err(err) => {
                if let Err(restore_err) =
                    state
                        .db
                        .set_proxy_flags_sync(app, proxy_enabled, auto_failover_enabled)
                {
                    log::error!("切换失败后恢复 {app} 的故障转移状态失败: {restore_err}");
                }
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    #[serial_test::serial]
    fn empty_queue_gets_current_provider_as_p1_and_missing_current_is_an_error() {
        let home = tempfile::tempdir().unwrap();
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

        let db = Arc::new(Database::memory().unwrap());
        let err = FailoverService::ensure_queue_head(&db, &AppType::Claude).unwrap_err();
        assert!(err.to_string().contains("未设置当前供应商"), "{err}");

        let provider = crate::provider::Provider::with_id(
            "a".to_string(),
            "A".to_string(),
            serde_json::json!({"env": {}}),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        let head = FailoverService::ensure_queue_head(&db, &AppType::Claude).unwrap();
        assert_eq!(head.provider_id, "a");
        assert_eq!(head.auto_added.as_deref(), Some("a"));

        // Second call: the queue already has P1, nothing is added.
        let head = FailoverService::ensure_queue_head(&db, &AppType::Claude).unwrap();
        assert_eq!(head.provider_id, "a");
        assert_eq!(head.auto_added, None);

        match old_home {
            Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}
