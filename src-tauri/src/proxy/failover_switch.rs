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
use tauri::Manager;
use tokio::sync::RwLock;

/// 故障转移切换管理器
///
/// 负责处理故障转移成功后的供应商切换，确保 UI 能够直观反映当前使用的供应商。
#[derive(Clone)]
pub struct FailoverSwitchManager {
    /// 正在处理中的切换（key = "app_type:provider_id"）
    pending_switches: Arc<RwLock<HashSet<String>>>,
    db: Arc<Database>,
}

impl FailoverSwitchManager {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            pending_switches: Arc::new(RwLock::new(HashSet::new())),
            db,
        }
    }

    /// 尝试执行故障转移切换
    ///
    /// 如果相同的切换已在进行中，则跳过；否则执行切换逻辑。
    ///
    /// # Returns
    /// - `Ok(true)` - 切换成功执行
    /// - `Ok(false)` - 切换已在进行中，跳过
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

        // 守卫在任何退出路径（包括 panic 与 future 被取消）上清理 pending 标记，
        // 否则该 provider 将再也无法被切换到
        let _pending_guard = PendingSwitchGuard {
            pending: self.pending_switches.clone(),
            key: Some(switch_key),
        };

        self.do_switch(app_handle, app_type, provider_id, provider_name)
            .await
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

        log::info!("[FO-001] 切换: {app_type} → {provider_name}");

        let Some(app) = app_handle else {
            return Ok(false);
        };
        let Some(app_state) = app.try_state::<crate::store::AppState>() else {
            return Ok(false);
        };
        Self::switch_and_record(app_state.inner(), app_type, provider_id).await
    }

    /// The failover switch itself: a hot switch, then a pointer-only history
    /// entry (source `Failover`) and the post-switch hook, which emits
    /// `provider-switched` (the frontend raises the failover notification
    /// from its source) and rebuilds the tray menu (CCS-1201).
    pub(crate) async fn switch_and_record(
        state: &crate::store::AppState,
        app_type: &str,
        provider_id: &str,
    ) -> Result<bool, AppError> {
        let app: crate::app_config::AppType = app_type.parse()?;
        let previous = crate::settings::get_effective_current_provider(&state.db, &app)?;
        let switched = state
            .proxy_service
            .hot_switch_provider(app_type, provider_id)
            .await
            .map_err(|e| AppError::Message(e.to_string()))?
            .logical_target_changed;
        if switched {
            crate::services::provider::post_switch::after_hot_switch(
                state,
                &app,
                previous,
                provider_id,
                &crate::services::provider::SwitchContext::new(
                    crate::services::switch_history::SwitchSource::Failover,
                ),
            );
        }
        Ok(switched)
    }
}

/// 退出 `try_switch` 时移除 pending 标记的守卫
struct PendingSwitchGuard {
    pending: std::sync::Arc<tokio::sync::RwLock<std::collections::HashSet<String>>>,
    key: Option<String>,
}

impl Drop for PendingSwitchGuard {
    fn drop(&mut self) {
        let Some(key) = self.key.take() else { return };
        // 优先同步移除；锁被占用时退回到异步移除
        if let Ok(mut pending) = self.pending.try_write() {
            pending.remove(&key);
            return;
        }
        let pending = self.pending.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                pending.write().await.remove(&key);
            });
        }
    }
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[tokio::test]
    async fn pending_key_is_removed_when_future_is_cancelled() {
        let pending: std::sync::Arc<tokio::sync::RwLock<std::collections::HashSet<String>>> =
            Default::default();
        pending.write().await.insert("claude:p1".to_string());
        let guard = PendingSwitchGuard {
            pending: pending.clone(),
            key: Some("claude:p1".to_string()),
        };
        let fut = async move {
            let _g = guard;
            std::future::pending::<()>().await;
        };
        // 取消：超时后 future 被 drop
        let _ = tokio::time::timeout(std::time::Duration::from_millis(10), fut).await;
        assert!(pending.read().await.is_empty());
    }
}

#[cfg(test)]
mod switch_tests {
    use super::*;

    #[tokio::test]
    async fn switch_is_skipped_when_app_is_not_taken_over() {
        let manager = FailoverSwitchManager::new(Arc::new(Database::memory().unwrap()));
        // Fresh DB: no app has proxy takeover enabled.
        assert!(!manager
            .try_switch(None, "claude", "p1", "P1")
            .await
            .unwrap());
        // The pending marker is released, so a later attempt is not deduped.
        assert!(manager.pending_switches.read().await.is_empty());
    }

    #[tokio::test]
    async fn duplicate_in_flight_switch_is_ignored() {
        let manager = FailoverSwitchManager::new(Arc::new(Database::memory().unwrap()));
        manager
            .pending_switches
            .write()
            .await
            .insert("claude:p1".to_string());
        assert!(!manager
            .try_switch(None, "claude", "p1", "P1")
            .await
            .unwrap());
        // The existing in-flight marker is left for its owner to clear.
        assert!(manager.pending_switches.read().await.contains("claude:p1"));
    }

    #[tokio::test]
    async fn enabled_app_without_app_handle_does_not_switch() {
        let db = Arc::new(Database::memory().unwrap());
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        let manager = FailoverSwitchManager::new(db);
        // Without a running app there is nothing to hot-switch.
        assert!(!manager
            .try_switch(None, "claude", "p1", "P1")
            .await
            .unwrap());
    }
}
