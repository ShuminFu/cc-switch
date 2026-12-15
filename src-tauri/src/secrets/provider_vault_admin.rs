//! Switching the provider API-key vault on and off (DB-02 / PRODUCT-01).
//!
//! The flag (`AppSettings::provider_secret_vault`) is changed only here,
//! together with the migration of the stored rows:
//! - **on**: refuses when no keychain works; takes a safety backup; then moves
//!   inline secrets of every provider (and universal provider) into the
//!   keychain and stores placeholders.
//! - **off**: takes a safety backup; inlines every placeholder that resolves,
//!   persists the rows, and only then deletes the keychain entries. Entries
//!   that cannot be read are reported; their keys must be re-entered.
//!
//! Both directions can be re-run: a partial migration leaves a valid mixed
//! state (placeholders and inline values coexist) that the status reports.

use serde::Serialize;

use super::provider_vault::{self, ProviderRow};
use super::SecretError;
use crate::database::Database;
use crate::error::AppError;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    /// The setting (device-local, default off).
    pub enabled: bool,
    /// `keychain`, `memory` or `none`.
    pub backend: String,
    /// Whether the keychain can store values right now.
    pub available: bool,
    pub unavailable_reason: Option<String>,
    /// Secrets currently stored as placeholders.
    pub vaulted_secrets: usize,
    /// Secrets still stored inline in the database.
    pub inline_secrets: usize,
    /// Placeholders whose keychain entry is missing on this device.
    pub unresolved_secrets: usize,
    /// `<app>/<provider id>` of the providers with unresolved secrets.
    pub unresolved_providers: Vec<String>,
    /// Problem reported by the last toggle, if any.
    pub warning: Option<String>,
}

fn all_rows(db: &Database) -> Result<Vec<ProviderRow>, AppError> {
    let mut rows = db.load_provider_secret_rows()?;
    rows.extend(db.load_universal_secret_rows()?);
    Ok(rows)
}

/// Current state of the vault on this device.
pub fn status(db: &Database) -> Result<VaultStatus, AppError> {
    let backend = provider_vault::vault_backend();
    let probe = provider_vault::check_available(backend);
    let mut status = VaultStatus {
        enabled: provider_vault::enabled(),
        backend: backend.name().to_string(),
        available: probe.is_ok(),
        unavailable_reason: probe.err().map(|e| e.to_string()),
        vaulted_secrets: 0,
        inline_secrets: 0,
        unresolved_secrets: 0,
        unresolved_providers: Vec::new(),
        warning: None,
    };
    for row in all_rows(db)? {
        status.inline_secrets += provider_vault::inline_secret_count(&row.settings_config);
        let refs = provider_vault::placeholder_refs(&row.settings_config);
        status.vaulted_secrets += refs.len();
        let missing = refs
            .iter()
            .filter(|r| !provider_vault::ref_exists(backend, r))
            .count();
        if missing > 0 {
            status.unresolved_secrets += missing;
            status
                .unresolved_providers
                .push(format!("{}/{}", row.app, row.id));
        }
    }
    Ok(status)
}

fn keychain_unavailable(err: &SecretError) -> AppError {
    AppError::localized(
        "secrets.vault.keychain_unavailable",
        format!(
            "没有可用的系统钥匙串，无法把供应商 API 密钥移出数据库。Linux 上请在桌面会话中启动 Secret Service（GNOME Keyring 或 KWallet）后重试。（{err}）"
        ),
        format!(
            "No system keychain is available, so provider API keys cannot be moved out of the database. On Linux, run a Secret Service provider (GNOME Keyring or KWallet) in your desktop session and try again. ({err})"
        ),
    )
}

/// Persist only the rows whose config changed.
fn store_changed(
    db: &Database,
    before: &[ProviderRow],
    after: &[ProviderRow],
) -> Result<(), AppError> {
    let (mut providers, mut universal) = (Vec::new(), Vec::new());
    for (old, new) in before.iter().zip(after) {
        if old.settings_config == new.settings_config {
            continue;
        }
        let row = ProviderRow {
            app: new.app.clone(),
            id: new.id.clone(),
            settings_config: new.settings_config.clone(),
        };
        if new.app == provider_vault::UNIVERSAL_APP {
            universal.push(row);
        } else {
            providers.push(row);
        }
    }
    db.store_provider_secret_rows(&providers)?;
    db.store_universal_secret_rows(&universal)?;
    Ok(())
}

