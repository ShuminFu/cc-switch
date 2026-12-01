//! Moving provider API keys between SQLite and the OS keychain (FEAT-12).
//!
//! Every `providers.settings_config` read in the DAO resolves `secret://`
//! references through [`Database::secrets`]; every write goes through
//! [`Database::encode_settings_config`], which externalises secrets while the
//! device-local `secrets_in_keychain` flag is on and falls back to plaintext in
//! the DB when the keychain fails, so a key is never dropped.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::secret_store::{count_secrets, REF_PREFIX, SECRETS_IN_KEYCHAIN_KEY};
use rusqlite::{params, Connection};
use serde_json::Value;

/// Current keychain state for the settings page.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretStorageStatus {
    /// New and edited provider keys go to the keychain.
    pub enabled: bool,
    /// Provider secrets stored as keychain references.
    pub keychain_secrets: usize,
    /// Provider secrets still stored in plaintext in the database.
    pub database_secrets: usize,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretMigrationFailure {
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: String,
    pub error: String,
}

/// Outcome of moving keys into or out of the keychain.
#[derive(Debug, Clone, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretMigrationReport {
    /// Providers whose row was rewritten.
    pub providers: usize,
    /// Secret fields moved.
    pub secrets: usize,
    /// Providers left untouched because of an error.
    pub failures: Vec<SecretMigrationFailure>,
}

type ProviderRow = (String, String, String, String);

