//! 数据库备份和恢复
//!
//! 提供 SQL 导出/导入和二进制快照备份功能。

use super::sync_policy::{self, TransferKind};
use super::{lock_conn, Database};
use crate::config::get_app_config_dir;
use crate::error::AppError;
use chrono::{Local, Utc};
use rusqlite::backup::Backup;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

const CC_SWITCH_SQL_EXPORT_HEADER: &str = "-- CC Switch SQLite 导出";

/// 导入 SQL 时允许的 PRAGMA（与 dump_sql 的输出一致）
const IMPORT_ALLOWED_PRAGMAS: &[&str] = &["foreign_keys", "user_version"];

/// 导入 SQL 时禁止调用的函数
const IMPORT_DENIED_FUNCTIONS: &[&str] = &[
    "load_extension",
    "fts3_tokenizer",
    "readfile",
    "writefile",
    "edit",
];

/// 导入 SQL 的授权器：仅允许 CC Switch 导出文件会用到的操作，且只作用于 main 库
fn import_authorizer(ctx: AuthContext<'_>) -> Authorization {
    let main_db = matches!(ctx.database_name, None | Some("main"));
    let allowed = match ctx.action {
        AuthAction::CreateTable { .. }
        | AuthAction::CreateIndex { .. }
        | AuthAction::Reindex { .. }
        | AuthAction::Insert { .. }
        | AuthAction::Delete { .. } => main_db && ctx.accessor.is_none(),
        AuthAction::Transaction { .. } => true,
        AuthAction::Pragma { pragma_name, .. } => IMPORT_ALLOWED_PRAGMAS
            .iter()
            .any(|p| p.eq_ignore_ascii_case(pragma_name)),
        // 表定义中的 DEFAULT/CHECK 表达式可能在 INSERT 时调用内置函数；扩展加载等危险函数除外
        AuthAction::Function { function_name } => !IMPORT_DENIED_FUNCTIONS
            .iter()
            .any(|f| f.eq_ignore_ascii_case(function_name)),
        // 读取（建索引、约束/外键检查需要）只限 main 库
        AuthAction::Read { .. } | AuthAction::Select => main_db,
        // CREATE TABLE/INDEX 会在内部更新 sqlite_master（由 SQLite 自身发起）
        AuthAction::Update { table_name, .. } => {
            main_db && table_name.eq_ignore_ascii_case("sqlite_master")
        }
        _ => false,
    };
    if allowed {
        Authorization::Allow
    } else {
        Authorization::Deny
    }
}

