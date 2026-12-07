//! 数据库备份和恢复
//!
//! 提供 SQL 导出/导入和二进制快照备份功能。

use super::{lock_conn, run_incremental_vacuum, Database, SCHEMA_VERSION};
use crate::config::{ensure_private_dir, ensure_private_file, get_app_config_dir};
use crate::error::AppError;
use chrono::{Local, Utc};
use regex::Regex;
use rusqlite::backup::Backup;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use tempfile::NamedTempFile;

const CC_SWITCH_SQL_EXPORT_HEADER: &str = "-- CC Switch SQLite 导出";

/// The only pragmas `dump_sql` emits; any other pragma in an imported dump is rejected.
const IMPORT_ALLOWED_PRAGMAS: &[&str] = &["foreign_keys", "user_version"];

/// Authorizer installed while an imported or synced SQL dump runs on the staging database.
///
/// A dump only needs to create tables/indexes and insert rows into `main`. Everything that
/// can reach other files (`ATTACH`, and `VACUUM INTO`, which attaches internally), touch
/// another schema, or leave executable objects behind (triggers, views, virtual tables)
/// is denied, as is every pragma the exporter never writes (e.g. `writable_schema`).
///
/// `AuthAction::Unknown` is denied too: rusqlite reports an action that way when SQLite
/// passes it without the expected arguments, e.g. `ATTACH 'a' || 'b'`, whose computed
/// filename reaches the authorizer as NULL instead of as `AuthAction::Attach`.
fn sql_import_authorization(ctx: AuthContext<'_>) -> Authorization {
    if ctx.database_name.is_some_and(|db| db != "main") {
        return Authorization::Deny;
    }

    match ctx.action {
        AuthAction::Unknown { .. }
        | AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::CreateTrigger { .. }
        | AuthAction::CreateTempTrigger { .. }
        | AuthAction::CreateView { .. }
        | AuthAction::CreateTempView { .. }
        | AuthAction::CreateVtable { .. }
        | AuthAction::CreateTempTable { .. }
        | AuthAction::CreateTempIndex { .. }
        | AuthAction::AlterTable { .. } => Authorization::Deny,
        AuthAction::Pragma { pragma_name, .. } => {
            if IMPORT_ALLOWED_PRAGMAS
                .iter()
                .any(|allowed| pragma_name.eq_ignore_ascii_case(allowed))
            {
                Authorization::Allow
            } else {
                Authorization::Deny
            }
        }
        _ => Authorization::Allow,
    }
}

/// File names produced by `backup_database_file`; only these take part in retention.
static AUTO_BACKUP_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^db_backup_[0-9]{8}_[0-9]{6}(_[0-9]+)?\.db$").expect("valid backup name regex")
});

/// Whether `name` is a plain `*.db` file name that resolves directly inside `backups/`.
///
/// Comparing with `Path::file_name` rules out separators, `.`/`..` and drive prefixes,
/// so files such as `before-upgrade..db` (once creatable by renaming) stay restorable,
/// renamable and deletable without reopening path traversal.
fn is_backup_filename(name: &str) -> bool {
    name.ends_with(".db")
        && !name.contains(['/', '\\', '\0'])
        && Path::new(name).file_name() == Some(OsStr::new(name))
}

/// Tables whose data rows are skipped when exporting for WebDAV sync.
///
/// `session_log_sync` holds this device's transcript cursors (file path -> mtime/offset);
/// another device must never adopt them.
const SYNC_SKIP_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "provider_health",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync",
];

/// Tables whose local rows survive a WebDAV import: they are copied from the live
/// database into the staged import while the main connection is locked for the swap.
/// Excludes ephemeral tables like provider_health that can safely rebuild at runtime.
const SYNC_PRESERVE_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync",
];

#[cfg(test)]
thread_local! {
    /// `snapshot_to_memory` calls made on this thread; per-thread so parallel tests cannot
    /// disturb each other's counts.
    static SNAPSHOT_TO_MEMORY_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A database backup entry for the UI
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: String, // ISO 8601
}

impl Database {
    /// 导出为 SQLite 兼容的 SQL 文本（内存字符串，完整导出）
    pub fn export_sql_string(&self) -> Result<String, AppError> {
        let snapshot = self.snapshot_to_memory()?;
        Self::dump_sql(&snapshot, &[])
    }

    /// Export SQL for sync (WebDAV/S3), skipping local-only tables' data.
    ///
    /// Dumps straight from the live connection under its lock instead of taking a memory
    /// snapshot: the skipped tables (request logs, rollups, ...) are the bulk of the
    /// database, so copying every page first would cost far more RAM and lock time than
    /// dumping the remaining config tables. Writers go through the same mutex, so the dump
    /// is consistent without an explicit transaction.
    pub fn export_sql_string_for_sync(&self) -> Result<String, AppError> {
        let conn = lock_conn!(self.conn);
        Self::dump_sql(&conn, SYNC_SKIP_TABLES)
    }

    /// 导出为 SQLite 兼容的 SQL 文本
    ///
    /// 导出内容包含所有供应商 API Key，unix 下文件权限固定为 0600。
    pub fn export_sql(&self, target_path: &Path) -> Result<(), AppError> {
        let dump = self.export_sql_string()?;

        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }

