//! Moving API keys and tokens between SQLite and the OS keychain (FEAT-12).
//!
//! Four kinds of rows hold secrets ([`SecretKind`]): provider settings, MCP
//! server configs, the universal providers settings row and the live-config
//! backups kept while proxy takeover is active. Every DAO read of those
//! columns resolves `secret://` references through [`Database::secrets`]; every
//! write goes through [`Database::encode_secret_json`], which externalises
//! secrets while the device-local `secrets_in_keychain` flag is on and falls
//! back to plaintext in the DB when the keychain fails, so a key is never
//! dropped. Rewriting or deleting a row deletes the keychain entries it no
//! longer references ([`Database::forget_dropped_secrets`]).

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::secret_store::{
    count_secrets, dropped_references, provider_ref_base, ref_base, KIND_LIVE_BACKUP, KIND_MCP,
    KIND_SKILL_AUTH, KIND_UNIVERSAL, REF_PREFIX, SECRETS_IN_KEYCHAIN_KEY,
};
use rusqlite::{params_from_iter, Connection};
use serde_json::Value;

/// Current keychain state for the settings page.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretStorageStatus {
    /// New and edited keys go to the keychain.
    pub enabled: bool,
    /// Secrets (providers, MCP servers, universal providers, live backups)
    /// stored as keychain references.
    pub keychain_secrets: usize,
    /// Secrets still stored in plaintext in the database.
    pub database_secrets: usize,
    /// Where new secrets go: the OS keychain, or the encrypted file when no
    /// keychain is usable. `null` while keychain storage is off and nothing
    /// has used the store yet.
    pub backend: Option<crate::services::secret_backends::SecretBackend>,
    /// Values held by the encrypted file (all of them when it is the
    /// backend; otherwise values over 1 KiB and any not yet moved back).
    pub file_secrets: usize,
    /// The encrypted file, when it is used or exists.
    pub file_path: Option<String>,
    /// Why the encrypted file cannot be read (corrupted, key missing).
    pub file_error: Option<String>,
}

/// Which kind of row a secret belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SecretKind {
    /// `providers.settings_config`
    Provider,
    /// `mcp_servers.server_config` (env values, headers)
    McpServer,
    /// The `universal_providers` row of `settings`
    UniversalProviders,
    /// `proxy_live_backup.original_config` (original live config during takeover)
    LiveBackup,
    /// The `skill_github_auth` row of `settings` (GitHub token, SKILL-F2)
    SkillAuth,
}

/// Where one kind of row lives.
pub(super) struct KindTable {
    pub(super) table: &'static str,
    key_cols: &'static [&'static str],
    /// SQL expression for the display name.
    name_expr: &'static str,
    pub(super) json_col: &'static str,
    pub(super) filter: &'static str,
}

impl SecretKind {
    pub(super) const ALL: [SecretKind; 5] = [
        SecretKind::Provider,
        SecretKind::McpServer,
        SecretKind::UniversalProviders,
        SecretKind::LiveBackup,
        SecretKind::SkillAuth,
    ];

    pub(super) fn table(self) -> KindTable {
        match self {
            SecretKind::Provider => KindTable {
                table: "providers",
                key_cols: &["id", "app_type"],
                name_expr: "name",
                json_col: "settings_config",
                filter: "1",
            },
            SecretKind::McpServer => KindTable {
                table: "mcp_servers",
                key_cols: &["id"],
                name_expr: "name",
                json_col: "server_config",
                filter: "1",
            },
            SecretKind::UniversalProviders => KindTable {
                table: "settings",
                key_cols: &["key"],
                name_expr: "'Universal providers'",
                json_col: "value",
                filter: "key = 'universal_providers'",
            },
            SecretKind::LiveBackup => KindTable {
                table: "proxy_live_backup",
                key_cols: &["app_type"],
                name_expr: "app_type || ' live config backup'",
                json_col: "original_config",
                filter: "1",
            },
            SecretKind::SkillAuth => KindTable {
                table: "settings",
                key_cols: &["key"],
                name_expr: "'Skill repository token'",
                json_col: "value",
                filter: "key = 'skill_github_auth'",
            },
        }
    }
}

/// One row that may hold secrets.
#[derive(Debug, Clone)]
pub(super) struct SecretRow {
    pub(super) kind: SecretKind,
    /// Values of the kind's key columns, in order.
    pub(super) keys: Vec<String>,
    name: String,
    pub(super) raw: String,
}

impl SecretRow {
    /// Prefix of the references this row owns.
    pub(super) fn base(&self) -> String {
        match self.kind {
            SecretKind::Provider => provider_ref_base(&self.keys[1], &self.keys[0]),
            SecretKind::McpServer => ref_base(KIND_MCP, &[&self.keys[0]]),
            SecretKind::UniversalProviders => ref_base(KIND_UNIVERSAL, &[]),
            SecretKind::LiveBackup => ref_base(KIND_LIVE_BACKUP, &[&self.keys[0]]),
            SecretKind::SkillAuth => ref_base(KIND_SKILL_AUTH, &[]),
        }
    }

