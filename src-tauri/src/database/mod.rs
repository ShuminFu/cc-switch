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
//! ├── schema/       - 表结构定义 + Schema 迁移
//! │   ├── mod.rs        - 迁移调度 + 辅助方法
//! │   ├── ddl.rs        - 当前版本的完整表结构
//! │   ├── migrations/   - 按版本拆分的迁移（vNN.rs）及注册表
//! │   └── pricing_seed.rs - 内置模型定价种子/修复数据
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
mod schema;
pub(crate) mod sync_policy;
#[cfg(test)]
pub(crate) use schema::MODEL_PRICING_SEED_REVISION;

#[cfg(test)]
mod tests;

// DAO 类型导出供外部使用
pub(crate) use dao::providers_seed::{
    is_official_seed_id, CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, CODEX_OFFICIAL_PROVIDER_ID,
};
pub(crate) use dao::proxy::{
    provider_health_epoch, validate_cost_multiplier, validate_pricing_source,
    PRICING_SOURCE_REQUEST, PRICING_SOURCE_RESPONSE,
};
pub use dao::FailoverQueueItem;
pub use dao::Profile;

use crate::config::get_app_config_dir;
use crate::error::AppError;
use rusqlite::{hooks::Action, Connection};
use serde::Serialize;
use std::sync::Mutex;

// DAO 方法通过 impl Database 提供，无需额外导出

/// 当前 Schema 版本号
/// 每次修改表结构时递增，并在 schema/migrations/ 中新增 vNN.rs 及注册表项
pub(crate) const SCHEMA_VERSION: i32 = 17;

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
    pub(crate) conn: Mutex<Connection>,
    /// Read-only connection for dashboard queries (CCS-150). With WAL, reads
    /// on it neither block nor wait for writes on `conn`. `None` for in-memory
    /// databases and when WAL is unavailable; use [`Database::read_conn`].
    pub(crate) read_conn: Option<Mutex<Connection>>,
}

/// Run database work from async code without stalling a tokio worker: on a
/// multi-threaded runtime it runs under `block_in_place`, so the worker's other
/// tasks move to another thread while this one waits for the connection lock
/// and the query (CCS-150). Elsewhere (current-thread runtime, plain threads)
/// it runs inline.
pub(crate) fn run_db_blocking<T>(f: impl FnOnce() -> T) -> T {
    use tokio::runtime::{Handle, RuntimeFlavor};
    match Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(f)
        }
        _ => f(),
    }
}

/// How long a connection waits on a locked database before failing.
pub(crate) const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Switch a file database to WAL with synchronous=NORMAL. Returns whether WAL
/// is active; some filesystems (e.g. network shares) refuse it, in which case
/// the default rollback journal (and synchronous=FULL) stays in place.
fn enable_wal(conn: &Connection) -> bool {
    let mode = conn.query_row("PRAGMA journal_mode = WAL;", [], |row| {
        row.get::<_, String>(0)
    });
    match mode {
        Ok(mode) if mode.eq_ignore_ascii_case("wal") => {
            if let Err(e) = conn.pragma_update(None, "synchronous", "NORMAL") {
                log::warn!("Failed to set synchronous=NORMAL: {e}");
            }
            true
        }
        Ok(mode) => {
            log::warn!("WAL journal mode unavailable, using {mode}");
            false
        }
        Err(e) => {
            log::warn!("Failed to enable WAL journal mode: {e}");
            false
        }
    }
}

fn open_read_connection(path: &std::path::Path) -> Option<Connection> {
    use rusqlite::OpenFlags;
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| log::warn!("Failed to open read connection: {e}"))
    .ok()?;
    conn.busy_timeout(BUSY_TIMEOUT).ok()?;
    Some(conn)
}

fn register_db_change_hook(conn: &Connection) {
    conn.update_hook(Some(
        |action: Action, _database: &str, table: &str, _row_id: i64| match action {
            Action::SQLITE_INSERT | Action::SQLITE_UPDATE | Action::SQLITE_DELETE => {
                crate::proxy::config_snapshot::notify_table_changed(table);
                crate::services::webdav_auto_sync::notify_db_changed(table);
                crate::services::s3_auto_sync::notify_db_changed(table);
            }
            _ => {}
        },
    ));
}

impl Database {
    /// 初始化数据库连接并创建表
    ///
    /// 数据库文件位于 `~/.cc-switch/cc-switch.db`
    pub fn init() -> Result<Self, AppError> {
        let db_path = get_app_config_dir().join("cc-switch.db");
        let db_exists = db_path.exists();

        // 确保父目录存在
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }

        // 数据库含 API 密钥：新建时以 0600 创建（SQLite 默认遵循 umask，通常为 0644）
        crate::config::ensure_private_file(&db_path)?;
        let conn = Connection::open(&db_path).map_err(|e| AppError::Database(e.to_string()))?;

