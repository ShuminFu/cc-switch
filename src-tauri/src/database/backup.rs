//! 数据库备份和恢复
//!
//! 提供 SQL 导出/导入和二进制快照备份功能。

use super::{lock_conn, Database, SCHEMA_VERSION, USAGE_DETAIL_RETAIN_DAYS};
use crate::config::get_app_config_dir;
use crate::error::AppError;
use chrono::{Local, Utc};
use rusqlite::backup::Backup;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

const CC_SWITCH_SQL_EXPORT_HEADER: &str = "-- CC Switch SQLite 导出";

/// Tables whose data rows are skipped when exporting for WebDAV sync.
///
/// `session_log_sync` holds per-device file offsets for the session-log parsers.
/// Shipping it to another device (or replacing the local copy with a remote one)
/// makes the next session sync re-parse every local file from the start and
/// re-insert history that rollup already pruned, permanently inflating usage.
const SYNC_SKIP_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "provider_health",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync",
];

/// Tables whose local schema and data are preserved (recreated from the local
/// snapshot) during WebDAV import.
/// Excludes ephemeral tables like provider_health that can safely rebuild at runtime.
/// `session_log_sync` is listed so rows from an older remote snapshot are discarded
/// and the local per-device sync state is kept.
const SYNC_PRESERVE_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync",
];

/// The only pragmas an imported SQL dump may run. `dump_sql` emits exactly these.
const IMPORT_ALLOWED_PRAGMAS: &[&str] = &["foreign_keys", "user_version"];

/// SQLite authorizer installed while executing imported SQL text.
///
/// Imported SQL comes from user-picked files or remote sync storage and only
/// passes a header check, so it is sandboxed:
/// - `ATTACH`/`DETACH` are denied. This also blocks `VACUUM INTO`, whose internal
///   `ATTACH` goes through the authorizer. Both could create or write SQLite files
///   anywhere the user can write.
/// - Every pragma except [`IMPORT_ALLOWED_PRAGMAS`] is denied (e.g. `writable_schema`).
/// - Triggers, views and virtual tables are denied: `Backup` would copy them into
///   the live DB. Temp triggers/views are denied too, because they live on the
///   import connection and would fire during the migrations and local-table
///   restore that run on it after the authorizer is removed.
/// - Anything in the temp schema is denied (`CREATE TEMP TABLE`, `CREATE TABLE
///   temp.x`, temp indexes): a temp table shadows the main table of the same name
///   for every unqualified statement on the import connection, so the validation
///   and local-table restore would read and write the shadow while `Backup`
///   copies only the main schema. `dump_sql` never touches the temp schema.
/// - Everything else (tables, indexes, inserts, function calls) is allowed.
fn import_sql_authorizer(ctx: AuthContext<'_>) -> Authorization {
    // `CREATE TABLE temp.x` is reported as `CreateTable` on database "temp"; only
    // the TEMP keyword yields `CreateTempTable`. SQLite passes the canonical name.
    if ctx
        .database_name
        .is_some_and(|db| db.eq_ignore_ascii_case("temp"))
    {
        return Authorization::Deny;
    }
    match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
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
        AuthAction::CreateTrigger { .. }
        | AuthAction::CreateTempTrigger { .. }
        | AuthAction::CreateView { .. }
        | AuthAction::CreateTempView { .. }
        | AuthAction::CreateTempTable { .. }
        | AuthAction::CreateTempIndex { .. }
        | AuthAction::CreateVtable { .. } => Authorization::Deny,
        _ => Authorization::Allow,
    }
}

fn forbidden_import_statement_error() -> AppError {
    AppError::localized(
        "backup.sql.forbidden_statement",
        "SQL 备份包含不允许的语句（如 ATTACH、VACUUM INTO、触发器、视图、临时表或非白名单 PRAGMA），已拒绝导入。",
        "The SQL backup contains a forbidden statement (such as ATTACH, VACUUM INTO, a trigger, a view, a temporary table or a non-allowlisted PRAGMA) and was rejected.",
    )
}

