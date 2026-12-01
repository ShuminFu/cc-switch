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

pub mod backup;
pub(crate) mod backup_meta;
pub mod content_summary;
mod dao;
mod migration;
mod read_cache;
mod schema;

#[cfg(test)]
mod tests;

// DAO 类型导出供外部使用
pub(crate) use dao::providers_seed::{
    is_official_seed_id, CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, CODEX_OFFICIAL_PROVIDER_ID,
};
pub(crate) use dao::proxy::{
    validate_cost_multiplier, validate_pricing_source, PRICING_SOURCE_REQUEST,
    PRICING_SOURCE_RESPONSE,
};
pub use dao::skills::SkillTokenStatus;
pub(crate) use dao::usage_rollup::last_rollup_cutoff;
pub use dao::usage_rollup::RollupTimezoneInfo;
pub use dao::FailoverQueueItem;
pub use dao::Profile;
pub use dao::SessionAnnotation;
pub use dao::{BackupScrubReport, SecretMigrationReport, SecretStorageStatus};
pub(crate) use schema::PricingSeed;

use crate::config::get_app_config_dir;
use crate::error::AppError;
use rusqlite::{hooks::Action, Connection};
use serde::Serialize;
use std::sync::Mutex;

// DAO 方法通过 impl Database 提供，无需额外导出

/// 当前 Schema 版本号
/// 每次修改表结构时递增，并在 schema.rs 中添加相应的迁移逻辑
pub(crate) const SCHEMA_VERSION: i32 = 22;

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
    /// settings 表读缓存（REF-04）：代理每个请求都要读几项配置，缓存后不再
    /// 每次 SELECT + JSON 解析。`settings_generation` 由更新回调在 settings 表
    /// 任意写入时递增，Backup API 整库写回时由调用方手动递增。
    ///
    /// 同一代数也用于代理热路径上的 `proxy_config` / 供应商读缓存（见 `read_cache.rs`）。
    settings_generation: read_cache::Generation,
    settings_cache: Mutex<(u64, std::collections::HashMap<String, Option<String>>)>,
    pub(crate) proxy_config_cache:
        read_cache::ReadCache<String, Option<crate::proxy::types::AppProxyConfig>>,
    pub(crate) providers_cache:
        read_cache::ReadCache<String, indexmap::IndexMap<String, crate::provider::Provider>>,
    pub(crate) provider_by_id_cache:
        read_cache::ReadCache<(String, String), Option<crate::provider::Provider>>,
    pub(crate) current_provider_cache: read_cache::ReadCache<String, Option<String>>,
    pub(crate) failover_queue_cache: read_cache::ReadCache<String, Vec<FailoverQueueItem>>,
    /// 定价查找缓存（REF-04）：请求里的模型名 → 命中的 `model_pricing` 行
    pub(crate) pricing_cache:
        read_cache::ReadCache<String, Option<crate::services::usage_stats::PricingRow>>,
    /// 代理请求结果待写入 `provider_health` 的队列（REF-04，见 `dao/proxy.rs`）
    pub(crate) pending_health: Mutex<Vec<dao::proxy::HealthUpdate>>,
    /// 其它进程 / 连接的提交（见 [`read_cache::ExternalChanges`]）
    external_changes: read_cache::ExternalChanges,
    /// 供应商密钥的系统钥匙串存储与解析缓存（FEAT-12）
    pub(crate) secrets: crate::services::secret_store::SecretVault,
}