fn provider_rows(conn: &Connection, only_refs: bool) -> rusqlite::Result<Vec<ProviderRow>> {
    let sql = if only_refs {
        "SELECT id, app_type, name, settings_config FROM providers WHERE instr(settings_config, ?1) > 0"
    } else {
        "SELECT id, app_type, name, settings_config FROM providers WHERE ?1 IS NOT NULL"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map(params![REF_PREFIX], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

impl Database {
    /// Whether provider secrets go to the OS keychain on this device.
    pub(crate) fn secrets_in_keychain_enabled(&self) -> bool {
        self.get_bool_flag(SECRETS_IN_KEYCHAIN_KEY).unwrap_or(false)
    }

    fn set_secrets_in_keychain(&self, on: bool) -> Result<(), AppError> {
        self.set_setting(SECRETS_IN_KEYCHAIN_KEY, if on { "true" } else { "false" })
    }

    /// Serialise `settings_config` for storage, moving secrets to the keychain
    /// when enabled. A keychain error keeps the plaintext value (DB fallback).
    pub(crate) fn encode_settings_config(
        &self,
        app_type: &str,
        provider_id: &str,
        settings_config: &Value,
    ) -> Result<String, AppError> {
        let to_string = |v: &Value| {
            serde_json::to_string(v).map_err(|e| {
                AppError::Database(format!("Failed to serialize settings_config: {e}"))
            })
        };
        if !self.secrets_in_keychain_enabled() {
            return to_string(settings_config);
        }
        match self
            .secrets
            .externalize(app_type, provider_id, settings_config)
        {
            Ok(Some((stored, _))) => to_string(&stored),
            Ok(None) => to_string(settings_config),
            Err(e) => {
                log::warn!(
                    "写入系统钥匙串失败，供应商 {app_type}/{provider_id} 的密钥暂存数据库: {e}"
                );
                to_string(settings_config)
            }
        }
    }

    pub fn secret_storage_status(&self) -> Result<SecretStorageStatus, AppError> {
        let rows = {
            let conn = lock_conn!(self.conn);
            provider_rows(&conn, false).map_err(|e| AppError::Database(e.to_string()))?
        };
        let (mut keychain_secrets, mut database_secrets) = (0, 0);
        for (_, _, _, raw) in rows {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                let (r, p) = count_secrets(&v);
                keychain_secrets += r;
                database_secrets += p;
            }
        }
        Ok(SecretStorageStatus {
            enabled: self.secrets_in_keychain_enabled(),
            keychain_secrets,
            database_secrets,
        })
    }

    /// Compare-and-swap one provider row, scrubbing the replaced bytes from the
    /// database file (`secure_delete`). Returns whether the row was updated.
    fn swap_settings_config(
        &self,
        id: &str,
        app_type: &str,
        old: &str,
        new: &str,
    ) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let prev: i64 = conn
            .query_row("PRAGMA secure_delete", [], |r| r.get(0))
            .unwrap_or(0);
        let _ = conn.pragma_update(None, "secure_delete", 1);
        let result = conn.execute(
            "UPDATE providers SET settings_config = ?1
             WHERE id = ?2 AND app_type = ?3 AND settings_config = ?4",
            params![new, id, app_type, old],
        );
        let _ = conn.pragma_update(None, "secure_delete", prev);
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

    /// Externalise every provider's plaintext secrets (flag must already be on).
    fn externalize_all_providers(&self) -> Result<SecretMigrationReport, AppError> {
        let rows = {
            let conn = lock_conn!(self.conn);
            provider_rows(&conn, false).map_err(|e| AppError::Database(e.to_string()))?
        };
        let mut report = SecretMigrationReport::default();
        for (id, app_type, name, raw) in rows {
            let Ok(value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let fail = |error: String| SecretMigrationFailure {
                app_type: app_type.clone(),
                provider_id: id.clone(),
                provider_name: name.clone(),
                error,
            };
            match self.secrets.externalize(&app_type, &id, &value) {
                Ok(None) => {}
                Ok(Some((stored, n))) => {
                    let new = serde_json::to_string(&stored)
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    if self.swap_settings_config(&id, &app_type, &raw, &new)? {
                        report.providers += 1;
                        report.secrets += n;
                    } else {
                        report.failures.push(fail(
                            "provider changed during migration; try again".to_string(),
                        ));
                    }
                }
                Err(e) => report.failures.push(fail(e)),
            }
        }
        if report.providers > 0 {
            self.checkpoint_after_secret_move();
        }
        Ok(report)
    }

    /// Opt in: move every provider API key into the OS keychain.
    ///
    /// Refuses (changing nothing) when the keychain is unavailable. Per provider:
    /// write each secret, verify it reads back, and only then replace the row
    /// with references. Providers that fail keep their plaintext and are listed
    /// in the report; the flag is still turned on so new keys go to the keychain.
    pub fn migrate_secrets_to_keychain(&self) -> Result<SecretMigrationReport, AppError> {
        self.secrets.probe().map_err(|e| {
            AppError::localized(
                "secrets.keychain_unavailable",
                format!("系统钥匙串不可用（例如无 Secret Service 的无界面 Linux / Flatpak），密钥仍保存在本地数据库：{e}"),
                format!("The OS keychain is unavailable (for example headless Linux or Flatpak without Secret Service); keys stay in the local database: {e}"),
            )
        })?;
        self.set_secrets_in_keychain(true)?;
        let report = self.externalize_all_providers()?;
        log::info!(
            "供应商密钥已迁移到系统钥匙串：{} 个供应商 / {} 个字段，失败 {}",
            report.providers,
            report.secrets,
            report.failures.len()
        );
        Ok(report)
    }

    /// Opt out: move every keychain-held key back into the database.
    ///
    /// The flag is turned off first. Per provider: resolve every reference, and
    /// only when all resolve write the plaintext row, then delete the keychain
    /// entries. Providers whose references cannot be read keep them.
    pub fn restore_secrets_from_keychain(&self) -> Result<SecretMigrationReport, AppError> {
        self.set_secrets_in_keychain(false)?;
        let rows = {
            let conn = lock_conn!(self.conn);
            provider_rows(&conn, true).map_err(|e| AppError::Database(e.to_string()))?
        };
        let mut report = SecretMigrationReport::default();
        for (id, app_type, name, raw) in rows {
            let Ok(value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let fail = |error: String| SecretMigrationFailure {
                app_type: app_type.clone(),
                provider_id: id.clone(),
                provider_name: name.clone(),
                error,
            };
            match self.secrets.internalize(&value) {
                Ok(None) => {}
                Ok(Some((plain, refs))) => {
                    let new = serde_json::to_string(&plain)
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    if self.swap_settings_config(&id, &app_type, &raw, &new)? {
                        report.providers += 1;
                        report.secrets += refs.len();
                        self.secrets.forget(&refs);
                    } else {
                        report.failures.push(fail(
                            "provider changed during restore; try again".to_string(),
                        ));
                    }
                }
                Err(e) => report.failures.push(fail(e)),
            }
        }
        log::info!(
            "供应商密钥已移回数据库：{} 个供应商 / {} 个字段，失败 {}",
            report.providers,
            report.secrets,
            report.failures.len()
        );
        Ok(report)
    }

    /// Replace references with real values in a throwaway copy of the database
    /// (encrypted sync export: other devices cannot read this keychain).
    /// Unresolvable references are kept and counted.
    pub(crate) fn resolve_provider_secrets_on_conn(
        &self,
        conn: &Connection,
    ) -> Result<usize, AppError> {
        let rows = provider_rows(conn, true).map_err(|e| AppError::Database(e.to_string()))?;
        let mut unresolved = 0;
        for (id, app_type, _, raw) in rows {
            let Ok(mut value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            unresolved += self.secrets.resolve_value(&mut value);
            conn.execute(
                "UPDATE providers SET settings_config = ?1 WHERE id = ?2 AND app_type = ?3",
                params![value.to_string(), id, app_type],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }
        Ok(unresolved)
    }

    /// Whether any provider row holds a keychain reference.
    pub(crate) fn has_provider_secret_refs(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM providers WHERE instr(settings_config, ?1) > 0)",
            params![REF_PREFIX],
            |r| r.get(0),
        )
        .map_err(|e| AppError::Database(e.to_string()))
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
        match self.externalize_all_providers() {
            Ok(r) if !r.failures.is_empty() => {
                log::warn!("导入后有 {} 个供应商的密钥未能移入钥匙串", r.failures.len())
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
}
