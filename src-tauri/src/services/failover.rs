//! Failover enablement and circuit-reset failback (CCS-114).
//!
//! The tray, the failover commands and `reset_circuit_breaker` all go through this
//! service so they share one definition of "P1", one enable/rollback sequence and
//! the running server's `FailoverSwitchManager`.

use crate::app_config::AppType;
use crate::database::Database;
use crate::services::ProxyService;
use std::str::FromStr;

pub struct FailoverService;

impl FailoverService {
    /// Turn auto failover on: switch to queue P1 first (adding the current provider as
    /// P1 when the queue is empty) and only then persist `auto_failover_enabled=1`.
    /// If the switch fails, the auto-added queue entry is removed and the flag stays off.
    ///
    /// Returns the P1 provider id.
    pub async fn enable(
        db: &Database,
        proxy_service: &ProxyService,
        app_type: &str,
    ) -> Result<String, String> {
        let takeover_enabled = db
            .get_proxy_config_for_app(app_type)
            .await
            .map_err(|e| e.to_string())?
            .enabled;
        if !takeover_enabled {
            return Err("需要先启用该应用的代理接管，再开启故障转移".to_string());
        }

        // 队列为空时把当前供应商自动加入作为 P1，避免用户陷入"必须先加队列才能开启"的死锁
        let mut auto_added_provider_id: Option<String> = None;
        let mut queue = db.get_failover_queue(app_type).map_err(|e| e.to_string())?;
        if queue.is_empty() {
            let app_enum =
                AppType::from_str(app_type).map_err(|_| format!("无效的应用类型: {app_type}"))?;
            let current_id = crate::settings::get_effective_current_provider(db, &app_enum)
                .map_err(|e| e.to_string())?;
            let Some(current_id) = current_id else {
                return Err("故障转移队列为空，且未设置当前供应商，无法开启故障转移".to_string());
            };
            db.add_to_failover_queue(app_type, &current_id)
                .map_err(|e| e.to_string())?;
            auto_added_provider_id = Some(current_id);
            queue = db.get_failover_queue(app_type).map_err(|e| e.to_string())?;
        }

        let p1_provider_id = queue
            .first()
            .map(|item| item.provider_id.clone())
            .ok_or_else(|| "故障转移队列为空，无法开启故障转移".to_string())?;

        // 开启前先切到 P1。只有切换成功后才写入 auto_failover_enabled=true，
        // 避免 P1 不可切换（例如 official provider）时留下“开关已开但目标未切”的脏状态。
        if let Err(e) = proxy_service
            .switch_proxy_target(app_type, &p1_provider_id)
            .await
        {
            if let Some(provider_id) = auto_added_provider_id {
                let _ = db.remove_from_failover_queue(app_type, &provider_id);
            }
            return Err(e);
        }

        db.set_auto_failover_flag(app_type, true)
            .map_err(|e| e.to_string())?;
        Ok(p1_provider_id)
    }

    /// Turn auto failover off. The queue is kept for the next enable.
    pub fn disable(db: &Database, app_type: &str) -> Result<(), String> {
        db.set_auto_failover_flag(app_type, false)
            .map_err(|e| e.to_string())
    }

    /// Position of `provider_id` in the failover queue order (0 = P1), not the raw
    /// `sort_index`, so missing or tied indices still compare correctly.
    pub fn queue_position(
        db: &Database,
        app_type: &str,
        provider_id: &str,
    ) -> Result<Option<usize>, String> {
        Ok(db
            .get_failover_queue(app_type)
            .map_err(|e| e.to_string())?
            .iter()
            .position(|item| item.provider_id == provider_id))
    }

    /// The provider to fail back to after `provider_id`'s circuit was reset: itself,
    /// when it ranks above the effective current provider in the queue.
    pub fn failback_target(
        db: &Database,
        app_type: &str,
        provider_id: &str,
    ) -> Result<Option<String>, String> {
        let app_enum =
            AppType::from_str(app_type).map_err(|_| format!("无效的应用类型: {app_type}"))?;
        let Some(current_id) = crate::settings::get_effective_current_provider(db, &app_enum)
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        if current_id == provider_id {
            return Ok(None);
        }
        let restored = Self::queue_position(db, app_type, provider_id)?;
        let current = Self::queue_position(db, app_type, &current_id)?;
        Ok(match (restored, current) {
            (Some(restored), Some(current)) if restored < current => Some(provider_id.to_string()),
            _ => None,
        })
    }

