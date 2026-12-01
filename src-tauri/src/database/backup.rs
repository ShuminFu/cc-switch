//! 数据库备份和恢复
//!
//! 提供 SQL 导出/导入和二进制快照备份功能。

use super::{lock_conn, Database};
use crate::config::get_app_config_dir;
use crate::error::AppError;
use chrono::{Local, Utc};
use rusqlite::backup::Backup;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

// i18n-allow: file-format marker, must stay byte-identical
const CC_SWITCH_SQL_EXPORT_HEADER: &str = "-- CC Switch SQLite 导出";

/// Tables whose data rows are skipped when exporting for WebDAV sync.
const SYNC_SKIP_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "provider_health",
    "proxy_live_backup",
    "usage_daily_rollups",
];

/// Tables whose local data is preserved (restored from local snapshot) during WebDAV import.
/// Excludes ephemeral tables like provider_health that can safely rebuild at runtime.
const SYNC_PRESERVE_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "proxy_live_backup",
    "usage_daily_rollups",
];

/// A database backup entry for the UI
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: String, // ISO 8601
}

/// SEC-12: error code of importing an encrypted export without a passphrase.
pub const EXPORT_PASSPHRASE_REQUIRED: &str = "import_export.passphrase_required";
/// SEC-12: error code of importing an encrypted export with a wrong passphrase.
pub const EXPORT_WRONG_PASSPHRASE: &str = "import_export.wrong_passphrase";

impl Database {
    /// 导出为 SQLite 兼容的 SQL 文本（内存字符串，完整导出）
    pub fn export_sql_string(&self) -> Result<String, AppError> {
        // FIX-04: include request logs still queued in the batched writer.
        self.flush_usage_logs();
        let snapshot = self.snapshot_to_memory()?;
        Self::dump_sql(&snapshot, &[])
    }

    /// Export SQL for sync (WebDAV), skipping local-only tables' data
    pub fn export_sql_string_for_sync(&self) -> Result<String, AppError> {
        // FIX-04: include request logs still queued in the batched writer.
        self.flush_usage_logs();
        let snapshot = self.snapshot_to_memory()?;
        // SEC-08: device-local proxy tokens and the bind address never leave this
        // machine. The snapshot is a private copy, so it can be edited freely.
        Self::strip_device_local_state(&snapshot)?;
        Self::dump_sql(&snapshot, SYNC_SKIP_TABLES)
    }

    /// Remove device-local state from a snapshot about to be exported for sync
    /// (SEC-08): proxy access / client tokens, the LAN switch, the bind address.
    fn strip_device_local_state(conn: &Connection) -> Result<(), AppError> {
        if Self::table_exists(conn, "settings")? {
            for key in crate::proxy::access_token::DEVICE_LOCAL_SETTING_KEYS {
                conn.execute("DELETE FROM settings WHERE key = ?1", [key])
                    .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }
        if Self::table_exists(conn, "proxy_config")?
            && Self::has_column(conn, "proxy_config", "listen_address")?
        {
            conn.execute("UPDATE proxy_config SET listen_address = '127.0.0.1'", [])
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        Ok(())
    }

    /// Carry this device's local state from `local` into the staged import (SEC-08):
    /// whatever the snapshot says, the proxy tokens, LAN switch and bind address
    /// stay as they are here.
    fn keep_device_local_state(local: &Connection, staged: &Connection) -> Result<(), AppError> {
        let db_err = |e: rusqlite::Error| AppError::Database(e.to_string());
        if Self::table_exists(local, "settings")? && Self::table_exists(staged, "settings")? {
            for key in crate::proxy::access_token::DEVICE_LOCAL_SETTING_KEYS {
                staged
                    .execute("DELETE FROM settings WHERE key = ?1", [key])
                    .map_err(db_err)?;
                let value: Option<String> = local
                    .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                        r.get(0)
                    })
                    .optional()
                    .map_err(db_err)?;
                if let Some(value) = value {
                    staged
                        .execute(
                            "INSERT INTO settings (key, value) VALUES (?1, ?2)",
                            rusqlite::params![key, value],
                        )
                        .map_err(db_err)?;
                }
            }
        }
        let has_address = |c: &Connection| -> Result<bool, AppError> {
            Ok(Self::table_exists(c, "proxy_config")?
                && Self::has_column(c, "proxy_config", "listen_address")?
                && Self::has_column(c, "proxy_config", "app_type")?)
        };
        if has_address(local)? && has_address(staged)? {
            let rows: Vec<(String, String)> = {
                let mut stmt = local
                    .prepare("SELECT app_type, listen_address FROM proxy_config")
                    .map_err(db_err)?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(db_err)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(db_err)?;
                rows
            };
            // Rows this device has no opinion on fall back to loopback.
            staged
                .execute("UPDATE proxy_config SET listen_address = '127.0.0.1'", [])
                .map_err(db_err)?;
            for (app, address) in rows {
                staged
                    .execute(
                        "UPDATE proxy_config SET listen_address = ?1 WHERE app_type = ?2",
                        rusqlite::params![address, app],
                    )
                    .map_err(db_err)?;
            }
        }
        Ok(())
    }

    /// 导出为 SQLite 兼容的 SQL 文本
    pub fn export_sql(&self, target_path: &Path) -> Result<(), AppError> {
        self.export_sql_with_passphrase(target_path, None)
    }

