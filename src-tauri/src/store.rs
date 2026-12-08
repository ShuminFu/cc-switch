use crate::database::Database;
use crate::error::AppError;
use crate::proxy::switch_lock::SwitchLockManager;
use crate::services::{ProxyService, UsageCache};
use std::sync::Arc;

/// 全局应用状态
pub struct AppState {
    pub db: Arc<Database>,
    pub proxy_service: ProxyService,
    pub usage_cache: Arc<UsageCache>,
}

impl AppState {
    /// 创建新的应用状态
    pub fn new(db: Arc<Database>) -> Self {
        Self::new_with_switch_locks(db, SwitchLockManager::new())
    }

    /// Build a secondary state (e.g. for a post-import sync on a blocking
    /// thread) that shares the main state's per-app switch locks, so its live
    /// writes serialize with provider switches and takeover toggles.
    pub(crate) fn new_with_switch_locks(
        db: Arc<Database>,
        switch_locks: SwitchLockManager,
    ) -> Self {
        let proxy_service = ProxyService::new_with_switch_locks(db.clone(), switch_locks);

        Self {
            db,
            proxy_service,
            usage_cache: Arc::new(UsageCache::new()),
        }
    }
}

/// Owned access to the Tauri-managed [`AppState`] that can move into a
/// blocking task, which a command's borrowed `State<'_, AppState>` cannot.
pub(crate) struct ManagedAppState(pub(crate) tauri::AppHandle);

impl AsRef<AppState> for ManagedAppState {
    fn as_ref(&self) -> &AppState {
        use tauri::Manager;
        self.0.state::<AppState>().inner()
    }
}

/// Run a synchronous service call that may take a per-app switch lock on the
/// blocking thread pool and await its result.
///
/// The switch locks are tokio mutexes that async tasks (takeover toggles, hot
/// and failover switches) hold across `.await`s, while synchronous service
/// code takes them with `futures::executor::block_on`. Called directly from an
/// async command, that `block_on` parks a runtime worker until the holder is
/// done; with every worker parked the holder is never polled again and the
/// runtime hangs. A task that panicked is reported as an error.
pub(crate) async fn run_blocking_with_state<S, T>(
    state: S,
    f: impl FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError>
where
    S: AsRef<AppState> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || f(state.as_ref()))
        .await
        .map_err(|e| AppError::Message(format!("后台任务执行失败: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn post_import_state_shares_switch_locks() {
        let db = Arc::new(Database::memory().expect("in-memory database"));
        let main = AppState::new(db.clone());
        let secondary = AppState::new_with_switch_locks(db, main.proxy_service.switch_locks());

        let held = main.proxy_service.lock_switch_for_app("claude").await;
        assert!(
            tokio::time::timeout(
                Duration::from_millis(100),
                secondary.proxy_service.lock_switch_for_app("claude"),
            )
            .await
            .is_err(),
            "the secondary state must wait for the main state's switch lock"
        );
        assert!(
            tokio::time::timeout(
                Duration::from_millis(100),
                secondary.proxy_service.lock_switch_for_app("codex"),
            )
            .await
            .is_ok(),
            "other apps stay independent"
        );

        drop(held);
        assert!(
            tokio::time::timeout(
                Duration::from_secs(5),
                secondary.proxy_service.lock_switch_for_app("claude"),
            )
            .await
            .is_ok(),
            "the lock is available once the main state releases it"
        );
    }

    #[tokio::test]
    async fn independent_states_do_not_share_switch_locks() {
        let db = Arc::new(Database::memory().expect("in-memory database"));
        let first = AppState::new(db.clone());
        let second = AppState::new(db);

        let _held = first.proxy_service.lock_switch_for_app("claude").await;
        assert!(
            tokio::time::timeout(
                Duration::from_millis(100),
                second.proxy_service.lock_switch_for_app("claude"),
            )
            .await
            .is_ok(),
            "AppState::new builds its own lock manager"
        );
    }
}