        // 启用外键约束
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        if !db_exists {
            // For a brand-new database, configure incremental auto-vacuum
            // before creating any tables so no rebuild is needed later.
            conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
                .map_err(|e| AppError::Database(e.to_string()))?;
        }

        // 在执行任何 DDL 之前拒绝版本过新的数据库，确保其 schema 与 user_version 不被改动
        let version = Self::get_user_version(&conn)?;
        if version > SCHEMA_VERSION {
            return Err(Self::future_schema_version_error(version));
        }

        conn.busy_timeout(BUSY_TIMEOUT)
            .map_err(|e| AppError::Database(e.to_string()))?;
        let wal = enable_wal(&conn);

        register_db_change_hook(&conn);

        let mut db = Self {
            conn: Mutex::new(conn),
            read_conn: None,
        };

        // Pre-migration backup: only when upgrading from an existing database.
        // 必须在 create_tables 之前执行：create_tables 本身也会做兼容性 DDL
        // （例如把单例 proxy_config 转为按应用的结构），备份需保留升级前的原貌。
        if db_exists && version > 0 && version < SCHEMA_VERSION {
            log::info!("Creating pre-migration database backup (v{version} → v{SCHEMA_VERSION})");
            if let Err(e) = db.backup_database_file() {
                log::warn!("Pre-migration backup failed, continuing migration: {e}");
            }
        }

        // create_tables + 迁移放在同一个 savepoint 中：任一步失败都整体回滚，
        // 不会留下“半迁移”的 schema。
        {
            let conn = lock_conn!(db.conn);
            Self::create_tables_and_migrate_on_conn(&conn)?;
        }
        if let Err(e) = db.ensure_incremental_auto_vacuum() {
            log::warn!("Failed to ensure incremental auto-vacuum: {e}");
        }
        db.ensure_model_pricing_seeded()?;

        // Log cleanup, rollup_and_prune and incremental_vacuum are deliberately
        // not run here: they would delay the window during setup and the
        // post-setup maintenance (`periodic_backup_if_needed`) already runs
        // them in the background (CCS-139).

        if wal {
            db.read_conn = open_read_connection(&db_path).map(Mutex::new);
        }

        Ok(db)
    }

    /// 在单个 savepoint 中执行 create_tables 与 schema 迁移，失败时整体回滚。
    ///
    /// 全新（无任何用户表、user_version=0）的数据库由当前 DDL 直接建成
    /// SCHEMA_VERSION 的结构，直接标记为 SCHEMA_VERSION，不再走历史迁移链；
    /// `fresh_schema_matches_migrated_v3_8_schema` 测试保证两条路径的 schema 一致。
    pub(crate) fn create_tables_and_migrate_on_conn(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch("SAVEPOINT db_init_schema;")
            .map_err(|e| AppError::Database(format!("开启初始化 savepoint 失败: {e}")))?;
        let result = Self::is_empty_database(conn).and_then(|fresh| {
            Self::create_tables_on_conn(conn)?;
            if fresh {
                Self::set_user_version(conn, SCHEMA_VERSION)?;
            }
            Self::apply_schema_migrations_on_conn(conn)
        });
        match result {
            Ok(()) => conn
                .execute_batch("RELEASE db_init_schema;")
                .map_err(|e| AppError::Database(format!("提交初始化 savepoint 失败: {e}"))),
            Err(e) => {
                conn.execute_batch("ROLLBACK TO db_init_schema; RELEASE db_init_schema;")
                    .ok();
                Err(e)
            }
        }
    }

    pub(crate) fn future_schema_version_error(version: i32) -> AppError {
        AppError::Database(format!(
            "数据库版本过新（{version}），当前应用仅支持 {SCHEMA_VERSION}，请升级应用后再尝试。"
        ))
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
        let conn = Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;

        // 启用外键约束
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        register_db_change_hook(&conn);

        // Same bootstrap as `init` (stamped at SCHEMA_VERSION), so tests run on
        // the schema users get.
        Self::create_tables_and_migrate_on_conn(&conn)?;
        let db = Self {
            conn: Mutex::new(conn),
            read_conn: None,
        };
        db.ensure_model_pricing_seeded()?;

        Ok(db)
    }

    /// Connection for read-only queries: the dedicated read connection when
    /// there is one, otherwise the main connection.
    pub(crate) fn read_conn(&self) -> &Mutex<Connection> {
        self.read_conn.as_ref().unwrap_or(&self.conn)
    }

    pub(crate) fn get_auto_vacuum_mode(conn: &Connection) -> Result<i32, AppError> {
        conn.query_row("PRAGMA auto_vacuum;", [], |row| row.get(0))
            .map_err(|e| AppError::Database(format!("读取 auto_vacuum 失败: {e}")))
    }

    /// No user tables and `user_version` 0: a brand-new database.
    fn is_empty_database(conn: &Connection) -> Result<bool, AppError> {
        Ok(Self::get_user_version(conn)? == 0 && !Self::has_user_tables(conn)?)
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
