//! Complete backups (CCS-1318).
//!
//! A *full export* is a ZIP archive with everything needed to rebuild a
//! profile on another machine, always encrypted with a passphrase (the
//! `.ccsb` envelope of [`super::backup_schedule`], Argon2id +
//! XChaCha20-Poly1305):
//!
//! ```text
//! manifest.json                 format, version, schema, unresolved key references
//! database.db                   the database, keychain-held provider keys resolved
//! settings.json                 settings minus sync credentials and keychain secrets
//! trusted-keys.json             the trust store (CCS-1204)
//! switch-history/history.json   the switch-history index
//! switch-history/blobs/<id>     history contents, decrypted (CCS-907)
//! packs/<id>.ccspack            installed preset packs
//! ```
//!
//! History blobs are stored on disk under a keychain key (CCS-907); the
//! archive carries them decrypted (inside its own encryption), so history
//! survives a lost keychain: restoring re-encrypts them with this device's
//! key. Remote backups (`backupRemoteUpload`) upload this archive.
//!
//! Restoring replaces the database, applies the settings (sync remotes,
//! keychain secrets and device-local fields stay), merges the trust store,
//! brings back the switch history when the local one is empty and the packs
//! that are not installed. Provider key references (`keyring:`) that this
//! device's keychain cannot resolve are reported, and
//! [`reenter_provider_key`] fills them in.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_config::AppType;
use crate::auth::provider_keys;
use crate::backup_store::BackupStore;
use crate::database::Database;
use crate::error::AppError;
use crate::store::AppState;

pub const FORMAT: &str = "cc-switch-full-export";
pub const VERSION: u32 = 1;
/// Name of the archive inside the encrypted envelope.
const SEALED_NAME: &str = "cc-switch-full-export.zip";
const MANIFEST: &str = "manifest.json";
const DATABASE: &str = "database.db";
const SETTINGS: &str = "settings.json";
const TRUSTED_KEYS: &str = "trusted-keys.json";
const HISTORY_INDEX: &str = "switch-history/history.json";
const HISTORY_BLOBS: &str = "switch-history/blobs/";
const PACKS: &str = "packs/";
/// Largest archive entry read back (the database can be large).
const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";

/// A provider key reference the keychain cannot resolve.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct UnresolvedKeyRef {
    pub app: String,
    pub provider_id: String,
    pub provider_name: String,
    /// The `keyring:` reference id.
    pub ref_id: String,
    /// The settings field the key belongs to (e.g. `env.ANTHROPIC_AUTH_TOKEN`).
    pub field: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format: String,
    version: u32,
    created_at: String,
    app_version: String,
    schema_version: i32,
    #[serde(default)]
    unresolved_key_refs: Vec<UnresolvedKeyRef>,
}

/// What a full export contains.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FullExportSummary {
    pub providers: usize,
    pub history_entries: usize,
    pub packs: usize,
    /// Keys that could not be resolved and are not in the archive.
    pub unresolved_key_refs: Vec<UnresolvedKeyRef>,
}

/// Outcome of restoring a full export.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FullRestoreReport {
    /// Safety backup of the replaced database.
    pub safety_backup: String,
    pub settings_restored: bool,
    pub trusted_keys_added: usize,
    /// History entries brought back (0 when the local history was kept).
    pub history_entries: usize,
    pub packs_restored: usize,
    /// Provider keys to enter again.
    pub unresolved_key_refs: Vec<UnresolvedKeyRef>,
}

fn invalid(detail: impl Into<String>) -> AppError {
    let detail = detail.into();
    AppError::localized(
        "backup.full_invalid",
        format!("完整备份文件无效: {detail}"),
        format!("The full backup is invalid: {detail}"),
    )
}

/// Whether decrypted backup bytes are a full export (else a plain database).
pub fn is_full_archive(bytes: &[u8]) -> bool {
    bytes.starts_with(ZIP_MAGIC)
}

fn field_of(ref_id: &str) -> String {
    ref_id.splitn(3, '/').nth(2).unwrap_or(ref_id).to_string()
}

