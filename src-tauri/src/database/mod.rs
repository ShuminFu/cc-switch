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
pub(crate) mod maintenance;
mod migration;
pub(crate) mod pool;
mod pricing;
mod schema;
mod storage_kind;

#[cfg(test)]
mod startup_bench;
#[cfg(test)]
mod tests;

// DAO 类型导出供外部使用
pub(crate) use dao::providers::corrupt_provider_error;
pub(crate) use dao::providers_seed::{
    is_official_seed_id, CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, CODEX_OFFICIAL_PROVIDER_ID,
};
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
    pub(crate) conn: pool::ConnMutex,
    /// FIX-04: read-only connection pool (WAL on-disk databases only).
    pub(crate) readers: Option<pool::ReaderPool>,
    /// PERF-03: batched background writer for request logs.
    pub(crate) usage_writer: Option<pool::UsageLogWriter>,
    /// FIX-04: bumped whenever routing-relevant tables change, so hot-path
    /// caches (provider routing) can be invalidated without re-querying.
    pub(crate) routing_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// PERF-10 / FEAT-11: in-memory price table and provider spend.
    pub(crate) hot: std::sync::Arc<crate::services::usage_stats::HotCaches>,
}

/// Tables whose contents decide how the proxy routes a request.
const ROUTING_TABLES: &[&str] = &[
    "providers",
    "proxy_config",
    "provider_endpoints",
    "settings",
];

fn register_db_change_hook(
    conn: &mut Connection,
    routing_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    hot: std::sync::Arc<crate::services::usage_stats::HotCaches>,
) {
    let registered = conn.update_hook(Some(
        move |action: Action, _database: &str, table: &str, _row_id: i64| match action {
            Action::SQLITE_INSERT | Action::SQLITE_UPDATE | Action::SQLITE_DELETE => {
                if ROUTING_TABLES.contains(&table) {
                    routing_generation.fetch_add(1, std::sync::atomic::Ordering::Release);
                }
                if table == "model_pricing" {
                    hot.pricing_generation
                        .fetch_add(1, std::sync::atomic::Ordering::Release);
                }
                crate::services::auto_sync::notify_db_changed(table);
            }
            _ => {}
        },
    ));
    if let Err(e) = registered {
        log::warn!("注册数据库变更钩子失败（自动同步与路由缓存失效将不可用）: {e}");
    }
}

/// PERF-08: `journal_size_limit` — after a checkpoint the WAL is truncated
/// back to at most this many bytes.
pub(crate) const WAL_SIZE_LIMIT_BYTES: i64 = 64 * 1024 * 1024;

/// FIX-11: delay before startup maintenance runs, so it never competes with
/// window creation and the first queries.
const STARTUP_MAINTENANCE_DELAY: std::time::Duration = std::time::Duration::from_secs(30);
/// Settings key recording when startup maintenance last ran.
const STARTUP_MAINTENANCE_KEY: &str = "last_startup_maintenance_at";
/// Startup maintenance runs at most once per this many seconds.
const STARTUP_MAINTENANCE_MIN_INTERVAL_SECS: i64 = 24 * 60 * 60;

impl Database {
    /// 初始化数据库连接并创建表
    ///
    /// 数据库文件位于 `~/.cc-switch/cc-switch.db`
    pub fn init() -> Result<Self, AppError> {
        Self::init_at(&get_app_config_dir().join("cc-switch.db"))
    }

    /// Open (creating/migrating as needed) the database file at `db_path`.
    pub(crate) fn init_at(db_path: &std::path::Path) -> Result<Self, AppError> {
        let db_path = db_path.to_path_buf();
        let db_exists = db_path.exists();

        // 确保父目录存在
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
            // SEC-12: the config dir holds the database, the vault and backups.
            if let Err(e) = crate::config::restrict_to_owner(parent) {
                log::warn!("could not restrict {}: {e}", parent.display());
            }
        }
        // SEC-12: a new database (and the -wal / -shm files SQLite derives from
        // its mode) is created owner-only, never with umask permissions.
        crate::config::create_private_file_if_missing(&db_path)?;

        let mut conn = Connection::open(&db_path).map_err(|e| AppError::Database(e.to_string()))?;