    /// SEC-12: export, encrypted with `passphrase` when one is given.
    ///
    /// The encrypted file uses the FEAT-02 sync format
    /// (`services::sync_crypto`: Argon2id + XChaCha20-Poly1305, `CCSENC1`
    /// magic), so [`Self::import_sql_with_passphrase`] recognizes it.
    pub fn export_sql_with_passphrase(
        &self,
        target_path: &Path,
        passphrase: Option<&str>,
    ) -> Result<(), AppError> {
        let dump = self.export_sql_string()?;
        let bytes = crate::services::sync_crypto::seal_payload(dump.into_bytes(), passphrase)?;

        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }

        // SEC-12: the export carries resolved API keys.
        crate::config::atomic_write_with(
            target_path,
            &bytes,
            crate::config::NewFileMode::AlwaysPrivate,
        )
    }

    /// 从 SQL 文件导入，返回生成的备份 ID（若无备份则为空字符串）
    pub fn import_sql(&self, source_path: &Path) -> Result<String, AppError> {
        self.import_sql_with_passphrase(source_path, None)
    }

    /// SEC-12: import a plain or passphrase-encrypted export.
    ///
    /// An encrypted file without a passphrase fails with the error code
    /// [`EXPORT_PASSPHRASE_REQUIRED`], a wrong passphrase with
    /// [`EXPORT_WRONG_PASSPHRASE`]; nothing is changed in either case.
    pub fn import_sql_with_passphrase(
        &self,
        source_path: &Path,
        passphrase: Option<&str>,
    ) -> Result<String, AppError> {
        let sql_raw = Self::read_export_file(source_path, passphrase)?;
        let sql_content = sql_raw.trim_start_matches('\u{feff}');
        self.import_sql_string(sql_content)
    }

    /// SEC-12: read an export file, decrypting it when it is encrypted.
    pub(crate) fn read_export_file(
        source_path: &Path,
        passphrase: Option<&str>,
    ) -> Result<String, AppError> {
        if !source_path.exists() {
            return Err(AppError::InvalidInput(crate::tr!(
                "backup.sqlFileNotFound",
                source_path = source_path.display()
            )));
        }
        let bytes = fs::read(source_path).map_err(|e| AppError::io(source_path, e))?;
        let bytes = if crate::services::sync_crypto::is_encrypted(&bytes) {
            let Some(passphrase) = passphrase.filter(|p| !p.is_empty()) else {
                return Err(AppError::localized(
                    EXPORT_PASSPHRASE_REQUIRED,
                    crate::tr!("importExport.passphraseRequired"),
                ));
            };
            crate::services::sync_crypto::decrypt(&bytes, Some(passphrase)).map_err(|_| {
                AppError::localized(
                    EXPORT_WRONG_PASSPHRASE,
                    crate::tr!("importExport.wrongPassphrase"),
                )
            })?
        } else {
            bytes
        };
        String::from_utf8(bytes).map_err(|e| {
            AppError::localized("backup.invalid_utf8", crate::tr!("backup.invalidUtf8", e))
        })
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
        let (_temp_file, temp_conn) = Self::stage_sql_import(sql_content)?;
        if let Some(local_snapshot) = local_snapshot.as_ref() {
            Self::restore_tables(local_snapshot, &temp_conn, preserve_tables)?;
            // SEC-08: sync imports keep this device's tokens and bind address.
            Self::keep_device_local_state(local_snapshot, &temp_conn)?;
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
        // FIX-04: the backup API bypasses the update hook.
        self.bump_routing_generation();
        // SEC-08: refresh the in-memory install token from the (preserved) row.
        if let Err(e) = crate::proxy::access_token::init(self) {
            log::warn!("reloading the proxy access token after import failed: {e}");
        }
        // FEAT-01: imported snapshots carry credentials inline; move them to
        // the vault.
        if let Err(e) = self.seal_all_secrets() {
            log::warn!("导入后迁移密钥到密钥库失败: {e}");
        }

        let backup_id = backup_path
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        Ok(backup_id)
    }

    /// Execute an exported SQL dump into a throwaway database (with the import
    /// authorizer) and bring it to the current schema, without touching the
    /// main database. The temp file lives as long as the returned handle.
    pub(crate) fn stage_sql_import(sql_raw: &str) -> Result<(NamedTempFile, Connection), AppError> {
        let sql_content = sql_raw.trim_start_matches('\u{feff}');
        Self::validate_cc_switch_sql_export(sql_content)?;
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: crate::tr!("backup.tempDbFailed"),
            source: e,
        })?;
        let temp_path = temp_file.path().to_path_buf();
        let mut temp_conn =
            Connection::open(&temp_path).map_err(|e| AppError::Database(e.to_string()))?;

        // SEC-02：导入内容可能来自远端（WebDAV/S3），只允许执行 CC Switch 导出器会生成的语句：
        // CREATE TABLE / CREATE INDEX / INSERT / 事务 / 少量 PRAGMA。
        // 拒绝 ATTACH（写任意文件）、TRIGGER / VIEW（持久化逻辑）、load_extension 等。
        // The authorizer is the security boundary: refuse to import without it.
        temp_conn
            .authorizer(Some(import_authorizer))
            .map_err(|e| AppError::Database(crate::tr!("backup.installAuthorizerFailed", e)))?;
        let exec_result = temp_conn.execute_batch(sql_content);
        temp_conn
            .authorizer(
                None::<fn(rusqlite::hooks::AuthContext<'_>) -> rusqlite::hooks::Authorization>,
            )
            .map_err(|e| AppError::Database(crate::tr!("backup.removeAuthorizerFailed", e)))?;
        exec_result.map_err(|e| {
            AppError::localized(
                "backup.sql.import_rejected",
                crate::tr!("backup.importRejected", e),
            )
        })?;
        Self::ensure_no_persistent_logic(&temp_conn)?;

        // 补齐缺失表/索引并进行基础校验
        Self::initialize_schema_on_conn(&temp_conn)?;
        Self::validate_basic_state(&temp_conn)?;

        Ok((temp_file, temp_conn))
    }

    /// 创建内存快照以避免长时间持有数据库锁
    pub(crate) fn snapshot_to_memory(&self) -> Result<Connection, AppError> {
        // FIX-04: include request logs still queued in the batched writer.
        self.flush_usage_logs();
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

    /// 导入后的数据库中不允许存在 trigger / view（CC Switch 的 schema 从不使用它们）
    fn ensure_no_persistent_logic(conn: &Connection) -> Result<(), AppError> {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type IN ('trigger', 'view')",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if count > 0 {
            return Err(AppError::localized(
                "backup.sql.import_rejected",
                crate::tr!("backup.importHasTriggerOrView"),
            ));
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
            crate::tr!("backup.invalidFormat"),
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
                .map_err(|e| AppError::Database(crate::tr!("backup.clearTableFailed", table, e)))?;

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
                .map_err(|e| AppError::Database(crate::tr!("backup.readTableFailed", table, e)))?;
            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Database(crate::tr!("backup.queryTableFailed", table, e)))?;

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
                    .map_err(|e| {
                        AppError::Database(crate::tr!("backup.restoreTableFailed", table, e))
                    })?;
            }
        }

        Ok(())
    }

    /// Periodic backup: create a new backup if the latest one is older than the
    /// configured interval, then run the periodic maintenance (log cleanup,
    /// rollup, incremental vacuum).
    pub(crate) fn periodic_backup_if_needed(&self) -> Result<(), AppError> {
        self.backup_if_due()?;
        self.periodic_maintenance();
        Ok(())
    }

    /// Create a backup only if the latest one is older than the configured
    /// interval (FIX-11: startup calls this from the delayed maintenance path).
    pub(crate) fn backup_if_due(&self) -> Result<(), AppError> {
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

    /// Periodic maintenance, always enabled regardless of auto-backup settings.
    /// FIX-11 follow-up: runs in bounded batches (see `database::maintenance`).
    pub(crate) fn periodic_maintenance(&self) {
        let report = self.run_maintenance_batched(
            super::maintenance::BATCH_ROWS,
            super::maintenance::VACUUM_PAGES_PER_STEP,
        );
        log::info!(
            "Maintenance: {} stream logs, {} usage rows pruned, {} pages freed; \
             {} batches, longest writer hold {:?}",
            report.stream_logs_deleted,
            report.usage_rows_pruned,
            report.vacuum_pages_freed,
            report.stats.batches,
            report.stats.longest_hold,
        );
        self.checkpoint_wal_when_idle();
    }

    /// PERF-08: after maintenance, fold the WAL back into the database and
    /// truncate it (`journal_size_limit` alone only trims on later
    /// checkpoints). "When idle": the checkpoint does not wait for readers —
    /// with busy readers it is skipped until the next maintenance run rather
    /// than holding the writer. Returns whether the WAL was truncated.
    pub(crate) fn checkpoint_wal_when_idle(&self) -> bool {
        if self.readers.is_none() {
            return false; // not a WAL database
        }
        self.flush_usage_logs();
        let Ok(conn) = self.conn.lock() else {
            return false;
        };
        let normal_timeout = std::time::Duration::from_secs(5);
        let _ = conn.busy_timeout(std::time::Duration::ZERO);
        let result = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE);", [], |r| {
            r.get::<_, i64>(0)
        });
        let _ = conn.busy_timeout(normal_timeout);
        match result {
            Ok(0) => true,
            Ok(_) => {
                log::debug!("WAL checkpoint skipped: readers are active");
                false
            }
            Err(e) => {
                log::debug!("WAL checkpoint skipped: {e}");
                false
            }
        }
    }

    /// 生成一致性快照备份，返回备份文件路径（不存在主库时返回 None）
    pub(crate) fn backup_database_file(&self) -> Result<Option<PathBuf>, AppError> {
        // FIX-04: include request logs still queued in the batched writer.
        self.flush_usage_logs();
        let db_path = test_backup_base_dir()
            .unwrap_or_else(get_app_config_dir)
            .join("cc-switch.db");
        if !db_path.exists() {
            return Ok(None);
        }

        let backup_dir = db_path
            .parent()
            .ok_or_else(|| AppError::Config(crate::tr!("backup.invalidDbPath")))?
            .join("backups");

        fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
        // FEAT-01：备份包含全部 API Key，目录与文件仅当前用户可访问
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&backup_dir, fs::Permissions::from_mode(0o700));
        }

        let base_id = format!("db_backup_{}", Local::now().format("%Y%m%d_%H%M%S"));
        let mut backup_id = base_id.clone();
        let mut backup_path = backup_dir.join(format!("{backup_id}.db"));
        let mut counter = 1;
        while backup_path.exists() {
            backup_id = format!("{base_id}_{counter}");
            backup_path = backup_dir.join(format!("{backup_id}.db"));
            counter += 1;
        }

        // SEC-12: created owner-only, not chmod-ed after the data is written.
        crate::config::create_private_file_if_missing(&backup_path)?;
        {
            // PERF-09: copy from a pooled read-only connection (WAL), so the
            // writer stays free for the whole copy; only databases without a
            // reader pool fall back to the writer connection.
            let conn = self.read_conn()?;
            let mut dest_conn =
                Connection::open(&backup_path).map_err(|e| AppError::Database(e.to_string()))?;
            let backup = Backup::new(&conn, &mut dest_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Err(e) = fs::set_permissions(&backup_path, fs::Permissions::from_mode(0o600)) {
                log::warn!("设置备份文件权限失败 {}: {e}", backup_path.display());
            }
        }

        Self::cleanup_db_backups(&backup_dir)?;
        Ok(Some(backup_path))
    }

    /// 清理旧的数据库备份，保留最新的 N 个
    fn cleanup_db_backups(dir: &Path) -> Result<(), AppError> {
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
            return Err(AppError::Config(crate::tr!("backup.noValidData")));
        }
        Ok(())
    }

    /// 导出数据库为 SQL 文本
    fn dump_sql(conn: &Connection, skip_tables: &[&str]) -> Result<String, AppError> {
        let mut output = String::new();
        let timestamp = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let user_version: i64 = conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .unwrap_or(0);

        output.push_str(&format!(
            "-- CC Switch SQLite 导出\n-- 生成时间: {timestamp}\n-- user_version: {user_version}\n" // i18n-allow: export file header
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
                    // FEAT-01: exports carry resolved credentials (sync snapshots
                    // are protected by the sync passphrase, FEAT-02), so they
                    // stay portable to other machines.
                    if let rusqlite::types::ValueRef::Text(bytes) = value {
                        let text = String::from_utf8_lossy(bytes);
                        if text.contains(crate::secret_vault::REF_PREFIX) {
                            let resolved = crate::secret_vault::open_json_str(&text);
                            values.push(Self::format_sql_value(rusqlite::types::ValueRef::Text(
                                resolved.as_bytes(),
                            ))?);
                            continue;
                        }
                    }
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
                    .map_err(|e| AppError::Database(crate::tr!("backup.invalidUtf8", e)))?;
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
        if filename.contains("..")
            || filename.contains('/')
            || filename.contains('\\')
            || !filename.ends_with(".db")
        {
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

        // Step 1 (FIX-20): stage the backup in a temp database, check it and bring it
        // to the current schema there. Nothing touches the live database until the
        // staged copy is known good.
        let (_staged_file, staged) = Self::stage_backup_restore(&backup_path)?;

        // Step 2: Create safety backup of current database
        let safety_backup = self.backup_database_file()?;
        let safety_id = safety_backup
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        // Step 3: Swap the migrated copy into the main database in one step
        {
            let mut main_conn = lock_conn!(self.conn);
            let backup = Backup::new(&staged, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        // FIX-04: the backup API bypasses the update hook.
        self.bump_routing_generation();
        self.ensure_model_pricing_seeded()?;
        if let Err(e) = self.seal_all_secrets() {
            log::warn!("恢复后迁移密钥到密钥库失败: {e}");
        }

        log::info!("Database restored from backup: {filename}, safety backup: {safety_id}");
        Ok(safety_id)
    }

    /// Copy a backup file into a throwaway database, verify it (integrity check, no
    /// triggers / views: the SEC-02 rules for imports), migrate it to the current
    /// schema and re-check it (FIX-20). The temp file lives as long as the handle.
    pub(crate) fn stage_backup_restore(
        backup_path: &Path,
    ) -> Result<(NamedTempFile, Connection), AppError> {
        let corrupt = |e: &dyn std::fmt::Display| {
            AppError::localized(
                "backup.restore.corrupt",
                crate::tr!("backup.restoreCorrupt", e = e),
            )
        };
        let source = Connection::open_with_flags(
            backup_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| corrupt(&e))?;
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: crate::tr!("backup.tempDbFailed"),
            source: e,
        })?;
        let mut staged =
            Connection::open(temp_file.path()).map_err(|e| AppError::Database(e.to_string()))?;
        {
            let backup = Backup::new(&source, &mut staged).map_err(|e| corrupt(&e))?;
            backup.step(-1).map_err(|e| corrupt(&e))?;
        }
        drop(source);

        let check = |conn: &Connection| -> Result<(), AppError> {
            let first: String = conn
                .query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))
                .map_err(|e| corrupt(&e))?;
            if first == "ok" {
                Ok(())
            } else {
                Err(corrupt(&first))
            }
        };
        check(&staged)?;
        Self::ensure_no_persistent_logic(&staged)?;
        if !Self::has_user_tables(&staged)? {
            return Err(AppError::localized(
                "backup.restore.corrupt",
                crate::tr!("backup.restoreEmpty"),
            ));
        }

        Self::initialize_schema_on_conn(&staged).map_err(|e| {
            AppError::localized(
                "backup.restore.migration_failed",
                crate::tr!("backup.restoreMigrationFailed", e = e),
            )
        })?;
        check(&staged)?;
        Self::ensure_no_persistent_logic(&staged)?;
        Ok((temp_file, staged))
    }

    /// Rename a backup file. Returns the new filename.
    pub fn rename_backup(old_filename: &str, new_name: &str) -> Result<String, AppError> {
        // Validate old filename (path traversal + .db suffix)
        if old_filename.contains("..")
            || old_filename.contains('/')
            || old_filename.contains('\\')
            || !old_filename.ends_with(".db")
        {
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
        if name_part.len() > 100 {
            return Err(AppError::InvalidInput(
                "Name too long (max 100 characters)".to_string(),
            ));
        }

        // Prevent path traversal in new name
        if name_part.contains("..")
            || name_part.contains('/')
            || name_part.contains('\\')
            || name_part.contains('\0')
        {
            return Err(AppError::InvalidInput(
                "Invalid characters in new name".to_string(),
            ));
        }

        let new_filename = format!("{name_part}.db");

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
        if filename.contains("..")
            || filename.contains('/')
            || filename.contains('\\')
            || !filename.ends_with(".db")
        {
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
    use super::Database;
    use crate::error::AppError;
    use crate::settings::{update_settings, AppSettings};
    use serial_test::serial;

    /// SEC-08: proxy tokens, the LAN switch and the bind address are device-local:
    /// not exported for sync, and kept on import even from a snapshot that has them.
    #[test]
    fn sec08_sync_keeps_device_local_tokens_and_bind_address() -> Result<(), AppError> {
        let seed = |db: &Database, token: &str, client: &str, lan: &str, addr: &str| {
            db.set_setting("proxy_access_token", token).unwrap();
            db.set_setting("proxy_client_tokens", client).unwrap();
            db.set_setting("proxy_allow_lan_clients", lan).unwrap();
            let conn = db.conn.lock().unwrap();
            conn.execute("UPDATE proxy_config SET listen_address = ?1", [addr])
                .unwrap();
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p', 'claude', 'P', '{}', '{}')",
                [],
            )
            .unwrap();
        };
        let remote = Database::memory()?;
        seed(
            &remote,
            "PROXY_MANAGED-remote-token",
            r#"[{"id":"r","name":"phone","token":"ccs-client-remote","createdAt":1}]"#,
            "true",
            "0.0.0.0",
        );
        let local = Database::memory()?;
        seed(
            &local,
            "PROXY_MANAGED-local-token",
            r#"[{"id":"l","name":"tablet","token":"ccs-client-local","createdAt":2}]"#,
            "false",
            "127.0.0.1",
        );
        {
            let conn = crate::database::lock_conn!(local.conn);
            conn.execute(
                "UPDATE proxy_config SET listen_address = '192.168.1.5' WHERE app_type = 'codex'",
                [],
            )?;
        }

        // Excluded from the sync export.
        let sync_sql = remote.export_sql_string_for_sync()?;
        for leaked in [
            "PROXY_MANAGED-remote-token",
            "ccs-client-remote",
            "proxy_allow_lan_clients",
            "0.0.0.0",
        ] {
            assert!(
                !sync_sql.contains(leaked),
                "{leaked} leaked into sync export"
            );
        }

        // Preserved on import, even from a full export (older peers) carrying them.
        let full_sql = remote.export_sql_string()?;
        assert!(full_sql.contains("PROXY_MANAGED-remote-token"));
        for sql in [&sync_sql, &full_sql] {
            local.import_sql_string_for_sync(sql)?;
            assert_eq!(
                local.get_setting("proxy_access_token")?.as_deref(),
                Some("PROXY_MANAGED-local-token")
            );
            assert!(local
                .get_setting("proxy_client_tokens")?
                .is_some_and(|v| v.contains("ccs-client-local") && !v.contains("remote")));
            assert_eq!(
                local.get_setting("proxy_allow_lan_clients")?.as_deref(),
                Some("false")
            );
            let conn = crate::database::lock_conn!(local.conn);
            let addrs: Vec<(String, String)> = conn
                .prepare("SELECT app_type, listen_address FROM proxy_config ORDER BY app_type")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (app, addr) in addrs {
                let expected = if app == "codex" {
                    "192.168.1.5"
                } else {
                    "127.0.0.1"
                };
                assert_eq!(addr, expected, "{app}");
            }
        }
        Ok(())
    }

    #[test]
    fn sync_import_preserves_local_only_tables() -> Result<(), AppError> {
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
                    input_tokens, output_tokens, total_cost_micros,
                    latency_ms, status_code, created_at
                ) VALUES ('req-1', 'local-provider', 'claude', 'claude-3', 100, 50, 10000, 120, 200, 1000)",
                [],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model, request_count, success_count,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_micros, avg_latency_ms
                ) VALUES ('2026-03-01', 'claude', 'local-provider', 'claude-3', 7, 7, 700, 350, 0, 0, 70000, 120)",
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
                    input_tokens, output_tokens, total_cost_micros,
                    latency_ms, status_code, created_at
                ) VALUES ('old-req', 'p1', 'claude', 'claude-3', 100, 50, 10000, 100, 200, ?1)",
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

/// SQL 导入授权器（SEC-02）
fn import_authorizer(ctx: rusqlite::hooks::AuthContext<'_>) -> rusqlite::hooks::Authorization {
    use rusqlite::hooks::{AuthAction, Authorization};

    // 只允许 main 库（拒绝通过 temp / attached 库绕过）
    if let Some(db) = ctx.database_name {
        if db != "main" {
            return Authorization::Deny;
        }
    }
    // 由 trigger / view 触发的访问一律拒绝
    if ctx.accessor.is_some() {
        return Authorization::Deny;
    }

    match ctx.action {
        AuthAction::CreateTable { .. }
        | AuthAction::CreateIndex { .. }
        | AuthAction::Insert { .. }
        | AuthAction::Update { .. }
        | AuthAction::Read { .. }
        | AuthAction::Select
        | AuthAction::Reindex { .. }
        | AuthAction::Analyze { .. }
        | AuthAction::Transaction { .. }
        | AuthAction::Savepoint { .. } => Authorization::Allow,
        AuthAction::Pragma { pragma_name, .. } => {
            if matches!(pragma_name, "foreign_keys" | "user_version") {
                Authorization::Allow
            } else {
                Authorization::Deny
            }
        }
        AuthAction::Function { function_name } => {
            let f = function_name.to_ascii_lowercase();
            if matches!(
                f.as_str(),
                "load_extension" | "readfile" | "writefile" | "edit" | "fts3_tokenizer"
            ) {
                Authorization::Deny
            } else {
                Authorization::Allow
            }
        }
        _ => Authorization::Deny,
    }
}

#[cfg(test)]
mod import_authorizer_tests {
    use super::*;
    use crate::database::Database;

    fn exported_header() -> &'static str {
        CC_SWITCH_SQL_EXPORT_HEADER
    }

    fn fresh_db() -> Database {
        let db = Database::memory().expect("memory db");
        let provider = crate::provider::Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            serde_json::json!({"env": {"ANTHROPIC_API_KEY": "k"}}),
            None,
        );
        db.save_provider("claude", &provider)
            .expect("seed provider");
        db
    }

    fn base_dump(db: &Database) -> String {
        db.export_sql_string().expect("export")
    }

    #[test]
    fn legitimate_export_round_trips() {
        let db = fresh_db();
        let dump = base_dump(&db);
        let target = fresh_db();
        target.import_sql_string(&dump).expect("import own export");
    }

    /// SEC-02 AC: real exports written by earlier releases still import
    /// through the authorizer (fixtures produced by building and running
    /// those versions' own exporter).
    #[test]
    #[serial_test::serial]
    fn exports_from_earlier_releases_still_import() {
        for (version, dump) in [
            (
                "3.13.0",
                include_str!("../../tests/fixtures/sync/export-3.13.0.sql"),
            ),
            (
                "3.15.0",
                include_str!("../../tests/fixtures/sync/export-3.15.0.sql"),
            ),
            (
                "3.16.5",
                include_str!("../../tests/fixtures/sync/export-3.16.5.sql"),
            ),
            (
                "3.17.0",
                include_str!("../../tests/fixtures/sync/export-3.17.0.sql"),
            ),
            (
                "3.16.5-v14",
                include_str!("../../tests/fixtures/sync/export-3.16.5-v14.sql"),
            ),
        ] {
            let target = fresh_db();
            target
                .import_sql_string(dump)
                .unwrap_or_else(|e| panic!("{version} export rejected: {e}"));
            // The sync path (WebDAV/S3) goes through the same authorizer.
            fresh_db()
                .import_sql_string_for_sync(dump)
                .unwrap_or_else(|e| panic!("{version} sync import rejected: {e}"));
            let provider = target
                .get_provider_by_id("legacy", "claude")
                .unwrap()
                .unwrap_or_else(|| panic!("{version}: provider missing after import"));
            assert_eq!(
                provider.settings_config["env"]["ANTHROPIC_BASE_URL"], "https://api.example.com",
                "{version}"
            );
        }
    }

    #[test]
    fn rejects_attach_database() {
        let dir = tempfile::tempdir().unwrap();
        let evil = dir.path().join("evil.db");
        let db = fresh_db();
        let dump = base_dump(&db).replace(
            "COMMIT;",
            &format!("ATTACH DATABASE '{}' AS x;\nCOMMIT;", evil.display()),
        );
        assert!(
            dump.starts_with(exported_header()) || dump.trim_start().starts_with(exported_header())
        );
        let target = fresh_db();
        assert!(target.import_sql_string(&dump).is_err());
        assert!(!evil.exists());
    }

    #[test]
    fn rejects_trigger_and_view() {
        let db = fresh_db();
        for extra in [
            "CREATE TRIGGER t AFTER INSERT ON providers BEGIN UPDATE providers SET name='x'; END;",
            "CREATE VIEW v AS SELECT 1;",
            "CREATE TEMP TABLE t(x);",
            "PRAGMA writable_schema=ON;",
            "SELECT load_extension('x');",
        ] {
            let dump = base_dump(&db).replace("COMMIT;", &format!("{extra}\nCOMMIT;"));
            let target = fresh_db();
            assert!(
                target.import_sql_string(&dump).is_err(),
                "should reject: {extra}"
            );
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Test hook: directory used instead of the app config dir by
    /// `backup_database_file` on this thread only (avoids races on the
    /// process-wide CC_SWITCH_TEST_HOME between parallel tests).
    pub(crate) static TEST_BACKUP_BASE_DIR: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

fn test_backup_base_dir() -> Option<PathBuf> {
    #[cfg(test)]
    {
        TEST_BACKUP_BASE_DIR.with(|d| d.borrow().clone())
    }
    #[cfg(not(test))]
    {
        None
    }
}

// ─── FEAT-01: move credentials between the database and the vault ───────

/// Columns holding JSON documents that may contain credentials:
/// (table, key column(s) for the UPDATE, JSON column).
const SECRET_JSON_COLUMNS: &[(&str, &str, &str)] = &[
    ("providers", "rowid", "settings_config"),
    ("providers", "rowid", "meta"),
    ("mcp_servers", "rowid", "server_config"),
    ("proxy_live_backup", "rowid", "original_config"),
];

impl Database {
    fn transform_secret_columns(&self, f: fn(&str) -> String) -> Result<usize, AppError> {
        let mut changed = 0usize;
        for (table, key, column) in SECRET_JSON_COLUMNS {
            let rows: Vec<(i64, String)> = {
                let conn = lock_conn!(self.conn);
                if !Self::table_exists(&conn, table)? {
                    continue;
                }
                let mut stmt = conn
                    .prepare(&format!("SELECT {key}, \"{column}\" FROM \"{table}\""))
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                    .map_err(|e| AppError::Database(e.to_string()))?
                    .filter_map(Result::ok)
                    .collect();
                rows
            };
            // Vault work happens outside the DB lock.
            let updates: Vec<(i64, String)> = rows
                .into_iter()
                .filter_map(|(id, text)| {
                    let next = f(&text);
                    (next != text).then_some((id, next))
                })
                .collect();
            if updates.is_empty() {
                continue;
            }
            let conn = lock_conn!(self.conn);
            for (id, text) in &updates {
                conn.execute(
                    &format!("UPDATE \"{table}\" SET \"{column}\" = ?1 WHERE {key} = ?2"),
                    rusqlite::params![text, id],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            }
            changed += updates.len();
        }
        // Universal providers are one JSON document in the settings table.
        if let Some(raw) = self.get_setting("universal_providers")? {
            let next = f(&raw);
            if next != raw {
                self.set_setting("universal_providers", &next)?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Move credentials still stored inline into the vault (upgrade, imports,
    /// restores). Returns the number of updated values.
    pub fn seal_all_secrets(&self) -> Result<usize, AppError> {
        if !crate::secret_vault::is_active() {
            return Ok(0);
        }
        self.transform_secret_columns(crate::secret_vault::seal_json_str)
    }

    /// Write every credential back inline (user turned the vault off).
    pub fn unseal_all_secrets(&self) -> Result<usize, AppError> {
        self.transform_secret_columns(crate::secret_vault::open_json_str)
    }

    /// Every vault reference the database still holds (FIX-27). Fails rather than
    /// returning a partial set, so a read error never makes live entries look orphaned.
    pub(crate) fn collect_vault_references(&self) -> Result<HashSet<String>, AppError> {
        let mut refs = HashSet::new();
        {
            let conn = lock_conn!(self.conn);
            for (table, _, column) in SECRET_JSON_COLUMNS {
                if !Self::table_exists(&conn, table)? {
                    continue;
                }
                let mut stmt = conn
                    .prepare(&format!(
                        "SELECT \"{column}\" FROM \"{table}\" WHERE instr(\"{column}\", ?1) > 0"
                    ))
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let rows = stmt
                    .query_map([crate::secret_vault::REF_PREFIX], |r| {
                        r.get::<_, Option<String>>(0)
                    })
                    .map_err(|e| AppError::Database(e.to_string()))?;
                for row in rows {
                    let text = row.map_err(|e| AppError::Database(e.to_string()))?;
                    refs.extend(crate::secret_vault::references_in(
                        &text.unwrap_or_default(),
                    ));
                }
            }
        }
        if let Some(raw) = self.get_setting("universal_providers")? {
            refs.extend(crate::secret_vault::references_in(&raw));
        }
        Ok(refs)
    }

    /// Remove `candidates` from the vault unless the database still references them
    /// (FIX-27: a deleted provider's keys are forgotten). Errors are logged, not returned:
    /// the delete itself already succeeded.
    pub(crate) fn forget_secrets_if_unreferenced(&self, candidates: &HashSet<String>) {
        if candidates.is_empty() {
            return;
        }
        let result = self.collect_vault_references().and_then(|referenced| {
            crate::secret_vault::forget_unreferenced(&referenced, Some(candidates))
        });
        match result {
            Ok(0) => {}
            Ok(n) => log::info!("[SecretVault] removed {n} unreferenced secret(s)"),
            Err(e) => log::warn!("[SecretVault] could not remove unreferenced secrets: {e}"),
        }
    }

    /// Startup sweep: drop vault entries no row references any more (FIX-27).
    pub fn gc_orphan_secrets(&self) -> Result<usize, AppError> {
        let referenced = self.collect_vault_references()?;
        crate::secret_vault::forget_unreferenced(&referenced, None)
    }
}

/// FIX-20: backup restores are staged, checked and migrated before the swap.
#[cfg(test)]
mod restore_staging_tests {
    use super::*;
    use serial_test::serial;

    struct Env {
        _dir: tempfile::TempDir,
        db: Database,
        db_path: PathBuf,
        backups: PathBuf,
        saved: Option<std::ffi::OsString>,
    }

    impl Env {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let saved = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            let db_path = get_app_config_dir().join("cc-switch.db");
            let db = Database::init_at(&db_path).expect("live db");
            let p = crate::provider::Provider::with_id(
                "live".into(),
                "Live".into(),
                serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://live.example"}}),
                None,
            );
            db.save_provider("claude", &p).expect("seed");
            let backups = get_app_config_dir().join("backups");
            fs::create_dir_all(&backups).expect("backups dir");
            Self {
                _dir: dir,
                db,
                db_path,
                backups,
                saved,
            }
        }

        /// Checkpoint the WAL and return the main file's bytes plus the WAL's.
        fn live_bytes(&self) -> (Vec<u8>, Vec<u8>) {
            {
                let conn = self.db.conn.lock().expect("conn");
                let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
            }
            let mut wal = self.db_path.as_os_str().to_owned();
            wal.push("-wal");
            (
                fs::read(&self.db_path).expect("db bytes"),
                fs::read(PathBuf::from(wal)).unwrap_or_default(),
            )
        }

        fn backup_from_sql(&self, name: &str, sql: &str) -> String {
            let path = self.backups.join(name);
            let conn = Connection::open(&path).expect("open backup");
            conn.execute_batch(sql).expect("build backup");
            name.to_string()
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            match self.saved.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn v12_with_provider() -> String {
        format!(
            "{}\nINSERT INTO providers (id, app_type, name, settings_config, meta) \
             VALUES ('old', 'claude', 'Old', '{{\"env\":{{}}}}', '{{}}');",
            include_str!("../../tests/fixtures/schema/v12.sql")
        )
    }

    fn backup_count(env: &Env) -> usize {
        fs::read_dir(&env.backups).expect("dir").count()
    }

    #[test]
    #[serial]
    fn fix20_failed_migration_leaves_live_db_byte_identical() {
        let env = Env::new();
        let name = env.backup_from_sql(
            "too_new.db",
            &format!("{}\nPRAGMA user_version = 9999;", v12_with_provider()),
        );
        let before = env.live_bytes();
        let files_before = backup_count(&env);

        let err = env.db.restore_from_backup(&name).expect_err("must fail");
        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "backup.restore.migration_failed",
                    ..
                }
            ),
            "{err:?}"
        );
        assert_eq!(env.live_bytes(), before, "live DB byte-identical");
        assert_eq!(backup_count(&env), files_before, "no safety backup taken");
        assert!(env
            .db
            .get_provider_by_id("live", "claude")
            .unwrap()
            .is_some());
    }

    #[test]
    #[serial]
    fn fix20_corrupt_backup_is_rejected_with_localized_error() {
        let env = Env::new();
        fs::write(
            env.backups.join("garbage.db"),
            b"this is not a sqlite database at all",
        )
        .expect("garbage");
        // a real database cut in half
        let good = env.backup_from_sql("good.db", &v12_with_provider());
        let bytes = fs::read(env.backups.join(&good)).expect("good bytes");
        fs::write(env.backups.join("truncated.db"), &bytes[..bytes.len() / 2]).expect("truncated");
        let before = env.live_bytes();

        for name in ["garbage.db", "truncated.db"] {
            let err = env.db.restore_from_backup(name).expect_err(name);
            match &err {
                AppError::Localized { key, message } => {
                    assert_eq!(*key, "backup.restore.corrupt", "{name}: {message}");
                    assert!(!message.contains("backup.restoreCorrupt"), "{message}");
                }
                other => panic!("{name}: {other:?}"),
            }
        }
        assert_eq!(env.live_bytes(), before);
    }

    #[test]
    #[serial]
    fn fix20_backup_with_trigger_is_rejected() {
        let env = Env::new();
        let name = env.backup_from_sql(
            "trigger.db",
            &format!(
                "{}\nCREATE TRIGGER t AFTER INSERT ON providers BEGIN DELETE FROM mcp_servers; END;",
                v12_with_provider()
            ),
        );
        let before = env.live_bytes();
        let err = env.db.restore_from_backup(&name).expect_err("trigger");
        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "backup.sql.import_rejected",
                    ..
                }
            ),
            "{err:?}"
        );
        assert_eq!(env.live_bytes(), before);
    }

    #[test]
    #[serial]
    fn fix20_v12_backup_restores_and_migrates() {
        let env = Env::new();
        let name = env.backup_from_sql("v12.db", &v12_with_provider());

        let safety = env.db.restore_from_backup(&name).expect("restore");
        assert!(!safety.is_empty(), "safety backup taken");

        let conn = env.db.conn.lock().expect("conn");
        assert_eq!(
            Database::get_user_version(&conn).unwrap(),
            crate::database::SCHEMA_VERSION
        );
        drop(conn);
        assert!(env
            .db
            .get_provider_by_id("old", "claude")
            .unwrap()
            .is_some());
        assert!(env
            .db
            .get_provider_by_id("live", "claude")
            .unwrap()
            .is_none());
        // the backup file itself is not modified by the staging
        let raw = Connection::open(env.backups.join(&name)).expect("open");
        assert_eq!(Database::get_user_version(&raw).unwrap(), 12);
    }
}

/// SEC-12: the config dir, database (with -wal/-shm), backups and exports are
/// owner-only from the moment they are created.
#[cfg(all(test, unix))]
mod sec12_mode_tests {
    use super::*;
    use serial_test::serial;
    use std::os::unix::fs::PermissionsExt;

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).expect("metadata").permissions().mode() & 0o777
    }

    #[test]
    #[serial]
    fn sec12_new_db_backup_and_export_are_owner_only() {
        let home = tempfile::tempdir().expect("tempdir");
        let saved = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        // A permissive umask must not leak into the files.
        let old_umask = unsafe { libc::umask(0o022) };

        let dir = get_app_config_dir();
        fs::create_dir_all(&dir).expect("dir");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("chmod");
        let db_path = dir.join("cc-switch.db");
        let db = Database::init_at(&db_path).expect("db");
        db.save_provider(
            "claude",
            &crate::provider::Provider::with_id(
                "p".into(),
                "P".into(),
                serde_json::json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-1"}}),
                None,
            ),
        )
        .expect("write");

        assert_eq!(mode(&dir), 0o700, "config dir");
        assert_eq!(mode(&db_path), 0o600, "database");
        for suffix in ["-wal", "-shm"] {
            let mut p = db_path.as_os_str().to_owned();
            p.push(suffix);
            let p = PathBuf::from(p);
            if p.exists() {
                assert_eq!(mode(&p), 0o600, "{suffix}");
            }
        }

        let backup = db.backup_database_file().expect("backup").expect("path");
        assert_eq!(mode(&backup), 0o600, "backup");
        assert_eq!(mode(backup.parent().expect("dir")), 0o700, "backups dir");

        let export = home.path().join("export.sql");
        db.export_sql(&export).expect("export");
        assert_eq!(mode(&export), 0o600, "new export");
        fs::set_permissions(&export, fs::Permissions::from_mode(0o644)).expect("chmod");
        db.export_sql(&export).expect("re-export");
        assert_eq!(mode(&export), 0o600, "overwritten export");

        unsafe { libc::umask(old_umask) };
        match saved {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}