/// Provider key references the database holds that this device's keychain
/// cannot resolve.
pub fn unresolved_key_refs(db: &Database) -> Result<Vec<UnresolvedKeyRef>, AppError> {
    let mut out = Vec::new();
    for app in AppType::all() {
        // Reads resolve every reference the vault knows; what is left is
        // unresolvable here.
        for provider in db.get_all_providers(app.as_str())?.into_values() {
            for ref_id in provider_keys::collect_refs(&provider.settings_config) {
                out.push(UnresolvedKeyRef {
                    app: app.as_str().to_string(),
                    provider_id: provider.id.clone(),
                    provider_name: provider.name.clone(),
                    field: field_of(&ref_id),
                    ref_id,
                });
            }
        }
    }
    Ok(out)
}

/// The database as a file, keychain references resolved.
fn database_bytes(db: &Database) -> Result<Vec<u8>, AppError> {
    let snapshot = db.snapshot_to_memory()?;
    db.resolve_provider_keys_on_conn(&snapshot)?;
    let temp = tempfile::NamedTempFile::new().map_err(|e| AppError::IoContext {
        context: "create temporary database".to_string(),
        source: e,
    })?;
    {
        let mut file_conn = rusqlite::Connection::open(temp.path())
            .map_err(|e| AppError::Database(e.to_string()))?;
        let backup = rusqlite::backup::Backup::new(&snapshot, &mut file_conn)
            .map_err(|e| AppError::Database(e.to_string()))?;
        backup
            .step(-1)
            .map_err(|e| AppError::Database(e.to_string()))?;
    }
    std::fs::read(temp.path()).map_err(|e| AppError::io(temp.path(), e))
}

fn history_dir() -> PathBuf {
    crate::config::get_app_config_dir().join("switch-history")
}

fn history_blobs() -> BackupStore {
    BackupStore::at("switch-history", history_dir().join("blobs")).encrypted()
}

fn blob_ids() -> Vec<String> {
    let Ok(read) = std::fs::read_dir(history_dir().join("blobs")) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = read
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".blob"))
        .collect();
    ids.sort();
    ids
}

fn history_entry_count(index: &[u8]) -> usize {
    serde_json::from_slice::<Vec<Value>>(index)
        .map(|v| v.len())
        .unwrap_or_default()
}

/// Builds the (unencrypted) archive.
pub fn build_archive(db: &Database) -> Result<(Vec<u8>, FullExportSummary), AppError> {
    let mut summary = FullExportSummary {
        unresolved_key_refs: unresolved_key_refs(db)?,
        ..Default::default()
    };
    for app in AppType::all() {
        summary.providers += db.get_all_providers(app.as_str())?.len();
    }
    let manifest = Manifest {
        format: FORMAT.to_string(),
        version: VERSION,
        created_at: chrono::Utc::now().to_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version: crate::database::SCHEMA_VERSION,
        unresolved_key_refs: summary.unresolved_key_refs.clone(),
    };

    let mut entries: Vec<(String, Vec<u8>)> = vec![
        (
            MANIFEST.to_string(),
            serde_json::to_vec_pretty(&manifest)
                .map_err(|e| AppError::JsonSerialize { source: e })?,
        ),
        (DATABASE.to_string(), database_bytes(db)?),
        (
            SETTINGS.to_string(),
            serde_json::to_vec_pretty(&crate::settings::settings_for_export())
                .map_err(|e| AppError::JsonSerialize { source: e })?,
        ),
    ];
    if let Some(keys) = crate::trust::export_file() {
        entries.push((TRUSTED_KEYS.to_string(), keys));
    }
    if let Ok(index) = std::fs::read(history_dir().join("history.json")) {
        summary.history_entries = history_entry_count(&index);
        entries.push((HISTORY_INDEX.to_string(), index));
        let blobs = history_blobs();
        for id in blob_ids() {
            match blobs.read(&id) {
                Ok(bytes) => entries.push((format!("{HISTORY_BLOBS}{id}"), bytes)),
                Err(e) => log::warn!("Full export skips history blob {id}: {e}"),
            }
        }
    }
    if let Ok(read) = std::fs::read_dir(crate::packs::packs_dir()) {
        for entry in read.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.ends_with(".ccspack") && !name.starts_with('.') {
                if let Ok(bytes) = std::fs::read(&path) {
                    entries.push((format!("{PACKS}{name}"), bytes));
                    summary.packs += 1;
                }
            }
        }
    }

    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        for (name, bytes) in entries {
            zip.start_file(name, options)
                .map_err(|e| AppError::Message(format!("zip: {e}")))?;
            zip.write_all(&bytes)
                .map_err(|e| AppError::Message(format!("zip: {e}")))?;
        }
        zip.finish()
            .map_err(|e| AppError::Message(format!("zip: {e}")))?;
    }
    Ok((buf.into_inner(), summary))
}

