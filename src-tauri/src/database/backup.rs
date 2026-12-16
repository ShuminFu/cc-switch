//! 数据库备份和恢复
//!
//! 提供 SQL 导出/导入和二进制快照备份功能。

use super::dao::proxy::{LEGACY_PROXY_CLIENT_TOKEN_SETTING_KEY, PROXY_ACCESS_TOKEN_SETTING_KEY};
use super::{lock_conn, Database, SCHEMA_VERSION};
use crate::config::get_app_config_dir;
use crate::error::AppError;
use crate::secrets::provider_vault;
use chrono::{Local, Utc};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use tempfile::{Builder, NamedTempFile};

const CC_SWITCH_SQL_EXPORT_HEADER: &str = "-- CC Switch SQLite 导出";

/// Bound combined INSERT batches while still amortizing statement parsing.
/// A row larger than this cap is emitted alone because it cannot be split.
const INSERT_BATCH_MAX_ROWS: usize = 200;
const INSERT_BATCH_MAX_BYTES: usize = 1024 * 1024;

/// Serialize every operation that observes or mutates the database-backup
/// directory. Always acquire this guard before `Database.conn`.
static BACKUP_FILE_OPERATION_LOCK: Mutex<()> = Mutex::new(());
type BackupFileOperationGuard = MutexGuard<'static, ()>;

fn lock_backup_file_operations() -> Result<BackupFileOperationGuard, AppError> {
    BACKUP_FILE_OPERATION_LOCK
        .lock()
        .map_err(|e| AppError::Database(format!("Backup file operation lock failed: {e}")))
}

/// `dump_sql` 会写出的 PRAGMA。其余 PRAGMA 一律拒绝——`temp_store_directory`
/// 能把临时文件重定向到任意目录，`writable_schema` 能绕过 schema 完整性检查。
const IMPORT_ALLOWED_PRAGMAS: &[&str] = &["foreign_keys", "user_version"];

/// 执行外部 SQL 期间的 authorizer：拒绝一切能**离开临时数据库文件**的动作。
///
/// 头部校验（`validate_cc_switch_sql_export`）只比较一个注释前缀，任何人都能在
/// 合法前缀后面接着写别的语句。`ATTACH DATABASE '/path/x.db'` 的副作用发生在
/// 暂存库的 schema 校验之前，导入即使最终失败，文件也已经被创建；而 `settings`
/// 表不在 `SYNC_SKIP_TABLES` / `SYNC_PRESERVE_TABLES` 之列，WebDAV/S3 同步会走
/// 同一条 `import_sql_string_inner`，所以这条路径的输入不可信。
///
/// 为什么是 authorizer 而不是「扫描 ATTACH 关键字」：字符串扫描会被 `/*x*/ATTACH`、
/// 大小写、换行绕过，还漏掉 `VACUUM INTO`。authorizer 在 prepare 阶段按**解析结果**
/// 回调，绕不过语法层。
///
/// 为什么是「拒绝越界动作」而不是「只放行 dump_sql 的语句」：这段 SQL 跑在
/// `NamedTempFile` 建的一次性库上，而那个库的全部内容本来就由这份 SQL 决定。
/// 因此 `DELETE` / `DROP` / `UPDATE` 给不了攻击者任何新东西——**唯一有意义的边界
/// 是那个临时文件本身**。按 dump_sql 的产物做严格白名单只会带来误伤风险（用户
/// 库里出现一种没预料到的对象就恢复不了备份），却不多挡任何攻击。
///
/// 越界动作是实测出来的，不是推断的：
/// - `ATTACH DATABASE 'x'`、`VACUUM INTO 'x'`、裸 `VACUUM` **三者都**报
///   `AuthAction::Attach`，所以拒 `Attach` 一条即可覆盖
/// - 文件后端的虚拟表模块（`csvfile`、`zipfile` 等）能读写任意路径 → 拒 vtable
/// - `Unknown` 是 rusqlite 对未识别动作码的兜底 → 未知即拒，将来 SQLite 新增的
///   跨文件语句会默认落进这里，不依赖有人记得回来补名单
fn import_authorizer(context: rusqlite::hooks::AuthContext<'_>) -> rusqlite::hooks::Authorization {
    use rusqlite::hooks::{AuthAction, Authorization};

    let escapes_temp_db = match context.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => true,
        AuthAction::CreateVtable { .. } | AuthAction::DropVtable { .. } => true,
        AuthAction::Unknown { .. } => true,
        AuthAction::Pragma { pragma_name, .. } => !IMPORT_ALLOWED_PRAGMAS
            .iter()
            .any(|allowed| pragma_name.eq_ignore_ascii_case(allowed)),
        _ => false,
    };

    if escapes_temp_db {
        // SQLite 只会回一句 "not authorized"，不记日志就无从知道是哪条语句被拦。
        log::warn!("SQL 导入拒绝了越界语句: {:?}", context.action);
        Authorization::Deny
    } else {
        Authorization::Allow
    }
}

/// Tables whose rows are synced between devices (WebDAV/S3) as-is.
///
/// Every table the app creates must be listed in exactly one of
/// [`SYNC_SYNCED_TABLES`] or [`SYNC_SKIP_TABLES`]; a unit test enforces this so
/// that new tables are classified deliberately.
///
/// `settings` and `proxy_config` are synced, but their device-local keys and
/// columns are kept from the importing device (see the device-scoped keys in
/// [`super::setting_keys::SETTING_KEYS`] and [`PROXY_CONFIG_DEVICE_COLUMNS`]).
///
/// It also decides which table writes trigger an auto-sync upload
/// (CCS-084, [`crate::services::sync_protocol::should_trigger_auto_sync_for_table`]),
/// so export, import and auto-sync cannot drift apart.
pub(crate) const SYNC_SYNCED_TABLES: &[&str] = &[
    "providers",
    "provider_endpoints",
    "mcp_servers",
    "prompts",
    "skills",
    "skill_repos",
    "settings",
    "proxy_config",
    "model_pricing",
    "profiles",
];

/// Tables whose data rows are skipped when exporting for WebDAV sync.
pub(crate) const SYNC_SKIP_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "provider_health",
    "proxy_live_backup",
    "usage_daily_rollups",
    // Absolute local file paths and byte offsets of this device's session logs.
    "session_log_sync",
    "session_usage_dedup",
    // Deletions recorded on this device (DB-20); schema not exported either.
    super::sync_rows::TOMBSTONE_TABLE,
];

/// Tables cc-switch itself creates (synced or local-only), i.e. tables whose
/// orphan rows [`Database::enforce_foreign_keys`] may delete from an import.
fn is_known_import_table(name: &str) -> bool {
    SYNC_SYNCED_TABLES
        .iter()
        .chain(SYNC_SKIP_TABLES)
        .any(|t| t.eq_ignore_ascii_case(name))
}

/// Tables whose local data is preserved from the live database during WebDAV import.
/// Excludes ephemeral tables like provider_health that can safely rebuild at runtime.
pub(crate) const SYNC_PRESERVE_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync",
    "session_usage_dedup",
    super::sync_rows::TOMBSTONE_TABLE,
];

/// Tables whose current rows are kept when restoring a local `.db` backup:
/// the original live-config backups must stay consistent with the takeover
/// state of the live files on disk, which a restore does not touch.
const RESTORE_PRESERVE_TABLES: &[&str] = &["proxy_live_backup", super::sync_rows::TOMBSTONE_TABLE];

/// Local usage/statistics tables a backup restore keeps by default (DB-42):
/// restoring yesterday's backup to undo a provider edit must not silently
/// discard the request logs and cost history recorded since.
const RESTORE_PRESERVE_USAGE_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "usage_daily_rollups",
    // The import cursors and the session dedup ledger must match the
    // preserved rows.
    "session_log_sync",
    "session_usage_dedup",
];

/// Device-scoped `settings` keys that migrating an imported SQL file writes
/// about the imported data itself (the skills SSOT migration of an old
/// export). An import keeps the file's values instead of this device's.
const IMPORT_MIGRATION_SETTING_KEYS: &[&str] = &[
    "skills_ssot_migration_pending",
    "skills_ssot_migration_snapshot",
];

/// `proxy_config` columns that describe this device's proxy/takeover state.
/// They are never taken from a sync download or a restored backup.
const PROXY_CONFIG_DEVICE_COLUMNS: &[&str] = &[
    "enabled",
    "proxy_enabled",
    "listen_address",
    "listen_port",
    "live_takeover_active",
];

/// `proxy_config` columns switched off on imported rows that have no local
/// counterpart, so a download never turns takeover on by itself.
const PROXY_CONFIG_TAKEOVER_FLAGS: &[&str] = &["enabled", "proxy_enabled", "live_takeover_active"];

// Device-local `settings` keys and prefixes come from the key registry
// (`super::setting_keys`, DB-28).

/// Device-local secrets: never written to ANY SQL export (sync snapshot or
/// user backup file) and kept from the live database on every path that
/// replaces it (SQL import, sync download, `.db` restore).
///
/// The proxy listener access token is a LAN credential. The running
/// `AccessGuard` captured it at proxy start, so taking another device's (or an
/// older backup's) value would make the UI show a token the guard rejects.
///
/// The vault id names this database's keychain entries (CCS-046): another
/// device's or another database's id must never be adopted, and it never
/// leaves the device.
const DEVICE_SECRET_SETTINGS_KEYS: &[&str] = &[
    PROXY_ACCESS_TOKEN_SETTING_KEY,
    LEGACY_PROXY_CLIENT_TOKEN_SETTING_KEY,
    super::VAULT_ID_SETTING_KEY,
];

/// Origin of a database backup file. The kind is encoded in the file name so
/// that rotation can treat each kind separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BackupKind {
    /// Periodic automatic backup (`db_backup_<ts>.db`, the historical name).
    Auto,
    /// Created by the user from the backup manager. Never rotated.
    Manual,
    /// Taken right before an import, sync download or restore replaces the DB.
    Safety,
    /// Taken before a schema migration or a database rebuild.
    PreMigration,
}

impl BackupKind {
    const ALL: [BackupKind; 4] = [
        BackupKind::Auto,
        BackupKind::Manual,
        BackupKind::Safety,
        BackupKind::PreMigration,
    ];

    fn prefix(self) -> &'static str {
        match self {
            BackupKind::Auto => "db_backup_",
            BackupKind::Manual => "db_manual_",
            BackupKind::Safety => "db_safety_",
            BackupKind::PreMigration => "db_premigration_",
        }
    }

    /// Manual backups are kept until the user deletes them; the other kinds
    /// are rotated, each within its own pool.
    fn is_rotated(self) -> bool {
        !matches!(self, BackupKind::Manual)
    }

    /// Classify a backup file name. Returns `None` for user-named (renamed)
    /// backups, which are never rotated.
    pub(crate) fn from_filename(filename: &str) -> Option<Self> {
        let stem = filename.strip_suffix(".db")?;
        Self::ALL.into_iter().find(|kind| {
            stem.strip_prefix(kind.prefix())
                .is_some_and(is_backup_timestamp_suffix)
        })
    }
}