        // 启用外键约束
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        let wal = Self::configure_connection_concurrency(&conn, &db_path);
        if !db_exists {
            // For a brand-new database, configure incremental auto-vacuum
            // before creating any tables so no rebuild is needed later.
            conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        let routing_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let hot = std::sync::Arc::new(crate::services::usage_stats::HotCaches::default());
        register_db_change_hook(&mut conn, routing_generation.clone(), hot.clone());

        let mut db = Self {
            conn: pool::ConnMutex::new(conn),
            readers: None,
            usage_writer: None,
            routing_generation,
            hot,
        };

        // FIX-10：升级前备份必须在任何 DDL 之前进行，且备份失败时中止升级——
        // 否则一旦迁移出错，用户将没有可恢复的副本。全新（空）数据库无需备份；
        // user_version=0 但已有数据的旧库同样需要备份。
        {
            let conn = lock_conn!(db.conn);
            let version = Self::get_user_version(&conn)?;
            let has_data = Self::has_user_tables(&conn)?;
            drop(conn);
            if has_data && version < SCHEMA_VERSION {
                log::info!(
                    "Creating pre-migration database backup (v{version} → v{SCHEMA_VERSION})"
                );
                db.backup_database_file().map_err(|e| {
                    AppError::localized(
                        "database.premigration_backup_failed",
                        crate::tr!("db.premigrationBackupFailed", e),
                    )
                })?;
            }
        }

        // FIX-10: fresh databases get the latest snapshot; existing ones only
        // run numbered migrations.
        db.initialize_schema()?;
        if let Err(e) = db.ensure_incremental_auto_vacuum() {
            log::warn!("Failed to ensure incremental auto-vacuum: {e}");
        }
        db.ensure_model_pricing_seeded()?;

        // FIX-04 / PERF-03: only after the schema is final, so pooled readers and
        // the background writer never observe a half-migrated database.
        if wal {
            match pool::build_reader_pool(&db_path) {
                Ok(p) => db.readers = Some(p),
                Err(e) => log::warn!("{e}; 读取将使用写连接"),
            }
            match pool::UsageLogWriter::start(db_path.clone()) {
                Ok(w) => db.usage_writer = Some(w),
                Err(e) => log::warn!("{e}; 使用日志将同步写入"),
            }
        }

        Ok(db)
    }

    /// Current routing-data generation (see [`Database::routing_generation`]).
    pub(crate) fn routing_generation(&self) -> u64 {
        self.routing_generation
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Invalidate routing caches after a bulk replace that bypasses the
    /// update hook (SQLite's backup API writes pages directly).
    pub(crate) fn bump_routing_generation(&self) {
        self.routing_generation
            .fetch_add(1, std::sync::atomic::Ordering::Release);
        self.hot.invalidate_all();
    }

    /// FIX-11：启动维护（周期备份检查、清理旧日志、汇总归档、增量 vacuum）全部放到
    /// 后台线程，延迟 30 秒后执行，且维护 24 小时内最多执行一次，避免大库冷启动变慢。
    /// 启动流程中不得再同步调用任何维护函数。
    pub fn spawn_startup_maintenance(db: std::sync::Arc<Database>) {
        if let Err(e) = Self::spawn_startup_maintenance_after(db, STARTUP_MAINTENANCE_DELAY) {
            log::warn!("启动数据库维护线程失败: {e}");
        }
    }

    /// [`Database::spawn_startup_maintenance`] with an explicit delay (tests
    /// use a short one). Returns the worker's handle.
    pub(crate) fn spawn_startup_maintenance_after(
        db: std::sync::Arc<Database>,
        delay: std::time::Duration,
    ) -> std::io::Result<std::thread::JoinHandle<()>> {
        std::thread::Builder::new()
            .name("db-maintenance".to_string())
            .spawn(move || {
                // 给启动流程让路
                std::thread::sleep(delay);
                db.run_startup_maintenance_now();
            })
    }

    /// The delayed startup work: a backup if the configured interval elapsed,
    /// then maintenance unless it already ran within the last 24 h.
    fn run_startup_maintenance_now(&self) {
        if let Err(e) = self.backup_if_due() {
            log::warn!("Periodic backup failed on startup: {e}");
        }
        // FIX-27: forget vault entries no row references any more.
        match self.gc_orphan_secrets() {
            Ok(0) => {}
            Ok(n) => log::info!("[SecretVault] removed {n} orphaned secret(s) on startup"),
            Err(e) => log::warn!("[SecretVault] orphan sweep failed: {e}"),
        }
        let now = chrono::Utc::now().timestamp();
        if let Ok(Some(last)) = self.get_setting(STARTUP_MAINTENANCE_KEY) {
            if let Ok(last) = last.parse::<i64>() {
                if now - last < STARTUP_MAINTENANCE_MIN_INTERVAL_SECS {
                    log::debug!("跳过启动维护：距上次执行不足 24 小时");
                    return;
                }
            }
        }
        self.run_maintenance();
        if let Err(e) = self.set_setting(STARTUP_MAINTENANCE_KEY, &now.to_string()) {
            log::warn!("记录维护时间失败: {e}");
        }
    }

    /// FEAT-08：快速完整性检查（`PRAGMA quick_check`），返回 "ok" 或问题描述
    pub fn quick_check(&self) -> Result<String, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let rows: Vec<String> = conn
            .prepare("PRAGMA quick_check(10)")
            .map_err(|e| e.to_string())?
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .collect();
        Ok(rows.join("; "))
    }

