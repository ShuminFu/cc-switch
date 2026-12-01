//! Keychain-backed provider API keys at the DAO boundary (CCS-304).
//!
//! * Reads (`get_all_providers`, `get_provider_by_id`, …) resolve
//!   `keyring:<id>` references whenever a vault is installed, independent of
//!   the setting, so turning the setting off never strands a reference.
//! * Writes externalize known secret fields only while the setting is on.
//! * Sync exports keep references (no resolved secret ever leaves the
//!   device) unless the snapshot is end-to-end encrypted.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;

use super::{lock_conn, Database};
use crate::auth::provider_keys::{self, SecretVault};
use crate::error::AppError;

/// Per-database vault configuration.
#[derive(Default)]
pub(crate) struct ProviderKeyState {
    vault: RwLock<Option<Arc<dyn SecretVault>>>,
    externalize: AtomicBool,
}

/// Result of moving keys into or out of the keychain.
#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProviderKeyMigration {
    /// Providers whose stored settings changed.
    pub providers: usize,
    /// Secret fields moved.
    pub keys: usize,
    /// References that could not be resolved (left in place).
    pub unresolved: usize,
}

type Row = (String, String, String);

fn read_rows(conn: &Connection) -> Result<Vec<Row>, AppError> {
    let mut stmt = conn
        .prepare("SELECT id, app_type, settings_config FROM providers")
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|e| AppError::Database(e.to_string()))?
        .collect::<Result<Vec<Row>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(rows)
}

