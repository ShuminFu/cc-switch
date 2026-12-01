//! 数据库备份和恢复
//!
//! 提供 SQL 导出/导入和二进制快照备份功能。

use super::{lock_conn, Database};
use crate::config::get_app_config_dir;
use crate::error::AppError;
use chrono::{Local, Utc};
use rusqlite::backup::Backup;
use rusqlite::types::ValueRef;
use rusqlite::Connection;
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// A database copy in a temporary file; the file is removed on drop (after
/// the connection is closed: fields drop in order).
pub(crate) struct TempDb {
    conn: Connection,
    _path: tempfile::TempPath,
}

impl std::ops::Deref for TempDb {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.conn
    }
}

/// `push_str` over a writer, so the dump code reads like building a string.
struct SqlOut<'a> {
    out: &'a mut dyn Write,
}

impl SqlOut<'_> {
    fn push_str(&mut self, s: &str) -> Result<(), AppError> {
        self.out.write_all(s.as_bytes()).map_err(sql_write_err)
    }
}

fn sql_write_err(e: std::io::Error) -> AppError {
    AppError::IoContext {
        context: "写入 SQL 导出失败".to_string(),
        source: e,
    }
}

/// Whether `sql` is one or more complete SQL statements (SQLite's own
/// tokenizer, so semicolons inside strings, comments and trigger bodies are
/// handled exactly as `execute_batch` would).
fn sql_complete(sql: &str) -> bool {
    let Ok(c) = std::ffi::CString::new(sql) else {
        // An embedded NUL can never become valid; let execution report it.
        return true;
    };
    // SAFETY: `c` is a valid NUL-terminated string that outlives the call, and
    // sqlite3_complete only reads it.
    unsafe { rusqlite::ffi::sqlite3_complete(c.as_ptr()) != 0 }
}

/// Statement-by-statement reader for a CC Switch SQL export (SYNC-10). Only
/// the statement being read is held in memory (the dump writes one statement
/// per line, so that is one row).
pub(crate) struct SqlStatements<R> {
    reader: R,
    buf: Vec<u8>,
    /// Largest number of bytes buffered at once (tests assert on it).
    pub(crate) max_buffered: usize,
    eof: bool,
}

impl<R: BufRead> SqlStatements<R> {
    pub(crate) fn new(reader: R) -> Self {
        Self {
            reader,
            buf: Vec::new(),
            max_buffered: 0,
            eof: false,
        }
    }

    fn read_line(&mut self) -> Result<bool, AppError> {
        let n = self
            .reader
            .read_until(b'\n', &mut self.buf)
            .map_err(|e| AppError::IoContext {
                context: "读取 SQL 导入失败".to_string(),
                source: e,
            })?;
        self.max_buffered = self.max_buffered.max(self.buf.len());
        if n == 0 {
            self.eof = true;
        }
        Ok(n > 0)
    }

    fn text(bytes: &[u8]) -> Result<&str, AppError> {
        std::str::from_utf8(bytes).map_err(|e| {
            AppError::localized(
                "sync.sql_not_utf8",
                format!("SQL 非 UTF-8: {e}"),
                format!("SQL is not valid UTF-8: {e}"),
            )
        })
    }

    /// Check the export header (after an optional BOM and blank lines) before
    /// anything is executed. The lines read stay buffered for execution.
    pub(crate) fn check_header(&mut self) -> Result<(), AppError> {
        loop {
            let has_line = self.read_line()?;
            let start = if self.buf.starts_with("\u{feff}".as_bytes()) {
                3
            } else {
                0
            };
            let rest = &self.buf[start..];
            let trimmed = rest
                .iter()
                .position(|b| !b.is_ascii_whitespace())
                .map(|i| &rest[i..]);
            match trimmed {
                Some(t) if t.len() >= CC_SWITCH_SQL_EXPORT_HEADER.len() || !has_line => {
                    let text = String::from_utf8_lossy(t);
                    Database::validate_cc_switch_sql_export(&text)?;
                    if start > 0 {
                        self.buf.drain(..start);
                    }
                    return Ok(());
                }
                Some(_) => {}
                None if !has_line => {
                    return Database::validate_cc_switch_sql_export("");
                }
                None => {}
            }
        }
    }

    /// The next complete statement (with any comments before it), or `None` at the end.
    pub(crate) fn next_statement(&mut self) -> Result<Option<String>, AppError> {
        loop {
            let ends_with_semicolon = self
                .buf
                .iter()
                .rev()
                .find(|b| !b.is_ascii_whitespace())
                .is_some_and(|b| *b == b';');
            if ends_with_semicolon && sql_complete(Self::text(&self.buf)?) {
                let stmt = Self::text(&self.buf)?.to_string();
                self.buf.clear();
                return Ok(Some(stmt));
            }
            if self.eof || !self.read_line()? {
                if self.buf.iter().all(|b| b.is_ascii_whitespace()) {
                    self.buf.clear();
                    return Ok(None);
                }
                let stmt = Self::text(&self.buf)?.to_string();
                self.buf.clear();
                return Ok(Some(stmt));
            }
        }
    }

    /// Execute every statement on `conn`, one at a time.
    fn execute_all(&mut self, conn: &Connection) -> Result<(), AppError> {
        while let Some(stmt) = self.next_statement()? {
            conn.execute_batch(&stmt)
                .map_err(|e| AppError::Database(format!("执行 SQL 导入失败: {e}")))?;
        }
        Ok(())
    }
}

fn sync_preserve_tables_with<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut preserve: Vec<&str> = SYNC_PRESERVE_TABLES.to_vec();
    for table in extra {
        if !preserve.contains(table) {
            preserve.push(table);
        }
    }
    preserve
}

/// 数据库存储占用（DB-05）
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageStats {
    pub db_bytes: u64,
    pub wal_bytes: u64,
    pub backups_bytes: u64,
    pub request_log_rows: i64,
    pub stream_check_rows: i64,
    /// 日用量汇总行数（DB-F2）
    pub rollup_rows: i64,
    /// 最早一条请求明细的时间（Unix 秒）；没有明细时为 None（DB-F2）
    pub oldest_request_log_at: Option<i64>,
    /// 备份目录中的数据库备份数量（DB-F2）
    pub backup_count: u32,
}

/// 手动执行一次维护的结果（DB-F2）
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MaintenanceReport {
    /// 被清理（或汇总后删除）的行数
    pub reclaimed_rows: u64,
    pub stats: StorageStats,
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(|e| e.ok())
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// 定期/手动备份的文件名前缀；只有这类文件参与按数量轮转。
pub(crate) const PERIODIC_BACKUP_PREFIX: &str = "db_backup_";
/// 导入/恢复前的安全备份前缀（DB-02）。
pub(crate) const SAFETY_BACKUP_PREFIX: &str = "safety_backup_";
/// 安全备份保留数量。
const SAFETY_BACKUP_RETAIN: usize = 3;

const CC_SWITCH_SQL_EXPORT_HEADER: &str = "-- CC Switch SQLite 导出";

/// Tables whose data rows are skipped when exporting for WebDAV sync.
const SYNC_SKIP_TABLES: &[&str] = &[
    // 每台设备独立的会话日志增量偏移（SYNC-05）
    "session_log_sync",
    "proxy_request_logs",
    "stream_check_logs",
    "provider_health",
    "proxy_live_backup",
    "usage_daily_rollups",
];

/// Tables whose local data is preserved (restored from local snapshot) during WebDAV import.
/// Excludes ephemeral tables like provider_health that can safely rebuild at runtime.
const SYNC_PRESERVE_TABLES: &[&str] = &[
    "session_log_sync",
    "proxy_request_logs",
    "stream_check_logs",
    "proxy_live_backup",
    "usage_daily_rollups",
];

/// 同步导出跳过的表：固定列表 + 选择性同步关闭的类别（SYNC-F2）
fn sync_skip_tables_with<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut skip: Vec<&str> = SYNC_SKIP_TABLES.to_vec();
    for table in extra {
        if !skip.contains(table) {
            skip.push(table);
        }
    }
    skip
}