/// Create the DB backups dir `dir` and restrict it to the owner (`0700`):
/// backups hold every provider API key.
///
/// - `strict` (the default config dir): a failed chmod is fatal.
/// - not `strict` (a user-chosen config-dir override, which may sit on a file
///   system without unix permissions such as SMB/vfat/FUSE mounts): the dir is
///   restricted best effort and a failure is logged, mirroring how
///   `Database::init` treats the data dir. Otherwise every SQL import and sync
///   download (both back up first) would fail there.
///
/// The backup files themselves are created `0600` at open time and need no chmod.
fn ensure_backup_dir(dir: &Path, strict: bool) -> Result<(), AppError> {
    if strict {
        return crate::config::create_private_dir_all(dir);
    }
    fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
    if let Err(e) = crate::config::set_unix_mode(dir, 0o700) {
        log::warn!(
            "无法将备份目录 {} 的权限设置为 700（自定义配置目录所在的文件系统可能不支持 unix 权限）: {e}",
            dir.display()
        );
    }
    Ok(())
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
        Self::dump_sql(&snapshot, &[], true)
    }

    /// Export SQL for sync (WebDAV/S3), skipping local-only tables' data.
    ///
    /// The generation timestamp is omitted so that exporting an unchanged
    /// database yields identical bytes (same device, same DB), which keeps the
    /// sync `snapshot_id` stable and lets auto-sync skip no-op uploads.
    pub fn export_sql_string_for_sync(&self) -> Result<String, AppError> {
        let snapshot = self.snapshot_to_memory()?;
        Self::dump_sql(&snapshot, SYNC_SKIP_TABLES, false)
    }

    /// 导出为 SQLite 兼容的 SQL 文本
    pub fn export_sql(&self, target_path: &Path) -> Result<(), AppError> {
        let dump = self.export_sql_string()?;

        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }

        // The dump contains every provider API key: owner-only. The mode is set
        // on the temp file (created 0600) before the rename, so there is no 0644
        // window. The target is user-chosen and may sit on a file system without
        // unix permissions (GVFS SMB/MTP mounts, vfat), where chmod always fails:
        // there the export still succeeds and the failed chmod is logged.
        crate::config::atomic_write_with_options(
            target_path,
            dump.as_bytes(),
            crate::config::PREFER_OWNER_ONLY_FILE,
        )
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

    /// Import SQL generated for sync, then restore local-only tables from the
    /// current device snapshot before replacing the main database.
    pub(crate) fn import_sql_string_for_sync(&self, sql_raw: &str) -> Result<String, AppError> {
        self.import_sql_string_inner(sql_raw, SYNC_PRESERVE_TABLES)
    }

    fn import_sql_string_inner(
        &self,
        sql_raw: &str,
        preserve_tables: &[&str],
    ) -> Result<String, AppError> {
        let sql_content = sql_raw.trim_start_matches('\u{feff}');
        Self::validate_cc_switch_sql_export(sql_content)?;

        // 导入前备份现有数据库
        let backup_path = self.backup_database_file()?;

        let local_snapshot = if preserve_tables.is_empty() {
            None
        } else {
            Some(self.snapshot_to_memory()?)
        };

        // 在临时数据库执行导入，确保失败不会污染主库
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建临时数据库文件失败".to_string(),
            source: e,
        })?;
        let temp_path = temp_file.path().to_path_buf();
        let temp_conn =
            Connection::open(&temp_path).map_err(|e| AppError::Database(e.to_string()))?;
        // The scratch DB is thrown away; durability comes from the final `Backup`
        // into the main DB. Without these, every autocommitted statement creates,
        // fsyncs and deletes a rollback journal.
        temp_conn
            .pragma_update(None, "journal_mode", "MEMORY")
            .map_err(|e| AppError::Database(format!("设置临时数据库 journal_mode 失败: {e}")))?;
        temp_conn
            .pragma_update(None, "synchronous", "OFF")
            .map_err(|e| AppError::Database(format!("设置临时数据库 synchronous 失败: {e}")))?;

        // Sandbox the untrusted SQL text. Any connection pragmas this import needs
        // must be applied above this line, or the authorizer will deny them.
        temp_conn.authorizer(Some(import_sql_authorizer));
        let exec_result = temp_conn.execute_batch(sql_content);
        // Our own schema work below needs pragmas (user_version, table_info).
        temp_conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
        exec_result.map_err(|e| {
            if e.sqlite_error_code() == Some(ErrorCode::AuthorizationForStatementDenied) {
                log::warn!("SQL 导入包含被拒绝的语句: {e}");
                forbidden_import_statement_error()
            } else {
                AppError::Database(format!("执行 SQL 导入失败: {e}"))
            }
        })?;
        Self::ensure_no_forbidden_schema_objects(&temp_conn)?;

        // 补齐缺失表/索引，恢复本地保留表，再对最终将写回主库的状态做基础校验
        Self::create_tables_on_conn(&temp_conn)?;
        Self::apply_schema_migrations_on_conn(&temp_conn)?;
        if let Some(local_snapshot) = local_snapshot.as_ref() {
            Self::restore_tables(local_snapshot, &temp_conn, preserve_tables)?;
        }
        Self::validate_basic_state(&temp_conn)?;

        // 使用 Backup 将临时库原子写回主库
        {
            let mut main_conn = lock_conn!(self.conn);
            let backup = Backup::new(&temp_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }

        let backup_id = backup_path
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        Ok(backup_id)
    }

    /// 创建内存快照以避免长时间持有数据库锁
    pub(crate) fn snapshot_to_memory(&self) -> Result<Connection, AppError> {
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

    /// Second guard behind the import authorizer: the imported database must not
    /// contain any trigger or view, and the import connection must not hold any
    /// temp object at all (a temp table would shadow the main table of the same
    /// name for the statements that run on this connection afterwards).
    fn ensure_no_forbidden_schema_objects(conn: &Connection) -> Result<(), AppError> {
        let count: i64 = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM main.sqlite_master WHERE type IN ('trigger','view'))
                      + (SELECT COUNT(*) FROM temp.sqlite_master)",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(format!("检查导入的触发器/视图/临时对象失败: {e}")))?;
        if count > 0 {
            log::warn!("SQL 导入结果包含 {count} 个触发器、视图或临时对象，已拒绝");
            return Err(forbidden_import_statement_error());
        }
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

    /// Replace each of `tables` in `target_conn`'s main schema with the local copy
    /// from `source_conn`: the table is dropped and recreated (with its indexes)
    /// from the local `sqlite_master` SQL, then refilled with the local rows.
    ///
    /// The imported SQL defines the target's schema, so keeping the imported
    /// table and only swapping rows would let a crafted snapshot decide what
    /// happens to the local rows (e.g. a `NOT NULL ON CONFLICT IGNORE` column
    /// silently drops every restored row).
    ///
    /// All tables are restored in one transaction with one prepared insert per
    /// table. On error the transaction is rolled back (dropped) and the error
    /// aborts the import before the main DB is touched.
    fn restore_tables(
        source_conn: &Connection,
        target_conn: &Connection,
        tables: &[&str],
    ) -> Result<(), AppError> {
        let tx = target_conn
            .unchecked_transaction()
            .map_err(|e| AppError::Database(format!("开启恢复本地表事务失败: {e}")))?;
        for table in tables {
            if !Self::table_exists(source_conn, table)? {
                continue;
            }

            let columns = Self::get_table_columns(source_conn, table)?;
            if columns.is_empty() {
                continue;
            }
            let schema_sql = Self::table_schema_sql(source_conn, table)?;

            tx.execute(&format!("DROP TABLE IF EXISTS main.\"{table}\""), [])
                .map_err(|e| AppError::Database(format!("删除导入的表 {table} 失败: {e}")))?;
            for sql in &schema_sql {
                tx.execute(sql, [])
                    .map_err(|e| AppError::Database(format!("重建表 {table} 失败: {e}")))?;
            }

            let placeholders = (1..=columns.len())
                .map(|idx| format!("?{idx}"))
                .collect::<Vec<_>>()
                .join(", ");
            let cols = columns
                .iter()
                .map(|column| format!("\"{column}\""))
                .collect::<Vec<_>>()
                .join(", ");
            let insert_sql =
                format!("INSERT INTO main.\"{table}\" ({cols}) VALUES ({placeholders})");
            let mut insert = tx
                .prepare(&insert_sql)
                .map_err(|e| AppError::Database(format!("准备恢复表 {table} 的语句失败: {e}")))?;

            let mut stmt = source_conn
                .prepare(&format!("SELECT * FROM \"{table}\""))
                .map_err(|e| AppError::Database(format!("读取表 {table} 失败: {e}")))?;
            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Database(format!("查询表 {table} 数据失败: {e}")))?;

            while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
                let mut values = Vec::with_capacity(columns.len());
                for idx in 0..columns.len() {
                    values.push(
                        row.get::<_, rusqlite::types::Value>(idx)
                            .map_err(|e| AppError::Database(e.to_string()))?,
                    );
                }

                insert
                    .execute(rusqlite::params_from_iter(values.iter()))
                    .map_err(|e| AppError::Database(format!("恢复表 {table} 数据失败: {e}")))?;
            }
        }

        tx.commit()
            .map_err(|e| AppError::Database(format!("提交恢复本地表事务失败: {e}")))
    }

    /// `CREATE TABLE` (first) and `CREATE INDEX` statements of `table` in `conn`'s
    /// main schema. Automatic indexes have no SQL and come back with the table.
    fn table_schema_sql(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
        let mut stmt = conn
            .prepare(
                "SELECT sql FROM main.sqlite_master
                 WHERE tbl_name = ?1 COLLATE NOCASE
                   AND type IN ('table', 'index')
                   AND sql IS NOT NULL
                 ORDER BY type = 'table' DESC, name",
            )
            .map_err(|e| AppError::Database(format!("读取表 {table} 结构失败: {e}")))?;
        let rows = stmt
            .query_map([table], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(format!("读取表 {table} 结构失败: {e}")))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(format!("读取表 {table} 结构失败: {e}")))
    }

    /// Periodic backup: create a new backup if the latest one is older than the configured interval
    pub(crate) fn periodic_backup_if_needed(&self) -> Result<(), AppError> {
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

        // Periodic maintenance is always enabled, regardless of auto-backup settings.
        let mut reclaimed_rows = 0u64;
        match self.cleanup_old_stream_check_logs(7) {
            Ok(deleted) => {
                reclaimed_rows += deleted;
            }
            Err(e) => {
                log::warn!("Periodic stream_check_logs cleanup failed: {e}");
            }
        }
        match self.rollup_and_prune(USAGE_DETAIL_RETAIN_DAYS) {
            Ok(deleted) => {
                reclaimed_rows += deleted;
            }
            Err(e) => {
                log::warn!("Periodic rollup_and_prune failed: {e}");
            }
        }
        if reclaimed_rows > 0 {
            let conn = lock_conn!(self.conn);
            if let Err(e) = conn.execute_batch("PRAGMA incremental_vacuum;") {
                log::warn!("Periodic incremental vacuum failed: {e}");
            }
        }

        Ok(())
    }

    /// 生成一致性快照备份，返回备份文件路径（不存在主库时返回 None）
    pub(crate) fn backup_database_file(&self) -> Result<Option<PathBuf>, AppError> {
        self.backup_database_file_protecting(&[])
    }

    /// Same as [`Self::backup_database_file`], but the backup rotation that runs
    /// afterwards never deletes any of the `protect` paths (they still count
    /// toward the retain limit).
    pub(crate) fn backup_database_file_protecting(
        &self,
        protect: &[&Path],
    ) -> Result<Option<PathBuf>, AppError> {
        let db_path = get_app_config_dir().join("cc-switch.db");
        if !db_path.exists() {
            return Ok(None);
        }

        let backup_dir = db_path
            .parent()
            .ok_or_else(|| AppError::Config("无效的数据库路径".to_string()))?
            .join("backups");

        // Backups hold every provider API key: owner-only dir and files.
        let strict = crate::app_store::get_app_config_dir_override().is_none();
        ensure_backup_dir(&backup_dir, strict)?;

        let base_id = format!("db_backup_{}", Local::now().format("%Y%m%d_%H%M%S"));
        let backup_path = Self::create_owner_only_backup_file(&backup_dir, &base_id)?;

        if let Err(e) = self.snapshot_into_file(&backup_path) {
            let _ = fs::remove_file(&backup_path);
            return Err(e);
        }

        // The backup just written is never rotated away, even if its mtime ties
        // with an older file on a filesystem with coarse timestamps.
        let mut protected: Vec<&Path> = protect.to_vec();
        protected.push(backup_path.as_path());
        Self::cleanup_db_backups(&backup_dir, &protected)?;
        Ok(Some(backup_path))
    }

    /// Copy the live database into `path` with the SQLite online backup API.
    /// SQLite accepts a pre-created 0-byte file as an empty database and keeps
    /// its mode.
    fn snapshot_into_file(&self, path: &Path) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let mut dest_conn =
            Connection::open(path).map_err(|e| AppError::Database(e.to_string()))?;
        let backup =
            Backup::new(&conn, &mut dest_conn).map_err(|e| AppError::Database(e.to_string()))?;
        backup
            .step(-1)
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// Create `<base_id>.db` (or `<base_id>_N.db` on collision) as an empty
    /// owner-only (`0600`) file, so the snapshot is never world-readable.
    fn create_owner_only_backup_file(dir: &Path, base_id: &str) -> Result<PathBuf, AppError> {
        let mut counter = 0usize;
        loop {
            let backup_id = if counter == 0 {
                base_id.to_string()
            } else {
                format!("{base_id}_{counter}")
            };
            let path = dir.join(format!("{backup_id}.db"));
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(_) => return Ok(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && counter < 10_000 => {
                    counter += 1;
                }
                Err(e) => return Err(AppError::io(&path, e)),
            }
        }
    }

    /// 清理旧的数据库备份，保留最新的 N 个
    ///
    /// `protect` 中的路径仍计入总数，但永远不会被删除；因此目录可能短暂保留
    /// retain+1 个文件，下一次轮转会再次修剪。
    fn cleanup_db_backups(dir: &Path, protect: &[&Path]) -> Result<(), AppError> {
        let retain = crate::settings::effective_backup_retain_count();
        let entries = match fs::read_dir(dir) {
            Ok(iter) => iter
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    entry
                        .path()
                        .extension()
                        .map(|ext| ext == "db")
                        .unwrap_or(false)
                })
                .collect::<Vec<_>>(),
            Err(_) => return Ok(()),
        };

        if entries.len() <= retain {
            return Ok(());
        }

        let remove_count = entries.len().saturating_sub(retain);
        let mut sorted = entries;
        sorted.sort_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok());

        for entry in sorted.into_iter().take(remove_count) {
            let path = entry.path();
            if Self::is_protected_backup_path(&path, protect) {
                log::info!(
                    "保留受保护的数据库备份，不参与本次轮转删除: {}",
                    path.display()
                );
                continue;
            }
            if let Err(err) = fs::remove_file(entry.path()) {
                log::warn!("删除旧数据库备份失败 {}: {}", entry.path().display(), err);
            }
        }
        Ok(())
    }

    fn is_protected_backup_path(path: &Path, protect: &[&Path]) -> bool {
        protect.iter().any(|protected| {
            if *protected == path {
                return true;
            }
            match (fs::canonicalize(protected), fs::canonicalize(path)) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            }
        })
    }

    /// 基础状态校验
    fn validate_basic_state(conn: &Connection) -> Result<(), AppError> {
        let provider_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM main.providers", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mcp_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM main.mcp_servers", [], |row| {
                row.get(0)
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        if provider_count == 0 && mcp_count == 0 {
            return Err(AppError::Config(
                "导入的 SQL 未包含有效的供应商或 MCP 数据".to_string(),
            ));
        }
        Ok(())
    }

    /// 导出数据库为 SQL 文本
    ///
    /// Note: this would also export triggers and views if the schema ever gained
    /// any, but imports deny them (see [`import_sql_authorizer`]). If the schema
    /// adds triggers/views, the export/import round-trip tests will fail and the
    /// import deny list must be revisited. Likewise, any new pragma emitted here
    /// must be added to [`IMPORT_ALLOWED_PRAGMAS`].
    ///
    /// `include_timestamp` controls the `-- 生成时间` header line; sync exports
    /// omit it so the output is deterministic for an unchanged database.
    fn dump_sql(
        conn: &Connection,
        skip_tables: &[&str],
        include_timestamp: bool,
    ) -> Result<String, AppError> {
        let mut output = String::new();
        let user_version: i64 = conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .unwrap_or(0);

        output.push_str(CC_SWITCH_SQL_EXPORT_HEADER);
        output.push('\n');
        if include_timestamp {
            let timestamp = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
            output.push_str(&format!("-- 生成时间: {timestamp}\n"));
        }
        output.push_str(&format!("-- user_version: {user_version}\n"));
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
        validate_backup_file_name(filename, NameRules::EXISTING)?;

        let backup_dir = get_app_config_dir().join("backups");
        let backup_path = backup_dir.join(filename);

        if !backup_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {filename}"
            )));
        }

        // Step 1: Stage the backup in memory, validate it and bring it up to the
        // current schema. Nothing here touches the live database, so any failure
        // leaves it intact.
        let staged = Self::stage_backup_for_restore(&backup_path)?;

        // Step 2: Create a safety backup of the current database. The rotation it
        // triggers must never delete the file the user is restoring from.
        let safety_backup = self.backup_database_file_protecting(&[backup_path.as_path()])?;
        let safety_id = safety_backup
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        // Step 3: Copy the already-migrated staged copy over the main database.
        // No schema work runs after this point, so there is no failure window.
        {
            let mut main_conn = lock_conn!(self.conn);
            let backup = Backup::new(&staged, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }

        log::info!("Database restored from backup: {filename}, safety backup: {safety_id}");
        Ok(safety_id)
    }

    /// Open a backup file read-only, copy it into an in-memory database,
    /// validate it and run table creation, migrations and pricing seeding on the
    /// staged copy. The returned connection is ready to be copied over the live
    /// database.
    fn stage_backup_for_restore(backup_path: &Path) -> Result<Connection, AppError> {
        let invalid_source = || {
            AppError::localized(
                "backup.restore.invalid_source",
                "所选文件不是有效的 CC Switch 数据库备份。",
                "The selected file is not a valid CC Switch database backup.",
            )
        };

        // READ_ONLY without CREATE: a missing file is an error and is never created.
        let source_conn = Connection::open_with_flags(
            backup_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| AppError::Database(format!("打开备份文件失败: {e}")))?;

        let mut staged =
            Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;
        {
            let backup = Backup::new(&source_conn, &mut staged).map_err(|e| {
                log::warn!("读取备份文件失败 {}: {e}", backup_path.display());
                invalid_source()
            })?;
            backup.step(-1).map_err(|e| {
                log::warn!("读取备份文件失败 {}: {e}", backup_path.display());
                invalid_source()
            })?;
        }
        drop(source_conn);

        let quick_check: String = staged
            .query_row("PRAGMA quick_check;", [], |row| row.get(0))
            .map_err(|e| {
                log::warn!("备份文件完整性检查失败 {}: {e}", backup_path.display());
                invalid_source()
            })?;
        if !quick_check.eq_ignore_ascii_case("ok") {
            log::warn!(
                "备份文件完整性检查未通过 {}: {quick_check}",
                backup_path.display()
            );
            return Err(invalid_source());
        }

        let version = Self::get_user_version(&staged).map_err(|e| {
            log::warn!("读取备份 user_version 失败 {}: {e}", backup_path.display());
            invalid_source()
        })?;
        if version > SCHEMA_VERSION {
            return Err(AppError::localized(
                "backup.restore.too_new",
                format!(
                    "该备份来自更新版本的 CC Switch（数据库版本 {version}，当前仅支持 {SCHEMA_VERSION}），请升级应用后再恢复。"
                ),
                format!(
                    "This backup was created by a newer version of CC Switch (database version {version}, this app supports up to {SCHEMA_VERSION}). Please update the app before restoring it."
                ),
            ));
        }

        if !Self::table_exists(&staged, "providers")? {
            return Err(invalid_source());
        }

        // Match the live connection, which runs migrations with foreign keys on.
        staged
            .execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;

        // Backup may be from an older version: migrate the staged copy, never the live DB.
        Self::create_tables_on_conn(&staged)?;
        Self::apply_schema_migrations_on_conn(&staged)?;
        Self::ensure_model_pricing_seeded_on_conn(&staged)?;

        Ok(staged)
    }

    /// Rename a backup file. Returns the new filename.
    pub fn rename_backup(old_filename: &str, new_name: &str) -> Result<String, AppError> {
        // Validate old filename (single plain file name + .db suffix)
        validate_backup_file_name(old_filename, NameRules::EXISTING)?;

        // Clean new name; the .db suffix is optional in the input
        let trimmed = new_name.trim();
        let name_part = trimmed.strip_suffix(BACKUP_FILE_SUFFIX).unwrap_or(trimmed);
        let new_filename = format!("{name_part}{BACKUP_FILE_SUFFIX}");
        validate_backup_file_name(&new_filename, NameRules::NEW_NAME)?;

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
        // Validate filename (single plain file name + .db suffix)
        validate_backup_file_name(filename, NameRules::EXISTING)?;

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

/// Which rules [`validate_backup_file_name`] applies.
#[derive(Debug, Clone, Copy)]
struct NameRules {
    /// Rules for a new rename target typed by the user: on top of the basic
    /// rules, reject characters and names that are invalid on Windows and
    /// enforce the length limits, on every platform (portable names).
    strict: bool,
    /// Reject `:` anywhere: on Windows it can only appear as a drive prefix
    /// (`C:evil.db`, which makes `Path::join` replace the backups dir) or an
    /// NTFS stream, never in a real file name.
    windows_paths: bool,
}

impl NameRules {
    /// Names of backups that already exist (restore, delete, rename source).
    /// On Unix `:` stays allowed so `before 10:30.db` remains manageable.
    const EXISTING: Self = Self {
        strict: false,
        windows_paths: cfg!(windows),
    };
    /// A new rename target.
    const NEW_NAME: Self = Self {
        strict: true,
        windows_paths: cfg!(windows),
    };
}

/// Maximum length of a backup name without the `.db` suffix, in characters.
const MAX_BACKUP_NAME_CHARS: usize = 100;
/// Maximum length of a whole backup file name, in bytes (common FS limit).
const MAX_BACKUP_FILE_NAME_BYTES: usize = 255;

const BACKUP_FILE_SUFFIX: &str = ".db";

/// Windows reserved device names; compared case-insensitively with the part
/// of the file name before the first `.`.
fn is_windows_reserved_device_stem(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    match upper.as_bytes() {
        [b'C', b'O', b'M', digit] | [b'L', b'P', b'T', digit] => digit.is_ascii_digit(),
        _ => false,
    }
}

/// Validate a backup file name (including its `.db` suffix) before it is
/// joined to the backups directory.
///
/// Basic rules (every name): non-empty; no `/`, `\` or NUL; `Path::components`
/// yields exactly one normal component equal to the name (no `.`/`..`, no root
/// or drive prefix); ends with `.db`; with `windows_paths`, no `:` at all.
///
/// Strict rules (new rename targets): additionally no `:<>"|?*` or control
/// characters, no Windows reserved device stem (`CON`, `PRN`, `AUX`, `NUL`,
/// `COM0-9`, `LPT0-9`), no trailing `.` or space before `.db`, at most 100
/// characters before `.db` and at most 255 bytes in total.
fn validate_backup_file_name(name: &str, rules: NameRules) -> Result<(), AppError> {
    let invalid = || {
        AppError::InvalidInput(if rules.strict {
            "Invalid characters in new name".to_string()
        } else {
            "Invalid backup filename".to_string()
        })
    };

    let Some(name_part) = name.strip_suffix(BACKUP_FILE_SUFFIX) else {
        return Err(invalid());
    };

    if rules.strict {
        if name_part.is_empty() {
            return Err(AppError::InvalidInput(
                "New name cannot be empty".to_string(),
            ));
        }
        if name_part.chars().count() > MAX_BACKUP_NAME_CHARS
            || name.len() > MAX_BACKUP_FILE_NAME_BYTES
        {
            return Err(AppError::InvalidInput(format!(
                "Name too long (max {MAX_BACKUP_NAME_CHARS} characters)"
            )));
        }
    }

    if name.contains(['/', '\\', '\0']) || (rules.windows_paths && name.contains(':')) {
        return Err(invalid());
    }

    let mut components = Path::new(name).components();
    let single_normal = matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(part)), None) if part == std::ffi::OsStr::new(name)
    );
    if !single_normal {
        return Err(invalid());
    }

    if rules.strict {
        let has_invalid_char = name
            .chars()
            .any(|c| matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*') || (c as u32) < 0x20);
        let device_stem = name.split('.').next().unwrap_or_default();
        if has_invalid_char
            || is_windows_reserved_device_stem(device_stem)
            || name_part.ends_with(['.', ' '])
        {
            return Err(invalid());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Database;
    use crate::database::SCHEMA_VERSION;
    use crate::error::AppError;
    use crate::settings::{get_settings, update_settings, AppSettings};
    use rusqlite::Connection;
    use serial_test::serial;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    /// Isolates a test in a fresh `CC_SWITCH_TEST_HOME` that contains an empty
    /// `.cc-switch/cc-switch.db` (so `backup_database_file` proceeds; it snapshots
    /// the in-memory connection, not that file) and sets `backup_retain_count = 1`.
    /// Restores the previous home and settings on drop. Use with `#[serial]`.
    struct BackupTestHome {
        dir: tempfile::TempDir,
        old_test_home: Option<OsString>,
        old_settings: AppSettings,
    }

    impl BackupTestHome {
        fn new() -> Self {
            let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
            let old_settings = get_settings();
            let dir = tempfile::tempdir().expect("create test home");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());

            let config_dir = dir.path().join(".cc-switch");
            std::fs::create_dir_all(&config_dir).expect("create config dir");
            std::fs::File::create(config_dir.join("cc-switch.db")).expect("create db file");

            update_settings(AppSettings {
                backup_retain_count: Some(1),
                ..old_settings.clone()
            })
            .expect("set backup_retain_count");

            Self {
                dir,
                old_test_home,
                old_settings,
            }
        }

        fn backups_dir(&self) -> PathBuf {
            self.dir.path().join(".cc-switch").join("backups")
        }

        fn backup_files(&self) -> Vec<String> {
            let mut names = match std::fs::read_dir(self.backups_dir()) {
                Ok(entries) => entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect::<Vec<_>>(),
                Err(_) => Vec::new(),
            };
            names.sort();
            names
        }
    }

    impl Drop for BackupTestHome {
        fn drop(&mut self) {
            // Restore settings while the test home is still active so the settings
            // file write lands in the temp dir.
            let _ = update_settings(self.old_settings.clone());
            match self.old_test_home.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn insert_provider(db: &Database, id: &str) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES (?1, 'claude', ?1, '{}', '{}')",
            [id],
        )?;
        Ok(())
    }

    fn provider_ids(db: &Database) -> Result<Vec<String>, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn.prepare("SELECT id FROM providers ORDER BY id")?;
        let ids = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    fn live_user_version(db: &Database) -> Result<i32, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        Database::get_user_version(&conn)
    }

    fn file_name(path: &Path) -> String {
        path.file_name()
            .expect("backup file name")
            .to_string_lossy()
            .to_string()
    }

    /// Asserts that a failed restore left the live DB and the backups dir untouched.
    fn assert_restore_rejected(
        env: &BackupTestHome,
        db: &Database,
        filename: &str,
    ) -> Result<(), AppError> {
        let ids_before = provider_ids(db)?;
        let version_before = live_user_version(db)?;
        let files_before = env.backup_files();

        let result = db.restore_from_backup(filename);
        assert!(result.is_err(), "restoring {filename} should fail");

        assert_eq!(
            provider_ids(db)?,
            ids_before,
            "main DB rows must be unchanged"
        );
        assert_eq!(
            live_user_version(db)?,
            version_before,
            "main DB user_version must be unchanged"
        );
        assert_eq!(
            env.backup_files(),
            files_before,
            "a rejected restore must not create or delete backup files"
        );
        Ok(())
    }

    /// Points `CC_SWITCH_TEST_HOME` at a fresh temp dir for the test's duration so
    /// pre-import backups never touch the real config directory.
    struct TestHomeGuard {
        old: Option<std::ffi::OsString>,
        _dir: tempfile::TempDir,
    }

    impl TestHomeGuard {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("create test home");
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { old, _dir: dir }
        }
    }

    impl Drop for TestHomeGuard {
        fn drop(&mut self) {
            match self.old.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn insert_session_log_sync(
        db: &Database,
        file_path: &str,
        last_modified: i64,
        last_offset: i64,
    ) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
             VALUES (?1, ?2, ?3, 100)",
            rusqlite::params![file_path, last_modified, last_offset],
        )?;
        Ok(())
    }

    fn session_log_sync_rows(db: &Database) -> Result<Vec<(String, i64, i64)>, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn.prepare(
            "SELECT file_path, last_modified, last_line_offset
             FROM session_log_sync ORDER BY file_path",
        )?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    #[test]
    #[serial]
    fn sync_export_skips_session_log_sync() -> Result<(), AppError> {
        let _home = TestHomeGuard::new();
        let db = Database::memory()?;
        insert_session_log_sync(&db, "/local/a.jsonl", 5, 10)?;

        let sync_sql = db.export_sql_string_for_sync()?;
        assert!(
            !sync_sql.contains("INSERT INTO \"session_log_sync\""),
            "per-device session sync state must not travel with sync exports"
        );
        // A regular (full) export still carries it.
        assert!(db
            .export_sql_string()?
            .contains("INSERT INTO \"session_log_sync\""));
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_preserves_local_session_log_sync() -> Result<(), AppError> {
        let _home = TestHomeGuard::new();

        // An older app version's snapshot still contains session_log_sync rows.
        let remote_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}')",
                [],
            )?;
        }
        insert_session_log_sync(&remote_db, "/remote/b.jsonl", 1, 1)?;
        let remote_sql = remote_db.export_sql_string()?;
        assert!(remote_sql.contains("INSERT INTO \"session_log_sync\""));

        let local_db = Database::memory()?;
        insert_session_log_sync(&local_db, "/local/a.jsonl", 5, 10)?;

        local_db.import_sql_string_for_sync(&remote_sql)?;

        assert_eq!(
            session_log_sync_rows(&local_db)?,
            vec![("/local/a.jsonl".to_string(), 5, 10)],
            "local sync state must be kept and remote rows discarded"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_oldest_backup_at_retention_limit_preserves_data() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        insert_provider(&db, "keep-me")?;

        let backup_a = db.backup_database_file()?.expect("backup A created");
        // Force A to be strictly older than the safety backup; otherwise both share
        // a 1-second mtime and rotation may pick the safety backup instead.
        std::fs::File::options()
            .write(true)
            .open(&backup_a)
            .expect("open backup A")
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .expect("set backup A mtime");

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers WHERE id = 'keep-me'", [])?;
        }
        assert!(provider_ids(&db)?.is_empty());

        let safety_id = db.restore_from_backup(&file_name(&backup_a))?;

        assert!(!safety_id.is_empty(), "safety backup id should be returned");
        assert_eq!(provider_ids(&db)?, vec!["keep-me".to_string()]);
        assert!(
            backup_a.exists(),
            "the restored backup must not be rotated away"
        );
        assert!(
            env.backups_dir().join(format!("{safety_id}.db")).exists(),
            "the safety backup must exist"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_rejects_backup_from_newer_schema() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        db.apply_schema_migrations()?;
        insert_provider(&db, "live")?;

        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");
        let future = env.backups_dir().join("future.db");
        {
            let conn = Connection::open(&future)?;
            conn.execute_batch(&format!(
                "CREATE TABLE providers (id TEXT NOT NULL, app_type TEXT NOT NULL, name TEXT NOT NULL, settings_config TEXT NOT NULL, PRIMARY KEY (id, app_type));
                 INSERT INTO providers VALUES ('future', 'claude', 'Future', '{{}}');
                 PRAGMA user_version = {};",
                SCHEMA_VERSION + 1
            ))?;
        }

        assert_restore_rejected(&env, &db, "future.db")?;
        let err = db.restore_from_backup("future.db").unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "backup.restore.too_new",
                    ..
                }
            ),
            "unexpected error: {err}"
        );
        assert_eq!(live_user_version(&db)?, SCHEMA_VERSION);
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_rejects_non_sqlite_file() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        insert_provider(&db, "live")?;

        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");
        // Deterministic pseudo-random bytes (xorshift) that are not an SQLite file.
        let mut state: u32 = 0x9E37_79B9;
        let garbage = (0..8192)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state & 0xFF) as u8
            })
            .collect::<Vec<u8>>();
        std::fs::write(env.backups_dir().join("x.db"), garbage).expect("write garbage");

        assert_restore_rejected(&env, &db, "x.db")
    }

    #[test]
    #[serial]
    fn restore_rejects_empty_file() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        insert_provider(&db, "live")?;

        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");
        std::fs::File::create(env.backups_dir().join("empty.db")).expect("create empty file");

        assert_restore_rejected(&env, &db, "empty.db")
    }

    #[test]
    #[serial]
    fn restore_rejects_db_without_providers_table() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        insert_provider(&db, "live")?;

        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");
        {
            let conn = Connection::open(env.backups_dir().join("other.db"))?;
            conn.execute_batch(
                "CREATE TABLE unrelated (x INTEGER); INSERT INTO unrelated VALUES (1);",
            )?;
        }

        assert_restore_rejected(&env, &db, "other.db")?;
        let err = db.restore_from_backup("other.db").unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "backup.restore.invalid_source",
                    ..
                }
            ),
            "unexpected error: {err}"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_missing_file_does_not_create_it() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        insert_provider(&db, "live")?;
        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");

        assert_restore_rejected(&env, &db, "missing.db")?;
        assert!(!env.backups_dir().join("missing.db").exists());
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_roundtrip_returns_safety_id_and_current_schema() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        // `Database::memory()` does not run migrations, so this backup is at an
        // older schema version and must be migrated on the staged copy.
        let db = Database::memory()?;
        insert_provider(&db, "from-backup")?;
        let backup = db.backup_database_file()?.expect("backup created");
        assert!(live_user_version(&db)? < SCHEMA_VERSION);

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
        }
        insert_provider(&db, "after-backup")?;

        let safety_id = db.restore_from_backup(&file_name(&backup))?;

        assert!(!safety_id.is_empty());
        assert!(env.backups_dir().join(format!("{safety_id}.db")).exists());
        assert_eq!(provider_ids(&db)?, vec!["from-backup".to_string()]);
        assert_eq!(live_user_version(&db)?, SCHEMA_VERSION);
        let pricing_rows: i64 = {
            let conn = crate::database::lock_conn!(db.conn);
            conn.query_row("SELECT COUNT(*) FROM model_pricing", [], |row| row.get(0))?
        };
        assert!(pricing_rows > 0, "restored DB should have seeded pricing");
        Ok(())
    }

    fn name_rules(strict: bool, windows_paths: bool) -> super::NameRules {
        super::NameRules {
            strict,
            windows_paths,
        }
    }

    #[test]
    fn backup_file_name_validation_table() {
        let cjk = |n: usize| "备".repeat(n);
        // (file name, strict, accepted without windows_paths, accepted with windows_paths)
        let cases: Vec<(String, bool, bool, bool)> = vec![
            // Existing names (restore, delete, rename source).
            ("../x.db".into(), false, false, false),
            ("a/b.db".into(), false, false, false),
            ("a\\b.db".into(), false, false, false),
            ("/abs.db".into(), false, false, false),
            ("".into(), false, false, false),
            ("x.txt".into(), false, false, false),
            ("x.db.txt".into(), false, false, false),
            ("x\0.db".into(), false, false, false),
            ("C:evil.db".into(), false, true, false),
            ("a:b.db".into(), false, true, false),
            ("before 10:30.db".into(), false, true, false),
            // Strict-only rules do not strand existing backups.
            ("x?.db".into(), false, true, true),
            ("con.db".into(), false, true, true),
            ("db_backup_20250101_120000.db".into(), false, true, true),
            ("备份 2025.db".into(), false, true, true),
            // New rename targets (as `rename_backup` builds them: name + ".db").
            ("C:x.db".into(), true, false, false),
            ("x?.db".into(), true, false, false),
            ("a:b.db".into(), true, false, false),
            ("NUL.db".into(), true, false, false),
            ("con.backup.db".into(), true, false, false),
            ("Com1.db".into(), true, false, false),
            ("lpt9.db".into(), true, false, false),
            ("name..db".into(), true, false, false),
            ("trailing .db".into(), true, false, false),
            ("x<y.db".into(), true, false, false),
            ("x>y.db".into(), true, false, false),
            ("x\"y.db".into(), true, false, false),
            ("x|y.db".into(), true, false, false),
            ("x*y.db".into(), true, false, false),
            ("tab\there.db".into(), true, false, false),
            ("a/b.db".into(), true, false, false),
            ("..\\x.db".into(), true, false, false),
            ("".into(), true, false, false),
            (".db".into(), true, false, false),
            ("my backup.db".into(), true, true, true),
            ("console.db".into(), true, true, true),
            ("COM.db".into(), true, true, true),
            ("a..b.db".into(), true, true, true),
            ("备份 2025.db".into(), true, true, true),
            // Length: 100 characters (not bytes) and 255 bytes in total.
            (format!("{}.db", "a".repeat(100)), true, true, true),
            (format!("{}.db", "a".repeat(101)), true, false, false),
            (format!("{}.db", cjk(34)), true, true, true),
            (
                format!("{}{}.db", cjk(50), "a".repeat(50)),
                true,
                true,
                true,
            ),
            (
                format!("{}{}.db", cjk(50), "a".repeat(51)),
                true,
                false,
                false,
            ),
            (format!("{}.db", cjk(84)), true, true, true),
            (format!("{}.db", cjk(85)), true, false, false),
            (format!("{}.db", cjk(100)), true, false, false),
        ];

        for (name, strict, accepted_unix, accepted_windows) in cases {
            for (windows_paths, expected) in [(false, accepted_unix), (true, accepted_windows)] {
                let result =
                    super::validate_backup_file_name(&name, name_rules(strict, windows_paths));
                assert_eq!(
                    result.is_ok(),
                    expected,
                    "{name:?} strict={strict} windows_paths={windows_paths}: {result:?}"
                );
            }
        }
    }

    #[test]
    fn backup_file_name_validation_keeps_existing_messages() {
        let message = |name: &str, strict: bool| match super::validate_backup_file_name(
            name,
            name_rules(strict, true),
        ) {
            Err(AppError::InvalidInput(message)) => message,
            other => panic!("expected InvalidInput for {name:?}, got {other:?}"),
        };

        assert_eq!(message("../x.db", false), "Invalid backup filename");
        assert_eq!(message("C:evil.db", false), "Invalid backup filename");
        assert_eq!(message(".db", true), "New name cannot be empty");
        assert_eq!(
            message(&format!("{}.db", "a".repeat(101)), true),
            "Name too long (max 100 characters)"
        );
        assert_eq!(message("C:x.db", true), "Invalid characters in new name");
        assert_eq!(message("NUL.db", true), "Invalid characters in new name");
    }

    #[test]
    #[serial]
    fn rename_backup_rejects_drive_prefixed_new_name() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");
        std::fs::write(env.backups_dir().join("a.db"), b"backup").expect("write backup");

        for new_name in [
            "C:x",
            "C:x.db",
            "x?",
            "a:b",
            "NUL",
            "con.backup",
            "name.",
            "x<y",
        ] {
            let result = Database::rename_backup("a.db", new_name);
            assert!(
                matches!(result, Err(AppError::InvalidInput(_))),
                "renaming to {new_name:?} must be rejected, got {result:?}"
            );
            assert_eq!(
                env.backup_files(),
                vec!["a.db".to_string()],
                "a rejected rename to {new_name:?} must not touch the backups dir"
            );
        }
        assert!(
            !env.dir.path().join("x.db").exists() && !env.dir.path().join("C:x.db").exists(),
            "nothing may be written outside the backups dir"
        );

        // The character (not byte) limit: a 34-character CJK name used to be
        // rejected because it is longer than 100 bytes.
        let cjk_name = "备".repeat(34);
        let renamed = Database::rename_backup("a.db", &cjk_name)?;
        assert_eq!(renamed, format!("{cjk_name}.db"));
        assert_eq!(env.backup_files(), vec![renamed.clone()]);

        // Existing names that only the strict rules reject (here a trailing
        // space before `.db`) stay manageable as rename source and for delete.
        std::fs::write(env.backups_dir().join("legacy .db"), b"backup").expect("write backup");
        assert!(Database::rename_backup(&renamed, "legacy.").is_err());
        let renamed_back = Database::rename_backup("legacy .db", "plain")?;
        assert_eq!(renamed_back, "plain.db");
        Database::delete_backup(&renamed_back)?;
        Database::delete_backup(&renamed)?;
        assert!(env.backup_files().is_empty());
        Ok(())
    }

    /// Creates a backup holding provider "from-backup", then replaces the live
    /// rows with "after-backup". Returns the backup file name.
    fn backup_then_diverge(db: &Database) -> Result<String, AppError> {
        insert_provider(db, "from-backup")?;
        let backup = db.backup_database_file()?.expect("backup created");
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
        }
        insert_provider(db, "after-backup")?;
        Ok(file_name(&backup))
    }

    #[test]
    #[serial]
    fn restore_and_sync_runs_sync_after_restore() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = std::sync::Arc::new(Database::memory()?);
        let backup = backup_then_diverge(&db)?;

        let mut synced_providers = None;
        let payload = crate::commands::restore_and_sync(db.clone(), &backup, |synced_db| {
            synced_providers = Some(provider_ids(&synced_db)?);
            Ok(())
        })?;

        assert_eq!(
            synced_providers,
            Some(vec!["from-backup".to_string()]),
            "the sync must run once, after the restore, on the restored DB"
        );
        assert_eq!(payload["success"], serde_json::json!(true));
        let safety_id = payload["backupId"].as_str().expect("backupId");
        assert!(env.backups_dir().join(format!("{safety_id}.db")).exists());
        assert!(payload.get("warning").is_none(), "no warning on success");
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_and_sync_reports_sync_failure_as_warning() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        let db = std::sync::Arc::new(Database::memory()?);
        let backup = backup_then_diverge(&db)?;

        let payload = crate::commands::restore_and_sync(db.clone(), &backup, |_| {
            Err(AppError::Message("live sync boom".to_string()))
        })?;

        assert_eq!(payload["success"], serde_json::json!(true));
        assert!(payload["backupId"]
            .as_str()
            .is_some_and(|id| !id.is_empty()));
        let warning = payload["warning"].as_str().expect("warning field");
        assert!(warning.contains("live sync boom"), "warning: {warning}");
        assert_eq!(
            provider_ids(&db)?,
            vec!["from-backup".to_string()],
            "a failed sync must not roll the restore back"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_and_sync_skips_sync_when_restore_fails() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = std::sync::Arc::new(Database::memory()?);
        insert_provider(&db, "live")?;
        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");

        for filename in ["../evil.db", "missing.db"] {
            let mut sync_called = false;
            let result = crate::commands::restore_and_sync(db.clone(), filename, |_| {
                sync_called = true;
                Ok(())
            });
            assert!(result.is_err(), "restoring {filename} must fail");
            assert!(!sync_called, "no sync after a failed restore of {filename}");
        }
        assert_eq!(provider_ids(&db)?, vec!["live".to_string()]);
        Ok(())
    }

    #[test]
    #[serial]
    fn backup_rotation_never_deletes_the_backup_just_written() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");
        // An existing backup whose mtime is in the future (clock skew) sorts as the
        // newest, which would make the fresh backup the rotation candidate.
        let skewed = env.backups_dir().join("skewed.db");
        std::fs::write(&skewed, b"").expect("write skewed backup");
        std::fs::File::options()
            .write(true)
            .open(&skewed)
            .expect("open skewed backup")
            .set_modified(SystemTime::now() + Duration::from_secs(3600))
            .expect("set skewed mtime");

        let fresh = db.backup_database_file()?.expect("backup created");

        assert!(
            fresh.exists(),
            "the backup just written must survive rotation"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn cleanup_db_backups_never_deletes_protected_paths() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let dir = env.backups_dir();
        std::fs::create_dir_all(&dir).expect("create backups dir");
        let now = SystemTime::now();
        let mut paths = Vec::new();
        for (idx, name) in ["a.db", "b.db", "c.db"].iter().enumerate() {
            let path = dir.join(name);
            std::fs::write(&path, b"").expect("write backup");
            std::fs::File::options()
                .write(true)
                .open(&path)
                .expect("open backup")
                .set_modified(now - Duration::from_secs(3600 * (3 - idx as u64)))
                .expect("set mtime");
            paths.push(path);
        }

        // retain = 1: the two oldest (a, b) are candidates; a is protected.
        Database::cleanup_db_backups(&dir, &[paths[0].as_path()])?;

        assert!(paths[0].exists(), "protected backup must survive");
        assert!(!paths[1].exists(), "unprotected old backup is rotated");
        assert!(paths[2].exists(), "newest backup is kept");
        Ok(())
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn backup_file_and_dir_are_owner_only() -> Result<(), AppError> {
        use std::os::unix::fs::PermissionsExt;
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        insert_provider(&db, "secret-provider")?;
        // A backups dir created by an older version with a permissive mode.
        std::fs::create_dir_all(env.backups_dir()).expect("create backups dir");
        std::fs::set_permissions(env.backups_dir(), std::fs::Permissions::from_mode(0o755))
            .expect("loosen backups dir");

        let backup = db.backup_database_file()?.expect("backup created");

        assert_eq!(mode_of(&backup), 0o600);
        assert_eq!(mode_of(&env.backups_dir()), 0o700);
        // The pre-created empty file was filled by the SQLite backup.
        let conn = Connection::open(&backup)?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM providers WHERE id = 'secret-provider'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(count, 1);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn export_sql_is_owner_only_even_when_overwriting() -> Result<(), AppError> {
        use std::os::unix::fs::PermissionsExt;
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        let exports = env.dir.path().join("exports");

        let fresh = exports.join("fresh.sql");
        db.export_sql(&fresh)?;
        assert_eq!(mode_of(&fresh), 0o600);

        let existing = exports.join("existing.sql");
        std::fs::write(&existing, "old").expect("seed existing export");
        std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o644))
            .expect("loosen existing export");
        db.export_sql(&existing)?;
        assert_eq!(mode_of(&existing), 0o600);
        assert!(std::fs::read_to_string(&existing)
            .expect("read export")
            .starts_with(super::CC_SWITCH_SQL_EXPORT_HEADER));
        Ok(())
    }

    /// Dump lines without the generation timestamp, which differs per export.
    #[cfg(unix)]
    fn dump_lines_without_timestamp(dump: &str) -> Vec<&str> {
        dump.lines()
            .filter(|line| !line.starts_with("-- 生成时间"))
            .collect()
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn export_sql_succeeds_when_final_chmod_fails() -> Result<(), AppError> {
        use std::os::unix::fs::PermissionsExt;
        let env = BackupTestHome::new();
        let db = Database::memory()?;
        insert_provider(&db, "exported-provider")?;
        let exports = env.dir.path().join("exports");
        std::fs::create_dir_all(&exports).expect("create exports dir");
        let fresh = exports.join("fresh.sql");
        let existing = exports.join("existing.sql");
        std::fs::write(&existing, "old").expect("seed existing export");
        std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o644))
            .expect("loosen existing export");

        // A chmod-less file system (GVFS SMB/MTP mount, vfat) picked as target.
        crate::config::with_failing_final_chmod(|| -> Result<(), AppError> {
            db.export_sql(&fresh)?;
            db.export_sql(&existing)
        })?;

        let expected = db.export_sql_string()?;
        for path in [&fresh, &existing] {
            let written = std::fs::read_to_string(path).expect("read export");
            assert_eq!(
                dump_lines_without_timestamp(&written),
                dump_lines_without_timestamp(&expected),
                "{} must hold the full dump",
                path.display()
            );
            assert!(written.contains("exported-provider"));
            // The temp file was created 0600 before the (failed) chmod.
            assert_eq!(mode_of(path) & 0o077, 0);
        }
        Ok(())
    }

    /// Clears the test-only config-dir override on drop.
    #[cfg(unix)]
    struct ConfigDirOverrideGuard;

    #[cfg(unix)]
    impl ConfigDirOverrideGuard {
        fn set(dir: PathBuf) -> Self {
            crate::app_store::set_app_config_dir_override_for_test(Some(dir));
            Self
        }
    }

    #[cfg(unix)]
    impl Drop for ConfigDirOverrideGuard {
        fn drop(&mut self) {
            crate::app_store::set_app_config_dir_override_for_test(None);
        }
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn backup_dir_chmod_failure_is_not_fatal_for_override() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let plain = env.dir.path().join("plain").join("backups");
        crate::config::with_failing_dir_chmod(|| super::ensure_backup_dir(&plain, false))?;
        assert!(plain.is_dir());

        // End to end: with a config-dir override on a chmod-less file system, a
        // sync download apply (which backs up first) still succeeds.
        let remote_db = Database::memory()?;
        insert_provider(&remote_db, "remote-provider")?;
        let remote_sql = remote_db.export_sql_string_for_sync()?;
        let local_db = Database::memory()?;

        let backup_id = {
            let _override = ConfigDirOverrideGuard::set(env.dir.path().join(".cc-switch"));
            crate::config::with_failing_dir_chmod(|| {
                local_db.import_sql_string_for_sync(&remote_sql)
            })?
        };

        assert_eq!(
            provider_ids(&local_db)?,
            vec!["remote-provider".to_string()]
        );
        assert!(!backup_id.is_empty(), "a pre-import backup was written");
        let backup = env.backups_dir().join(format!("{backup_id}.db"));
        assert_eq!(mode_of(&backup), 0o600, "backup files need no chmod");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn backup_dir_chmod_failure_is_fatal_by_default() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let plain = env.dir.path().join("plain").join("backups");
        assert!(
            crate::config::with_failing_dir_chmod(|| super::ensure_backup_dir(&plain, true))
                .is_err()
        );

        // The default config dir (no override) keeps the 0700 requirement.
        let db = Database::memory()?;
        let result = crate::config::with_failing_dir_chmod(|| db.backup_database_file());
        assert!(result.is_err(), "a failed chmod must stay fatal by default");
        assert!(
            env.backup_files().is_empty(),
            "no backup without an owner-only dir"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_preserves_local_only_tables() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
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

    /// (rows, input tokens, output tokens, total cost) of `proxy_request_logs`.
    fn request_log_totals(db: &Database) -> Result<(i64, i64, i64, String), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let totals = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0),
                    printf('%.6f', TOTAL(CAST(total_cost_usd AS REAL)))
             FROM proxy_request_logs",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        Ok(totals)
    }

    #[test]
    #[serial]
    fn sync_import_preserves_large_local_log_table() -> Result<(), AppError> {
        const ROWS: i64 = 20_000;
        let _env = BackupTestHome::new();
        let remote_db = Database::memory()?;
        insert_provider(&remote_db, "remote-provider")?;
        let remote_sql = remote_db.export_sql_string_for_sync()?;

        let local_db = Database::memory()?;
        {
            let mut conn = crate::database::lock_conn!(local_db.conn);
            let tx = conn.transaction()?;
            {
                let mut insert = tx.prepare(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'local-provider', 'claude', 'claude-3', ?2, ?3, ?4, 120, 200, ?5)",
                )?;
                for i in 0..ROWS {
                    insert.execute(rusqlite::params![
                        format!("req-{i}"),
                        i % 1000,
                        (i * 7) % 500,
                        format!("0.{:06}", i % 997),
                        1_000 + i,
                    ])?;
                }
            }
            tx.commit()?;
        }
        let before = request_log_totals(&local_db)?;
        assert_eq!(before.0, ROWS);

        local_db.import_sql_string_for_sync(&remote_sql)?;

        assert_eq!(request_log_totals(&local_db)?, before);
        assert_eq!(
            provider_ids(&local_db)?,
            vec!["remote-provider".to_string()]
        );
        Ok(())
    }

    fn seed_preserved_tables(db: &Database, request_logs: i64) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        for i in 0..request_logs {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?1, 'local-provider', 'claude', 'claude-3', 10, 5, '0.01', 120, 200, ?2)",
                rusqlite::params![format!("req-{i}"), 1_000 + i],
            )?;
        }
        conn.execute(
            "INSERT INTO stream_check_logs (
                provider_id, provider_name, app_type, status, success, message,
                response_time_ms, http_status, model_used, retry_count, tested_at
            ) VALUES ('local-provider', 'Local Provider', 'claude', 'operational', 1, 'ok', 42, 200, 'claude-3', 0, 1000)",
            [],
        )?;
        Ok(())
    }

    #[test]
    fn restore_tables_commits_once() -> Result<(), AppError> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let local_db = Database::memory()?;
        seed_preserved_tables(&local_db, 50)?;
        let source = local_db.snapshot_to_memory()?;

        let target = Connection::open_in_memory()?;
        Database::create_tables_on_conn(&target)?;
        let commits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&commits);
        target.commit_hook(Some(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            false
        }));

        Database::restore_tables(&source, &target, super::SYNC_PRESERVE_TABLES)?;
        target.commit_hook(None::<fn() -> bool>);

        assert_eq!(
            commits.load(Ordering::SeqCst),
            1,
            "all preserved tables must be restored in one transaction"
        );
        let (request_logs, stream_logs): (i64, i64) = target.query_row(
            "SELECT (SELECT COUNT(*) FROM proxy_request_logs),
                    (SELECT COUNT(*) FROM stream_check_logs)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!((request_logs, stream_logs), (50, 1));
        Ok(())
    }

    #[test]
    fn restore_tables_rolls_back_every_table_on_error() -> Result<(), AppError> {
        let local_db = Database::memory()?;
        seed_preserved_tables(&local_db, 3)?;
        let source = local_db.snapshot_to_memory()?;

        // Imported state: `stream_check_logs` is restored first and succeeds;
        // `proxy_request_logs` then fails because one of its index names is
        // already taken by another table.
        let target = Connection::open_in_memory()?;
        target.execute_batch(
            "CREATE TABLE stream_check_logs (id INTEGER PRIMARY KEY, imported TEXT);
             INSERT INTO stream_check_logs (imported) VALUES ('remote');
             CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY, imported TEXT);
             INSERT INTO proxy_request_logs VALUES ('remote-req', 'remote');
             CREATE TABLE other (a TEXT);
             CREATE INDEX idx_request_logs_created_at ON other(a);",
        )?;

        let result = Database::restore_tables(
            &source,
            &target,
            &["stream_check_logs", "proxy_request_logs"],
        );
        assert!(result.is_err(), "the index name clash must surface");

        // Both tables are back to their imported state.
        let (stream_imported, request_imported): (String, String) = target.query_row(
            "SELECT (SELECT imported FROM stream_check_logs),
                    (SELECT imported FROM proxy_request_logs)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(
            (stream_imported.as_str(), request_imported.as_str()),
            ("remote", "remote")
        );
        Ok(())
    }

    fn assert_forbidden_statement(result: Result<String, AppError>) {
        match result {
            Err(AppError::Localized {
                key: "backup.sql.forbidden_statement",
                ..
            }) => {}
            other => panic!("expected forbidden_statement error, got {other:?}"),
        }
    }

    /// A valid full export from another database, so that the malicious import
    /// would otherwise pass `validate_basic_state`.
    fn valid_export() -> Result<String, AppError> {
        let source = Database::memory()?;
        insert_provider(&source, "imported")?;
        source.export_sql_string()
    }

    /// Header, then `evil_prefix`, then a complete valid export, then `evil_suffix`.
    fn malicious_dump(evil_prefix: &str, evil_suffix: &str) -> Result<String, AppError> {
        Ok(format!(
            "{}\n{evil_prefix}\n{}\n{evil_suffix}\n",
            super::CC_SWITCH_SQL_EXPORT_HEADER,
            valid_export()?
        ))
    }

    /// Imports `sql` into a DB holding provider `live` and asserts it is rejected
    /// as a forbidden statement with the main DB unchanged.
    fn assert_import_rejected(sql: &str) -> Result<(), AppError> {
        let db = Database::memory()?;
        insert_provider(&db, "live")?;
        let version_before = live_user_version(&db)?;

        assert_forbidden_statement(db.import_sql_string(sql));
        assert_eq!(provider_ids(&db)?, vec!["live".to_string()]);
        assert_eq!(live_user_version(&db)?, version_before);

        assert_forbidden_statement(db.import_sql_string_for_sync(sql));
        assert_eq!(provider_ids(&db)?, vec!["live".to_string()]);
        assert_eq!(live_user_version(&db)?, version_before);
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_attach_database_and_creates_no_file() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let evil_sql = |path: &Path| {
            format!(
                "ATTACH DATABASE '{}' AS e; CREATE TABLE e.t(x);",
                path.display()
            )
        };

        // Control: without the sandbox this statement really creates the file.
        let control = env.dir.path().join("control.db");
        Connection::open_in_memory()?.execute_batch(&evil_sql(&control))?;
        assert!(control.exists(), "control ATTACH should create a file");

        let evil = env.dir.path().join("evil.db");
        assert_import_rejected(&malicious_dump(&evil_sql(&evil), "")?)?;
        assert!(!evil.exists(), "rejected import must not create {evil:?}");
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_vacuum_into() -> Result<(), AppError> {
        let env = BackupTestHome::new();
        let evil_sql = |path: &Path| format!("VACUUM INTO '{}';", path.display());

        let control = env.dir.path().join("control2.db");
        Connection::open_in_memory()?.execute_batch(&evil_sql(&control))?;
        assert!(control.exists(), "control VACUUM INTO should create a file");

        let evil = env.dir.path().join("evil2.db");
        assert_import_rejected(&malicious_dump(&evil_sql(&evil), "")?)?;
        assert!(!evil.exists(), "rejected import must not create {evil:?}");
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_writable_schema_pragma_any_case() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        for evil in [
            "PRAGMA writable_schema=ON;",
            "PRAGMA Writable_Schema=1;",
            "PRAGMA main.WRITABLE_SCHEMA = true;",
        ] {
            assert_import_rejected(&malicious_dump(evil, "")?)?;
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_create_trigger() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        assert_import_rejected(&malicious_dump(
            "",
            "CREATE TRIGGER evil_trg AFTER INSERT ON providers BEGIN DELETE FROM mcp_servers; END;",
        )?)?;
        // Temp triggers would fire during migrations on the import connection.
        assert_import_rejected(&malicious_dump(
            "",
            "CREATE TEMP TRIGGER evil_tmp AFTER INSERT ON main.proxy_request_logs BEGIN DELETE FROM main.providers; END;",
        )?)
    }

    #[test]
    #[serial]
    fn import_rejects_create_view() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        assert_import_rejected(&malicious_dump(
            "",
            "CREATE VIEW evil_view AS SELECT * FROM providers;",
        )?)
    }

    #[test]
    #[serial]
    fn import_rejects_virtual_table() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        assert_import_rejected(&malicious_dump(
            "",
            "CREATE VIRTUAL TABLE evil_vt USING fts5(x);",
        )?)
    }

    /// Temp tables would shadow main tables for every unqualified statement
    /// that runs on the import connection after the authorizer is removed
    /// (validation, migrations, the local-table restore).
    #[test]
    #[serial]
    fn import_rejects_temp_table() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        for evil in [
            "CREATE TEMP TABLE session_log_sync(file_path TEXT PRIMARY KEY, last_modified INTEGER, last_line_offset INTEGER, last_synced_at INTEGER);",
            "CREATE TEMPORARY TABLE proxy_request_logs(request_id TEXT PRIMARY KEY);",
            "CREATE TABLE temp.usage_daily_rollups(date TEXT);",
            "CREATE TEMP TABLE providers AS SELECT * FROM main.providers;",
        ] {
            assert_import_rejected(&malicious_dump("", evil)?)?;
        }
        Ok(())
    }

    #[test]
    fn forbidden_schema_guard_rejects_any_temp_object() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE providers (id TEXT);")?;
        Database::ensure_no_forbidden_schema_objects(&conn)?;

        conn.execute_batch("CREATE TEMP TABLE providers (id TEXT);")?;
        assert_forbidden_statement(
            Database::ensure_no_forbidden_schema_objects(&conn).map(|()| String::new()),
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_with_temp_shadow_table_keeps_local_session_log_sync() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        let remote_db = Database::memory()?;
        insert_provider(&remote_db, "remote-provider")?;
        let remote_sql = format!(
            "{}\nCREATE TEMP TABLE session_log_sync(file_path TEXT PRIMARY KEY, last_modified INTEGER, last_line_offset INTEGER, last_synced_at INTEGER);\n",
            remote_db.export_sql_string_for_sync()?
        );

        let local_db = Database::memory()?;
        insert_provider(&local_db, "local")?;
        insert_session_log_sync(&local_db, "/local/a.jsonl", 5, 10)?;

        assert_forbidden_statement(local_db.import_sql_string_for_sync(&remote_sql));
        assert_eq!(
            session_log_sync_rows(&local_db)?,
            vec![("/local/a.jsonl".to_string(), 5, 10)],
            "a temp shadow table must not defeat SYNC_PRESERVE_TABLES"
        );
        assert_eq!(provider_ids(&local_db)?, vec!["local".to_string()]);
        Ok(())
    }

    /// A remote snapshot that redefines a preserved table (here with a column
    /// that silently drops every inserted row) must not decide what happens to
    /// the local rows: preserved tables keep their local schema and data.
    #[test]
    #[serial]
    fn sync_import_restores_preserved_tables_with_local_schema() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        let remote_db = Database::memory()?;
        // Current user_version, so no migration rebuilds the redefined tables.
        remote_db.apply_schema_migrations()?;
        insert_provider(&remote_db, "remote-provider")?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute_batch(
                "DROP TABLE session_log_sync;
                 CREATE TABLE session_log_sync (
                     file_path TEXT PRIMARY KEY,
                     last_modified INTEGER NOT NULL,
                     last_line_offset INTEGER NOT NULL DEFAULT 0,
                     last_synced_at INTEGER NOT NULL,
                     z INTEGER NOT NULL ON CONFLICT IGNORE
                 );
                 DROP TABLE usage_daily_rollups;
                 CREATE TABLE usage_daily_rollups (
                     date TEXT NOT NULL,
                     app_type TEXT NOT NULL,
                     provider_id TEXT NOT NULL,
                     model TEXT NOT NULL,
                     request_model TEXT NOT NULL DEFAULT '',
                     pricing_model TEXT NOT NULL DEFAULT '',
                     request_count INTEGER NOT NULL DEFAULT 0,
                     success_count INTEGER NOT NULL DEFAULT 0,
                     input_tokens INTEGER NOT NULL DEFAULT 0,
                     output_tokens INTEGER NOT NULL DEFAULT 0,
                     cache_read_tokens INTEGER NOT NULL DEFAULT 0,
                     cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
                     input_token_semantics INTEGER NOT NULL DEFAULT 0,
                     total_cost_usd TEXT NOT NULL DEFAULT '0',
                     avg_latency_ms INTEGER NOT NULL DEFAULT 0,
                     w INTEGER NOT NULL ON CONFLICT IGNORE,
                     PRIMARY KEY (date, app_type, provider_id, model, request_model, pricing_model)
                 );",
            )?;
        }
        let remote_sql = remote_db.export_sql_string_for_sync()?;

        let local_db = Database::memory()?;
        local_db.apply_schema_migrations()?;
        insert_provider(&local_db, "local")?;
        insert_session_log_sync(&local_db, "/local/a.jsonl", 5, 10)?;
        {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model, request_count, success_count,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, avg_latency_ms
                ) VALUES ('2026-03-01', 'claude', 'local', 'm', 7, 7, 700, 350, 0, 0, '0.07', 120)",
                [],
            )?;
        }
        let preserved_schema = |db: &Database| -> Result<Vec<String>, AppError> {
            let conn = crate::database::lock_conn!(db.conn);
            let mut stmt = conn.prepare(
                "SELECT sql FROM sqlite_master
                 WHERE tbl_name IN ('session_log_sync', 'usage_daily_rollups')
                   AND sql IS NOT NULL
                 ORDER BY type, name",
            )?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        };
        let schema_before = preserved_schema(&local_db)?;

        local_db.import_sql_string_for_sync(&remote_sql)?;

        assert_eq!(
            provider_ids(&local_db)?,
            vec!["remote-provider".to_string()]
        );
        assert_eq!(
            session_log_sync_rows(&local_db)?,
            vec![("/local/a.jsonl".to_string(), 5, 10)],
            "local session_log_sync rows must survive a redefined remote table"
        );
        let rollups: i64 = {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
                row.get(0)
            })?
        };
        assert_eq!(
            rollups, 1,
            "local rollups must survive a redefined remote table"
        );
        assert_eq!(
            preserved_schema(&local_db)?,
            schema_before,
            "preserved tables must keep the local schema"
        );
        Ok(())
    }

    #[test]
    fn import_authorizer_denies_at_statement_preparation() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE providers (id TEXT); CREATE TEMP TABLE tt (x);")?;
        conn.authorizer(Some(super::import_sql_authorizer));

        for denied in [
            "ATTACH DATABASE ':memory:' AS e;",
            "DETACH DATABASE e;",
            "PRAGMA writable_schema=ON;",
            "PRAGMA journal_mode=OFF;",
            "PRAGMA table_info(providers);",
            "CREATE TRIGGER t AFTER INSERT ON providers BEGIN SELECT 1; END;",
            "CREATE TEMP TRIGGER t AFTER INSERT ON providers BEGIN SELECT 1; END;",
            "CREATE VIEW v AS SELECT 1;",
            "CREATE TEMP VIEW v AS SELECT 1;",
            "CREATE TEMP TABLE t2 (x);",
            "CREATE TABLE temp.t2 (x);",
            "CREATE INDEX ti ON tt(x);",
        ] {
            let err = conn
                .execute_batch(denied)
                .expect_err(&format!("{denied} should be denied"));
            assert_eq!(
                err.sqlite_error_code(),
                Some(rusqlite::ErrorCode::AuthorizationForStatementDenied),
                "{denied}: {err}"
            );
        }

        for allowed in [
            "PRAGMA foreign_keys=OFF;",
            "PRAGMA FOREIGN_KEYS=ON;",
            "PRAGMA user_version=3;",
            "BEGIN TRANSACTION;",
            "CREATE TABLE t (id INTEGER PRIMARY KEY AUTOINCREMENT, ts TEXT DEFAULT (datetime('now')));",
            "CREATE INDEX idx_t_ts ON t(ts);",
            "INSERT INTO t (ts) VALUES (datetime('now'));",
            "COMMIT;",
        ] {
            conn.execute_batch(allowed)
                .unwrap_or_else(|e| panic!("{allowed} should be allowed: {e}"));
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn export_import_roundtrip_still_succeeds() -> Result<(), AppError> {
        let _env = BackupTestHome::new();
        let source = Database::memory()?;
        source.apply_schema_migrations()?;
        insert_provider(&source, "roundtrip")?;

        // Full export -> import.
        let target = Database::memory()?;
        insert_provider(&target, "local")?;
        target.import_sql_string(&source.export_sql_string()?)?;
        assert_eq!(provider_ids(&target)?, vec!["roundtrip".to_string()]);
        assert_eq!(live_user_version(&target)?, SCHEMA_VERSION);

        // Sync export -> sync import.
        let sync_target = Database::memory()?;
        insert_provider(&sync_target, "local")?;
        sync_target.import_sql_string_for_sync(&source.export_sql_string_for_sync()?)?;
        assert_eq!(provider_ids(&sync_target)?, vec!["roundtrip".to_string()]);
        assert_eq!(live_user_version(&sync_target)?, SCHEMA_VERSION);

        // Allowed pragmas stay allowed regardless of case.
        let mixed_case = source
            .export_sql_string()?
            .replace("PRAGMA foreign_keys=OFF;", "PRAGMA Foreign_Keys=OFF;");
        let mixed_target = Database::memory()?;
        mixed_target.import_sql_string(&mixed_case)?;
        assert_eq!(provider_ids(&mixed_target)?, vec!["roundtrip".to_string()]);
        Ok(())
    }

    #[test]
    fn sync_export_is_deterministic_for_unchanged_db() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p1', 'claude', 'Provider One', '{}', '{}')",
                [],
            )?;
        }

        let first = db.export_sql_string_for_sync()?;
        let second = db.export_sql_string_for_sync()?;

        assert_eq!(first, second, "sync export must be byte-identical");
        assert!(
            first.starts_with("-- CC Switch SQLite 导出\n"),
            "sync export must keep the CC Switch header"
        );
        assert!(
            !first.contains("生成时间"),
            "sync export must not contain the generation timestamp"
        );
        assert!(
            Database::validate_cc_switch_sql_export(&first).is_ok(),
            "sync export must still be accepted as a CC Switch export"
        );
        Ok(())
    }

    #[test]
    fn full_export_keeps_timestamp_header() -> Result<(), AppError> {
        let db = Database::memory()?;
        let sql = db.export_sql_string()?;
        assert!(sql.starts_with("-- CC Switch SQLite 导出\n-- 生成时间: "));
        assert!(sql.contains("-- user_version: "));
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
}
