//! Per-app switch lock
//!
//! 确保同一应用同时只有一个供应商切换操作在执行，
//! 防止并发切换导致 is_current 与 Live 备份不一致。

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, OwnedMutexGuard, RwLock};

/// 每个应用类型一把互斥锁，保证同一应用的切换操作串行执行。
///
/// 不同应用之间（如 Claude 和 Codex）可以并行切换。
#[derive(Clone, Default)]
pub struct SwitchLockManager {
    locks: Arc<RwLock<HashMap<String, Arc<Mutex<()>>>>>,
}

impl SwitchLockManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// 获取指定应用的切换锁。
    ///
    /// 返回 `OwnedMutexGuard`，持有期间同一 `app_type` 的其他切换会排队等待。
    pub async fn lock_for_app(&self, app_type: &str) -> OwnedMutexGuard<()> {
        let lock = {
            let locks = self.locks.read().await;
            if let Some(lock) = locks.get(app_type) {
                lock.clone()
            } else {
                drop(locks);
                let mut locks = self.locks.write().await;
                locks
                    .entry(app_type.to_string())
                    .or_insert_with(|| Arc::new(Mutex::new(())))
                    .clone()
            }
        };
        lock.lock_owned().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn same_app_is_serialised() {
        let locks = SwitchLockManager::new();
        let guard = locks.lock_for_app("claude").await;
        let other = locks.clone();
        let waiter = tokio::spawn(async move { other.lock_for_app("claude").await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiter.is_finished(), "second lock must wait");
        drop(guard);
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("acquired after release")
            .unwrap();
    }

    #[tokio::test]
    async fn different_apps_do_not_block_each_other() {
        let locks = SwitchLockManager::new();
        let _claude = locks.lock_for_app("claude").await;
        tokio::time::timeout(Duration::from_millis(200), locks.lock_for_app("codex"))
            .await
            .expect("codex lock is independent");
    }

    #[tokio::test]
    async fn clones_share_the_same_locks() {
        let a = SwitchLockManager::new();
        let b = a.clone();
        let _g = a.lock_for_app("gemini").await;
        assert!(
            tokio::time::timeout(Duration::from_millis(50), b.lock_for_app("gemini"))
                .await
                .is_err()
        );
    }
}