    fn failure(&self, error: String) -> SecretMigrationFailure {
        let (app_type, id) = match self.kind {
            SecretKind::Provider => (self.keys[1].clone(), self.keys[0].clone()),
            SecretKind::LiveBackup => (self.keys[0].clone(), String::new()),
            SecretKind::McpServer | SecretKind::UniversalProviders | SecretKind::SkillAuth => {
                (String::new(), self.keys[0].clone())
            }
        };
        SecretMigrationFailure {
            kind: self.kind,
            app_type,
            provider_id: id,
            provider_name: self.name.clone(),
            error,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretMigrationFailure {
    pub kind: SecretKind,
    /// App of a provider or live backup; empty otherwise.
    pub app_type: String,
    /// Provider / MCP server id (`universal_providers` for that row).
    pub provider_id: String,
    /// Display name of the row.
    pub provider_name: String,
    pub error: String,
}

/// Outcome of moving keys into or out of the keychain.
#[derive(Debug, Clone, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretMigrationReport {
    /// Providers whose row was rewritten.
    pub providers: usize,
    /// MCP servers whose row was rewritten.
    pub mcp_servers: usize,
    /// 1 when the universal providers row was rewritten.
    pub universal_providers: usize,
    /// Live-config backups (proxy takeover) that were rewritten.
    pub live_backups: usize,
    /// 1 when the skill repository token row was rewritten.
    #[serde(default)]
    pub skill_auth: usize,
    /// Secret fields moved, across all kinds.
    pub secrets: usize,
    /// Rows left untouched because of an error.
    pub failures: Vec<SecretMigrationFailure>,
}

impl SecretMigrationReport {
    fn count(&mut self, kind: SecretKind, secrets: usize) {
        self.secrets += secrets;
        match kind {
            SecretKind::Provider => self.providers += 1,
            SecretKind::McpServer => self.mcp_servers += 1,
            SecretKind::UniversalProviders => self.universal_providers += 1,
            SecretKind::LiveBackup => self.live_backups += 1,
            SecretKind::SkillAuth => self.skill_auth += 1,
        }
    }

    fn rows(&self) -> usize {
        self.providers
            + self.mcp_servers
            + self.universal_providers
            + self.live_backups
            + self.skill_auth
    }
}

pub(super) fn kind_rows(
    conn: &Connection,
    kind: SecretKind,
    only_refs: bool,
) -> rusqlite::Result<Vec<SecretRow>> {
    let t = kind.table();
    let json = t.json_col;
    let refs = if only_refs {
        format!(" AND instr({json}, '{REF_PREFIX}') > 0")
    } else {
        String::new()
    };
    let sql = format!(
        "SELECT {}, {}, {json} FROM {} WHERE {json} IS NOT NULL AND {}{refs}",
        t.key_cols.join(", "),
        t.name_expr,
        t.table,
        t.filter,
    );
    let n = t.key_cols.len();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], |r| {
            let mut keys = Vec::with_capacity(n);
            for i in 0..n {
                keys.push(r.get::<_, String>(i)?);
            }
            Ok(SecretRow {
                kind,
                keys,
                name: r.get::<_, Option<String>>(n)?.unwrap_or_default(),
                raw: r.get(n + 1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn all_rows(conn: &Connection, only_refs: bool) -> Result<Vec<SecretRow>, AppError> {
    let mut out = Vec::new();
    for kind in SecretKind::ALL {
        out.extend(
            kind_rows(conn, kind, only_refs).map_err(|e| AppError::Database(e.to_string()))?,
        );
    }
    Ok(out)
}

/// `UPDATE <table> SET <json> = ?1 WHERE <keys> [AND <json> = <old>]`
pub(super) fn update_sql(kind: SecretKind, compare: bool) -> String {
    let t = kind.table();
    let mut conds: Vec<String> = t
        .key_cols
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{c} = ?{}", i + 2))
        .collect();
    if compare {
        conds.push(format!("{} = ?{}", t.json_col, t.key_cols.len() + 2));
    }
    format!(
        "UPDATE {} SET {} = ?1 WHERE {}",
        t.table,
        t.json_col,
        conds.join(" AND ")
    )
}

impl Database {
    /// Whether secrets go to the OS keychain on this device.
    pub(crate) fn secrets_in_keychain_enabled(&self) -> bool {
        self.get_bool_flag(SECRETS_IN_KEYCHAIN_KEY).unwrap_or(false)
    }

    fn set_secrets_in_keychain(&self, on: bool) -> Result<(), AppError> {
        self.set_setting(SECRETS_IN_KEYCHAIN_KEY, if on { "true" } else { "false" })
    }

    /// Serialise a JSON value for storage, moving its secrets to the keychain
    /// under `base` ([`ref_base`]) when enabled. A keychain error keeps the
    /// plaintext value (DB fallback).
    pub(crate) fn encode_secret_json(&self, base: &str, value: &Value) -> Result<String, AppError> {
        let to_string = |v: &Value| {
            serde_json::to_string(v)
                .map_err(|e| AppError::Database(format!("Failed to serialize JSON: {e}")))
        };
        if !self.secrets_in_keychain_enabled() {
            return to_string(value);
        }
        match self.secrets.externalize(base, value) {
            Ok(Some((stored, _))) => to_string(&stored),
            Ok(None) => to_string(value),
            Err(e) => {
                log::warn!("写入系统钥匙串失败，{base} 的密钥暂存数据库: {e}");
                to_string(value)
            }
        }
    }

    /// [`Self::encode_secret_json`] for a provider's `settings_config`.
    pub(crate) fn encode_settings_config(
        &self,
        app_type: &str,
        provider_id: &str,
        settings_config: &Value,
    ) -> Result<String, AppError> {
        self.encode_secret_json(&provider_ref_base(app_type, provider_id), settings_config)
    }

    /// Resolve references in stored JSON text. Text without references (or that
    /// is not JSON) is returned unchanged, byte for byte.
    pub(crate) fn resolve_secret_json(&self, raw: String) -> String {
        if !raw.contains(REF_PREFIX) {
            return raw;
        }
        let Ok(mut value) = serde_json::from_str::<Value>(&raw) else {
            return raw;
        };
        self.secrets.resolve_value(&mut value);
        serde_json::to_string(&value).unwrap_or(raw)
    }

    /// After a row owned by `base` was rewritten (`new = Some`) or deleted
    /// (`None`): delete the keychain entries `old` referenced and `new` does
    /// not. Only references under `base` that no other row still contains
    /// (e.g. a copy made while the keychain was locked) are touched; best effort.
    pub(crate) fn forget_dropped_secrets(&self, base: &str, old: Option<&str>, new: Option<&str>) {
        let Some(old) = old else {
            return;
        };
        if !old.contains(REF_PREFIX) {
            return;
        }
        let prefix = format!("{base}/");
        let refs: Vec<String> = dropped_references(old, new)
            .into_iter()
            .filter(|r| r.starts_with(&prefix) && !self.secret_still_referenced(r))
            .collect();
        self.forget_unless_archived(&refs);
    }

    /// Delete keychain entries, except those an old backup or
    /// `config.json.migrated` still references (restoring it must keep working).
    pub(crate) fn forget_unless_archived(&self, refs: &[String]) {
        if refs.is_empty() {
            return;
        }
        let held = self.refs_held_by_archives(refs);
        let refs: Vec<String> = refs
            .iter()
            .filter(|r| !held.contains(*r))
            .cloned()
            .collect();
        if !refs.is_empty() {
            self.secrets.forget(&refs);
        }
    }

    /// Whether any row still contains `reference` (errors count as "yes").
    fn secret_still_referenced(&self, reference: &str) -> bool {
        let Ok(conn) = self.conn.lock() else {
            return true;
        };
        SecretKind::ALL.iter().any(|kind| {
            let t = kind.table();
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM {} WHERE {} AND instr({}, ?1) > 0)",
                t.table, t.filter, t.json_col
            );
            conn.query_row(&sql, [reference], |r| r.get::<_, bool>(0))
                .unwrap_or(true)
        })
    }

    pub fn secret_storage_status(&self) -> Result<SecretStorageStatus, AppError> {
        let rows = {
            let conn = lock_conn!(self.conn);
            all_rows(&conn, false)?
        };
        let (mut keychain_secrets, mut database_secrets) = (0, 0);
        for row in rows {
            if let Ok(v) = serde_json::from_str::<Value>(&row.raw) {
                let (r, p) = count_secrets(&v);
                keychain_secrets += r;
                database_secrets += p;
            }
        }
        let enabled = self.secrets_in_keychain_enabled();
        // Only touch the OS keychain to pick a backend when the mode is on.
        let info = self.secrets.backend_info(enabled);
        let file_used = info.active
            == Some(crate::services::secret_backends::SecretBackend::EncryptedFile)
            || info.file_entries > 0
            || info.file_error.is_some();
        Ok(SecretStorageStatus {
            enabled,
            keychain_secrets,
            database_secrets,
            backend: info.active,
            file_secrets: info.file_entries,
            file_path: info
                .file_path
                .filter(|_| file_used)
                .map(|p| p.display().to_string()),
            file_error: info.file_error,
        })
    }

    /// Compare-and-swap one row, scrubbing the replaced bytes from the
    /// database file (`secure_delete`). Returns whether the row was updated.
    fn swap_secret_row(&self, row: &SecretRow, new: &str) -> Result<bool, AppError> {
        let sql = update_sql(row.kind, true);
        let mut values: Vec<&str> = vec![new];
        values.extend(row.keys.iter().map(String::as_str));
        values.push(&row.raw);
        let result = {
            let conn = lock_conn!(self.conn);
            let prev: i64 = conn
                .query_row("PRAGMA secure_delete", [], |r| r.get(0))
                .unwrap_or(0);
            let _ = conn.pragma_update(None, "secure_delete", 1);
            let result = conn.execute(&sql, params_from_iter(values));
            let _ = conn.pragma_update(None, "secure_delete", prev);
            result
        };
        if matches!(
            row.kind,
            SecretKind::UniversalProviders | SecretKind::SkillAuth
        ) {
            self.invalidate_settings_cache();
        }
        Ok(result.map_err(|e| AppError::Database(e.to_string()))? == 1)
    }

    /// Move the WAL into the main file and truncate it, so replaced plaintext
    /// frames do not linger in `-wal` (no-op for in-memory databases).
    fn checkpoint_after_secret_move(&self) {
        if let Ok(conn) = self.conn.lock() {
            if let Err(e) = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())) {
                log::warn!("迁移密钥后 WAL checkpoint 失败: {e}");
            }
        }
    }

    /// Externalise every row's plaintext secrets (flag must already be on).
    fn externalize_all_secrets(&self) -> Result<SecretMigrationReport, AppError> {
        let rows = {
            let conn = lock_conn!(self.conn);
            all_rows(&conn, false)?
        };
        let mut report = SecretMigrationReport::default();
        for row in rows {
            let Ok(value) = serde_json::from_str::<Value>(&row.raw) else {
                continue;
            };
            match self.secrets.externalize(&row.base(), &value) {
                Ok(None) => {}
                Ok(Some((stored, n))) => {
                    let new = serde_json::to_string(&stored)
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    if self.swap_secret_row(&row, &new)? {
                        report.count(row.kind, n);
                    } else {
                        report.failures.push(
                            row.failure("row changed during migration; try again".to_string()),
                        );
                    }
                }
                Err(e) => report.failures.push(row.failure(e)),
            }
        }
        if report.rows() > 0 {
            self.checkpoint_after_secret_move();
        }
        Ok(report)
    }

    /// Opt in: move every API key and token into the OS keychain.
    ///
    /// Refuses (changing nothing) when the keychain is unavailable. Per row:
    /// write each secret, verify it reads back, and only then replace the row
    /// with references. Rows that fail keep their plaintext and are listed in
    /// the report; the flag is still turned on so new keys go to the keychain.
    pub fn migrate_secrets_to_keychain(&self) -> Result<SecretMigrationReport, AppError> {
        self.secrets.probe().map_err(|e| {
            AppError::localized(
                "secrets.keychain_unavailable",
                format!("系统钥匙串与加密文件后备都不可用，密钥仍保存在本地数据库：{e}"),
                format!("Neither the OS keychain nor the encrypted-file fallback is usable; keys stay in the local database: {e}"),
            )
        })?;
        self.set_secrets_in_keychain(true)?;
        let report = self.externalize_all_secrets()?;
        log::info!(
            "密钥已迁移到系统钥匙串：供应商 {} / MCP {} / 统一供应商 {} / Live 备份 {}，共 {} 个字段，失败 {}",
            report.providers,
            report.mcp_servers,
            report.universal_providers,
            report.live_backups,
            report.secrets,
            report.failures.len()
        );
        Ok(report)
    }

    /// Opt out: move every keychain-held key back into the database.
    ///
    /// The flag is turned off first. Per row: resolve every reference, and only
    /// when all resolve write the plaintext row, then delete the keychain
    /// entries. Rows whose references cannot be read keep them.
    pub fn restore_secrets_from_keychain(&self) -> Result<SecretMigrationReport, AppError> {
        self.set_secrets_in_keychain(false)?;
        // The next enable scrubs old backups again.
        self.clear_backup_scrub_marker();
        let rows = {
            let conn = lock_conn!(self.conn);
            all_rows(&conn, true)?
        };
        let mut report = SecretMigrationReport::default();
        for row in rows {
            let Ok(value) = serde_json::from_str::<Value>(&row.raw) else {
                continue;
            };
            match self.secrets.internalize(&value) {
                Ok(None) => {}
                Ok(Some((plain, refs))) => {
                    let new = serde_json::to_string(&plain)
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    if self.swap_secret_row(&row, &new)? {
                        report.count(row.kind, refs.len());
                        self.forget_unless_archived(&refs);
                    } else {
                        report
                            .failures
                            .push(row.failure("row changed during restore; try again".to_string()));
                    }
                }
                Err(e) => report.failures.push(row.failure(e)),
            }
        }
        log::info!(
            "密钥已移回数据库：供应商 {} / MCP {} / 统一供应商 {} / Live 备份 {}，共 {} 个字段，失败 {}",
            report.providers,
            report.mcp_servers,
            report.universal_providers,
            report.live_backups,
            report.secrets,
            report.failures.len()
        );
        Ok(report)
    }

    /// Replace references with real values in a throwaway copy of the database
    /// (encrypted sync export: other devices cannot read this keychain).
    /// Unresolvable references are kept and counted.
    pub(crate) fn resolve_secrets_on_conn(&self, conn: &Connection) -> Result<usize, AppError> {
        let rows = all_rows(conn, true)?;
        let mut unresolved = 0;
        for row in rows {
            let Ok(mut value) = serde_json::from_str::<Value>(&row.raw) else {
                continue;
            };
            unresolved += self.secrets.resolve_value(&mut value);
            let text = value.to_string();
            let mut values: Vec<&str> = vec![&text];
            values.extend(row.keys.iter().map(String::as_str));
            conn.execute(&update_sql(row.kind, false), params_from_iter(values))
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        Ok(unresolved)
    }

    /// Whether any row holds a keychain reference.
    pub(crate) fn has_secret_refs(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        for kind in SecretKind::ALL {
            let t = kind.table();
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM {} WHERE {} AND instr({}, '{REF_PREFIX}') > 0)",
                t.table, t.filter, t.json_col
            );
            let found: bool = conn
                .query_row(&sql, [], |r| r.get(0))
                .map_err(|e| AppError::Database(e.to_string()))?;
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// After the whole database was replaced (SQL import, sync download, backup
    /// restore): keep this device's keychain flag and, when it is on, move the
    /// imported plaintext keys into the keychain. Errors only leave plaintext.
    pub(crate) fn reapply_secret_storage_after_replace(&self, keychain_on: bool) {
        if let Err(e) = self.set_secrets_in_keychain(keychain_on) {
            log::warn!("恢复钥匙串开关失败: {e}");
            return;
        }
        if !keychain_on {
            return;
        }
        if let Err(e) = self.secrets.probe() {
            log::warn!("导入后系统钥匙串不可用，导入的密钥暂存数据库: {e}");
            return;
        }
        match self.externalize_all_secrets() {
            Ok(r) if !r.failures.is_empty() => {
                log::warn!("导入后有 {} 行的密钥未能移入钥匙串", r.failures.len())
            }
            Ok(_) => {}
            Err(e) => log::warn!("导入后迁移密钥到钥匙串失败: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::database::Database;
    use crate::provider::Provider;
    use crate::services::secret_store::MemoryStore;
    use serde_json::json;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    fn setup() -> (Arc<MemoryStore>, Database) {
        let store = Arc::new(MemoryStore::default());
        let db = Database::memory_with_secret_store(store.clone()).expect("db");
        let claude = Provider::with_id(
            "c1".to_string(),
            "Claude".to_string(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-ant-111", "ANTHROPIC_BASE_URL": "https://a"}}),
            None,
        );
        let codex = Provider::with_id(
            "x1".to_string(),
            "Codex".to_string(),
            json!({"auth": {"OPENAI_API_KEY": "sk-oai-222"}, "config": "model = \"gpt\""}),
            None,
        );
        db.save_provider("claude", &claude).unwrap();
        db.save_provider("codex", &codex).unwrap();
        (store, db)
    }

    fn raw_settings(db: &Database) -> String {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT group_concat(settings_config, '|') FROM providers",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn migrate_read_dump_restore_round_trip() {
        let (store, db) = setup();
        assert!(raw_settings(&db).contains("sk-ant-111"));

        let report = db.migrate_secrets_to_keychain().unwrap();
        assert_eq!(report.providers, 2);
        assert_eq!(report.secrets, 2);
        assert!(report.failures.is_empty());
        assert_eq!(store.len(), 2);
        assert!(db.secrets_in_keychain_enabled());

        // DAO reads return real values.
        let p = db.get_provider_by_id("c1", "claude").unwrap().unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-ant-111"
        );
        assert_eq!(p.settings_config["env"]["ANTHROPIC_BASE_URL"], "https://a");
        let all = db.get_all_providers("codex").unwrap();
        assert_eq!(
            all["x1"].settings_config["auth"]["OPENAI_API_KEY"],
            "sk-oai-222"
        );

        // A dump of the database has no keys, only references.
        let dump = db.export_sql_string().unwrap();
        assert!(!dump.contains("sk-"), "dump leaked a key");
        assert!(dump.contains("secret://provider/claude/c1/env/ANTHROPIC_AUTH_TOKEN"));

        // Edits while enabled go straight to the keychain.
        let mut edited = p.clone();
        edited.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("sk-ant-333");
        db.save_provider("claude", &edited).unwrap();
        assert!(!raw_settings(&db).contains("sk-"));
        let p = db.get_provider_by_id("c1", "claude").unwrap().unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-ant-333"
        );

        let status = db.secret_storage_status().unwrap();
        assert_eq!((status.keychain_secrets, status.database_secrets), (2, 0));

        // Restore puts the values back and removes the keychain entries.
        let report = db.restore_secrets_from_keychain().unwrap();
        assert_eq!(report.providers, 2);
        assert!(report.failures.is_empty());
        assert!(!db.secrets_in_keychain_enabled());
        let raw = raw_settings(&db);
        assert!(
            raw.contains("sk-ant-333") && raw.contains("sk-oai-222"),
            "{raw}"
        );
        assert!(!raw.contains("secret://"));
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn keychain_unavailable_refuses_without_changes() {
        let (store, db) = setup();
        let before = raw_settings(&db);
        store.fail.store(true, Ordering::SeqCst);
        let err = db.migrate_secrets_to_keychain().unwrap_err();
        assert!(err.to_string().contains("keychain") || err.to_string().contains("钥匙串"));
        assert_eq!(raw_settings(&db), before);
        assert!(!db.secrets_in_keychain_enabled());
    }

    #[test]
    fn keychain_failure_leaves_data_untouched() {
        let (store, db) = setup();
        let before = raw_settings(&db);
        // Probe passes but every read-back mismatches: no row may change.
        store.corrupt_reads.store(true, Ordering::SeqCst);
        let report = db.migrate_secrets_to_keychain().unwrap();
        assert_eq!(report.providers, 0);
        assert_eq!(report.failures.len(), 2);
        assert_eq!(raw_settings(&db), before);
        store.corrupt_reads.store(false, Ordering::SeqCst);

        // Saving while the keychain fails falls back to plaintext in the DB.
        store.fail.store(true, Ordering::SeqCst);
        let mut p = db.get_provider_by_id("c1", "claude").unwrap().unwrap();
        p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("sk-ant-new");
        db.save_provider("claude", &p).unwrap();
        assert!(raw_settings(&db).contains("sk-ant-new"));
        store.fail.store(false, Ordering::SeqCst);

        // Restore with an unreadable keychain (and a cold cache, as after a
        // restart) keeps the references; reads leave them unresolved too.
        db.migrate_secrets_to_keychain().unwrap();
        let migrated = raw_settings(&db);
        assert!(!migrated.contains("sk-"));
        db.secrets.clear_cache();
        store.fail.store(true, Ordering::SeqCst);
        let p = db.get_provider_by_id("c1", "claude").unwrap().unwrap();
        assert!(p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"]
            .as_str()
            .unwrap()
            .starts_with("secret://"));
        let report = db.restore_secrets_from_keychain().unwrap();
        assert_eq!(report.failures.len(), 2);
        assert_eq!(raw_settings(&db), migrated);
        // Once the keychain is back, restore succeeds.
        store.fail.store(false, Ordering::SeqCst);
        let report = db.restore_secrets_from_keychain().unwrap();
        assert!(report.failures.is_empty());
        assert!(raw_settings(&db).contains("sk-ant-new"));
    }

    #[test]
    fn encrypted_sync_export_contains_real_values() {
        let (_store, db) = setup();
        db.migrate_secrets_to_keychain().unwrap();
        let sql = db.export_sql_string_for_sync().unwrap();
        assert!(sql.contains("sk-ant-111") && sql.contains("sk-oai-222"));
        assert!(!sql.contains("secret://"));
        // The main database still holds only references.
        assert!(!raw_settings(&db).contains("sk-"));

        // The unencrypted (stripped) export has neither keys nor references.
        let stripped = db.export_sql_string_for_sync_stripped().unwrap();
        assert!(!stripped.contains("sk-") && !stripped.contains("secret://"));
    }

    #[test]
    fn sync_and_sql_import_reexternalize_when_enabled() {
        let (_remote_store, remote) = setup();
        let remote_sql = remote.export_sql_string_for_sync().unwrap();

        let (store, local) = setup();
        local.migrate_secrets_to_keychain().unwrap();
        local.import_sql_string_for_sync(&remote_sql).unwrap();
        assert!(
            local.secrets_in_keychain_enabled(),
            "device flag must survive sync"
        );
        assert!(!raw_settings(&local).contains("sk-"));
        let p = local.get_provider_by_id("x1", "codex").unwrap().unwrap();
        assert_eq!(p.settings_config["auth"]["OPENAI_API_KEY"], "sk-oai-222");

        // Plain SQL import of a plaintext backup is re-externalised too.
        let plain = remote.export_sql_string().unwrap();
        local.import_sql_string(&plain).unwrap();
        assert!(local.secrets_in_keychain_enabled());
        assert!(!raw_settings(&local).contains("sk-"));
        assert_eq!(store.len(), 2);

        // With the flag off, an import keeps plaintext as before.
        let (_s, off) = setup();
        off.import_sql_string(&plain).unwrap();
        assert!(raw_settings(&off).contains("sk-ant-111"));
    }

    // ---- MCP servers, universal providers, live backups, deletion (FEAT-12 follow-ups) ----

    use crate::app_config::{McpApps, McpServer};
    use crate::provider::UniversalProvider;

    const CLAUDE_BACKUP: &str =
        r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"sk-live-claude","ANTHROPIC_BASE_URL":"https://a"}}"#;
    const HERMES_RAW: &str = "# Hermes comment\nmodel:\n  default: m1\ncustom_providers:\n- name: p1\n  base_url: https://h.example.com/v1\n  api_key: sk-live-hermes\n";

    fn mcp_server(id: &str, token: &str) -> McpServer {
        McpServer {
            id: id.to_string(),
            name: format!("Server {id}"),
            server: json!({
                "type": "stdio",
                "command": "npx",
                "args": ["-y", "server"],
                "env": {"GITHUB_TOKEN": token, "LOG_LEVEL": "debug"},
                "headers": {"Authorization": format!("Bearer {token}-hdr")}
            }),
            apps: McpApps {
                claude: true,
                ..Default::default()
            },
            description: None,
            homepage: None,
            docs: None,
            tags: vec![],
        }
    }

    fn grok_config(key: &str) -> serde_json::Value {
        json!({"config": format!(
            "[model.\"grok-4\"]\nbase_url = \"https://g\"\napi_key = \"{key}\"\nname = \"Grok\"\n"
        )})
    }

    /// Every kind of row, all holding plaintext keys.
    fn setup_all_kinds() -> (Arc<MemoryStore>, Database) {
        let (store, db) = setup();
        db.save_provider(
            "grokbuild",
            &Provider::with_id("g1".into(), "Grok".into(), grok_config("sk-grok-444"), None),
        )
        .unwrap();
        db.save_mcp_server(&mcp_server("gh", "sk-mcp-555")).unwrap();
        db.save_universal_provider(&UniversalProvider::new(
            "u1".into(),
            "Uni".into(),
            "newapi".into(),
            "https://u".into(),
            "sk-uni-666".into(),
        ))
        .unwrap();
        db.save_live_backup("claude", CLAUDE_BACKUP).unwrap();
        let hermes = serde_json::to_string(&json!({ "raw": HERMES_RAW })).unwrap();
        db.save_live_backup("hermes", &hermes).unwrap();
        (store, db)
    }

    #[test]
    fn every_kind_migrates_resolves_and_restores() {
        let (store, db) = setup_all_kinds();
        let before = db.export_sql_string().unwrap();
        for key in [
            "sk-mcp-555",
            "sk-uni-666",
            "sk-live-claude",
            "sk-live-hermes",
            "sk-grok-444",
        ] {
            assert!(before.contains(key), "fixture missing {key}");
        }
        let status = db.secret_storage_status().unwrap();
        // 2 providers + grok TOML + 2 MCP + universal + 2 live backups
        assert_eq!((status.keychain_secrets, status.database_secrets), (0, 8));

        let report = db.migrate_secrets_to_keychain().unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert_eq!(
            (
                report.providers,
                report.mcp_servers,
                report.universal_providers,
                report.live_backups,
                report.secrets
            ),
            (3, 1, 1, 2, 8)
        );
        assert_eq!(store.len(), 8);

        // A dump of the whole database, live backups included, holds no key.
        let dump = db.export_sql_string().unwrap();
        assert!(!dump.contains("sk-"), "dump leaked a key:\n{dump}");
        assert!(dump.contains("secret://mcp/gh/env/GITHUB_TOKEN"));
        assert!(dump.contains("secret://universal/u1/apiKey"));
        assert!(dump.contains("secret://live-backup/claude/env/ANTHROPIC_AUTH_TOKEN"));
        assert!(dump.contains("secret://live-backup/hermes/raw/@0000"));
        assert!(dump.contains("secret://provider/grokbuild/g1/config/@0000"));
        let status = db.secret_storage_status().unwrap();
        assert_eq!((status.keychain_secrets, status.database_secrets), (8, 0));

        // DAO reads return the real values; live backups come back byte for byte.
        db.secrets.clear_cache();
        let servers = db.get_all_mcp_servers().unwrap();
        assert_eq!(servers["gh"].server["env"]["GITHUB_TOKEN"], "sk-mcp-555");
        assert_eq!(
            servers["gh"].server["headers"]["Authorization"],
            "Bearer sk-mcp-555-hdr"
        );
        assert_eq!(servers["gh"].server["env"]["LOG_LEVEL"], "debug");
        assert_eq!(
            db.get_universal_provider("u1").unwrap().unwrap().api_key,
            "sk-uni-666"
        );
        let claude = db.get_live_backup("claude").unwrap().unwrap();
        assert_eq!(claude.original_config, CLAUDE_BACKUP);
        let hermes = db.get_live_backup("hermes").unwrap().unwrap();
        let hermes: serde_json::Value = serde_json::from_str(&hermes.original_config).unwrap();
        assert_eq!(hermes["raw"], HERMES_RAW);
        let grok = db.get_provider_by_id("g1", "grokbuild").unwrap().unwrap();
        assert_eq!(grok.settings_config, grok_config("sk-grok-444"));

        // Writes while enabled go straight to the keychain.
        db.save_mcp_server(&mcp_server("gl", "sk-mcp-777")).unwrap();
        db.save_live_backup(
            "codex",
            r#"{"auth":{"OPENAI_API_KEY":"sk-live-codex"},"config":""}"#,
        )
        .unwrap();
        let dump = db.export_sql_string().unwrap();
        assert!(!dump.contains("sk-"), "dump leaked a key:\n{dump}");
        assert_eq!(
            db.get_all_mcp_servers().unwrap()["gl"].server["env"]["GITHUB_TOKEN"],
            "sk-mcp-777"
        );

        // Restore puts every value back in the database and empties the keychain.
        let report = db.restore_secrets_from_keychain().unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert_eq!(
            (
                report.mcp_servers,
                report.universal_providers,
                report.live_backups
            ),
            (2, 1, 3)
        );
        let after = db.export_sql_string().unwrap();
        assert!(!after.contains("secret://"), "{after}");
        for key in [
            "sk-ant-111",
            "sk-mcp-555",
            "sk-mcp-777",
            "sk-uni-666",
            "sk-live-claude",
            "sk-live-hermes",
            "sk-live-codex",
            "sk-grok-444",
        ] {
            assert!(after.contains(key), "restore lost {key}");
        }
        assert_eq!(store.len(), 0);
        assert_eq!(
            db.get_live_backup("claude")
                .unwrap()
                .unwrap()
                .original_config,
            CLAUDE_BACKUP
        );
    }

    #[test]
    fn deleting_rows_removes_their_keychain_entries() {
        let (store, db) = setup_all_kinds();
        db.migrate_secrets_to_keychain().unwrap();
        assert_eq!(store.len(), 8);

        db.delete_provider("claude", "c1").unwrap();
        assert_eq!(store.len(), 7);
        db.delete_provider("grokbuild", "g1").unwrap();
        assert_eq!(store.len(), 6);
        db.delete_mcp_server("gh").unwrap();
        assert_eq!(store.len(), 4);
        assert!(db.delete_universal_provider("u1").unwrap());
        assert_eq!(store.len(), 3);
        db.delete_live_backup("claude").unwrap();
        assert_eq!(store.len(), 2);
        db.delete_all_live_backups().unwrap();
        assert_eq!(store.len(), 1);

        // Dropping a secret field on save removes its entry too.
        let mut codex = db.get_provider_by_id("x1", "codex").unwrap().unwrap();
        codex.settings_config["auth"] = json!({});
        db.save_provider("codex", &codex).unwrap();
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn delete_keeps_entries_another_row_still_references() {
        let (store, db) = setup();
        db.migrate_secrets_to_keychain().unwrap();
        // A copy saved while the keychain was locked carries the original's
        // reference verbatim (unresolved read → save under a new id).
        let reference = "secret://provider/claude/c1/env/ANTHROPIC_AUTH_TOKEN";
        let copy = Provider::with_id(
            "c2".into(),
            "Copy".into(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": reference}}),
            None,
        );
        db.save_provider("claude", &copy).unwrap();
        db.delete_provider("claude", "c1").unwrap();
        assert_eq!(store.len(), 2, "entry still referenced by c2 was deleted");
        let c2 = db.get_provider_by_id("c2", "claude").unwrap().unwrap();
        assert_eq!(
            c2.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-ant-111"
        );
    }

    #[test]
    fn live_backup_falls_back_to_plaintext_when_keychain_fails() {
        let (store, db) = setup();
        db.migrate_secrets_to_keychain().unwrap();
        store.fail.store(true, Ordering::SeqCst);
        db.save_live_backup("claude", CLAUDE_BACKUP).unwrap();
        store.fail.store(false, Ordering::SeqCst);
        assert_eq!(
            db.get_live_backup("claude")
                .unwrap()
                .unwrap()
                .original_config,
            CLAUDE_BACKUP
        );
        // Not JSON: stored verbatim.
        db.save_live_backup("gemini", "not json sk-x").unwrap();
        assert_eq!(
            db.get_live_backup("gemini")
                .unwrap()
                .unwrap()
                .original_config,
            "not json sk-x"
        );
    }

    #[test]
    fn sync_exports_cover_mcp_and_universal_secrets() {
        let (_store, db) = setup_all_kinds();
        db.migrate_secrets_to_keychain().unwrap();
        let sql = db.export_sql_string_for_sync().unwrap();
        for key in ["sk-mcp-555", "sk-uni-666", "sk-grok-444", "sk-ant-111"] {
            assert!(sql.contains(key), "encrypted export misses {key}");
        }
        assert!(!sql.contains("secret://"), "{sql}");
        // Live backups are device-local and never exported for sync.
        assert!(!sql.contains("sk-live-"));

        let stripped = db.export_sql_string_for_sync_stripped().unwrap();
        for key in ["sk-mcp-555", "sk-uni-666", "sk-ant-111", "sk-live-"] {
            assert!(!stripped.contains(key), "stripped export leaked {key}");
        }
        assert!(!stripped.contains("secret://"), "{stripped}");
    }

    /// The app's store: the in-memory "keychain" with the encrypted file in
    /// `dir` as fallback.
    fn fallback_db(keychain: &Arc<MemoryStore>, dir: &std::path::Path) -> Database {
        use crate::services::secret_backends::{FallbackStore, FileStore};
        let store = Arc::new(FallbackStore::new(keychain.clone(), FileStore::new(dir)));
        Database::memory_with_secret_store(store).expect("db")
    }

    fn token(db: &Database, id: &str) -> String {
        db.get_provider_by_id(id, "claude")
            .unwrap()
            .unwrap()
            .settings_config["env"]["ANTHROPIC_AUTH_TOKEN"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn token_provider(id: &str, key: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": key}}),
            None,
        )
    }

    #[test]
    fn values_over_one_kib_leave_the_database_through_the_encrypted_file() {
        use crate::services::secret_backends::{SecretBackend, VAULT_FILE};
        let dir = tempfile::tempdir().unwrap();
        let keychain = Arc::new(MemoryStore::default());
        let db = fallback_db(&keychain, dir.path());
        // A PEM-sized token and a normal one.
        let big = format!("sk-big-{}", "Q".repeat(3000));
        db.save_provider("claude", &token_provider("big", &big))
            .unwrap();
        db.save_provider("claude", &token_provider("small", "sk-small-1"))
            .unwrap();
        assert_eq!(db.secret_storage_status().unwrap().database_secrets, 2);

        let report = db.migrate_secrets_to_keychain().unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert_eq!(report.secrets, 2);
        let dump = db.export_sql_string().unwrap();
        assert!(!dump.contains("sk-"), "dump leaked a key");
        // Small → keychain, large → encrypted file (never in plaintext there).
        assert_eq!(keychain.len(), 1);
        let status = db.secret_storage_status().unwrap();
        assert_eq!(status.backend, Some(SecretBackend::Keychain));
        assert_eq!((status.keychain_secrets, status.database_secrets), (2, 0));
        assert_eq!(status.file_secrets, 1);
        assert!(status.file_path.is_some());
        let vault = std::fs::read(dir.path().join(VAULT_FILE)).unwrap();
        assert!(!vault.windows(7).any(|w| w == b"sk-big-"));

        db.secrets.clear_cache();
        assert_eq!(token(&db, "big"), big);
        assert_eq!(token(&db, "small"), "sk-small-1");

        // Deleting the provider removes its file entry.
        db.delete_provider("claude", "big").unwrap();
        assert_eq!(db.secret_storage_status().unwrap().file_secrets, 0);

        db.save_provider("claude", &token_provider("big", &big))
            .unwrap();
        assert!(!raw_settings(&db).contains("sk-big-"));
        let report = db.restore_secrets_from_keychain().unwrap();
        assert!(report.failures.is_empty());
        assert!(raw_settings(&db).contains(&big));
        assert_eq!(keychain.len(), 0);
        assert_eq!(db.secret_storage_status().unwrap().file_secrets, 0);
    }

    #[test]
    fn headless_fallback_then_keychain_returns_without_losing_keys() {
        use crate::services::secret_backends::SecretBackend;
        let dir = tempfile::tempdir().unwrap();
        let keychain = Arc::new(MemoryStore::default());
        keychain.fail.store(true, Ordering::SeqCst);
        let db = fallback_db(&keychain, dir.path());
        db.save_provider("claude", &token_provider("h1", "sk-headless-1"))
            .unwrap();

        // No keychain: the switch now works, backed by the encrypted file.
        let report = db.migrate_secrets_to_keychain().unwrap();
        assert!(report.failures.is_empty());
        assert!(!raw_settings(&db).contains("sk-"));
        let status = db.secret_storage_status().unwrap();
        assert_eq!(status.backend, Some(SecretBackend::EncryptedFile));
        assert_eq!(status.file_secrets, 1);
        assert_eq!(keychain.len(), 0);
        db.secrets.clear_cache();
        assert_eq!(token(&db, "h1"), "sk-headless-1");

        // The keychain becomes available: the next probe moves the value over
        // (verified), the file empties, and the reference still resolves.
        keychain.fail.store(false, Ordering::SeqCst);
        db.secrets.probe().unwrap();
        assert_eq!(keychain.len(), 1);
        let status = db.secret_storage_status().unwrap();
        assert_eq!(status.backend, Some(SecretBackend::Keychain));
        assert_eq!(status.file_secrets, 0);
        db.secrets.clear_cache();
        assert_eq!(token(&db, "h1"), "sk-headless-1");

        // It goes away again: the edit lands in the file instead of falling
        // back to plaintext, and moves back once the keychain returns.
        keychain.fail.store(true, Ordering::SeqCst);
        db.save_provider("claude", &token_provider("h1", "sk-headless-2"))
            .unwrap();
        assert!(!raw_settings(&db).contains("sk-"));
        db.secrets.clear_cache();
        assert_eq!(token(&db, "h1"), "sk-headless-2");
        keychain.fail.store(false, Ordering::SeqCst);
        db.secrets.probe().unwrap();
        db.secrets.clear_cache();
        assert_eq!(token(&db, "h1"), "sk-headless-2");
        assert_eq!(db.secret_storage_status().unwrap().file_secrets, 0);
        assert_eq!(keychain.len(), 1);
    }
}