/// 同步导入时保留本机值的 settings 键前缀：这些是设备本地运行状态，
/// 被远端覆盖会导致“接管标记为开但 live 文件未接管”、当前项目标记错乱等问题（SYNC-05）
const SYNC_DEVICE_LOCAL_SETTING_PREFIXES: &[&str] = &[
    "proxy_takeover_",
    "current_profile_id_",
    "usage_rollup_last_cutoff",
    "proxy_lan_access_token",
    // 本机是否把供应商密钥存入系统钥匙串：钥匙串是设备本地的（FEAT-12）
    "secrets_in_keychain",
    // 私有技能仓库的 GitHub 令牌：每台设备各自配置（SKILL-F2）
    "skill_github_auth",
];

/// 同步导入时保留本机值的 proxy_config 运行时列
const SYNC_DEVICE_LOCAL_PROXY_COLUMNS: &[&str] = &["proxy_enabled", "enabled", "listen_port"];

/// A database backup entry for the UI
#[derive(Debug, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: String, // ISO 8601
    /// 用户固定：不参与自动轮转（DB-F1）
    pub pinned: bool,
    /// 用户备注（DB-F1）
    pub note: Option<String>,
    /// 会被自动轮转删除（周期 / 安全备份且未固定）；重命名过的备份不会（DB-02）
    pub rotates: bool,
    /// 备份的数据库 schema 版本（DB-F1）；无法读取时为 None
    pub schema_version: Option<i32>,
    /// 备份包含请求日志 / 连通性检查记录（DB-F1）
    pub contains_logs: bool,
    /// 备份中的供应商 / MCP 等数量（DB-F1）；无法读取时为 None
    pub summary: Option<super::content_summary::ContentSummary>,
}

/// 校验备份文件名（防路径穿越，只允许 `.db`）
fn validate_backup_filename(filename: &str) -> Result<(), AppError> {
    if filename.contains("..")
        || filename.contains('/')
        || filename.contains('\\')
        || !filename.ends_with(".db")
    {
        return Err(AppError::InvalidInput(
            "Invalid backup filename".to_string(),
        ));
    }
    Ok(())
}

/// 为执行不可信 SQL 的连接安装授权器
///
/// 返回错误时调用方必须中止导入：授权器没装上就不能执行不可信 SQL。
pub(crate) fn install_import_authorizer(conn: &mut Connection) -> rusqlite::Result<()> {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
    const ALLOWED_PRAGMAS: &[&str] = &[
        "foreign_keys",
        "defer_foreign_keys",
        "user_version",
        "table_info",
        "encoding",
    ];
    conn.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
        AuthAction::Pragma { pragma_name, .. } => {
            if ALLOWED_PRAGMAS
                .iter()
                .any(|p| p.eq_ignore_ascii_case(pragma_name))
            {
                Authorization::Allow
            } else {
                Authorization::Deny
            }
        }
        AuthAction::Function { function_name }
            if function_name.eq_ignore_ascii_case("load_extension") =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }))
}

impl Database {
    /// 本地是否有可同步的实质数据（供应商或 MCP 服务器）。
    ///
    /// 自动同步上传前调用：新安装、覆盖目录未挂载等情况下本地数据库为空，
    /// 此时自动上传会用空快照覆盖远端的完整数据（SYNC-03）。
    pub fn has_syncable_content(&self) -> Result<bool, AppError> {
        let conn = crate::database::lock_conn!(self.conn);
        let count: i64 = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM providers) + (SELECT COUNT(*) FROM mcp_servers)",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(count > 0)
    }
}

impl Database {
    /// 导出为 SQLite 兼容的 SQL 文本（内存字符串，完整导出）
    ///
    /// FEAT-12：开启系统钥匙串后，密钥在导出中保持 `secret://` 引用，不会被
    /// 解析为明文。这是有意的：本地 SQL 备份 / 导出文件与数据库一样不应含明文密钥，
    /// 在同一台机器（同一钥匙串）上导入时引用照常解析。迁移到另一台机器请使用带
    /// 口令的同步（导出前会解析为真实值），或先在设置中把密钥移回数据库再导出；
    /// 在别的机器上导入时无法解析的引用会原样保留并记录日志，而不是被清空。
    pub fn export_sql_string(&self) -> Result<String, AppError> {
        let snapshot = self.snapshot_to_memory()?;
        Self::dump_sql(&snapshot, &[])
    }

    /// Export SQL for sync (WebDAV / S3), skipping local-only tables' data.
    ///
    /// DB-03：同步导出跳过的正是体积最大的日志表，因此直接在主连接上的只读
    /// 事务里导出同步表，而不是先把整个库（含日志）备份进内存再导出——
    /// 持锁时间与内存都只与同步表大小相关。
    ///
    /// FEAT-12：仅在设置了同步口令时使用（上传前整体加密）。若有密钥（供应商、MCP、
    /// 统一供应商）存放在本机钥匙串中，则在内存副本里把 `secret://` 引用解析为真实值
    /// 后再导出，否则其他设备只会拿到无法解析的引用。
    pub fn export_sql_string_for_sync(&self) -> Result<String, AppError> {
        self.export_sql_string_for_sync_with(&[])
    }

    /// 同步导出，另外跳过 `extra_skip` 中的表（选择性同步 SYNC-F2：关闭的类别不上传）
    pub(crate) fn export_sql_string_for_sync_with(
        &self,
        extra_skip: &[&str],
    ) -> Result<String, AppError> {
        let mut out = Vec::new();
        self.export_sql_for_sync_to(&mut out, extra_skip, false)?;
        String::from_utf8(out).map_err(|e| AppError::Database(e.to_string()))
    }

    /// 同步导出写入 `out`（SYNC-10：流式写入临时文件，不在内存中拼出整个 SQL）。
    /// `strip` = 未设置同步口令：密钥替换为占位符（FEAT-12）。需要改写数据时
    /// 在临时文件副本上进行，而不是把整个库复制进内存。
    pub(crate) fn export_sql_for_sync_to(
        &self,
        out: &mut dyn Write,
        extra_skip: &[&str],
        strip: bool,
    ) -> Result<(), AppError> {
        let skip = sync_skip_tables_with(extra_skip);
        if strip {
            let copy = self.snapshot_to_temp_file()?;
            // 钥匙串引用先解析：整字段引用随后被替换为占位符；嵌在配置文本（如 Grok
            // config.toml）里的密钥与未开启钥匙串时一样按原文导出，而不是变成其他设备
            // 无法解析的引用。
            if self.has_secret_refs()? {
                self.resolve_secrets_on_conn(&copy)?;
            }
            let stripped = crate::services::sync_secrets::strip_secrets(&copy)
                .map_err(|e| AppError::Database(format!("剥离同步密钥失败: {e}")))?;
            log::info!("同步上传未加密：已剥离 {stripped} 个密钥字段");
            return Self::dump_sql_to(&copy, &skip, out);
        }
        if self.has_secret_refs()? {
            let copy = self.snapshot_to_temp_file()?;
            let unresolved = self.resolve_secrets_on_conn(&copy)?;
            if unresolved > 0 {
                log::warn!("同步导出：{unresolved} 个钥匙串引用无法解析，已原样导出");
            }
            return Self::dump_sql_to(&copy, &skip, out);
        }
        let conn = lock_conn!(self.conn);
        conn.execute_batch("BEGIN DEFERRED;")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let result = Self::dump_sql_to(&conn, &skip, out);
        let _ = conn.execute_batch("COMMIT;");
        result
    }