    /// 执行一次数据库维护
    ///
    /// Same work as [`Database::periodic_maintenance`]: stream-log cleanup,
    /// rollup + prune and incremental vacuum, in bounded batches that release
    /// the writer lock in between (see `database::maintenance`).
    pub fn run_maintenance(&self) {
        self.periodic_maintenance();
    }

    /// FIX-04：降低锁竞争
    /// - `busy_timeout`：其他连接（备份、同步导入、外部工具）持锁时等待而不是立刻报 SQLITE_BUSY
    /// - WAL：读写互不阻塞；仅在默认配置目录启用——自定义目录可能位于云同步盘 / 网络文件系统，
    ///   WAL 的 -wal/-shm 文件在这些位置不安全
    fn configure_connection_concurrency(conn: &Connection, db_path: &std::path::Path) -> bool {
        if let Err(e) = conn.busy_timeout(std::time::Duration::from_secs(5)) {
            log::warn!("设置 busy_timeout 失败: {e}");
        }
        // PERF-08: keep the rollback journal only where WAL is unsafe (network
        // filesystems, file-sync folders), not for every custom directory.
        let dir = db_path.parent().unwrap_or(db_path);
        if let Some(reason) = storage_kind::wal_unsafe_reason(dir) {
            log::info!(
                "Database directory {} is {reason}; keeping SQLite's rollback journal",
                dir.display()
            );
            return false;
        }
        match conn.query_row("PRAGMA journal_mode = WAL;", [], |row| {
            row.get::<_, String>(0)
        }) {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => {
                // PERF-08: a checkpoint truncates the WAL back to this size.
                if let Err(e) = conn.execute_batch(&format!(
                    "PRAGMA synchronous = NORMAL; PRAGMA journal_size_limit = {WAL_SIZE_LIMIT_BYTES};"
                )) {
                    log::warn!("设置 synchronous/journal_size_limit 失败: {e}");
                }
                true
            }
            Ok(mode) => {
                log::warn!("SQLite 未能切换到 WAL 模式，当前模式: {mode}");
                false
            }
            Err(e) => {
                log::warn!("切换 WAL 模式失败: {e}");
                false
            }
        }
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
        let routing_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let hot = std::sync::Arc::new(crate::services::usage_stats::HotCaches::default());
        register_db_change_hook(&mut conn, routing_generation.clone(), hot.clone());

        let db = Self {
            conn: pool::ConnMutex::new(conn),
            readers: None,
            usage_writer: None,
            routing_generation,
            hot,
        };
        db.initialize_schema()?;
        db.ensure_model_pricing_seeded()?;

        Ok(db)
    }

    pub(crate) fn get_auto_vacuum_mode(conn: &Connection) -> Result<i32, AppError> {
        conn.query_row("PRAGMA auto_vacuum;", [], |row| row.get(0))
            .map_err(|e| AppError::Database(crate::tr!("db.readAutoVacuumFailed", e)))
    }

    pub(crate) fn has_user_tables(conn: &Connection) -> Result<bool, AppError> {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(crate::tr!("db.countTablesFailed", e)))?;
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
            .map_err(|e| AppError::Database(crate::tr!("db.setAutoVacuumFailed", e)))?;

        if !has_tables {
            return Ok(false);
        }

        conn.execute("VACUUM;", [])
            .map_err(|e| AppError::Database(crate::tr!("db.vacuumFailed", e)))?;
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(crate::tr!("db.restoreForeignKeysFailed", e)))?;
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
