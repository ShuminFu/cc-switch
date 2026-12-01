//! REF-24: one per-key async mutex map.
//!
//! Serializes work per key (an app id, an account id, …) while different keys
//! run in parallel. Used by the provider switch lock and the Copilot / Codex
//! OAuth token refresh and endpoint fetches.

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, OwnedMutexGuard, RwLock};

/// A lazily populated map of `key -> Mutex<()>`.
///
/// Cloning shares the same map.
#[derive(Clone, Default)]
pub struct KeyedMutex {
    locks: Arc<RwLock<HashMap<String, Arc<Mutex<()>>>>>,
}

impl KeyedMutex {
    pub fn new() -> Self {
        Self::default()
    }

    /// The mutex for `key`, created on first use.
    pub async fn get(&self, key: &str) -> Arc<Mutex<()>> {
        {
            let locks = self.locks.read().await;
            if let Some(lock) = locks.get(key) {
                return Arc::clone(lock);
            }
        }
        let mut locks = self.locks.write().await;
        Arc::clone(
            locks
                .entry(key.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    /// Locks `key`; other callers for the same key wait until the guard drops.
    pub async fn lock(&self, key: &str) -> OwnedMutexGuard<()> {
        self.get(key).await.lock_owned().await
    }

    /// Forgets the mutex for `key` (holders of an existing guard keep it).
    pub async fn remove(&self, key: &str) {
        self.locks.write().await.remove(key);
    }

    /// Forgets every mutex.
    pub async fn clear(&self) {
        self.locks.write().await.clear();
    }

    #[cfg(test)]
    pub async fn len(&self) -> usize {
        self.locks.read().await.len()
    }
}

#[cfg(test)]
mod tests {
    use super::KeyedMutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn same_key_serializes() {
        let locks = KeyedMutex::new();
        let active = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for _ in 0..8 {
            let (locks, active, max_seen) = (locks.clone(), active.clone(), max_seen.clone());
            tasks.push(tokio::spawn(async move {
                let _guard = locks.lock("claude").await;
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                max_seen.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(2)).await;
                active.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for task in tasks {
            task.await.expect("task");
        }
        assert_eq!(max_seen.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn different_keys_do_not_block() {
        let locks = KeyedMutex::new();
        let _a = locks.lock("a").await;
        let b = tokio::time::timeout(Duration::from_millis(200), locks.lock("b")).await;
        assert!(b.is_ok(), "a different key must not wait");
    }

    #[tokio::test]
    async fn remove_and_clear_forget_entries() {
        let locks = KeyedMutex::new();
        let first = locks.get("x").await;
        assert!(Arc::ptr_eq(&first, &locks.get("x").await));
        locks.get("y").await;
        assert_eq!(locks.len().await, 2);
        locks.remove("x").await;
        assert_eq!(locks.len().await, 1);
        assert!(!Arc::ptr_eq(&first, &locks.get("x").await));
        locks.clear().await;
        assert_eq!(locks.len().await, 0);
    }
}
