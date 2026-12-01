//! UX-04: read-only state of the provider secret vault (FEAT-01) for the UI:
//! where secrets are kept, and how many `ccs-secret://` references in the
//! database (or in a backup about to be restored) this machine cannot resolve.

use std::collections::BTreeSet;

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::json;
use tauri::State;

use crate::database::lock_conn;
use crate::error::AppError;
use crate::secret_vault::{self, REF_PREFIX};
use crate::store::AppState;

/// Same columns the vault seals (`database::backup::SECRET_JSON_COLUMNS`).
const REFERENCE_COLUMNS: &[(&str, &str)] = &[
    ("providers", "settings_config"),
    ("providers", "meta"),
    ("mcp_servers", "server_config"),
    ("proxy_live_backup", "original_config"),
];

/// Where provider secrets are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VaultMode {
    /// Sealed into `secrets.vault`, master key in the OS credential store.
    Keychain,
    /// The user turned keychain storage off: secrets stay in the database.
    Database,
    /// Keychain storage is on but the credential store is unusable: secrets
    /// stay in the database and existing references cannot resolve.
    KeyUnavailable,
}

fn vault_mode() -> VaultMode {
    let enabled = crate::settings::get_settings()
        .store_provider_secrets_in_keychain
        .unwrap_or(true);
    if !enabled {
        VaultMode::Database
    } else if secret_vault::is_active() {
        VaultMode::Keychain
    } else {
        VaultMode::KeyUnavailable
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretVaultStatus {
    pub mode: VaultMode,
    /// Distinct vault references stored in the database.
    pub references: usize,
    /// References this machine's vault cannot resolve (their secrets read
    /// back as empty).
    pub unresolved_references: usize,
}

/// Distinct `ccs-secret://…` references found in `text`.
fn extract_references(text: &str, out: &mut BTreeSet<String>) {
    let mut rest = text;
    while let Some(pos) = rest.find(REF_PREFIX) {
        let tail = &rest[pos + REF_PREFIX.len()..];
        let id_len = tail.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
        if id_len > 0 {
            out.insert(format!("{REF_PREFIX}{}", &tail[..id_len]));
        }
        rest = &tail[id_len..];
    }
}

fn collect_references(conn: &Connection) -> BTreeSet<String> {
    let mut refs = BTreeSet::new();
    for (table, column) in REFERENCE_COLUMNS {
        // tables may be missing in older backups
        let Ok(mut stmt) = conn.prepare(&format!(
            "SELECT {column} FROM {table} WHERE {column} LIKE '%{REF_PREFIX}%'"
        )) else {
            continue;
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, Option<String>>(0)) else {
            continue;
        };
        for text in rows.flatten().flatten() {
            extract_references(&text, &mut refs);
        }
    }
    refs
}

fn is_resolvable(reference: &str) -> bool {
    // FIX-27: unresolved references are kept as-is and reported by
    // `open_checked`, so ask it directly.
    let (opened, unresolved) = secret_vault::open_checked(&json!({ "value": reference }));
    if unresolved {
        return false;
    }
    match opened.get("value").and_then(|v| v.as_str()) {
        Some(s) => !s.is_empty() && !s.starts_with(REF_PREFIX),
        None => false,
    }
}

fn unresolved(refs: &BTreeSet<String>) -> usize {
    refs.iter().filter(|r| !is_resolvable(r)).count()
}

/// UX-04: where provider secrets live and whether all references resolve.
#[tauri::command]
pub async fn get_secret_vault_status(
    state: State<'_, AppState>,
) -> Result<SecretVaultStatus, AppError> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        let refs = {
            let conn = lock_conn!(db.conn);
            collect_references(&conn)
        };
        Ok(SecretVaultStatus {
            mode: vault_mode(),
            references: refs.len(),
            unresolved_references: unresolved(&refs),
        })
    })
    .await
    .map_err(|e| AppError::Message(crate::tr!("db.taskPanicked", e)))?
}

/// UX-04: how many vault references in a backup this machine cannot resolve,
/// so the UI can warn before a restore leaves secrets empty.
#[tauri::command]
pub async fn check_backup_secret_references(filename: String) -> Result<usize, AppError> {
    if filename.contains("..")
        || filename.contains('/')
        || filename.contains('\\')
        || !filename.ends_with(".db")
    {
        return Err(AppError::InvalidInput(
            "Invalid backup filename".to_string(),
        ));
    }
    let path = crate::config::get_app_config_dir()
        .join("backups")
        .join(&filename);
    tokio::task::spawn_blocking(move || {
        let conn = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(unresolved(&collect_references(&conn)))
    })
    .await
    .map_err(|e| AppError::Message(crate::tr!("db.taskPanicked", e)))?
}

pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![get_secret_vault_status, check_backup_secret_references]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_distinct_references() {
        let mut refs = BTreeSet::new();
        extract_references(
            r#"{"env":{"KEY":"ccs-secret://ab12","B":"ccs-secret://ab12"},"config":"api_key = \"ccs-secret://ff00\"\n"}"#,
            &mut refs,
        );
        extract_references("no refs here ccs-secret://", &mut refs);
        assert_eq!(
            refs.into_iter().collect::<Vec<_>>(),
            vec!["ccs-secret://ab12", "ccs-secret://ff00"]
        );
    }

    #[test]
    fn counts_unresolved_references_in_a_database() -> Result<(), AppError> {
        // a vault key for this thread only; no secret was sealed under it
        secret_vault::set_thread_test_key(Some([7u8; 32]));
        let conn = Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;
        conn.execute_batch(
            "CREATE TABLE providers (settings_config TEXT, meta TEXT);
             INSERT INTO providers VALUES ('{\"env\":{\"K\":\"ccs-secret://0011\"}}', NULL);
             INSERT INTO providers VALUES ('{\"env\":{\"K\":\"plain\"}}', '{}');",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        let refs = collect_references(&conn);
        assert_eq!(refs.len(), 1, "missing tables are skipped");
        assert_eq!(unresolved(&refs), 1);
        secret_vault::set_thread_test_key(None);
        Ok(())
    }
}
