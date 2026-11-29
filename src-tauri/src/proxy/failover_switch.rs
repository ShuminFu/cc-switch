//! 故障转移切换模块
//!
//! 处理故障转移成功后的供应商切换逻辑，包括：
//! - 去重控制（避免多个请求同时触发）
//! - 托盘菜单更新
//! - 前端事件发射

use crate::database::Database;
use crate::error::AppError;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;

/// 故障转移切换管理器
///
/// 负责处理故障转移成功后的供应商切换，确保 UI 能够直观反映当前使用的供应商。
#[derive(Clone)]
pub struct FailoverSwitchManager {
    /// 正在处理中的切换（key = "app_type:provider_id"）
    pending_switches: Arc<RwLock<HashSet<String>>>,
    /// Time of the last successful switch per app (PRX-09 hysteresis).
    last_switch_at: Arc<RwLock<HashMap<String, Instant>>>,
    /// Minimum time between two live-config switches for the same app. Stops
    /// an intermittently failing provider from rewriting live configs on every
    /// failover / fail-back.
    min_dwell: Duration,
    db: Arc<Database>,
}

/// Default minimum dwell time between automatic switches of one app.
pub const DEFAULT_FAILOVER_MIN_DWELL: Duration = Duration::from_secs(300);

impl FailoverSwitchManager {
    pub fn new(db: Arc<Database>) -> Self {
        Self::with_min_dwell(db, DEFAULT_FAILOVER_MIN_DWELL)
    }

    pub fn with_min_dwell(db: Arc<Database>, min_dwell: Duration) -> Self {
        Self {
            pending_switches: Arc::new(RwLock::new(HashSet::new())),
            last_switch_at: Arc::new(RwLock::new(HashMap::new())),
            min_dwell,
            db,
        }
    }

    /// Whether `app_type` switched less than `min_dwell` ago.
    #[cfg(test)]
    async fn within_dwell(&self, app_type: &str) -> bool {
        self.within(app_type, self.min_dwell).await
    }

    /// Whether `app_type` switched less than `dwell` ago.
    async fn within(&self, app_type: &str, dwell: Duration) -> bool {
        self.last_switch_at
            .read()
            .await
            .get(app_type)
            .map(|at| at.elapsed() < dwell)
            .unwrap_or(false)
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

        // FEAT-13: per-app fail-back policy. Manual never switches the live
        // config automatically (requests still fail over).
        let policy = super::types::FailoverPolicy::load(&self.db, app_type);
        if policy.failback_mode == super::types::FailbackMode::Manual {
            log::debug!(
                "[Failover] {app_type} failback mode is manual; not switching to {provider_id}"
            );
            return Ok(false);
        }
        let dwell = match policy.failback_mode {
            super::types::FailbackMode::Immediate => Duration::ZERO,
            _ if self.min_dwell.is_zero() => Duration::ZERO,
            _ => Duration::from_secs(policy.dwell_seconds),
        };

        // Hysteresis (PRX-09): requests keep routing by failover priority; only
        // the live "current provider" pointer waits for the dwell time.
        if self.within(app_type, dwell).await {
            log::debug!(
                "[Failover] {app_type} switched less than {}s ago; deferring switch to {provider_id}",
                dwell.as_secs()
            );
            return Ok(false);
        }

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

        if matches!(result, Ok(true)) {
            self.last_switch_at
                .write()
                .await
                .insert(app_type.to_string(), Instant::now());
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

        log::info!("[FO-001] 切换: {app_type} → {provider_name}");

        let mut switched = false;

        if let Some(app) = app_handle {
            if let Some(app_state) = app.try_state::<crate::store::AppState>() {
                switched = app_state
                    .proxy_service
                    .hot_switch_provider(app_type, provider_id)
                    .await
                    .map_err(AppError::Message)?
                    .logical_target_changed;

                if !switched {
                    return Ok(false);
                }

                crate::services::activity::record(
                    &self.db,
                    crate::services::activity::ActivityKind::FailoverSwitched,
                    Some(app_type),
                    serde_json::json!({
                        "providerId": provider_id,
                        "providerName": provider_name,
                    }),
                );

                if let Ok(new_menu) = crate::tray::create_tray_menu(app, app_state.inner()) {
                    if let Some(tray) = app.tray_by_id(crate::tray::TRAY_ID) {
                        if let Err(e) = tray.set_menu(Some(new_menu)) {
                            log::error!("[Failover] 更新托盘菜单失败: {e}");
                        }
                    }
                }
            }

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

        Ok(switched)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dwell_window_blocks_repeated_switches() {
        let db = Arc::new(Database::memory().unwrap());
        let manager = FailoverSwitchManager::with_min_dwell(db, Duration::from_secs(60));
        assert!(!manager.within_dwell("claude").await);
        manager
            .last_switch_at
            .write()
            .await
            .insert("claude".into(), Instant::now());
        assert!(manager.within_dwell("claude").await);
        assert!(!manager.within_dwell("codex").await);
        // A deferred switch is a no-op, not an error.
        assert!(!manager
            .try_switch(None, "claude", "p2", "P2")
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn zero_dwell_never_blocks() {
        let db = Arc::new(Database::memory().unwrap());
        let manager = FailoverSwitchManager::with_min_dwell(db, Duration::ZERO);
        manager
            .last_switch_at
            .write()
            .await
            .insert("claude".into(), Instant::now());
        assert!(!manager.within_dwell("claude").await);
    }
}
