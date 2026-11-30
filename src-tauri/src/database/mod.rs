//! 数据库模块 - SQLite 数据持久化
//!
//! 此模块提供应用的核心数据存储功能，包括：
//! - 供应商配置管理
//! - MCP 服务器配置
//! - 提示词管理
//! - Skills 管理
//! - 通用设置存储
//!
//! ## 架构设计
//!
//! ```text
//! database/
//! ├── mod.rs        - Database 结构体 + 初始化
//! ├── schema.rs     - 表结构定义 + Schema 迁移
//! ├── backup.rs     - SQL 导入导出 + 快照备份
//! ├── migration.rs  - JSON → SQLite 数据迁移
//! └── dao/          - 数据访问对象
//!     ├── providers.rs
//!     ├── mcp.rs
//!     ├── prompts.rs
//!     ├── skills.rs
//!     └── settings.rs
//! ```

pub(crate) mod backup;
mod dao;
mod migration;
pub(crate) mod private_fs;
pub(crate) mod provider_keys;
pub(crate) mod read_pool;
mod schema;
pub(crate) mod sync_bundle;
pub(crate) mod sync_merge;
pub(crate) mod sync_tables;

#[cfg(test)]
mod dao_backfill_tests;
#[cfg(test)]
mod tests;

// DAO 类型导出供外部使用
pub use dao::inbound_keys::{InboundKeyRecord, InboundKeyUsage};
pub(crate) use dao::providers_seed::{
    is_official_seed_id, CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, CODEX_OFFICIAL_PROVIDER_ID,
};
pub(crate) use dao::proxy::upsert_provider_health;
pub(crate) use dao::proxy::{
    validate_cost_multiplier, validate_pricing_source, PRICING_SOURCE_REQUEST,
    PRICING_SOURCE_RESPONSE,
};
pub use dao::FailoverQueueItem;
pub use dao::Profile;

use crate::config::get_app_config_dir;
use crate::error::AppError;
use rusqlite::{hooks::Action, Connection};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

// DAO 方法通过 impl Database 提供，无需额外导出

/// 当前 Schema 版本号
/// 每次修改表结构时递增，并在 schema.rs 中添加相应的迁移逻辑
pub(crate) const SCHEMA_VERSION: i32 = 20;

/// 安全地序列化 JSON，避免 unwrap panic
pub(crate) fn to_json_string<T: Serialize>(value: &T) -> Result<String, AppError> {
    serde_json::to_string(value)
        .map_err(|e| AppError::Config(format!("JSON serialization failed: {e}")))
}

/// 安全地获取 Mutex 锁，避免 unwrap panic
macro_rules! lock_conn {
    ($mutex:expr) => {
        $mutex
            .lock()
            .map_err(|e| AppError::Database(format!("Mutex lock failed: {}", e)))?
    };
}

// 导出宏供子模块使用
pub(crate) use lock_conn;

/// 数据库连接封装
///
/// 使用 Mutex 包装 Connection 以支持在多线程环境（如 Tauri State）中共享。
/// rusqlite::Connection 本身不是 Sync 的，因此需要这层包装。
pub struct Database {
    pub(crate) conn: DbConn,
    /// Read-only WAL connections for heavy dashboard queries (CCS-512); `None`
    /// for in-memory databases, which fall back to [`Self::conn`].
    pub(crate) read_pool: Option<read_pool::ReadPool>,
    /// Bumped by the update hook whenever a table the proxy's routing snapshot
    /// is built from changes (CCS-512). Per database, so parallel test
    /// databases never invalidate each other's snapshots.
    pub(crate) routing_generation: Arc<AtomicU64>,
    /// 代理配置的内存缓存（每个代理请求都会读取，避免在 tokio worker 上反复查库）。
    /// 条目带有写入时的代数，`proxy_config` 表任何写入都会让代数递增使缓存失效。
    pub(crate) proxy_config_cache: std::sync::RwLock<
        std::collections::HashMap<String, (u64, crate::proxy::types::AppProxyConfig)>,
    >,
    /// Keychain vault for provider API keys (CCS-304).
    pub(crate) provider_keys: provider_keys::ProviderKeyState,
    /// Cost multiplier / model pricing cache for the proxy hot path (CCS-511).
    pub(crate) pricing_cache: crate::proxy::usage::pricing_cache::PricingCache,
}