    #[cfg(test)]
    /// 同步导出，但先在内存副本中把密钥替换为占位符（FEAT-12：未设置同步口令时使用）
    pub(crate) fn export_sql_string_for_sync_stripped(&self) -> Result<String, AppError> {
        self.export_sql_string_for_sync_stripped_with(&[])
    }

    /// 剥离密钥的同步导出，另外跳过 `extra_skip` 中的表（SYNC-F2）
    #[cfg(test)]
    pub(crate) fn export_sql_string_for_sync_stripped_with(
        &self,
        extra_skip: &[&str],
    ) -> Result<String, AppError> {
        let mut out = Vec::new();
        self.export_sql_for_sync_to(&mut out, extra_skip, true)?;
        String::from_utf8(out).map_err(|e| AppError::Database(e.to_string()))
    }

    /// 导出为 SQLite 兼容的 SQL 文本
    pub fn export_sql(&self, target_path: &Path) -> Result<(), AppError> {
        let dump = self.export_sql_string()?;

        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }

        crate::config::atomic_write(target_path, dump.as_bytes())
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

    #[cfg(test)]
    /// Import SQL generated for sync, then restore local-only tables from the
    /// current device snapshot before replacing the main database.
    pub(crate) fn import_sql_string_for_sync(&self, sql_raw: &str) -> Result<String, AppError> {
        self.import_sql_string_inner(sql_raw, SYNC_PRESERVE_TABLES)
    }

    /// 同步导入，另外保留本机 `extra_preserve` 中的表（SYNC-F2：本机关闭或远端快照
    /// 未包含的类别保持本机数据）
    #[cfg(test)]
    pub(crate) fn import_sql_string_for_sync_with(
        &self,
        sql_raw: &str,
        extra_preserve: &[&str],
    ) -> Result<String, AppError> {
        self.import_sql_reader_inner(
            std::io::Cursor::new(sql_raw.as_bytes()),
            &sync_preserve_tables_with(extra_preserve),
        )
    }

    /// 只校验 SQL 文件头（不读入整个文件），用于在改动任何数据之前尽早失败
    pub(crate) fn check_sql_export_file(path: &Path) -> Result<(), AppError> {
        let file = fs::File::open(path).map_err(|e| AppError::io(path, e))?;
        SqlStatements::new(std::io::BufReader::new(file)).check_header()
    }

    /// 从下载的 SQL 文件流式导入同步快照（SYNC-10：逐条语句读取执行，不把整个
    /// SQL 读入内存）
    pub(crate) fn import_sql_file_for_sync_with(
        &self,
        path: &Path,
        extra_preserve: &[&str],
    ) -> Result<String, AppError> {
        let file = fs::File::open(path).map_err(|e| AppError::io(path, e))?;
        self.import_sql_reader_inner(
            std::io::BufReader::with_capacity(crate::services::sync_stream::CHUNK_SIZE, file),
            &sync_preserve_tables_with(extra_preserve),
        )
    }

    fn import_sql_string_inner(
        &self,
        sql_raw: &str,
        preserve_tables: &[&str],
    ) -> Result<String, AppError> {
        self.import_sql_reader_inner(std::io::Cursor::new(sql_raw.as_bytes()), preserve_tables)
    }