/// 文件数据库的连接参数（REF-04 第一步）。
///
/// - `busy_timeout`：备份 / 导入等第二个连接写库时等待而不是立即 SQLITE_BUSY；
/// - WAL + `synchronous=NORMAL`：读不阻塞写，UI 查询与代理用量写入不再互相卡住；
///   所有备份/恢复都走 SQLite Backup API，WAL 旁路文件由 SQLite 自行处理；
/// - 数据库文件权限 0600（含 -wal / -shm）：库里存有供应商 API Key。
///
/// 任一 pragma 失败只记日志：旧行为（rollback journal）依旧可用。
fn apply_connection_pragmas(conn: &Connection, db_path: &std::path::Path) {
    if let Err(e) = conn.busy_timeout(std::time::Duration::from_secs(5)) {
        log::warn!("设置 busy_timeout 失败: {e}");
    }
    match conn.query_row("PRAGMA journal_mode = WAL;", [], |r| r.get::<_, String>(0)) {
        Ok(mode) if mode.eq_ignore_ascii_case("wal") => {}
        Ok(mode) => log::warn!("数据库未能切换到 WAL，当前 journal_mode={mode}"),
        Err(e) => log::warn!("启用 WAL 失败: {e}"),
    }
    if let Err(e) = conn.execute_batch("PRAGMA synchronous = NORMAL;") {
        log::warn!("设置 synchronous=NORMAL 失败: {e}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for suffix in ["", "-wal", "-shm"] {
            let path = std::path::PathBuf::from(format!("{}{suffix}", db_path.display()));
            if path.exists() {
                if let Err(e) =
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                {
                    log::warn!("设置数据库文件权限失败 {}: {e}", path.display());
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = db_path;
}

fn register_db_change_hook(
    conn: &mut Connection,
    settings_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
) {
    let update_generation = settings_generation.clone();
    let result = conn.update_hook(Some(
        move |action: Action, _database: &str, table: &str, _row_id: i64| match action {
            Action::SQLITE_INSERT | Action::SQLITE_UPDATE | Action::SQLITE_DELETE => {
                if read_cache::is_hot_table(table) {
                    update_generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                }
                crate::services::webdav_auto_sync::notify_db_changed(table);
                crate::services::s3_auto_sync::notify_db_changed(table);
            }
            _ => {}
        },
    ));
    // 回滚会撤销事务内已经被缓存的 settings 写入：同样让缓存失效（REF-04）
    let rollback_generation = settings_generation.clone();
    if let Err(e) = conn.rollback_hook(Some(move || {
        rollback_generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    })) {
        log::warn!("注册回滚回调失败: {e}");
    }
    if let Err(e) = result {
        // 只影响自动同步的变更通知，不影响数据库本身可用
        log::warn!("注册数据库变更回调失败，自动同步将不会被触发: {e}");
    }
}

impl Database {
    /// 读缓存当前的代数；顺带（节流地）检查其它进程是否提交过写入
    pub(crate) fn read_generation(&self) -> &std::sync::atomic::AtomicU64 {
        self.external_changes.poll(
            &self.conn,
            &self.settings_generation,
            read_cache::ExternalChanges::INTERVAL_MS,
        );
        &self.settings_generation
    }

    /// 整库被 Backup API 写回后调用：这类写入不经过更新回调（REF-04）。
    ///
    /// 让 settings 缓存以及代理热路径的全部读缓存一起失效。
    pub(crate) fn invalidate_settings_cache(&self) {
        self.settings_generation
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }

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
        apply_connection_pragmas(&conn, &db_path);
        let settings_generation = read_cache::new_generation();
        register_db_change_hook(&mut conn, settings_generation.clone());

        let db = Self {
            conn: Mutex::new(conn),
            settings_generation,
            settings_cache: Mutex::new((0, Default::default())),
            proxy_config_cache: Default::default(),
            providers_cache: Default::default(),
            provider_by_id_cache: Default::default(),
            current_provider_cache: Default::default(),
            failover_queue_cache: Default::default(),
            pricing_cache: Default::default(),
            pending_health: Default::default(),
            external_changes: Default::default(),
            secrets: crate::services::secret_store::SecretVault::system(&get_app_config_dir()),
        };
        db.create_tables()?;

        // Pre-migration backup: only when upgrading from an existing database
        {
            let conn = lock_conn!(db.conn);
            let version = Self::get_user_version(&conn)?;
            drop(conn);
            if version > 0 && version < SCHEMA_VERSION {
                log::info!(
                    "Creating pre-migration database backup (v{version} → v{SCHEMA_VERSION})"
                );
                if let Err(e) = db.backup_database_file() {
                    log::warn!("Pre-migration backup failed, continuing migration: {e}");
                }
            }
        }

        db.apply_schema_migrations()?;
        if let Err(e) = db.ensure_incremental_auto_vacuum() {
            log::warn!("Failed to ensure incremental auto-vacuum: {e}");
        }
        db.ensure_model_pricing_seeded()?;

        // Startup cleanup: prune old logs and reclaim space
        if let Err(e) = db.cleanup_old_reachability_logs(7) {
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
        Self::memory_with_secret_store(std::sync::Arc::new(
            crate::services::secret_store::MemoryStore::default(),
        ))
    }

    /// 内存数据库 + 指定的密钥存储（测试注入内存钥匙串，FEAT-12）
    pub(crate) fn memory_with_secret_store(
        store: std::sync::Arc<dyn crate::services::secret_store::SecretStore>,
    ) -> Result<Self, AppError> {
        let mut conn =
            Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;

        // 启用外键约束
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        let settings_generation = read_cache::new_generation();
        register_db_change_hook(&mut conn, settings_generation.clone());

        let db = Self {
            conn: Mutex::new(conn),
            settings_generation,
            settings_cache: Mutex::new((0, Default::default())),
            proxy_config_cache: Default::default(),
            providers_cache: Default::default(),
            provider_by_id_cache: Default::default(),
            current_provider_cache: Default::default(),
            failover_queue_cache: Default::default(),
            pricing_cache: Default::default(),
            pending_health: Default::default(),
            external_changes: Default::default(),
            secrets: crate::services::secret_store::SecretVault::new(store),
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
