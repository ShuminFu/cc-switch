//! 代理热路径的读缓存（REF-04）
//!
//! 代理每个请求都会读取 `proxy_config`、供应商列表 / 当前供应商 / 故障转移队列
//! 以及若干 settings 项。这些表很少变化，所以读结果按「代」缓存：
//!
//! - SQLite 更新回调在 [`HOT_TABLES`] 中任一表发生行写入时递增全局代数；
//! - 回滚回调同样递增（事务内的写入可能已被缓存）；
//! - Backup API 整库写回不经过更新回调，由调用方显式递增
//!   （[`super::Database::invalidate_settings_cache`]）。
//!
//! 读取时先取当前代数；缓存的代数不同就整体清空。加载期间若有写入，新的代数
//! 与缓存的代数不同，下一次读取会重新加载，因此不会长期留下旧值。
//!
//! 缓存的是数据库中的原始行（供应商的 `settings_config` 仍是钥匙串引用），
//! 每次读取后再解析密钥，保证与直接查库的结果完全一致。

use crate::error::AppError;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// 写入后必须让读缓存失效的表
pub(crate) const HOT_TABLES: &[&str] = &[
    "settings",
    "providers",
    "provider_endpoints",
    "proxy_config",
    // 定价查找缓存（每个代理请求计价一次）；手工编辑、预设源应用、同步导入都会写这张表
    "model_pricing",
];

pub(crate) fn is_hot_table(table: &str) -> bool {
    HOT_TABLES.contains(&table)
}

/// 单个缓存最多保留的条目数；超出后整体清空。定价缓存的键来自请求里的模型名，
/// 不加上限的话一个长期运行的代理可能攒下大量只用过一次的键。
pub(crate) const MAX_ENTRIES: usize = 1024;

/// 一个按代失效的键值缓存
pub(crate) struct ReadCache<K, V> {
    inner: Mutex<(u64, HashMap<K, V>)>,
}

impl<K, V> Default for ReadCache<K, V> {
    fn default() -> Self {
        Self {
            inner: Mutex::new((0, HashMap::new())),
        }
    }
}

impl<K: Eq + Hash, V: Clone> ReadCache<K, V> {
    /// 命中则返回缓存值，否则调用 `load` 并以读取开始时的代数写入缓存。
    ///
    /// `load` 的错误不会被缓存。
    pub(crate) fn get_or_load(
        &self,
        generation: &AtomicU64,
        key: K,
        load: impl FnOnce() -> Result<V, AppError>,
    ) -> Result<V, AppError> {
        let current = generation.load(Ordering::Acquire);
        if let Ok(cache) = self.inner.lock() {
            if cache.0 == current {
                if let Some(value) = cache.1.get(&key) {
                    return Ok(value.clone());
                }
            }
        }
        let value = load()?;
        if let Ok(mut cache) = self.inner.lock() {
            if cache.0 != current || cache.1.len() >= MAX_ENTRIES {
                cache.1.clear();
                cache.0 = current;
            }
            cache.1.insert(key, value.clone());
        }
        Ok(value)
    }
}

/// 全局代数（更新回调与回滚回调共享）
pub(crate) type Generation = Arc<AtomicU64>;

pub(crate) fn new_generation() -> Generation {
    Arc::new(AtomicU64::new(0))
}

/// 其它进程（如 `cc-switch` CLI）或其它连接提交的写入不会触发本连接的更新回调。
/// 读缓存时最多每秒用 `PRAGMA data_version` 查一次：它在别的连接提交后变化，
/// 变化时递增代数。连接正忙（`try_lock` 失败）时跳过，下次再查，热路径不会等锁。
#[derive(Default)]
pub(crate) struct ExternalChanges {
    last_check_ms: AtomicU64,
    /// `data_version + 1`；0 表示还没读过
    data_version: AtomicU64,
}

impl ExternalChanges {
    pub(crate) const INTERVAL_MS: u64 = 1000;

    fn now_ms() -> u64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        // +1：让第一次检查的时间戳也不为 0
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u64
            + 1
    }

    pub(crate) fn poll(
        &self,
        conn: &Mutex<rusqlite::Connection>,
        generation: &AtomicU64,
        interval_ms: u64,
    ) {
        let now = Self::now_ms();
        let last = self.last_check_ms.load(Ordering::Acquire);
        if last != 0 && now.saturating_sub(last) < interval_ms {
            return;
        }
        if self
            .last_check_ms
            .compare_exchange(last, now, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let Ok(conn) = conn.try_lock() else {
            return;
        };
        let Ok(version) = conn.query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0))
        else {
            return;
        };
        let version = version as u64 + 1;
        let previous = self.data_version.swap(version, Ordering::AcqRel);
        if previous != 0 && previous != version {
            generation.fetch_add(1, Ordering::AcqRel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reloads_after_generation_bump_and_does_not_cache_errors() {
        let generation = AtomicU64::new(0);
        let cache: ReadCache<&str, u32> = ReadCache::default();
        let mut loads = 0;
        let mut load = |v: u32| {
            loads += 1;
            Ok::<_, AppError>(v)
        };
        assert_eq!(cache.get_or_load(&generation, "k", || load(1)).unwrap(), 1);
        assert_eq!(cache.get_or_load(&generation, "k", || load(2)).unwrap(), 1);
        generation.fetch_add(1, Ordering::AcqRel);
        assert_eq!(cache.get_or_load(&generation, "k", || load(3)).unwrap(), 3);
        assert_eq!(loads, 2);

        assert!(cache
            .get_or_load(&generation, "e", || Err(AppError::Database("x".into())))
            .is_err());
        assert_eq!(cache.get_or_load(&generation, "e", || Ok(7)).unwrap(), 7);
    }

    #[test]
    fn stays_bounded() {
        let generation = AtomicU64::new(0);
        let cache: ReadCache<usize, usize> = ReadCache::default();
        for i in 0..(MAX_ENTRIES * 3) {
            cache.get_or_load(&generation, i, || Ok(i)).unwrap();
        }
        assert!(cache.inner.lock().unwrap().1.len() <= MAX_ENTRIES);
    }

    #[test]
    fn commits_from_another_connection_bump_the_generation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        let ours = Mutex::new(rusqlite::Connection::open(&path).unwrap());
        let theirs = rusqlite::Connection::open(&path).unwrap();
        theirs
            .execute_batch("CREATE TABLE t (v INTEGER); INSERT INTO t VALUES (1);")
            .unwrap();

        let generation = AtomicU64::new(0);
        let watch = ExternalChanges::default();
        watch.poll(&ours, &generation, 0);
        assert_eq!(
            generation.load(Ordering::Acquire),
            0,
            "first read only primes"
        );

        // 自己连接的写入不改变 data_version（由更新回调负责）
        ours.lock()
            .unwrap()
            .execute("INSERT INTO t VALUES (2)", [])
            .unwrap();
        watch.poll(&ours, &generation, 0);
        assert_eq!(generation.load(Ordering::Acquire), 0);

        theirs.execute("INSERT INTO t VALUES (3)", []).unwrap();
        watch.poll(&ours, &generation, 0);
        assert_eq!(generation.load(Ordering::Acquire), 1);

        // 节流：间隔内不再查询
        theirs.execute("INSERT INTO t VALUES (4)", []).unwrap();
        watch.poll(&ours, &generation, u64::MAX);
        assert_eq!(generation.load(Ordering::Acquire), 1);
        watch.poll(&ours, &generation, 0);
        assert_eq!(generation.load(Ordering::Acquire), 2);
    }
}