    /// After a manual circuit reset: when the app is taken over with auto failover on
    /// and the recovered provider ranks above the current one, switch back to it via
    /// the running server's switch manager. Returns whether a switch was attempted.
    pub async fn on_circuit_reset(
        db: &Database,
        proxy_service: &ProxyService,
        app_handle: Option<&tauri::AppHandle>,
        app_type: &str,
        provider_id: &str,
    ) -> Result<bool, String> {
        let (app_enabled, auto_failover_enabled) = match db.get_proxy_config_for_app(app_type).await
        {
            Ok(config) => (config.enabled, config.auto_failover_enabled),
            Err(e) => {
                log::error!(
                    "[{app_type}] Failed to read proxy_config: {e}, defaulting to disabled"
                );
                (false, false)
            }
        };
        if !(app_enabled && auto_failover_enabled) {
            return Ok(false);
        }
        let Some(manager) = proxy_service.failover_switch_manager().await else {
            return Ok(false);
        };
        let Some(target) = Self::failback_target(db, app_type, provider_id)? else {
            return Ok(false);
        };

        log::info!("[Recovery] 供应商 {target} 已恢复且队列优先级更高，自动切回");
        let provider_name = db
            .get_all_providers(app_type)
            .ok()
            .and_then(|providers| providers.get(&target).map(|p| p.name.clone()))
            .unwrap_or_else(|| target.clone());
        if let Err(e) = manager
            .try_switch(app_handle, app_type, &target, &provider_name)
            .await
        {
            log::error!("[Recovery] 自动切换失败: {e}");
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use crate::test_support::TestHome;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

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

    fn fixture(current: Provider) -> (TestHome, Arc<Database>, ProxyService) {
        let home = TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        db.save_provider("claude", &current).expect("save provider");
        db.set_current_provider("claude", &current.id)
            .expect("set db current");
        crate::settings::set_current_provider(&AppType::Claude, Some(&current.id))
            .expect("set local current");
        db.set_takeover_enabled("claude", true)
            .expect("mark claude as taken over");
        futures::executor::block_on(db.save_live_backup("claude", "{\"env\":{}}"))
            .expect("seed the takeover backup");
        let service = ProxyService::new(db.clone());
        (home, db, service)
    }

    /// The tray Auto path goes through `enable`: a failing P1 switch must not leave
    /// failover on or a stray queue entry.
    #[tokio::test]
    #[serial]
    async fn failed_p1_switch_leaves_failover_off_and_queue_clean() {
        let mut official = claude_provider("official");
        official.category = Some("official".to_string());
        let (_home, db, service) = fixture(official);

        assert!(FailoverService::enable(&db, &service, "claude")
            .await
            .is_err());
        assert!(db.get_failover_queue("claude").unwrap().is_empty());
        assert!(
            !db.get_proxy_config_for_app("claude")
                .await
                .unwrap()
                .auto_failover_enabled
        );
    }

    #[tokio::test]
    #[serial]
    async fn failback_uses_queue_position_when_sort_index_is_missing() {
        let (_home, db, _service) = fixture(claude_provider("b"));
        db.save_provider("claude", &claude_provider("a"))
            .expect("save a");
        db.add_to_failover_queue("claude", "a").unwrap();
        db.add_to_failover_queue("claude", "b").unwrap();
        let queue: Vec<String> = db
            .get_failover_queue("claude")
            .unwrap()
            .into_iter()
            .map(|item| item.provider_id)
            .collect();
        assert!(db
            .get_failover_queue("claude")
            .unwrap()
            .iter()
            .all(|item| item.sort_index.is_none()));

        // Current provider is queue[1]; resetting queue[0] fails back to it.
        let (first, second) = (&queue[0], &queue[1]);
        db.set_current_provider("claude", second).unwrap();
        crate::settings::set_current_provider(&AppType::Claude, Some(second)).unwrap();
        assert_eq!(
            FailoverService::failback_target(&db, "claude", first).unwrap(),
            Some(first.clone())
        );
        assert_eq!(
            FailoverService::failback_target(&db, "claude", second).unwrap(),
            None
        );
    }

    #[tokio::test]
    #[serial]
    async fn queue_ties_follow_provider_list_order() {
        let (_home, db, _service) = fixture(claude_provider("zeta"));
        // Same (missing) sort_index: the provider list orders by created_at, then id.
        for (id, created_at) in [("zeta", 1), ("alpha", 2)] {
            let mut provider = claude_provider(id);
            provider.created_at = Some(created_at);
            db.save_provider("claude", &provider).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let list: Vec<String> = db
            .get_all_providers("claude")
            .unwrap()
            .into_keys()
            .collect();
        let queue: Vec<String> = db
            .get_failover_queue("claude")
            .unwrap()
            .into_iter()
            .map(|item| item.provider_id)
            .collect();
        assert_eq!(queue, list);
        assert_eq!(queue, ["zeta", "alpha"]);
    }
}
