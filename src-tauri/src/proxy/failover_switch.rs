//! 故障转移切换模块
//!
//! 处理故障转移成功后的供应商切换逻辑，包括：
//! - 去重控制（避免多个请求同时触发）
//! - 托盘菜单更新
//! - 前端事件发射

use crate::database::Database;
use crate::error::AppError;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;

/// 同一应用在一次切换完成后的冷却时间：期间忽略切到「其他」供应商的请求，避免并发失败导致来回抖动
const SWITCH_DEBOUNCE: Duration = Duration::from_secs(2);

/// 每个应用的切换状态
#[derive(Debug, Default, Clone)]
struct AppSwitchState {
    /// 是否有切换正在进行
    in_flight: bool,
    /// 最近一次完成的切换（时间, provider_id）
    last_switch: Option<(Instant, String)>,
}

/// 故障转移切换管理器
///
/// 负责处理故障转移成功后的供应商切换，确保 UI 能够直观反映当前使用的供应商。
///
/// FIX-07：去重按「应用」而非「应用+供应商」进行。同一应用的并发故障转移
/// 可能选出不同的目标，若都执行，最终目标取决于谁最后完成，会造成来回抖动。
#[derive(Clone)]
pub struct FailoverSwitchManager {
    /// 每个应用的切换状态（key = app_type）
    states: Arc<RwLock<HashMap<String, AppSwitchState>>>,
    db: Arc<Database>,
}

