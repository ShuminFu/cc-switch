use crate::database::Database;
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
        let proxy_service = ProxyService::new(db.clone());

        Self {
            db,
            proxy_service,
            usage_cache: Arc::new(UsageCache::new()),
        }
    }

    /// 共享同一组底层资源（数据库、代理服务、用量缓存）的新句柄。
    ///
    /// `ProxyService` 内部全部为 `Arc`，克隆后与原实例共享切换锁与运行中的服务器，
    /// 因此后台任务使用该句柄时，锁与接管检测会与 UI 操作正确串行。
    pub fn shared_handle(&self) -> Self {
        Self {
            db: self.db.clone(),
            proxy_service: self.proxy_service.clone(),
            usage_cache: self.usage_cache.clone(),
        }
    }
}