/// Encrypts an archive with `passphrase` (the `.ccsb` envelope).
pub fn seal_archive(passphrase: &str, archive: &[u8]) -> Result<Vec<u8>, AppError> {
    crate::services::sync_crypto::validate_passphrase(passphrase)?;
    let crypto = crate::services::sync_crypto::SyncCrypto::create(passphrase)?;
    super::backup_schedule::seal_backup(&crypto, SEALED_NAME, archive)
}

/// Writes an encrypted full export to `path`.
pub fn export_to_file(
    db: &Database,
    path: &Path,
    passphrase: &str,
) -> Result<FullExportSummary, AppError> {
    crate::services::sync_crypto::validate_passphrase(passphrase)?;
    let (archive, summary) = build_archive(db)?;
    let sealed = seal_archive(passphrase, &archive)?;
    crate::config::atomic_write_with_mode(path, &sealed, 0o600)?;
    Ok(summary)
}

/// Decrypts a `.ccsb` file (full export or remote backup) with
/// `passphrase`, or the sync passphrase when none is given.
pub fn open_file(path: &Path, passphrase: Option<&str>) -> Result<Vec<u8>, AppError> {
    let meta = std::fs::metadata(path).map_err(|e| AppError::io(path, e))?;
    if meta.len() > super::backup_schedule::MAX_REMOTE_BACKUP_BYTES as u64 {
        return Err(invalid("too large"));
    }
    let data = std::fs::read(path).map_err(|e| AppError::io(path, e))?;
    let passphrase = match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => zeroize::Zeroizing::new(p.to_string()),
        None => crate::services::sync_crypto::load_passphrase()?.ok_or_else(|| {
            AppError::localized(
                "backup.full_needs_passphrase",
                "需要备份口令",
                "Enter the backup passphrase",
            )
        })?,
    };
    let (_, plain) = super::backup_schedule::open_backup(&passphrase, &data)?;
    Ok(plain)
}

/// The entries of an archive, checked against the known layout.
fn read_archive(archive: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, AppError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(|e| invalid(e.to_string()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(invalid("too many entries"));
    }
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| invalid(e.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| invalid(e.to_string()))?
            .to_string();
        let known = matches!(
            name.as_str(),
            MANIFEST | DATABASE | SETTINGS | TRUSTED_KEYS | HISTORY_INDEX
        ) || safe_leaf(&name, HISTORY_BLOBS)
            || safe_leaf(&name, PACKS);
        if !known {
            log::warn!("Full backup: ignoring unexpected entry {name}");
            continue;
        }
        let mut bytes = Vec::new();
        (&mut entry)
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| invalid(e.to_string()))?;
        if bytes.len() as u64 > MAX_ENTRY_BYTES {
            return Err(invalid(format!("{name} is too large")));
        }
        out.insert(name, bytes);
    }
    let manifest: Manifest = serde_json::from_slice(
        out.get(MANIFEST)
            .ok_or_else(|| invalid("manifest.json missing"))?,
    )
    .map_err(|e| invalid(e.to_string()))?;
    if manifest.format != FORMAT || manifest.version > VERSION {
        return Err(invalid(format!(
            "unsupported format {} v{}",
            manifest.format, manifest.version
        )));
    }
    if !out.contains_key(DATABASE) {
        return Err(invalid("database.db missing"));
    }
    Ok(out)
}

/// `prefix<leaf>` with a plain file name as leaf.
fn safe_leaf(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|leaf| {
        !leaf.is_empty() && !leaf.starts_with('.') && !leaf.contains(['/', '\\']) && leaf != ".."
    })
}

/// The database inside an archive.
pub fn database_of(archive: &[u8]) -> Result<Vec<u8>, AppError> {
    read_archive(archive)?
        .remove(DATABASE)
        .ok_or_else(|| invalid("database.db missing"))
}