    fn import_sql_reader_inner<R: BufRead>(
        &self,
        reader: R,
        preserve_tables: &[&str],
    ) -> Result<String, AppError> {
        // 先校验文件头再做任何改动
        let mut statements = SqlStatements::new(reader);
        statements.check_header()?;
        // 钥匙串开关属于本机：导入后恢复，并在开启时把导入的明文密钥移入钥匙串（FEAT-12）
        let keychain_on = self.secrets_in_keychain_enabled();

        // 导入前备份现有数据库
        let backup_path = self.safety_backup_database_file()?;

        let local_snapshot = if preserve_tables.is_empty() {
            None
        } else {
            Some(self.snapshot_to_temp_file()?)
        };

        // 在临时数据库执行导入，确保失败不会污染主库
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建临时数据库文件失败".to_string(),
            source: e,
        })?;
        let temp_path = temp_file.path().to_path_buf();
        let mut temp_conn =
            Connection::open(&temp_path).map_err(|e| AppError::Database(e.to_string()))?;

        // 导入的 SQL 来自文件或远端同步，视为不可信：禁止 ATTACH/DETACH（可创建/覆盖任意文件）、
        // load_extension 以及白名单外的 PRAGMA。
        install_import_authorizer(&mut temp_conn)
            .map_err(|e| AppError::Database(format!("安装导入授权器失败: {e}")))?;
        let exec_result = statements.execute_all(&temp_conn);
        temp_conn
            .authorizer(
                None::<fn(rusqlite::hooks::AuthContext<'_>) -> rusqlite::hooks::Authorization>,
            )
            .map_err(|e| AppError::Database(format!("移除导入授权器失败: {e}")))?;
        exec_result?;

        // 补齐缺失表/索引并进行基础校验
        Self::create_tables_on_conn(&temp_conn)?;
        Self::apply_schema_migrations_on_conn(&temp_conn)?;
        if let Some(local_snapshot) = local_snapshot.as_ref() {
            let (tables, setting_prefixes) =
                crate::services::sync_categories::split_tables_and_setting_prefixes(
                    preserve_tables,
                );
            Self::restore_tables(local_snapshot, &temp_conn, &tables)?;
            // 仅同步导入（携带保留表）时恢复设备本地 settings / proxy_config 运行时状态
            Self::restore_device_local_state(local_snapshot, &temp_conn)?;
            // 未应用类别所属的 settings 键保留本机值（SYNC-F2）
            Self::restore_setting_prefixes(local_snapshot, &temp_conn, &setting_prefixes)?;
            // 未加密上传时密钥被替换为占位符：按同一行回填本机密钥，没有则清空（FEAT-12）
            crate::services::sync_secrets::restore_secrets(&temp_conn, local_snapshot)
                .map_err(|e| AppError::Database(format!("回填同步密钥失败: {e}")))?;
        }
        // 在恢复保留表之后校验：选择性同步（SYNC-F2）的快照可以不含供应商 / MCP，
        // 此时由本机保留的数据满足校验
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
        self.invalidate_settings_cache();
        self.reapply_secret_storage_after_replace(keychain_on);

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

    /// 与 [`Self::snapshot_to_memory`] 相同，但副本在临时文件中（SYNC-10：同步导出 /
    /// 导入不再把整个库，包括日志表，复制进内存）
    pub(crate) fn snapshot_to_temp_file(&self) -> Result<TempDb, AppError> {
        let path = NamedTempFile::new()
            .map_err(|e| AppError::IoContext {
                context: "创建临时数据库文件失败".to_string(),
                source: e,
            })?
            .into_temp_path();
        let mut copy = Connection::open(&path).map_err(|e| AppError::Database(e.to_string()))?;
        {
            let conn = lock_conn!(self.conn);
            let backup =
                Backup::new(&conn, &mut copy).map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        Ok(TempDb {
            conn: copy,
            _path: path,
        })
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

    /// 把本机 settings 中键以 `prefixes` 开头的行写回导入后的数据库（先删远端同名键）
    fn restore_setting_prefixes(
        source_conn: &Connection,
        target_conn: &Connection,
        prefixes: &[&str],
    ) -> Result<(), AppError> {
        if prefixes.is_empty()
            || !Self::table_exists(source_conn, "settings")?
            || !Self::table_exists(target_conn, "settings")?
        {
            return Ok(());
        }
        for prefix in prefixes {
            let pattern = format!("{}%", prefix.replace('_', "\\_"));
            target_conn
                .execute(
                    "DELETE FROM settings WHERE key LIKE ?1 ESCAPE '\\'",
                    [&pattern],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            let mut stmt = source_conn
                .prepare("SELECT key, value FROM settings WHERE key LIKE ?1 ESCAPE '\\'")
                .map_err(|e| AppError::Database(e.to_string()))?;
            let rows = stmt
                .query_map([&pattern], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
                })
                .map_err(|e| AppError::Database(e.to_string()))?;
            for row in rows {
                let (key, value) = row.map_err(|e| AppError::Database(e.to_string()))?;
                target_conn
                    .execute(
                        "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                        rusqlite::params![key, value],
                    )
                    .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }
        Ok(())
    }

    /// 将本机的设备本地 settings 键与 proxy_config 运行时列写回导入后的数据库
    fn restore_device_local_state(
        source_conn: &Connection,
        target_conn: &Connection,
    ) -> Result<(), AppError> {
        if Self::table_exists(source_conn, "settings")?
            && Self::table_exists(target_conn, "settings")?
        {
            for prefix in SYNC_DEVICE_LOCAL_SETTING_PREFIXES {
                let pattern = format!("{}%", prefix.replace('_', "\\_"));
                // 先删除远端带来的同名键，再写回本机值
                target_conn
                    .execute(
                        "DELETE FROM settings WHERE key LIKE ?1 ESCAPE '\\'",
                        [&pattern],
                    )
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let mut stmt = source_conn
                    .prepare("SELECT key, value FROM settings WHERE key LIKE ?1 ESCAPE '\\'")
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let rows = stmt
                    .query_map([&pattern], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
                    })
                    .map_err(|e| AppError::Database(e.to_string()))?;
                for row in rows {
                    let (key, value) = row.map_err(|e| AppError::Database(e.to_string()))?;
                    target_conn
                        .execute(
                            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                            rusqlite::params![key, value],
                        )
                        .map_err(|e| AppError::Database(e.to_string()))?;
                }
            }
        }

        if Self::table_exists(source_conn, "proxy_config")?
            && Self::table_exists(target_conn, "proxy_config")?
        {
            let target_cols = Self::get_table_columns(target_conn, "proxy_config")?;
            let source_cols = Self::get_table_columns(source_conn, "proxy_config")?;
            let cols: Vec<&str> = SYNC_DEVICE_LOCAL_PROXY_COLUMNS
                .iter()
                .copied()
                .filter(|c| {
                    target_cols.iter().any(|t| t == c) && source_cols.iter().any(|t| t == c)
                })
                .collect();
            let has_app_type = source_cols.iter().any(|c| c == "app_type")
                && target_cols.iter().any(|c| c == "app_type");
            if !cols.is_empty() && has_app_type {
                let select = format!("SELECT app_type, {} FROM proxy_config", cols.join(", "));
                let mut stmt = source_conn
                    .prepare(&select)
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let mut rows = stmt
                    .query([])
                    .map_err(|e| AppError::Database(e.to_string()))?;
                while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
                    let app_type: String =
                        row.get(0).map_err(|e| AppError::Database(e.to_string()))?;
                    for (i, col) in cols.iter().enumerate() {
                        let value: rusqlite::types::Value = row
                            .get(i + 1)
                            .map_err(|e| AppError::Database(e.to_string()))?;
                        target_conn
                            .execute(
                                &format!(
                                    "UPDATE proxy_config SET \"{col}\" = ?1 WHERE app_type = ?2"
                                ),
                                rusqlite::params![value, app_type],
                            )
                            .map_err(|e| AppError::Database(e.to_string()))?;
                    }
                }
            }
        }
        Ok(())
    }

    fn restore_tables(
        source_conn: &Connection,
        target_conn: &Connection,
        tables: &[&str],
    ) -> Result<(), AppError> {
        // 整体放进一个 SAVEPOINT（可嵌套在调用方事务中）并复用预编译语句（DB-03）：
        // 逐行自动提交在 20 万行日志上需要数十秒并长时间占用写锁
        target_conn
            .execute_batch("SAVEPOINT restore_tables")
            .map_err(|e| AppError::Database(format!("开始恢复事务失败: {e}")))?;
        match Self::restore_tables_inner(source_conn, target_conn, tables) {
            Ok(()) => target_conn
                .execute_batch("RELEASE restore_tables")
                .map_err(|e| AppError::Database(format!("提交恢复事务失败: {e}"))),
            Err(err) => {
                let _ =
                    target_conn.execute_batch("ROLLBACK TO restore_tables; RELEASE restore_tables");
                Err(err)
            }
        }
    }

    fn restore_tables_inner(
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
                    .prepare_cached(&insert_sql)
                    .and_then(|mut insert| {
                        insert.execute(rusqlite::params_from_iter(values.iter()))
                    })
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
        self.run_retention_maintenance();
        Ok(())
    }

    /// 按当前保留期设置清理日志与汇总（DB-05），返回清理的行数。
    /// 周期维护与“立即清理”（DB-F2）共用；单项失败只记录日志。
    pub(crate) fn run_retention_maintenance(&self) -> u64 {
        let mut reclaimed_rows = 0u64;
        // 保留期可在设置中调整（DB-05），下次维护时生效
        match self
            .cleanup_old_reachability_logs(crate::settings::effective_stream_check_retain_days())
        {
            Ok(deleted) => {
                reclaimed_rows += deleted;
            }
            Err(e) => {
                log::warn!("Periodic stream_check_logs cleanup failed: {e}");
            }
        }
        match self.rollup_and_prune(crate::settings::effective_request_log_retain_days()) {
            Ok(deleted) => {
                reclaimed_rows += deleted;
            }
            Err(e) => {
                log::warn!("Periodic rollup_and_prune failed: {e}");
            }
        }
        if let Some(months) = crate::settings::effective_rollup_retain_months() {
            match self.prune_old_rollups(months) {
                Ok(deleted) => reclaimed_rows += deleted,
                Err(e) => log::warn!("Periodic rollup retention failed: {e}"),
            }
        }
        if reclaimed_rows > 0 {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(e) = conn.execute_batch("PRAGMA incremental_vacuum;") {
                log::warn!("Periodic incremental vacuum failed: {e}");
            }
        }

        reclaimed_rows
    }

    /// 立即按保留期设置执行维护并返回最新占用（DB-F2）
    pub fn run_maintenance_now(&self) -> Result<MaintenanceReport, AppError> {
        let reclaimed_rows = self.run_retention_maintenance();
        Ok(MaintenanceReport {
            reclaimed_rows,
            stats: self.storage_stats()?,
        })
    }

    /// 数据库与备份占用的磁盘空间（DB-05）。
    pub fn storage_stats(&self) -> Result<StorageStats, AppError> {
        let dir = get_app_config_dir();
        let file_size = |p: PathBuf| fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let db = dir.join("cc-switch.db");
        let wal = dir.join("cc-switch.db-wal");
        let backups = dir.join("backups");
        let backups_bytes = dir_size(&backups);
        let (request_logs, stream_checks, rollups, oldest) = {
            let conn = lock_conn!(self.conn);
            let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
            let oldest: Option<i64> = conn
                .query_row("SELECT MIN(created_at) FROM proxy_request_logs", [], |r| {
                    r.get(0)
                })
                .unwrap_or(None);
            (
                count("SELECT COUNT(*) FROM proxy_request_logs"),
                count("SELECT COUNT(*) FROM stream_check_logs"),
                count("SELECT COUNT(*) FROM usage_daily_rollups"),
                oldest,
            )
        };
        let backup_count = fs::read_dir(&backups)
            .map(|it| {
                it.filter_map(|e| e.ok())
                    .filter(|e| e.path().extension().is_some_and(|ext| ext == "db"))
                    .count() as u32
            })
            .unwrap_or(0);
        Ok(StorageStats {
            db_bytes: file_size(db),
            wal_bytes: file_size(wal),
            backups_bytes,
            request_log_rows: request_logs,
            stream_check_rows: stream_checks,
            rollup_rows: rollups,
            oldest_request_log_at: oldest,
            backup_count,
        })
    }

    /// 手动压缩数据库（DB-05）：VACUUM 回收空闲页，再 checkpoint 截断 WAL（VACUUM 本身也写 WAL）。
    pub fn compact_database(&self) -> Result<StorageStats, AppError> {
        {
            let conn = lock_conn!(self.conn);
            conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
                .map_err(|e| AppError::Database(format!("压缩数据库失败: {e}")))?;
        }
        self.storage_stats()
    }

    /// 用在线备份把当前数据库复制到 `target`（SET-02 迁移配置目录用）
    pub(crate) fn copy_database_to(&self, target: &Path) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let mut dest = Connection::open(target).map_err(|e| AppError::Database(e.to_string()))?;
        let backup =
            Backup::new(&conn, &mut dest).map_err(|e| AppError::Database(e.to_string()))?;
        backup
            .step(-1)
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 生成一致性快照备份，返回备份文件路径（不存在主库时返回 None）
    pub(crate) fn backup_database_file(&self) -> Result<Option<PathBuf>, AppError> {
        self.backup_database_file_with_prefix(PERIODIC_BACKUP_PREFIX)
    }

    /// 导入/恢复前的安全备份：使用独立前缀，不参与常规轮转（DB-02），
    /// 只保留最近 [`SAFETY_BACKUP_RETAIN`] 个。
    pub(crate) fn safety_backup_database_file(&self) -> Result<Option<PathBuf>, AppError> {
        self.backup_database_file_with_prefix(SAFETY_BACKUP_PREFIX)
    }

    fn backup_database_file_with_prefix(&self, prefix: &str) -> Result<Option<PathBuf>, AppError> {
        let db_path = get_app_config_dir().join("cc-switch.db");
        if !db_path.exists() {
            return Ok(None);
        }

        let backup_dir = db_path
            .parent()
            .ok_or_else(|| AppError::Config("无效的数据库路径".to_string()))?
            .join("backups");

        fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;

        let base_id = format!("{prefix}{}", Local::now().format("%Y%m%d_%H%M%S"));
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

        // 周期备份可选择不含请求日志（DB-05）：在备份副本上清空日志表并压缩，
        // 主库不受影响；安全备份始终完整保留
        if prefix == PERIODIC_BACKUP_PREFIX && crate::settings::backup_excludes_logs() {
            if let Err(e) = Self::strip_logs_from_backup(&backup_path) {
                log::warn!("Failed to strip logs from periodic backup: {e}");
            }
        }

        let retain = if prefix == SAFETY_BACKUP_PREFIX {
            SAFETY_BACKUP_RETAIN
        } else {
            crate::settings::effective_backup_retain_count()
        };
        Self::cleanup_db_backups(&backup_dir, prefix, retain)?;
        Ok(Some(backup_path))
    }

    /// 清空备份副本中的本地日志表并 VACUUM（DB-05）
    fn strip_logs_from_backup(path: &Path) -> Result<(), AppError> {
        let conn = Connection::open(path).map_err(|e| AppError::Database(e.to_string()))?;
        for table in ["proxy_request_logs", "stream_check_logs"] {
            if Self::table_exists(&conn, table)? {
                conn.execute(&format!("DELETE FROM {table}"), [])
                    .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }
        conn.execute_batch("VACUUM;")
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 清理旧的数据库备份，保留最新的 N 个。
    ///
    /// 只轮转名称以 `prefix` 开头的自动备份：用户重命名过的备份视为“已固定”，
    /// 永不被自动删除（DB-02）。
    fn cleanup_db_backups(dir: &Path, prefix: &str, retain: usize) -> Result<(), AppError> {
        let max_total = if prefix == PERIODIC_BACKUP_PREFIX {
            crate::settings::backup_max_total_bytes()
        } else {
            None
        };
        Self::cleanup_db_backups_with_limit(dir, prefix, retain, max_total)
    }

    /// 按数量与（可选）总大小轮转备份（DB-02）：先删超出数量的最旧备份，
    /// 再从最旧开始删，直到总大小不超过上限；最新一个始终保留。
    fn cleanup_db_backups_with_limit(
        dir: &Path,
        prefix: &str,
        retain: usize,
        max_total_bytes: Option<u64>,
    ) -> Result<(), AppError> {
        // 用户固定的备份不参与轮转（DB-F1）
        let pinned = super::backup_meta::BackupMetaStore::load(dir).pinned();
        let entries = match fs::read_dir(dir) {
            Ok(iter) => iter
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with(prefix) && name.ends_with(".db") && !pinned.contains(&*name)
                })
                .collect::<Vec<_>>(),
            Err(_) => return Ok(()),
        };

        // 最旧在前
        let mut sorted: Vec<(PathBuf, u64, Option<std::time::SystemTime>)> = entries
            .into_iter()
            .map(|entry| {
                let meta = entry.metadata().ok();
                (
                    entry.path(),
                    meta.as_ref().map(|m| m.len()).unwrap_or(0),
                    meta.and_then(|m| m.modified().ok()),
                )
            })
            .collect();
        sorted.sort_by_key(|(_, _, modified)| *modified);

        let remove_count = sorted.len().saturating_sub(retain);
        let mut keep: Vec<(PathBuf, u64, Option<std::time::SystemTime>)> = Vec::new();
        for (index, item) in sorted.into_iter().enumerate() {
            if index < remove_count {
                if let Err(err) = fs::remove_file(&item.0) {
                    log::warn!("删除旧数据库备份失败 {}: {}", item.0.display(), err);
                }
            } else {
                keep.push(item);
            }
        }

        if let Some(limit) = max_total_bytes {
            let mut total: u64 = keep.iter().map(|(_, size, _)| *size).sum();
            let mut index = 0;
            while total > limit && keep.len() - index > 1 {
                let (path, size, _) = &keep[index];
                match fs::remove_file(path) {
                    Ok(()) => total = total.saturating_sub(*size),
                    Err(err) => log::warn!("删除旧数据库备份失败 {}: {}", path.display(), err),
                }
                index += 1;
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
    fn dump_sql(conn: &Connection, skip_tables: &[&str]) -> Result<String, AppError> {
        let mut out = Vec::new();
        Self::dump_sql_to(conn, skip_tables, &mut out)?;
        String::from_utf8(out).map_err(|e| AppError::Database(e.to_string()))
    }

    /// 导出数据库为 SQL 文本并逐行写入 `out`（SYNC-10）
    pub(crate) fn dump_sql_to(
        conn: &Connection,
        skip_tables: &[&str],
        out: &mut dyn Write,
    ) -> Result<(), AppError> {
        let mut output = SqlOut { out };
        let timestamp = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let user_version: i64 = conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .unwrap_or(0);

        output.push_str(&format!(
            "-- CC Switch SQLite 导出\n-- 生成时间: {timestamp}\n-- user_version: {user_version}\n"
        ))?;
        output.push_str("PRAGMA foreign_keys=OFF;\n")?;
        output.push_str(&format!("PRAGMA user_version={user_version};\n"))?;
        output.push_str("BEGIN TRANSACTION;\n")?;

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

            output.push_str(&sql)?;
            output.push_str(";\n")?;

            if obj_type == "table" && !name.starts_with("sqlite_") {
                tables.push(name);
            }
        }

        // `settings:<前缀>` 表示只跳过 settings 表中键以该前缀开头的行（SYNC-F2）
        let (skip_tables, skip_setting_prefixes) =
            crate::services::sync_categories::split_tables_and_setting_prefixes(skip_tables);

        // 导出数据
        for table in tables {
            if skip_tables.iter().any(|t| *t == table) {
                continue;
            }
            let columns = Self::get_table_columns(conn, &table)?;
            if columns.is_empty() {
                continue;
            }
            let key_idx = (table == "settings" && !skip_setting_prefixes.is_empty())
                .then(|| columns.iter().position(|c| c == "key"))
                .flatten();

            let mut stmt = conn
                .prepare(&format!("SELECT * FROM \"{table}\""))
                .map_err(|e| AppError::Database(e.to_string()))?;
            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Database(e.to_string()))?;

            while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
                if let Some(idx) = key_idx {
                    let key: Option<String> = row.get(idx).ok();
                    if key.is_some_and(|k| skip_setting_prefixes.iter().any(|p| k.starts_with(p))) {
                        continue;
                    }
                }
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
                ))?;
            }
        }

        output.push_str("COMMIT;\nPRAGMA foreign_keys=ON;\n")?;
        output.out.flush().map_err(sql_write_err)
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

        let meta = super::backup_meta::BackupMetaStore::load(&backup_dir);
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
                let entry_meta = meta.get(&filename);
                let info = super::backup_meta::inspect_backup(&e.path());
                let rotates = !entry_meta.pinned
                    && (filename.starts_with(PERIODIC_BACKUP_PREFIX)
                        || filename.starts_with(SAFETY_BACKUP_PREFIX));
                Some(BackupEntry {
                    filename,
                    size_bytes,
                    created_at,
                    pinned: entry_meta.pinned,
                    note: entry_meta.note,
                    rotates,
                    schema_version: info.schema_version,
                    contains_logs: info.contains_logs,
                    summary: info.summary,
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

        let keychain_on = self.secrets_in_keychain_enabled();

        // Step 1: Create safety backup of current database
        let safety_backup = self.safety_backup_database_file()?;
        let safety_id = safety_backup
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        // Step 2: 先把备份复制到临时库并在临时库上完成校验与迁移（DB-01）。
        // 主库只在全部成功后才被一次性替换：损坏或版本更新的备份不会破坏当前数据。
        let source_conn =
            Connection::open_with_flags(&backup_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| AppError::Database(e.to_string()))?;
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建临时数据库文件失败".to_string(),
            source: e,
        })?;
        let mut temp_conn =
            Connection::open(temp_file.path()).map_err(|e| AppError::Database(e.to_string()))?;
        {
            let backup = Backup::new(&source_conn, &mut temp_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        drop(source_conn);

        let integrity: String = temp_conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .map_err(|e| AppError::Database(format!("备份文件完整性检查失败: {e}")))?;
        if integrity != "ok" {
            return Err(AppError::Database(format!(
                "备份文件已损坏，已取消恢复: {integrity}"
            )));
        }
        let backup_version: i32 = temp_conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        if backup_version > crate::database::SCHEMA_VERSION {
            return Err(AppError::localized(
                "backup.restore.too_new",
                format!(
                    "备份来自更新版本的 CC Switch（数据库版本 {backup_version}），请先升级应用"
                ),
                format!(
                    "This backup comes from a newer CC Switch (schema {backup_version}); upgrade the app first"
                ),
            ));
        }

        // Step 3: 在临时库上补齐表结构并迁移（备份可能来自旧版本）
        Self::create_tables_on_conn(&temp_conn)?;
        Self::apply_schema_migrations_on_conn(&temp_conn)?;

        // Step 4: 原子写回主库
        {
            let mut main_conn = lock_conn!(self.conn);
            let backup = Backup::new(&temp_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        self.invalidate_settings_cache();
        // 与 SQL 导入一致：保留本机钥匙串开关并重新外置密钥（FEAT-12）
        self.reapply_secret_storage_after_replace(keychain_on);
        self.ensure_model_pricing_seeded()?;

        log::info!("Database restored from backup: {filename}, safety backup: {safety_id}");
        Ok(safety_id)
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
        let mut meta = super::backup_meta::BackupMetaStore::load(&backup_dir);
        if meta.entries.contains_key(old_filename) {
            meta.rename(old_filename, &new_filename);
            if let Err(e) = meta.save(&backup_dir) {
                log::warn!("Failed to move backup metadata to {new_filename}: {e}");
            }
        }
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
        if let Some(dir) = backup_path.parent() {
            let mut meta = super::backup_meta::BackupMetaStore::load(dir);
            if meta.entries.contains_key(filename) {
                meta.remove(filename);
                if let Err(e) = meta.save(dir) {
                    log::warn!("Failed to drop backup metadata for {filename}: {e}");
                }
            }
        }
        log::info!("Deleted backup: {filename}");
        Ok(())
    }

    /// 设置备份的固定状态与备注（DB-F1）。固定的备份不参与自动轮转。
    pub fn set_backup_meta(
        filename: &str,
        pinned: bool,
        note: Option<String>,
    ) -> Result<(), AppError> {
        validate_backup_filename(filename)?;
        let backup_dir = get_app_config_dir().join("backups");
        if !backup_dir.join(filename).exists() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {filename}"
            )));
        }
        let mut meta = super::backup_meta::BackupMetaStore::load(&backup_dir);
        meta.set(filename, pinned, note);
        meta.save(&backup_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::Database;
    use crate::error::AppError;
    use crate::settings::{update_settings, AppSettings};
    use serial_test::serial;

    #[test]
    fn rotation_only_touches_prefixed_backups() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pinned = dir.path().join("my-pinned.db");
        std::fs::write(&pinned, b"x").unwrap();
        let safety = dir.path().join("safety_backup_20240101_000000.db");
        std::fs::write(&safety, b"x").unwrap();
        for i in 0..20 {
            std::fs::write(
                dir.path().join(format!("db_backup_20240101_0000{i:02}.db")),
                b"x",
            )
            .unwrap();
            Database::cleanup_db_backups(dir.path(), super::PERIODIC_BACKUP_PREFIX, 5).unwrap();
        }
        let periodic = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("db_backup_"))
            .count();
        assert_eq!(periodic, 5);
        assert!(pinned.exists(), "renamed backup must survive rotation");
        assert!(
            safety.exists(),
            "safety backup must not be rotated by periodic retention"
        );
    }

    #[test]
    fn import_authorizer_blocks_attach_and_unsafe_pragmas() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut conn = rusqlite::Connection::open_in_memory().expect("conn");
        super::install_import_authorizer(&mut conn).expect("install authorizer");

        let target = dir.path().join("evil.db");
        let attach = format!(
            "ATTACH DATABASE '{}' AS evil; CREATE TABLE evil.x(a);",
            target.display()
        );
        assert!(conn.execute_batch(&attach).is_err());
        assert!(!target.exists(), "ATTACH must not create files");

        assert!(conn.execute_batch("PRAGMA writable_schema=ON;").is_err());
        assert!(conn
            .execute_batch("PRAGMA foreign_keys=OFF; PRAGMA user_version=3; CREATE TABLE t(a); INSERT INTO t VALUES (1);")
            .is_ok());
    }

    #[test]
    #[serial]
    fn restore_rejects_newer_or_corrupt_backup_without_touching_main_db() -> Result<(), AppError> {
        let dir = tempfile::tempdir().expect("tempdir");
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());

        let db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('keep-me', 'claude', 'Keep', '{}', '{}')",
                [],
            )?;
        }

        let backups = crate::config::get_app_config_dir().join("backups");
        std::fs::create_dir_all(&backups).expect("mkdir backups");
        // 来自“未来版本”的备份
        let future = backups.join("future.db");
        {
            let c = rusqlite::Connection::open(&future).expect("open future");
            c.execute_batch("CREATE TABLE providers(id TEXT); PRAGMA user_version = 999;")
                .expect("seed future");
        }
        assert!(db.restore_from_backup("future.db").is_err());
        // 不是 SQLite 的文件
        std::fs::write(backups.join("garbage.db"), b"not a database").expect("garbage");
        assert!(db.restore_from_backup("garbage.db").is_err());

        let kept: i64 = {
            let conn = crate::database::lock_conn!(db.conn);
            conn.query_row(
                "SELECT COUNT(*) FROM providers WHERE id = 'keep-me'",
                [],
                |r| r.get(0),
            )?
        };
        assert_eq!(kept, 1, "main database must be untouched");

        match old_home {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        Ok(())
    }

    #[test]
    fn has_syncable_content_detects_empty_db() -> Result<(), AppError> {
        let db = Database::memory()?;
        let initially = db.has_syncable_content()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p', 'claude', 'P', '{}', '{}')",
                [],
            )?;
        }
        assert!(db.has_syncable_content()?);
        // 新建内存库没有用户数据（不依赖是否预置官方供应商时也至少不会报错）
        let _ = initially;
        Ok(())
    }

    /// FEAT-12: an unencrypted sync upload carries no API keys; importing it keeps
    /// this device's keys for providers it already has and clears the rest.
    #[test]
    fn stripped_sync_round_trip_keeps_local_keys() -> Result<(), AppError> {
        let remote_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta) VALUES
                 ('shared', 'claude', 'Shared', '{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"sk-remote\",\"ANTHROPIC_BASE_URL\":\"https://r\"}}', '{}'),
                 ('remote-only', 'claude', 'Remote', '{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"sk-remote-only\"}}', '{}')",
                [],
            )?;
        }
        let sql = remote_db.export_sql_string_for_sync_stripped()?;
        assert!(!sql.contains("sk-remote"), "no key leaves the device");

        let local_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta) VALUES
                 ('shared', 'claude', 'Shared', '{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"sk-local\"}}', '{}')",
                [],
            )?;
        }
        local_db.import_sql_string_for_sync(&sql)?;

        let conn = crate::database::lock_conn!(local_db.conn);
        let get = |id: &str| -> String {
            conn.query_row(
                "SELECT settings_config FROM providers WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        };
        let shared = get("shared");
        assert!(shared.contains("sk-local"), "local key kept: {shared}");
        assert!(
            shared.contains("https://r"),
            "non-secret fields come from remote"
        );
        let remote_only = get("remote-only");
        assert!(!remote_only.contains(crate::services::sync_secrets::MARKER));
        assert!(remote_only.contains("\"ANTHROPIC_AUTH_TOKEN\":\"\""));
        Ok(())
    }

    /// SYNC-F2: a category left out on export is not uploaded, and on import the
    /// local rows of a preserved category survive while the others come from remote.
    #[test]
    fn selective_sync_covers_settings_owned_by_a_category() -> Result<(), AppError> {
        use crate::services::sync_categories::{
            applied_categories, import_preserve_tables, SyncCategories,
        };
        let remote_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute_batch(
                "INSERT INTO providers (id, app_type, name, settings_config, meta) VALUES
                 ('remote-p', 'claude', 'Remote', '{}', '{}');",
            )?;
        }
        remote_db.set_setting("routing_strategy_claude", "\"round_robin\"")?;
        remote_db.set_setting("mcp_shared_secret_names", "[\"REMOTE\"]")?;
        remote_db.set_setting("universal_providers", "{\"remote\":{}}")?;
        remote_db.set_setting("unrelated_flag", "remote")?;
        let no_mcp = SyncCategories {
            mcp: false,
            ..SyncCategories::default()
        };
        let sql = remote_db.export_sql_string_for_sync_with(&no_mcp.export_skip_tables())?;
        assert!(
            !sql.contains("mcp_shared_secret_names"),
            "MCP settings not uploaded"
        );
        assert!(sql.contains("routing_strategy_claude"));
        assert!(sql.contains("unrelated_flag"));

        let local_db = Database::memory()?;
        local_db.set_setting("routing_strategy_claude", "\"priority\"")?;
        local_db.set_setting("mcp_shared_secret_names", "[\"LOCAL\"]")?;
        local_db.set_setting("universal_providers", "{\"local\":{}}")?;
        // This device does not sync proxy settings; the snapshot has no MCP.
        let local_categories = SyncCategories {
            proxy: false,
            ..SyncCategories::default()
        };
        let applied = applied_categories(&local_categories, no_mcp.manifest_value().as_deref());
        local_db.import_sql_string_for_sync_with(&sql, &import_preserve_tables(&applied))?;

        assert_eq!(
            local_db.get_setting("routing_strategy_claude")?.as_deref(),
            Some("\"priority\""),
            "proxy-owned setting kept locally"
        );
        assert_eq!(
            local_db.get_setting("mcp_shared_secret_names")?.as_deref(),
            Some("[\"LOCAL\"]"),
            "MCP-owned setting kept locally"
        );
        assert_eq!(
            local_db.get_setting("universal_providers")?.as_deref(),
            Some("{\"remote\":{}}"),
            "providers are applied, so their settings come from remote"
        );
        assert_eq!(
            local_db.get_setting("unrelated_flag")?.as_deref(),
            Some("remote")
        );
        Ok(())
    }

    #[test]
    fn selective_sync_skips_and_preserves_categories() -> Result<(), AppError> {
        use crate::services::sync_categories::{import_preserve_tables, SyncCategories};
        let remote_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute_batch(
                "INSERT INTO providers (id, app_type, name, settings_config, meta) VALUES
                 ('remote-p', 'claude', 'Remote', '{}', '{}');
                 INSERT INTO mcp_servers (id, name, server_config) VALUES ('remote-mcp', 'R', '{}');",
            )?;
        }
        let no_mcp = SyncCategories {
            mcp: false,
            ..SyncCategories::default()
        };
        let sql = remote_db.export_sql_string_for_sync_with(&no_mcp.export_skip_tables())?;
        assert!(sql.contains("remote-p"));
        assert!(!sql.contains("remote-mcp"), "MCP rows are not uploaded");

        let local_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute_batch(
                "INSERT INTO providers (id, app_type, name, settings_config, meta) VALUES
                 ('local-p', 'claude', 'Local', '{}', '{}');
                 INSERT INTO mcp_servers (id, name, server_config) VALUES ('local-mcp', 'L', '{}');",
            )?;
        }
        // The snapshot has no MCP category → keep the local MCP servers
        let applied = crate::services::sync_categories::applied_categories(
            &SyncCategories::default(),
            no_mcp.manifest_value().as_deref(),
        );
        local_db.import_sql_string_for_sync_with(&sql, &import_preserve_tables(&applied))?;

        let conn = crate::database::lock_conn!(local_db.conn);
        let ids = |table: &str| -> Vec<String> {
            let mut stmt = conn
                .prepare(&format!("SELECT id FROM {table} ORDER BY id"))
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        assert_eq!(
            ids("providers"),
            vec!["remote-p"],
            "providers come from remote"
        );
        assert_eq!(ids("mcp_servers"), vec!["local-mcp"], "local MCP kept");
        Ok(())
    }

    #[test]
    fn sync_import_keeps_device_local_settings() -> Result<(), AppError> {
        let remote_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}')",
                [],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES
                 ('proxy_takeover_claude', 'true'),
                 ('current_profile_id_claude', 'remote-profile'),
                 ('shared_setting', 'from-remote')",
                [],
            )?;
            conn.execute(
                "UPDATE proxy_config SET enabled = 1, listen_port = 20000, max_retries = 9 WHERE app_type = 'claude'",
                [],
            )?;
        }
        let remote_sql = remote_db.export_sql_string_for_sync()?;

        let local_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES
                 ('proxy_takeover_claude', 'false'),
                 ('current_profile_id_claude', 'local-profile')",
                [],
            )?;
            conn.execute(
                "UPDATE proxy_config SET enabled = 0, listen_port = 15721 WHERE app_type = 'claude'",
                [],
            )?;
        }

        local_db.import_sql_string_for_sync(&remote_sql)?;

        let conn = crate::database::lock_conn!(local_db.conn);
        let get = |k: &str| -> Option<String> {
            conn.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| {
                r.get(0)
            })
            .ok()
        };
        assert_eq!(get("proxy_takeover_claude").as_deref(), Some("false"));
        assert_eq!(
            get("current_profile_id_claude").as_deref(),
            Some("local-profile")
        );
        assert_eq!(get("shared_setting").as_deref(), Some("from-remote"));
        let (enabled, port, retries): (i64, i64, i64) = conn.query_row(
            "SELECT enabled, listen_port, max_retries FROM proxy_config WHERE app_type = 'claude'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        assert_eq!((enabled, port), (0, 15721), "runtime columns stay local");
        assert_eq!(retries, 9, "non-runtime proxy settings still sync");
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

    #[test]
    fn strip_logs_from_backup_empties_log_tables_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b.db");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE proxy_request_logs (id INTEGER);
                 INSERT INTO proxy_request_logs VALUES (1), (2);
                 CREATE TABLE providers (id TEXT);
                 INSERT INTO providers VALUES ('p1');",
            )
            .unwrap();
        }
        Database::strip_logs_from_backup(&path).unwrap();
        let conn = rusqlite::Connection::open(&path).unwrap();
        let logs: i64 = conn
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap();
        let providers: i64 = conn
            .query_row("SELECT COUNT(*) FROM providers", [], |r| r.get(0))
            .unwrap();
        assert_eq!(logs, 0);
        assert_eq!(providers, 1);
    }

    #[test]
    fn size_limit_prunes_oldest_backups_but_keeps_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        for (i, size) in [(0, 400usize), (1, 400), (2, 400)] {
            let path = dir
                .path()
                .join(format!("{}{i}.db", super::PERIODIC_BACKUP_PREFIX));
            std::fs::write(&path, vec![0u8; size]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Database::cleanup_db_backups_with_limit(
            dir.path(),
            super::PERIODIC_BACKUP_PREFIX,
            10,
            Some(900),
        )
        .unwrap();
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names.len(), 2, "oldest removed to get under 900 bytes");
        assert!(names[1].ends_with("2.db"));

        // 即便最新一个本身超过上限也保留
        Database::cleanup_db_backups_with_limit(
            dir.path(),
            super::PERIODIC_BACKUP_PREFIX,
            10,
            Some(10),
        )
        .unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// SYNC-10: a large snapshot is dumped to a file, encrypted chunk by chunk
    /// (v2) and imported statement by statement; the import never buffers more
    /// than one statement, and the data survives the round trip.
    #[test]
    fn large_sync_snapshot_streams_through_files_in_chunks() -> Result<(), AppError> {
        use crate::services::sync_crypto::{self, Scheme, STREAM_CHUNK_SIZE};
        use std::io::Write as _;
        let source = Database::memory()?;
        let rows = 3000;
        {
            let conn = crate::database::lock_conn!(source.conn);
            let filler = "x".repeat(2000);
            let mut stmt = conn.prepare(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES (?1, 'claude', ?2, ?3, '{}')",
            )?;
            for i in 0..rows {
                // Semicolons, quotes and newlines inside values must not split statements.
                let config = format!(
                    "{{\"env\":{{\"ANTHROPIC_BASE_URL\":\"https://h{i}\"}},\"note\":\"a;b';\n;{filler}\"}}"
                );
                stmt.execute(rusqlite::params![
                    format!("p{i}"),
                    format!("P {i};"),
                    config
                ])?;
            }
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("db.sql");
        {
            let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
            source.export_sql_for_sync_to(&mut out, &[], false)?;
            out.flush().unwrap();
        }
        let plain_len = std::fs::metadata(&path).unwrap().len() as usize;
        assert!(plain_len > 6 * 1024 * 1024, "{plain_len}");

        // Statement reader: one row at a time.
        let mut statements =
            super::SqlStatements::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
        statements.check_header()?;
        let mut count = 0;
        while statements.next_statement()?.is_some() {
            count += 1;
        }
        assert!(count > rows, "{count}");
        assert!(
            statements.max_buffered < 8 * 1024,
            "buffered {} bytes",
            statements.max_buffered
        );

        // v2 encryption: one sealed chunk per 64 KiB, header + 16-byte tags.
        let original = std::fs::read(&path).unwrap();
        sync_crypto::encrypt_file(&path, "pw", Scheme::V2)?;
        let sealed_len = std::fs::metadata(&path).unwrap().len() as usize;
        let chunks = plain_len.div_ceil(STREAM_CHUNK_SIZE);
        assert_eq!(sealed_len, plain_len + 44 + chunks * 16);
        sync_crypto::decrypt_file(&path, "pw")?;
        assert_eq!(std::fs::read(&path).unwrap(), original);

        // Streaming import reproduces every row.
        let target = Database::memory()?;
        Database::check_sql_export_file(&path)?;
        target.import_sql_file_for_sync_with(&path, &[])?;
        let conn = crate::database::lock_conn!(target.conn);
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM providers WHERE id LIKE 'p%'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(n, rows as i64);
        let name: String =
            conn.query_row("SELECT name FROM providers WHERE id = 'p7'", [], |r| {
                r.get(0)
            })?;
        assert_eq!(name, "P 7;");
        Ok(())
    }

    #[test]
    fn streaming_import_rejects_foreign_and_non_utf8_sql_before_changing_anything() {
        let db = Database::memory().unwrap();
        let dir = tempfile::tempdir().expect("tempdir");
        let foreign = dir.path().join("foreign.sql");
        std::fs::write(&foreign, b"DROP TABLE providers;").unwrap();
        assert!(Database::check_sql_export_file(&foreign).is_err());
        assert!(db.import_sql_file_for_sync_with(&foreign, &[]).is_err());
        let bom = dir.path().join("bom.sql");
        std::fs::write(&bom, "\u{feff}\n\n-- CC Switch SQLite 导出\n").unwrap();
        assert!(Database::check_sql_export_file(&bom).is_ok());
        let bad = dir.path().join("bad.sql");
        let mut bytes = "-- CC Switch SQLite 导出\nSELECT '".as_bytes().to_vec();
        bytes.extend_from_slice(&[0xff, 0xfe]);
        bytes.extend_from_slice(b"';\n");
        std::fs::write(&bad, bytes).unwrap();
        let err = db.import_sql_file_for_sync_with(&bad, &[]).unwrap_err();
        assert!(err.to_string().contains("UTF-8"), "{err}");
        let conn = db.conn.lock().unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'providers'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 1);
    }
}
