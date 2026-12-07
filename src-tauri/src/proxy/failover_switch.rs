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
    /// `expected_current` 是请求开始时的当前供应商 ID（未知时为空串）。若切换时
    /// 当前供应商已不是它（期间发生了更新的切换），或目标已是当前供应商，则不做任何写入。
    ///
    /// # Returns
    /// - `Ok(true)` - 切换成功执行
    /// - `Ok(false)` - 切换已在进行中、目标已是当前供应商或已被更新的切换取代，跳过
    /// - `Err(e)` - 切换过程中发生错误
    pub async fn try_switch(
        &self,
        app_handle: Option<&tauri::AppHandle>,
        app_type: &str,
        provider_id: &str,
        provider_name: &str,
        expected_current: &str,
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
            .do_switch(
                app_handle,
                app_type,
                provider_id,
                provider_name,
                expected_current,
            )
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
        expected_current: &str,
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
                // 在切换锁内判断：目标已是当前供应商或已被更新的切换取代时不做任何写入
                let expected_current = (!expected_current.is_empty()).then_some(expected_current);
                switched = app_state
                    .proxy_service
                    .failover_switch_provider(app_type, provider_id, expected_current)
                    .await
                    .map_err(AppError::Message)?
                    .logical_target_changed;

                if !switched {
                    return Ok(false);
                }

                if let Ok(new_menu) = crate::tray::create_tray_menu(app, app_state.inner()) {
                    if let Some(tray) = app.tray_by_id(crate::tray::TRAY_ID) {
                        if let Err(e) = tray.set_menu(Some(new_menu)) {
                            log::error!("[Failover] 更新托盘菜单失败: {e}");
                        }
                    }
                }
            }

            // 发射事件到前端（前端据 source=failover 提示用户）
            let event_data = failover_event_payload(
                app_type,
                provider_id,
                provider_name,
                Some(expected_current),
            );
            if let Err(e) = app.emit("provider-switched", event_data) {
                log::error!("[Failover] 发射事件失败: {e}");
            }
        }

        Ok(switched)
    }
}

/// Build the `provider-switched` payload for a failover switch.
///
/// `source: "failover"` lets the frontend tell the user. `previousProviderId`
/// is present only when the previous provider is known (the expected current
/// id can be empty, e.g. for the recovery path). All keys beyond `appType` /
/// `providerId` are additive; existing listeners ignore them.
fn failover_event_payload(
    app_type: &str,
    provider_id: &str,
    provider_name: &str,
    previous: Option<&str>,
) -> serde_json::Value {
    let mut payload = serde_json::json!({
        "appType": app_type,
        "providerId": provider_id,
        "providerName": provider_name,
        "source": "failover",
    });
    if let Some(previous) = previous.filter(|id| !id.is_empty()) {
        payload["previousProviderId"] = serde_json::Value::String(previous.to_string());
    }
    payload
}

#[cfg(test)]
mod tests {
    use super::failover_event_payload;
    use serde_json::json;

    #[test]
    fn failover_event_payload_contains_source_name_and_previous() {
        let payload = failover_event_payload("codex", "relay-b", "Relay B", Some("relay-a"));
        assert_eq!(
            payload,
            json!({
                "appType": "codex",
                "providerId": "relay-b",
                "providerName": "Relay B",
                "source": "failover",
                "previousProviderId": "relay-a",
            })
        );
    }

    #[test]
    fn failover_event_payload_omits_empty_previous() {
        for previous in [Some(""), None] {
            let payload = failover_event_payload("claude", "p2", "Provider 2", previous);
            assert!(
                payload.get("previousProviderId").is_none(),
                "previousProviderId must be absent for {previous:?}: {payload}"
            );
            assert_eq!(payload["source"], json!("failover"));
            assert_eq!(payload["providerName"], json!("Provider 2"));
        }
    }
}