fn snapshot(rows: &[ProviderRow]) -> Vec<ProviderRow> {
    rows.iter()
        .map(|r| ProviderRow {
            app: r.app.clone(),
            id: r.id.clone(),
            settings_config: r.settings_config.clone(),
        })
        .collect()
}

/// Switch the vault on or off and migrate the stored rows.
pub fn set_enabled(db: &Database, enabled: bool) -> Result<VaultStatus, AppError> {
    let backend = provider_vault::vault_backend();
    if enabled {
        provider_vault::check_available(backend).map_err(|e| keychain_unavailable(&e))?;
    }

    safety_backup(db)?;
    set_flag(enabled)?;

    let mut rows = all_rows(db)?;
    let before = snapshot(&rows);
    let warning = if enabled {
        let (done, err) = provider_vault::migrate_rows_to_vault(backend, &mut rows);
        store_changed(db, &before[..done], &rows[..done])?;
        err.map(|e| {
            log::warn!("[Vault] Migration into the keychain stopped after {done} row(s): {e}");
            format!("{e}")
        })
    } else {
        let outcome = provider_vault::migrate_rows_from_vault(backend, &mut rows);
        store_changed(db, &before, &rows)?;
        // Rows are persisted with inline values: now the entries can go.
        provider_vault::delete_refs(backend, &outcome.restored);
        if outcome.unresolved.is_empty() {
            None
        } else {
            log::warn!(
                "[Vault] {} secret(s) could not be read from the keychain and stay as placeholders",
                outcome.unresolved.len()
            );
            Some(format!(
                "{} secret(s) could not be read from the keychain; re-enter those API keys",
                outcome.unresolved.len()
            ))
        }
    };

    // CCS-039: the original live configs kept while the proxy has taken an
    // app over follow the same setting.
    if let Err(e) = db.restore_live_backups_for_vault() {
        log::warn!("[Vault] Could not move live-config backups: {e}");
    }
    if enabled {
        // P1-11: the plaintext keys the rows held must not survive in free
        // pages or the WAL.
        if let Err(e) = db.purge_freed_pages() {
            log::warn!("[Vault] Could not purge freed database pages: {e}");
        }
    }

    let mut status = status(db)?;
    status.warning = warning;
    Ok(status)
}

/// Move vault entries written under the legacy (lossy) reference encoding to
/// the injective one (CCS-033). Runs once per start in the background; a
/// no-op without keychain access when no row needs it. Returns the number of
/// rows rewritten.
pub fn rekey_legacy_refs(db: &Database) -> Result<usize, AppError> {
    let backend = provider_vault::vault_backend();
    let mut rows = all_rows(db)?;
    let before = snapshot(&rows);
    let outcome = provider_vault::rekey_legacy_rows(backend, &mut rows);
    if outcome.rows == 0 {
        return Ok(0);
    }
    store_changed(db, &before, &rows)?;
    // Rows are persisted: drop the legacy entries no row references any more
    // (another provider may still own the same legacy reference).
    let still: std::collections::HashSet<String> = rows
        .iter()
        .flat_map(|r| provider_vault::placeholder_refs(&r.settings_config))
        .collect();
    let stale: Vec<String> = outcome
        .legacy_refs
        .into_iter()
        .filter(|r| !still.contains(r))
        .collect();
    provider_vault::delete_refs(backend, &stale);
    Ok(outcome.rows)
}

/// Safety backup of the database before provider rows are rewritten.
#[cfg(not(test))]
fn safety_backup(db: &Database) -> Result<(), AppError> {
    db.backup_database_file_of_kind(crate::database::backup::BackupKind::Safety, None)?;
    Ok(())
}

/// Unit tests use in-memory databases; never write into the user config dir.
#[cfg(test)]
fn safety_backup(_db: &Database) -> Result<(), AppError> {
    Ok(())
}

#[cfg(not(test))]
fn set_flag(enabled: bool) -> Result<(), AppError> {
    crate::settings::set_provider_secret_vault(enabled)
}