impl FailoverSwitchManager {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            states: Arc::new(RwLock::new(HashMap::new())),
            db,
        }
    }

    /// 判断是否允许为 `app_type` 发起切换到 `provider_id`，允许时标记 in_flight
    async fn admit(&self, app_type: &str, provider_id: &str, now: Instant) -> bool {
        let mut states = self.states.write().await;
        let state = states.entry(app_type.to_string()).or_default();
        if state.in_flight {
            log::debug!("[Failover] {app_type} 已有切换进行中，跳过 -> {provider_id}");
            return false;
        }
        if let Some((at, last)) = &state.last_switch {
            if now.duration_since(*at) < SWITCH_DEBOUNCE && last != provider_id {
                log::debug!(
                    "[Failover] {app_type} 刚切换到 {last}，冷却期内忽略切换 -> {provider_id}"
                );
                return false;
            }
        }
        state.in_flight = true;
        true
    }

    /// 结束一次切换
    async fn finish(&self, app_type: &str, provider_id: &str, switched: bool, now: Instant) {
        let mut states = self.states.write().await;
        let state = states.entry(app_type.to_string()).or_default();
        state.in_flight = false;
        if switched {
            state.last_switch = Some((now, provider_id.to_string()));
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
        self.gated_switch(app_type, provider_id, || {
            self.do_switch(app_handle, app_type, provider_id, provider_name)
        })
        .await
    }

    /// Run `switch` only when [`Self::admit`] lets this request through, and
    /// always clear `in_flight` afterwards (FIX-07). `switch` reports whether
    /// it actually changed the provider.
    async fn gated_switch<F, Fut>(
        &self,
        app_type: &str,
        provider_id: &str,
        switch: F,
    ) -> Result<bool, AppError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<bool, AppError>>,
    {
        if !self.admit(app_type, provider_id, Instant::now()).await {
            return Ok(false);
        }

        // 执行切换（确保最后清理 in_flight 标记）
        let result = switch().await;

        let switched = matches!(result, Ok(true));
        self.finish(app_type, provider_id, switched, Instant::now())
            .await;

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
        let app_enabled =
            match crate::commands::run_blocking(|| self.db.get_proxy_config_for_app(app_type)) {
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

    fn manager() -> FailoverSwitchManager {
        FailoverSwitchManager::new(Arc::new(Database::memory().expect("memory db")))
    }

    #[tokio::test]
    async fn concurrent_switches_for_same_app_are_coalesced() {
        let m = manager();
        let now = Instant::now();
        assert!(m.admit("claude", "a", now).await);
        // 同一应用的另一个目标在进行中时被拒绝
        assert!(!m.admit("claude", "b", now).await);
        // 不同应用互不影响
        assert!(m.admit("codex", "x", now).await);
    }

    #[tokio::test]
    async fn debounce_blocks_flapping_to_other_provider() {
        let m = manager();
        let t0 = Instant::now();
        assert!(m.admit("claude", "a", t0).await);
        m.finish("claude", "a", true, t0).await;
        assert!(
            !m.admit("claude", "b", t0 + Duration::from_millis(500))
                .await
        );
        // 冷却期后允许
        assert!(
            m.admit(
                "claude",
                "b",
                t0 + SWITCH_DEBOUNCE + Duration::from_millis(1)
            )
            .await
        );
    }

    #[tokio::test]
    async fn failed_switch_does_not_start_debounce() {
        let m = manager();
        let t0 = Instant::now();
        assert!(m.admit("claude", "a", t0).await);
        m.finish("claude", "a", false, t0).await;
        assert!(m.admit("claude", "b", t0).await);
    }

    #[tokio::test]
    async fn try_switch_without_takeover_is_noop() {
        let m = manager();
        let switched = m.try_switch(None, "claude", "p", "P").await.unwrap();
        assert!(!switched);
        // 未切换不应留下 in_flight
        assert!(m.admit("claude", "q", Instant::now()).await);
    }

    /// FIX-07: many failovers of the same app racing on real tokio worker
    /// threads (different targets, as concurrent requests pick different
    /// next providers) perform exactly one switch.
    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn racing_try_switch_tasks_perform_one_switch_per_app() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        const TASKS: usize = 32;
        let m = manager();
        let performed = Arc::new(AtomicUsize::new(0));
        let other_app = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(tokio::sync::Barrier::new(TASKS + 1));

        let mut handles = Vec::new();
        for i in 0..TASKS {
            let m = m.clone();
            let performed = performed.clone();
            let barrier = barrier.clone();
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                let target = format!("provider-{}", i % 4);
                m.gated_switch("claude", &target, || async {
                    performed.fetch_add(1, Ordering::SeqCst);
                    // Hold the switch long enough for every other task to
                    // reach admit() while it is in flight.
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Ok(true)
                })
                .await
                .unwrap()
            }));
        }
        // A different app is not blocked by the claude switch.
        let m2 = m.clone();
        let other = other_app.clone();
        let b2 = barrier.clone();
        let codex = tokio::spawn(async move {
            b2.wait().await;
            m2.gated_switch("codex", "x", || async {
                other.fetch_add(1, Ordering::SeqCst);
                Ok(true)
            })
            .await
            .unwrap()
        });

        let mut admitted = 0;
        for h in handles {
            if h.await.unwrap() {
                admitted += 1;
            }
        }
        assert!(codex.await.unwrap());
        assert_eq!(
            performed.load(Ordering::SeqCst),
            1,
            "exactly one switch ran"
        );
        assert_eq!(admitted, 1, "only the performed switch reports success");
        assert_eq!(other_app.load(Ordering::SeqCst), 1);

        // Right after, a racing request for another target is still debounced.
        let late = m
            .gated_switch("claude", "provider-late", || async {
                performed.fetch_add(1, Ordering::SeqCst);
                Ok(true)
            })
            .await
            .unwrap();
        assert!(!late);
        assert_eq!(performed.load(Ordering::SeqCst), 1);
    }

    /// The public entry point goes through the same gate: concurrent
    /// `try_switch` calls without takeover all return `Ok(false)` and leave
    /// no `in_flight` marker behind.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn racing_try_switch_calls_leave_no_in_flight_marker() {
        let m = manager();
        let handles: Vec<_> = (0..16)
            .map(|i| {
                let m = m.clone();
                tokio::spawn(async move {
                    m.try_switch(None, "claude", &format!("p{i}"), "P")
                        .await
                        .unwrap()
                })
            })
            .collect();
        for h in handles {
            assert!(!h.await.unwrap());
        }
        assert!(m.admit("claude", "q", Instant::now()).await);
    }
}