/// The main connection plus a counter of lock acquisitions (CCS-512): the
/// proxy's request path must not touch the database once its routing
/// snapshot is warm, and tests check that with [`DbConn::calls`].
pub(crate) struct DbConn {
    inner: Mutex<Connection>,
    calls: AtomicU64,
}

thread_local! {
    /// Set on the proxy's batched writer thread: its writes are the write
    /// path, not request-path calls.
    static UNCOUNTED_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Marks the current thread as one whose database calls are not counted by
/// [`DbConn::calls`] (the batched writer thread).
pub(crate) fn mark_thread_uncounted() {
    UNCOUNTED_THREAD.with(|c| c.set(true));
}

pub(crate) fn count_call(calls: &AtomicU64) {
    if !UNCOUNTED_THREAD.with(std::cell::Cell::get) {
        calls.fetch_add(1, Ordering::Relaxed);
    }
}

impl DbConn {
    fn new(conn: Connection) -> Self {
        Self {
            inner: Mutex::new(conn),
            calls: AtomicU64::new(0),
        }
    }

    pub(crate) fn lock(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, Connection>> {
        count_call(&self.calls);
        self.inner.lock()
    }

    /// Lock acquisitions since start, excluding the writer thread.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn calls(&self) -> u64 {
        self.calls.load(Ordering::Relaxed)
    }
}

/// Tables the proxy's routing snapshot is built from (CCS-512).
const ROUTING_TABLES: &[&str] = &[
    "providers",
    "provider_endpoints",
    "proxy_config",
    "settings",
    "model_pricing",
];

/// `proxy_config` 表的写入代数（由 SQLite update hook 与整库导入/恢复递增）
static PROXY_CONFIG_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn proxy_config_generation() -> u64 {
    PROXY_CONFIG_GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

/// 让所有代理配置缓存失效（整库替换时调用：Backup API 不会触发 update hook）
pub(crate) fn invalidate_proxy_config_cache() {
    PROXY_CONFIG_GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

fn register_db_change_hook(
    conn: &mut Connection,
    pricing_generation: Arc<AtomicU64>,
    routing_generation: Arc<AtomicU64>,
) {
    if let Err(e) = conn.update_hook(Some(
        move |action: Action, _database: &str, table: &str, _row_id: i64| match action {
            Action::SQLITE_INSERT | Action::SQLITE_UPDATE | Action::SQLITE_DELETE => {
                if table == "proxy_config" {
                    invalidate_proxy_config_cache();
                }
                if crate::proxy::usage::pricing_cache::invalidates_pricing(table) {
                    pricing_generation.fetch_add(1, Ordering::AcqRel);
                }
                if ROUTING_TABLES.contains(&table) {
                    routing_generation.fetch_add(1, Ordering::AcqRel);
                }
                crate::services::webdav_auto_sync::notify_db_changed(table);
                crate::services::s3_auto_sync::notify_db_changed(table);
            }
            _ => {}
        },
    )) {
        log::warn!("注册数据库变更钩子失败: {e}");
    }
}

impl Database {
    /// 初始化数据库连接并创建表
    ///
    /// 数据库文件位于 `~/.cc-switch/cc-switch.db`
    pub fn init() -> Result<Self, AppError> {
        let db_path = get_app_config_dir().join("cc-switch.db");
        let db_exists = db_path.exists();

        // 确保父目录存在（0700），并以 0600 创建数据库文件（CCS-408）：
        // SQLite 会让 WAL/SHM 文件沿用主库文件的权限。
        if let Some(parent) = db_path.parent() {
            private_fs::create_private_dir_all(parent)?;
            private_fs::fix_up_permissions(parent);
        }
        if !db_exists {
            private_fs::ensure_private_file(&db_path)?;
        }

        let mut conn = Connection::open(&db_path).map_err(|e| AppError::Database(e.to_string()))?;

        // 启用外键约束
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        if !db_exists {
            // For a brand-new database, configure incremental auto-vacuum
            // before creating any tables so no rebuild is needed later.
            conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        // WAL：读写不互相阻塞、写入更快；busy_timeout 避免偶发 SQLITE_BUSY 直接失败
        if let Err(e) = conn.query_row("PRAGMA journal_mode = WAL;", [], |r| r.get::<_, String>(0))
        {
            log::warn!("启用 WAL 失败，继续使用默认日志模式: {e}");
        }
        if let Err(e) = conn.busy_timeout(std::time::Duration::from_secs(5)) {
            log::warn!("设置 busy_timeout 失败: {e}");
        }
        let routing_generation = Arc::new(AtomicU64::new(0));
        let pricing_cache = crate::proxy::usage::pricing_cache::PricingCache::default();
        register_db_change_hook(
            &mut conn,
            pricing_cache.generation_handle(),
            routing_generation.clone(),
        );

        let db = Self {
            conn: DbConn::new(conn),
            read_pool: None,
            routing_generation,
            proxy_config_cache: Default::default(),
            provider_keys: Default::default(),
            pricing_cache,
        };

        // Pre-migration backup: only when upgrading from an existing database.
        // Taken before *any* DDL so the backup is byte-for-byte the pre-start
        // state. If it fails we refuse to migrate: a failed migration without
        // a backup could lose the user's data.
        {
            let conn = lock_conn!(db.conn);
            let version = Self::get_user_version(&conn)?;
            drop(conn);
            if version > 0 && version < SCHEMA_VERSION {
                log::info!(
                    "Creating pre-migration database backup (v{version} → v{SCHEMA_VERSION})"
                );
                if let Err(e) = db.backup_database_file() {
                    if std::env::var_os("CC_SWITCH_SKIP_MIGRATION_BACKUP").is_some() {
                        log::warn!(
                            "Pre-migration backup failed, continuing because CC_SWITCH_SKIP_MIGRATION_BACKUP is set: {e}"
                        );
                    } else {
                        log::error!("Pre-migration backup failed, aborting migration: {e}");
                        return Err(AppError::localized(
                            "database.pre_migration_backup_failed",
                            format!(
                                "升级数据库前创建备份失败：{e}。为避免数据丢失，已中止升级。请检查磁盘空间和 ~/.cc-switch/backups 目录权限后重试。"
                            ),
                            format!(
                                "Could not back up the database before upgrading it: {e}. The upgrade was aborted to avoid data loss. Check free disk space and permissions of ~/.cc-switch/backups, then retry."
                            ),
                        ));
                    }
                }
            }
        }

        db.create_tables()?;

        db.apply_schema_migrations()?;
        if let Err(e) = db.ensure_incremental_auto_vacuum() {
            log::warn!("Failed to ensure incremental auto-vacuum: {e}");
        }
        db.ensure_model_pricing_seeded()?;

        // Startup cleanup: prune old logs and reclaim space
        if let Err(e) = db.cleanup_old_stream_check_logs(7) {
            log::warn!("Startup stream_check_logs cleanup failed: {e}");
        }
        if let Err(e) = db.rollup_and_prune(30) {
            log::warn!("Startup rollup_and_prune failed: {e}");
        }
        // Reclaim disk space after cleanup
        {
            let conn = lock_conn!(db.conn);
            if let Err(e) = conn.execute_batch("PRAGMA incremental_vacuum;") {
                log::warn!("Startup incremental vacuum failed: {e}");
            }
        }

        // CCS-512: read-only connections for dashboard queries, opened after
        // migrations so they see the final schema.
        let mut db = db;
        db.read_pool = read_pool::ReadPool::open(&db_path, read_pool::DEFAULT_SIZE)
            .map_err(|e| {
                log::warn!(
                    "Read pool unavailable, dashboard queries share the main connection: {e}"
                )
            })
            .ok();

        Ok(db)
    }

    /// 读取磁盘上数据库的 `user_version`；仅当它比应用支持的 [`SCHEMA_VERSION`]
    /// 更新时返回 `Some(version)`。
    ///
    /// 用于初始化失败后判断是否为「数据库版本过新（应用过旧，需升级应用）」的可恢复
    /// 场景——此时不应反复弹出无效的重试对话框，而应引导用户在应用内升级。
    pub fn stored_user_version_exceeds_supported(
        db_path: &std::path::Path,
    ) -> Result<Option<i32>, AppError> {
        if !db_path.exists() {
            return Ok(None);
        }
        let conn = Connection::open(db_path).map_err(|e| AppError::Database(e.to_string()))?;
        let version = Self::get_user_version(&conn)?;
        Ok((version > SCHEMA_VERSION).then_some(version))
    }

    /// 创建内存数据库（用于测试）
    pub fn memory() -> Result<Self, AppError> {
        let mut conn =
            Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;

        // 启用外键约束
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        let routing_generation = Arc::new(AtomicU64::new(0));
        let pricing_cache = crate::proxy::usage::pricing_cache::PricingCache::default();
        register_db_change_hook(
            &mut conn,
            pricing_cache.generation_handle(),
            routing_generation.clone(),
        );

        let db = Self {
            conn: DbConn::new(conn),
            read_pool: None,
            routing_generation,
            proxy_config_cache: Default::default(),
            provider_keys: Default::default(),
            pricing_cache,
        };
        db.create_tables()?;
        db.ensure_model_pricing_seeded()?;

        Ok(db)
    }

    pub(crate) fn get_auto_vacuum_mode(conn: &Connection) -> Result<i32, AppError> {
        conn.query_row("PRAGMA auto_vacuum;", [], |row| row.get(0))
            .map_err(|e| AppError::Database(format!("读取 auto_vacuum 失败: {e}")))
    }

    fn has_user_tables(conn: &Connection) -> Result<bool, AppError> {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(format!("读取表数量失败: {e}")))?;
        Ok(count > 0)
    }

    pub(crate) fn ensure_incremental_auto_vacuum_on_conn(
        conn: &Connection,
    ) -> Result<bool, AppError> {
        let mode = Self::get_auto_vacuum_mode(conn)?;
        if mode == 2 {
            return Ok(false);
        }

        let has_tables = Self::has_user_tables(conn)?;
        conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(format!("设置 auto_vacuum 失败: {e}")))?;

        if !has_tables {
            return Ok(false);
        }

        conn.execute("VACUUM;", [])
            .map_err(|e| AppError::Database(format!("执行 VACUUM 失败: {e}")))?;
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(format!("恢复 foreign_keys 失败: {e}")))?;
        Ok(true)
    }

    pub(crate) fn ensure_incremental_auto_vacuum(&self) -> Result<bool, AppError> {
        let mode = {
            let conn = lock_conn!(self.conn);
            Self::get_auto_vacuum_mode(&conn)?
        };
        if mode == 2 {
            return Ok(false);
        }

        let has_tables = {
            let conn = lock_conn!(self.conn);
            Self::has_user_tables(&conn)?
        };
        if has_tables {
            log::info!(
                "Detected auto_vacuum={mode}, rebuilding database to enable incremental vacuum"
            );
            self.backup_database_file()?;
        }

        let rebuilt = {
            let conn = lock_conn!(self.conn);
            Self::ensure_incremental_auto_vacuum_on_conn(&conn)?
        };

        if rebuilt {
            log::info!("Incremental auto-vacuum enabled after database rebuild");
        } else {
            log::info!("Incremental auto-vacuum configured for new database");
        }

        Ok(rebuilt)
    }

    /// Generation of the tables the routing snapshot reads (CCS-512).
    pub(crate) fn routing_generation(&self) -> u64 {
        self.routing_generation.load(Ordering::Acquire)
    }

    /// Invalidates every cache derived from the database after the whole
    /// database was replaced (restore / import): the Backup API does not fire
    /// the update hook.
    pub(crate) fn invalidate_after_replace(&self) {
        invalidate_proxy_config_cache();
        self.pricing_cache.invalidate();
        self.routing_generation.fetch_add(1, Ordering::AcqRel);
    }

    /// A connection for read-only dashboard queries (CCS-512): one of the
    /// read pool's WAL connections when available, else the main connection.
    pub(crate) fn read_conn(&self) -> Result<read_pool::ReadConn<'_>, AppError> {
        match &self.read_pool {
            Some(pool) => {
                count_call(&self.conn.calls);
                Ok(read_pool::ReadConn::Pooled(pool.acquire()))
            }
            None => Ok(read_pool::ReadConn::Main(lock_conn!(self.conn))),
        }
    }

    /// 检查 MCP 服务器表是否为空
    pub fn is_mcp_table_empty(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM mcp_servers", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(count == 0)
    }

    /// 检查提示词表是否为空
    pub fn is_prompts_table_empty(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompts", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(count == 0)
    }
}