        crate::config::atomic_write_private(target_path, dump.as_bytes())
    }

    /// 从 SQL 文件导入，返回生成的备份 ID（若无备份则为空字符串）
    pub fn import_sql(&self, source_path: &Path) -> Result<String, AppError> {
        if !source_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "SQL 文件不存在: {}",
                source_path.display()
            )));
        }

        let sql_raw = fs::read_to_string(source_path).map_err(|e| AppError::io(source_path, e))?;
        let sql_content = sql_raw.trim_start_matches('\u{feff}');
        self.import_sql_string(sql_content)
    }

    /// 从 SQL 字符串导入，返回生成的备份 ID（若无备份则为空字符串）
    pub fn import_sql_string(&self, sql_raw: &str) -> Result<String, AppError> {
        self.import_sql_string_inner(sql_raw, &[])
    }

    /// Import SQL generated for sync, keeping this device's local-only tables
    /// (logs, rollups, session cursors) when replacing the main database.
    pub(crate) fn import_sql_string_for_sync(&self, sql_raw: &str) -> Result<String, AppError> {
        self.import_sql_string_inner(sql_raw, SYNC_PRESERVE_TABLES)
    }

    fn import_sql_string_inner(
        &self,
        sql_raw: &str,
        preserve_tables: &[&str],
    ) -> Result<String, AppError> {
        // 在临时数据库执行导入并完成校验，确保失败既不会污染主库，也不会产生/轮换备份
        let (_staging_file, staging) = Self::stage_sql_import(sql_raw)?;

        // 校验通过后才备份现有数据库，再原子替换主库
        let backup_path = self.backup_database_file()?;
        self.swap_in_staging(&staging, preserve_tables)?;

        let backup_id = backup_path
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        Ok(backup_id)
    }

    /// 在暂存数据库中执行 CC Switch SQL 导出并完成校验/迁移，返回待替换主库的暂存库。
    ///
    /// 返回的临时文件句柄必须与连接一起存活，否则文件会被提前删除。
    fn stage_sql_import(sql_raw: &str) -> Result<(NamedTempFile, Connection), AppError> {
        let sql_content = sql_raw.trim_start_matches('\u{feff}');
        Self::validate_cc_switch_sql_export(sql_content)?;

        let (staging_file, staging) = Self::new_staging_db()?;
        Self::execute_import_sql(&staging, sql_content)?;
        Self::finalize_staging(&staging, true)?;
        Ok((staging_file, staging))
    }

    /// 在 `sql_import_authorization` 沙箱中执行导入的 SQL。
    ///
    /// 授权器只在执行导入文本期间生效，随后的建表、迁移和校验不受限制。
    fn execute_import_sql(conn: &Connection, sql: &str) -> Result<(), AppError> {
        conn.authorizer(Some(sql_import_authorization));
        let result = conn.execute_batch(sql);
        conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);

        result.map_err(|e| {
            if e.sqlite_error_code() == Some(ErrorCode::AuthorizationForStatementDenied) {
                log::warn!("SQL 导入包含被拒绝的语句: {e}");
                AppError::localized(
                    "backup.sql.forbidden_statement",
                    "SQL 备份包含不允许的语句（ATTACH、触发器、PRAGMA 等），已拒绝导入。",
                    "The SQL backup contains a forbidden statement (ATTACH, trigger, PRAGMA, ...) and was rejected.",
                )
            } else {
                AppError::Database(format!("执行 SQL 导入失败: {e}"))
            }
        })
    }

    /// 创建内存快照以避免长时间持有数据库锁
    pub(crate) fn snapshot_to_memory(&self) -> Result<Connection, AppError> {
        #[cfg(test)]
        SNAPSHOT_TO_MEMORY_CALLS.with(|calls| calls.set(calls.get() + 1));

        let conn = lock_conn!(self.conn);
        let mut snapshot =
            Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;

        {
            let backup =
                Backup::new(&conn, &mut snapshot).map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }

        Ok(snapshot)
    }

    /// 创建临时的暂存数据库，导入/恢复的数据先写入这里并完成校验，再整体替换主库。
    ///
    /// 返回的临时文件句柄必须与连接一起存活，否则文件会被提前删除。
    fn new_staging_db() -> Result<(NamedTempFile, Connection), AppError> {
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建临时数据库文件失败".to_string(),
            source: e,
        })?;
        let conn =
            Connection::open(temp_file.path()).map_err(|e| AppError::Database(e.to_string()))?;
        // auto_vacuum 必须在建表前设置才无需 VACUUM 重建
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA auto_vacuum = INCREMENTAL;")
            .map_err(|e| AppError::Database(format!("初始化临时数据库失败: {e}")))?;
        Ok((temp_file, conn))
    }

    /// 校验暂存数据库并将其升级到当前 Schema；任何一步失败都不会触及主库。
    fn finalize_staging(conn: &Connection, require_basic_state: bool) -> Result<(), AppError> {
        Self::quick_check(conn)?;

        let version = Self::get_user_version(conn)?;
        if version > SCHEMA_VERSION {
            return Err(AppError::localized(
                "backup.restore.too_new",
                format!(
                    "备份的数据库版本（{version}）高于当前应用支持的版本（{SCHEMA_VERSION}），请升级 CC Switch 后再恢复。"
                ),
                format!(
                    "The backup uses database version {version}, which is newer than the version supported by this app ({SCHEMA_VERSION}). Please update CC Switch before restoring it."
                ),
            ));
        }

        Self::create_tables_on_conn(conn)?;
        Self::apply_schema_migrations_on_conn(conn)?;
        Self::ensure_model_pricing_seeded_on_conn(conn)?;
        if require_basic_state {
            Self::validate_basic_state(conn)?;
        }

        // Backup 会把暂存库的文件头（含 auto_vacuum 模式）一并复制到主库
        Self::ensure_incremental_auto_vacuum_on_conn(conn)?;
        Ok(())
    }

    fn quick_check(conn: &Connection) -> Result<(), AppError> {
        let results = conn
            .prepare("PRAGMA quick_check")
            .and_then(|mut stmt| {
                stmt.query_map([], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(Self::corrupt_backup_error)?;

        if results.len() == 1 && results[0] == "ok" {
            Ok(())
        } else {
            Err(Self::corrupt_backup_error(results.join("; ")))
        }
    }

    fn corrupt_backup_error(detail: impl std::fmt::Display) -> AppError {
        AppError::localized(
            "backup.restore.corrupt",
            format!("备份数据库已损坏或不是有效的 SQLite 数据库：{detail}"),
            format!("The backup is corrupted or is not a valid SQLite database: {detail}"),
        )
    }

    /// 用已校验的暂存数据库整体替换主库内容。
    ///
    /// `preserve` 中的表在同一次持锁期间先从主库复制到暂存库，
    /// 因此暂存期间代理/会话同步写入主库的行不会在替换时丢失。
    fn swap_in_staging(&self, staging: &Connection, preserve: &[&str]) -> Result<(), AppError> {
        let mut main_conn = lock_conn!(self.conn);
        if !preserve.is_empty() {
            Self::copy_preserved_tables(&main_conn, staging, preserve)?;
        }
        let backup =
            Backup::new(staging, &mut main_conn).map_err(|e| AppError::Database(e.to_string()))?;
        backup
            .step(-1)
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    fn validate_cc_switch_sql_export(sql: &str) -> Result<(), AppError> {
        let trimmed = sql.trim_start();
        if trimmed.starts_with(CC_SWITCH_SQL_EXPORT_HEADER) {
            return Ok(());
        }

        Err(AppError::localized(
            "backup.sql.invalid_format",
            "仅支持导入由 CC Switch 导出的 SQL 备份文件。",
            "Only SQL backups exported by CC Switch are supported.",
        ))
    }

    /// 在 `target` 的单个事务内用 `source` 的行整体替换 `tables` 中各表的数据。
    ///
    /// 任一侧缺少的表会被跳过；只复制两侧都存在的列（按 `source` 的列顺序），
    /// 因此目标表多出或重排的列不会影响复制。
    fn copy_preserved_tables(
        source: &Connection,
        target: &Connection,
        tables: &[&str],
    ) -> Result<(), AppError> {
        let tx = target
            .unchecked_transaction()
            .map_err(|e| AppError::Database(format!("开启事务失败: {e}")))?;

        for table in tables {
            if !Self::table_exists(source, table)? || !Self::table_exists(&tx, table)? {
                continue;
            }

            let target_columns = Self::get_table_columns(&tx, table)?;
            let columns: Vec<String> = Self::get_table_columns(source, table)?
                .into_iter()
                .filter(|column| target_columns.contains(column))
                .collect();
            if columns.is_empty() {
                continue;
            }

            tx.execute(&format!("DELETE FROM \"{table}\""), [])
                .map_err(|e| AppError::Database(format!("清空表 {table} 失败: {e}")))?;

            let cols = columns
                .iter()
                .map(|column| format!("\"{column}\""))
                .collect::<Vec<_>>()
                .join(", ");
            let placeholders = (1..=columns.len())
                .map(|idx| format!("?{idx}"))
                .collect::<Vec<_>>()
                .join(", ");

            let mut insert = tx
                .prepare(&format!(
                    "INSERT INTO \"{table}\" ({cols}) VALUES ({placeholders})"
                ))
                .map_err(|e| AppError::Database(format!("准备写入表 {table} 失败: {e}")))?;
            let mut select = source
                .prepare(&format!("SELECT {cols} FROM \"{table}\""))
                .map_err(|e| AppError::Database(format!("读取表 {table} 失败: {e}")))?;
            let mut rows = select
                .query([])
                .map_err(|e| AppError::Database(format!("查询表 {table} 数据失败: {e}")))?;

            while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
                let values = (0..columns.len())
                    .map(|idx| row.get::<_, rusqlite::types::Value>(idx))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| AppError::Database(e.to_string()))?;
                insert
                    .execute(rusqlite::params_from_iter(values.iter()))
                    .map_err(|e| AppError::Database(format!("恢复表 {table} 数据失败: {e}")))?;
            }
        }

        tx.commit()
            .map_err(|e| AppError::Database(format!("提交保留表数据失败: {e}")))
    }

    /// Periodic backup: create a new backup if the latest one is older than the configured
    /// interval, then run log maintenance. A failed backup does not skip the maintenance (this
    /// is the only path that prunes logs); its error is returned once maintenance has run.
    pub(crate) fn periodic_backup_if_needed(&self) -> Result<(), AppError> {
        let backup_result = self.periodic_backup_step();
        if let Err(e) = &backup_result {
            log::warn!("Periodic backup failed, continuing with maintenance: {e}");
        }
        self.periodic_maintenance()?;
        backup_result
    }

    fn periodic_backup_step(&self) -> Result<(), AppError> {
        let interval_hours = crate::settings::effective_backup_interval_hours();
        if interval_hours > 0 {
            let backup_dir = get_app_config_dir().join("backups");
            if !backup_dir.exists() {
                self.backup_database_file()?;
            } else {
                let latest = fs::read_dir(&backup_dir).ok().and_then(|entries| {
                    entries
                        .filter_map(|e| e.ok())
                        .filter(|e| e.path().extension().map(|ext| ext == "db").unwrap_or(false))
                        .filter_map(|e| e.metadata().ok().and_then(|m| m.modified().ok()))
                        .max()
                });

                let interval_secs = u64::from(interval_hours) * 3600;
                let needs_backup = match latest {
                    None => true,
                    Some(last_modified) => {
                        last_modified.elapsed().unwrap_or_default()
                            > std::time::Duration::from_secs(interval_secs)
                    }
                };

                if needs_backup {
                    log::info!(
                        "Periodic backup: latest backup is older than {interval_hours} hours, creating new backup"
                    );
                    self.backup_database_file()?;
                }
            }
        }
        Ok(())
    }

    /// Periodic maintenance is always enabled, regardless of auto-backup settings or outcome.
    fn periodic_maintenance(&self) -> Result<(), AppError> {
        let mut reclaimed_rows = 0u64;
        match self.cleanup_old_stream_check_logs(7) {
            Ok(deleted) => {
                reclaimed_rows += deleted;
            }
            Err(e) => {
                log::warn!("Periodic stream_check_logs cleanup failed: {e}");
            }
        }
        match self.rollup_and_prune(crate::settings::effective_usage_log_retain_days()) {
            Ok(deleted) => {
                reclaimed_rows += deleted;
            }
            Err(e) => {
                log::warn!("Periodic rollup_and_prune failed: {e}");
            }
        }
        if reclaimed_rows > 0 {
            let conn = lock_conn!(self.conn);
            if let Err(e) = run_incremental_vacuum(&conn) {
                log::warn!("Periodic incremental vacuum failed: {e}");
            }
        }

        Ok(())
    }

    /// 生成一致性快照备份，返回备份文件路径（不存在主库时返回 None）
    pub(crate) fn backup_database_file(&self) -> Result<Option<PathBuf>, AppError> {
        let db_path = get_app_config_dir().join("cc-switch.db");
        if !db_path.exists() {
            return Ok(None);
        }

        let backup_dir = db_path
            .parent()
            .ok_or_else(|| AppError::Config("无效的数据库路径".to_string()))?
            .join("backups");

        fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
        // 备份包含全部 API Key；即使数据目录是用户自选目录，backups 子目录也归本应用所有
        ensure_private_dir(&backup_dir);

        let base_id = format!("db_backup_{}", Local::now().format("%Y%m%d_%H%M%S"));
        let mut backup_id = base_id.clone();
        let mut backup_path = backup_dir.join(format!("{backup_id}.db"));
        let mut counter = 1;
        while backup_path.exists() {
            backup_id = format!("{base_id}_{counter}");
            backup_path = backup_dir.join(format!("{backup_id}.db"));
            counter += 1;
        }

        {
            let conn = lock_conn!(self.conn);
            let mut dest_conn =
                Connection::open(&backup_path).map_err(|e| AppError::Database(e.to_string()))?;
            let backup = Backup::new(&conn, &mut dest_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        ensure_private_file(&backup_path);

        Self::cleanup_db_backups(&backup_dir)?;
        Ok(Some(backup_path))
    }

    /// 清理旧的自动备份，保留最新的 N 个。
    ///
    /// 只有符合自动命名规则的文件参与轮换；用户重命名过的备份会一直保留到手动删除。
    fn cleanup_db_backups(dir: &Path) -> Result<(), AppError> {
        let retain = crate::settings::effective_backup_retain_count();
        let mut auto_backups = match fs::read_dir(dir) {
            Ok(iter) => iter
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| AUTO_BACKUP_NAME.is_match(name))
                })
                .map(|entry| {
                    let modified = entry.metadata().and_then(|m| m.modified()).ok();
                    (entry.path(), modified)
                })
                .collect::<Vec<_>>(),
            Err(_) => return Ok(()),
        };

        if auto_backups.len() <= retain {
            return Ok(());
        }

        let remove_count = auto_backups.len() - retain;
        // 无法读取修改时间的条目视为最新，避免被优先删除
        auto_backups.sort_by_key(|(_, modified)| (modified.is_none(), *modified));

        for (path, _) in auto_backups.into_iter().take(remove_count) {
            if let Err(err) = fs::remove_file(&path) {
                log::warn!("删除旧数据库备份失败 {}: {}", path.display(), err);
            }
        }
        Ok(())
    }

    /// 基础状态校验
    fn validate_basic_state(conn: &Connection) -> Result<(), AppError> {
        let provider_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM providers", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mcp_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM mcp_servers", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;

        if provider_count == 0 && mcp_count == 0 {
            return Err(AppError::Config(
                "导入的 SQL 未包含有效的供应商或 MCP 数据".to_string(),
            ));
        }
        Ok(())
    }

    /// 导出数据库为 SQL 文本（`skip_tables` 只导出表结构，不导出数据）
    ///
    /// Must stay read-only on `conn`: `export_sql_string_for_sync` passes the live, shared
    /// connection rather than a snapshot, so any write, pragma change or open transaction
    /// here would leak into the running app.
    fn dump_sql(conn: &Connection, skip_tables: &[&str]) -> Result<String, AppError> {
        let mut output = String::new();
        let timestamp = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let user_version: i64 = conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .unwrap_or(0);

        output.push_str(&format!(
            "-- CC Switch SQLite 导出\n-- 生成时间: {timestamp}\n-- user_version: {user_version}\n"
        ));
        output.push_str("PRAGMA foreign_keys=OFF;\n");
        output.push_str(&format!("PRAGMA user_version={user_version};\n"));
        output.push_str("BEGIN TRANSACTION;\n");

        // 导出 schema
        let mut stmt = conn
            .prepare(
                "SELECT type, name, tbl_name, sql
                 FROM sqlite_master
                 WHERE sql NOT NULL AND type IN ('table','index','trigger','view')
                 ORDER BY type='table' DESC, name",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut tables = Vec::new();
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(e.to_string()))?;
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let obj_type: String = row.get(0).map_err(|e| AppError::Database(e.to_string()))?;
            let name: String = row.get(1).map_err(|e| AppError::Database(e.to_string()))?;
            let sql: String = row.get(3).map_err(|e| AppError::Database(e.to_string()))?;

            // 跳过 SQLite 内部对象（如 sqlite_sequence）
            if name.starts_with("sqlite_") {
                continue;
            }

            output.push_str(&sql);
            output.push_str(";\n");

            if obj_type == "table" && !name.starts_with("sqlite_") {
                tables.push(name);
            }
        }

        // 导出数据
        for table in tables {
            if skip_tables.iter().any(|t| *t == table) {
                continue;
            }
            let columns = Self::get_table_columns(conn, &table)?;
            if columns.is_empty() {
                continue;
            }

            let mut stmt = conn
                .prepare(&format!("SELECT * FROM \"{table}\""))
                .map_err(|e| AppError::Database(e.to_string()))?;
            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Database(e.to_string()))?;

            while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
                let mut values = Vec::with_capacity(columns.len());
                for idx in 0..columns.len() {
                    let value = row
                        .get_ref(idx)
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    values.push(Self::format_sql_value(value)?);
                }

                let cols = columns
                    .iter()
                    .map(|c| format!("\"{c}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                output.push_str(&format!(
                    "INSERT INTO \"{table}\" ({cols}) VALUES ({});\n",
                    values.join(", ")
                ));
            }
        }

        output.push_str("COMMIT;\nPRAGMA foreign_keys=ON;\n");
        Ok(output)
    }

    /// 获取表的列名列表
    fn get_table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info(\"{table}\")"))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let iter = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut columns = Vec::new();
        for col in iter {
            columns.push(col.map_err(|e| AppError::Database(e.to_string()))?);
        }
        Ok(columns)
    }

    /// 格式化 SQL 值
    fn format_sql_value(value: ValueRef<'_>) -> Result<String, AppError> {
        match value {
            ValueRef::Null => Ok("NULL".to_string()),
            ValueRef::Integer(i) => Ok(i.to_string()),
            ValueRef::Real(f) => Ok(f.to_string()),
            ValueRef::Text(t) => {
                let text = std::str::from_utf8(t)
                    .map_err(|e| AppError::Database(format!("文本字段不是有效的 UTF-8: {e}")))?;
                let escaped = text.replace('\'', "''");
                Ok(format!("'{escaped}'"))
            }
            ValueRef::Blob(bytes) => {
                let mut s = String::from("X'");
                for b in bytes {
                    use std::fmt::Write;
                    let _ = write!(&mut s, "{b:02X}");
                }
                s.push('\'');
                Ok(s)
            }
        }
    }

    /// List all database backup files, sorted by creation time (newest first)
    pub fn list_backups() -> Result<Vec<BackupEntry>, AppError> {
        let backup_dir = get_app_config_dir().join("backups");
        if !backup_dir.exists() {
            return Ok(vec![]);
        }

        let mut entries: Vec<BackupEntry> = fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|ext| ext == "db").unwrap_or(false))
            .filter_map(|e| {
                let metadata = e.metadata().ok()?;
                let filename = e.file_name().to_string_lossy().to_string();
                let size_bytes = metadata.len();
                let created_at = metadata
                    .modified()
                    .ok()
                    .map(|t| {
                        let dt: chrono::DateTime<Utc> = t.into();
                        dt.to_rfc3339()
                    })
                    .unwrap_or_default();
                Some(BackupEntry {
                    filename,
                    size_bytes,
                    created_at,
                })
            })
            .collect();

        // Sort by created_at descending (newest first)
        entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(entries)
    }

    /// Restore database from a backup file. Returns the safety backup ID.
    pub fn restore_from_backup(&self, filename: &str) -> Result<String, AppError> {
        // Security: validate filename to prevent path traversal
        if !is_backup_filename(filename) {
            return Err(AppError::InvalidInput(
                "Invalid backup filename".to_string(),
            ));
        }

        let backup_dir = get_app_config_dir().join("backups");
        let backup_path = backup_dir.join(filename);

        if !backup_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {filename}"
            )));
        }

        // Step 1: Copy the backup into a staging database before anything else
        // touches backups/ — the safety backup below may rotate this very file out.
        // Read-only open never creates a missing file.
        let (_staging_file, mut staging) = Self::new_staging_db()?;
        {
            let source = Connection::open_with_flags(
                &backup_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(Self::corrupt_backup_error)?;
            if !Self::table_exists(&source, "providers").map_err(Self::corrupt_backup_error)? {
                return Err(AppError::localized(
                    "backup.restore.not_cc_switch",
                    format!("{filename} 不是 CC Switch 数据库备份。"),
                    format!("{filename} is not a CC Switch database backup."),
                ));
            }
            let backup = Backup::new(&source, &mut staging).map_err(Self::corrupt_backup_error)?;
            backup.step(-1).map_err(Self::corrupt_backup_error)?;
        }

        // Step 2: Validate and migrate the staged copy (backup may be from an older version)
        Self::finalize_staging(&staging, false)?;

        // Step 3: Create safety backup of current database
        let safety_backup = self.backup_database_file()?;
        let safety_id = safety_backup
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        // Step 4: Replace the main database with the validated copy
        self.swap_in_staging(&staging, &[])?;

        log::info!("Database restored from backup: {filename}, safety backup: {safety_id}");
        Ok(safety_id)
    }

    /// Rename a backup file. Returns the new filename.
    pub fn rename_backup(old_filename: &str, new_name: &str) -> Result<String, AppError> {
        // Validate old filename (path traversal + .db suffix)
        if !is_backup_filename(old_filename) {
            return Err(AppError::InvalidInput(
                "Invalid backup filename".to_string(),
            ));
        }

        // Clean new name
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "New name cannot be empty".to_string(),
            ));
        }

        // Length limit (without .db suffix)
        let name_part = trimmed.strip_suffix(".db").unwrap_or(trimmed);
        if name_part.is_empty() {
            return Err(AppError::InvalidInput(
                "New name cannot be empty".to_string(),
            ));
        }
        if name_part.len() > 100 {
            return Err(AppError::InvalidInput(
                "Name too long (max 100 characters)".to_string(),
            ));
        }

        // Prevent path traversal in new name. A trailing '.' would yield "<name>..db",
        // and the result must pass the same check restore/delete apply to existing names.
        let new_filename = format!("{name_part}.db");
        if name_part.contains("..")
            || name_part.ends_with('.')
            || !is_backup_filename(&new_filename)
        {
            return Err(AppError::InvalidInput(
                "Invalid characters in new name".to_string(),
            ));
        }

        let backup_dir = get_app_config_dir().join("backups");
        let old_path = backup_dir.join(old_filename);
        let new_path = backup_dir.join(&new_filename);

        if !old_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {old_filename}"
            )));
        }

        if new_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "A backup named '{new_filename}' already exists"
            )));
        }

        fs::rename(&old_path, &new_path).map_err(|e| AppError::io(&old_path, e))?;
        log::info!("Renamed backup: {old_filename} -> {new_filename}");
        Ok(new_filename)
    }

    /// Delete a backup file permanently.
    pub fn delete_backup(filename: &str) -> Result<(), AppError> {
        // Validate filename (path traversal + .db suffix)
        if !is_backup_filename(filename) {
            return Err(AppError::InvalidInput(
                "Invalid backup filename".to_string(),
            ));
        }

        let backup_path = get_app_config_dir().join("backups").join(filename);
        if !backup_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {filename}"
            )));
        }

        fs::remove_file(&backup_path).map_err(|e| AppError::io(&backup_path, e))?;
        log::info!("Deleted backup: {filename}");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        sql_import_authorization, Database, CC_SWITCH_SQL_EXPORT_HEADER, SCHEMA_VERSION,
        SNAPSHOT_TO_MEMORY_CALLS, SYNC_PRESERVE_TABLES, SYNC_SKIP_TABLES,
    };
    use crate::error::AppError;
    use crate::settings::{update_settings, AppSettings};
    use rusqlite::backup::Backup;
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization, TransactionOperation};
    use rusqlite::Connection;
    use serial_test::serial;
    use std::collections::BTreeSet;
    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    /// Isolated `CC_SWITCH_TEST_HOME` with a placeholder `cc-switch.db` (so
    /// `backup_database_file` really writes) and a fixed backup retention.
    struct TestHome {
        dir: tempfile::TempDir,
        old_home: Option<OsString>,
        old_settings: AppSettings,
    }

    impl TestHome {
        fn new(retain: u32) -> Self {
            let dir = tempfile::tempdir().expect("create test home");
            let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            let old_settings = crate::settings::get_settings();

            let app_dir = dir.path().join(".cc-switch");
            fs::create_dir_all(app_dir.join("backups")).expect("create backups dir");
            fs::write(app_dir.join("cc-switch.db"), b"").expect("create placeholder db");
            update_settings(AppSettings {
                backup_retain_count: Some(retain),
                ..AppSettings::default()
            })
            .expect("set backup retention");

            Self {
                dir,
                old_home,
                old_settings,
            }
        }

        fn backup_dir(&self) -> PathBuf {
            self.dir.path().join(".cc-switch").join("backups")
        }

        fn backup_path(&self, name: &str) -> PathBuf {
            self.backup_dir().join(name)
        }

        fn db_files(&self) -> BTreeSet<String> {
            fs::read_dir(self.backup_dir())
                .expect("read backups dir")
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().to_string())
                .filter(|name| name.ends_with(".db"))
                .collect()
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            let _ = update_settings(self.old_settings.clone());
            match self.old_home.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    /// In-memory database at the current schema version holding the given providers.
    fn db_with_providers(ids: &[&str]) -> Result<Database, AppError> {
        let db = Database::memory()?;
        db.apply_schema_migrations()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            for id in ids {
                conn.execute(
                    "INSERT INTO providers (id, app_type, name, settings_config, meta)
                     VALUES (?1, 'claude', ?1, '{}', '{}')",
                    [id],
                )?;
            }
        }
        Ok(db)
    }

    fn write_db_file(db: &Database, path: &Path) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let mut dest = Connection::open(path)?;
        Backup::new(&conn, &mut dest)?.step(-1)?;
        Ok(())
    }

    fn set_mtime(path: &Path, age: Duration) {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(SystemTime::now() - age))
            .expect("set backup mtime");
    }

    fn provider_ids(db: &Database) -> Result<Vec<String>, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn.prepare("SELECT id FROM providers ORDER BY id")?;
        let ids = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(ids)
    }

    fn user_version(db: &Database) -> Result<i32, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        Database::get_user_version(&conn)
    }

    fn auto_vacuum(db: &Database) -> Result<i32, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        Database::get_auto_vacuum_mode(&conn)
    }

    fn localized_key(err: AppError) -> &'static str {
        match err {
            AppError::Localized { key, .. } => key,
            other => panic!("expected localized error, got {other:?}"),
        }
    }

    const DAY: Duration = Duration::from_secs(86400);

    type SessionCursor = (String, i64, i64, i64);

    fn insert_session_cursor(
        db: &Database,
        file_path: &str,
        last_modified: i64,
        last_line_offset: i64,
    ) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
             VALUES (?1, ?2, ?3, 1000)",
            rusqlite::params![file_path, last_modified, last_line_offset],
        )?;
        Ok(())
    }

    fn session_cursors(db: &Database) -> Result<Vec<SessionCursor>, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn.prepare(
            "SELECT file_path, last_modified, last_line_offset, last_synced_at
             FROM session_log_sync ORDER BY file_path",
        )?;
        let cursors = stmt
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(cursors)
    }

    fn insert_request_log(db: &Database, request_id: &str) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?1, 'local-provider', 'claude', 'claude-3', 100, 50, '0.01', 120, 200, 1000)",
            [request_id],
        )?;
        Ok(())
    }

    fn request_log_ids(db: &Database) -> Result<Vec<String>, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt =
            conn.prepare("SELECT request_id FROM proxy_request_logs ORDER BY request_id")?;
        let ids = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(ids)
    }

    /// The sync export as it was built before it dumped the live connection: copy every
    /// page into memory, then dump the copy.
    fn snapshot_sync_export(db: &Database) -> Result<String, AppError> {
        let snapshot = db.snapshot_to_memory()?;
        Database::dump_sql(&snapshot, SYNC_SKIP_TABLES)
    }

    fn without_generated_at(dump: &str) -> String {
        dump.lines()
            .filter(|line| !line.starts_with("-- 生成时间:"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn snapshot_calls() -> usize {
        SNAPSHOT_TO_MEMORY_CALLS.with(|calls| calls.get())
    }

    #[test]
    fn sync_export_matches_snapshot_export() -> Result<(), AppError> {
        let db = db_with_providers(&["provider-a", "provider-b"])?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute_batch(
                "INSERT INTO mcp_servers (id, name, server_config, enabled_claude)
                 VALUES ('mcp-fs', 'filesystem', '{\"command\":\"npx\"}', 1);
                 INSERT INTO prompts (id, app_type, name, content)
                 VALUES ('prompt-1', 'claude', 'Reviewer', 'Be terse.');
                 INSERT INTO settings (key, value) VALUES ('sync_probe', 'on');
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10000)
                 INSERT INTO proxy_request_logs (
                     request_id, provider_id, app_type, model, input_tokens, output_tokens,
                     total_cost_usd, latency_ms, status_code, created_at
                 )
                 SELECT 'req-' || i, 'provider-a', 'claude', 'claude-3', i, i, '0.01', 100, 200,
                        1000 + i
                 FROM n;",
            )?;
            let logs: i64 =
                conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                    row.get(0)
                })?;
            assert_eq!(logs, 10_000);
        }

        let live = db.export_sql_string_for_sync()?;
        let snapshot = snapshot_sync_export(&db)?;
        assert_eq!(without_generated_at(&live), without_generated_at(&snapshot));

        assert!(live.contains("INSERT INTO \"mcp_servers\""));
        assert!(live.contains("INSERT INTO \"prompts\""));
        assert!(live.contains("'sync_probe'"));
        assert!(live.contains("CREATE TABLE proxy_request_logs"));
        assert!(!live.contains("INSERT INTO \"proxy_request_logs\""));
        Ok(())
    }

    #[test]
    fn sync_export_does_not_snapshot() -> Result<(), AppError> {
        let db = db_with_providers(&["provider-a"])?;

        let before = snapshot_calls();
        db.export_sql_string_for_sync()?;
        assert_eq!(
            snapshot_calls(),
            before,
            "sync export must not copy the database"
        );

        // The full export still snapshots, which shows the counter observes the calls.
        db.export_sql_string()?;
        assert_eq!(snapshot_calls(), before + 1);
        Ok(())
    }

    #[test]
    fn sync_export_skips_session_log_sync() -> Result<(), AppError> {
        let db = db_with_providers(&["local-provider"])?;
        insert_session_cursor(&db, "/home/u/.claude/projects/a.jsonl", 111, 7)?;

        let sync_dump = db.export_sql_string_for_sync()?;
        assert!(
            !sync_dump.contains("INSERT INTO \"session_log_sync\""),
            "device-local session cursors must not be uploaded"
        );
        assert!(
            db.export_sql_string()?
                .contains("INSERT INTO \"session_log_sync\""),
            "a full export still contains the cursors"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_preserves_session_log_sync() -> Result<(), AppError> {
        let _home = TestHome::new(10);
        // Older exporters still shipped their cursors; simulate one by appending rows
        // that collide with and differ from the local cursors.
        let remote_sql = format!(
            "{}INSERT INTO \"session_log_sync\" (\"file_path\", \"last_modified\", \"last_line_offset\", \"last_synced_at\") \
             VALUES ('/home/u/.claude/projects/a.jsonl', 999, 42, 2000);\n\
             INSERT INTO \"session_log_sync\" (\"file_path\", \"last_modified\", \"last_line_offset\", \"last_synced_at\") \
             VALUES ('/home/remote/.codex/sessions/r.jsonl', 555, 5, 2000);\n",
            db_with_providers(&["remote-provider"])?.export_sql_string_for_sync()?
        );

        let local = db_with_providers(&["local-provider"])?;
        insert_session_cursor(&local, "/home/u/.claude/projects/a.jsonl", 111, 7)?;
        insert_session_cursor(&local, "/home/u/.codex/sessions/b.jsonl", 222, 9)?;
        let before = session_cursors(&local)?;

        local.import_sql_string_for_sync(&remote_sql)?;

        assert_eq!(provider_ids(&local)?, vec!["remote-provider".to_string()]);
        assert_eq!(session_cursors(&local)?, before);
        Ok(())
    }

    #[test]
    fn sync_import_keeps_rows_written_during_staging() -> Result<(), AppError> {
        let remote_sql = db_with_providers(&["remote-provider"])?.export_sql_string_for_sync()?;
        let local = db_with_providers(&["local-provider"])?;
        insert_request_log(&local, "req-before-import")?;

        let (_staging_file, staging) = Database::stage_sql_import(&remote_sql)?;
        insert_request_log(&local, "req-during-staging")?;
        insert_session_cursor(&local, "/home/u/.claude/projects/late.jsonl", 333, 3)?;
        local.swap_in_staging(&staging, SYNC_PRESERVE_TABLES)?;

        assert_eq!(provider_ids(&local)?, vec!["remote-provider".to_string()]);
        assert_eq!(
            request_log_ids(&local)?,
            vec![
                "req-before-import".to_string(),
                "req-during-staging".to_string()
            ]
        );
        assert_eq!(session_cursors(&local)?.len(), 1);
        Ok(())
    }

    #[test]
    fn copy_preserved_tables_single_transaction() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute_batch(
            "CREATE TABLE alpha (id INTEGER PRIMARY KEY, name TEXT NOT NULL, legacy TEXT);
             CREATE TABLE beta (key TEXT PRIMARY KEY, value INTEGER);
             CREATE TABLE gamma (x INTEGER, y BLOB);",
        )?;
        for i in 0..100i64 {
            source.execute(
                "INSERT INTO alpha (id, name, legacy) VALUES (?1, ?2, 'old')",
                rusqlite::params![i, format!("name-{i}")],
            )?;
            source.execute(
                "INSERT INTO beta (key, value) VALUES (?1, ?2)",
                rusqlite::params![format!("k{i}"), i * 2],
            )?;
            source.execute(
                "INSERT INTO gamma (x, y) VALUES (?1, ?2)",
                rusqlite::params![i, vec![i as u8; 4]],
            )?;
        }

        // `alpha` is reordered, gains `note` and lacks `legacy` on the target side.
        let target = Connection::open_in_memory()?;
        target.execute_batch(
            "CREATE TABLE alpha (note TEXT NOT NULL DEFAULT 'n/a', name TEXT NOT NULL, id INTEGER PRIMARY KEY);
             CREATE TABLE beta (key TEXT PRIMARY KEY, value INTEGER);
             CREATE TABLE gamma (x INTEGER, y BLOB);
             INSERT INTO beta (key, value) VALUES ('stale', -1);",
        )?;
        let commits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&commits);
        target.commit_hook(Some(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            false
        }));

        Database::copy_preserved_tables(&source, &target, &["alpha", "beta", "gamma", "missing"])?;
        target.commit_hook(None::<fn() -> bool>);

        assert_eq!(commits.load(Ordering::SeqCst), 1, "exactly one commit");
        for table in ["alpha", "beta", "gamma"] {
            let count: i64 =
                target.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
            assert_eq!(count, 100, "{table} should hold the source rows");
        }
        let stale: i64 =
            target.query_row("SELECT COUNT(*) FROM beta WHERE key = 'stale'", [], |row| {
                row.get(0)
            })?;
        assert_eq!(stale, 0, "target rows are replaced");
        let (name, note): (String, String) =
            target.query_row("SELECT name, note FROM alpha WHERE id = 42", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        assert_eq!(name, "name-42");
        assert_eq!(note, "n/a");
        let blob: Vec<u8> =
            target.query_row("SELECT y FROM gamma WHERE x = 7", [], |row| row.get(0))?;
        assert_eq!(blob, vec![7u8; 4]);
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_preserves_local_only_tables() -> Result<(), AppError> {
        // The import writes a pre-import backup; keep it out of the real ~/.cc-switch.
        let _home = TestHome::new(10);
        let remote_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}')",
                [],
            )?;
        }
        let remote_sql = remote_db.export_sql_string_for_sync()?;

        let local_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('local-provider', 'claude', 'Local Provider', '{}', '{}')",
                [],
            )?;
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES ('req-1', 'local-provider', 'claude', 'claude-3', 100, 50, '0.01', 120, 200, 1000)",
                [],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model, request_count, success_count,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, avg_latency_ms
                ) VALUES ('2026-03-01', 'claude', 'local-provider', 'claude-3', 7, 7, 700, 350, 0, 0, '0.07', 120)",
                [],
            )?;
            conn.execute(
                "INSERT INTO stream_check_logs (
                    provider_id, provider_name, app_type, status, success, message,
                    response_time_ms, http_status, model_used, retry_count, tested_at
                ) VALUES ('local-provider', 'Local Provider', 'claude', 'operational', 1, 'ok', 42, 200, 'claude-3', 0, 1000)",
                [],
            )?;
        }

        local_db.import_sql_string_for_sync(&remote_sql)?;

        let remote_provider_exists: i64 = {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.query_row(
                "SELECT COUNT(*) FROM providers WHERE id = 'remote-provider' AND app_type = 'claude'",
                [],
                |row| row.get(0),
            )?
        };
        assert_eq!(
            remote_provider_exists, 1,
            "remote config should be imported"
        );

        let (request_logs, rollups, stream_logs): (i64, i64, i64) = {
            let conn = crate::database::lock_conn!(local_db.conn);
            let request_logs =
                conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                    row.get(0)
                })?;
            let rollups =
                conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
                    row.get(0)
                })?;
            let stream_logs =
                conn.query_row("SELECT COUNT(*) FROM stream_check_logs", [], |row| {
                    row.get(0)
                })?;
            (request_logs, rollups, stream_logs)
        };
        assert_eq!(request_logs, 1, "local request logs should be preserved");
        assert_eq!(rollups, 1, "local rollups should be preserved");
        assert_eq!(
            stream_logs, 1,
            "local stream check logs should be preserved"
        );

        Ok(())
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn backup_database_file_creates_owner_only_backup_dir() -> Result<(), AppError> {
        use std::os::unix::fs::PermissionsExt;

        struct RestoreTestHome(Option<std::ffi::OsString>);
        impl Drop for RestoreTestHome {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
            }
        }

        let temp = tempfile::tempdir().expect("tempdir");
        let _restore = RestoreTestHome(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
        let data_dir = crate::config::get_app_config_dir();
        assert_eq!(data_dir, temp.path().join(".cc-switch"));

        let db = Database::init()?;
        let backup_path = db
            .backup_database_file()?
            .expect("backup should be created for an on-disk database");

        let mode = |path: &std::path::Path| {
            std::fs::metadata(path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode(&data_dir.join("backups")), 0o700);
        assert_eq!(mode(&backup_path), 0o600);
        Ok(())
    }

    #[test]
    #[serial]
    fn periodic_maintenance_runs_even_when_auto_backup_disabled() -> Result<(), AppError> {
        let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        let test_home =
            std::env::temp_dir().join("cc-switch-periodic-maintenance-backup-disabled-test");
        let _ = std::fs::remove_dir_all(&test_home);
        std::fs::create_dir_all(&test_home).expect("create test home");
        std::env::set_var("CC_SWITCH_TEST_HOME", &test_home);

        let settings = AppSettings {
            backup_interval_hours: Some(0),
            ..AppSettings::default()
        };
        update_settings(settings).expect("disable auto backup");

        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp();
        let old_ts = now - 40 * 86400;
        let old_stream_ts = now - 8 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES ('old-req', 'p1', 'claude', 'claude-3', 100, 50, '0.01', 100, 200, ?1)",
                [old_ts],
            )?;
            conn.execute(
                "INSERT INTO stream_check_logs (
                    provider_id, provider_name, app_type, status, success, message,
                    response_time_ms, http_status, model_used, retry_count, tested_at
                ) VALUES ('p1', 'Provider 1', 'claude', 'operational', 1, 'ok', 42, 200, 'claude-3', 0, ?1)",
                [old_stream_ts],
            )?;
        }

        db.periodic_backup_if_needed()?;

        let (remaining_request_logs, stream_logs, rollups): (i64, i64, i64) = {
            let conn = crate::database::lock_conn!(db.conn);
            let remaining_request_logs =
                conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                    row.get(0)
                })?;
            let stream_logs =
                conn.query_row("SELECT COUNT(*) FROM stream_check_logs", [], |row| {
                    row.get(0)
                })?;
            let rollups =
                conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
                    row.get(0)
                })?;
            (remaining_request_logs, stream_logs, rollups)
        };

        assert_eq!(
            remaining_request_logs, 0,
            "old request logs should still be pruned when auto backup is disabled"
        );
        assert_eq!(
            stream_logs, 0,
            "old stream check logs should still be pruned when auto backup is disabled"
        );
        assert_eq!(rollups, 1, "old request logs should be rolled up");

        match old_test_home {
            Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }

        Ok(())
    }

    /// Startup must not roll up and prune before the initial session-log sync: only
    /// `periodic_backup_if_needed` (run after that sync) prunes, while `Database::init`
    /// still reclaims free pages.
    #[test]
    #[serial]
    fn init_does_not_prune_and_periodic_maintenance_does() -> Result<(), AppError> {
        let home = TestHome::new(10);
        // An on-disk database created by `Database::init` itself (incremental auto-vacuum).
        fs::remove_file(home.dir.path().join(".cc-switch").join("cc-switch.db"))
            .expect("remove placeholder db");
        update_settings(AppSettings {
            backup_interval_hours: Some(0),
            ..AppSettings::default()
        })
        .expect("disable auto backup");

        let old_noon = crate::services::session_usage::local_noon_days_ago(40).timestamp();
        let freelist = |db: &Database| -> Result<i64, AppError> {
            let conn = crate::database::lock_conn!(db.conn);
            Ok(conn.query_row("PRAGMA freelist_count", [], |row| row.get(0))?)
        };
        let rollup_count = |db: &Database| -> Result<i64, AppError> {
            let conn = crate::database::lock_conn!(db.conn);
            Ok(
                conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
                    row.get(0)
                })?,
            )
        };

        {
            let db = Database::init()?;
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES ('old-req', 'p1', 'claude', 'claude-3', 100, 50, '0.01', 100, 200, ?1)",
                [old_noon],
            )?;
            conn.execute_batch(
                "CREATE TABLE scratch (payload BLOB);
                 INSERT INTO scratch
                     WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 64)
                     SELECT randomblob(4096) FROM n;
                 DROP TABLE scratch;",
            )?;
            drop(conn);
            assert!(freelist(&db)? > 0, "dropping the scratch table frees pages");
        }

        let db = Database::init()?;
        assert_eq!(freelist(&db)?, 0, "init still runs incremental_vacuum");
        assert_eq!(
            (request_log_ids(&db)?, rollup_count(&db)?),
            (vec!["old-req".to_string()], 0),
            "init must leave old request logs for the first session sync"
        );

        db.periodic_backup_if_needed()?;
        assert_eq!(
            (request_log_ids(&db)?, rollup_count(&db)?),
            (Vec::<String>::new(), 1),
            "startup maintenance rolls up and prunes the old request log"
        );

        Ok(())
    }

    /// A failing auto-backup (here: a regular file squats on the backups path) must not skip
    /// log maintenance, since this is the only place that rolls up and prunes logs.
    #[test]
    #[serial]
    fn periodic_maintenance_runs_even_when_backup_fails() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let app_dir = home.dir.path().join(".cc-switch");
        fs::remove_file(app_dir.join("cc-switch.db")).expect("remove placeholder db");
        update_settings(AppSettings {
            backup_interval_hours: Some(24),
            ..AppSettings::default()
        })
        .expect("enable auto backup");
        fs::remove_dir_all(app_dir.join("backups")).expect("remove backups dir");
        fs::write(app_dir.join("backups"), b"x").expect("block backups dir with a file");

        let db = Database::init()?;
        {
            let old_noon = crate::services::session_usage::local_noon_days_ago(40).timestamp();
            let old_stream_ts = chrono::Utc::now().timestamp() - 8 * 86400;
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES ('old-req', 'p1', 'claude', 'claude-3', 100, 50, '0.01', 100, 200, ?1)",
                [old_noon],
            )?;
            conn.execute(
                "INSERT INTO stream_check_logs (
                    provider_id, provider_name, app_type, status, success, message,
                    response_time_ms, http_status, model_used, retry_count, tested_at
                ) VALUES ('p1', 'Provider 1', 'claude', 'operational', 1, 'ok', 42, 200, 'claude-3', 0, ?1)",
                [old_stream_ts],
            )?;
        }

        assert!(
            db.periodic_backup_if_needed().is_err(),
            "the backup failure is still reported to the caller"
        );

        let (rollups, stream_logs): (i64, i64) = {
            let conn = crate::database::lock_conn!(db.conn);
            (
                conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
                    row.get(0)
                })?,
                conn.query_row("SELECT COUNT(*) FROM stream_check_logs", [], |row| {
                    row.get(0)
                })?,
            )
        };
        assert_eq!(
            (request_log_ids(&db)?, rollups, stream_logs),
            (Vec::<String>::new(), 1, 0),
            "old logs are rolled up and pruned even though the backup failed"
        );

        Ok(())
    }

    #[test]
    #[serial]
    fn periodic_maintenance_respects_custom_log_retention() -> Result<(), AppError> {
        let _home = TestHome::new(10);
        let retain = |days: Option<u32>| {
            update_settings(AppSettings {
                backup_interval_hours: Some(0),
                usage_log_retain_days: days,
                ..AppSettings::default()
            })
            .expect("set usage log retention");
        };
        let state = |db: &Database| -> Result<(Vec<String>, i64), AppError> {
            let rollups = {
                let conn = crate::database::lock_conn!(db.conn);
                conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
                    row.get(0)
                })?
            };
            Ok((request_log_ids(db)?, rollups))
        };

        let db = Database::memory()?;
        {
            let now = chrono::Utc::now().timestamp();
            let conn = crate::database::lock_conn!(db.conn);
            for (request_id, age_days) in [("old-req", 40), ("recent-req", 10)] {
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, '0.01', 100, 200, ?2)",
                    rusqlite::params![request_id, now - age_days * 86400],
                )?;
            }
        }

        retain(Some(90));
        db.periodic_backup_if_needed()?;
        assert_eq!(
            state(&db)?,
            (vec!["old-req".to_string(), "recent-req".to_string()], 0),
            "a 40-day-old request log must survive a 90-day retention"
        );

        retain(Some(30));
        db.periodic_backup_if_needed()?;
        assert_eq!(
            state(&db)?,
            (vec!["recent-req".to_string()], 1),
            "a 30-day retention rolls the 40-day-old request log up"
        );

        retain(Some(7));
        db.periodic_backup_if_needed()?;
        assert_eq!(
            state(&db)?,
            (vec!["recent-req".to_string()], 1),
            "a retention below 30 days is clamped to 30"
        );

        Ok(())
    }

    #[test]
    #[serial]
    fn restore_oldest_backup_survives_rotation() -> Result<(), AppError> {
        let home = TestHome::new(2);
        let older = "db_backup_20240101_000000.db";
        let newer = "db_backup_20240102_000000.db";
        write_db_file(
            &db_with_providers(&["restored-provider"])?,
            &home.backup_path(older),
        )?;
        write_db_file(
            &db_with_providers(&["newer-provider"])?,
            &home.backup_path(newer),
        )?;
        set_mtime(&home.backup_path(older), 2 * DAY);
        set_mtime(&home.backup_path(newer), DAY);

        let live = db_with_providers(&["live-provider"])?;
        let safety_id = live.restore_from_backup(older)?;

        assert_eq!(provider_ids(&live)?, vec!["restored-provider".to_string()]);
        assert!(!safety_id.is_empty(), "a safety backup should be created");
        let safety_conn = Connection::open(home.backup_path(&format!("{safety_id}.db")))?;
        let safety_provider: String =
            safety_conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?;
        assert_eq!(safety_provider, "live-provider");
        assert_eq!(home.db_files().len(), 2, "retention still applies");
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_rejects_future_schema_backup() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let future = db_with_providers(&["future-provider"])?;
        {
            let conn = crate::database::lock_conn!(future.conn);
            Database::set_user_version(&conn, SCHEMA_VERSION + 1)?;
        }
        let name = "db_backup_20240101_000000.db";
        write_db_file(&future, &home.backup_path(name))?;
        let files_before = home.db_files();

        let live = db_with_providers(&["live-provider"])?;
        let err = live
            .restore_from_backup(name)
            .expect_err("backup from a newer schema must be rejected");

        assert_eq!(localized_key(err), "backup.restore.too_new");
        assert_eq!(provider_ids(&live)?, vec!["live-provider".to_string()]);
        assert_eq!(user_version(&live)?, SCHEMA_VERSION);
        assert_eq!(home.db_files(), files_before, "no safety backup expected");
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_rejects_foreign_sqlite_file() -> Result<(), AppError> {
        let home = TestHome::new(10);
        {
            let foreign = Connection::open(home.backup_path("foreign.db"))?;
            foreign.execute_batch("CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT);")?;
        }
        fs::write(
            home.backup_path("garbage.db"),
            b"this is definitely not an sqlite database file",
        )
        .expect("write garbage file");
        let files_before = home.db_files();

        let live = db_with_providers(&["live-provider"])?;
        let err = live
            .restore_from_backup("foreign.db")
            .expect_err("foreign sqlite file must be rejected");
        assert_eq!(localized_key(err), "backup.restore.not_cc_switch");
        let err = live
            .restore_from_backup("garbage.db")
            .expect_err("non-sqlite file must be rejected");
        assert_eq!(localized_key(err), "backup.restore.corrupt");

        assert_eq!(provider_ids(&live)?, vec!["live-provider".to_string()]);
        assert_eq!(home.db_files(), files_before);
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_missing_file_is_not_created() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let live = db_with_providers(&["live-provider"])?;

        assert!(live.restore_from_backup("db_backup_missing.db").is_err());

        assert!(!home.backup_path("db_backup_missing.db").exists());
        assert!(home.db_files().is_empty());
        assert_eq!(provider_ids(&live)?, vec!["live-provider".to_string()]);
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_accepts_backup_without_providers() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let name = "db_backup_20240101_000000.db";
        write_db_file(&db_with_providers(&[])?, &home.backup_path(name))?;

        let live = db_with_providers(&["live-provider"])?;
        live.restore_from_backup(name)?;

        assert!(provider_ids(&live)?.is_empty());
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_migrates_older_backup() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let older = db_with_providers(&["old-provider"])?;
        {
            let conn = crate::database::lock_conn!(older.conn);
            Database::set_user_version(&conn, SCHEMA_VERSION - 1)?;
        }
        let name = "db_backup_20240101_000000.db";
        write_db_file(&older, &home.backup_path(name))?;

        let live = db_with_providers(&["live-provider"])?;
        live.restore_from_backup(name)?;

        assert_eq!(user_version(&live)?, SCHEMA_VERSION);
        assert_eq!(provider_ids(&live)?, vec!["old-provider".to_string()]);
        Ok(())
    }

    #[test]
    #[serial]
    fn import_and_restore_keep_incremental_auto_vacuum() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let name = "db_backup_20240101_000000.db";
        {
            let conn = Connection::open(home.backup_path(name))?;
            Database::create_tables_on_conn(&conn)?;
            Database::apply_schema_migrations_on_conn(&conn)?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('restored-provider', 'claude', 'Restored', '{}', '{}')",
                [],
            )?;
            assert_eq!(Database::get_auto_vacuum_mode(&conn)?, 0);
        }

        // A real file-backed database, like the app uses.
        fs::remove_file(home.dir.path().join(".cc-switch").join("cc-switch.db"))
            .expect("remove placeholder db");
        let live = Database::init()?;
        assert_eq!(auto_vacuum(&live)?, 2);

        live.restore_from_backup(name)?;
        assert_eq!(provider_ids(&live)?, vec!["restored-provider".to_string()]);
        assert_eq!(
            auto_vacuum(&live)?,
            2,
            "restore must keep incremental auto_vacuum"
        );
        assert_eq!(
            user_version(&live)?,
            SCHEMA_VERSION,
            "the staging VACUUM must keep user_version"
        );

        let dump = db_with_providers(&["imported-provider"])?.export_sql_string()?;
        live.import_sql_string(&dump)?;
        assert_eq!(provider_ids(&live)?, vec!["imported-provider".to_string()]);
        assert_eq!(
            auto_vacuum(&live)?,
            2,
            "import must keep incremental auto_vacuum"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn failed_import_creates_no_backup() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let live = db_with_providers(&["live-provider"])?;

        let empty_dump = db_with_providers(&[])?.export_sql_string()?;
        assert!(live.import_sql_string(&empty_dump).is_err());

        let broken_dump = format!("{CC_SWITCH_SQL_EXPORT_HEADER}\nTHIS IS NOT VALID SQL;\n");
        assert!(live.import_sql_string(&broken_dump).is_err());

        assert!(
            home.db_files().is_empty(),
            "failed imports must not back up"
        );
        assert_eq!(provider_ids(&live)?, vec!["live-provider".to_string()]);
        Ok(())
    }

    /// A genuine full export with `extra` appended after its last statement, i.e. outside
    /// the dump's own transaction (where ATTACH and VACUUM are allowed by SQLite).
    fn export_with(extra: &str) -> Result<String, AppError> {
        let dump = db_with_providers(&["remote-provider"])?.export_sql_string()?;
        assert!(dump.starts_with(CC_SWITCH_SQL_EXPORT_HEADER));
        Ok(format!("{dump}{extra}\n"))
    }

    fn assert_import_forbidden(
        home: &TestHome,
        live: &Database,
        dump: &str,
    ) -> Result<(), AppError> {
        let err = live
            .import_sql_string(dump)
            .expect_err("dump with a forbidden statement must be rejected");
        assert_eq!(localized_key(err), "backup.sql.forbidden_statement");
        assert_eq!(provider_ids(live)?, vec!["live-provider".to_string()]);
        assert!(
            home.db_files().is_empty(),
            "rejected imports must not back up"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_attach() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let live = db_with_providers(&["live-provider"])?;
        let evil = home.dir.path().join("evil.db");

        let dump = export_with(&format!(
            "ATTACH DATABASE '{}' AS e;\nCREATE TABLE e.t(x);",
            evil.display()
        ))?;
        assert_import_forbidden(&home, &live, &dump)?;
        assert!(!evil.exists(), "ATTACH must not create files");
        Ok(())
    }

    /// SQLite only hands a string-literal ATTACH/DETACH argument to the authorizer; a
    /// computed one arrives as NULL, which rusqlite reports as `AuthAction::Unknown`.
    #[test]
    #[serial]
    fn import_rejects_attach_with_computed_filename() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let live = db_with_providers(&["live-provider"])?;
        let evil = home.dir.path().join("evil.db");
        let dir = home.dir.path().display().to_string();

        for statement in [
            format!("ATTACH DATABASE '{dir}/' || 'evil.db' AS e;"),
            format!("ATTACH DATABASE trim(' {dir}/evil.db ') AS e;"),
        ] {
            assert_import_forbidden(&home, &live, &export_with(&statement)?)?;
            assert!(!evil.exists(), "ATTACH must not create files: {statement}");
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_vacuum_into() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let live = db_with_providers(&["live-provider"])?;
        let copy = home.dir.path().join("copy.db");

        let dump = export_with(&format!("VACUUM INTO '{}';", copy.display()))?;
        assert_import_forbidden(&home, &live, &dump)?;
        assert!(!copy.exists(), "VACUUM INTO must not create files");
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_trigger_and_view() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let live = db_with_providers(&["live-provider"])?;

        for statement in [
            "CREATE TRIGGER wipe_providers AFTER INSERT ON mcp_servers BEGIN DELETE FROM providers; END;",
            "CREATE TEMP TRIGGER wipe_temp AFTER INSERT ON providers BEGIN SELECT 1; END;",
            "CREATE VIEW provider_names AS SELECT name FROM providers;",
            "CREATE TEMP TABLE scratch (x);",
        ] {
            assert_import_forbidden(&home, &live, &export_with(statement)?)?;
        }

        // Also rejected when hidden inside the dump's own transaction.
        let dump = db_with_providers(&["remote-provider"])?.export_sql_string()?;
        let commit = dump.rfind("COMMIT;").expect("dump ends with COMMIT");
        let injected = format!(
            "{}CREATE TRIGGER keep_me AFTER DELETE ON providers BEGIN SELECT 1; END;\n{}",
            &dump[..commit],
            &dump[commit..]
        );
        assert_import_forbidden(&home, &live, &injected)?;
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_unlisted_pragma() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let live = db_with_providers(&["live-provider"])?;

        for statement in ["PRAGMA writable_schema=1;", "PRAGMA trusted_schema=ON;"] {
            assert_import_forbidden(&home, &live, &export_with(statement)?)?;
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn import_roundtrip_still_works() -> Result<(), AppError> {
        let _home = TestHome::new(10);
        let source = db_with_providers(&["exported-provider"])?;
        insert_request_log(&source, "req-exported")?;
        insert_session_cursor(&source, "/home/u/.claude/projects/a.jsonl", 111, 7)?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute(
                "INSERT INTO provider_endpoints (provider_id, app_type, url, added_at)
                 VALUES ('exported-provider', 'claude', 'https://example.com', 1)",
                [],
            )?;
        }

        let live = db_with_providers(&["live-provider"])?;
        live.import_sql_string(&source.export_sql_string()?)?;
        assert_eq!(provider_ids(&live)?, vec!["exported-provider".to_string()]);
        assert_eq!(request_log_ids(&live)?, vec!["req-exported".to_string()]);
        assert_eq!(session_cursors(&live)?.len(), 1);

        let synced = db_with_providers(&["synced-provider"])?;
        live.import_sql_string_for_sync(&synced.export_sql_string_for_sync()?)?;
        assert_eq!(provider_ids(&live)?, vec!["synced-provider".to_string()]);
        assert_eq!(request_log_ids(&live)?, vec!["req-exported".to_string()]);

        // Pragma names are matched case-insensitively.
        let shouted = source
            .export_sql_string()?
            .replace("PRAGMA foreign_keys=", "PRAGMA FOREIGN_KEYS=")
            .replace("PRAGMA user_version=", "PRAGMA User_Version=");
        live.import_sql_string(&shouted)?;
        assert_eq!(provider_ids(&live)?, vec!["exported-provider".to_string()]);
        Ok(())
    }

    #[test]
    fn authorization_policy_unit() {
        fn ctx<'a>(action: AuthAction<'a>, database_name: Option<&'a str>) -> AuthContext<'a> {
            AuthContext {
                action,
                database_name,
                accessor: None,
            }
        }

        let allowed = [
            ctx(
                AuthAction::CreateTable {
                    table_name: "providers",
                },
                Some("main"),
            ),
            ctx(
                AuthAction::CreateIndex {
                    index_name: "idx_providers_app",
                    table_name: "providers",
                },
                Some("main"),
            ),
            ctx(
                AuthAction::Insert {
                    table_name: "providers",
                },
                Some("main"),
            ),
            ctx(
                AuthAction::Insert {
                    table_name: "sqlite_master",
                },
                Some("main"),
            ),
            ctx(
                AuthAction::Read {
                    table_name: "providers",
                    column_name: "id",
                },
                Some("main"),
            ),
            ctx(
                AuthAction::Pragma {
                    pragma_name: "foreign_keys",
                    pragma_value: Some("OFF"),
                },
                None,
            ),
            ctx(
                AuthAction::Pragma {
                    pragma_name: "USER_VERSION",
                    pragma_value: Some("9"),
                },
                None,
            ),
            ctx(
                AuthAction::Transaction {
                    operation: TransactionOperation::Begin,
                },
                None,
            ),
            ctx(
                AuthAction::Function {
                    function_name: "strftime",
                },
                None,
            ),
            ctx(AuthAction::Select, None),
        ];
        for context in allowed {
            assert_eq!(
                sql_import_authorization(context),
                Authorization::Allow,
                "{context:?} should be allowed"
            );
        }

        let denied = [
            ctx(
                AuthAction::Attach {
                    filename: "/tmp/evil.db",
                },
                None,
            ),
            ctx(AuthAction::Detach { database_name: "e" }, None),
            ctx(
                AuthAction::Unknown {
                    code: rusqlite::ffi::SQLITE_ATTACH,
                    arg1: None,
                    arg2: None,
                },
                None,
            ),
            ctx(
                AuthAction::CreateTrigger {
                    trigger_name: "t",
                    table_name: "providers",
                },
                Some("main"),
            ),
            ctx(
                AuthAction::CreateTempTrigger {
                    trigger_name: "t",
                    table_name: "providers",
                },
                Some("temp"),
            ),
            ctx(AuthAction::CreateView { view_name: "v" }, Some("main")),
            ctx(AuthAction::CreateTempView { view_name: "v" }, Some("temp")),
            ctx(
                AuthAction::CreateTempTable { table_name: "t" },
                Some("temp"),
            ),
            ctx(
                AuthAction::CreateTempIndex {
                    index_name: "i",
                    table_name: "t",
                },
                Some("temp"),
            ),
            ctx(
                AuthAction::CreateVtable {
                    table_name: "t",
                    module_name: "fts5",
                },
                Some("main"),
            ),
            ctx(
                AuthAction::AlterTable {
                    database_name: "main",
                    table_name: "providers",
                },
                None,
            ),
            ctx(
                AuthAction::Pragma {
                    pragma_name: "writable_schema",
                    pragma_value: Some("1"),
                },
                None,
            ),
            ctx(
                AuthAction::Pragma {
                    pragma_name: "foreign_keys",
                    pragma_value: Some("ON"),
                },
                Some("temp"),
            ),
            ctx(AuthAction::Insert { table_name: "t" }, Some("e")),
            ctx(
                AuthAction::Read {
                    table_name: "moz_places",
                    column_name: "url",
                },
                Some("e"),
            ),
        ];
        for context in denied {
            assert_eq!(
                sql_import_authorization(context),
                Authorization::Deny,
                "{context:?} should be denied"
            );
        }
    }

    fn touch_backup(home: &TestHome, name: &str, age: Duration) {
        let path = home.backup_path(name);
        fs::write(&path, name.as_bytes()).expect("write backup file");
        set_mtime(&path, age);
    }

    fn is_invalid_input<T: std::fmt::Debug>(result: Result<T, AppError>) -> bool {
        matches!(result, Err(AppError::InvalidInput(_)))
    }

    #[test]
    #[serial]
    fn cleanup_keeps_renamed_backups() -> Result<(), AppError> {
        let home = TestHome::new(2);
        touch_backup(&home, "keep-me.db", 10 * DAY);
        touch_backup(&home, "db_backup_20240101_000000.db", 3 * DAY);
        touch_backup(&home, "db_backup_20240102_000000.db", 2 * DAY);
        touch_backup(&home, "db_backup_20240102_000000_1.db", DAY);

        Database::cleanup_db_backups(&home.backup_dir())?;

        let expected: BTreeSet<String> = [
            "keep-me.db",
            "db_backup_20240102_000000.db",
            "db_backup_20240102_000000_1.db",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(home.db_files(), expected);
        Ok(())
    }

    #[test]
    #[serial]
    fn rename_backup_validates_names() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let original = "db_backup_20240101_000000.db";
        touch_backup(&home, original, DAY);
        touch_backup(&home, "taken.db", DAY);

        let too_long = "x".repeat(101);
        for bad_name in [
            "../x",
            "a/b",
            "a\\b",
            "",
            "   ",
            too_long.as_str(),
            "taken",
            "taken.db",
            "before-upgrade.",
            ".",
            "..",
            "...",
            "foo..db",
            "x.db.",
            ".db",
            " .db ",
        ] {
            assert!(
                is_invalid_input(Database::rename_backup(original, bad_name)),
                "rename to {bad_name:?} must be rejected"
            );
        }
        assert_eq!(
            home.db_files(),
            BTreeSet::from([original.to_string(), "taken.db".to_string()]),
            "rejected renames must leave the backups untouched"
        );
        for bad_source in ["../cc-switch.db", "sub/x.db", "sub\\x.db", "notes.txt"] {
            assert!(
                is_invalid_input(Database::rename_backup(bad_source, "renamed")),
                "renaming {bad_source:?} must be rejected"
            );
        }
        assert!(home.backup_path(original).exists());

        let renamed = Database::rename_backup(original, " before-upgrade ")?;
        assert_eq!(renamed, "before-upgrade.db");
        assert!(home.backup_path("before-upgrade.db").exists());
        assert!(!home.backup_path(original).exists());

        let max_len = "y".repeat(100);
        assert_eq!(
            Database::rename_backup("taken.db", &max_len)?,
            format!("{max_len}.db")
        );
        Ok(())
    }

    /// Every name `rename_backup` accepts must stay usable by the other backup commands.
    #[test]
    #[serial]
    fn renamed_backups_remain_deletable() -> Result<(), AppError> {
        let home = TestHome::new(10);
        for (index, new_name) in [" before-upgrade ", "a.b", "v1.2.3", "x.db"]
            .into_iter()
            .enumerate()
        {
            let original = format!("db_backup_20240101_00000{index}.db");
            touch_backup(&home, &original, DAY);

            let renamed = Database::rename_backup(&original, new_name)?;
            assert!(home.backup_path(&renamed).exists(), "{renamed} must exist");
            Database::delete_backup(&renamed)?;
            assert!(
                !home.backup_path(&renamed).exists(),
                "{renamed} must be gone"
            );
        }
        Ok(())
    }

    /// Files named "<name>..db" by older versions can still be renamed and deleted.
    #[test]
    #[serial]
    fn backups_with_double_dot_names_can_be_cleaned_up() -> Result<(), AppError> {
        let home = TestHome::new(10);
        touch_backup(&home, "stuck..db", DAY);
        touch_backup(&home, "also..stuck..db", DAY);

        assert_eq!(
            Database::rename_backup("stuck..db", "unstuck")?,
            "unstuck.db"
        );
        Database::delete_backup("unstuck.db")?;
        Database::delete_backup("also..stuck..db")?;
        assert!(home.db_files().is_empty());

        for bad_name in ["..", ".", "../x.db", "sub/x.db", "sub\\x.db", "x\0.db"] {
            assert!(
                is_invalid_input(Database::delete_backup(bad_name)),
                "deleting {bad_name:?} must be rejected"
            );
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn delete_backup_validates_names() -> Result<(), AppError> {
        let home = TestHome::new(10);
        let name = "db_backup_20240101_000000.db";
        touch_backup(&home, name, DAY);
        fs::write(home.backup_path("notes.txt"), b"notes").expect("write notes");

        for bad_name in [
            "../cc-switch.db",
            "a/b.db",
            "a\\b.db",
            "notes.txt",
            "",
            "db_backup_missing.db",
        ] {
            assert!(
                is_invalid_input(Database::delete_backup(bad_name)),
                "deleting {bad_name:?} must be rejected"
            );
        }
        assert!(home
            .dir
            .path()
            .join(".cc-switch")
            .join("cc-switch.db")
            .exists());
        assert!(home.backup_path("notes.txt").exists());

        Database::delete_backup(name)?;
        assert!(!home.backup_path(name).exists());
        Ok(())
    }

    #[test]
    #[serial]
    fn list_backups_sorted_newest_first() -> Result<(), AppError> {
        let home = TestHome::new(10);
        touch_backup(&home, "db_backup_20240101_000000.db", 3 * DAY);
        touch_backup(&home, "renamed.db", DAY);
        touch_backup(&home, "db_backup_20240102_000000.db", 2 * DAY);
        fs::write(home.backup_path("notes.txt"), b"notes").expect("write notes");

        let names: Vec<String> = Database::list_backups()?
            .into_iter()
            .map(|entry| entry.filename)
            .collect();
        assert_eq!(
            names,
            vec![
                "renamed.db".to_string(),
                "db_backup_20240102_000000.db".to_string(),
                "db_backup_20240101_000000.db".to_string(),
            ]
        );
        Ok(())
    }
}