fn write_settings(
    conn: &Connection,
    app_type: &str,
    id: &str,
    settings: &Value,
) -> Result<(), AppError> {
    conn.execute(
        "UPDATE providers SET settings_config = ?1 WHERE id = ?2 AND app_type = ?3",
        params![settings.to_string(), id, app_type],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

impl Database {
    /// Install (or remove) the vault that holds provider keys.
    pub fn set_provider_key_vault(&self, vault: Option<Arc<dyn SecretVault>>) {
        *self
            .provider_keys
            .vault
            .write()
            .unwrap_or_else(|e| e.into_inner()) = vault;
    }

    pub fn has_provider_key_vault(&self) -> bool {
        self.provider_key_vault().is_some()
    }

    /// Whether newly saved provider keys go to the vault.
    pub fn set_provider_keys_externalized(&self, on: bool) {
        self.provider_keys.externalize.store(on, Ordering::SeqCst);
    }

    pub fn provider_keys_externalized(&self) -> bool {
        self.provider_keys.externalize.load(Ordering::SeqCst)
    }

    /// In-memory copy of the database for a dry run (CCS-716): it resolves
    /// keychain references like this database but never writes keys to the
    /// vault, and has no change hook (no auto-sync, no cache invalidation).
    pub(crate) fn preview_clone(&self) -> Result<Database, AppError> {
        let conn = self.snapshot_to_memory()?;
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        let clone = Database {
            conn: super::DbConn::new(conn),
            read_pool: None,
            routing_generation: Default::default(),
            proxy_config_cache: Default::default(),
            provider_keys: Default::default(),
            pricing_cache: Default::default(),
        };
        clone.set_provider_key_vault(self.provider_key_vault());
        Ok(clone)
    }

    fn provider_key_vault(&self) -> Option<Arc<dyn SecretVault>> {
        self.provider_keys
            .vault
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Resolve keychain references in a provider's settings (read path).
    pub(crate) fn resolve_provider_keys(&self, settings: &mut Value) {
        if let Some(vault) = self.provider_key_vault() {
            provider_keys::resolve(vault.as_ref(), settings);
        }
    }

    /// The settings document to store for a provider (write path).
    pub(crate) fn provider_settings_for_storage(
        &self,
        app_type: &str,
        provider_id: &str,
        settings: &Value,
    ) -> Value {
        let mut stored = settings.clone();
        if self.provider_keys_externalized() {
            if let Some(vault) = self.provider_key_vault() {
                provider_keys::externalize(vault.as_ref(), app_type, provider_id, &mut stored);
            }
        }
        stored
    }

    /// Delete the vault entries referenced by `settings` (provider deleted).
    pub(crate) fn forget_provider_keys(&self, settings: &Value) {
        let Some(vault) = self.provider_key_vault() else {
            return;
        };
        for id in provider_keys::collect_refs(settings) {
            if let Err(e) = vault.delete(&id) {
                log::warn!("[provider-keys] failed to delete keychain entry {id}: {e}");
            }
        }
    }

    /// Number of keychain references currently stored in the database.
    pub fn count_provider_key_refs(&self) -> Result<usize, AppError> {
        let conn = lock_conn!(self.conn);
        Ok(read_rows(&conn)?
            .iter()
            .filter_map(|(_, _, raw)| serde_json::from_str::<Value>(raw).ok())
            .map(|v| provider_keys::collect_refs(&v).len())
            .sum())
    }

    /// Move every plaintext key in the database into the vault.
    pub fn migrate_provider_keys_to_vault(&self) -> Result<ProviderKeyMigration, AppError> {
        let vault = self.provider_key_vault().ok_or_else(no_vault)?;
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut report = ProviderKeyMigration::default();
        for (id, app_type, raw) in read_rows(&tx)? {
            let Ok(mut settings) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let moved = provider_keys::externalize(vault.as_ref(), &app_type, &id, &mut settings);
            if moved > 0 {
                write_settings(&tx, &app_type, &id, &settings)?;
                report.providers += 1;
                report.keys += moved;
            }
        }
        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
        Ok(report)
    }

    /// Write every vault-held key back into the database, then delete the
    /// vault entries that were restored.
    pub fn migrate_provider_keys_from_vault(&self) -> Result<ProviderKeyMigration, AppError> {
        let vault = self.provider_key_vault().ok_or_else(no_vault)?;
        let mut restored_ids = Vec::new();
        let mut report = ProviderKeyMigration::default();
        {
            let mut conn = lock_conn!(self.conn);
            let tx = conn
                .transaction()
                .map_err(|e| AppError::Database(e.to_string()))?;
            for (id, app_type, raw) in read_rows(&tx)? {
                let Ok(mut settings) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                let refs = provider_keys::collect_refs(&settings);
                if refs.is_empty() {
                    continue;
                }
                let out = provider_keys::resolve(vault.as_ref(), &mut settings);
                report.unresolved += out.unresolved;
                if out.resolved > 0 {
                    write_settings(&tx, &app_type, &id, &settings)?;
                    report.providers += 1;
                    report.keys += out.resolved;
                    let still = provider_keys::collect_refs(&settings);
                    restored_ids.extend(refs.into_iter().filter(|r| !still.contains(r)));
                }
            }
            tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
        }
        // Only after the plaintext copies are committed.
        for id in restored_ids {
            if let Err(e) = vault.delete(&id) {
                log::warn!("[provider-keys] failed to delete keychain entry {id}: {e}");
            }
        }
        Ok(report)
    }

    /// Resolve references inside a snapshot connection (encrypted sync).
    pub(crate) fn resolve_provider_keys_on_conn(&self, conn: &Connection) -> Result<(), AppError> {
        let Some(vault) = self.provider_key_vault() else {
            return Ok(());
        };
        for (id, app_type, raw) in read_rows(conn)? {
            let Ok(mut settings) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            if provider_keys::resolve(vault.as_ref(), &mut settings).resolved > 0 {
                write_settings(conn, &app_type, &id, &settings)?;
            }
        }
        Ok(())
    }

    /// After replacing the database (sync download, SQL import): move any
    /// incoming plaintext keys into the vault when the setting is on.
    pub(crate) fn externalize_imported_provider_keys(&self) {
        if !self.provider_keys_externalized() || !self.has_provider_key_vault() {
            return;
        }
        match self.migrate_provider_keys_to_vault() {
            Ok(r) if r.keys > 0 => {
                log::info!(
                    "[provider-keys] moved {} imported keys to the keychain",
                    r.keys
                )
            }
            Ok(_) => {}
            Err(e) => log::warn!("[provider-keys] failed to move imported keys: {e}"),
        }
    }
}

/// Install the OS keychain vault on start-up and apply the setting.
pub fn configure_from_settings(db: &Database) {
    let enabled = crate::settings::get_settings().provider_keys_in_keychain;
    if !crate::auth::keychain_available() {
        if enabled {
            log::warn!(
                "[provider-keys] keychain storage is enabled but no keychain is available; \
                 new keys are stored in the database"
            );
        }
        return;
    }
    db.set_provider_key_vault(Some(Arc::new(provider_keys::KeyringVault::new())));
    db.set_provider_keys_externalized(enabled);
}

/// Switch the setting, migrating keys in the matching direction. The
/// setting is only persisted once the migration succeeded.
pub fn set_provider_key_storage(
    db: &Database,
    enabled: bool,
) -> Result<ProviderKeyMigration, AppError> {
    if enabled && !db.has_provider_key_vault() {
        return Err(no_vault());
    }
    let report = if enabled {
        db.set_provider_keys_externalized(true);
        db.migrate_provider_keys_to_vault()
    } else {
        db.set_provider_keys_externalized(false);
        if db.has_provider_key_vault() {
            db.migrate_provider_keys_from_vault()
        } else {
            Ok(ProviderKeyMigration::default())
        }
    };
    let report = match report {
        Ok(r) => r,
        Err(e) => {
            db.set_provider_keys_externalized(!enabled && db.has_provider_key_vault());
            return Err(e);
        }
    };
    crate::settings::set_provider_keys_in_keychain(enabled)?;
    Ok(report)
}

fn no_vault() -> AppError {
    AppError::localized(
        "provider_keys.keychain_unavailable",
        "系统钥匙串不可用",
        "The OS keychain is not available",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::provider_keys::MemoryVault;
    use crate::provider::Provider;
    use serde_json::json;

    fn provider(id: &str, settings: Value) -> Provider {
        Provider::with_id(id.to_string(), id.to_string(), settings, None)
    }

    fn raw_settings(db: &Database, id: &str) -> String {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT settings_config FROM providers WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    }

    fn setup() -> (Database, Arc<MemoryVault>) {
        let db = Database::memory().unwrap();
        let vault = Arc::new(MemoryVault::default());
        db.set_provider_key_vault(Some(vault.clone()));
        (db, vault)
    }

    #[test]
    fn enabled_setting_stores_references_and_reads_resolve_them() {
        let (db, vault) = setup();
        db.set_provider_keys_externalized(true);
        let settings =
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-plain", "ANTHROPIC_BASE_URL": "u"}});
        db.save_provider("claude", &provider("p1", settings.clone()))
            .unwrap();

        let raw = raw_settings(&db, "p1");
        assert!(!raw.contains("sk-plain"), "{raw}");
        assert!(raw.contains("keyring:claude/p1/env.ANTHROPIC_AUTH_TOKEN"));
        assert_eq!(vault.len(), 1);

        let read = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(read.settings_config, settings);
        let all = db.get_all_providers("claude").unwrap();
        assert_eq!(all["p1"].settings_config, settings);

        db.update_provider_settings_config(
            "claude",
            "p1",
            &json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-rotated"}}),
        )
        .unwrap();
        assert!(!raw_settings(&db, "p1").contains("sk-rotated"));
        assert_eq!(
            db.get_provider_by_id("p1", "claude")
                .unwrap()
                .unwrap()
                .settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-rotated"
        );
        assert_eq!(vault.len(), 1, "same deterministic entry is overwritten");

        db.delete_provider("claude", "p1").unwrap();
        assert_eq!(vault.len(), 0, "deleting a provider deletes its keys");
    }

    #[test]
    fn disabled_setting_keeps_plaintext() {
        let (db, vault) = setup();
        db.save_provider(
            "codex",
            &provider("c", json!({"auth": {"OPENAI_API_KEY": "sk-c"}})),
        )
        .unwrap();
        assert!(raw_settings(&db, "c").contains("sk-c"));
        assert_eq!(vault.len(), 0);
    }

    #[test]
    fn toml_embedded_keys_migrate_in_both_directions() {
        let (db, vault) = setup();
        let codex = "model_provider = \"acme\"\n\n[model_providers.acme]\nbase_url = \"https://a\"\napi_key = \"sk-toml\" # keep\n";
        let grok =
            "[models]\ndefault = \"g\"\n\n[model.g]\nmodel = \"grok\"\napi_key = \"xai-toml\"\n";
        db.save_provider(
            "codex",
            &provider(
                "c",
                json!({"auth": {"OPENAI_API_KEY": "sk-auth"}, "config": codex}),
            ),
        )
        .unwrap();
        db.save_provider("grokbuild", &provider("g", json!({"config": grok})))
            .unwrap();

        let to = db.migrate_provider_keys_to_vault().unwrap();
        assert_eq!((to.providers, to.keys), (2, 3));
        for (id, secret) in [("c", "sk-toml"), ("c", "sk-auth"), ("g", "xai-toml")] {
            assert!(!raw_settings(&db, id).contains(secret), "{id}: {secret}");
        }
        assert_eq!(db.count_provider_key_refs().unwrap(), 3);
        // Reads resolve to the original text.
        let c = db.get_provider_by_id("c", "codex").unwrap().unwrap();
        assert_eq!(c.settings_config["config"], codex);
        let g = db.get_provider_by_id("g", "grokbuild").unwrap().unwrap();
        assert_eq!(g.settings_config["config"], grok);

        let back = db.migrate_provider_keys_from_vault().unwrap();
        assert_eq!((back.keys, back.unresolved), (3, 0));
        let raw: Value = serde_json::from_str(&raw_settings(&db, "c")).unwrap();
        assert_eq!(
            raw["config"], codex,
            "byte-identical TOML after the round trip"
        );
        assert_eq!(vault.len(), 0);
    }

    #[test]
    fn migration_works_in_both_directions() {
        let (db, vault) = setup();
        db.save_provider(
            "claude",
            &provider("a", json!({"env": {"ANTHROPIC_API_KEY": "ka"}})),
        )
        .unwrap();
        db.save_provider(
            "gemini",
            &provider("g", json!({"env": {"GEMINI_API_KEY": "kg"}})),
        )
        .unwrap();
        db.save_provider("openclaw", &provider("n", json!({"baseUrl": "u"})))
            .unwrap();

        let to = db.migrate_provider_keys_to_vault().unwrap();
        assert_eq!((to.providers, to.keys), (2, 2));
        assert_eq!(db.count_provider_key_refs().unwrap(), 2);
        assert!(!raw_settings(&db, "a").contains("ka"));
        assert!(!raw_settings(&db, "g").contains("kg"));
        assert_eq!(vault.len(), 2);

        let back = db.migrate_provider_keys_from_vault().unwrap();
        assert_eq!((back.providers, back.keys, back.unresolved), (2, 2, 0));
        assert!(raw_settings(&db, "a").contains("\"ka\""));
        assert!(raw_settings(&db, "g").contains("\"kg\""));
        assert_eq!(db.count_provider_key_refs().unwrap(), 0);
        assert_eq!(vault.len(), 0, "restored entries are removed");
    }

    #[test]
    fn unresolvable_references_are_reported_and_kept() {
        let (db, vault) = setup();
        db.save_provider(
            "hermes",
            &provider("h", json!({"api_key": "keyring:hermes/elsewhere/api_key"})),
        )
        .unwrap();
        let back = db.migrate_provider_keys_from_vault().unwrap();
        assert_eq!((back.keys, back.unresolved), (0, 1));
        assert!(raw_settings(&db, "h").contains("keyring:hermes/elsewhere/api_key"));
        assert_eq!(vault.len(), 0);
    }

    #[test]
    fn sync_exports_never_contain_resolved_keys_unless_encrypted() {
        let (db, _vault) = setup();
        db.set_provider_keys_externalized(true);
        db.save_provider(
            "claude",
            &provider(
                "p",
                json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-sync-secret"}}),
            ),
        )
        .unwrap();

        let sql = db.export_sql_string_for_sync_opts(false).unwrap();
        assert!(!sql.contains("sk-sync-secret"));
        assert!(sql.contains("keyring:claude/p/env.ANTHROPIC_AUTH_TOKEN"));
        let bundle = serde_json::to_string(&db.export_sync_bundle_opts(false).unwrap()).unwrap();
        assert!(!bundle.contains("sk-sync-secret"));

        // Encrypted snapshots carry the resolved key so other devices work.
        let sql = db.export_sql_string_for_sync_opts(true).unwrap();
        assert!(sql.contains("sk-sync-secret"));
        let bundle = serde_json::to_string(&db.export_sync_bundle_opts(true).unwrap()).unwrap();
        assert!(bundle.contains("sk-sync-secret"));
        // The live database still holds only the reference.
        assert!(!raw_settings(&db, "p").contains("sk-sync-secret"));
    }

    // Import backs up the database in the shared test home, which serial
    // tests reset: run with them, never concurrently.
    #[test]
    #[serial_test::serial]
    fn imported_plaintext_keys_move_to_the_vault_when_enabled() {
        let source = Database::memory().unwrap();
        source
            .save_provider(
                "claude",
                &provider("p", json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-incoming"}})),
            )
            .unwrap();
        let bundle = source.export_sync_bundle_opts(false).unwrap();

        let (db, vault) = setup();
        db.set_provider_keys_externalized(true);
        db.import_sync_bundle(&bundle).unwrap();
        assert!(!raw_settings(&db, "p").contains("sk-incoming"));
        assert_eq!(vault.len(), 1);
        assert_eq!(
            db.get_provider_by_id("p", "claude")
                .unwrap()
                .unwrap()
                .settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-incoming"
        );
    }

    #[test]
    #[serial_test::serial]
    fn toggling_the_setting_migrates_and_persists() {
        let home = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        crate::settings::reload_settings().unwrap();

        let (db, vault) = setup();
        db.save_provider(
            "opencode",
            &provider("o", json!({"options": {"apiKey": "ko"}})),
        )
        .unwrap();

        let on = set_provider_key_storage(&db, true).unwrap();
        assert_eq!(on.keys, 1);
        assert!(crate::settings::get_settings().provider_keys_in_keychain);
        assert!(db.provider_keys_externalized());
        assert_eq!(vault.len(), 1);

        let off = set_provider_key_storage(&db, false).unwrap();
        assert_eq!(off.keys, 1);
        assert!(!crate::settings::get_settings().provider_keys_in_keychain);
        assert!(raw_settings(&db, "o").contains("\"ko\""));
        assert_eq!(vault.len(), 0);

        // Without a keychain the setting cannot be enabled.
        let bare = Database::memory().unwrap();
        assert!(set_provider_key_storage(&bare, true).is_err());
        assert!(!crate::settings::get_settings().provider_keys_in_keychain);

        match previous {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        crate::settings::reload_settings().unwrap();
    }
}