/// Restores an archive into this profile. The caller re-syncs the live
/// files afterwards (as after a database restore).
pub fn restore_archive(db: &Database, archive: &[u8]) -> Result<FullRestoreReport, AppError> {
    let entries = read_archive(archive)?;
    let mut report = FullRestoreReport::default();

    // Database: through the backup list, so the schema is checked and the
    // current database is kept as a safety backup.
    let backups = crate::config::get_app_config_dir().join("backups");
    crate::database::private_fs::create_private_dir_all(&backups)?;
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let mut name = format!("full_restore_{stamp}.db");
    let mut counter = 1;
    while backups.join(&name).exists() {
        name = format!("full_restore_{stamp}_{counter}.db");
        counter += 1;
    }
    let target = backups.join(&name);
    crate::config::atomic_write_with_mode(&target, &entries[DATABASE], 0o600)?;
    report.safety_backup = db.restore_from_backup(&name)?;
    db.externalize_imported_provider_keys();

    if let Some(bytes) = entries.get(SETTINGS) {
        let exported: crate::settings::AppSettings =
            serde_json::from_slice(bytes).map_err(|e| invalid(format!("settings: {e}")))?;
        crate::settings::restore_from_export(exported)?;
        report.settings_restored = true;
    }
    if let Some(bytes) = entries.get(TRUSTED_KEYS) {
        report.trusted_keys_added = crate::trust::import_file(bytes)?;
    }
    if let Some(index) = entries.get(HISTORY_INDEX) {
        report.history_entries = restore_history(index, &entries)?;
    }
    report.packs_restored = restore_packs(&entries)?;
    report.unresolved_key_refs = unresolved_key_refs(db)?;
    Ok(report)
}

/// Brings back the switch history when the local one is empty; blobs are
/// re-encrypted with this device's key.
fn restore_history(index: &[u8], entries: &BTreeMap<String, Vec<u8>>) -> Result<usize, AppError> {
    let dir = history_dir();
    let local = std::fs::read(dir.join("history.json")).unwrap_or_default();
    if history_entry_count(&local) > 0 {
        log::info!("Full restore keeps the local switch history");
        return Ok(0);
    }
    let count = history_entry_count(index);
    if count == 0 {
        return Ok(0);
    }
    let blobs = history_blobs();
    for (name, bytes) in entries {
        if let Some(id) = name.strip_prefix(HISTORY_BLOBS) {
            blobs.put_exact(id, bytes)?;
        }
    }
    crate::database::private_fs::create_private_dir_all(&dir)?;
    crate::config::atomic_write_with_mode(&dir.join("history.json"), index, 0o600)?;
    Ok(count)
}

/// Installs the archived packs that are not installed here (they are
/// verified against the trust store whenever they are read).
fn restore_packs(entries: &BTreeMap<String, Vec<u8>>) -> Result<usize, AppError> {
    let dir = crate::packs::packs_dir();
    let mut restored = 0;
    for (name, bytes) in entries {
        let Some(file) = name.strip_prefix(PACKS) else {
            continue;
        };
        if !file.ends_with(".ccspack") {
            continue;
        }
        let target = dir.join(file);
        if target.exists() {
            continue;
        }
        crate::database::private_fs::create_private_dir_all(&dir)?;
        crate::config::atomic_write_with_mode(&target, bytes, 0o600)?;
        restored += 1;
    }
    Ok(restored)
}

/// Replaces reference `ref_id` in `value` by `secret` (JSON strings and
/// TOML text inside them). Returns how many places changed.
fn replace_ref(value: &mut Value, ref_id: &str, secret: &str) -> usize {
    let token = format!("{}{ref_id}", provider_keys::KEY_REF_PREFIX);
    match value {
        Value::String(s) if *s == token => {
            *s = secret.to_string();
            1
        }
        Value::String(s) if s.contains(&token) => {
            let quoted = toml_edit::Value::from(secret).to_string();
            let quoted = quoted.trim().to_string();
            let before = s.clone();
            *s = s
                .replace(&format!("\"{token}\""), &quoted)
                .replace(&format!("'{token}'"), &quoted);
            usize::from(*s != before)
        }
        Value::Array(items) => items
            .iter_mut()
            .map(|v| replace_ref(v, ref_id, secret))
            .sum(),
        Value::Object(map) => map
            .values_mut()
            .map(|v| replace_ref(v, ref_id, secret))
            .sum(),
        _ => 0,
    }
}