/// What a sync snapshot's database export says about itself
/// ([`Database::summarize_sync_export`]).
pub(crate) struct SyncExportSummary {
    /// The schema version (`user_version`) of the database it was exported
    /// from, so of the client that uploaded it (CCS-205 follow-up).
    pub(crate) schema_version: i32,
    /// The `directory` of every skill row (CCS-207).
    pub(crate) skill_directories: Vec<String>,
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
        Self::strip_device_local_settings(&snapshot, TransferKind::Backup)?;
        Self::dump_sql(&snapshot, &[])
    }

    /// Export SQL for sync (WebDAV), skipping local-only tables' data
    pub fn export_sql_string_for_sync(&self) -> Result<String, AppError> {
        let snapshot = self.snapshot_to_memory()?;
        Self::strip_device_local_settings(&snapshot, TransferKind::Sync)?;
        Self::dump_sql(&snapshot, &sync_policy::sync_skip_tables())
    }

    /// 导出为 SQLite 兼容的 SQL 文本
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
        self.import_sql_string_inner(sql_raw, TransferKind::Backup)
    }

    /// Import SQL generated for sync, then restore local-only tables from the
    /// current device snapshot before replacing the main database.
    pub(crate) fn import_sql_string_for_sync(&self, sql_raw: &str) -> Result<String, AppError> {
        self.import_sql_string_inner(sql_raw, TransferKind::Sync)
    }

    /// Read a sync export from a scratch copy brought to the current schema as
    /// an import would, without touching this database.
    pub(crate) fn summarize_sync_export(sql_raw: &str) -> Result<SyncExportSummary, AppError> {
        let sql_content = sql_raw.trim_start_matches('\u{feff}');
        Self::validate_cc_switch_sql_export(sql_content)?;
        let conn = Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;
        Self::execute_import_sql_restricted(&conn, sql_content)?;
        // The export sets it to the exporting database's version.
        let schema_version = Self::get_user_version(&conn)?;
        Self::create_tables_on_conn(&conn)?;
        Self::apply_schema_migrations_on_conn(&conn)?;
        let mut stmt = conn
            .prepare("SELECT directory FROM skills")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let skill_directories = rows
            .collect::<Result<_, _>>()
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(SyncExportSummary {
            schema_version,
            skill_directories,
        })
    }

    fn import_sql_string_inner(
        &self,
        sql_raw: &str,
        kind: TransferKind,
    ) -> Result<String, AppError> {
        let sql_content = sql_raw.trim_start_matches('\u{feff}');
        Self::validate_cc_switch_sql_export(sql_content)?;

        // 导入前备份现有数据库
        let backup_path = self.backup_database_file()?;

        // 本机快照：用于在导入后恢复本机专属的数据（同步保留表、本机 settings 键、代理运行状态列）
        let local_snapshot = self.snapshot_to_memory()?;

        // 在临时数据库执行导入，确保失败不会污染主库
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建临时数据库文件失败".to_string(),
            source: e,
        })?;
        let temp_path = temp_file.path().to_path_buf();
        let temp_conn =
            Connection::open(&temp_path).map_err(|e| AppError::Database(e.to_string()))?;

        Self::execute_import_sql_restricted(&temp_conn, sql_content)?;
        // Exports from clients before the pricing tombstones (CCS-056) have no
        // model_pricing_deleted_seeds table: keep this device's deletions.
        let import_lacks_seed_tombstones =
            !Self::table_exists(&temp_conn, "model_pricing_deleted_seeds")?;

        // 补齐缺失表/索引并进行基础校验
        Self::create_tables_on_conn(&temp_conn)?;
        Self::apply_schema_migrations_on_conn(&temp_conn)?;
        Self::validate_basic_state(&temp_conn)?;
        Self::ensure_only_tables_and_indexes(&temp_conn)?;
        // Device runtime state (pre-takeover live snapshots, takeover flags)
        // always stays this device's: an export taken during takeover must not
        // bring back stale proxy_live_backup rows or proxy_config.enabled.
        let preserved_tables = match kind {
            TransferKind::Sync => sync_policy::sync_preserve_tables(),
            TransferKind::Backup => sync_policy::BACKUP_RESTORE_PRESERVE_TABLES.to_vec(),
        };
        Self::restore_tables(&local_snapshot, &temp_conn, &preserved_tables)?;
        Self::restore_proxy_config_local_columns(&local_snapshot, &temp_conn)?;
        Self::restore_device_local_settings(&local_snapshot, &temp_conn, kind)?;
        if import_lacks_seed_tombstones {
            Self::keep_local_seed_tombstones(&local_snapshot, &temp_conn)?;
        }

        // 使用 Backup 将临时库原子写回主库
        {
            let mut main_conn = lock_conn!(self.conn);
            let backup = Backup::new(&temp_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        crate::proxy::config_snapshot::invalidate();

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

    fn settings_keys(conn: &Connection) -> Result<Vec<String>, AppError> {
        if !Self::table_exists(conn, "settings")? {
            return Ok(Vec::new());
        }
        let mut stmt = conn
            .prepare("SELECT key FROM settings")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.collect::<Result<_, _>>()
            .map_err(|e| AppError::Database(e.to_string()))
    }

    /// 从（快照）连接中删除本机专属的 settings 键，使其不进入导出文件
    fn strip_device_local_settings(conn: &Connection, kind: TransferKind) -> Result<(), AppError> {
        for key in Self::settings_keys(conn)? {
            if sync_policy::is_device_local_setting(&key, kind) {
                conn.execute("DELETE FROM settings WHERE key = ?1", [&key])
                    .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }
        Ok(())
    }

    /// 导入后恢复本机专属的 settings 键：丢弃导入数据中的同名键，写回本机原值
    fn restore_device_local_settings(
        local: &Connection,
        target: &Connection,
        kind: TransferKind,
    ) -> Result<(), AppError> {
        Self::strip_device_local_settings(target, kind)?;
        for key in Self::settings_keys(local)? {
            if !sync_policy::is_device_local_setting(&key, kind) {
                continue;
            }
            let value: Option<String> = local
                .query_row("SELECT value FROM settings WHERE key = ?1", [&key], |row| {
                    row.get(0)
                })
                .map_err(|e| AppError::Database(e.to_string()))?;
            target
                .execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                    rusqlite::params![key, value],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        Ok(())
    }

    /// Copy this device's deleted-built-in-price tombstones into an imported
    /// database that had none, and drop the matching prices the older client
    /// re-seeded, so deleted built-ins stay deleted (CCS-161).
    fn keep_local_seed_tombstones(local: &Connection, target: &Connection) -> Result<(), AppError> {
        Self::restore_tables(local, target, &["model_pricing_deleted_seeds"])?;
        if Self::table_exists(target, "model_pricing")? {
            target
                .execute(
                    "DELETE FROM model_pricing
                     WHERE model_id IN (SELECT model_id FROM model_pricing_deleted_seeds)",
                    [],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        Ok(())
    }

    /// 同步导入后恢复 proxy_config 中属于本机运行状态的列（接管开关、监听地址/端口）
    fn restore_proxy_config_local_columns(
        local: &Connection,
        target: &Connection,
    ) -> Result<(), AppError> {
        if !Self::table_exists(local, "proxy_config")?
            || !Self::table_exists(target, "proxy_config")?
        {
            return Ok(());
        }
        let local_columns = Self::get_table_columns(local, "proxy_config")?;
        let target_columns = Self::get_table_columns(target, "proxy_config")?;
        if !local_columns.iter().any(|c| c == "app_type")
            || !target_columns.iter().any(|c| c == "app_type")
        {
            return Ok(());
        }
        let columns: Vec<&str> = sync_policy::PROXY_CONFIG_LOCAL_COLUMNS
            .iter()
            .copied()
            .filter(|c| {
                local_columns.iter().any(|l| l == c) && target_columns.iter().any(|t| t == c)
            })
            .collect();
        if columns.is_empty() {
            return Ok(());
        }

        let select = format!(
            "SELECT app_type, {} FROM proxy_config",
            columns
                .iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let update = format!(
            "UPDATE proxy_config SET {} WHERE app_type = ?{}",
            columns
                .iter()
                .enumerate()
                .map(|(i, c)| format!("\"{c}\" = ?{}", i + 1))
                .collect::<Vec<_>>()
                .join(", "),
            columns.len() + 1
        );

        let mut stmt = local
            .prepare(&select)
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(e.to_string()))?;
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(columns.len() + 1);
            for idx in 0..columns.len() {
                values.push(
                    row.get::<_, rusqlite::types::Value>(idx + 1)
                        .map_err(|e| AppError::Database(e.to_string()))?,
                );
            }
            values.push(
                row.get::<_, rusqlite::types::Value>(0)
                    .map_err(|e| AppError::Database(e.to_string()))?,
            );
            target
                .execute(&update, rusqlite::params_from_iter(values))
                .map_err(|e| AppError::Database(format!("恢复本机代理状态失败: {e}")))?;
        }
        Ok(())
    }

    /// 在受限的授权器下执行导入 SQL。
    ///
    /// CC Switch 导出文件只包含 PRAGMA foreign_keys/user_version、事务、CREATE TABLE/INDEX、
    /// INSERT（以及兼容用的 DELETE）。其余语句——ATTACH/DETACH（含 VACUUM INTO 的内部附加）、
    /// CREATE TRIGGER/VIEW、虚表、函数调用等——一律拒绝，避免借导入文件在磁盘上写文件，
    /// 或把触发器/视图带进主库。
    fn execute_import_sql_restricted(conn: &Connection, sql: &str) -> Result<(), AppError> {
        conn.authorizer(Some(import_authorizer));
        let result = conn.execute_batch(sql);
        conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);

        result.map_err(|e| {
            let msg = e.to_string();
            if msg.contains("not authorized") || msg.contains("prohibited") {
                AppError::localized(
                    "backup.sql.forbidden_statement",
                    format!("SQL 备份包含不允许的语句，已拒绝导入: {msg}"),
                    format!("The SQL backup contains a statement that is not allowed, so it was rejected: {msg}"),
                )
            } else {
                AppError::Database(format!("执行 SQL 导入失败: {msg}"))
            }
        })
    }

    /// 导入后的结构校验：只允许表和索引（拒绝触发器与视图）
    fn ensure_only_tables_and_indexes(conn: &Connection) -> Result<(), AppError> {
        let unexpected: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT type || ' ' || name FROM sqlite_master
                     WHERE type NOT IN ('table', 'index') ORDER BY name",
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| AppError::Database(e.to_string()))?;
            rows.collect::<Result<_, _>>()
                .map_err(|e| AppError::Database(e.to_string()))?
        };
        if unexpected.is_empty() {
            return Ok(());
        }
        let list = unexpected.join(", ");
        Err(AppError::localized(
            "backup.sql.forbidden_schema_object",
            format!("SQL 备份包含不允许的数据库对象（{list}），已拒绝导入。"),
            format!("The SQL backup contains database objects that are not allowed ({list}), so it was rejected."),
        ))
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

    fn restore_tables(
        source_conn: &Connection,
        target_conn: &Connection,
        tables: &[&str],
    ) -> Result<(), AppError> {
        for table in tables {
            if !Self::table_exists(source_conn, table)? || !Self::table_exists(target_conn, table)?
            {
                continue;
            }

            let columns = Self::get_table_columns(source_conn, table)?;
            if columns.is_empty() {
                continue;
            }

            target_conn
                .execute(&format!("DELETE FROM \"{table}\""), [])
                .map_err(|e| AppError::Database(format!("清空表 {table} 失败: {e}")))?;

            let placeholders = (1..=columns.len())
                .map(|idx| format!("?{idx}"))
                .collect::<Vec<_>>()
                .join(", ");
            let cols = columns
                .iter()
                .map(|column| format!("\"{column}\""))
                .collect::<Vec<_>>()
                .join(", ");
            let insert_sql = format!("INSERT INTO \"{table}\" ({cols}) VALUES ({placeholders})");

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

                target_conn
                    .execute(&insert_sql, rusqlite::params_from_iter(values.iter()))
                    .map_err(|e| AppError::Database(format!("恢复表 {table} 数据失败: {e}")))?;
            }
        }

        Ok(())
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
        match self.rollup_and_prune(30) {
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
    pub fn backup_database_file(&self) -> Result<Option<PathBuf>, AppError> {
        self.backup_database_file_keeping(&[])
    }

    /// 同 [`Self::backup_database_file`]，但轮转时绝不删除 `keep` 中的文件
    /// （例如正在被恢复的备份）。
    fn backup_database_file_keeping(&self, keep: &[&Path]) -> Result<Option<PathBuf>, AppError> {
        let db_path = get_app_config_dir().join("cc-switch.db");
        if !db_path.exists() {
            return Ok(None);
        }

        let backup_dir = db_path
            .parent()
            .ok_or_else(|| AppError::Config("无效的数据库路径".to_string()))?
            .join("backups");

        fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;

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
            // 备份含 API 密钥：以 0600 预先创建，SQLite 沿用该权限
            crate::config::ensure_private_file(&backup_path)?;
            let result = (|| -> Result<(), AppError> {
                let mut dest_conn = Connection::open(&backup_path)
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let backup = Backup::new(&conn, &mut dest_conn)
                    .map_err(|e| AppError::Database(e.to_string()))?;
                backup
                    .step(-1)
                    .map_err(|e| AppError::Database(e.to_string()))?;
                drop(backup);
                // The copy inherits WAL mode from the live database; store it as
                // a self-contained rollback-journal file so it can be opened
                // read-only (restore validation) without -wal/-shm files.
                dest_conn
                    .query_row("PRAGMA journal_mode = DELETE;", [], |_| Ok(()))
                    .map_err(|e| AppError::Database(e.to_string()))?;
                Ok(())
            })();
            if let Err(e) = result {
                let _ = fs::remove_file(&backup_path);
                return Err(e);
            }
        }

        Self::cleanup_db_backups(&backup_dir, keep)?;
        Ok(Some(backup_path))
    }

    /// 是否为自动生成的备份文件名：`db_backup_YYYYMMDD_HHMMSS[_N].db`。
    /// 只有这类文件参与轮转；用户重命名过的备份被视为“已固定”，永不自动删除。
    fn is_auto_generated_backup_name(name: &str) -> bool {
        let Some(stem) = name
            .strip_prefix("db_backup_")
            .and_then(|rest| rest.strip_suffix(".db"))
        else {
            return false;
        };
        let mut parts = stem.split('_');
        let date = parts.next().unwrap_or_default();
        let time = parts.next().unwrap_or_default();
        let counter = parts.next();
        let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        date.len() == 8
            && all_digits(date)
            && time.len() == 6
            && all_digits(time)
            && counter.is_none_or(all_digits)
            && parts.next().is_none()
    }

    /// 清理旧的自动备份，保留最新的 N 个；`keep` 中的文件与重命名过的备份不会被删除。
    fn cleanup_db_backups(dir: &Path, keep: &[&Path]) -> Result<(), AppError> {
        let retain = crate::settings::effective_backup_retain_count();
        let entries = match fs::read_dir(dir) {
            Ok(iter) => iter
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .is_some_and(Self::is_auto_generated_backup_name)
                })
                .filter(|entry| {
                    let path = entry.path();
                    !keep.contains(&path.as_path())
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
            if let Err(err) = fs::remove_file(entry.path()) {
                log::warn!("删除旧数据库备份失败 {}: {}", entry.path().display(), err);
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

    /// 导出数据库为 SQL 文本
    pub(super) fn dump_sql(conn: &Connection, skip_tables: &[&str]) -> Result<String, AppError> {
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
                 WHERE sql NOT NULL AND type IN ('table','index')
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
        if !filename.ends_with(".db") {
            return Err(AppError::InvalidInput(
                "Invalid backup filename".to_string(),
            ));
        }

        let backup_dir = get_app_config_dir().join("backups");
        // Security: the name must stay inside the backups directory (CCS-210)
        let backup_path = existing_backup_path(&backup_dir, filename)?;

        match fs::metadata(&backup_path) {
            Ok(meta) if meta.is_file() => {
                if meta.len() == 0 {
                    return Err(AppError::InvalidInput(format!(
                        "Backup file is empty: {filename}"
                    )));
                }
            }
            _ => {
                return Err(AppError::InvalidInput(format!(
                    "Backup file not found: {filename}"
                )));
            }
        }

        // 恢复期间（含 create_tables 的 seed 写入）不触发 WebDAV/S3 自动上传
        let _webdav_suppression =
            crate::services::webdav_auto_sync::AutoSyncSuppressionGuard::new();
        let _s3_suppression = crate::services::s3_auto_sync::AutoSyncSuppressionGuard::new();

        // Step 1: 以只读方式打开备份，复制到临时库并在临时库上完成校验与迁移。
        // 任何失败都发生在改动主库与创建安全备份之前。
        let (_staged_file, staged_conn) = Self::stage_backup_for_restore(&backup_path)?;

        // Step 1b: 保留本机运行状态（接管前的 live 快照、代理接管开关/监听地址、本机凭据），
        // 与 SQL 导入一致。否则备份里的旧 proxy_live_backup 会在下次启动时被崩溃恢复
        // 写回 live 配置；换成备份中的旧代理调用方 token（或缺失后重新生成）会让所有
        // 经代理的请求 401（CCS-131）。
        {
            let local_snapshot = self.snapshot_to_memory()?;
            Self::restore_tables(
                &local_snapshot,
                &staged_conn,
                sync_policy::BACKUP_RESTORE_PRESERVE_TABLES,
            )?;
            Self::restore_proxy_config_local_columns(&local_snapshot, &staged_conn)?;
            Self::restore_device_local_settings(
                &local_snapshot,
                &staged_conn,
                TransferKind::Backup,
            )?;
        }

        // Step 2: 创建当前数据库的安全备份；轮转时保留恢复源
        let safety_backup = self.backup_database_file_keeping(&[backup_path.as_path()])?;
        let safety_id = safety_backup
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        // Step 3: 将已校验的临时库整体写回主库
        {
            let mut main_conn = lock_conn!(self.conn);
            let backup = Backup::new(&staged_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        crate::proxy::config_snapshot::invalidate();
        self.ensure_model_pricing_seeded()?;

        log::info!("Database restored from backup: {filename}, safety backup: {safety_id}");
        Ok(safety_id)
    }

    /// 只读打开备份文件，复制到临时数据库，并在其上执行完整性检查、版本检查、
    /// 建表/迁移。返回临时文件（需保持存活）与其连接。
    fn stage_backup_for_restore(
        backup_path: &Path,
    ) -> Result<(NamedTempFile, Connection), AppError> {
        let invalid = |detail: String| {
            AppError::InvalidInput(format!(
                "Backup file is not a valid CC Switch database: {detail}"
            ))
        };

        // 只读且不带 CREATE：源文件不存在时不会被创建，也绝不会被修改
        let source_conn = Connection::open_with_flags(
            backup_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| invalid(e.to_string()))?;

        let quick_check: String = source_conn
            .query_row("PRAGMA quick_check;", [], |row| row.get(0))
            .map_err(|e| invalid(e.to_string()))?;
        if quick_check != "ok" {
            return Err(invalid(quick_check));
        }

        let version = Self::get_user_version(&source_conn)?;
        if version > super::SCHEMA_VERSION {
            return Err(Self::future_schema_version_error(version));
        }

        let staged_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建临时数据库文件失败".to_string(),
            source: e,
        })?;
        let mut staged_conn =
            Connection::open(staged_file.path()).map_err(|e| AppError::Database(e.to_string()))?;
        {
            let backup = Backup::new(&source_conn, &mut staged_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        drop(source_conn);

        // 不做“至少一个供应商或 MCP”的校验：空库或仅含提示词的备份（例如全新安装时
        // 生成的安全备份）同样是合法的恢复目标。
        Self::create_tables_and_migrate_on_conn(&staged_conn)?;

        Ok((staged_file, staged_conn))
    }

    /// Rename a backup file. Returns the new filename.
    pub fn rename_backup(old_filename: &str, new_name: &str) -> Result<String, AppError> {
        if !old_filename.ends_with(".db") {
            return Err(AppError::InvalidInput(
                "Invalid backup filename".to_string(),
            ));
        }
        let backup_dir = get_app_config_dir().join("backups");
        let old_path = existing_backup_path(&backup_dir, old_filename)?;

        // Clean new name
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "New name cannot be empty".to_string(),
            ));
        }

        // Length limit (without .db suffix)
        let name_part = trimmed.strip_suffix(".db").unwrap_or(trimmed);
        if name_part.len() > 100 {
            return Err(AppError::InvalidInput(
                "Name too long (max 100 characters)".to_string(),
            ));
        }

        // The typed name must be a valid file name on every platform, so that a
        // trailing dot or space is refused too, not only path separators (CCS-210)
        if !is_portable_backup_file_name(name_part) {
            return Err(invalid_backup_file_name());
        }

        let new_filename = format!("{name_part}.db");

        // 自动备份命名格式的文件会参与轮转；重命名为该格式会让“固定”的备份被自动删除
        if Self::is_auto_generated_backup_name(&new_filename) {
            return Err(AppError::InvalidInput(
                "New name must not match the automatic backup pattern (db_backup_YYYYMMDD_HHMMSS)"
                    .to_string(),
            ));
        }

        let new_path = new_backup_path(&backup_dir, &new_filename)?;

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
        if !filename.ends_with(".db") {
            return Err(AppError::InvalidInput(
                "Invalid backup filename".to_string(),
            ));
        }

        let backup_path = existing_backup_path(&get_app_config_dir().join("backups"), filename)?;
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

/// Characters refused in new backup names on every platform. Windows does not
/// allow them in file names, and `:` also selects a drive (`C:old` escapes the
/// backups directory) or an NTFS alternate data stream (CCS-210).
const BACKUP_NAME_FORBIDDEN_CHARS: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Device names that Windows reserves in every directory, with or without an
/// extension: `CON`, `nul.db`, `COM1.backup.db`.
fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    // COM0-COM9 and LPT0-LPT9, plus the superscript digits ¹ ² ³
    ["COM", "LPT"].iter().any(|device| {
        stem.strip_prefix(device).is_some_and(|number| {
            let mut digit = number.chars();
            matches!(
                (digit.next(), digit.next()),
                (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None)
            )
        })
    })
}

/// Whether `name` names a file directly inside a directory: a single normal
/// path component without `/`, `\`, `..` or control characters, and without a
/// drive prefix such as `C:` (drive-relative on Windows, so refused everywhere).
fn is_single_file_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let single_normal_component = matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    );
    let mut chars = name.chars();
    let drive_prefix = matches!(
        (chars.next(), chars.next()),
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic()
    );
    single_normal_component
        && !drive_prefix
        && !name.contains("..")
        && !name
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '\\')
}

/// Whether `name` is a valid backup file name on every platform: a single file
/// name (see [`is_single_file_name`]) without [`BACKUP_NAME_FORBIDDEN_CHARS`],
/// without a trailing dot or space (Windows drops them) and not a reserved
/// Windows device name. New names must pass this everywhere, so a backup keeps
/// working when the data moves to another platform.
fn is_portable_backup_file_name(name: &str) -> bool {
    is_single_file_name(name)
        && !name.contains(BACKUP_NAME_FORBIDDEN_CHARS)
        && !name.ends_with(['.', ' '])
        && !is_windows_reserved_name(name)
}

/// Localized error for a refused backup name; it lists the characters that are
/// not allowed.
fn invalid_backup_file_name() -> AppError {
    let chars = BACKUP_NAME_FORBIDDEN_CHARS
        .iter()
        .map(char::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    AppError::localized_with_params(
        "settings.backupManager.invalidFileName",
        format!(
            "备份名称无效：不能包含 {chars}、控制字符或“..”，不能以点或空格结尾，也不能是 CON、NUL、COM1 等 Windows 保留名称。"
        ),
        format!(
            "Invalid backup name: it must not contain {chars}, control characters or \"..\", end with a dot or space, or be a name Windows reserves such as CON, NUL or COM1."
        ),
        vec![("chars", chars)],
    )
}

/// Path of the existing backup `filename` inside `backup_dir` (CCS-210). Any
/// name [`Database::list_backups`] shows can be restored, renamed or deleted,
/// also one from before the rules for new names (`before 12:30.db`, or
/// `C:x.db` on Unix), but it must be a single path component naming an entry
/// of the directory, so it cannot point anywhere else: a drive-relative name,
/// `..` or an NTFS stream (`x.db:s`) is no entry there.
fn existing_backup_path(backup_dir: &Path, filename: &str) -> Result<PathBuf, AppError> {
    let mut components = Path::new(filename).components();
    if !matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    ) {
        return Err(invalid_backup_file_name());
    }
    let listed = fs::read_dir(backup_dir).is_ok_and(|entries| {
        entries
            .filter_map(Result::ok)
            .any(|entry| entry.file_name() == std::ffi::OsStr::new(filename))
    });
    let path = backup_dir.join(filename);
    if !listed || path.parent() != Some(backup_dir) {
        return Err(AppError::InvalidInput(format!(
            "Backup file not found: {filename}"
        )));
    }
    Ok(path)
}

/// Path for the new backup name `filename` inside `backup_dir`: it must be a
/// valid backup file name on every platform ([`is_portable_backup_file_name`]).
fn new_backup_path(backup_dir: &Path, filename: &str) -> Result<PathBuf, AppError> {
    if !is_portable_backup_file_name(filename) {
        return Err(invalid_backup_file_name());
    }
    let path = backup_dir.join(filename);
    // `join` replaces the whole path for an absolute or drive-relative name;
    // the check above already refuses those, this keeps it that way.
    if path.parent() != Some(backup_dir) {
        return Err(invalid_backup_file_name());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::Database;
    use crate::error::AppError;
    use crate::settings::{update_settings, AppSettings};
    use serial_test::serial;

    fn pricing_ids(db: &Database) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT model_id FROM model_pricing").unwrap();
        stmt.query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// CCS-161: a sync export from a client without the tombstone table must not
    /// bring back built-in prices this device deleted.
    #[test]
    #[serial]
    fn sync_import_without_tombstone_table_keeps_local_deletions() -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let remote_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute("DROP TABLE model_pricing_deleted_seeds", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}')",
                [],
            )?;
        }
        let remote_sql = remote_db.export_sql_string_for_sync()?;
        assert!(!remote_sql.contains("model_pricing_deleted_seeds"));

        let local_db = Database::memory()?;
        local_db.delete_model_pricing("deepseek-v4-pro")?;
        assert!(!pricing_ids(&local_db).contains(&"deepseek-v4-pro".to_string()));

        local_db.import_sql_string_for_sync(&remote_sql)?;
        local_db.ensure_model_pricing_seeded()?;

        assert!(
            !pricing_ids(&local_db).contains(&"deepseek-v4-pro".to_string()),
            "deleted built-in must stay deleted after importing an old export"
        );
        let tombstoned: i64 = {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.query_row(
                "SELECT COUNT(*) FROM model_pricing_deleted_seeds WHERE model_id = 'deepseek-v4-pro'",
                [],
                |row| row.get(0),
            )?
        };
        assert_eq!(tombstoned, 1);
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_preserves_local_only_tables() -> Result<(), AppError> {
        // import 会在真实 HOME 下的主库存在时创建安全备份：隔离到临时 HOME
        let _home = crate::test_support::TestHome::new();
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

        {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute(
                "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
                 VALUES ('/local/session.jsonl', 123, 42, 456)",
                [],
            )?;
        }

        local_db.import_sql_string_for_sync(&remote_sql)?;

        let session_state: (String, i64, i64, i64) = {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.query_row(
                "SELECT file_path, last_modified, last_line_offset, last_synced_at FROM session_log_sync",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?
        };
        assert_eq!(
            session_state,
            ("/local/session.jsonl".to_string(), 123, 42, 456),
            "local session_log_sync rows must survive sync import unchanged"
        );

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

    #[test]
    #[serial]
    fn periodic_maintenance_runs_even_when_auto_backup_disabled() -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();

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

        Ok(())
    }

    // ===== restore / rotation (CCS-009) =====

    use crate::provider::Provider;
    use crate::test_support::TestHome;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    fn set_retain(retain: u32) {
        update_settings(AppSettings {
            backup_retain_count: Some(retain),
            ..AppSettings::default()
        })
        .expect("set retain count");
    }

    fn backups_dir() -> PathBuf {
        crate::config::get_app_config_dir().join("backups")
    }

    fn list_backup_files() -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(backups_dir())
            .map(|iter| {
                iter.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn save_provider(db: &Database, id: &str) {
        let provider = Provider::with_id(
            id.to_string(),
            format!("Provider {id}"),
            serde_json::json!({ "env": { "ANTHROPIC_AUTH_TOKEN": format!("key-{id}") } }),
            None,
        );
        db.save_provider("claude", &provider)
            .expect("save provider");
    }

    fn provider_ids(db: &Database) -> Vec<String> {
        let conn = db.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn
            .prepare("SELECT id FROM providers ORDER BY id")
            .expect("prepare");
        let ids = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query")
            .map(|r| r.expect("row"))
            .collect();
        ids
    }

    fn set_mtime(path: &Path, secs_ago: u64) {
        let file = fs::File::options()
            .write(true)
            .open(path)
            .expect("open for mtime");
        file.set_modified(SystemTime::now() - Duration::from_secs(secs_ago))
            .expect("set mtime");
    }

    /// 生成 `count` 个自动备份；每个备份创建后立即设置一个严格递增的 mtime
    /// （越早创建越旧），使轮转顺序确定。
    fn make_backups(db: &Database, count: usize) -> Vec<PathBuf> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SECS_AGO: AtomicU64 = AtomicU64::new(500_000);
        let mut paths = Vec::new();
        for _ in 0..count {
            let path = db
                .backup_database_file()
                .expect("backup")
                .expect("main db exists");
            set_mtime(&path, SECS_AGO.fetch_sub(10, Ordering::SeqCst));
            paths.push(path);
        }
        paths
    }

    #[test]
    #[serial]
    fn restore_from_backup_keeps_local_proxy_caller_token() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        let token_a = crate::proxy::caller_auth::get_or_create_token(&db).expect("token A");
        save_provider(&db, "p");
        let backup = make_backups(&db, 1).remove(0);
        // 模拟 CCS-023 之前的备份：没有 token 行
        {
            let conn = rusqlite::Connection::open(&backup).expect("open backup");
            conn.execute("DELETE FROM settings WHERE key = 'proxy_caller_token'", [])
                .expect("delete token");
        }

        let filename = backup.file_name().unwrap().to_string_lossy().to_string();
        db.restore_from_backup(&filename).expect("restore");

        assert_eq!(
            db.get_setting("proxy_caller_token").unwrap().as_deref(),
            Some(token_a.as_str())
        );
        // access_guard 比对的就是 get_or_create_token 的结果
        assert_eq!(
            crate::proxy::caller_auth::get_or_create_token(&db).unwrap(),
            token_a
        );

        // 备份里是另一个旧 token 时同样保留本机值
        {
            let conn = rusqlite::Connection::open(&backup).expect("open backup");
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('proxy_caller_token', 'PROXY_MANAGED_old')",
                [],
            )
            .expect("set old token");
        }
        db.restore_from_backup(&filename).expect("restore again");
        assert_eq!(
            db.get_setting("proxy_caller_token").unwrap().as_deref(),
            Some(token_a.as_str())
        );
        update_settings(AppSettings::default()).expect("reset settings");
    }

    fn restore_oldest_with_retain(retain: u32) {
        let _home = TestHome::new();
        set_retain(retain);
        let db = Database::init().expect("init file db");

        // 最旧的备份只包含 provider "old"
        save_provider(&db, "old");
        let mut backups = make_backups(&db, 1);
        // 之后新增 provider "new"，再把目录补满到 retain 个备份
        save_provider(&db, "new");
        let more = make_backups(&db, retain as usize - 1);
        backups.extend(more);
        assert_eq!(list_backup_files().len(), retain as usize);

        let source = backups[0].clone();
        let filename = source.file_name().unwrap().to_string_lossy().to_string();
        db.restore_from_backup(&filename).expect("restore oldest");

        assert_eq!(provider_ids(&db), vec!["old".to_string()]);
        assert!(source.exists(), "restore source must survive rotation");
        let meta = fs::metadata(&source).expect("source metadata");
        assert!(meta.len() > 0, "restore source must not be truncated");
        update_settings(AppSettings::default()).expect("reset settings");
    }

    #[cfg(unix)]
    #[test]
    #[serial]
    fn new_database_and_backups_are_private() {
        use std::os::unix::fs::PermissionsExt;
        crate::config::set_umask_022_for_tests();
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        save_provider(&db, "secret");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;

        let db_path = crate::config::get_app_config_dir().join("cc-switch.db");
        assert_eq!(mode(&db_path), 0o600);

        let backup = db
            .backup_database_file()
            .expect("backup")
            .expect("backup path");
        assert_eq!(mode(&backup), 0o600);

        let export = crate::config::get_app_config_dir().join("export.sql");
        db.export_sql(&export).expect("export sql");
        assert_eq!(mode(&export), 0o600);
    }

    #[test]
    #[serial]
    fn restore_oldest_backup_with_retain_one_keeps_source_and_data() {
        restore_oldest_with_retain(1);
    }

    #[test]
    #[serial]
    fn restore_oldest_backup_with_retain_ten_keeps_source_and_data() {
        restore_oldest_with_retain(10);
    }

    #[test]
    #[serial]
    fn restore_rejects_missing_empty_and_non_sqlite_files_without_side_effects() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        save_provider(&db, "keep");
        fs::create_dir_all(backups_dir()).expect("create backups dir");

        fs::write(backups_dir().join("empty.db"), b"").expect("write empty");
        fs::write(
            backups_dir().join("garbage.db"),
            b"this is not sqlite at all, sorry",
        )
        .expect("write garbage");
        let before = list_backup_files();

        for name in ["missing.db", "empty.db", "garbage.db"] {
            let err = db
                .restore_from_backup(name)
                .expect_err("invalid backup must be rejected");
            assert!(
                matches!(err, AppError::InvalidInput(_)),
                "{name}: unexpected error {err:?}"
            );
            assert_eq!(provider_ids(&db), vec!["keep".to_string()], "{name}");
            assert_eq!(list_backup_files(), before, "{name}: no new files");
        }
        assert!(!backups_dir().join("missing.db").exists());
        assert_eq!(
            fs::metadata(backups_dir().join("empty.db")).unwrap().len(),
            0,
            "empty source must not be modified"
        );
    }

    #[test]
    #[serial]
    fn restore_rejects_newer_schema_backup_and_leaves_main_unchanged() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        save_provider(&db, "keep");
        let backup = make_backups(&db, 1).remove(0);
        {
            let conn = rusqlite::Connection::open(&backup).expect("open backup");
            Database::set_user_version(&conn, super::super::SCHEMA_VERSION + 1)
                .expect("bump version");
            conn.execute("DELETE FROM providers", []).expect("clear");
        }
        let before = list_backup_files();
        let filename = backup.file_name().unwrap().to_string_lossy().to_string();

        db.restore_from_backup(&filename)
            .expect_err("newer backup must be rejected");

        assert_eq!(provider_ids(&db), vec!["keep".to_string()]);
        let conn = db.conn.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            Database::get_user_version(&conn).unwrap(),
            super::super::SCHEMA_VERSION
        );
        drop(conn);
        assert_eq!(list_backup_files(), before);
    }

    #[test]
    #[serial]
    fn renamed_backups_are_never_rotated() {
        let _home = TestHome::new();
        set_retain(2);
        let db = Database::init().expect("init file db");
        save_provider(&db, "p");

        let first = make_backups(&db, 1).remove(0);
        let first_name = first.file_name().unwrap().to_string_lossy().to_string();
        let pinned = Database::rename_backup(&first_name, "my pinned backup").expect("rename");
        // 重命名保留旧 mtime：让它看起来是最旧的文件
        set_mtime(&backups_dir().join(&pinned), 10_000_000);

        make_backups(&db, 5);

        let files = list_backup_files();
        assert!(files.contains(&pinned), "pinned backup deleted: {files:?}");
        let auto_count = files
            .iter()
            .filter(|f| Database::is_auto_generated_backup_name(f))
            .count();
        assert_eq!(auto_count, 2, "auto backups rotate to retain: {files:?}");
        update_settings(AppSettings::default()).expect("reset settings");
    }

    #[test]
    #[serial]
    fn restore_accepts_empty_and_prompt_only_backups() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");

        // 全新安装：没有任何供应商/MCP 时生成的安全备份
        let empty_backup = make_backups(&db, 1).remove(0);

        // 仅包含提示词的备份
        let prompt = crate::prompt::Prompt {
            id: "p1".to_string(),
            name: "Prompt".to_string(),
            content: "hello".to_string(),
            description: None,
            enabled: false,
            created_at: None,
            updated_at: None,
        };
        db.save_prompt("claude", &prompt).expect("save prompt");
        let prompt_backup = make_backups(&db, 1).remove(0);

        save_provider(&db, "later");

        let name = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().to_string();
        db.restore_from_backup(&name(&prompt_backup))
            .expect("prompt-only backup must restore");
        assert!(provider_ids(&db).is_empty());
        assert!(db.get_prompts("claude").unwrap().contains_key("p1"));

        db.restore_from_backup(&name(&empty_backup))
            .expect("empty backup must restore");
        assert!(provider_ids(&db).is_empty());
        assert!(db.get_prompts("claude").unwrap().is_empty());
    }

    #[test]
    #[serial]
    fn rename_backup_refuses_auto_generated_names() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        let backup = make_backups(&db, 1).remove(0);
        let filename = backup.file_name().unwrap().to_string_lossy().to_string();

        for bad in [
            "db_backup_20240101_000000",
            "db_backup_20240101_000000.db",
            " db_backup_20240101_000000_2 ",
        ] {
            let err = Database::rename_backup(&filename, bad)
                .expect_err("auto-generated pattern must be refused");
            assert!(matches!(err, AppError::InvalidInput(_)), "{bad}: {err:?}");
        }
        assert!(
            backup.exists(),
            "refused rename must leave the source alone"
        );

        let renamed = Database::rename_backup(&filename, "db_backup_mine").expect("rename");
        assert_eq!(renamed, "db_backup_mine.db");
    }

    fn assert_invalid_backup_name(err: &AppError, name: &str) {
        assert!(
            matches!(
                err,
                AppError::LocalizedWithParams {
                    key: "settings.backupManager.invalidFileName",
                    ..
                }
            ),
            "{name:?}: unexpected error {err:?}"
        );
    }

    /// CCS-210: names that are invalid on Windows, or that would leave the
    /// backups directory there, are refused on every platform.
    #[test]
    #[serial]
    fn rename_backup_refuses_names_windows_cannot_use() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        let backup = make_backups(&db, 1).remove(0);
        let filename = backup.file_name().unwrap().to_string_lossy().to_string();
        let before = list_backup_files();

        for bad in [
            "C:old",
            "a:b",
            "CON",
            "x?y",
            "name.",
            "name .db",
            "con.db",
            "Nul",
            "aux.old",
            "COM1",
            "lpt9",
            "COM\u{b9}",
            "a<b",
            "a>b",
            "a\"b",
            "a|b",
            "a*b",
            "tab\tname",
            "a..b",
        ] {
            let err = Database::rename_backup(&filename, bad).expect_err(bad);
            assert_invalid_backup_name(&err, bad);
            assert_eq!(list_backup_files(), before, "{bad:?}: nothing renamed");
        }

        // Spaces, CJK and names that only start like a device name stay valid.
        let renamed = Database::rename_backup(&filename, "升级前 备份 v2").expect("CJK name");
        assert_eq!(renamed, "升级前 备份 v2.db");
        let renamed = Database::rename_backup(&renamed, " バックアップ console ").expect("rename");
        assert_eq!(renamed, "バックアップ console.db");
        let renamed = Database::rename_backup(&renamed, "COM10 notes").expect("rename");
        assert!(backups_dir().join(&renamed).is_file());
        Database::delete_backup(&renamed).expect("delete");
        assert!(!backups_dir().join(&renamed).exists());
    }

    /// CCS-210: `C:x.db` is relative to drive C's current directory on Windows,
    /// so delete, restore and rename refuse such names unless one is an entry
    /// of the backups directory, which only happens on Unix (follow-up).
    #[test]
    #[serial]
    fn backup_names_that_are_no_entry_of_the_backups_dir_are_refused() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        save_provider(&db, "keep");
        make_backups(&db, 1);
        let before = list_backup_files();

        for name in [
            "C:x.db",
            "d:backup.db",
            "C:..\\x.db",
            "../x.db",
            "nested/x.db",
        ] {
            assert!(Database::delete_backup(name).is_err(), "{name}");
            assert!(db.restore_from_backup(name).is_err(), "{name}");
            assert!(Database::rename_backup(name, "renamed").is_err(), "{name}");
            assert_eq!(list_backup_files(), before, "{name}: no file touched");
            assert_eq!(provider_ids(&db), vec!["keep".to_string()], "{name}");
        }
        for name in ["../x.db", "nested/x.db"] {
            let err = Database::delete_backup(name).expect_err(name);
            assert_invalid_backup_name(&err, name);
        }
    }

    /// CCS-210 follow-up: every name `list_backups` shows stays usable, also
    /// Unix names the rules for new names refuse (`C:x.db`, `a..b.db`).
    #[cfg(unix)]
    #[test]
    #[serial]
    fn listed_unix_backup_names_can_be_restored_renamed_and_deleted() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        let backup = make_backups(&db, 1).remove(0);
        for name in ["C:x.db", "a..b.db", "tab\tname.db"] {
            fs::copy(&backup, backups_dir().join(name)).expect("copy");
            assert!(
                Database::list_backups()
                    .unwrap()
                    .iter()
                    .any(|entry| entry.filename == name),
                "{name:?} is listed"
            );
            db.restore_from_backup(name).expect(name);
            let renamed = Database::rename_backup(name, "legacy").expect(name);
            assert!(!backups_dir().join(name).exists(), "{name:?}");
            Database::delete_backup(&renamed).expect(name);
            fs::copy(&backup, backups_dir().join(name)).expect("copy");
            Database::delete_backup(name).expect(name);
            assert!(!backups_dir().join(name).exists(), "{name:?}");
        }
    }

    /// Backups renamed before CCS-210 may contain ':' on Unix (`before 12:30`);
    /// they can still be restored, renamed to a valid name and deleted.
    #[cfg(unix)]
    #[test]
    #[serial]
    fn existing_unix_backup_names_with_colons_stay_usable() {
        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        let backup = make_backups(&db, 1).remove(0);
        fs::copy(&backup, backups_dir().join("before 12:30.db")).expect("copy");

        db.restore_from_backup("before 12:30.db")
            .expect("restore legacy name");
        let err = Database::rename_backup("before 12:30.db", "after 12:30").expect_err("new name");
        assert_invalid_backup_name(&err, "after 12:30");
        let renamed =
            Database::rename_backup("before 12:30.db", "before 12-30").expect("rename legacy name");
        Database::delete_backup(&renamed).expect("delete");
        assert!(!backups_dir().join("before 12:30.db").exists());
        assert!(!backups_dir().join(&renamed).exists());
    }

    #[test]
    fn auto_generated_backup_name_detection() {
        assert!(Database::is_auto_generated_backup_name(
            "db_backup_20250101_120000.db"
        ));
        assert!(Database::is_auto_generated_backup_name(
            "db_backup_20250101_120000_3.db"
        ));
        assert!(!Database::is_auto_generated_backup_name(
            "db_backup_mine.db"
        ));
        assert!(!Database::is_auto_generated_backup_name("pinned.db"));
        assert!(!Database::is_auto_generated_backup_name(
            "db_backup_20250101_120000.sql"
        ));
    }

    #[test]
    #[serial]
    fn restore_does_not_enqueue_auto_sync_uploads() {
        use crate::services::{s3_auto_sync, webdav_auto_sync};
        let read = || {
            (
                webdav_auto_sync::ACCEPTED_CHANGE_SIGNALS.with(|c| c.get()),
                s3_auto_sync::ACCEPTED_CHANGE_SIGNALS.with(|c| c.get()),
            )
        };

        let _home = TestHome::new();
        update_settings(AppSettings::default()).expect("reset settings");
        let db = Database::init().expect("init file db");
        save_provider(&db, "p");
        let backup = make_backups(&db, 1).remove(0);
        // 让恢复过程中的 create_tables 有需要 seed 的内容
        {
            let conn = rusqlite::Connection::open(&backup).expect("open backup");
            conn.execute("DELETE FROM proxy_config", []).expect("clear");
        }

        // 探针自检：普通写入会产生信号
        let start = read();
        save_provider(&db, "q");
        let after_write = read();
        assert!(after_write.0 > start.0 && after_write.1 > start.1);

        let filename = backup.file_name().unwrap().to_string_lossy().to_string();
        db.restore_from_backup(&filename).expect("restore");
        assert_eq!(read(), after_write, "restore must not signal auto-sync");
    }

    fn malicious_import(extra: &str) -> Result<String, AppError> {
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p1', 'claude', 'P1', '{}', '{}')",
                [],
            )?;
        }
        let sql = source.export_sql_string()?;
        let commit = sql.rfind("COMMIT;").expect("commit");
        Ok(format!("{}{extra}\n{}", &sql[..commit], &sql[commit..]))
    }

    fn assert_rejected_and_unchanged(db: &Database, sql: &str) -> AppError {
        let before = db.export_sql_string().expect("export before");
        let err = db
            .import_sql_string(sql)
            .expect_err("malicious SQL must be rejected");
        let after = db.export_sql_string().expect("export after");
        // 忽略导出头中的时间戳行
        let strip = |s: &str| {
            s.lines()
                .filter(|l| !l.starts_with("-- 生成时间"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(strip(&before), strip(&after), "main DB must be unchanged");
        err
    }

    fn assert_no_triggers_or_views(db: &Database) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type IN ('trigger', 'view')",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(count, 0);
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_attach_and_vacuum_into_without_creating_files() -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let dir = tempfile::tempdir().expect("tempdir");
        let db = Database::memory().expect("db");

        let attach_target = dir.path().join("attached.db");
        let sql = malicious_import(&format!(
            "ATTACH DATABASE '{}' AS evil;\nCREATE TABLE evil.loot(x);\nINSERT INTO evil.loot VALUES ('pwned');",
            attach_target.display()
        ))?;
        let err = assert_rejected_and_unchanged(&db, &sql);
        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "backup.sql.forbidden_statement",
                    ..
                }
            ),
            "{err}"
        );
        assert!(!attach_target.exists(), "ATTACH must not create a file");

        let vacuum_target = dir.path().join("vacuumed.db");
        let sql = malicious_import(&format!(
            "COMMIT;\nVACUUM INTO '{}';\nBEGIN;",
            vacuum_target.display()
        ))?;
        assert_rejected_and_unchanged(&db, &sql);
        assert!(
            !vacuum_target.exists(),
            "VACUUM INTO must not create a file"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_triggers_and_views() -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let db = Database::memory().expect("db");

        for extra in [
            "CREATE TRIGGER evil AFTER UPDATE ON providers BEGIN UPDATE providers SET name = 'x'; END;",
            "CREATE TEMP TRIGGER evil AFTER INSERT ON providers BEGIN SELECT 1; END;",
            "CREATE VIEW evil AS SELECT * FROM providers;",
            "SELECT load_extension('/tmp/evil.so');",
            "PRAGMA writable_schema = ON;",
            "UPDATE providers SET name = 'x';",
        ] {
            let err = assert_rejected_and_unchanged(&db, &malicious_import(extra)?);
            assert!(
                matches!(err, AppError::Localized { key: "backup.sql.forbidden_statement", .. }),
                "{extra}: {err}"
            );
            assert_no_triggers_or_views(&db)?;
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn import_of_current_export_still_works_and_dump_has_no_triggers() -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let source = Database::memory().expect("db");
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p1', 'claude', 'P1', '{}', '{}')",
                [],
            )?;
            // 即使源库里存在触发器/视图，导出也不应包含它们
            conn.execute_batch(
                "CREATE TRIGGER t AFTER UPDATE ON providers BEGIN SELECT 1; END;
                 CREATE VIEW v AS SELECT id FROM providers;",
            )?;
        }
        let full = source.export_sql_string().expect("export");
        let sync = source.export_sql_string_for_sync().expect("export sync");
        for sql in [&full, &sync] {
            assert!(!sql.contains("CREATE TRIGGER"));
            assert!(!sql.contains("CREATE VIEW"));
        }

        let target = Database::memory().expect("db");
        target.import_sql_string(&full).expect("full import");
        target
            .import_sql_string_for_sync(&sync)
            .expect("sync import");
        assert_no_triggers_or_views(&target)?;
        let conn = crate::database::lock_conn!(target.conn);
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM providers WHERE id = 'p1'", [], |r| {
                r.get(0)
            })?;
        assert_eq!(count, 1);
        Ok(())
    }

    fn seed_device_state(
        db: &Database,
        token: &str,
        profile: &str,
        listen_port: i64,
        enabled: i64,
        first_byte_timeout: i64,
        session_offset: i64,
    ) -> Result<(), AppError> {
        db.set_setting("proxy_caller_token", token)?;
        db.set_current_profile_id("claude", Some(profile))?;
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "UPDATE proxy_config SET listen_port = ?1, enabled = ?2, proxy_enabled = ?2,
                 listen_address = ?3, streaming_first_byte_timeout = ?4
             WHERE app_type = 'claude'",
            rusqlite::params![
                listen_port,
                enabled,
                format!("10.0.0.{listen_port}"),
                first_byte_timeout
            ],
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
             VALUES (?1, 1, ?2, 1)",
            rusqlite::params![format!("/device/{profile}/session.jsonl"), session_offset],
        )?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES (?1, 'claude', ?1, '{}', '{}')",
            [format!("provider-{profile}")],
        )?;
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_keeps_device_local_state_and_syncs_tuning() -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let remote = Database::memory()?;
        seed_device_state(
            &remote,
            "PROXY_MANAGED_remote",
            "remote-work",
            1111,
            1,
            33,
            99,
        )?;
        let remote_sql = remote.export_sql_string_for_sync()?;

        // 同步导出不含本机状态
        assert!(!remote_sql.contains("INSERT INTO \"session_log_sync\""));
        assert!(!remote_sql.contains("PROXY_MANAGED_remote"));
        assert!(!remote_sql.contains("current_profile_id_claude"));

        let local = Database::memory()?;
        seed_device_state(
            &local,
            "PROXY_MANAGED_local",
            "local-personal",
            2222,
            0,
            44,
            7,
        )?;
        local.import_sql_string_for_sync(&remote_sql)?;

        assert_eq!(
            local.get_setting("proxy_caller_token")?.as_deref(),
            Some("PROXY_MANAGED_local")
        );
        assert_eq!(
            local.get_current_profile_id("claude")?.as_deref(),
            Some("local-personal")
        );
        let conn = crate::database::lock_conn!(local.conn);
        let (port, enabled, proxy_enabled, address, first_byte): (i64, i64, i64, String, i64) =
            conn.query_row(
                "SELECT listen_port, enabled, proxy_enabled, listen_address, streaming_first_byte_timeout
                 FROM proxy_config WHERE app_type = 'claude'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
        assert_eq!((port, enabled, proxy_enabled), (2222, 0, 0));
        assert_eq!(address, "10.0.0.2222");
        assert_eq!(first_byte, 33, "tuning columns still sync");

        let sessions: Vec<(String, i64)> = conn
            .prepare("SELECT file_path, last_line_offset FROM session_log_sync")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        assert_eq!(
            sessions,
            vec![("/device/local-personal/session.jsonl".to_string(), 7)]
        );
        let remote_provider: i64 = conn.query_row(
            "SELECT COUNT(*) FROM providers WHERE id = 'provider-remote-work'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(remote_provider, 1, "synced data is still imported");
        Ok(())
    }

    #[test]
    #[serial]
    fn sql_backup_never_carries_or_overwrites_the_caller_token() -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let other = Database::memory()?;
        seed_device_state(&other, "PROXY_MANAGED_other", "other-work", 1111, 1, 33, 99)?;
        let backup_sql = other.export_sql_string()?;
        assert!(!backup_sql.contains("PROXY_MANAGED_other"));
        // 手动备份仍然包含当前项目等本机状态（完整恢复）
        assert!(backup_sql.contains("current_profile_id_claude"));

        let local = Database::memory()?;
        seed_device_state(
            &local,
            "PROXY_MANAGED_local",
            "local-personal",
            2222,
            0,
            44,
            7,
        )?;
        // 即使导入文件里带了 token（例如旧版本导出），也不会覆盖本机 token
        let crafted = {
            let commit = backup_sql.rfind("COMMIT;").expect("commit");
            format!(
                "{}INSERT OR REPLACE INTO \"settings\" (\"key\", \"value\") VALUES ('proxy_caller_token', 'PROXY_MANAGED_other');\n{}",
                &backup_sql[..commit],
                &backup_sql[commit..]
            )
        };
        local.import_sql_string(&crafted)?;
        assert_eq!(
            local.get_setting("proxy_caller_token")?.as_deref(),
            Some("PROXY_MANAGED_local")
        );
        assert_eq!(
            local.get_current_profile_id("claude")?.as_deref(),
            Some("other-work"),
            "manual restore brings back the backup's current project"
        );
        Ok(())
    }

    /// Append `settings` rows before the final COMMIT, as an export from an older
    /// client that did not strip them would carry them.
    fn with_settings_rows(sql: &str, rows: &[(&str, &str)]) -> String {
        let commit = sql.rfind("COMMIT;").expect("commit");
        let mut crafted = sql[..commit].to_string();
        for (key, value) in rows {
            crafted.push_str(&format!(
                "INSERT OR REPLACE INTO \"settings\" (\"key\", \"value\") VALUES ('{key}', '{value}');\n"
            ));
        }
        crafted.push_str(&sql[commit..]);
        crafted
    }

    /// CCS-202: the in-flight skill migration marker and the Claude Desktop
    /// gateway token describe this device. No export carries them, and every
    /// import keeps this device's values, even when the file has them.
    #[test]
    #[serial]
    fn device_specific_settings_never_travel_between_devices() -> Result<(), AppError> {
        use crate::claude_desktop_config::GATEWAY_TOKEN_SETTING_KEY;
        use crate::services::skill::{SkillService, STORAGE_MIGRATION_MARKER_KEY};

        let _home = crate::test_support::TestHome::new();
        let marker = r#"{"from":"cc_switch","to":"unified","created":["demo"],"moved":["demo"]}"#;
        let remote = Database::memory()?;
        save_provider(&remote, "remote-provider");
        remote.set_setting(GATEWAY_TOKEN_SETTING_KEY, "ccs-remote-token")?;
        remote.set_setting(STORAGE_MIGRATION_MARKER_KEY, marker)?;

        let sync_sql = remote.export_sql_string_for_sync()?;
        let backup_sql = remote.export_sql_string()?;
        for sql in [&sync_sql, &backup_sql] {
            assert!(!sql.contains(GATEWAY_TOKEN_SETTING_KEY));
            assert!(!sql.contains("ccs-remote-token"));
            assert!(!sql.contains(STORAGE_MIGRATION_MARKER_KEY));
        }

        let rows = [
            (GATEWAY_TOKEN_SETTING_KEY, "ccs-remote-token"),
            (STORAGE_MIGRATION_MARKER_KEY, marker),
        ];
        let local = std::sync::Arc::new(Database::memory()?);
        local.set_setting(GATEWAY_TOKEN_SETTING_KEY, "ccs-local-token")?;

        local.import_sql_string_for_sync(&with_settings_rows(&sync_sql, &rows))?;
        assert_eq!(
            local.get_setting(GATEWAY_TOKEN_SETTING_KEY)?.as_deref(),
            Some("ccs-local-token")
        );
        assert_eq!(local.get_setting(STORAGE_MIGRATION_MARKER_KEY)?, None);
        assert!(
            !SkillService::recover_interrupted_storage_migration(&local).expect("recover"),
            "an imported marker would roll back a migration that never ran here"
        );

        local.import_sql_string(&with_settings_rows(&backup_sql, &rows))?;
        assert_eq!(
            local.get_setting(GATEWAY_TOKEN_SETTING_KEY)?.as_deref(),
            Some("ccs-local-token")
        );
        assert_eq!(local.get_setting(STORAGE_MIGRATION_MARKER_KEY)?, None);
        assert!(!SkillService::recover_interrupted_storage_migration(&local).expect("recover"));
        Ok(())
    }
}
