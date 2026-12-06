use crate::database::Database;
use crate::services::{ProxyService, UsageCache};
use std::sync::Arc;

/// 全局应用状态
///
/// `Clone` 是浅拷贝：克隆体与原状态共享同一个数据库、代理服务（含按应用的切换锁）
/// 与用量缓存。需要把托管状态带进 `spawn_blocking` 等闭包时应克隆它，而不是用
/// `AppState::new` 新建——新建的状态拥有独立的切换锁，起不到互斥作用。
#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Database>,
    pub proxy_service: ProxyService,
    pub usage_cache: Arc<UsageCache>,
}

impl AppState {
    /// 创建新的应用状态
    pub fn new(db: Arc<Database>) -> Self {
        let proxy_service = ProxyService::new(db.clone());

        Self {
            db,
            proxy_service,
            usage_cache: Arc::new(UsageCache::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn app_state_clone_shares_switch_locks() {
        let state = AppState::new(Arc::new(Database::memory().expect("init db")));
        let cloned = state.clone();

        let _guard = state.proxy_service.lock_switch_for_app("claude").await;
        assert!(
            tokio::time::timeout(
                Duration::from_millis(50),
                cloned.proxy_service.lock_switch_for_app("claude"),
            )
            .await
            .is_err(),
            "a cloned AppState must contend on the same per-app switch lock"
        );
        assert!(
            tokio::time::timeout(
                Duration::from_millis(50),
                cloned.proxy_service.lock_switch_for_app("codex"),
            )
            .await
            .is_ok(),
            "other apps' switch locks stay independent"
        );
    }
}
