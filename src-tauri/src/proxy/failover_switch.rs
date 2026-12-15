//! 故障转移切换模块
//!
//! 处理故障转移成功后的供应商切换逻辑，包括：
//! - 去重控制（避免多个请求同时触发）
//! - 托盘菜单更新
//! - 前端事件发射

use crate::database::Database;
use crate::error::AppError;
use std::collections::HashSet;
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;

/// 故障转移切换管理器
///
/// 负责处理故障转移成功后的供应商切换，确保 UI 能够直观反映当前使用的供应商。
#[derive(Clone)]
pub struct FailoverSwitchManager {
    /// 正在处理中的切换（key = "app_type:provider_id"）
    pending_switches: Arc<RwLock<HashSet<String>>>,
    db: Arc<Database>,
    /// The proxy service to switch through when there is no app handle.
    #[cfg(test)]
    test_proxy_service: Option<crate::services::ProxyService>,
    /// Switch attempts the forwarder has finished handling, counting included.
    #[cfg(test)]
    settled_attempts: Arc<std::sync::atomic::AtomicUsize>,
}

impl FailoverSwitchManager {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            pending_switches: Arc::new(RwLock::new(HashSet::new())),
            db,
            #[cfg(test)]
            test_proxy_service: None,
            #[cfg(test)]
            settled_attempts: Arc::default(),
        }
    }

    /// Marks one forwarder switch attempt as fully handled.
    #[cfg(test)]
    pub(crate) fn attempt_settled(&self) {
        self.settled_attempts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// How many forwarder switch attempts are fully handled.
    #[cfg(test)]
    pub(crate) fn settled_attempts(&self) -> usize {
        self.settled_attempts
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// A manager that switches through `proxy_service` without an app handle.
    #[cfg(test)]
    pub(crate) fn with_proxy_service(
        db: Arc<Database>,
        proxy_service: crate::services::ProxyService,
    ) -> Self {
        Self {
            test_proxy_service: Some(proxy_service),
            ..Self::new(db)
        }
    }

    /// 尝试执行故障转移切换
    ///
    /// 如果相同的切换已在进行中，则跳过；否则执行切换逻辑。
    ///
    /// # Returns
    /// - `Ok(true)` - 切换成功执行（当前供应商确实变了）
    /// - `Ok(false)` - 切换已在进行中、目标已是当前供应商或未接管，跳过
    /// - `Err(e)` - 切换过程中发生错误
    pub async fn try_switch(
        &self,
        app_handle: Option<&tauri::AppHandle>,
        app_type: &str,
        provider_id: &str,
        provider_name: &str,
    ) -> Result<bool, AppError> {
        let switch_key = format!("{app_type}:{provider_id}");

        // 去重检查：如果相同切换已在进行中，跳过
        {
            let mut pending = self.pending_switches.write().await;
            if pending.contains(&switch_key) {
                log::debug!("[Failover] 切换已在进行中，跳过: {app_type} -> {provider_id}");
                return Ok(false);
            }
            pending.insert(switch_key.clone());
        }

        // 执行切换（确保最后清理 pending 标记）
        let result = self
            .do_switch(app_handle, app_type, provider_id, provider_name)
            .await;

        // 清理 pending 标记
        {
            let mut pending = self.pending_switches.write().await;
            pending.remove(&switch_key);
        }

        result
    }

    async fn do_switch(
        &self,
        app_handle: Option<&tauri::AppHandle>,
        app_type: &str,
        provider_id: &str,
        provider_name: &str,
    ) -> Result<bool, AppError> {
        // 检查该应用是否已被代理接管（enabled=true）
        // 只有被接管的应用才允许执行故障转移切换
        let app_enabled = match self.db.get_proxy_config_for_app(app_type).await {
            Ok(config) => config.enabled,
            Err(e) => {
                log::warn!("[FO-002] 无法读取 {app_type} 配置: {e}，跳过切换");
                return Ok(false);
            }
        };

        if !app_enabled {
            log::debug!("[Failover] {app_type} 未启用代理，跳过切换");
            return Ok(false);
        }

        let app_state = app_handle.and_then(|app| app.try_state::<crate::store::AppState>());
        let proxy_service = app_state.as_ref().map(|state| &state.proxy_service);
        #[cfg(test)]
        let proxy_service = proxy_service.or(self.test_proxy_service.as_ref());
        let Some(proxy_service) = proxy_service else {
            return Ok(false);
        };

        log::info!("[FO-001] 切换: {app_type} → {provider_name}");

        // A burst of requests that failed over together all ask for the same
        // target; only the first switch changes anything (CCS-212). Takeover
        // may have ended while this switch waited for the lock (CCS-217).
        let switched = proxy_service
            .hot_switch_provider_if_taken_over(app_type, provider_id)
            .await
            .map_err(AppError::Message)?
            .is_some_and(|outcome| outcome.logical_target_changed);
        if !switched {
            return Ok(false);
        }

        if let Some(app) = app_handle {
            crate::tray::refresh_tray_menu(app);

            // 发射事件到前端
            let event_data = serde_json::json!({
                "appType": app_type,
                "providerId": provider_id,
                "source": "failover"  // 标识来源是故障转移
            });
            if let Err(e) = app.emit("provider-switched", event_data) {
                log::error!("[Failover] 发射事件失败: {e}");
            }
        }

        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::AppType;
    use crate::provider::Provider;
    use crate::services::ProxyService;
    use crate::test_support::TestHome;
    use serde_json::json;
    use serial_test::serial;

    /// CCS-212: a second switch to the provider that is already current
    /// returns false before writing anything, so the live config is written
    /// once.
    #[tokio::test]
    #[serial]
    async fn repeated_switch_to_the_current_provider_writes_live_config_once() {
        let _home = TestHome::new();
        crate::settings::reload_settings().unwrap();
        let db = Arc::new(Database::memory().unwrap());
        for id in ["a", "b"] {
            let provider = Provider::with_id(
                id.to_string(),
                id.to_uppercase(),
                json!({"env": {"ANTHROPIC_API_KEY": format!("{id}-key")}}),
                None,
            );
            db.save_provider("claude", &provider).unwrap();
        }
        db.set_current_provider("claude", "a").unwrap();
        crate::settings::set_current_provider(&AppType::Claude, Some("a")).unwrap();
        db.set_takeover_enabled("claude", true).unwrap();
        db.save_live_backup("claude", "{\"env\":{}}").await.unwrap();
        let manager =
            FailoverSwitchManager::with_proxy_service(db.clone(), ProxyService::new(db.clone()));
        let live_path = crate::config::get_claude_settings_path();

        assert!(manager.try_switch(None, "claude", "b", "B").await.unwrap());
        assert!(
            live_path.exists(),
            "the first switch writes the live config"
        );
        std::fs::remove_file(&live_path).unwrap();

        assert!(!manager.try_switch(None, "claude", "b", "B").await.unwrap());
        assert!(
            !live_path.exists(),
            "the second switch must not rewrite the live config"
        );
        assert_eq!(
            crate::settings::get_effective_current_provider(&db, &AppType::Claude).unwrap(),
            Some("b".to_string())
        );
    }
}