/// Tests never write the shared settings file: the flag is thread-local.
#[cfg(test)]
fn set_flag(enabled: bool) -> Result<(), AppError> {
    provider_vault::set_enabled_for_test(Some(enabled));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use serde_json::json;

    fn provider(id: &str, key: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({ "env": { "ANTHROPIC_AUTH_TOKEN": key, "ANTHROPIC_BASE_URL": "https://x" } }),
            None,
        )
    }

    fn raw_config(db: &Database, id: &str) -> serde_json::Value {
        db.load_provider_secret_rows()
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
            .settings_config
    }

    #[test]
    fn toggle_migrates_rows_both_ways_and_dao_keeps_returning_real_values() {
        let db = Database::memory().unwrap();
        provider_vault::set_enabled_for_test(Some(false));
        db.save_provider("claude", &provider("vault-toggle-a", "sk-toggle-a"))
            .unwrap();
        db.save_provider("claude", &provider("vault-toggle-b", "sk-toggle-b"))
            .unwrap();
        assert!(raw_config(&db, "vault-toggle-a")
            .to_string()
            .contains("sk-toggle-a"));

        let status = set_enabled(&db, true).unwrap();
        assert!(status.enabled);
        assert_eq!(status.inline_secrets, 0);
        assert!(status.vaulted_secrets >= 2);
        let raw = raw_config(&db, "vault-toggle-a").to_string();
        assert!(!raw.contains("sk-toggle-a"), "{raw}");
        assert!(raw.contains(provider_vault::PLACEHOLDER_PREFIX));
        // Every reader still sees the real key.
        let p = db
            .get_provider_by_id("vault-toggle-a", "claude")
            .unwrap()
            .unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            json!("sk-toggle-a")
        );
        let all = db.get_all_providers("claude").unwrap();
        assert_eq!(
            all["vault-toggle-b"].settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            json!("sk-toggle-b")
        );

        // New writes while on are vaulted too.
        db.save_provider("claude", &provider("vault-toggle-a", "sk-toggle-a2"))
            .unwrap();
        assert!(!raw_config(&db, "vault-toggle-a")
            .to_string()
            .contains("sk-toggle-a2"));

        let status = set_enabled(&db, false).unwrap();
        assert!(!status.enabled);
        assert_eq!(status.vaulted_secrets, 0);
        assert!(status.warning.is_none());
        assert!(raw_config(&db, "vault-toggle-a")
            .to_string()
            .contains("sk-toggle-a2"));
        assert!(!provider_vault::ref_exists(
            provider_vault::vault_backend(),
            "claude/vault-toggle-a/env/ANTHROPIC_AUTH_TOKEN"
        ));
        provider_vault::set_enabled_for_test(None);
    }

    #[test]
    fn deleting_a_provider_removes_its_keychain_entries() {
        let db = Database::memory().unwrap();
        provider_vault::set_enabled_for_test(Some(true));
        db.save_provider("claude", &provider("vault-delete", "sk-delete"))
            .unwrap();
        let reference = "claude/vault-delete/env/ANTHROPIC_AUTH_TOKEN";
        assert!(provider_vault::ref_exists(
            provider_vault::vault_backend(),
            reference
        ));
        db.delete_provider("claude", "vault-delete").unwrap();
        assert!(!provider_vault::ref_exists(
            provider_vault::vault_backend(),
            reference
        ));
        provider_vault::set_enabled_for_test(None);
    }

    /// Upstream's ID rename (`replace_provider_id`) goes through the vault:
    /// the new id owns its entries and the old id's entries are removed.
    #[test]
    fn renaming_a_provider_id_moves_its_keychain_entries() {
        let db = Database::memory().unwrap();
        provider_vault::set_enabled_for_test(Some(true));
        db.save_provider("claude", &provider("vault-rename-old", "sk-rename"))
            .unwrap();
        let old_ref = "claude/vault-rename-old/env/ANTHROPIC_AUTH_TOKEN";
        let new_ref = "claude/vault-rename-new/env/ANTHROPIC_AUTH_TOKEN";
        assert!(provider_vault::ref_exists(
            provider_vault::vault_backend(),
            old_ref
        ));

        let renamed = db
            .get_provider_by_id("vault-rename-old", "claude")
            .unwrap()
            .map(|mut p| {
                p.id = "vault-rename-new".to_string();
                p
            })
            .unwrap();
        db.replace_provider_id("claude", "vault-rename-old", &renamed)
            .unwrap();

        let raw = raw_config(&db, "vault-rename-new").to_string();
        assert!(!raw.contains("sk-rename"), "{raw}");
        assert!(raw.contains(new_ref), "{raw}");
        assert!(provider_vault::ref_exists(
            provider_vault::vault_backend(),
            new_ref
        ));
        assert!(!provider_vault::ref_exists(
            provider_vault::vault_backend(),
            old_ref
        ));
        let p = db
            .get_provider_by_id("vault-rename-new", "claude")
            .unwrap()
            .unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            json!("sk-rename")
        );
        provider_vault::set_enabled_for_test(None);
    }

    /// Renaming onto an id that already exists must fail without touching the
    /// existing provider's keychain entry (review S16).
    #[test]
    fn renaming_onto_an_existing_id_keeps_the_target_key() {
        let db = Database::memory().unwrap();
        provider_vault::set_enabled_for_test(Some(true));
        db.save_provider("claude", &provider("vault-conflict-a", "sk-conflict-a"))
            .unwrap();
        db.save_provider("claude", &provider("vault-conflict-b", "sk-conflict-b"))
            .unwrap();

        let mut renamed = db
            .get_provider_by_id("vault-conflict-a", "claude")
            .unwrap()
            .unwrap();
        renamed.id = "vault-conflict-b".to_string();
        let err = db
            .replace_provider_id("claude", "vault-conflict-a", &renamed)
            .unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");

        let b = db
            .get_provider_by_id("vault-conflict-b", "claude")
            .unwrap()
            .unwrap();
        assert_eq!(
            b.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            json!("sk-conflict-b")
        );
        let a = db
            .get_provider_by_id("vault-conflict-a", "claude")
            .unwrap()
            .unwrap();
        assert_eq!(
            a.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            json!("sk-conflict-a")
        );
        provider_vault::set_enabled_for_test(None);
    }

    /// A rename that fails after the keychain write (missing original row)
    /// leaves no entries behind under the new id.
    #[test]
    fn failed_rename_leaves_no_entries_under_the_new_id() {
        let db = Database::memory().unwrap();
        provider_vault::set_enabled_for_test(Some(true));
        let ghost = provider("vault-ghost-new", "sk-ghost");
        assert!(db
            .replace_provider_id("claude", "vault-ghost-missing", &ghost)
            .is_err());
        assert!(!provider_vault::ref_exists(
            provider_vault::vault_backend(),
            "claude/vault-ghost-new/env/ANTHROPIC_AUTH_TOKEN"
        ));
        provider_vault::set_enabled_for_test(None);
    }

    #[test]
    fn universal_provider_keys_are_vaulted() {
        let db = Database::memory().unwrap();
        provider_vault::set_enabled_for_test(Some(true));
        let mut up = crate::provider::UniversalProvider::new(
            "vault-universal".to_string(),
            "U".to_string(),
            "custom".to_string(),
            "https://u".to_string(),
            "sk-universal".to_string(),
        );
        up.notes = Some("n".to_string());
        db.save_universal_provider(&up).unwrap();
        let raw = db.load_universal_secret_rows().unwrap();
        assert!(!raw[0].settings_config.to_string().contains("sk-universal"));
        assert_eq!(
            db.get_universal_provider("vault-universal")
                .unwrap()
                .unwrap()
                .api_key,
            "sk-universal"
        );
        db.delete_universal_provider("vault-universal").unwrap();
        assert!(!provider_vault::ref_exists(
            provider_vault::vault_backend(),
            "universal/vault-universal/apiKey"
        ));
        provider_vault::set_enabled_for_test(None);
    }

    fn block<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    fn raw_live_backup(db: &Database, app: &str) -> String {
        db.write(|conn| {
            conn.query_row(
                "SELECT original_config FROM proxy_live_backup WHERE app_type = ?1",
                [app],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))
        })
        .unwrap()
    }

    /// CCS-039: with the vault on, a live-config backup stores placeholders,
    /// reads back the real token, and deleting it removes its entries.
    #[test]
    fn live_backup_tokens_are_vaulted_and_forgotten() {
        let db = Database::memory().unwrap();
        provider_vault::set_enabled_for_test(Some(true));
        let live = json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-live-backup-secret", "ANTHROPIC_BASE_URL": "https://x" } });
        block(db.save_live_backup("claude", &live.to_string())).unwrap();

        let raw = raw_live_backup(&db, "claude");
        assert!(!raw.contains("sk-live-backup-secret"), "{raw}");
        assert!(raw.contains(provider_vault::PLACEHOLDER_PREFIX));
        let backup = block(db.get_live_backup("claude")).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&backup.original_config).unwrap(),
            live
        );

        let refs = provider_vault::placeholder_refs(&serde_json::from_str(&raw).unwrap());
        assert_eq!(refs.len(), 1);
        let backend = provider_vault::vault_backend();
        assert!(provider_vault::ref_exists(backend, &refs[0]));
        block(db.delete_live_backup("claude")).unwrap();
        assert!(!provider_vault::ref_exists(backend, &refs[0]));

        // A provider's placeholder inside a live backup is never resolved
        // (CCS-033): it stays, so the live-write guard refuses the restore.
        db.save_provider("claude", &provider("live-foreign", "sk-foreign-provider"))
            .unwrap();
        let foreign = &provider_vault::placeholder_refs(&raw_config(&db, "live-foreign"))[0];
        let with_foreign = json!({ "env": { "ANTHROPIC_AUTH_TOKEN":
            format!("{}{foreign}", provider_vault::PLACEHOLDER_PREFIX) } });
        block(db.save_live_backup("claude", &with_foreign.to_string())).unwrap();
        let backup = block(db.get_live_backup("claude")).unwrap().unwrap();
        assert!(!backup.original_config.contains("sk-foreign-provider"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&backup.original_config).unwrap(),
            with_foreign
        );
        block(db.delete_live_backup("claude")).unwrap();
        assert!(provider_vault::ref_exists(backend, foreign));
        provider_vault::set_enabled_for_test(None);
    }

    /// CCS-039: switching the vault on moves the tokens of an existing live
    /// backup into the keychain; switching it off inlines them again.
    #[test]
    fn toggling_the_vault_migrates_existing_live_backups() {
        let db = Database::memory().unwrap();
        provider_vault::set_enabled_for_test(Some(false));
        let live =
            json!({ "auth": { "OPENAI_API_KEY": "sk-toggle-live" }, "config": "model = 'x'" });
        block(db.save_live_backup("codex", &live.to_string())).unwrap();
        assert!(raw_live_backup(&db, "codex").contains("sk-toggle-live"));

        set_enabled(&db, true).unwrap();
        let raw = raw_live_backup(&db, "codex");
        assert!(!raw.contains("sk-toggle-live"), "{raw}");
        let backup = block(db.get_live_backup("codex")).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&backup.original_config).unwrap(),
            live
        );

        set_enabled(&db, false).unwrap();
        assert!(raw_live_backup(&db, "codex").contains("sk-toggle-live"));
        let refs = provider_vault::placeholder_refs(&serde_json::from_str(&raw).unwrap());
        assert!(!provider_vault::ref_exists(
            provider_vault::vault_backend(),
            &refs[0]
        ));
        provider_vault::set_enabled_for_test(None);
    }

    /// P1-11 (CCS-039): after the vault is switched on, neither the database
    /// file nor its WAL holds any of the planted keys (old cell content and
    /// free pages are purged).
    #[test]
    fn enabling_the_vault_leaves_no_planted_key_in_the_db_or_wal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cc-switch.db");
        let db = Database::open_file(&path).unwrap();
        provider_vault::set_enabled_for_test(Some(false));
        let planted: Vec<String> = (0..20).map(|i| format!("sk-planted-{i:02}-zq7")).collect();
        for (i, key) in planted.iter().enumerate() {
            db.save_provider("claude", &provider(&format!("byte-scan-{i}"), key))
                .unwrap();
        }
        let live_key = "sk-planted-live-backup-zq7";
        block(db.save_live_backup(
            "claude",
            &json!({ "env": { "ANTHROPIC_AUTH_TOKEN": live_key } }).to_string(),
        ))
        .unwrap();

        let bytes = |path: &std::path::Path| std::fs::read(path).unwrap_or_default();
        let wal = dir.path().join("cc-switch.db-wal");
        let found = |needle: &str| {
            let n = needle.as_bytes();
            [bytes(&path), bytes(&wal)]
                .iter()
                .any(|b| b.windows(n.len()).any(|w| w == n))
        };
        assert!(found(&planted[0]), "keys are on disk before the toggle");

        set_enabled(&db, true).unwrap();
        for key in planted.iter().map(String::as_str).chain([live_key]) {
            assert!(!found(key), "{key} still on disk after enabling the vault");
        }
        provider_vault::set_enabled_for_test(None);
    }
}