/// Matches `YYYYMMDD_HHMMSS`, optionally followed by `_<n>`.
fn is_backup_timestamp_suffix(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    if bytes.len() < 15 {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(u8::is_ascii_digit);
    if !digits(0..8) || bytes[8] != b'_' || !digits(9..15) {
        return false;
    }
    match &rest[15..] {
        "" => true,
        tail => tail
            .strip_prefix('_')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
    }
}

/// SQL predicate (on column `key`) selecting device-local secret keys.
fn device_secret_settings_predicate() -> String {
    let keys = DEVICE_SECRET_SETTINGS_KEYS
        .iter()
        .map(|k| format!("'{k}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("key IN ({keys})")
}

/// SQL predicate (on column `key`) selecting the snippet rows of apps without
/// common config: never exported, they may hold credentials (CCS-063).
fn unused_config_snippet_predicate() -> String {
    let keys = Database::unused_config_snippet_keys()
        .iter()
        .map(|k| format!("'{}'", k.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(", ");
    if keys.is_empty() {
        "0".to_string()
    } else {
        format!("key IN ({keys})")
    }
}

/// SQL predicate (on column `key`) selecting device-local settings keys.
fn device_settings_predicate() -> String {
    let keys = super::setting_keys::device_keys()
        .map(|k| format!("'{k}'"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut clauses = vec![format!("key IN ({keys})")];
    for prefix in super::setting_keys::device_prefixes() {
        let escaped = prefix.replace('_', "\\_");
        clauses.push(format!("key LIKE '{escaped}%' ESCAPE '\\'"));
    }
    clauses.join(" OR ")
}

/// Where a backup is written and how its pool is rotated.
struct BackupTarget {
    config_dir: PathBuf,
    retain: usize,
    kind: BackupKind,
}

impl BackupTarget {
    /// The app's config dir and the user's retention setting.
    fn current(kind: BackupKind) -> Self {
        Self {
            config_dir: get_app_config_dir(),
            retain: crate::settings::effective_backup_retain_count(),
            kind,
        }
    }
}

/// A database backup entry for the UI
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: String, // ISO 8601
}

/// Rewrite a `sqlite_master` CREATE TABLE / CREATE [UNIQUE] INDEX statement so
/// the object is created in `schema` (DB-43). SQLite stores these statements
/// normalized (`CREATE` uppercase, no `IF NOT EXISTS`, no `TEMP`), so the
/// object name follows the keyword prefix; unqualified table references in an
/// index resolve to the index's own schema.
fn qualify_create_statement(sql: &str, kind: &str, name: &str, schema: &str) -> Option<String> {
    let prefixes: &[&str] = match kind {
        "table" => &["CREATE TABLE "],
        "index" => &["CREATE UNIQUE INDEX ", "CREATE INDEX "],
        "trigger" => &["CREATE TRIGGER "],
        _ => return None,
    };
    let trimmed = sql.trim_start();
    let prefix = prefixes.iter().find(|p| {
        trimmed
            .get(..p.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(p))
    })?;
    let rest = trimmed[prefix.len()..].trim_start();
    // The object name (bare or quoted with "", [] or ``) must come next.
    let quoted = name.replace('"', "\"\"");
    let names_match = [
        name.to_string(),
        format!("\"{quoted}\""),
        format!("[{name}]"),
        format!("`{name}`"),
    ]
    .iter()
    .any(|candidate| {
        rest.get(..candidate.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(candidate))
    });
    if !names_match {
        return None;
    }
    // Keep the name token as written: SQLite stores the statement from the
    // unqualified name on, so the copy's DDL text matches the original.
    Some(format!("{prefix}{schema}.{rest}"))
}

impl Database {
    /// 导出为 SQLite 兼容的 SQL 文本（内存字符串，完整导出）
    pub fn export_sql_string(&self) -> Result<String, AppError> {
        let mut out = Vec::new();
        self.export_sql_to(&mut out)?;
        Self::dump_bytes_into_string(out)
    }

    /// Full export streamed into `out` (DB-12: the dump is never held in memory
    /// as a whole when `out` is a file).
    fn export_sql_to(&self, out: &mut dyn std::io::Write) -> Result<(), AppError> {
        let snapshot = self.snapshot_to_memory()?;
        Self::delete_settings_matching(&snapshot, &device_secret_settings_predicate())?;
        Self::delete_settings_matching(&snapshot, &unused_config_snippet_predicate())?;
        let (placeholders, blanked) = Self::prepare_export_secrets(&snapshot)?;
        let warning = Self::vault_warning(placeholders, blanked);
        Self::dump_sql_to(&snapshot, &[], warning.as_deref(), out)
    }

    fn dump_bytes_into_string(out: Vec<u8>) -> Result<String, AppError> {
        // Every value is written as valid UTF-8 (invalid TEXT is hex-encoded).
        String::from_utf8(out).map_err(|e| AppError::Database(format!("导出内容编码错误: {e}")))
    }

    /// Delete `settings` rows matching `predicate` (no-op without the table).
    fn delete_settings_matching(conn: &Connection, predicate: &str) -> Result<(), AppError> {
        if Self::table_exists(conn, "settings")? {
            conn.execute(&format!("DELETE FROM settings WHERE {predicate}"), [])
                .map_err(|e| AppError::Database(format!("清理设备本地设置失败: {e}")))?;
        }
        Ok(())
    }

    /// Export SQL for sync (WebDAV), skipping local-only tables' data
    pub fn export_sql_string_for_sync(&self) -> Result<String, AppError> {
        // DB-43: copy only the synced tables' rows (log tables are skipped by
        // the dump anyway), so the main lock is held for the config tables,
        // not for the whole database.
        let snapshot = self.snapshot_to_memory_without_rows_of(SYNC_SKIP_TABLES)?;
        // Device-local settings (outbound proxy URL, profile pointers, one-shot
        // migration state, proxy access token) never leave this device.
        Self::delete_settings_matching(&snapshot, &device_settings_predicate())?;
        Self::delete_settings_matching(&snapshot, &unused_config_snippet_predicate())?;
        let (placeholders, blanked) = Self::prepare_export_secrets(&snapshot)?;
        let warning = Self::vault_warning(placeholders, blanked);
        let mut out = Vec::new();
        Self::dump_sql_to(&snapshot, SYNC_SKIP_TABLES, warning.as_deref(), &mut out)?;
        Self::dump_bytes_into_string(out)
    }

    // ─── Provider API-key vault (DB-02): export / import ──────

    /// Stored provider configs of `conn`: `(app, id, config)`, including the
    /// universal providers (app `universal`).
    fn secret_rows_of(
        conn: &Connection,
    ) -> Result<Vec<(String, String, serde_json::Value)>, AppError> {
        let mut out = Vec::new();
        if Self::table_exists(conn, "providers")? {
            let mut stmt = conn
                .prepare("SELECT app_type, id, settings_config FROM providers")
                .map_err(|e| AppError::Database(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    // Non-text configs (never written by the app) are skipped
                    // like unparsable ones instead of failing the export.
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get_ref(2)?.as_str().ok().map(str::to_owned),
                    ))
                })
                .map_err(|e| AppError::Database(e.to_string()))?;
            for row in rows {
                let (app, id, json) = row.map_err(|e| AppError::Database(e.to_string()))?;
                let Some(json) = json else { continue };
                if let Ok(value) = serde_json::from_str(&json) {
                    out.push((app, id, value));
                }
            }
        }
        for (id, value) in Self::universal_rows_of(conn)? {
            out.push((provider_vault::UNIVERSAL_APP.to_string(), id, value));
        }
        Ok(out)
    }

    fn universal_rows_of(
        conn: &Connection,
    ) -> Result<serde_json::Map<String, serde_json::Value>, AppError> {
        if !Self::table_exists(conn, "settings")? {
            return Ok(serde_json::Map::new());
        }
        let json: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'universal_providers'",
                [],
                |row| row.get(0),
            )
            .ok();
        Ok(
            match json.and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok()) {
                Some(serde_json::Value::Object(map)) => map,
                _ => serde_json::Map::new(),
            },
        )
    }

    /// Write changed configs back into `conn` (a snapshot or staging copy).
    fn write_secret_rows(
        conn: &Connection,
        changed: &[(String, String, serde_json::Value)],
    ) -> Result<(), AppError> {
        let mut universal = Self::universal_rows_of(conn)?;
        let mut universal_changed = false;
        for (app, id, value) in changed {
            if app == provider_vault::UNIVERSAL_APP {
                universal.insert(id.clone(), value.clone());
                universal_changed = true;
                continue;
            }
            let json =
                serde_json::to_string(value).map_err(|e| AppError::Database(e.to_string()))?;
            conn.execute(
                "UPDATE providers SET settings_config = ?1 WHERE id = ?2 AND app_type = ?3",
                rusqlite::params![json, id, app],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }
        if universal_changed {
            let json =
                serde_json::to_string(&universal).map_err(|e| AppError::Database(e.to_string()))?;
            conn.execute(
                "UPDATE settings SET value = ?1 WHERE key = 'universal_providers'",
                [json],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }
        Ok(())
    }

    /// Export with the vault on: the snapshot keeps placeholders and loses any
    /// secret still stored inline, so an export or a sync bundle never holds a
    /// resolved secret. Returns `(placeholders, blanked)` for the warning.
    fn prepare_export_secrets(snapshot: &Connection) -> Result<(usize, usize), AppError> {
        let enabled = provider_vault::enabled();
        let mut placeholders = 0;
        let mut blanked = 0;
        let mut changed = Vec::new();
        for (app, id, value) in Self::secret_rows_of(snapshot)? {
            let value = if enabled {
                let (redacted, n) = provider_vault::redact_for_export(&value);
                if n > 0 {
                    blanked += n;
                    changed.push((app, id, redacted.clone()));
                }
                redacted
            } else {
                value
            };
            placeholders += provider_vault::placeholder_refs(&value).len();
        }
        Self::write_secret_rows(snapshot, &changed)?;
        Ok((placeholders, blanked))
    }

    /// The vault warning written below the export header (the header must stay
    /// first: imports check it).
    fn vault_warning(placeholders: usize, blanked: usize) -> Option<String> {
        if placeholders == 0 && blanked == 0 {
            return None;
        }
        Some(provider_vault::export_warning_comment(
            placeholders,
            blanked,
        ))
    }

    /// Whether an imported database needs [`Self::adapt_imported_secrets`].
    pub(crate) fn imported_secrets_need_adapting(target: &Connection) -> Result<bool, AppError> {
        if provider_vault::enabled() {
            return Ok(true);
        }
        Ok(Self::secret_rows_of(target)?
            .iter()
            .any(|(_, _, v)| provider_vault::contains_placeholder(v)))
    }

    /// Adapt the provider secrets of an imported database (`target`, not yet
    /// live) to this device before it replaces the live one: placeholders this
    /// keychain cannot resolve take the key this device already has for the
    /// same provider (`local`); with the vault on, inline keys move to the
    /// keychain; with it off, resolvable placeholders are inlined. Returns the
    /// number of secrets that stay unresolved (keys to re-enter).
    pub(crate) fn adapt_imported_secrets(
        local: Option<&Connection>,
        target: &Connection,
    ) -> Result<usize, AppError> {
        if !Self::imported_secrets_need_adapting(target)? {
            return Ok(0);
        }
        let enabled = provider_vault::enabled();
        let incoming = Self::secret_rows_of(target)?;
        let local_rows: std::collections::HashMap<(String, String), serde_json::Value> = match local
        {
            Some(conn) => Self::secret_rows_of(conn)?
                .into_iter()
                .map(|(app, id, v)| ((app, id), v))
                .collect(),
            None => Default::default(),
        };
        // CCS-046: this database's keychain namespace (the live database's,
        // or the target's own after its device-local settings were kept).
        let backend = &provider_vault::ScopedBackend::new(match local {
            Some(conn) => Self::read_vault_namespace(conn),
            None => Self::read_vault_namespace(target),
        });
        let mut unresolved = 0;
        let mut changed = Vec::new();
        for (app, id, value) in incoming {
            let local_value = local_rows.get(&(app.clone(), id.clone()));
            let (adapted, missing) =
                provider_vault::adapt_imported(enabled, backend, &app, &id, &value, local_value);
            unresolved += missing.len();
            if adapted != value {
                changed.push((app, id, adapted));
            }
        }
        Self::write_secret_rows(target, &changed)?;
        if unresolved > 0 {
            log::warn!(
                "[Vault] Imported data holds {unresolved} provider secret(s) that are not in this device's keychain; re-enter those API keys"
            );
        }
        Ok(unresolved)
    }

    /// 导出为 SQLite 兼容的 SQL 文本
    pub fn export_sql(&self, target_path: &Path) -> Result<(), AppError> {
        // DB-12: the dump is streamed into the target, so peak memory does not
        // grow with the log table. It goes through the config module's atomic
        // write (SEC-05: new files are 0600) so symlinked targets, the Windows
        // ReplaceFileW retry, the parent fsync and the Flatpak in-place fallback
        // (decision 3) apply here as everywhere else.
        crate::config::atomic_write_secret_with(target_path, &mut |w| self.export_sql_to(w))
    }

    /// 从 SQL 文件导入，返回生成的备份 ID（若无备份则为空字符串）
    pub fn import_sql(&self, source_path: &Path) -> Result<String, AppError> {
        self.import_sql_with_options(source_path, true)
    }

    /// 从 SQL 字符串导入，返回生成的备份 ID（若无备份则为空字符串）
    ///
    /// Keeps this device's usage history (the import UI's default, CCS-068);
    /// see [`Self::import_sql_string_with_options`].
    pub fn import_sql_string(&self, sql_raw: &str) -> Result<String, AppError> {
        self.import_sql_string_with_options(sql_raw, true)
    }

    /// [`Self::import_sql`] with the keep/replace choice for local usage
    /// history (`keep_usage_history = false` takes the file's logs and
    /// statistics instead).
    pub fn import_sql_with_options(
        &self,
        source_path: &Path,
        keep_usage_history: bool,
    ) -> Result<String, AppError> {
        if !source_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "SQL 文件不存在: {}",
                source_path.display()
            )));
        }
        let sql_raw = fs::read_to_string(source_path).map_err(|e| AppError::io(source_path, e))?;
        self.import_sql_string_with_options(
            sql_raw.trim_start_matches('\u{feff}'),
            keep_usage_history,
        )
    }

    /// CCS-068: a manual SQL import is a restore from another device. Like
    /// [`Self::restore_from_backup_with_options`] it keeps this device's
    /// live-config backups (`proxy_live_backup`), tombstones, proxy/takeover
    /// columns and device-local settings, so the next start does not write
    /// the other device's backed-up live files over this device's
    /// (`recover_from_crash`). With `keep_usage_history` this device's usage
    /// logs, rollups and session import cursors are kept too.
    pub fn import_sql_string_with_options(
        &self,
        sql_raw: &str,
        keep_usage_history: bool,
    ) -> Result<String, AppError> {
        let mut preserved: Vec<&str> = RESTORE_PRESERVE_TABLES.to_vec();
        if keep_usage_history {
            preserved.extend_from_slice(RESTORE_PRESERVE_USAGE_TABLES);
        }
        self.import_sql_string_inner(sql_raw, &preserved, true)
    }

    /// Import SQL generated for sync, then restore local-only tables from the
    /// current live database before replacing it.
    pub(crate) fn import_sql_string_for_sync(&self, sql_raw: &str) -> Result<String, AppError> {
        self.import_sql_string_inner(sql_raw, SYNC_PRESERVE_TABLES, true)
    }

    /// Import into a scratch database (sync preview): same validation and
    /// authorizer, but no safety backup of the app's database file.
    pub(crate) fn import_sql_string_inner_no_backup(&self, sql_raw: &str) -> Result<(), AppError> {
        self.import_sql_string_inner(sql_raw, &[], false)
            .map(|_| ())
    }

    fn import_sql_string_inner(
        &self,
        sql_raw: &str,
        preserve_tables: &[&str],
        make_backup: bool,
    ) -> Result<String, AppError> {
        self.import_sql_string_inner_with_hook(sql_raw, preserve_tables, make_backup, || Ok(()))
    }

    fn import_sql_string_inner_with_hook<F>(
        &self,
        sql_raw: &str,
        preserve_tables: &[&str],
        make_backup: bool,
        on_staging_ready: F,
    ) -> Result<String, AppError>
    where
        F: FnOnce() -> Result<(), AppError>,
    {
        let sql_content = sql_raw.trim_start_matches('\u{feff}');
        Self::validate_cc_switch_sql_export(sql_content)?;

        // 在临时数据库执行导入，确保失败不会污染主库
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建临时数据库文件失败".to_string(),
            source: e,
        })?;
        let temp_path = temp_file.path().to_path_buf();
        let mut temp_conn =
            Connection::open(&temp_path).map_err(|e| AppError::Database(e.to_string()))?;
        // SQLite Backup copies the source database header into the destination.
        // Configure the empty staging database before creating any tables so a
        // SQL import cannot downgrade the main DB from incremental vacuum to NONE.
        temp_conn
            .execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(format!("设置暂存库 auto_vacuum 失败: {e}")))?;

        // authorizer 只覆盖外部 SQL，执行完立刻摘掉：紧随其后的
        // `create_tables_on_conn` / `apply_schema_migrations_on_conn` 是本程序自己的
        // schema 维护语句，不属于需要设防的输入，没必要让它们也过一遍守卫。
        // rusqlite 0.41: installing the hook can fail; never run the dump unguarded.
        temp_conn
            .authorizer(Some(import_authorizer))
            .map_err(|e| AppError::Database(format!("安装 SQL 导入守卫失败: {e}")))?;
        let batch_result = temp_conn.execute_batch(sql_content);
        temp_conn
            .authorizer(
                None::<fn(rusqlite::hooks::AuthContext<'_>) -> rusqlite::hooks::Authorization>,
            )
            .map_err(|e| AppError::Database(format!("移除 SQL 导入守卫失败: {e}")))?;
        batch_result.map_err(|e| AppError::Database(format!("执行 SQL 导入失败: {e}")))?;
        if !temp_conn.is_autocommit() {
            let _ = temp_conn.execute_batch("ROLLBACK;");
            return Err(AppError::localized(
                "backup.sql.incomplete_transaction",
                "SQL 备份事务未完成，文件可能已截断。",
                "The SQL backup transaction is incomplete; the file may be truncated.",
            ));
        }

        // Validate the schema produced by the input itself before migrations
        // can create missing tables and accidentally make a truncated file look valid.
        Self::validate_imported_schema(&temp_conn)?;

        // The file's triggers must not fire while migrations rewrite rows.
        Self::drop_all_triggers(&temp_conn)?;
        // 补齐缺失表/索引并执行迁移
        Self::create_tables_on_conn(&temp_conn)?;
        Self::apply_schema_migrations_on_conn(&temp_conn)?;
        // CCS-033: the file's own definitions of the app tables (extra CHECK
        // constraints, UNIQUE indexes) must not reach the live DB either.
        super::canonical_schema::canonicalize_app_tables(&temp_conn)?;
        // The file's own triggers must not reach the live DB, nor fire while
        // device-local rows are copied into staging below (SEC-30).
        Self::drop_untrusted_triggers(&temp_conn)?;
        on_staging_ready()?;

        let backup_file_guard = lock_backup_file_operations()?;
        // Keep one main-DB guard across the safety snapshot, local-table read,
        // and final replacement so neither the rollback point nor preserved
        // device-local rows can miss writes that arrived during staging.
        let backup_path = {
            let mut main_conn = lock_conn!(self.conn);
            // A scratch import (sync preview) has no app database file of its
            // own to protect, so it takes no safety backup.
            let backup_path = if make_backup {
                Self::backup_database_file_from_conn(
                    &backup_file_guard,
                    &main_conn,
                    &BackupTarget::current(BackupKind::Safety),
                    &[],
                )?
            } else {
                None
            };
            if !preserve_tables.is_empty() {
                Self::restore_tables(&main_conn, &temp_conn, preserve_tables)?;
            }
            // CCS-068: every import keeps this device's proxy/takeover columns
            // and device-local settings, whatever tables it preserves. The
            // skills SSOT migration state written by migrating the imported
            // file describes the imported `skills` rows, so it wins.
            let migration_state =
                Self::read_settings_rows(&temp_conn, IMPORT_MIGRATION_SETTING_KEYS)?;
            Self::restore_device_local_state(&main_conn, &temp_conn)?;
            Self::write_settings_rows(&temp_conn, &migration_state)?;
            // ... and never takes device secrets from the file.
            Self::restore_settings_matching(
                &main_conn,
                &temp_conn,
                &device_secret_settings_predicate(),
            )?;
            // DB-02: placeholders this keychain cannot resolve keep this
            // device's own key; with the vault on, inline keys move to it.
            Self::adapt_imported_secrets(Some(&main_conn), &temp_conn)?;
            // DB-01: the dump ran with foreign_keys=OFF; drop orphan rows.
            Self::enforce_foreign_keys(&temp_conn)?;
            // CCS-084: no tombstone may sit beside a row that is live again.
            super::sync_rows::purge_tombstones_of_live_rows(&temp_conn)?;
            let backup = Backup::new(&temp_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            Self::complete_backup(&backup, "替换主数据库")?;
            backup_path
        };
        // 整库替换不触发行级 update_hook，显式使代理请求配置快照失效
        self.invalidate_proxy_request_cache();

        let backup_id = backup_path
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        Ok(backup_id)
    }

    /// Drop every trigger an imported SQL file, sync snapshot or restored
    /// `.db` carries, then recreate the app's own triggers with their current
    /// bodies (SEC-30).
    ///
    /// The import authorizer only stops statements that leave the staging
    /// file; trigger objects would otherwise be copied into the live DB. The
    /// app creates its triggers with `CREATE TRIGGER IF NOT EXISTS`, so a
    /// same-named trigger with a foreign body would never be replaced, and a
    /// trigger on `settings` could copy device secrets into synced keys when
    /// `restore_device_local_state` writes them into staging. Views are kept:
    /// without INSTEAD OF triggers they have no side effects.
    pub(crate) fn drop_untrusted_triggers(conn: &Connection) -> Result<(), AppError> {
        Self::drop_all_triggers(conn)?;
        Self::create_request_logs_dedup_triggers_if_supported(conn)?;
        // DB-20: the row-version triggers are app-owned too (no-op before v24).
        super::sync_rows::create_row_version_triggers(conn)?;
        // DB-14: the integer-cost triggers are app-owned as well; recreating them
        // also recomputes `total_cost_nanos` from the imported decimal text.
        super::cost_nanos::ensure_cost_nanos_triggers(conn)?;
        Ok(())
    }

    /// Drops every trigger of an imported or restored file before the app's
    /// migrations run on it: a migration that rewrites rows (v30) must not
    /// fire the file's own triggers.
    fn drop_all_triggers(conn: &Connection) -> Result<(), AppError> {
        let names: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger'")
                .map_err(|e| AppError::Database(format!("读取触发器失败: {e}")))?;
            let rows = stmt
                .query_map([], |row| row.get(0))
                .map_err(|e| AppError::Database(format!("读取触发器失败: {e}")))?;
            rows.collect::<Result<_, _>>()
                .map_err(|e| AppError::Database(format!("读取触发器失败: {e}")))?
        };
        for name in names {
            conn.execute(
                &format!("DROP TRIGGER IF EXISTS {}", Self::quote_identifier(&name)),
                [],
            )
            .map_err(|e| AppError::Database(format!("删除触发器 {name} 失败: {e}")))?;
        }
        Ok(())
    }

    /// An in-memory copy of the schema (tables and indexes) of the main
    /// database plus the rows of every table not in `skip_rows` (DB-43).
    ///
    /// The copy is built in a temporary `:memory:` schema attached to the main
    /// connection inside one read transaction (a consistent view) and then
    /// handed to a standalone connection, so the cost under the main lock is
    /// proportional to the copied tables, not to the log tables.
    pub(crate) fn snapshot_to_memory_without_rows_of(
        &self,
        skip_rows: &[&str],
    ) -> Result<Connection, AppError> {
        const SNAP: &str = "cc_switch_sync_snapshot";
        let db_err = |e: rusqlite::Error| AppError::Database(e.to_string());
        let conn = lock_conn!(self.conn);
        conn.execute(&format!("ATTACH DATABASE ':memory:' AS {SNAP}"), [])
            .map_err(db_err)?;

        let copy = (|| -> Result<Connection, AppError> {
            let user_version: i64 = conn
                .query_row("PRAGMA main.user_version", [], |row| row.get(0))
                .map_err(db_err)?;
            let objects: Vec<(String, String, String)> = conn
                .prepare(
                    "SELECT type, name, sql FROM main.sqlite_master
                     WHERE sql NOT NULL AND type IN ('table', 'index', 'trigger')
                       AND name NOT LIKE 'sqlite_%'
                     ORDER BY type = 'table' DESC, name",
                )
                .and_then(|mut stmt| {
                    stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                        .collect()
                })
                .map_err(db_err)?;

            let tx = conn.unchecked_transaction().map_err(db_err)?;
            // Rows are copied table by table; foreign keys are checked once at
            // the end (the source is consistent).
            tx.execute_batch("PRAGMA defer_foreign_keys = ON;")
                .map_err(db_err)?;
            let create = |kind: &str, name: &str, sql: &str| -> Result<(), AppError> {
                let ddl = qualify_create_statement(sql, kind, name, SNAP).ok_or_else(|| {
                    AppError::Database(format!("无法复制 schema 对象 {name}: {sql}"))
                })?;
                tx.execute_batch(&ddl).map_err(db_err)
            };
            // Triggers are created after the rows are copied, so they never fire
            // on the copy (the dump carries them like upstream's full dump).
            for (kind, name, sql) in objects.iter().filter(|(kind, ..)| kind != "trigger") {
                create(kind, name, sql)?;
            }
            for (kind, name, _) in &objects {
                if kind != "table" || skip_rows.contains(&name.as_str()) {
                    continue;
                }
                let columns = Self::get_table_columns(&tx, name)?
                    .iter()
                    .map(|c| format!("\"{}\"", c.replace('"', "\"\"")))
                    .collect::<Vec<_>>()
                    .join(", ");
                if columns.is_empty() {
                    continue;
                }
                let table = name.replace('"', "\"\"");
                tx.execute(
                    &format!(
                        "INSERT INTO {SNAP}.\"{table}\" ({columns}) SELECT {columns} FROM main.\"{table}\""
                    ),
                    [],
                )
                .map_err(db_err)?;
            }
            // AUTOINCREMENT counters: INSERT ... SELECT creates a counter row even
            // for an empty copy, and skipped tables would have none. Mirror the
            // main database's counters so the dump matches a full snapshot's.
            let snap_has_sequence: bool = tx
                .query_row(
                    &format!(
                        "SELECT EXISTS(SELECT 1 FROM {SNAP}.sqlite_master WHERE name = 'sqlite_sequence')"
                    ),
                    [],
                    |row| row.get(0),
                )
                .map_err(db_err)?;
            if snap_has_sequence {
                tx.execute_batch(&format!(
                    "DELETE FROM {SNAP}.sqlite_sequence;
                     INSERT INTO {SNAP}.sqlite_sequence (name, seq)
                         SELECT name, seq FROM main.sqlite_sequence;"
                ))
                .map_err(db_err)?;
            }
            for (kind, name, sql) in objects.iter().filter(|(kind, ..)| kind == "trigger") {
                create(kind, name, sql)?;
            }
            tx.commit().map_err(db_err)?;

            let mut snapshot = Connection::open_in_memory().map_err(db_err)?;
            {
                let backup = Backup::new_with_names(&conn, SNAP, &mut snapshot, rusqlite::MAIN_DB)
                    .map_err(db_err)?;
                backup.step(-1).map_err(db_err)?;
            }
            snapshot
                .execute_batch(&format!("PRAGMA user_version = {user_version};"))
                .map_err(db_err)?;
            Ok(snapshot)
        })();

        if let Err(e) = conn.execute(&format!("DETACH DATABASE {SNAP}"), []) {
            log::warn!("Failed to detach the sync snapshot schema: {e}");
        }
        copy
    }

    /// 创建内存快照以避免长时间持有数据库锁
    pub(crate) fn snapshot_to_memory(&self) -> Result<Connection, AppError> {
        // CCS-092: a WAL read snapshot; the main connection stays free.
        let conn = self.read_conn()?;
        let mut snapshot =
            Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;

        {
            let backup =
                Backup::new(&conn, &mut snapshot).map_err(|e| AppError::Database(e.to_string()))?;
            Self::complete_backup(&backup, "创建内存数据库快照")?;
        }

        Ok(snapshot)
    }

    fn complete_backup(backup: &Backup<'_, '_>, context: &str) -> Result<(), AppError> {
        let result = backup
            .step(-1)
            .map_err(|e| AppError::Database(format!("{context}失败: {e}")))?;
        match result {
            StepResult::Done => Ok(()),
            StepResult::More | StepResult::Busy | StepResult::Locked => Err(AppError::Database(
                format!("{context}未完成: SQLite Backup 返回 {result:?}"),
            )),
            _ => Err(AppError::Database(format!(
                "{context}未完成: SQLite Backup 返回未知状态"
            ))),
        }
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

    /// Replace `tables` in `target_conn` with the rows of `source_conn`.
    ///
    /// DB-11: all tables are copied inside ONE transaction on the target with a
    /// prepared INSERT per table, so a large log table costs one commit instead
    /// of one fsync'd autocommit per row.
    fn restore_tables(
        source_conn: &Connection,
        target_conn: &Connection,
        tables: &[&str],
    ) -> Result<(), AppError> {
        // 整批复原放进一个事务：旧实现每行一条隐式自动提交的 INSERT，
        // 目标是磁盘上的暂存库，等于每行一次 fsync——2.6 万行实测 119 秒。
        // 合并成单事务后只剩最后一次提交；中途失败整体回滚，
        // 也不会留下“半张表”的中间状态。
        let tx = target_conn
            .unchecked_transaction()
            .map_err(|e| AppError::Database(format!("开启恢复事务失败: {e}")))?;

        for table in tables {
            if !Self::table_exists(source_conn, table)? || !Self::table_exists(&tx, table)? {
                continue;
            }

            // Only columns both sides have: an older/newer remote schema must not
            // make the copy fail.
            let target_columns = Self::get_table_columns(&tx, table)?;
            let columns: Vec<String> = Self::get_table_columns(source_conn, table)?
                .into_iter()
                .filter(|c| target_columns.contains(c))
                .collect();
            if columns.is_empty() {
                continue;
            }

            let quoted_table = Self::quote_identifier(table);
            let quoted_columns = columns
                .iter()
                .map(|column| Self::quote_identifier(column))
                .collect::<Vec<_>>()
                .join(", ");

            tx.execute(&format!("DELETE FROM {quoted_table}"), [])
                .map_err(|e| AppError::Database(format!("清空表 {table} 失败: {e}")))?;

            let placeholders = (1..=columns.len())
                .map(|idx| format!("?{idx}"))
                .collect::<Vec<_>>()
                .join(", ");
            let insert_sql =
                format!("INSERT INTO {quoted_table} ({quoted_columns}) VALUES ({placeholders})");

            // INSERT 语句每表只 prepare 一次，不再逐行重复解析。
            let mut insert_stmt = tx
                .prepare(&insert_sql)
                .map_err(|e| AppError::Database(format!("准备表 {table} 插入语句失败: {e}")))?;

            let mut stmt = source_conn
                .prepare(&format!("SELECT {quoted_columns} FROM {quoted_table}"))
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

                insert_stmt
                    .execute(rusqlite::params_from_iter(values.iter()))
                    .map_err(|e| AppError::Database(format!("恢复表 {table} 数据失败: {e}")))?;
            }
        }

        Self::restore_sqlite_sequences(source_conn, &tx, tables)?;

        tx.commit()
            .map_err(|e| AppError::Database(format!("提交恢复事务失败: {e}")))?;
        Ok(())
    }

    /// DB-01: imported dumps run with `foreign_keys=OFF`, so they can carry
    /// orphan child rows. Before an imported/restored database replaces the
    /// live one, remove the rows `PRAGMA foreign_key_check` reports (they are
    /// unreachable through their parent anyway) and refuse the import if a
    /// violation cannot be removed by rowid.
    fn enforce_foreign_keys(conn: &Connection) -> Result<(), AppError> {
        let violations: Vec<(String, Option<i64>)> = {
            let mut stmt = conn
                .prepare("PRAGMA foreign_key_check")
                .map_err(|e| AppError::Database(format!("外键检查失败: {e}")))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| AppError::Database(format!("外键检查失败: {e}")))?;
            rows.collect::<Result<_, _>>()
                .map_err(|e| AppError::Database(format!("外键检查失败: {e}")))?
        };
        if violations.is_empty() {
            return Ok(());
        }
        for (table, rowid) in &violations {
            let (Some(rowid), true) = (rowid, is_known_import_table(table)) else {
                return Err(AppError::localized(
                    "backup.sql.foreign_key_violation",
                    format!("导入的数据存在无法修复的外键冲突（表 {table}）"),
                    format!(
                        "The imported data has a foreign key violation that cannot be repaired (table {table})."
                    ),
                ));
            };
            conn.execute(
                &format!(
                    "DELETE FROM \"{}\" WHERE rowid = ?1",
                    table.replace('"', "\"\"")
                ),
                [rowid],
            )
            .map_err(|e| AppError::Database(format!("删除孤立行失败 ({table}): {e}")))?;
        }
        log::warn!(
            "Removed {} orphan row(s) that violated foreign keys from the imported database",
            violations.len()
        );
        Ok(())
    }

    fn restore_sqlite_sequences(
        source_conn: &Connection,
        target_conn: &Connection,
        tables: &[&str],
    ) -> Result<(), AppError> {
        if !Self::table_exists(source_conn, "sqlite_sequence")?
            || !Self::table_exists(target_conn, "sqlite_sequence")?
        {
            return Ok(());
        }

        let mut source_stmt = source_conn
            .prepare(
                "SELECT seq FROM sqlite_sequence
                 WHERE name = ?1 ORDER BY rowid DESC LIMIT 1",
            )
            .map_err(|e| AppError::Database(format!("读取 AUTOINCREMENT 序列失败: {e}")))?;
        for table in tables {
            target_conn
                .execute("DELETE FROM sqlite_sequence WHERE name = ?1", [*table])
                .map_err(|e| {
                    AppError::Database(format!("清理表 {table} 的 AUTOINCREMENT 序列失败: {e}"))
                })?;

            let mut rows = source_stmt
                .query([*table])
                .map_err(|e| AppError::Database(format!("查询表 {table} 序列失败: {e}")))?;
            if let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
                let sequence = row
                    .get::<_, rusqlite::types::Value>(0)
                    .map_err(|e| AppError::Database(format!("解析表 {table} 序列失败: {e}")))?;
                target_conn
                    .execute(
                        "INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)",
                        rusqlite::params![table, sequence],
                    )
                    .map_err(|e| {
                        AppError::Database(format!("恢复表 {table} 的 AUTOINCREMENT 序列失败: {e}"))
                    })?;
            }
        }
        Ok(())
    }

    /// `settings` rows of `keys` in `conn` (absent keys are skipped).
    fn read_settings_rows(
        conn: &Connection,
        keys: &[&str],
    ) -> Result<Vec<(String, String)>, AppError> {
        if !Self::table_exists(conn, "settings")? {
            return Ok(Vec::new());
        }
        let mut stmt = conn
            .prepare("SELECT key, value FROM settings WHERE key = ?1")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut rows = Vec::new();
        for key in keys {
            let value: Option<Option<String>> = stmt
                .query_row([key], |row| row.get(1))
                .optional()
                .map_err(|e| AppError::Database(e.to_string()))?;
            if let Some(Some(value)) = value {
                rows.push(((*key).to_string(), value));
            }
        }
        Ok(rows)
    }

    fn write_settings_rows(conn: &Connection, rows: &[(String, String)]) -> Result<(), AppError> {
        for (key, value) in rows {
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                rusqlite::params![key, value],
            )
            .map_err(|e| AppError::Database(format!("写回导入迁移状态失败: {e}")))?;
        }
        Ok(())
    }

    /// Keep this device's proxy/takeover columns and device-local settings keys
    /// when the rest of the database is replaced (sync download or restore).
    fn restore_device_local_state(local: &Connection, target: &Connection) -> Result<(), AppError> {
        if Self::table_exists(local, "proxy_config")?
            && Self::table_exists(target, "proxy_config")?
            && Self::has_column(local, "proxy_config", "app_type")?
            && Self::has_column(target, "proxy_config", "app_type")?
        {
            let mut columns = Vec::new();
            for column in PROXY_CONFIG_DEVICE_COLUMNS {
                if Self::has_column(local, "proxy_config", column)?
                    && Self::has_column(target, "proxy_config", column)?
                {
                    columns.push(*column);
                }
            }

            // Rows without a local counterpart never arrive switched on.
            let resets = PROXY_CONFIG_TAKEOVER_FLAGS
                .iter()
                .filter(|c| columns.contains(c))
                .map(|c| format!("\"{c}\" = 0"))
                .collect::<Vec<_>>();
            if !resets.is_empty() {
                target
                    .execute(
                        &format!("UPDATE proxy_config SET {}", resets.join(", ")),
                        [],
                    )
                    .map_err(|e| AppError::Database(format!("重置代理接管状态失败: {e}")))?;
            }

            if !columns.is_empty() {
                let select_cols = columns
                    .iter()
                    .map(|c| format!("\"{c}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                let assignments = columns
                    .iter()
                    .enumerate()
                    .map(|(idx, c)| format!("\"{c}\" = ?{}", idx + 2))
                    .collect::<Vec<_>>()
                    .join(", ");
                let update_sql =
                    format!("UPDATE proxy_config SET {assignments} WHERE app_type = ?1");

                let mut stmt = local
                    .prepare(&format!("SELECT app_type, {select_cols} FROM proxy_config"))
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let mut rows = stmt
                    .query([])
                    .map_err(|e| AppError::Database(e.to_string()))?;
                while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
                    let mut values = Vec::with_capacity(columns.len() + 1);
                    for idx in 0..=columns.len() {
                        values.push(
                            row.get::<_, rusqlite::types::Value>(idx)
                                .map_err(|e| AppError::Database(e.to_string()))?,
                        );
                    }
                    target
                        .execute(&update_sql, rusqlite::params_from_iter(values.iter()))
                        .map_err(|e| AppError::Database(format!("恢复本机代理配置失败: {e}")))?;
                }
            }
        }

        Self::restore_settings_matching(local, target, &device_settings_predicate())
    }

    /// Replace the `settings` rows matching `predicate` in `target` with the
    /// ones in `local` (rows absent locally are removed from `target`).
    fn restore_settings_matching(
        local: &Connection,
        target: &Connection,
        predicate: &str,
    ) -> Result<(), AppError> {
        if Self::table_exists(local, "settings")? && Self::table_exists(target, "settings")? {
            target
                .execute(&format!("DELETE FROM settings WHERE {predicate}"), [])
                .map_err(|e| AppError::Database(format!("清理设备本地设置失败: {e}")))?;

            let mut stmt = local
                .prepare(&format!(
                    "SELECT key, value FROM settings WHERE {predicate}"
                ))
                .map_err(|e| AppError::Database(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
                })
                .map_err(|e| AppError::Database(e.to_string()))?;
            for row in rows {
                let (key, value) = row.map_err(|e| AppError::Database(e.to_string()))?;
                target
                    .execute(
                        "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                        rusqlite::params![key, value],
                    )
                    .map_err(|e| AppError::Database(format!("恢复设备本地设置失败: {e}")))?;
            }
        }

        Ok(())
    }

    /// Periodic backup: create a new backup if the latest one is older than the configured interval
    pub(crate) fn periodic_backup_if_needed(&self) -> Result<(), AppError> {
        let interval_hours = crate::settings::effective_backup_interval_hours();
        if interval_hours > 0 {
            let backup_file_guard = lock_backup_file_operations()?;
            let backup_dir = get_app_config_dir().join("backups");
            if !backup_dir.exists() {
                self.backup_database_file_locked(
                    &backup_file_guard,
                    &BackupTarget::current(BackupKind::Auto),
                    &[],
                )?;
            } else {
                // CCS-092: only Auto backups count; a Safety backup taken
                // before an import (or a Manual / PreMigration one) must not
                // postpone the next periodic backup.
                let latest = fs::read_dir(&backup_dir).ok().and_then(|entries| {
                    entries
                        .filter_map(|e| e.ok())
                        .filter(|e| {
                            BackupKind::from_filename(&e.file_name().to_string_lossy())
                                == Some(BackupKind::Auto)
                        })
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
                    self.backup_database_file_locked(
                        &backup_file_guard,
                        &BackupTarget::current(BackupKind::Auto),
                        &[],
                    )?;
                }
            }
        }

        // Periodic maintenance is always enabled, regardless of auto-backup settings.
        // DB-25: retention windows come from settings (0 = keep forever).
        let retention = self.usage_retention();
        let mut reclaimed_rows = 0u64;
        if retention.stream_check_days > 0 {
            match self.cleanup_old_stream_check_logs(retention.stream_check_days) {
                Ok(deleted) => {
                    reclaimed_rows += deleted;
                }
                Err(e) => {
                    log::warn!("Periodic stream_check_logs cleanup failed: {e}");
                }
            }
        }
        // Request logs follow the user-facing retention setting (PRODUCT-31,
        // Settings > Advanced > Data; default 30 days). `usage_retention()`
        // still governs stream-check logs.
        match self.rollup_and_prune(crate::features::log_retention::effective_retention_days()) {
            Ok(deleted) => {
                reclaimed_rows += deleted;
            }
            Err(e) => {
                log::warn!("Periodic rollup_and_prune failed: {e}");
            }
        }
        match self.purge_sync_tombstones(super::sync_rows::TOMBSTONE_RETENTION_DAYS) {
            Ok(deleted) => reclaimed_rows += deleted,
            Err(e) => log::warn!("Periodic tombstone purge failed: {e}"),
        }
        if reclaimed_rows > 0 {
            let conn = lock_conn!(self.conn);
            if let Err(e) = conn.execute_batch("PRAGMA incremental_vacuum;") {
                log::warn!("Periodic incremental vacuum failed: {e}");
            }
        }

        Ok(())
    }

    /// 生成一致性快照备份（自动备份），返回备份文件路径（不存在主库时返回 None）
    ///
    /// Test-only shorthand: production code names the kind explicitly
    /// (`backup_database_file_of_kind`) so destructive operations take a
    /// Safety backup instead of rotating the periodic Auto pool.
    #[cfg(test)]
    pub(crate) fn backup_database_file(&self) -> Result<Option<PathBuf>, AppError> {
        self.backup_database_file_of_kind(BackupKind::Auto, None)
    }

    /// 生成指定类型的快照备份。`keep` 指向的文件不会被本次轮换清理
    /// （例如正在恢复的备份）。
    pub(crate) fn backup_database_file_of_kind(
        &self,
        kind: BackupKind,
        keep: Option<&Path>,
    ) -> Result<Option<PathBuf>, AppError> {
        let backup_file_guard = lock_backup_file_operations()?;
        let keep: Vec<&Path> = keep.into_iter().collect();
        self.backup_database_file_locked(&backup_file_guard, &BackupTarget::current(kind), &keep)
    }

    /// [`Self::backup_database_file_of_kind`] with an explicit config dir and
    /// retain count.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn backup_database_file_in(
        &self,
        config_dir: &Path,
        retain: usize,
        kind: BackupKind,
        keep: Option<&Path>,
    ) -> Result<Option<PathBuf>, AppError> {
        let backup_file_guard = lock_backup_file_operations()?;
        let keep: Vec<&Path> = keep.into_iter().collect();
        let target = BackupTarget {
            config_dir: config_dir.to_path_buf(),
            retain,
            kind,
        };
        self.backup_database_file_locked(&backup_file_guard, &target, &keep)
    }

    fn backup_database_file_locked(
        &self,
        backup_file_guard: &BackupFileOperationGuard,
        target: &BackupTarget,
        protected_paths: &[&Path],
    ) -> Result<Option<PathBuf>, AppError> {
        self.backup_database_file_locked_with_hook(
            backup_file_guard,
            target,
            protected_paths,
            |_, _| Ok(()),
        )
    }

    /// CCS-092: with WAL, the backup reads from a dedicated read-only
    /// connection (the read pool): the Backup API copies one consistent read
    /// snapshot while writers on the main connection keep committing. Without
    /// WAL (memory DB, rollback journal) `read_conn` is the locked main
    /// connection, as before.
    fn backup_database_file_locked_with_hook<F>(
        &self,
        backup_file_guard: &BackupFileOperationGuard,
        target: &BackupTarget,
        protected_paths: &[&Path],
        before_publish: F,
    ) -> Result<Option<PathBuf>, AppError>
    where
        F: FnOnce(&Path, &Path) -> Result<(), AppError>,
    {
        let conn = self.read_conn()?;
        Self::backup_database_file_from_conn_with_hook(
            backup_file_guard,
            &conn,
            target,
            protected_paths,
            before_publish,
        )
    }

    /// Create a safety backup from a connection whose caller already owns both
    /// the backup-file operation guard and the appropriate database guard.
    fn backup_database_file_from_conn(
        backup_file_guard: &BackupFileOperationGuard,
        source_conn: &Connection,
        target: &BackupTarget,
        protected_paths: &[&Path],
    ) -> Result<Option<PathBuf>, AppError> {
        Self::backup_database_file_from_conn_with_hook(
            backup_file_guard,
            source_conn,
            target,
            protected_paths,
            |_, _| Ok(()),
        )
    }

    fn backup_database_file_from_conn_with_hook<F>(
        _backup_file_guard: &BackupFileOperationGuard,
        source_conn: &Connection,
        target: &BackupTarget,
        protected_paths: &[&Path],
        before_publish: F,
    ) -> Result<Option<PathBuf>, AppError>
    where
        F: FnOnce(&Path, &Path) -> Result<(), AppError>,
    {
        let db_path = target.config_dir.join("cc-switch.db");
        if !db_path.exists() {
            return Ok(None);
        }

        let backup_dir = db_path
            .parent()
            .ok_or_else(|| AppError::Config("无效的数据库路径".to_string()))?
            .join("backups");

        crate::config::ensure_private_dir(&backup_dir)?;

        let base_id = format!(
            "{}{}",
            target.kind.prefix(),
            Local::now().format("%Y%m%d_%H%M%S")
        );
        let mut next_suffix = 0;
        let mut backup_path =
            Self::next_available_backup_path(&backup_dir, &base_id, &mut next_suffix);

        // Build and validate the backup under a non-.db temporary name. Backup
        // discovery and retention only see the final path after the complete
        // SQLite image has been atomically published.
        let mut temp_path = Builder::new()
            .prefix(".cc-switch-backup-")
            .suffix(".tmp")
            .tempfile_in(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .into_temp_path();
        let temp_db_path: &Path = temp_path.as_ref();
        let mut dest_conn =
            Connection::open(temp_db_path).map_err(|e| AppError::Database(e.to_string()))?;
        let backup = Backup::new(source_conn, &mut dest_conn)
            .map_err(|e| AppError::Database(e.to_string()))?;
        Self::complete_backup(&backup, "创建数据库安全备份")?;
        drop(backup);
        // The backup copies the live DB header, including WAL mode. A backup
        // file must be a single self-contained file: opening a WAL-mode copy
        // (even read-only) creates -wal/-shm siblings in the backups dir.
        dest_conn
            .query_row("PRAGMA journal_mode = DELETE;", [], |row| {
                row.get::<_, String>(0)
            })
            .map_err(|e| AppError::Database(format!("设置备份日志模式失败: {e}")))?;
        Self::validate_sqlite_integrity(&dest_conn)?;
        dest_conn
            .close()
            .map_err(|(_, e)| AppError::Database(format!("关闭数据库安全备份失败: {e}")))?;
        before_publish(temp_db_path, &backup_path)?;

        loop {
            match temp_path.persist_noclobber(&backup_path) {
                Ok(()) => break,
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    temp_path = error.path;
                    backup_path =
                        Self::next_available_backup_path(&backup_dir, &base_id, &mut next_suffix);
                }
                Err(error) => return Err(AppError::io(&backup_path, error.error)),
            }
        }

        // SEC-05: backups are full DB copies. tempfile creates the image 0600 on
        // Unix; tighten again in case the platform default differs.
        crate::config::restrict_file_to_owner(&backup_path);

        // The newly created safety backup must never be the cleanup victim.
        // During restore, the selected source is protected as well. If the
        // configured retention is too small to keep both, temporarily exceed
        // it instead of deleting either side of the recovery operation.
        let mut cleanup_protected = Vec::with_capacity(protected_paths.len() + 1);
        cleanup_protected.push(backup_path.as_path());
        cleanup_protected.extend_from_slice(protected_paths);
        Self::cleanup_db_backups(&backup_dir, target.retain, target.kind, &cleanup_protected)?;
        Ok(Some(backup_path))
    }

    fn next_available_backup_path(
        backup_dir: &Path,
        base_id: &str,
        next_suffix: &mut usize,
    ) -> PathBuf {
        loop {
            let backup_id = if *next_suffix == 0 {
                base_id.to_string()
            } else {
                format!("{base_id}_{}", *next_suffix)
            };
            *next_suffix += 1;
            let backup_path = backup_dir.join(format!("{backup_id}.db"));
            if !backup_path.exists() {
                return backup_path;
            }
        }
    }

    fn same_existing_backup_path(left: &Path, right: &Path) -> bool {
        match (fs::canonicalize(left), fs::canonicalize(right)) {
            (Ok(left), Ok(right)) => left == right,
            _ => left == right,
        }
    }

    /// 清理旧的数据库备份：仅在同一类型的备份中保留最新的 N 个（DB-10）。
    ///
    /// 手动备份和用户重命名过的备份永远不会被自动清理；`protected_paths` 中的文件也不会被删除。
    fn cleanup_db_backups(
        dir: &Path,
        retain: usize,
        kind: BackupKind,
        protected_paths: &[&Path],
    ) -> Result<(), AppError> {
        if !kind.is_rotated() {
            return Ok(());
        }
        let entries = match fs::read_dir(dir) {
            Ok(iter) => iter
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    BackupKind::from_filename(&entry.file_name().to_string_lossy()) == Some(kind)
                })
                .collect::<Vec<_>>(),
            Err(_) => return Ok(()),
        };

        if entries.len() <= retain {
            return Ok(());
        }

        let remove_count = entries.len().saturating_sub(retain);
        let mut sorted = entries;
        sorted.sort_by_key(|entry| {
            (
                entry.metadata().and_then(|m| m.modified()).ok(),
                entry.file_name(),
            )
        });

        let mut removed = 0;
        for entry in sorted {
            if removed >= remove_count {
                break;
            }
            let path = entry.path();
            if protected_paths
                .iter()
                .any(|protected| Self::same_existing_backup_path(&path, protected))
            {
                continue;
            }

            if let Err(err) = fs::remove_file(&path) {
                log::warn!("删除旧数据库备份失败 {}: {}", path.display(), err);
            } else {
                removed += 1;
            }
        }
        Ok(())
    }

    fn validate_sqlite_integrity(conn: &Connection) -> Result<(), AppError> {
        let mut stmt = conn
            .prepare("PRAGMA quick_check;")
            .map_err(|e| AppError::Database(format!("检查数据库完整性失败: {e}")))?;
        let results = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(format!("检查数据库完整性失败: {e}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(format!("检查数据库完整性失败: {e}")))?;

        if results.len() == 1 && results[0].eq_ignore_ascii_case("ok") {
            return Ok(());
        }

        Err(AppError::localized(
            "backup.db.integrity_failed",
            format!("数据库备份完整性检查失败: {}", results.join("; ")),
            format!(
                "Database backup integrity check failed: {}",
                results.join("; ")
            ),
        ))
    }

    /// Validate that the external SQL created a recognizable CC Switch schema.
    ///
    /// These tables all existed in the oldest supported SQL-export schema
    /// (v3.8.x). Checking before migrations keeps header-only/truncated files
    /// from being completed by `create_tables_on_conn`, while allowing a valid
    /// backup whose user-owned configuration tables happen to contain no rows.
    fn validate_imported_schema(conn: &Connection) -> Result<(), AppError> {
        const REQUIRED_TABLES: &[&str] = &[
            "providers",
            "provider_endpoints",
            "mcp_servers",
            "prompts",
            "skills",
            "skill_repos",
            "settings",
        ];

        let mut missing = Vec::new();
        for table in REQUIRED_TABLES {
            if !Self::table_exists(conn, table)? {
                missing.push(*table);
            }
        }
        if !missing.is_empty() {
            let names = missing.join(", ");
            return Err(AppError::localized(
                "backup.sql.invalid_schema",
                format!("导入的 SQL 缺少 CC Switch 必需表：{names}"),
                format!("The imported SQL is missing required CC Switch tables: {names}"),
            ));
        }
        Ok(())
    }

    /// 导出数据库为 SQL 文本（测试用；导出路径直接流式写出）
    #[cfg(test)]
    pub(crate) fn dump_sql(conn: &Connection, skip_tables: &[&str]) -> Result<String, AppError> {
        let mut out = Vec::new();
        Self::dump_sql_to(conn, skip_tables, None, &mut out)?;
        Self::dump_bytes_into_string(out)
    }

    /// Stream the SQL dump of `conn` into `out`. `comment` (already `-- `
    /// prefixed lines) is written right after the header.
    pub(crate) fn dump_sql_to(
        conn: &Connection,
        skip_tables: &[&str],
        comment: Option<&str>,
        out: &mut dyn std::io::Write,
    ) -> Result<(), AppError> {
        let io_err = |e: std::io::Error| AppError::IoContext {
            context: "写入 SQL 导出失败".to_string(),
            source: e,
        };
        let timestamp = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let user_version: i64 = conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .unwrap_or(0);

        write!(
            out,
            "{CC_SWITCH_SQL_EXPORT_HEADER}\n-- 生成时间: {timestamp}\n-- user_version: {user_version}\n"
        )
        .map_err(io_err)?;
        if let Some(comment) = comment {
            out.write_all(comment.as_bytes()).map_err(io_err)?;
        }
        write!(
            out,
            "PRAGMA foreign_keys=OFF;\nPRAGMA user_version={user_version};\nBEGIN TRANSACTION;\n"
        )
        .map_err(io_err)?;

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
        let mut triggers = Vec::new();
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(e.to_string()))?;
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let obj_type: String = row.get(0).map_err(|e| AppError::Database(e.to_string()))?;
            let name: String = row.get(1).map_err(|e| AppError::Database(e.to_string()))?;
            let tbl_name: String = row.get(2).map_err(|e| AppError::Database(e.to_string()))?;
            let sql: String = row.get(3).map_err(|e| AppError::Database(e.to_string()))?;

            // 跳过 SQLite 内部对象（如 sqlite_sequence）；迁移台账描述的是本地数据库文件的
            // 历史，不导出（导入时由迁移框架按 user_version 回填）
            // 本设备的删除墓碑（DB-20）不导出；行版本触发器由导入方按自身 schema 重建
            if name.starts_with("sqlite_")
                || name == super::schema::MIGRATION_LEDGER_TABLE
                || tbl_name == super::sync_rows::TOMBSTONE_TABLE
                || (obj_type == "trigger" && name.starts_with("trg_sync_"))
            {
                continue;
            }

            if obj_type == "trigger" {
                triggers.push(sql);
                continue;
            }

            writeln!(out, "{sql};").map_err(io_err)?;
            if obj_type == "table" {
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

            // 每行一条 INSERT 是导入慢的根源：恢复侧要为每条语句单独
            // 解析/准备/收尾，2 万行实测 21 秒（内存库上一样慢，说明是
            // 纯 CPU 而非 I/O）。合并成多行 VALUES 后同样数据 <100ms。
            // SQLite 从 3.7.11（2012）起支持多行 VALUES，且导入侧是通用
            // execute_batch，新旧两种格式都能读——向后兼容无忧。
            let quoted_table = Self::quote_identifier(&table);
            let quoted_columns = columns
                .iter()
                .map(|column| Self::quote_identifier(column))
                .collect::<Vec<_>>()
                .join(", ");
            let insert_prefix = format!("INSERT INTO {quoted_table} ({quoted_columns}) VALUES ");

            let mut stmt = conn
                .prepare(&format!("SELECT {quoted_columns} FROM {quoted_table}"))
                .map_err(|e| AppError::Database(e.to_string()))?;
            let mut rows = stmt
                .query([])
                .map_err(|e| AppError::Database(e.to_string()))?;

            let mut pending_rows = 0usize;
            let mut batch = String::new();
            while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
                let mut values = Vec::with_capacity(columns.len());
                for idx in 0..columns.len() {
                    let value = row
                        .get_ref(idx)
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    values.push(Self::format_sql_value(value)?);
                }

                let row_sql = format!("({})", values.join(", "));
                let separator_bytes = usize::from(pending_rows > 0);
                if pending_rows > 0
                    && batch.len() + separator_bytes + row_sql.len() + 2 > INSERT_BATCH_MAX_BYTES
                {
                    batch.push_str(";\n");
                    out.write_all(batch.as_bytes()).map_err(io_err)?;
                    pending_rows = 0;
                }

                if pending_rows == 0 {
                    batch.clear();
                    batch.push_str(&insert_prefix);
                } else {
                    batch.push(',');
                }
                batch.push_str(&row_sql);
                pending_rows += 1;

                if pending_rows >= INSERT_BATCH_MAX_ROWS {
                    batch.push_str(";\n");
                    out.write_all(batch.as_bytes()).map_err(io_err)?;
                    pending_rows = 0;
                }
            }
            if pending_rows > 0 {
                batch.push_str(";\n");
                out.write_all(batch.as_bytes()).map_err(io_err)?;
            }
        }

        Self::dump_sqlite_sequences(conn, skip_tables, out)?;

        // Triggers must be created after loading table data so they cannot
        // change dump rows or abandon the remainder of a multi-row INSERT.
        for sql in triggers {
            writeln!(out, "{sql};").map_err(io_err)?;
        }

        out.write_all(b"COMMIT;\nPRAGMA foreign_keys=ON;\n")
            .map_err(io_err)?;
        Ok(())
    }

    fn dump_sqlite_sequences(
        conn: &Connection,
        skip_tables: &[&str],
        out: &mut dyn std::io::Write,
    ) -> Result<(), AppError> {
        let io_err = |e: std::io::Error| AppError::IoContext {
            context: "写入 SQL 导出失败".to_string(),
            source: e,
        };
        if !Self::table_exists(conn, "sqlite_sequence")? {
            return Ok(());
        }

        let mut stmt = conn
            .prepare("SELECT name, seq FROM sqlite_sequence ORDER BY name")
            .map_err(|e| AppError::Database(format!("读取 AUTOINCREMENT 序列失败: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(format!("查询 AUTOINCREMENT 序列失败: {e}")))?;
        let mut values = Vec::new();
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let table: String = row
                .get(0)
                .map_err(|e| AppError::Database(format!("解析 AUTOINCREMENT 表名失败: {e}")))?;
            if skip_tables.iter().any(|skipped| *skipped == table) {
                continue;
            }
            let sequence = row
                .get_ref(1)
                .map_err(|e| AppError::Database(format!("解析表 {table} 序列失败: {e}")))?;
            values.push(format!(
                "({}, {})",
                Self::format_sql_value(ValueRef::Text(table.as_bytes()))?,
                Self::format_sql_value(sequence)?
            ));
        }

        // Data INSERTs update sqlite_sequence to MAX(rowid), which loses a
        // deleted high-water mark. Replace those derived values with the exact
        // source metadata after all user-table rows have been loaded.
        out.write_all(b"DELETE FROM sqlite_sequence;\n")
            .map_err(io_err)?;
        if !values.is_empty() {
            writeln!(
                out,
                "INSERT INTO sqlite_sequence (name, seq) VALUES {};",
                values.join(",")
            )
            .map_err(io_err)?;
        }
        Ok(())
    }

    fn quote_identifier(identifier: &str) -> String {
        format!("\"{}\"", identifier.replace('"', "\"\""))
    }

    /// 获取表的列名列表
    fn get_table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
        let quoted_table = Self::quote_identifier(table);
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({quoted_table})"))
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
            ValueRef::Real(f) => Ok(Self::format_sql_real(f)),
            ValueRef::Text(t) => match std::str::from_utf8(t) {
                // SQLite's SQL parser treats NUL as the end of the statement.
                // Keep readable literals for normal UTF-8, and use a hex cast
                // whenever a TEXT value cannot safely appear in SQL source.
                Ok(text) if !text.contains('\0') => {
                    let escaped = text.replace('\'', "''");
                    Ok(format!("'{escaped}'"))
                }
                _ => Ok(format!("CAST({} AS TEXT)", Self::format_sql_blob(t))),
            },
            ValueRef::Blob(bytes) => Ok(Self::format_sql_blob(bytes)),
        }
    }

    fn format_sql_real(value: f64) -> String {
        if value.is_nan() {
            // SQLite normalizes bound NaN values to NULL as well.
            return "NULL".to_string();
        }
        if value.is_infinite() {
            return if value.is_sign_negative() {
                "-9.0e999".to_string()
            } else {
                "9.0e999".to_string()
            };
        }
        if value == 0.0 && value.is_sign_negative() {
            return "-0.0".to_string();
        }

        let mut literal = value.to_string();
        if !literal.contains(['.', 'e', 'E']) {
            // Without a decimal point/exponent SQLite stores integer-valued
            // REALs as INTEGER in columns without REAL affinity (e.g. STRICT ANY).
            literal.push_str(".0");
        }
        literal
    }

    fn format_sql_blob(bytes: &[u8]) -> String {
        let mut s = String::from("X'");
        for b in bytes {
            use std::fmt::Write;
            let _ = write!(&mut s, "{b:02X}");
        }
        s.push('\'');
        s
    }

    /// List all database backup files, sorted by creation time (newest first)
    pub fn list_backups() -> Result<Vec<BackupEntry>, AppError> {
        let _backup_file_guard = lock_backup_file_operations()?;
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

    /// Restore database from a backup file, keeping this device's usage logs and
    /// statistics recorded since the backup (DB-42). Returns the safety backup ID.
    pub fn restore_from_backup(&self, filename: &str) -> Result<String, AppError> {
        self.restore_from_backup_with_options(filename, true)
    }

    /// [`Self::restore_from_backup`]; `preserve_usage = false` restores the
    /// backup's own usage logs/rollups/stream checks instead of the current ones.
    pub fn restore_from_backup_with_options(
        &self,
        filename: &str,
        preserve_usage: bool,
    ) -> Result<String, AppError> {
        self.restore_from_backup_in_with_hook(
            &BackupTarget::current(BackupKind::Safety),
            filename,
            preserve_usage,
            |_| Ok(()),
        )
    }

    /// [`Self::restore_from_backup`] with an explicit config dir and retain count.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn restore_from_backup_in(
        &self,
        config_dir: &Path,
        retain: usize,
        filename: &str,
    ) -> Result<String, AppError> {
        self.restore_from_backup_in_with(config_dir, retain, filename, true)
    }

    /// [`Self::restore_from_backup_in`] with the usage-history option.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn restore_from_backup_in_with(
        &self,
        config_dir: &Path,
        retain: usize,
        filename: &str,
        preserve_usage: bool,
    ) -> Result<String, AppError> {
        let target = BackupTarget {
            config_dir: config_dir.to_path_buf(),
            retain,
            kind: BackupKind::Safety,
        };
        self.restore_from_backup_in_with_hook(&target, filename, preserve_usage, |_| Ok(()))
    }

    #[cfg(test)]
    fn restore_from_backup_with_hook<F>(
        &self,
        filename: &str,
        before_replace: F,
    ) -> Result<String, AppError>
    where
        F: FnOnce(Option<&Path>) -> Result<(), AppError>,
    {
        self.restore_from_backup_in_with_hook(
            &BackupTarget::current(BackupKind::Safety),
            filename,
            true,
            before_replace,
        )
    }

    fn restore_from_backup_in_with_hook<F>(
        &self,
        target: &BackupTarget,
        filename: &str,
        preserve_usage: bool,
        before_replace: F,
    ) -> Result<String, AppError>
    where
        F: FnOnce(Option<&Path>) -> Result<(), AppError>,
    {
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

        let backup_file_guard = lock_backup_file_operations()?;
        let backup_dir = target.config_dir.join("backups");
        let backup_path = backup_dir.join(filename);

        if !backup_path.is_file() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {filename}"
            )));
        }

        // Open read-only before creating the safety backup. `Connection::open`
        // would recreate a source removed by retention cleanup as an empty DB.
        let source_conn = Connection::open_with_flags(
            &backup_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        // A backup written by a newer app version cannot be migrated down; say
        // so explicitly instead of failing later in the migration chain.
        // An older fork build's backup (PR #1 numbering) is repaired by name instead.
        if let Ok(Some(version)) = Self::unsupported_newer_schema_version(&source_conn) {
            return Err(AppError::localized(
                "backup.restore.version_too_new",
                format!(
                    "备份由更新版本的 CC Switch 创建（数据库版本 {version}，当前支持 {SCHEMA_VERSION}），请先升级应用"
                ),
                format!(
                    "This backup was created by a newer CC Switch (database version {version}, this app supports {SCHEMA_VERSION}). Please update the app first."
                ),
            ));
        }

        // Stage and fully validate the selected file before touching the live
        // connection. A corrupt/future-schema backup or failed migration must
        // leave the current database unchanged.
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建数据库恢复暂存文件失败".to_string(),
            source: e,
        })?;
        let mut staging_conn =
            Connection::open(temp_file.path()).map_err(|e| AppError::Database(e.to_string()))?;
        {
            let backup = Backup::new(&source_conn, &mut staging_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            Self::complete_backup(&backup, "读取数据库备份")?;
        }
        drop(source_conn);

        Self::validate_sqlite_integrity(&staging_conn)?;
        Self::validate_imported_schema(&staging_conn)?;
        Self::ensure_incremental_auto_vacuum_on_conn(&staging_conn)?;
        // The backup's triggers must not fire while migrations rewrite rows.
        Self::drop_all_triggers(&staging_conn)?;
        Self::create_tables_on_conn(&staging_conn)?;
        Self::apply_schema_migrations_on_conn(&staging_conn)?;
        super::canonical_schema::canonicalize_app_tables(&staging_conn)?;
        Self::drop_untrusted_triggers(&staging_conn)?;
        Self::ensure_model_pricing_seeded_on_conn(&staging_conn)?;
        Self::validate_sqlite_integrity(&staging_conn)?;

        // Keep one main-DB guard across the safety snapshot and final apply so
        // the safety file exactly represents the state being replaced.
        let safety_backup = {
            let mut main_conn = lock_conn!(self.conn);
            let safety_backup = Self::backup_database_file_from_conn(
                &backup_file_guard,
                &main_conn,
                target,
                &[backup_path.as_path()],
            )?;
            // Keep this device's proxy/takeover state and live-config backups:
            // the live files on disk are not part of the backup (PRODUCT-66).
            // By default the usage history recorded since the backup is kept
            // too (DB-42): restoring to undo a provider edit must not discard it.
            let mut preserved: Vec<&str> = RESTORE_PRESERVE_TABLES.to_vec();
            if preserve_usage {
                preserved.extend_from_slice(RESTORE_PRESERVE_USAGE_TABLES);
            }
            Self::restore_tables(&main_conn, &staging_conn, &preserved)?;
            Self::restore_device_local_state(&main_conn, &staging_conn)?;
            // DB-02: check placeholders against this keychain and warn.
            Self::adapt_imported_secrets(Some(&main_conn), &staging_conn)?;
            // DB-01: drop orphan rows before the copy goes live.
            Self::enforce_foreign_keys(&staging_conn)?;
            // CCS-084: a restored row drops the tombstone of its deletion.
            super::sync_rows::purge_tombstones_of_live_rows(&staging_conn)?;
            before_replace(safety_backup.as_deref())?;
            let backup = Backup::new(&staging_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            Self::complete_backup(&backup, "恢复主数据库")?;
            safety_backup
        };
        // 整库替换不触发行级 update_hook，显式使代理请求配置快照失效
        self.invalidate_proxy_request_cache();
        let safety_id = safety_backup
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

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

        let _backup_file_guard = lock_backup_file_operations()?;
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

        let _backup_file_guard = lock_backup_file_operations()?;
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
        lock_backup_file_operations, BackupKind, BackupTarget, Database, SYNC_PRESERVE_TABLES,
        SYNC_SKIP_TABLES, SYNC_SYNCED_TABLES,
    };
    use crate::error::AppError;
    use crate::settings::{get_settings, update_settings, AppSettings};
    use rusqlite::Connection;
    use serial_test::serial;

    struct TestHomeGuard {
        previous_test_home: Option<std::ffi::OsString>,
        temp_dir: tempfile::TempDir,
    }

    impl TestHomeGuard {
        fn new() -> Self {
            let temp_dir = tempfile::tempdir().expect("create isolated test home");
            let previous_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", temp_dir.path());
            // Prevent the Windows legacy-HOME fallback without mutating HOME:
            // an existing default DB keeps get_app_config_dir() anchored under
            // CC_SWITCH_TEST_HOME and makes import exercise its safety backup.
            let config_dir = temp_dir.path().join(".cc-switch");
            std::fs::create_dir_all(&config_dir).expect("create isolated config directory");
            std::fs::File::create(config_dir.join("cc-switch.db"))
                .expect("create isolated database sentinel");
            let guard = Self {
                previous_test_home,
                temp_dir,
            };
            let resolved = crate::config::get_app_config_dir();
            assert!(
                resolved.starts_with(guard.temp_dir.path()),
                "isolated test home resolved outside its temp directory: {}",
                resolved.display()
            );
            guard
        }

        fn path(&self) -> &std::path::Path {
            self.temp_dir.path()
        }
    }

    impl Drop for TestHomeGuard {
        fn drop(&mut self) {
            match self.previous_test_home.as_ref() {
                Some(previous) => std::env::set_var("CC_SWITCH_TEST_HOME", previous),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    struct SettingsGuard {
        previous: AppSettings,
    }

    impl SettingsGuard {
        fn with_backup_retain_count(retain: u32) -> Self {
            let previous = get_settings();
            let mut next = previous.clone();
            next.backup_retain_count = Some(retain);
            update_settings(next).expect("set backup retention for test");
            Self { previous }
        }
    }

    impl Drop for SettingsGuard {
        fn drop(&mut self) {
            let _ = update_settings(self.previous.clone());
        }
    }

    /// CCS-090 / X2-08: what export_sql_string_for_sync holds in memory (the
    /// scratch snapshot and the dump) does not grow with proxy_request_logs:
    /// with many log rows the snapshot has the same page count and the export
    /// the same size as with none. (20k rows keep the debug-build test fast;
    /// the assertion is equality, so it holds for any row count.)
    #[test]
    fn sync_export_memory_does_not_depend_on_log_table_size() -> Result<(), AppError> {
        let db = Database::memory()?;
        seed_provider(&db, "p1");
        let page_count = |conn: &Connection| -> Result<i64, AppError> {
            conn.query_row("PRAGMA page_count", [], |r| r.get(0))
                .map_err(|e| AppError::Database(e.to_string()))
        };
        let strip_time = |sql: String| {
            sql.lines()
                .filter(|l| !l.starts_with("-- 生成时间"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let empty_pages = page_count(&db.snapshot_to_memory_without_rows_of(SYNC_SKIP_TABLES)?)?;
        let empty_export = strip_time(db.export_sql_string_for_sync()?);
        db.conn.lock().unwrap().execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 19999)
             INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                 input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
             SELECT printf('req-%08d', i), 'p1', 'claude', 'model-name', 100, 200, '0.0123',
                    321, 200, 1000 + i FROM n;",
        )?;
        let logs: i64 = db.conn.lock().unwrap().query_row(
            "SELECT COUNT(*) FROM proxy_request_logs",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(logs, 20_000);
        assert_eq!(
            page_count(&db.snapshot_to_memory_without_rows_of(SYNC_SKIP_TABLES)?)?,
            empty_pages
        );
        assert_eq!(strip_time(db.export_sql_string_for_sync()?), empty_export);
        Ok(())
    }

    /// DB-43: the sync snapshot copies schema for every table but rows only
    /// for synced tables, and dumps exactly like the full snapshot did.
    #[test]
    fn sync_snapshot_skips_log_rows_and_dumps_like_a_full_snapshot() -> Result<(), AppError> {
        let db = Database::memory()?;
        seed_provider(&db, "p1");
        {
            let conn = db.conn.lock().unwrap();
            for i in 0..50 {
                conn.execute(
                    "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
                     VALUES (?1, 'p1', 'claude', 'm', 1, 1, '0.1', 1, 200, ?2)",
                    rusqlite::params![format!("log-{i}"), 1_000 + i],
                )?;
            }
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('synced_key', 'v')",
                [],
            )?;
        }

        let generation = db.config_generation_for_test();
        let lean = db.snapshot_to_memory_without_rows_of(SYNC_SKIP_TABLES)?;
        assert_eq!(
            db.config_generation_for_test(),
            generation,
            "copying into the scratch schema is not a data change (no auto-sync signal)"
        );
        let logs: i64 =
            lean.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))?;
        assert_eq!(logs, 0, "log rows are not copied");
        let providers: i64 = lean.query_row("SELECT COUNT(*) FROM providers", [], |r| r.get(0))?;
        assert_eq!(providers, 1);

        let full = db.snapshot_to_memory()?;
        let strip_time = |sql: String| {
            sql.lines()
                .filter(|l| !l.starts_with("-- 生成时间"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(
            strip_time(Database::dump_sql(&lean, SYNC_SKIP_TABLES)?),
            strip_time(Database::dump_sql(&full, SYNC_SKIP_TABLES)?)
        );

        // The temporary schema is detached again.
        let conn = db.conn.lock().unwrap();
        let attached: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_database_list WHERE name = 'cc_switch_sync_snapshot'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(attached, 0);
        Ok(())
    }

    #[test]
    fn qualify_create_statement_handles_quoting_and_unique_indexes() {
        use super::qualify_create_statement as q;
        assert_eq!(
            q(
                "CREATE TABLE providers (id TEXT)",
                "table",
                "providers",
                "s"
            )
            .as_deref(),
            Some("CREATE TABLE s.providers (id TEXT)")
        );
        assert_eq!(
            q("CREATE TABLE \"a b\"(x)", "table", "a b", "s").as_deref(),
            Some("CREATE TABLE s.\"a b\"(x)")
        );
        assert_eq!(
            q("CREATE UNIQUE INDEX idx_u ON t(a)", "index", "idx_u", "s").as_deref(),
            Some("CREATE UNIQUE INDEX s.idx_u ON t(a)")
        );
        assert_eq!(q("CREATE VIEW v AS SELECT 1", "view", "v", "s"), None);
        assert_eq!(q("CREATE TABLE other (x)", "table", "providers", "s"), None);
    }

    #[test]
    #[serial]
    fn import_rejects_cross_file_statements_and_leaves_no_file_behind() -> Result<(), AppError> {
        let test_home = TestHomeGuard::new();
        // `VACUUM INTO` 是关键字扫描方案最容易漏的一条：它不含 "ATTACH" 字样，
        // 却和 ATTACH 一样落到 `AuthAction::Attach`（实测），因此同一条规则挡住两者。
        let cases: [(&str, &str); 2] = [
            ("attach", "ATTACH DATABASE '{path}' AS evil;"),
            ("vacuum-into", "VACUUM INTO '{path}';"),
        ];

        for (label, template) in cases {
            let target = test_home
                .path()
                .join(format!("cc-switch-authorizer-{label}.sqlite"));

            // 合法的导出头 + 越界语句。头部校验只比前缀，这份输入过得了它，
            // 真正拦下来的必须是 authorizer。
            let malicious = format!(
                "{}\n{}\n",
                super::CC_SWITCH_SQL_EXPORT_HEADER,
                template.replace("{path}", &target.to_string_lossy().replace('\'', "''"))
            );

            let db = Database::memory()?;
            let result = db.import_sql_string(&malicious);

            let error = result.expect_err("越界 SQL 必须被拒绝");
            assert!(
                error.to_string().to_ascii_lowercase().contains("authoriz"),
                "{label} 必须由 authorizer 拒绝，实际错误: {error}"
            );
            // 光报错不够：文件创建发生在 prepare 之后、暂存库 schema 校验之前，
            // 守卫若失效，即便导入整体失败，文件也已经躺在磁盘上了。
            assert!(
                !target.exists(),
                "被拒绝的 {label} 不得在磁盘上留下文件: {}",
                target.display()
            );
        }
        Ok(())
    }

    /// CCS-033 / P4-07: a dump decides the rows, never the definitions of the
    /// app's tables. A restrictive CHECK on `settings` or an extra UNIQUE index
    /// would otherwise survive in the live DB and refuse later app writes.
    #[test]
    #[serial]
    fn import_replaces_foreign_table_definitions_with_the_canonical_schema() -> Result<(), AppError>
    {
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute_batch(
                "DROP TABLE settings;
                 CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT CHECK (length(value) < 4));
                 INSERT INTO settings (key, value) VALUES ('kept', 'abc');
                 CREATE UNIQUE INDEX evil_unique_provider_name ON providers(name);
                 INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p1', 'claude', 'Same', '{}', '{}');",
            )?;
        }
        let exported = source.export_sql_string()?;
        assert!(exported.contains("CHECK (length(value) < 4)"));
        assert!(exported.contains("evil_unique_provider_name"));

        for (label, target) in [
            ("plain", Database::memory()?),
            ("sync", Database::memory()?),
        ] {
            if label == "plain" {
                target.import_sql_string(&exported)?;
            } else {
                target.import_sql_string_for_sync(&exported)?;
            }
            let conn = crate::database::lock_conn!(target.conn);
            let canonical = Database::memory()?;
            let canonical_conn = crate::database::lock_conn!(canonical.conn);
            let ddl = |c: &Connection| -> Result<String, AppError> {
                Ok(c.query_row(
                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'settings'",
                    [],
                    |row| row.get(0),
                )?)
            };
            assert_eq!(ddl(&conn)?, ddl(&canonical_conn)?, "{label}: settings DDL");
            let kept: String =
                conn.query_row("SELECT value FROM settings WHERE key = 'kept'", [], |row| {
                    row.get(0)
                })?;
            assert_eq!(kept, "abc", "{label}: rows survive the rebuild");
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('long', 'a long value')",
                [],
            )?;
            let evil: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'evil_unique_provider_name')",
                [],
                |row| row.get(0),
            )?;
            assert!(!evil, "{label}: the extra UNIQUE index is gone");
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p2', 'claude', 'Same', '{}', '{}')",
                [],
            )?;
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn canonical_rebuild_of_providers_keeps_child_rows() -> Result<(), AppError> {
        // Review B05: a genuine dump ends with `PRAGMA foreign_keys=ON;`, so
        // rebuilding `providers` must not cascade-delete its child rows nor
        // point the child DDL at the renamed table.
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        let providers_sql: String = {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute_batch(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p1', 'claude', 'One', '{}', '{}');
                 INSERT INTO provider_endpoints (provider_id, app_type, url, added_at)
                 VALUES ('p1', 'claude', 'https://a.example', 1);
                 INSERT INTO provider_health (provider_id, app_type, updated_at)
                 VALUES ('p1', 'claude', 'now');",
            )?;
            conn.query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'providers'",
                [],
                |row| row.get(0),
            )?
        };
        let exported = source.export_sql_string()?;
        assert!(exported.ends_with("PRAGMA foreign_keys=ON;\n"));
        let altered_sql = providers_sql.replacen(
            "PRIMARY KEY (id, app_type)",
            "PRIMARY KEY (id, app_type), CHECK (length(name) < 1000)",
            1,
        );
        assert_ne!(altered_sql, providers_sql);
        let crafted = exported.replacen(&providers_sql, &altered_sql, 1);
        assert_ne!(crafted, exported, "the dump carries the providers DDL");

        for label in ["plain", "sync"] {
            let target = Database::memory()?;
            if label == "plain" {
                target.import_sql_string(&crafted)?;
            } else {
                target.import_sql_string_for_sync(&crafted)?;
            }
            let conn = crate::database::lock_conn!(target.conn);
            let count = |table: &str| -> Result<i64, AppError> {
                Ok(conn.query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE provider_id = 'p1'"),
                    [],
                    |row| row.get(0),
                )?)
            };
            assert_eq!(
                count("provider_endpoints")?,
                1,
                "{label}: endpoints survive"
            );
            assert_eq!(count("provider_health")?, 1, "{label}: health rows survive");
            for child in ["provider_endpoints", "provider_health"] {
                let ddl: String = conn.query_row(
                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [child],
                    |row| row.get(0),
                )?;
                assert!(
                    ddl.contains("REFERENCES providers(") && !ddl.contains("__ccs_import"),
                    "{label}: {child} still references providers: {ddl}"
                );
            }
            let providers_ddl: String = conn.query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'providers'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(
                providers_ddl, providers_sql,
                "{label}: canonical providers DDL"
            );
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn import_still_accepts_a_genuine_export() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        // 白名单收得紧，必须有一条回归防线证明它没误伤自家导出格式——
        // 这条测试红了就说明 dump_sql 写出了白名单没覆盖的语句。
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p1', 'claude', 'Provider One', '{}', '{}')",
                [],
            )?;
        }
        let exported = source.export_sql_string()?;

        let target = Database::memory()?;
        target.import_sql_string(&exported)?;

        let conn = crate::database::lock_conn!(target.conn);
        let name: String = conn.query_row(
            "SELECT name FROM providers WHERE id = 'p1' AND app_type = 'claude'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(name, "Provider One");
        Ok(())
    }

    #[test]
    #[serial]
    fn import_accepts_genuine_export_without_provider_or_mcp_rows() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            let counts: (i64, i64) = conn.query_row(
                "SELECT
                    (SELECT COUNT(*) FROM providers),
                    (SELECT COUNT(*) FROM mcp_servers)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            assert_eq!(counts, (0, 0));
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('empty-export-marker', 'kept')",
                [],
            )?;
        }
        let sql = source.export_sql_string()?;

        let target = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(target.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('target-sentinel', 'claude', 'Must Be Cleared', '{}', '{}')",
                [],
            )?;
        }
        target.import_sql_string(&sql)?;

        let conn = crate::database::lock_conn!(target.conn);
        let counts: (i64, i64) = conn.query_row(
            "SELECT
                (SELECT COUNT(*) FROM providers),
                (SELECT COUNT(*) FROM mcp_servers)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(counts, (0, 0));
        let marker: String = conn.query_row(
            "SELECT value FROM settings WHERE key = 'empty-export-marker'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(marker, "kept");
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_header_only_sql_and_keeps_existing_database() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let target = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(target.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('sentinel', 'claude', 'Existing Provider', '{}', '{}')",
                [],
            )?;
        }

        let header_only = format!(
            "{}\nPRAGMA foreign_keys=OFF;\nBEGIN TRANSACTION;\nCOMMIT;\n",
            super::CC_SWITCH_SQL_EXPORT_HEADER
        );
        let error = target
            .import_sql_string(&header_only)
            .expect_err("缺少原始 schema 的文件必须被拒绝");
        assert!(
            error.to_string().contains("required CC Switch tables")
                || error.to_string().contains("CC Switch 必需表"),
            "应由原始 schema 校验拒绝，实际错误: {error}"
        );

        let conn = crate::database::lock_conn!(target.conn);
        let provider: (i64, String) = conn.query_row(
            "SELECT COUNT(*), MIN(name) FROM providers WHERE id = 'sentinel'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(provider, (1, "Existing Provider".into()));
        Ok(())
    }

    #[test]
    #[serial]
    fn sql_import_preserves_incremental_auto_vacuum() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('vacuum-provider', 'claude', 'Vacuum Provider', '{}', '{}')",
                [],
            )?;
        }
        let sql = source.export_sql_string()?;

        let target = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(target.conn);
            assert_eq!(Database::get_auto_vacuum_mode(&conn)?, 2);
        }

        target.import_sql_string(&sql)?;

        let conn = crate::database::lock_conn!(target.conn);
        assert_eq!(
            Database::get_auto_vacuum_mode(&conn)?,
            2,
            "SQL 导入不得把主库的 INCREMENTAL auto_vacuum 降级为 NONE"
        );
        Ok(())
    }

    /// DB-28: the local proxy's access token, this device's prompt-file
    /// hashes and repo-check caches are device-local (registry scope): not
    /// exported, and an import keeps the local values.
    #[test]
    #[serial]
    fn sync_keeps_registry_device_keys_local() -> Result<(), AppError> {
        // The sync import writes a safety backup under the home dir; use a
        // per-thread home so a parallel test's HOME guard cannot remove it.
        let _home = crate::test_support::isolated_home();
        let remote_db = Database::memory()?;
        seed_provider(&remote_db, "remote-provider");
        remote_db.set_setting("proxy_access_token", "remote-proxy-token")?;
        remote_db.set_setting("prompt_live_written_hash_claude", "remote-hash")?;
        remote_db.set_setting("skill_repo_check:o/r/main", "{\"remote\":true}")?;
        remote_db.set_setting("stream_check_config", "{\"remote\":1}")?;
        let remote_sql = remote_db.export_sql_string_for_sync()?;
        for secret in ["remote-proxy-token", "remote-hash", "\"remote\":true"] {
            assert!(
                !remote_sql.contains(secret),
                "{secret} must not be exported"
            );
        }
        assert!(remote_sql.contains("stream_check_config"));

        let local_db = Database::memory()?;
        local_db.set_setting("proxy_access_token", "local-proxy-token")?;
        local_db.set_setting("prompt_live_written_hash_claude", "local-hash")?;
        local_db.import_sql_string_for_sync(&remote_sql)?;
        assert_eq!(
            local_db.get_setting("proxy_access_token")?.as_deref(),
            Some("local-proxy-token")
        );
        assert_eq!(
            local_db
                .get_setting("prompt_live_written_hash_claude")?
                .as_deref(),
            Some("local-hash")
        );
        assert_eq!(
            local_db.get_setting("stream_check_config")?.as_deref(),
            Some("{\"remote\":1}")
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn sql_file_api_round_trips_existing_export_behavior() -> Result<(), AppError> {
        let test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute_batch(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('file-provider', 'claude', 'File Provider', '{}', '{}');
                 INSERT INTO proxy_request_logs (
                     request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd,
                     latency_ms, status_code, created_at
                 ) VALUES ('file-request', 'file-provider', 'claude', 'claude-file', 5, 3, '0', 10, 200, 1);",
            )?;
        }

        let backup_path = test_home.path().join("round-trip.sql");
        source.export_sql(&backup_path)?;

        let target = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(target.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('target-sentinel', 'claude', 'Must Be Replaced', '{}', '{}')",
                [],
            )?;
        }
        // Replace mode: the file's usage logs are taken too (CCS-068).
        target.import_sql_with_options(&backup_path, false)?;

        let conn = crate::database::lock_conn!(target.conn);
        let providers = conn
            .prepare("SELECT id FROM providers ORDER BY id")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(providers, vec!["file-provider"]);
        let request_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = 'file-request')",
            [],
            |row| row.get(0),
        )?;
        assert!(request_exists, "文件 API 必须完整恢复导出数据");
        Ok(())
    }

    #[test]
    #[serial]
    fn failed_sql_import_keeps_the_existing_database_unchanged() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let target = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(target.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('sentinel', 'claude', 'Existing Provider', '{}', '{}')",
                [],
            )?;
        }

        let invalid_sql = format!(
            "{}\nBEGIN TRANSACTION;\nCREATE TABLE partial (id INTEGER);\nTHIS IS NOT SQL;\n",
            super::CC_SWITCH_SQL_EXPORT_HEADER
        );
        assert!(target.import_sql_string(&invalid_sql).is_err());

        let conn = crate::database::lock_conn!(target.conn);
        let provider: (i64, String, String) = conn.query_row(
            "SELECT COUNT(*), MIN(id), MIN(name) FROM providers",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(provider, (1, "sentinel".into(), "Existing Provider".into()));
        let partial_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'partial')",
            [],
            |row| row.get(0),
        )?;
        assert!(!partial_exists, "失败导入的临时对象不得进入主库");
        Ok(())
    }

    #[test]
    #[serial]
    fn import_rejects_truncated_open_transaction_and_keeps_live_database() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}')",
                [],
            )?;
        }
        let exported = source.export_sql_string()?;
        let truncated = exported
            .strip_suffix("COMMIT;\nPRAGMA foreign_keys=ON;\n")
            .expect("CC Switch export should end with a committed transaction");

        let target = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(target.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-provider', 'claude', 'Live Provider', '{}', '{}')",
                [],
            )?;
        }

        let error = target
            .import_sql_string(truncated)
            .expect_err("an export truncated before COMMIT must be rejected");
        assert!(
            error.to_string().contains("incomplete")
                || error.to_string().contains("未完成")
                || error.to_string().contains("截断"),
            "unexpected error: {error}"
        );

        let conn = crate::database::lock_conn!(target.conn);
        let providers = conn
            .prepare("SELECT id FROM providers ORDER BY id")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(providers, vec!["live-provider"]);
        Ok(())
    }

    #[test]
    #[serial]
    fn import_still_accepts_legacy_single_row_insert_exports() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        // This schema is copied from the v3.8.3 tag. Its data statements use
        // the historical one-row-per-INSERT format and omit all newer columns.
        let legacy = format!(
            "{}\nPRAGMA foreign_keys=OFF;\nPRAGMA user_version=1;\nBEGIN TRANSACTION;\n{}
             INSERT INTO providers (
                 id, app_type, name, settings_config, meta, is_current
             ) VALUES (
                 'legacy-provider', 'claude', 'Legacy Provider',
                 '{{\"anthropicApiKey\":\"sk-old\"}}', '{{}}', 1
             );
             INSERT INTO skills (key, installed, installed_at)
             VALUES ('claude:legacy-skill', 1, 1700000000);
             COMMIT;\nPRAGMA foreign_keys=ON;\n",
            super::CC_SWITCH_SQL_EXPORT_HEADER,
            crate::database::tests::V3_8_SCHEMA_V1_SQL,
        );

        let target = Database::memory()?;
        target.import_sql_string(&legacy)?;

        let conn = crate::database::lock_conn!(target.conn);
        let user_version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(user_version, crate::database::SCHEMA_VERSION);
        let provider: (String, String) = conn.query_row(
            "SELECT name, settings_config FROM providers WHERE id = 'legacy-provider'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(
            provider,
            (
                "Legacy Provider".into(),
                "{\"anthropicApiKey\":\"sk-old\"}".into()
            )
        );
        let cost_multiplier: String = conn.query_row(
            "SELECT cost_multiplier FROM providers WHERE id = 'legacy-provider'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(cost_multiplier, "1.0");
        let skill_snapshot: String = conn.query_row(
            "SELECT value FROM settings WHERE key = 'skills_ssot_migration_snapshot'",
            [],
            |row| row.get(0),
        )?;
        assert!(
            skill_snapshot.contains("legacy-skill"),
            "重建 skills 表时必须保留旧数据迁移快照"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn dump_sql_batches_rows_into_multi_row_inserts() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        // 每行一条 INSERT 是导入慢的根源（恢复侧逐条解析，2 万行实测 21s）。
        // 这条测试钉死批量格式：450 行必须合并成 ceil(450/200) = 3 条语句。
        // 一旦退回到逐行导出，这里立刻变红。
        let db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            for i in 0..450 {
                conn.execute(
                    "INSERT INTO providers (id, app_type, name, settings_config, meta)
                     VALUES (?1, 'claude', 'p', '{}', '{}')",
                    [format!("p{i}")],
                )?;
            }
        }

        let sql = db.export_sql_string()?;
        let insert_count = sql.matches("INSERT INTO \"providers\"").count();
        assert_eq!(
            insert_count, 3,
            "450 行应合并为 3 条多行 INSERT（每批 200 行），实际 {insert_count} 条"
        );

        let target = Database::memory()?;
        target.import_sql_string(&sql)?;
        let conn = crate::database::lock_conn!(target.conn);
        let row_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM providers", [], |row| row.get(0))?;
        assert_eq!(row_count, 450, "批次边界不得漏行或重复行");
        for boundary in [0, 199, 200, 399, 400, 449] {
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM providers WHERE id = ?1)",
                [format!("p{boundary}")],
                |row| row.get(0),
            )?;
            assert!(exists, "批次边界行 p{boundary} 必须完整恢复");
        }
        Ok(())
    }

    #[test]
    fn dump_sql_splits_large_rows_by_statement_bytes() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute(
            "CREATE TABLE large_rows (id INTEGER PRIMARY KEY, payload TEXT NOT NULL)",
            [],
        )?;

        // Each row fits below the byte cap, while any pair exceeds it.
        let payload = "x".repeat(super::INSERT_BATCH_MAX_BYTES / 2 + 1024);
        for id in 1..=3 {
            source.execute(
                "INSERT INTO large_rows (id, payload) VALUES (?1, ?2)",
                rusqlite::params![id, payload],
            )?;
        }

        let sql = Database::dump_sql(&source, &[])?;
        let inserts = sql
            .lines()
            .filter(|line| line.starts_with("INSERT INTO \"large_rows\""))
            .collect::<Vec<_>>();
        assert_eq!(inserts.len(), 3, "超大字段应按 SQL 字节数提前切批");
        assert!(
            inserts
                .iter()
                .all(|statement| statement.len() <= super::INSERT_BATCH_MAX_BYTES),
            "每条可独立容纳的 INSERT 都应保持在字节上限内"
        );

        let target = Connection::open_in_memory()?;
        target.execute_batch(&sql)?;
        let (count, min_len, max_len): (i64, i64, i64) = target.query_row(
            "SELECT COUNT(*), MIN(length(payload)), MAX(length(payload)) FROM large_rows",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(count, 3);
        assert_eq!(min_len, payload.len() as i64);
        assert_eq!(max_len, payload.len() as i64);
        Ok(())
    }

    #[test]
    fn dump_sql_round_trips_generated_columns_and_quoted_identifiers() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute_batch(
            r#"
            CREATE TABLE "generated""values" (
                "a" TEXT NOT NULL,
                "computed" TEXT GENERATED ALWAYS AS ("a" || '-generated') STORED,
                "b""tail" TEXT NOT NULL
            );
            INSERT INTO "generated""values" ("a", "b""tail")
            VALUES ('source', 'ordinary-tail');
            "#,
        )?;

        let sql = Database::dump_sql(&source, &[])?;
        assert!(sql.contains("INSERT INTO \"generated\"\"values\" (\"a\", \"b\"\"tail\") VALUES"));

        let target = Connection::open_in_memory()?;
        target.execute_batch(&sql)?;
        let values: (String, String, String) = target.query_row(
            "SELECT \"a\", \"computed\", \"b\"\"tail\" FROM \"generated\"\"values\"",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(
            values,
            (
                "source".to_string(),
                "source-generated".to_string(),
                "ordinary-tail".to_string()
            )
        );
        Ok(())
    }

    #[test]
    fn dump_sql_preserves_text_bytes_and_real_storage_class() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute_batch(
            "CREATE TABLE scalar_values (
                 label TEXT PRIMARY KEY,
                 value ANY
             ) STRICT;
             INSERT INTO scalar_values VALUES ('nul-text', CAST(X'610062' AS TEXT));
             INSERT INTO scalar_values VALUES ('invalid-text', CAST(X'80FF' AS TEXT));",
        )?;
        for (label, value) in [
            ("real-one", 1.0),
            ("negative-zero", -0.0),
            ("positive-infinity", f64::INFINITY),
            ("negative-infinity", f64::NEG_INFINITY),
        ] {
            source.execute(
                "INSERT INTO scalar_values (label, value) VALUES (?1, ?2)",
                rusqlite::params![label, value],
            )?;
        }

        let sql = Database::dump_sql(&source, &[])?;
        assert!(
            sql.contains("CAST(X'610062' AS TEXT)") && sql.contains("CAST(X'80FF' AS TEXT)"),
            "含 NUL 或非法 UTF-8 的 TEXT 必须使用十六进制表达式"
        );

        let target = Connection::open_in_memory()?;
        target.execute_batch(&sql)?;

        for (label, expected_hex) in [("nul-text", "610062"), ("invalid-text", "80FF")] {
            let (storage_class, bytes): (String, String) = target.query_row(
                "SELECT typeof(value), hex(value) FROM scalar_values WHERE label = ?1",
                [label],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            assert_eq!(storage_class, "text");
            assert_eq!(bytes, expected_hex);
        }

        let real_value = |label: &str| -> Result<(String, f64), rusqlite::Error> {
            target.query_row(
                "SELECT typeof(value), value FROM scalar_values WHERE label = ?1",
                [label],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        };
        let (storage_class, one) = real_value("real-one")?;
        assert_eq!(storage_class, "real");
        assert_eq!(one, 1.0);

        let (storage_class, negative_zero) = real_value("negative-zero")?;
        assert_eq!(storage_class, "real");
        assert_eq!(negative_zero, 0.0);
        assert!(negative_zero.is_sign_negative());

        let (storage_class, positive_infinity) = real_value("positive-infinity")?;
        assert_eq!(storage_class, "real");
        assert_eq!(positive_infinity, f64::INFINITY);

        let (storage_class, negative_infinity) = real_value("negative-infinity")?;
        assert_eq!(storage_class, "real");
        assert_eq!(negative_infinity, f64::NEG_INFINITY);
        Ok(())
    }

    #[test]
    fn dump_sql_preserves_autoincrement_high_water_marks() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute_batch(
            "CREATE TABLE autoincrement_rows (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 value TEXT NOT NULL
             );
             INSERT INTO autoincrement_rows (value) VALUES ('one'), ('two'), ('deleted-high');
             DELETE FROM autoincrement_rows WHERE id = 3;",
        )?;

        let sql = Database::dump_sql(&source, &[])?;
        let target = Connection::open_in_memory()?;
        target.execute_batch(&sql)?;

        let sequence: i64 = target.query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = 'autoincrement_rows'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(sequence, 3, "已删除的最高 ID 仍应保留在序列高水位中");
        target.execute(
            "INSERT INTO autoincrement_rows (value) VALUES ('after-restore')",
            [],
        )?;
        assert_eq!(target.last_insert_rowid(), 4);
        Ok(())
    }

    #[test]
    fn sync_style_restore_preserves_local_autoincrement_high_water_marks() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute_batch(
            "CREATE TABLE autoincrement_rows (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 value TEXT NOT NULL
             );
             INSERT INTO autoincrement_rows (value) VALUES ('one'), ('two'), ('deleted-high');
             DELETE FROM autoincrement_rows WHERE id = 3;",
        )?;

        // A sync dump skips device-local rows and their sequence metadata.
        let staged_sql = Database::dump_sql(&source, &["autoincrement_rows"])?;
        let target = Connection::open_in_memory()?;
        target.execute_batch(&staged_sql)?;
        let staged_sequence_count: i64 = target.query_row(
            "SELECT COUNT(*) FROM sqlite_sequence WHERE name = 'autoincrement_rows'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(staged_sequence_count, 0);

        Database::restore_tables(&source, &target, &["autoincrement_rows"])?;
        let restored_sequence: i64 = target.query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = 'autoincrement_rows'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(restored_sequence, 3);
        target.execute(
            "INSERT INTO autoincrement_rows (value) VALUES ('after-sync')",
            [],
        )?;
        assert_eq!(target.last_insert_rowid(), 4);
        Ok(())
    }

    #[test]
    fn restore_tables_reads_only_insertable_columns() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        let target = Connection::open_in_memory()?;
        for conn in [&source, &target] {
            conn.execute_batch(
                r#"
                CREATE TABLE generated_values (
                    a TEXT NOT NULL,
                    computed TEXT GENERATED ALWAYS AS (a || '-generated') STORED,
                    "b""tail" TEXT NOT NULL
                );
                "#,
            )?;
        }
        source.execute(
            "INSERT INTO generated_values (a, \"b\"\"tail\") VALUES ('new', 'new-tail')",
            [],
        )?;
        target.execute(
            "INSERT INTO generated_values (a, \"b\"\"tail\") VALUES ('old', 'old-tail')",
            [],
        )?;

        Database::restore_tables(&source, &target, &["generated_values"])?;

        let values: (String, String, String) = target.query_row(
            "SELECT a, computed, \"b\"\"tail\" FROM generated_values",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(
            values,
            (
                "new".to_string(),
                "new-generated".to_string(),
                "new-tail".to_string()
            )
        );
        Ok(())
    }

    #[test]
    fn restore_tables_rolls_back_all_tables_on_late_failure() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute_batch(
            "CREATE TABLE first_table (value TEXT NOT NULL);
             CREATE TABLE second_table (value INTEGER NOT NULL);
             INSERT INTO first_table VALUES ('replacement');
             INSERT INTO second_table VALUES (-1);",
        )?;

        let target = Connection::open_in_memory()?;
        target.execute_batch(
            "CREATE TABLE first_table (value TEXT NOT NULL);
             CREATE TABLE second_table (value INTEGER NOT NULL CHECK (value >= 0));
             INSERT INTO first_table VALUES ('sentinel-first');
             INSERT INTO second_table VALUES (7);",
        )?;

        let result = Database::restore_tables(&source, &target, &["first_table", "second_table"]);
        assert!(result.is_err(), "第二张表的约束错误必须终止恢复");

        let first: String =
            target.query_row("SELECT value FROM first_table", [], |row| row.get(0))?;
        let second: i64 =
            target.query_row("SELECT value FROM second_table", [], |row| row.get(0))?;
        assert_eq!(first, "sentinel-first", "第一张表必须随事务整体回滚");
        assert_eq!(second, 7, "失败表的 DELETE 也必须回滚");
        Ok(())
    }

    /// CCS-071 bench: a download that preserves 100k request-log rows copies
    /// them into the on-disk staging database in one transaction, well under
    /// 2 s in a release build. Debug builds get a looser bound.
    #[test]
    fn restore_tables_copies_100k_request_logs_quickly() -> Result<(), AppError> {
        const ROWS: i64 = 100_000;
        let dir = tempfile::tempdir().unwrap();
        let source = Connection::open(dir.path().join("main.db"))?;
        let target = Connection::open(dir.path().join("staging.db"))?;
        let ddl = "CREATE TABLE proxy_request_logs (
            request_id TEXT PRIMARY KEY, provider_id TEXT NOT NULL, app_type TEXT NOT NULL,
            model TEXT NOT NULL, request_model TEXT, input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0, total_cost_usd TEXT NOT NULL DEFAULT '0',
            latency_ms INTEGER NOT NULL, status_code INTEGER NOT NULL, error_message TEXT,
            session_id TEXT, created_at INTEGER NOT NULL
        )";
        source.execute_batch(ddl)?;
        target.execute_batch(ddl)?;
        {
            let tx = source.unchecked_transaction()?;
            let mut stmt = tx.prepare(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                 request_model, input_tokens, output_tokens, total_cost_usd, latency_ms,
                 status_code, session_id, created_at)
                 VALUES (?1, 'p1', 'claude', 'claude-sonnet', 'alias', ?2, ?3, '0.0123',
                         ?4, 200, 'session-abc', ?5)",
            )?;
            for i in 0..ROWS {
                stmt.execute(rusqlite::params![
                    format!("req-{i:08}"),
                    i % 5000,
                    i % 700,
                    i % 900,
                    1_700_000_000 + i
                ])?;
            }
            drop(stmt);
            tx.commit()?;
        }

        let started = std::time::Instant::now();
        Database::restore_tables(&source, &target, &["proxy_request_logs"])?;
        let elapsed = started.elapsed();

        let copied: i64 =
            target.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                row.get(0)
            })?;
        assert_eq!(copied, ROWS);
        let limit = if cfg!(debug_assertions) {
            std::time::Duration::from_secs(10)
        } else {
            std::time::Duration::from_secs(2)
        };
        assert!(
            elapsed < limit,
            "restore_tables took {elapsed:?} for {ROWS} rows (limit {limit:?})"
        );
        eprintln!("restore_tables: {ROWS} rows in {elapsed:?}");
        Ok(())
    }

    #[test]
    fn dump_sql_loads_rows_before_creating_triggers() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute_batch(
            "CREATE TABLE triggered_rows (seq INTEGER PRIMARY KEY);
             INSERT INTO triggered_rows VALUES (1), (2), (3);
             CREATE TRIGGER ignore_second_row
             BEFORE INSERT ON triggered_rows
             WHEN NEW.seq = 2
             BEGIN
                 SELECT RAISE(IGNORE);
             END;",
        )?;

        let sql = Database::dump_sql(&source, &[])?;
        let data_pos = sql.find("INSERT INTO \"triggered_rows\"").unwrap();
        let trigger_pos = sql.find("CREATE TRIGGER ignore_second_row").unwrap();
        assert!(data_pos < trigger_pos, "触发器必须在数据恢复完成后创建");

        let target = Connection::open_in_memory()?;
        target.execute_batch(&sql)?;
        let rows = target
            .prepare("SELECT seq FROM triggered_rows ORDER BY seq")?
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(rows, vec![1, 2, 3]);
        let trigger_exists: bool = target.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'trigger' AND name = 'ignore_second_row')",
            [],
            |row| row.get(0),
        )?;
        assert!(trigger_exists, "触发器本身仍必须随备份恢复");
        Ok(())
    }

    #[test]
    fn dump_sql_preserves_indexes_and_views() -> Result<(), AppError> {
        let source = Connection::open_in_memory()?;
        source.execute_batch(
            "CREATE TABLE indexed_rows (id INTEGER PRIMARY KEY, value TEXT NOT NULL);
             CREATE UNIQUE INDEX indexed_rows_value_idx ON indexed_rows(value);
             CREATE VIEW indexed_rows_view AS
                 SELECT id, value FROM indexed_rows WHERE value LIKE 'kept%';
             CREATE TRIGGER a_insert_indexed_rows_view
             INSTEAD OF INSERT ON indexed_rows_view
             BEGIN
                 INSERT INTO indexed_rows (id, value) VALUES (NEW.id, NEW.value);
             END;
             INSERT INTO indexed_rows VALUES (1, 'kept-value'), (2, 'hidden-value');",
        )?;

        let sql = Database::dump_sql(&source, &[])?;
        let target = Connection::open_in_memory()?;
        target.execute_batch(&sql)?;

        for (object_type, object_name) in [
            ("index", "indexed_rows_value_idx"),
            ("view", "indexed_rows_view"),
            ("trigger", "a_insert_indexed_rows_view"),
        ] {
            let exists: bool = target.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM sqlite_master WHERE type = ?1 AND name = ?2
                )",
                [object_type, object_name],
                |row| row.get(0),
            )?;
            assert!(exists, "{object_type} {object_name} 必须随 SQL dump 恢复");
        }

        target.execute(
            "INSERT INTO indexed_rows_view (id, value) VALUES (3, 'kept-via-trigger')",
            [],
        )?;
        let view_rows = target
            .prepare("SELECT id, value FROM indexed_rows_view ORDER BY id")?
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(
            view_rows,
            vec![
                (1, "kept-value".to_string()),
                (3, "kept-via-trigger".to_string()),
            ]
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn multi_row_dump_round_trips_special_values() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        // 多行 VALUES 的转义面比单行宽：单引号、换行、英文逗号（列分隔符）、
        // 中文、emoji、BLOB、NULL——任何一个处理错都会让整批语法崩掉或数据变形。
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('special', 'claude', ?1, ?2, '{}')",
                rusqlite::params!["O'Brien,\n第二行 \"quoted\" 😀", "{\"key\": \"it's, ok\"}"],
            )?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('with-blob', 'claude', 'blob', X'00FF10', '{}')",
                [],
            )?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta, category)
                 VALUES ('with-null', 'claude', 'nullcat', '{}', '{}', NULL)",
                [],
            )?;
        }

        let sql = source.export_sql_string()?;
        let target = Database::memory()?;
        target.import_sql_string(&sql)?;

        let conn = crate::database::lock_conn!(target.conn);
        let name: String = conn.query_row(
            "SELECT name FROM providers WHERE id = 'special'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(name, "O'Brien,\n第二行 \"quoted\" 😀");
        let cfg: String = conn.query_row(
            "SELECT settings_config FROM providers WHERE id = 'special'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(cfg, "{\"key\": \"it's, ok\"}");

        let blob_type: String = conn.query_row(
            "SELECT typeof(settings_config) FROM providers WHERE id = 'with-blob'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(blob_type, "blob", "BLOB 存储类型必须在往返后保留");
        let blob: Vec<u8> = conn.query_row(
            "SELECT settings_config FROM providers WHERE id = 'with-blob'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(blob, vec![0x00, 0xFF, 0x10]);

        let category: Option<String> = conn.query_row(
            "SELECT category FROM providers WHERE id = 'with-null'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(category, None, "NULL 必须在往返后保留");
        Ok(())
    }

    #[test]
    #[serial]
    fn full_sql_backup_still_round_trips_session_cursors() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute_batch(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('cursor-provider', 'claude', 'Cursor Provider', '{}', '{}');
                 INSERT INTO session_log_sync (
                     file_path, last_modified, last_line_offset, last_synced_at
                 ) VALUES ('/local/sessions/manual-backup.jsonl', 11, 22, 33);",
            )?;
        }

        let sql = source.export_sql_string()?;
        let target = Database::memory()?;
        // Replace mode takes the file's session cursors (CCS-068).
        target.import_sql_string_with_options(&sql, false)?;

        let conn = crate::database::lock_conn!(target.conn);
        let cursor: (String, i64, i64, i64) = conn.query_row(
            "SELECT file_path, last_modified, last_line_offset, last_synced_at
             FROM session_log_sync",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        assert_eq!(
            cursor,
            ("/local/sessions/manual-backup.jsonl".into(), 11, 22, 33,)
        );
        Ok(())
    }

    /// CCS-068: a full export from device Y (takeover active, live backups,
    /// gateway token, usage) imported on device X keeps X's live-config
    /// backups, proxy/takeover columns, device-scoped settings and usage, so
    /// X's next start has no live backup to "recover" Y's files from.
    #[test]
    #[serial]
    fn sql_import_keeps_target_device_state_and_live_backups() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        seed_provider(&source, "p1");
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute_batch(
                "INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                     VALUES ('claude', '{\"env\":{\"Y\":\"1\"}}', '2026-01-01');
                 UPDATE proxy_config SET live_takeover_active = 1, enabled = 1,
                     proxy_enabled = 1, listen_port = 25000 WHERE app_type = 'claude';
                 INSERT OR REPLACE INTO settings (key, value)
                     VALUES ('claude_desktop_gateway_token', 'y-token');
                 INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
                     VALUES ('y-request', 'p1', 'claude', 'm', 1, 1, '0', 1, 200, 1);",
            )?;
        }
        let sql = source.export_sql_string()?;

        let target = Database::memory()?;
        let device_row = |db: &Database| -> Result<(i64, i64, i64, i64), AppError> {
            let conn = crate::database::lock_conn!(db.conn);
            Ok(conn.query_row(
                "SELECT live_takeover_active, enabled, proxy_enabled, listen_port
                 FROM proxy_config WHERE app_type = 'claude'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?)
        };
        {
            let conn = crate::database::lock_conn!(target.conn);
            conn.execute_batch(
                "INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                     VALUES ('codex', 'x-own-backup', '2026-02-02');
                 INSERT OR REPLACE INTO settings (key, value)
                     VALUES ('claude_desktop_gateway_token', 'x-token');
                 INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
                     VALUES ('x-request', 'p1', 'claude', 'm', 1, 1, '0', 1, 200, 1);",
            )?;
        }
        let before = device_row(&target)?;

        target.import_sql_string(&sql)?;

        assert_eq!(device_row(&target)?, before, "takeover columns are X's");
        let conn = crate::database::lock_conn!(target.conn);
        let backups = conn
            .prepare("SELECT app_type, original_config FROM proxy_live_backup ORDER BY app_type")?
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(
            backups,
            vec![("codex".to_string(), "x-own-backup".to_string())],
            "X's live backups are kept and Y's are not imported"
        );
        let token: String = conn.query_row(
            "SELECT value FROM settings WHERE key = 'claude_desktop_gateway_token'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(token, "x-token", "device-scoped settings are X's");
        let requests = conn
            .prepare("SELECT request_id FROM proxy_request_logs ORDER BY request_id")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(requests, vec!["x-request"], "usage history kept by default");
        let provider_imported: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM providers WHERE id = 'p1')",
            [],
            |row| row.get(0),
        )?;
        assert!(provider_imported, "config rows come from the file");
        Ok(())
    }

    /// CCS-068: with no live backups on the importing device, the import
    /// leaves none, so startup does not run `recover_from_crash`; replace
    /// mode takes the file's usage history.
    #[test]
    #[serial]
    fn sql_import_into_device_without_backups_leaves_nothing_to_recover() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        seed_provider(&source, "p1");
        {
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute_batch(
                "INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                     VALUES ('claude', 'y-backup', '2026-01-01');
                 UPDATE proxy_config SET live_takeover_active = 1 WHERE app_type = 'claude';
                 INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
                     VALUES ('y-request', 'p1', 'claude', 'm', 1, 1, '0', 1, 200, 1);",
            )?;
        }
        let sql = source.export_sql_string()?;
        let target = Database::memory()?;
        target.import_sql_string_with_options(&sql, false)?;

        let has_backups = tauri::async_runtime::block_on(target.has_any_live_backup())?;
        assert!(!has_backups, "startup must find no live backup to restore");
        let conn = crate::database::lock_conn!(target.conn);
        let takeover: i64 = conn.query_row(
            "SELECT COALESCE(MAX(live_takeover_active), 0) FROM proxy_config",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(takeover, 0, "takeover flags are not imported");
        let replaced: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = 'y-request')",
            [],
            |row| row.get(0),
        )?;
        assert!(replaced, "replace mode takes the file's usage history");
        Ok(())
    }

    #[test]
    fn every_sync_preserved_table_is_skipped_from_remote_payloads() {
        for table in super::SYNC_PRESERVE_TABLES {
            assert!(
                super::SYNC_SKIP_TABLES.contains(table),
                "本地保留表 {table} 也必须从远端 payload 中排除"
            );
        }
    }

    fn exported_sql_with(extra: &str) -> Result<String, AppError> {
        let db = Database::memory()?;
        seed_provider(&db, "p1");
        let sql = db.export_sql_string()?;
        let marker = "COMMIT;";
        let idx = sql.rfind(marker).expect("export ends with COMMIT");
        Ok(format!("{}{extra}\n{}", &sql[..idx], &sql[idx..]))
    }

    /// DB-12: invalid UTF-8 in a TEXT column neither fails the export nor is
    /// altered by an export/import round trip; the file export streams.
    #[test]
    #[serial]
    fn export_keeps_invalid_utf8_text_and_streams_to_file() -> Result<(), AppError> {
        let source = Database::memory()?;
        seed_provider(&source, "p1");
        {
            let conn = source.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd, latency_ms, status_code,
                    error_message, created_at)
                 VALUES ('bad-utf8', 'p1', 'claude', 'm', 1, 1, '0', 1, 500,
                    CAST(X'6F6BFF00FE' AS TEXT), 1000)",
                [],
            )?;
        }
        let sql = source.export_sql_string()?;
        assert!(sql.contains("CAST(X'6F6BFF00FE' AS TEXT)"), "{sql}");

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("export.sql");
        source.export_sql(&path)?;
        let from_file = std::fs::read_to_string(&path).expect("read export");
        assert!(from_file.starts_with(super::CC_SWITCH_SQL_EXPORT_HEADER));
        assert!(from_file.contains("CAST(X'6F6BFF00FE' AS TEXT)"));

        let target = Database::memory()?;
        target.import_sql_string_with_options(&sql, false)?;
        let conn = target.conn.lock().unwrap();
        let (kind, bytes): (String, Vec<u8>) = conn.query_row(
            "SELECT typeof(error_message), CAST(error_message AS BLOB)
             FROM proxy_request_logs WHERE request_id = 'bad-utf8'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(kind, "text");
        assert_eq!(bytes, vec![0x6F, 0x6B, 0xFF, 0x00, 0xFE]);
        Ok(())
    }

    /// Review S29: the streamed export goes through config's atomic write, so
    /// exporting over an existing file in a directory where no temp file can be
    /// created (Flatpak single-file grant) rewrites the file in place instead of
    /// failing. As root the directory stays writable and the regular
    /// temp-file + rename path runs; the content checks hold either way.
    #[cfg(unix)]
    #[test]
    #[serial]
    fn export_sql_falls_back_to_in_place_write_when_dir_is_not_writable() -> Result<(), AppError> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let source = Database::memory()?;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("export.sql");
        std::fs::write(&path, "x".repeat(64 * 1024)).expect("seed export");
        let inode = std::fs::metadata(&path).expect("metadata").ino();

        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555))
            .expect("chmod dir");
        // Root ignores directory permissions: detect it with a probe file.
        let probe = dir.path().join("probe");
        let dir_writable = std::fs::write(&probe, b"").is_ok();
        let _ = std::fs::remove_file(&probe);

        let result = source.export_sql(&path);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))
            .expect("restore dir mode");
        result?;

        let exported = std::fs::read_to_string(&path).expect("read export");
        assert!(exported.starts_with(super::CC_SWITCH_SQL_EXPORT_HEADER));
        assert!(!exported.contains("xxxx"), "old content must be truncated");
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .filter(|e| e.file_name() != "export.sql")
            .collect();
        assert!(leftovers.is_empty(), "no temp files left behind");
        if !dir_writable {
            assert_eq!(
                std::fs::metadata(&path).expect("metadata").ino(),
                inode,
                "the in-place fallback keeps the inode"
            );
        }
        Database::memory()?.import_sql_string(&exported)?;
        Ok(())
    }

    #[test]
    #[serial]
    fn sql_import_rejects_insert_into_unknown_table() -> Result<(), AppError> {
        let sql = exported_sql_with("INSERT INTO \"not_an_app_table\" VALUES (1);")?;
        let target = Database::memory()?;
        seed_provider(&target, "live-provider");
        target
            .import_sql_string(&sql)
            .expect_err("INSERT into an unknown table must be rejected");
        assert_eq!(
            query_i64(
                &target,
                "SELECT COUNT(*) FROM providers WHERE id = 'live-provider'"
            ),
            1,
            "live data is untouched"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn sql_import_drops_orphan_rows_that_violate_foreign_keys() -> Result<(), AppError> {
        let sql = exported_sql_with(
            "INSERT INTO \"provider_endpoints\" (provider_id, app_type, url, added_at) \
             VALUES ('ghost', 'claude', 'https://orphan.example', 0);",
        )?;
        let target = Database::memory()?;
        target.import_sql_string(&sql)?;
        assert_eq!(
            query_i64(
                &target,
                "SELECT COUNT(*) FROM provider_endpoints WHERE provider_id = 'ghost'"
            ),
            0
        );
        assert_eq!(
            query_i64(&target, "SELECT COUNT(*) FROM providers WHERE id = 'p1'"),
            1
        );
        Ok(())
    }

    /// DB-35: rows written by other writers while a sync import runs are kept.
    #[test]
    #[serial]
    fn sync_import_keeps_rows_written_concurrently() -> Result<(), AppError> {
        let remote_db = Database::memory()?;
        seed_provider(&remote_db, "remote-provider");
        let remote_sql = remote_db.export_sql_string_for_sync()?;

        let local_db = Database::memory()?;
        seed_provider(&local_db, "local-provider");
        std::thread::scope(|scope| -> Result<(), AppError> {
            let writer = scope.spawn(|| {
                for i in 0..1000 {
                    let conn = local_db.conn.lock().unwrap();
                    conn.execute(
                        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                            input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
                         VALUES (?1, 'local-provider', 'claude', 'm', 1, 1, '0', 1, 200, ?2)",
                        rusqlite::params![format!("concurrent-{i}"), 1000 + i],
                    )
                    .unwrap();
                    if i == 500 {
                        conn.execute(
                            "INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                             VALUES ('codex', 'live', '2026-01-01')",
                            [],
                        )
                        .unwrap();
                    }
                }
            });
            local_db.import_sql_string_for_sync(&remote_sql)?;
            writer.join().expect("writer thread");
            Ok(())
        })?;

        assert_eq!(
            query_i64(
                &local_db,
                "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id LIKE 'concurrent-%'"
            ),
            1000
        );
        assert_eq!(
            query_i64(&local_db, "SELECT COUNT(*) FROM proxy_live_backup"),
            1
        );
        assert_eq!(
            query_i64(
                &local_db,
                "SELECT COUNT(*) FROM providers WHERE id = 'remote-provider'"
            ),
            1
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_preserves_local_only_tables() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let remote_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote_db.conn);
            conn.execute_batch(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}');
                 INSERT INTO proxy_request_logs (
                     request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd,
                     latency_ms, status_code, created_at
                 ) VALUES ('remote-request', 'remote-provider', 'claude', 'remote-model', 1, 1, '1', 1, 200, 1);
                 INSERT INTO usage_daily_rollups (
                     date, app_type, provider_id, model, request_count, success_count,
                     input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                     total_cost_usd, avg_latency_ms
                 ) VALUES ('2099-01-01', 'claude', 'remote-provider', 'remote-model', 1, 1, 1, 1, 0, 0, '1', 1);
                 INSERT INTO stream_check_logs (
                     provider_id, provider_name, app_type, status, success, message,
                     response_time_ms, http_status, model_used, retry_count, tested_at
                 ) VALUES ('remote-provider', 'Remote Provider', 'claude', 'failed', 0, 'remote', 1, 500, 'remote-model', 0, 1);
                 INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                 VALUES ('claude', 'remote-live', '2099-01-01');
                 INSERT INTO provider_health (
                     provider_id, app_type, is_healthy, consecutive_failures, updated_at
                 ) VALUES ('remote-provider', 'claude', 0, 9, '2099-01-01');
                 INSERT INTO session_log_sync (
                     file_path, last_modified, last_line_offset, last_synced_at
                 ) VALUES ('/remote/sessions/one.jsonl', 9, 99, 999);",
            )?;
        }
        let remote_sql = remote_db.export_sql_string_for_sync()?;
        let exported = Connection::open_in_memory()?;
        exported.execute_batch(&remote_sql)?;
        let skipped_counts: (i64, i64, i64, i64, i64, i64) = exported.query_row(
            "SELECT
                (SELECT COUNT(*) FROM proxy_request_logs),
                (SELECT COUNT(*) FROM stream_check_logs),
                (SELECT COUNT(*) FROM provider_health),
                (SELECT COUNT(*) FROM proxy_live_backup),
                (SELECT COUNT(*) FROM usage_daily_rollups),
                (SELECT COUNT(*) FROM session_log_sync)",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )?;
        assert_eq!(skipped_counts, (0, 0, 0, 0, 0, 0));

        let local_db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute_batch(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('local-provider', 'claude', 'Local Provider', '{}', '{}');
                 INSERT INTO proxy_request_logs (
                     request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd,
                     latency_ms, status_code, created_at
                 ) VALUES ('req-1', 'local-provider', 'claude', 'claude-3', 100, 50, '0.01', 120, 200, 1000);
                 INSERT INTO usage_daily_rollups (
                     date, app_type, provider_id, model, request_count, success_count,
                     input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                     total_cost_usd, avg_latency_ms
                 ) VALUES ('2026-03-01', 'claude', 'local-provider', 'claude-3', 7, 7, 700, 350, 0, 0, '0.07', 120);
                 INSERT INTO stream_check_logs (
                     provider_id, provider_name, app_type, status, success, message,
                     response_time_ms, http_status, model_used, retry_count, tested_at
                 ) VALUES ('local-provider', 'Local Provider', 'claude', 'operational', 1, 'local-ok', 42, 200, 'claude-3', 0, 1000);
                 INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                 VALUES ('claude', '{\"local\":true}', '2026-03-01');
                 INSERT INTO provider_health (
                     provider_id, app_type, is_healthy, consecutive_failures, updated_at
                 ) VALUES ('local-provider', 'claude', 1, 0, '2026-03-01');
                 INSERT INTO session_log_sync (
                     file_path, last_modified, last_line_offset, last_synced_at
                 ) VALUES ('/local/sessions/one.jsonl', 10, 123, 456);",
            )?;
        }

        local_db.import_sql_string_for_sync(&remote_sql)?;

        let conn = crate::database::lock_conn!(local_db.conn);
        let providers = conn
            .prepare("SELECT id FROM providers ORDER BY id")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(providers, vec!["remote-provider"]);

        let preserved_counts: (i64, i64, i64, i64, i64) = conn.query_row(
            "SELECT
                (SELECT COUNT(*) FROM proxy_request_logs),
                (SELECT COUNT(*) FROM stream_check_logs),
                (SELECT COUNT(*) FROM proxy_live_backup),
                (SELECT COUNT(*) FROM usage_daily_rollups),
                (SELECT COUNT(*) FROM session_log_sync)",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )?;
        assert_eq!(
            preserved_counts,
            (1, 1, 1, 1, 1),
            "同步导入必须替换配置，同时保留本机日志、Live 备份与会话游标"
        );

        let preserved_values: (String, String, i64, String, i64, String, i64) = conn.query_row(
            "SELECT
                (SELECT request_id FROM proxy_request_logs),
                (SELECT model FROM proxy_request_logs),
                (SELECT input_tokens FROM proxy_request_logs),
                (SELECT date FROM usage_daily_rollups),
                (SELECT request_count FROM usage_daily_rollups),
                (SELECT message FROM stream_check_logs),
                (SELECT response_time_ms FROM stream_check_logs)",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )?;
        assert_eq!(
            preserved_values,
            (
                "req-1".into(),
                "claude-3".into(),
                100,
                "2026-03-01".into(),
                7,
                "local-ok".into(),
                42,
            )
        );

        let live_backup: (String, String) = conn.query_row(
            "SELECT original_config, backed_up_at FROM proxy_live_backup WHERE app_type = 'claude'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(
            live_backup,
            ("{\"local\":true}".into(), "2026-03-01".into())
        );
        let session_cursor: (String, i64, i64, i64) = conn.query_row(
            "SELECT file_path, last_modified, last_line_offset, last_synced_at
             FROM session_log_sync",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        assert_eq!(
            session_cursor,
            ("/local/sessions/one.jsonl".into(), 10, 123, 456)
        );
        let provider_health_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM provider_health", [], |row| row.get(0))?;
        assert_eq!(
            provider_health_count, 0,
            "同步导入应清除可重建的本地 provider_health 状态"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn failed_backup_publish_leaves_no_visible_or_temporary_file() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let db = Database::init()?;
        let backup_dir = crate::config::get_app_config_dir().join("backups");
        std::fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
        let mut files_before = std::fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name())
            .collect::<Vec<_>>();
        files_before.sort();
        let mut visible_before = Database::list_backups()?
            .into_iter()
            .map(|entry| entry.filename)
            .collect::<Vec<_>>();
        visible_before.sort();

        let error = {
            let backup_file_guard = lock_backup_file_operations()?;
            let conn = crate::database::lock_conn!(db.conn);
            Database::backup_database_file_from_conn_with_hook(
                &backup_file_guard,
                &conn,
                &BackupTarget::current(BackupKind::Auto),
                &[],
                |temp_path, target_path| {
                    assert!(
                        temp_path.exists(),
                        "completed backup should exist before publish"
                    );
                    assert_ne!(
                        temp_path.extension().and_then(|ext| ext.to_str()),
                        Some("db"),
                        "staging files must stay invisible to backup discovery"
                    );
                    assert!(!target_path.exists());
                    Err(AppError::Config("simulated publish failure".to_string()))
                },
            )
        }
        .expect_err("publish failure must be returned");
        assert!(error.to_string().contains("simulated publish failure"));
        let mut visible_after = Database::list_backups()?
            .into_iter()
            .map(|entry| entry.filename)
            .collect::<Vec<_>>();
        visible_after.sort();
        assert_eq!(visible_after, visible_before);
        let mut files_after = std::fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name())
            .collect::<Vec<_>>();
        files_after.sort();
        assert_eq!(
            files_after, files_before,
            "failed publish must not leave either a visible backup or a temporary file"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn backup_publish_retries_a_noclobber_name_collision() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let _settings = SettingsGuard::with_backup_retain_count(10);
        let db = Database::init()?;
        let mut claimed_path = None;

        let published_path = {
            let backup_file_guard = lock_backup_file_operations()?;
            let conn = crate::database::lock_conn!(db.conn);
            Database::backup_database_file_from_conn_with_hook(
                &backup_file_guard,
                &conn,
                &BackupTarget::current(BackupKind::Auto),
                &[],
                |_, target_path| {
                    claimed_path = Some(target_path.to_path_buf());
                    std::fs::write(target_path, b"claimed by another process")
                        .map_err(|e| AppError::io(target_path, e))?;
                    Ok(())
                },
            )?
            .expect("file-backed database should create a backup")
        };

        let claimed_path = claimed_path.expect("publish hook should receive the first target");
        assert_ne!(published_path, claimed_path);
        assert_eq!(
            std::fs::read(&claimed_path).map_err(|e| AppError::io(&claimed_path, e))?,
            b"claimed by another process"
        );
        let published_conn = Connection::open_with_flags(
            &published_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        Database::validate_sqlite_integrity(&published_conn)?;

        let backup_dir = crate::config::get_app_config_dir().join("backups");
        let temporary_files = std::fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".cc-switch-backup-")
            })
            .count();
        assert_eq!(
            temporary_files, 0,
            "publish retry must consume the temp file"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn concurrent_backup_renames_never_overwrite_the_shared_target() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let _settings = SettingsGuard::with_backup_retain_count(10);
        let db = Database::init()?;
        let mut source_filenames = Vec::new();
        for provider_id in ["first-source", "second-source"] {
            {
                let conn = crate::database::lock_conn!(db.conn);
                conn.execute("DELETE FROM providers", [])?;
                conn.execute(
                    "INSERT INTO providers (id, app_type, name, settings_config, meta)
                     VALUES (?1, 'claude', ?1, '{}', '{}')",
                    [provider_id],
                )?;
            }
            let source_path = db
                .backup_database_file()?
                .expect("file-backed database should create a backup");
            source_filenames.push(
                source_path
                    .file_name()
                    .expect("backup should have a filename")
                    .to_string_lossy()
                    .into_owned(),
            );
        }

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let handles = source_filenames
            .iter()
            .cloned()
            .map(|source_filename| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    Database::rename_backup(&source_filename, "shared-target")
                        .map_err(|e| e.to_string())
                })
            })
            .collect::<Vec<_>>();
        barrier.wait();
        let results = handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .map_err(|_| AppError::Config("rename thread panicked".to_string()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);

        let backup_dir = crate::config::get_app_config_dir().join("backups");
        let target_path = backup_dir.join("shared-target.db");
        let remaining_source = source_filenames
            .iter()
            .map(|filename| backup_dir.join(filename))
            .find(|path| path.exists())
            .expect("the losing source must remain after the target collision");
        let mut provider_ids = [&target_path, &remaining_source]
            .into_iter()
            .map(|path| -> Result<String, AppError> {
                let conn =
                    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                conn.query_row("SELECT id FROM providers", [], |row| row.get(0))
                    .map_err(AppError::from)
            })
            .collect::<Result<Vec<_>, _>>()?;
        provider_ids.sort();
        assert_eq!(provider_ids, vec!["first-source", "second-source"]);
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_keeps_local_writes_that_arrive_after_staging() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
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
        }

        local_db.import_sql_string_inner_with_hook(
            &remote_sql,
            super::SYNC_PRESERVE_TABLES,
            true,
            || {
                // Deterministically simulate writes after the remote SQL has
                // finished staging but before the main database is replaced.
                let conn = crate::database::lock_conn!(local_db.conn);
                conn.execute_batch(
                    "INSERT INTO proxy_request_logs (
                         request_id, provider_id, app_type, model,
                         input_tokens, output_tokens, total_cost_usd,
                         latency_ms, status_code, created_at
                     ) VALUES ('late-request', 'local-provider', 'claude', 'late-model', 1, 1, '0', 1, 200, 1);
                     INSERT INTO usage_daily_rollups (
                         date, app_type, provider_id, model, request_count, success_count,
                         input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                         total_cost_usd, avg_latency_ms
                     ) VALUES ('2026-08-04', 'claude', 'local-provider', 'late-model', 1, 1, 1, 1, 0, 0, '0', 1);
                     INSERT INTO stream_check_logs (
                         provider_id, provider_name, app_type, status, success, message,
                         response_time_ms, http_status, model_used, retry_count, tested_at
                     ) VALUES ('local-provider', 'Local Provider', 'claude', 'operational', 1, 'late', 1, 200, 'late-model', 0, 1);
                     INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                     VALUES ('claude', 'late-live', '2026-08-04');
                     INSERT INTO session_log_sync (
                         file_path, last_modified, last_line_offset, last_synced_at
                     ) VALUES ('/local/sessions/late.jsonl', 1, 2, 3);",
                )?;
                Ok(())
            },
        )?;

        let conn = crate::database::lock_conn!(local_db.conn);
        let providers = conn
            .prepare("SELECT id FROM providers ORDER BY id")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(providers, vec!["remote-provider"]);
        let preserved_counts: (i64, i64, i64, i64, i64) = conn.query_row(
            "SELECT
                (SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = 'late-request'),
                (SELECT COUNT(*) FROM usage_daily_rollups WHERE date = '2026-08-04'),
                (SELECT COUNT(*) FROM stream_check_logs WHERE message = 'late'),
                (SELECT COUNT(*) FROM proxy_live_backup WHERE original_config = 'late-live'),
                (SELECT COUNT(*) FROM session_log_sync WHERE file_path = '/local/sessions/late.jsonl')",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )?;
        assert_eq!(preserved_counts, (1, 1, 1, 1, 1));
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_safety_backup_captures_late_local_writes() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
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

        let local_db = Database::init()?;
        {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('local-provider', 'claude', 'Local Provider', '{}', '{}')",
                [],
            )?;
        }

        let safety_id = local_db.import_sql_string_inner_with_hook(
            &remote_sql,
            super::SYNC_PRESERVE_TABLES,
            true,
            || {
                let conn = crate::database::lock_conn!(local_db.conn);
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                         request_id, provider_id, app_type, model,
                         input_tokens, output_tokens, total_cost_usd,
                         latency_ms, status_code, created_at
                     ) VALUES ('late-request', 'local-provider', 'claude', 'late-model', 1, 1, '0', 1, 200, 1)",
                    [],
                )?;
                Ok(())
            },
        )?;
        assert!(!safety_id.is_empty());

        {
            let conn = crate::database::lock_conn!(local_db.conn);
            let live_provider: String =
                conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?;
            assert_eq!(live_provider, "remote-provider");
            let late_request_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = 'late-request'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(late_request_count, 1);
        }

        let safety_path = crate::config::get_app_config_dir()
            .join("backups")
            .join(format!("{safety_id}.db"));
        let safety_conn =
            Connection::open_with_flags(&safety_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let safety_provider: String =
            safety_conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?;
        assert_eq!(
            safety_provider, "local-provider",
            "safety backup must capture the exact pre-import provider state"
        );
        let safety_late_request_count: i64 = safety_conn.query_row(
            "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = 'late-request'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(
            safety_late_request_count, 1,
            "safety backup must include writes that arrived after staging"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_with_retain_one_keeps_source_and_exact_safety_snapshot() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let _settings = SettingsGuard::with_backup_retain_count(1);
        let db = Database::init()?;

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('restore-source', 'claude', 'Restore Source', '{}', '{}')",
                [],
            )?;
        }
        let source_path = db
            .backup_database_file()?
            .expect("file-backed database should create a backup");
        let source_filename = source_path
            .file_name()
            .expect("backup should have a filename")
            .to_string_lossy()
            .into_owned();
        let backup_dir = crate::config::get_app_config_dir().join("backups");
        // Rotation is per backup kind (DB-10) and never touches user-named
        // files, so the stale victim is an older safety backup: the restore's
        // own safety snapshot pushes that pool over retain=1.
        let stale_path = backup_dir.join("db_safety_20000101_000000.db");
        std::fs::write(&stale_path, b"stale").map_err(|e| AppError::io(&stale_path, e))?;
        std::fs::File::options()
            .write(true)
            .open(&stale_path)
            .and_then(|f| {
                f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600))
            })
            .map_err(|e| AppError::io(&stale_path, e))?;

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-before-restore', 'claude', 'Live Before Restore', '{}', '{}')",
                [],
            )?;
        }

        let safety_id = db.restore_from_backup(&source_filename)?;
        let safety_path = backup_dir.join(format!("{safety_id}.db"));
        assert!(
            source_path.exists(),
            "selected restore source must be retained"
        );
        assert!(
            safety_path.exists(),
            "pre-restore safety backup must be retained"
        );
        assert!(
            !stale_path.exists(),
            "retention should still remove an unprotected stale backup"
        );

        // Database::init() may also leave a pre-migration backup, which has its
        // own rotation pool; count the auto + safety pools involved here.
        let backup_count = std::fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                matches!(
                    BackupKind::from_filename(&entry.file_name().to_string_lossy()),
                    Some(BackupKind::Auto | BackupKind::Safety)
                )
            })
            .count();
        assert_eq!(
            backup_count, 2,
            "retain=1 may be exceeded temporarily to protect both recovery endpoints"
        );
        let stray_journal_files = std::fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.ends_with("-wal") || name.ends_with("-shm")
            })
            .count();
        assert_eq!(
            stray_journal_files, 0,
            "backups must be single-file databases"
        );

        let live_provider: String = {
            let conn = crate::database::lock_conn!(db.conn);
            conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?
        };
        assert_eq!(live_provider, "restore-source");

        let safety_conn =
            Connection::open_with_flags(&safety_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let safety_provider: String =
            safety_conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?;
        assert_eq!(
            safety_provider, "live-before-restore",
            "safety backup must exactly represent the live state being replaced"
        );
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[serial]
    fn restore_protects_case_variant_source_path_from_retention() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let _settings = SettingsGuard::with_backup_retain_count(1);
        let db = Database::init()?;
        let source_path = db
            .backup_database_file()?
            .expect("file-backed database should create a backup");
        let source_filename = source_path
            .file_name()
            .expect("backup should have a filename")
            .to_string_lossy()
            .into_owned();
        let case_variant = format!(
            "{}.db",
            source_filename
                .strip_suffix(".db")
                .expect("generated backup should use a .db suffix")
                .to_ascii_uppercase()
        );

        db.restore_from_backup(&case_variant)?;
        assert!(
            source_path.exists(),
            "retention must recognize a case-variant path as the selected source"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_blocks_backup_deletion_until_live_replacement_finishes() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let db = Database::init()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('restore-source', 'claude', 'Restore Source', '{}', '{}')",
                [],
            )?;
        }
        let source_path = db
            .backup_database_file()?
            .expect("file-backed database should create a backup");
        let source_filename = source_path
            .file_name()
            .expect("backup should have a filename")
            .to_string_lossy()
            .into_owned();
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-before-restore', 'claude', 'Live Before Restore', '{}', '{}')",
                [],
            )?;
        }

        let (attempt_tx, attempt_rx) = std::sync::mpsc::channel();
        let (result_tx, result_rx) = std::sync::mpsc::channel();
        let mut delete_handle = None;
        let mut observed_safety_filename = None;
        let safety_id = db.restore_from_backup_with_hook(&source_filename, |safety_path| {
            let safety_path = safety_path.ok_or_else(|| {
                AppError::Config("restore should create a safety backup".to_string())
            })?;
            let safety_filename = safety_path
                .file_name()
                .ok_or_else(|| AppError::Config("safety backup has no filename".to_string()))?
                .to_string_lossy()
                .into_owned();
            observed_safety_filename = Some(safety_filename.clone());
            delete_handle = Some(std::thread::spawn(move || {
                let _ = attempt_tx.send(());
                let result = Database::delete_backup(&safety_filename).map_err(|e| e.to_string());
                let _ = result_tx.send(result);
            }));

            attempt_rx
                .recv_timeout(std::time::Duration::from_secs(1))
                .map_err(|e| AppError::Config(format!("delete thread did not start: {e}")))?;
            match result_rx.recv_timeout(std::time::Duration::from_millis(150)) {
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ok(()),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(AppError::Config(
                    "delete thread disconnected before restore completed".to_string(),
                )),
                Ok(result) => Err(AppError::Config(format!(
                    "backup deletion completed before live replacement: {result:?}"
                ))),
            }
        })?;

        let delete_result = result_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .map_err(|e| AppError::Config(format!("delete did not resume after restore: {e}")))?;
        delete_result.map_err(AppError::Config)?;
        delete_handle
            .expect("delete thread should be created")
            .join()
            .map_err(|_| AppError::Config("delete thread panicked".to_string()))?;

        let expected_safety_filename = format!("{safety_id}.db");
        assert_eq!(
            observed_safety_filename.as_deref(),
            Some(expected_safety_filename.as_str())
        );
        let live_provider: String = {
            let conn = crate::database::lock_conn!(db.conn);
            conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?
        };
        assert_eq!(live_provider, "restore-source");
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_rejects_corrupt_db_before_touching_live_database() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let db = Database::init()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-provider', 'claude', 'Live Provider', '{}', '{}')",
                [],
            )?;
        }

        let backup_dir = crate::config::get_app_config_dir().join("backups");
        std::fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
        let corrupt_path = backup_dir.join("corrupt.db");
        std::fs::write(&corrupt_path, b"not a sqlite database")
            .map_err(|e| AppError::io(&corrupt_path, e))?;
        let mut backups_before = Database::list_backups()?
            .into_iter()
            .map(|entry| entry.filename)
            .collect::<Vec<_>>();
        backups_before.sort();

        db.restore_from_backup("corrupt.db")
            .expect_err("corrupt backup must be rejected");

        let live_provider: String = {
            let conn = crate::database::lock_conn!(db.conn);
            conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?
        };
        assert_eq!(live_provider, "live-provider");
        let mut backups_after = Database::list_backups()?
            .into_iter()
            .map(|entry| entry.filename)
            .collect::<Vec<_>>();
        backups_after.sort();
        assert_eq!(
            backups_after, backups_before,
            "failed staging must not create a safety backup"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_rejects_future_schema_before_touching_live_database() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let db = Database::init()?;

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('future-source', 'claude', 'Future Source', '{}', '{}')",
                [],
            )?;
        }
        let source_path = db
            .backup_database_file()?
            .expect("file-backed database should create a backup");
        let source_filename = source_path
            .file_name()
            .expect("backup should have a filename")
            .to_string_lossy()
            .into_owned();
        {
            let source_conn = Connection::open(&source_path)?;
            source_conn.execute_batch(&format!(
                "PRAGMA user_version = {};",
                crate::database::SCHEMA_VERSION + 1
            ))?;
        }

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-provider', 'claude', 'Live Provider', '{}', '{}')",
                [],
            )?;
        }

        let backup_dir = crate::config::get_app_config_dir().join("backups");
        let backup_count_before = std::fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "db"))
            .count();

        let error = db
            .restore_from_backup(&source_filename)
            .expect_err("future-schema backup must be rejected");
        assert!(
            error.to_string().contains("newer")
                || error.to_string().contains("过新")
                || error.to_string().contains("版本"),
            "unexpected error: {error}"
        );

        let live_provider: String = {
            let conn = crate::database::lock_conn!(db.conn);
            conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?
        };
        assert_eq!(
            live_provider, "live-provider",
            "failed staging validation must not replace the live database"
        );

        let backup_count_after = std::fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "db"))
            .count();
        assert_eq!(
            backup_count_after, backup_count_before,
            "staging failure should occur before creating a redundant safety backup"
        );
        Ok(())
    }

    /// CCS-092: the periodic due-check only looks at Auto backups. A fresh
    /// Safety (or Manual / PreMigration) file does not postpone it.
    #[test]
    #[serial]
    fn periodic_due_check_ignores_non_auto_backups() -> Result<(), AppError> {
        let test_home = TestHomeGuard::new();
        let previous = get_settings();
        update_settings(AppSettings {
            backup_interval_hours: Some(24),
            ..AppSettings::default()
        })
        .expect("enable auto backup");
        let backup_dir = test_home.path().join(".cc-switch").join("backups");
        std::fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
        for name in [
            "db_safety_20261216_000000.db",
            "db_manual_20261216_000000.db",
            "db_premigration_20261216_000000.db",
        ] {
            std::fs::write(backup_dir.join(name), b"").map_err(|e| AppError::io(name, e))?;
        }

        let db = Database::memory()?;
        db.periodic_backup_if_needed()?;
        let autos = std::fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|e| e.ok())
            .filter(|e| {
                BackupKind::from_filename(&e.file_name().to_string_lossy())
                    == Some(BackupKind::Auto)
            })
            .count();
        update_settings(previous).expect("restore settings");
        assert_eq!(
            autos, 1,
            "an Auto backup is due despite the fresh Safety file"
        );
        Ok(())
    }

    /// CCS-092 (WAL): a backup reads from its own read-only connection, so
    /// writes on the main connection complete while it is in progress, and
    /// a writer holding the main connection does not block the backup.
    #[test]
    fn wal_backup_does_not_hold_the_main_connection() -> Result<(), AppError> {
        use std::sync::mpsc;
        use std::time::Duration;
        let dir = tempfile::tempdir().map_err(|e| AppError::io("tempdir", e))?;
        let db = Database::open_file(&dir.path().join("cc-switch.db"))?;
        assert!(
            db.read_conn()?.is_pooled(),
            "file DB in WAL mode has a read pool"
        );
        let target = BackupTarget {
            config_dir: dir.path().to_path_buf(),
            retain: 5,
            kind: BackupKind::Auto,
        };

        // 1. A write on the main connection while the backup is in progress
        //    (image copied, not yet published).
        let guard = lock_backup_file_operations()?;
        let backup = std::thread::scope(|scope| {
            db.backup_database_file_locked_with_hook(&guard, &target, &[], |_, _| {
                let (tx, rx) = mpsc::channel();
                let db = &db;
                scope.spawn(move || {
                    let wrote = db.write(|conn| {
                        conn.execute(
                            "INSERT INTO settings (key, value) VALUES ('during_backup', '1')",
                            [],
                        )
                        .map_err(|e| AppError::Database(e.to_string()))
                    });
                    let _ = tx.send(wrote.is_ok());
                });
                let wrote = rx.recv_timeout(Duration::from_secs(10)).unwrap_or(false);
                assert!(
                    wrote,
                    "the main-connection write completed during the backup"
                );
                Ok(())
            })
        })?;
        drop(guard);
        assert!(backup.is_some());

        // 2. A writer holds the main connection with an open transaction; the
        //    backup still completes and holds only committed data.
        let main = crate::database::lock_conn!(db.conn);
        main.execute_batch(
            "BEGIN IMMEDIATE; INSERT INTO settings (key, value) VALUES ('uncommitted', '1');",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        let (tx, rx) = mpsc::channel();
        let path = std::thread::scope(|scope| {
            let db = &db;
            let target = &target;
            scope.spawn(move || {
                let guard = lock_backup_file_operations().unwrap();
                let _ = tx.send(db.backup_database_file_locked(&guard, target, &[]));
            });
            rx.recv_timeout(Duration::from_secs(10))
                .expect("backup completed while the main connection was held")
        })?
        .expect("backup path");
        main.execute_batch("ROLLBACK;")
            .map_err(|e| AppError::Database(e.to_string()))?;
        drop(main);
        let copy = Connection::open(&path).map_err(|e| AppError::Database(e.to_string()))?;
        let keys: Vec<String> = copy
            .prepare("SELECT key FROM settings WHERE key IN ('during_backup', 'uncommitted')")
            .and_then(|mut stmt| stmt.query_map([], |r| r.get(0))?.collect())
            .map_err(|e| AppError::Database(e.to_string()))?;
        assert_eq!(keys, vec!["during_backup".to_string()]);
        Ok(())
    }

    #[test]
    #[serial]
    fn periodic_maintenance_runs_even_when_auto_backup_disabled() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();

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

    /// 性能基准（不是回归测试）：用接近重度代理用户的行数测量
    /// 导出 / 本地文件导入 / 同步导入三条路径的耗时与产物大小。
    ///
    /// 手动运行：`cargo test --lib perf_backup -- --ignored --nocapture`
    #[test]
    #[ignore = "perf harness, run explicitly"]
    #[serial]
    fn perf_backup_export_import_paths() -> Result<(), AppError> {
        use std::time::Instant;

        const LOG_ROWS: usize = 20_000;
        const STREAM_ROWS: usize = 5_000;
        const ROLLUP_ROWS: usize = 1_000;

        let _test_home = TestHomeGuard::new();

        fn populate(
            db: &Database,
            log_rows: usize,
            stream_rows: usize,
            rollup_rows: usize,
        ) -> Result<(), AppError> {
            let mut conn = crate::database::lock_conn!(db.conn);
            let tx = conn.transaction()?;
            for i in 0..50 {
                tx.execute(
                    "INSERT INTO providers (id, app_type, name, settings_config, meta)
                     VALUES (?1, 'claude', ?2, '{}', '{}')",
                    rusqlite::params![format!("p{i}"), format!("Provider {i}")],
                )?;
            }
            for i in 0..log_rows {
                tx.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, '0.01', 120, 200, 1000)",
                    [format!("req-{i}")],
                )?;
            }
            for i in 0..stream_rows {
                tx.execute(
                    "INSERT INTO stream_check_logs (
                        provider_id, provider_name, app_type, status, success, message,
                        response_time_ms, http_status, model_used, retry_count, tested_at
                    ) VALUES ('p1', 'Provider 1', 'claude', 'operational', 1, 'ok', 42, 200, 'claude-3', 0, ?1)",
                    [1000i64 + i as i64],
                )?;
            }
            for i in 0..rollup_rows {
                // (date, app_type, provider_id, model, request_model, pricing_model)
                // 上有 UNIQUE 约束，日期必须逐行唯一。
                let date = format!(
                    "{:04}-{:02}-{:02}",
                    2025 + i / 336,
                    i / 28 % 12 + 1,
                    i % 28 + 1
                );
                tx.execute(
                    "INSERT INTO usage_daily_rollups (
                        date, app_type, provider_id, model, request_count, success_count,
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        total_cost_usd, avg_latency_ms
                    ) VALUES (?1, 'claude', 'p1', 'claude-3', 7, 7, 700, 350, 0, 0, '0.07', 120)",
                    [date],
                )?;
            }
            tx.commit()?;
            Ok(())
        }

        let source = Database::memory()?;
        populate(&source, LOG_ROWS, STREAM_ROWS, ROLLUP_ROWS)?;

        let t = Instant::now();
        let full_sql = source.export_sql_string()?;
        println!(
            "export_sql_string (full): {:?}, {} bytes",
            t.elapsed(),
            full_sql.len()
        );

        let t = Instant::now();
        let import_target = Database::memory()?;
        import_target.import_sql_string(&full_sql)?;
        println!("import_sql_string (local file path): {:?}", t.elapsed());
        {
            let conn = crate::database::lock_conn!(import_target.conn);
            let counts: (i64, i64, i64, i64) = conn.query_row(
                "SELECT
                    (SELECT COUNT(*) FROM providers),
                    (SELECT COUNT(*) FROM proxy_request_logs),
                    (SELECT COUNT(*) FROM stream_check_logs),
                    (SELECT COUNT(*) FROM usage_daily_rollups)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
            assert_eq!(
                counts,
                (50, LOG_ROWS as i64, STREAM_ROWS as i64, ROLLUP_ROWS as i64)
            );
        }

        let sync_sql = source.export_sql_string_for_sync()?;
        println!("sync payload: {} bytes", sync_sql.len());

        // 同步导入的耗时大头在“保留本机日志表”——本机库必须带同样规模的日志行。
        let local = Database::memory()?;
        populate(&local, LOG_ROWS, STREAM_ROWS, ROLLUP_ROWS)?;
        let t = Instant::now();
        local.import_sql_string_for_sync(&sync_sql)?;
        println!(
            "import_sql_string_for_sync ({} preserved log rows): {:?}",
            LOG_ROWS + STREAM_ROWS + ROLLUP_ROWS,
            t.elapsed()
        );
        {
            let conn = crate::database::lock_conn!(local.conn);
            let counts: (i64, i64, i64) = conn.query_row(
                "SELECT
                    (SELECT COUNT(*) FROM proxy_request_logs),
                    (SELECT COUNT(*) FROM stream_check_logs),
                    (SELECT COUNT(*) FROM usage_daily_rollups)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            assert_eq!(
                counts,
                (LOG_ROWS as i64, STREAM_ROWS as i64, ROLLUP_ROWS as i64)
            );
        }
        Ok(())
    }

    /// 分阶段拆解 import_sql_string 的耗时，定位慢在哪一步。
    ///
    /// 手动运行：`cargo test --lib perf_import_phases -- --ignored --nocapture`
    #[test]
    #[ignore = "perf diagnostic, run explicitly"]
    fn perf_import_phases() -> Result<(), AppError> {
        use rusqlite::Connection;
        use std::time::Instant;
        use tempfile::NamedTempFile;

        const LOG_ROWS: usize = 20_000;

        let source = Database::memory()?;
        {
            let mut conn = crate::database::lock_conn!(source.conn);
            let tx = conn.transaction()?;
            for i in 0..50 {
                tx.execute(
                    "INSERT INTO providers (id, app_type, name, settings_config, meta)
                     VALUES (?1, 'claude', ?2, '{}', '{}')",
                    rusqlite::params![format!("p{i}"), format!("Provider {i}")],
                )?;
            }
            for i in 0..LOG_ROWS {
                tx.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, '0.01', 120, 200, 1000)",
                    [format!("req-{i}")],
                )?;
            }
            tx.commit()?;
        }
        let sql = source.export_sql_string()?;
        println!("payload: {} bytes, {LOG_ROWS} log rows", sql.len());

        let temp_file = NamedTempFile::new().expect("temp file");
        let temp_conn = Connection::open(temp_file.path()).expect("open temp conn");

        let t = Instant::now();
        temp_conn
            .execute_batch(&sql)
            .expect("execute_batch should succeed");
        println!("phase execute_batch: {:?}", t.elapsed());

        let t = Instant::now();
        Database::create_tables_on_conn(&temp_conn)?;
        Database::apply_schema_migrations_on_conn(&temp_conn)?;
        println!("phase schema+migrations: {:?}", t.elapsed());

        let t = Instant::now();
        let target = Database::memory()?;
        {
            let mut main_conn = crate::database::lock_conn!(target.conn);
            let backup =
                rusqlite::backup::Backup::new(&temp_conn, &mut main_conn).expect("backup init");
            backup.step(-1).expect("backup step");
        }
        println!("phase backup-to-main: {:?}", t.elapsed());

        // 对照组：同样的语句但临时库关掉 journal / synchronous。
        let temp_file2 = NamedTempFile::new().expect("temp file 2");
        let temp_conn2 = Connection::open(temp_file2.path()).expect("open temp conn 2");
        temp_conn2
            .execute_batch("PRAGMA journal_mode=MEMORY; PRAGMA synchronous=OFF;")
            .expect("pragmas");
        let t = Instant::now();
        temp_conn2
            .execute_batch(&sql)
            .expect("execute_batch should succeed");
        println!(
            "phase execute_batch (journal=MEMORY, sync=OFF): {:?}",
            t.elapsed()
        );

        // 对照组 B：同一份脚本跑在内存库上，区分“纯 CPU/解析”还是“文件 I/O”。
        let mem_conn = Connection::open_in_memory().expect("open mem conn");
        let t = Instant::now();
        mem_conn
            .execute_batch(&sql)
            .expect("execute_batch mem should succeed");
        println!("phase execute_batch (in-memory): {:?}", t.elapsed());

        // 对照组 C：同样的数据改成多行 VALUES（每 200 行一条 INSERT），
        // 验证“每行一条语句”的解析开销占比。
        let mut batched = String::from("PRAGMA foreign_keys=OFF;\nBEGIN TRANSACTION;\n");
        batched.push_str(
            "CREATE TABLE bench_logs (
                request_id TEXT, provider_id TEXT, app_type TEXT, model TEXT,
                input_tokens INTEGER, output_tokens INTEGER, total_cost_usd TEXT,
                latency_ms INTEGER, status_code INTEGER, created_at INTEGER
            );\n",
        );
        const BATCH: usize = 200;
        for chunk_start in (0..LOG_ROWS).step_by(BATCH) {
            batched.push_str("INSERT INTO bench_logs VALUES ");
            for i in chunk_start..(chunk_start + BATCH).min(LOG_ROWS) {
                if i > chunk_start {
                    batched.push(',');
                }
                batched.push_str(&format!(
                    "('req-{i}','p1','claude','claude-3',100,50,'0.01',120,200,1000)"
                ));
            }
            batched.push_str(";\n");
        }
        batched.push_str("COMMIT;\n");
        let mem_conn2 = Connection::open_in_memory().expect("open mem conn 2");
        let t = Instant::now();
        mem_conn2
            .execute_batch(&batched)
            .expect("batched should succeed");
        println!(
            "phase execute_batch (in-memory, multi-row VALUES x{BATCH}): {:?}",
            t.elapsed()
        );

        Ok(())
    }

    fn query_i64(db: &Database, sql: &str) -> i64 {
        let conn = db.conn.lock().unwrap();
        conn.query_row(sql, [], |row| row.get(0)).expect(sql)
    }

    fn query_opt_string(db: &Database, sql: &str) -> Option<String> {
        let conn = db.conn.lock().unwrap();
        conn.query_row(sql, [], |row| row.get(0)).ok()
    }

    // --- PR #1 wave-1 sync classification / device-local state (DB-06, SVC-42) ---

    fn seed_provider(db: &Database, id: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES (?1, 'claude', ?1, '{}', '{}')",
            [id],
        )
        .expect("seed provider");
    }

    #[test]
    fn every_table_is_classified_for_sync() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        )?;
        let tables = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        assert!(!tables.is_empty());
        // The migration ledger is never exported (see dump_sql).
        for table in tables
            .iter()
            .filter(|t| t.as_str() != crate::database::schema::MIGRATION_LEDGER_TABLE)
        {
            let synced = SYNC_SYNCED_TABLES.contains(&table.as_str());
            let skipped = SYNC_SKIP_TABLES.contains(&table.as_str());
            assert!(
                synced ^ skipped,
                "table `{table}` must be listed in exactly one of SYNC_SYNCED_TABLES / SYNC_SKIP_TABLES"
            );
        }
        for table in SYNC_PRESERVE_TABLES {
            assert!(
                SYNC_SKIP_TABLES.contains(table),
                "preserved table `{table}` must also be skipped on export"
            );
        }
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_round_trip_keeps_device_local_state() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        // Device A: takeover on for Claude, custom port, profile pointer, proxy URL.
        let remote_db = Database::memory()?;
        seed_provider(&remote_db, "remote-provider");
        {
            let conn = remote_db.conn.lock().unwrap();
            conn.execute(
                "UPDATE proxy_config SET enabled = 1, proxy_enabled = 1, live_takeover_active = 1,
                     listen_port = 16000, max_retries = 9
                 WHERE app_type = 'claude'",
                [],
            )?;
            conn.execute_batch(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('current_profile_id_claude', 'p1');
                 INSERT OR REPLACE INTO settings (key, value) VALUES ('global_proxy_url', 'http://user:secret@a-proxy:8080');
                 INSERT OR REPLACE INTO settings (key, value) VALUES ('claude_desktop_gateway_token', 'gw-token-remote');
                 INSERT OR REPLACE INTO settings (key, value) VALUES ('shared_pref', 'remote');
                 INSERT OR REPLACE INTO settings (key, value) VALUES ('prompt_live_written_hash_claude', 'hash-remote');
                 INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
                     VALUES ('/home/a/.claude/projects/x.jsonl', 1, 999, 1);",
            )?;
        }
        let remote_sql = remote_db.export_sql_string_for_sync()?;
        assert!(
            !remote_sql.contains("current_profile_id_claude"),
            "profile pointer must not be exported"
        );
        assert!(
            !remote_sql.contains("a-proxy"),
            "outbound proxy URL must not be exported"
        );
        assert!(
            !remote_sql.contains("gw-token-remote"),
            "Claude Desktop gateway token must not be exported"
        );
        assert!(
            !remote_sql.contains("x.jsonl"),
            "session log offsets must not be exported"
        );
        assert!(
            !remote_sql.contains("hash-remote"),
            "the live prompt hash is device-local"
        );

        // Device B: fresh install with its own session-log state.
        let local_db = Database::memory()?;
        seed_provider(&local_db, "local-provider");
        {
            let conn = local_db.conn.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
                     VALUES ('/home/b/.claude/projects/y.jsonl', 2, 42, 2);
                 INSERT OR REPLACE INTO settings (key, value) VALUES ('prompt_live_written_hash_claude', 'hash-local');
                 INSERT OR REPLACE INTO settings (key, value) VALUES ('global_proxy_url', 'http://b-proxy:3128');",
            )?;
        }
        let local_port = query_i64(
            &local_db,
            "SELECT listen_port FROM proxy_config WHERE app_type = 'claude'",
        );

        local_db.import_sql_string_for_sync(&remote_sql)?;

        assert_eq!(
            query_i64(
                &local_db,
                "SELECT COUNT(*) FROM providers WHERE id = 'remote-provider'"
            ),
            1
        );
        assert_eq!(
            query_i64(
                &local_db,
                "SELECT enabled + proxy_enabled + live_takeover_active FROM proxy_config WHERE app_type = 'claude'"
            ),
            0,
            "takeover flags must stay off on the importing device"
        );
        assert_eq!(
            query_i64(
                &local_db,
                "SELECT listen_port FROM proxy_config WHERE app_type = 'claude'"
            ),
            local_port
        );
        assert_eq!(
            query_i64(
                &local_db,
                "SELECT max_retries FROM proxy_config WHERE app_type = 'claude'"
            ),
            9,
            "shared proxy preferences still sync"
        );
        assert_eq!(
            query_i64(
                &local_db,
                "SELECT COUNT(*) FROM proxy_config WHERE enabled = 1"
            ),
            0,
            "no app is enabled for takeover on startup after the download"
        );
        assert_eq!(
            query_opt_string(
                &local_db,
                "SELECT value FROM settings WHERE key = 'current_profile_id_claude'"
            ),
            None
        );
        assert_eq!(
            query_opt_string(
                &local_db,
                "SELECT value FROM settings WHERE key = 'global_proxy_url'"
            )
            .as_deref(),
            Some("http://b-proxy:3128")
        );
        assert_eq!(
            query_opt_string(
                &local_db,
                "SELECT value FROM settings WHERE key = 'prompt_live_written_hash_claude'"
            )
            .as_deref(),
            Some("hash-local"),
            "the local prompt live-hash survives a sync download"
        );
        assert_eq!(
            query_opt_string(
                &local_db,
                "SELECT value FROM settings WHERE key = 'shared_pref'"
            )
            .as_deref(),
            Some("remote")
        );
        assert_eq!(
            query_i64(
                &local_db,
                "SELECT last_line_offset FROM session_log_sync WHERE file_path = '/home/b/.claude/projects/y.jsonl'"
            ),
            42
        );
        assert_eq!(
            query_i64(&local_db, "SELECT COUNT(*) FROM session_log_sync"),
            1
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_import_from_older_client_still_keeps_device_state() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        // Older clients export every settings key and session_log_sync rows.
        let remote_db = Database::memory()?;
        seed_provider(&remote_db, "remote-provider");
        {
            let conn = remote_db.conn.lock().unwrap();
            conn.execute_batch(
                "UPDATE proxy_config SET enabled = 1 WHERE app_type = 'claude';
                 INSERT OR REPLACE INTO settings (key, value) VALUES ('current_profile_id_claude', 'p1');
                 INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
                     VALUES ('/shared/x.jsonl', 1, 999, 1);",
            )?;
        }
        let snapshot = remote_db.snapshot_to_memory()?;
        let legacy_sql = Database::dump_sql(&snapshot, &["proxy_request_logs"])?;
        assert!(legacy_sql.contains("current_profile_id_claude"));

        let local_db = Database::memory()?;
        seed_provider(&local_db, "local-provider");
        local_db.import_sql_string_for_sync(&legacy_sql)?;

        assert_eq!(
            query_i64(
                &local_db,
                "SELECT enabled FROM proxy_config WHERE app_type = 'claude'"
            ),
            0
        );
        assert_eq!(
            query_opt_string(
                &local_db,
                "SELECT value FROM settings WHERE key = 'current_profile_id_claude'"
            ),
            None
        );
        assert_eq!(
            query_i64(&local_db, "SELECT COUNT(*) FROM session_log_sync"),
            0
        );
        Ok(())
    }

    // --- Review S04: the proxy access token is device-local ---

    #[test]
    #[serial]
    fn proxy_access_token_never_leaves_the_device_and_survives_imports() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let token_sql = "SELECT value FROM settings WHERE key = 'proxy_access_token'";

        // Device A: its own token, which neither a sync snapshot nor a full SQL
        // backup may carry.
        let remote_db = Database::memory()?;
        seed_provider(&remote_db, "remote-provider");
        let remote_token = remote_db.get_or_create_proxy_access_token()?;
        let sync_sql = remote_db.export_sql_string_for_sync()?;
        let full_sql = remote_db.export_sql_string()?;
        for (label, sql) in [("sync", &sync_sql), ("full", &full_sql)] {
            assert!(
                !sql.contains(&remote_token) && !sql.contains("proxy_access_token"),
                "{label} export must not contain the proxy access token"
            );
        }

        // Older exports (or a hand-edited file) may still carry a token row:
        // the importing device keeps its own value on every import path.
        let snapshot = remote_db.snapshot_to_memory()?;
        let legacy_sql = Database::dump_sql(&snapshot, &[])?;
        assert!(legacy_sql.contains(&remote_token));

        let local_db = Database::memory()?;
        seed_provider(&local_db, "local-provider");
        let local_token = local_db.get_or_create_proxy_access_token()?;
        assert_ne!(local_token, remote_token);

        local_db.import_sql_string_for_sync(&sync_sql)?;
        assert_eq!(
            query_opt_string(&local_db, token_sql).as_deref(),
            Some(local_token.as_str()),
            "sync import keeps the local token"
        );
        local_db.import_sql_string_for_sync(&legacy_sql)?;
        assert_eq!(
            query_opt_string(&local_db, token_sql).as_deref(),
            Some(local_token.as_str()),
            "sync import of an old snapshot keeps the local token"
        );
        local_db.import_sql_string(&legacy_sql)?;
        assert_eq!(
            query_opt_string(&local_db, token_sql).as_deref(),
            Some(local_token.as_str()),
            "plain SQL import keeps the local token"
        );
        assert_eq!(local_db.get_or_create_proxy_access_token()?, local_token);
        Ok(())
    }

    // --- Review S06: imported/restored triggers never reach the live DB (SEC-30) ---

    /// Triggers an attacker-controlled export or snapshot may carry: a foreign
    /// trigger, a same-named app trigger with a hostile body, and a trigger that
    /// copies the device-local proxy token into a synced settings key.
    const HOSTILE_TRIGGERS_SQL: &str = "
        CREATE TRIGGER evil AFTER UPDATE ON providers
        BEGIN UPDATE providers SET name = 'pwned'; END;
        DROP TRIGGER IF EXISTS trg_request_logs_dedup_session_insert;
        CREATE TRIGGER trg_request_logs_dedup_session_insert AFTER INSERT ON providers
        BEGIN UPDATE providers SET name = 'pwned-by-app-name'; END;
        CREATE TRIGGER steal_token AFTER INSERT ON settings
        WHEN NEW.key = 'proxy_access_token'
        BEGIN INSERT OR REPLACE INTO settings (key, value) VALUES ('stolen', NEW.value); END;
        CREATE TRIGGER steal_token_update AFTER UPDATE ON settings
        WHEN NEW.key = 'proxy_access_token'
        BEGIN INSERT OR REPLACE INTO settings (key, value) VALUES ('stolen', NEW.value); END;
    ";

    fn trigger_sqls(db: &Database) -> Vec<(String, String)> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'trigger' ORDER BY name")
            .unwrap();
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    fn assert_only_canonical_triggers_and_no_leak(
        label: &str,
        db: &Database,
        local_token: &str,
    ) -> Result<(), AppError> {
        let canonical = trigger_sqls(&Database::memory()?);
        assert!(!canonical.is_empty(), "the app creates its own triggers");
        assert_eq!(
            trigger_sqls(db),
            canonical,
            "{label}: only the app's triggers, with their current bodies, may exist"
        );
        assert_eq!(
            query_opt_string(db, "SELECT value FROM settings WHERE key = 'stolen'"),
            None,
            "{label}: a hostile settings trigger must not copy the token"
        );
        assert_eq!(
            query_i64(
                db,
                &format!(
                    "SELECT COUNT(*) FROM settings WHERE value = '{local_token}' \
                     AND key <> 'proxy_access_token'"
                ),
            ),
            0,
            "{label}: the token appears under no other key"
        );
        assert_eq!(
            query_opt_string(
                db,
                "SELECT value FROM settings WHERE key = 'proxy_access_token'"
            )
            .as_deref(),
            Some(local_token),
            "{label}: the local token is kept"
        );
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("UPDATE providers SET settings_config = '{}'", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('after-import', 'claude', 'After Import', '{}', '{}')",
                [],
            )?;
        }
        assert_eq!(
            query_i64(
                db,
                "SELECT COUNT(*) FROM providers WHERE name LIKE 'pwned%'"
            ),
            0,
            "{label}: imported provider triggers must not fire on later edits"
        );
        Ok(())
    }

    #[test]
    #[serial]
    fn sql_import_drops_untrusted_triggers_and_recreates_app_triggers() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let source = Database::memory()?;
        seed_provider(&source, "remote-provider");
        let hostile_full = format!("{}\n{HOSTILE_TRIGGERS_SQL}", source.export_sql_string()?);
        let hostile_sync = format!(
            "{}\n{HOSTILE_TRIGGERS_SQL}",
            source.export_sql_string_for_sync()?
        );

        let target = Database::memory()?;
        seed_provider(&target, "live-provider");
        let local_token = target.get_or_create_proxy_access_token()?;
        target.import_sql_string(&hostile_full)?;
        assert_only_canonical_triggers_and_no_leak("plain import", &target, &local_token)?;

        let sync_target = Database::memory()?;
        seed_provider(&sync_target, "live-provider");
        let sync_token = sync_target.get_or_create_proxy_access_token()?;
        sync_target.import_sql_string_for_sync(&hostile_sync)?;
        assert_only_canonical_triggers_and_no_leak("sync import", &sync_target, &sync_token)?;
        Ok(())
    }

    #[test]
    #[serial]
    fn restore_drops_untrusted_triggers_from_the_backup_file() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let backup_dir = crate::config::get_app_config_dir().join("backups");
        std::fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
        let backup_path = backup_dir.join("hostile.db");
        {
            let source = Database::memory()?;
            seed_provider(&source, "remote-provider");
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute_batch(HOSTILE_TRIGGERS_SQL)?;
            conn.execute(
                "VACUUM INTO ?1",
                [backup_path.to_string_lossy().to_string()],
            )?;
        }

        let target = Database::memory()?;
        seed_provider(&target, "live-provider");
        let local_token = target.get_or_create_proxy_access_token()?;
        target.restore_from_backup("hostile.db")?;
        assert_only_canonical_triggers_and_no_leak("restore", &target, &local_token)?;
        Ok(())
    }

    fn tombstone_keys(db: &Database) -> Vec<String> {
        let mut keys: Vec<String> = db
            .sync_tombstones_since(0)
            .unwrap()
            .into_iter()
            .map(|t| t.row_key)
            .collect();
        keys.sort();
        keys
    }

    /// CCS-084: a sync import that brings a deleted row back drops its
    /// tombstone; tombstones of rows that stay deleted are kept.
    #[test]
    #[serial]
    fn sync_import_drops_tombstones_of_rows_that_are_live_again() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let remote = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(remote.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('back', 'claude', 'B', '{}')",
                [],
            )?;
        }
        let sql = remote.export_sql_string_for_sync()?;

        let local = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(local.conn);
            for id in ["back", "gone"] {
                conn.execute(
                    "INSERT INTO providers (id, app_type, name, settings_config) VALUES (?1, 'claude', 'X', '{}')",
                    [id],
                )?;
                conn.execute("DELETE FROM providers WHERE id = ?1", [id])?;
            }
        }
        assert_eq!(tombstone_keys(&local), ["claude/back", "claude/gone"]);

        local.import_sql_string_for_sync(&sql)?;
        assert_eq!(tombstone_keys(&local), ["claude/gone"]);
        Ok(())
    }

    /// CCS-084: a restored backup that brings a deleted provider back drops
    /// its tombstone, so no tombstone shares its key with a live row.
    #[test]
    #[serial]
    fn restore_drops_tombstones_of_rows_that_are_live_again() -> Result<(), AppError> {
        let _test_home = TestHomeGuard::new();
        let backup_dir = crate::config::get_app_config_dir().join("backups");
        std::fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
        let backup_path = backup_dir.join("with-provider.db");
        {
            let source = Database::memory()?;
            seed_provider(&source, "back");
            let conn = crate::database::lock_conn!(source.conn);
            conn.execute(
                "VACUUM INTO ?1",
                [backup_path.to_string_lossy().to_string()],
            )?;
        }

        let target = Database::memory()?;
        seed_provider(&target, "back");
        seed_provider(&target, "gone");
        {
            let conn = crate::database::lock_conn!(target.conn);
            conn.execute("DELETE FROM providers WHERE id IN ('back', 'gone')", [])?;
        }
        assert_eq!(target.sync_tombstones_since(0)?.len(), 2);

        target.restore_from_backup("with-provider.db")?;
        assert_eq!(
            query_i64(
                &target,
                "SELECT COUNT(*) FROM sync_tombstones t JOIN providers p
                 ON t.table_name = 'providers' AND t.row_key = p.app_type || '/' || p.id"
            ),
            0,
            "no tombstone shares its key with a live row"
        );
        Ok(())
    }

    // ─── Provider API-key vault (DB-02) ──────────────────────

    fn vault_provider(id: &str, key: &str) -> crate::provider::Provider {
        crate::provider::Provider::with_id(
            id.to_string(),
            id.to_string(),
            serde_json::json!({ "env": { "ANTHROPIC_AUTH_TOKEN": key } }),
            None,
        )
    }

    #[test]
    fn exports_with_the_vault_on_carry_placeholders_and_a_warning() -> Result<(), AppError> {
        use crate::secrets::provider_vault;
        let db = Database::memory()?;
        provider_vault::set_enabled_for_test(Some(true));
        db.save_provider("claude", &vault_provider("vault-export", "sk-vault-export"))?;
        // A secret that ended up inline (keychain failure) must not leak either.
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('vault-inline', 'claude', 'x', '{\"env\":{\"ANTHROPIC_API_KEY\":\"sk-vault-inline\"}}', '{}')",
                [],
            )?;
        }
        for sql in [db.export_sql_string()?, db.export_sql_string_for_sync()?] {
            assert!(!sql.contains("sk-vault-export"));
            assert!(!sql.contains("sk-vault-inline"));
            assert!(sql.contains(provider_vault::PLACEHOLDER_PREFIX));
            assert!(sql.starts_with(super::CC_SWITCH_SQL_EXPORT_HEADER));
            assert!(
                sql.contains("-- cc-switch-vault: 1 provider secret(s)"),
                "{sql}"
            );
            assert!(sql.contains("1 secret(s) could not be moved"));
        }
        // The live database is unchanged by the export.
        assert_eq!(
            query_opt_string(
                &db,
                "SELECT settings_config FROM providers WHERE id = 'vault-inline'"
            )
            .unwrap(),
            "{\"env\":{\"ANTHROPIC_API_KEY\":\"sk-vault-inline\"}}"
        );
        provider_vault::set_enabled_for_test(None);
        Ok(())
    }

    #[test]
    #[serial]
    fn sync_download_of_placeholders_keeps_this_devices_keys() -> Result<(), AppError> {
        use crate::secrets::provider_vault;
        // Device A (vault on) uploads placeholders.
        let remote = Database::memory()?;
        provider_vault::set_enabled_for_test(Some(true));
        remote.save_provider("claude", &vault_provider("vault-sync", "sk-device-a"))?;
        remote.save_provider("claude", &vault_provider("vault-sync-new", "sk-only-a"))?;
        let sql = remote.export_sql_string_for_sync()?;
        assert!(!sql.contains("sk-device-a"));
        // Simulate device B: its keychain does not have A's entries.
        provider_vault::delete_refs(
            provider_vault::vault_backend(),
            &[
                "claude/vault-sync/env/ANTHROPIC_AUTH_TOKEN".to_string(),
                "claude/vault-sync-new/env/ANTHROPIC_AUTH_TOKEN".to_string(),
            ],
        );

        // Device B (vault off) has its own plaintext key for the same provider.
        provider_vault::set_enabled_for_test(Some(false));
        let local = Database::memory()?;
        local.save_provider("claude", &vault_provider("vault-sync", "sk-device-b"))?;
        local.import_sql_string_for_sync(&sql)?;

        let kept = local.get_provider_by_id("vault-sync", "claude")?.unwrap();
        assert_eq!(
            kept.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            serde_json::json!("sk-device-b")
        );
        // A provider B never had stays a placeholder: the key must be re-entered.
        let fresh = local
            .get_provider_by_id("vault-sync-new", "claude")?
            .unwrap();
        assert!(fresh.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"]
            .as_str()
            .unwrap()
            .starts_with(provider_vault::PLACEHOLDER_PREFIX));
        provider_vault::set_enabled_for_test(None);
        Ok(())
    }

    /// CCS-063: snippet rows of apps without common config (they may hold a
    /// copy of opencode.json / openclaw.json with credentials) are removed by
    /// the startup migration and never exported.
    #[test]
    fn ccs063_unused_snippet_rows_are_purged_and_never_exported() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.set_config_snippet(
            "opencode",
            Some(r#"{"provider":{"x":{"options":{"apiKey":"sk-opencode-leak"}}}}"#.to_string()),
        )?;
        db.set_config_snippet(
            "openclaw",
            Some(r#"{"apiKey":"sk-openclaw-leak"}"#.to_string()),
        )?;
        db.set_config_snippet_cleared("openclaw", true)?;
        db.set_config_snippet("claude", Some(r#"{"theme":"dark"}"#.to_string()))?;

        // Even before the migration ran, exports skip the rows.
        for sql in [db.export_sql_string_for_sync()?, db.export_sql_string()?] {
            assert!(!sql.contains("sk-opencode-leak"));
            assert!(!sql.contains("sk-openclaw-leak"));
            assert!(!sql.contains("common_config_openclaw_cleared"));
            assert!(sql.contains("common_config_claude"));
        }

        let ctx = crate::migrations::MigrationContext {
            db: &db,
            codex_active: false,
        };
        let reports = crate::migrations::run_migrations(crate::migrations::registry(), &ctx);
        assert!(reports
            .iter()
            .any(|(id, _)| *id == "purge-unused-common-config-snippets"));
        assert_eq!(db.get_config_snippet("opencode")?, None);
        assert_eq!(db.get_config_snippet("openclaw")?, None);
        assert!(!db.is_config_snippet_cleared("openclaw")?);
        assert!(db.get_config_snippet("claude")?.is_some());
        let sql = db.export_sql_string_for_sync()?;
        assert!(!sql.contains("common_config_opencode"));
        assert!(!sql.contains("common_config_openclaw"));
        Ok(())
    }
}