/// Enters the key of an unresolved reference again (after a restore on a
/// machine whose keychain does not hold it). The provider is saved through
/// the normal edit path, so the key goes to the keychain when that setting
/// is on and a current provider's live files are rewritten.
pub fn reenter_provider_key(
    state: &AppState,
    app: &str,
    provider_id: &str,
    ref_id: &str,
    secret: &str,
) -> Result<(), AppError> {
    if secret.trim().is_empty() {
        return Err(AppError::InvalidInput("The key is empty".to_string()));
    }
    let app_type: AppType = app.parse()?;
    let mut provider = state
        .db
        .get_provider_by_id(provider_id, app_type.as_str())?
        .ok_or_else(|| AppError::Message(format!("provider {provider_id} not found")))?;
    if replace_ref(&mut provider.settings_config, ref_id, secret.trim()) == 0 {
        return Err(AppError::InvalidInput(format!(
            "No key reference {ref_id} in provider {provider_id}"
        )));
    }
    crate::services::provider::ProviderService::update(state, app_type, None, provider)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn references_are_replaced_in_json_and_toml() {
        let mut settings = json!({
            "auth": { "OPENAI_API_KEY": "keyring:codex/p/auth.OPENAI_API_KEY" },
            "config": "model = \"x\"\n[model_providers.p]\nexperimental_bearer_token = \"keyring:codex/p/config.token\"\n"
        });
        assert_eq!(
            replace_ref(&mut settings, "codex/p/auth.OPENAI_API_KEY", "sk-1"),
            1
        );
        assert_eq!(settings["auth"]["OPENAI_API_KEY"], "sk-1");
        assert_eq!(
            replace_ref(&mut settings, "codex/p/config.token", "sk-\"2\""),
            1
        );
        let config = settings["config"].as_str().unwrap();
        let doc: toml_edit::DocumentMut = config.parse().unwrap();
        assert_eq!(
            doc["model_providers"]["p"]["experimental_bearer_token"].as_str(),
            Some("sk-\"2\"")
        );
        assert_eq!(replace_ref(&mut settings, "missing", "x"), 0);
    }

    #[test]
    fn archive_entries_are_checked() {
        assert!(safe_leaf("packs/a.ccspack", PACKS));
        assert!(!safe_leaf("packs/../x", PACKS));
        assert!(!safe_leaf("packs/", PACKS));
        assert!(!safe_leaf("packs/.hidden", PACKS));
        assert!(read_archive(b"not a zip").is_err());
        assert_eq!(
            field_of("claude/p/env.ANTHROPIC_AUTH_TOKEN"),
            "env.ANTHROPIC_AUTH_TOKEN"
        );
    }

    struct Home {
        _dir: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
    }

    impl Home {
        /// A fresh, empty profile (config directory and settings).
        fn fresh() -> Self {
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            let dir = tempfile::tempdir().unwrap();
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            crate::settings::reload_settings().unwrap();
            Self { _dir: dir, old }
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            match self.old.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
            let _ = crate::settings::reload_settings();
        }
    }

    fn keychain_db() -> (
        std::sync::Arc<Database>,
        std::sync::Arc<provider_keys::MemoryVault>,
    ) {
        let db = std::sync::Arc::new(Database::memory().unwrap());
        let vault = std::sync::Arc::new(provider_keys::MemoryVault::default());
        db.set_provider_key_vault(Some(vault.clone()));
        db.set_provider_keys_externalized(true);
        (db, vault)
    }

    fn relay() -> crate::provider::Provider {
        crate::provider::Provider::with_id(
            "relay".into(),
            "Relay".into(),
            json!({"env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-relay-secret",
                "ANTHROPIC_BASE_URL": "https://relay.test"
            }}),
            None,
        )
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    /// CCS-1318 AC: restoring a remote backup into an empty profile with an
    /// empty keychain gives working keys and the project bindings back.
    #[test]
    #[serial_test::serial]
    fn remote_backup_restores_keys_and_bindings_into_an_empty_profile() {
        let binding = crate::settings::ProjectBinding {
            path: "/work/project".into(),
            app: "claude".into(),
            provider_id: "relay".into(),
            mode: crate::settings::ProjectBindingMode::AutoSwitch,
            managed_keys: Vec::new(),
        };

        // Profile A: the key lives in the keychain, the database only holds
        // a `keyring:` reference.
        let sealed = {
            let _home = Home::fresh();
            let (db, _vault) = keychain_db();
            db.save_provider("claude", &relay()).unwrap();
            assert_eq!(db.count_provider_key_refs().unwrap(), 1);
            crate::settings::set_project_bindings(vec![binding.clone()]).unwrap();

            // What the remote upload sends: the archive, sealed with the
            // sync passphrase.
            let (archive, summary) = build_archive(&db).unwrap();
            assert!(summary.unresolved_key_refs.is_empty());
            let crypto = crate::services::sync_crypto::SyncCrypto::create_with_cost(
                "remote passphrase",
                64,
                1,
                1,
            )
            .unwrap();
            let sealed =
                crate::services::backup_schedule::seal_backup(&crypto, "db_backup_1.db", &archive)
                    .unwrap();
            assert!(!contains(&sealed, b"sk-relay-secret"));
            assert!(!contains(&sealed, b"/work/project"));
            sealed
        };

        // Profile B: empty profile, empty keychain.
        let _home = Home::fresh();
        assert!(crate::settings::get_settings().project_bindings.is_empty());
        let (db, vault) = keychain_db();
        assert_eq!(vault.len(), 0);
        let (_, plain) =
            crate::services::backup_schedule::open_backup("remote passphrase", &sealed).unwrap();
        assert!(is_full_archive(&plain));
        let report = restore_archive(&db, &plain).unwrap();

        assert!(report.unresolved_key_refs.is_empty());
        assert!(report.settings_restored);
        let provider = db.get_provider_by_id("relay", "claude").unwrap().unwrap();
        assert_eq!(
            provider.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-relay-secret"
        );
        // The restored key moved into this device's keychain again.
        assert_eq!(vault.len(), 1);
        assert_eq!(db.count_provider_key_refs().unwrap(), 1);
        assert_eq!(
            crate::settings::get_settings().project_bindings,
            vec![binding]
        );
    }

    /// A reference whose keychain entry is gone is reported on export and
    /// restore, and can be entered again.
    #[test]
    #[serial_test::serial]
    fn unresolved_references_are_reported_and_can_be_reentered() {
        let archive = {
            let _home = Home::fresh();
            let (db, vault) = keychain_db();
            db.save_provider("claude", &relay()).unwrap();
            vault.entries.lock().unwrap().clear();
            let (archive, summary) = build_archive(&db).unwrap();
            assert_eq!(summary.unresolved_key_refs.len(), 1);
            assert_eq!(
                summary.unresolved_key_refs[0].field,
                "env.ANTHROPIC_AUTH_TOKEN"
            );
            archive
        };

        let _home = Home::fresh();
        let (db, _vault) = keychain_db();
        let report = restore_archive(&db, &archive).unwrap();
        assert_eq!(report.unresolved_key_refs.len(), 1);
        let missing = report.unresolved_key_refs[0].clone();
        assert_eq!(missing.provider_id, "relay");

        let state = AppState::new(db.clone());
        reenter_provider_key(&state, &missing.app, "relay", &missing.ref_id, "sk-new").unwrap();
        assert!(unresolved_key_refs(&db).unwrap().is_empty());
        let provider = db.get_provider_by_id("relay", "claude").unwrap().unwrap();
        assert_eq!(
            provider.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-new"
        );
    }

    /// CCS-907 risk: history blobs are sealed with a keychain key; the full
    /// export carries them decrypted, so the history comes back under this
    /// device's key after the keychain was lost.
    #[test]
    #[serial_test::serial]
    fn switch_history_survives_a_lost_keychain() {
        let (archive, blob_id) = {
            let _home = Home::fresh();
            let entry = history_blobs()
                .save_with_retain("abc.", "blob", b"live file v1", 10)
                .unwrap();
            std::fs::write(
                history_dir().join("history.json"),
                serde_json::to_vec(&json!([{ "id": "1", "files": [{ "afterId": entry.id }] }]))
                    .unwrap(),
            )
            .unwrap();
            assert!(!contains(
                &std::fs::read(&entry.path).unwrap(),
                b"live file v1"
            ));
            let db = Database::memory().unwrap();
            db.save_provider("claude", &relay()).unwrap();
            let (archive, summary) = build_archive(&db).unwrap();
            assert_eq!(summary.history_entries, 1);
            (archive, entry.id)
        };

        let _home = Home::fresh();
        let db = Database::memory().unwrap();
        let report = restore_archive(&db, &archive).unwrap();
        assert_eq!(report.history_entries, 1);
        assert_eq!(history_blobs().read(&blob_id).unwrap(), b"live file v1");
        assert!(history_dir().join("history.json").exists());
    }
}
