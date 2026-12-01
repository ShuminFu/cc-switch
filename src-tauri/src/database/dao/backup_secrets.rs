//! Plaintext secrets left in old archives (FEAT-12).
//!
//! Turning keychain mode on rewrites the live database, but binary backups
//! made earlier (`backups/*.db`) and the legacy `config.json.migrated` kept
//! every key in plaintext. While keychain mode is on, those files are scrubbed:
//! each plaintext secret is replaced by a `secret://` reference, written as a
//! new file next to the original and atomically renamed over it (permissions
//! and modification time are kept, so the backup list and rotation do not
//! change). A file is never deleted, and a file without plaintext is not
//! touched, so the scrub is idempotent.
//!
//! The reference is the live one (`secret://provider/<app>/<id>/<path>`, …)
//! when the keychain currently holds exactly that value for the same row and
//! field. Otherwise the value goes to a backup-scoped entry
//! `secret://backup/<backup name>/<live reference without prefix>`, which no
//! live row uses, so current entries are never overwritten
//! ([`SecretVault::externalize_archived`]).
//!
//! Restoring a scrubbed backup resolves both kinds through the normal DAO
//! read path. To keep that working, keychain entries a backup still
//! references are not deleted when a live row drops them
//! ([`Database::refs_held_by_archives`]).
//!
//! References name an account, not a backend: values over 1 KiB (and all
//! values when no OS keychain is usable) live in the encrypted file of
//! [`crate::services::secret_backends`], and the scrub, the "still held by an
//! archive" check and restores work the same for them.
//!
//! [`SecretVault::externalize_archived`]: crate::services::secret_store::SecretVault::externalize_archived

use super::provider_secrets::{kind_rows, update_sql, SecretKind, SecretRow};
use crate::config::get_app_config_dir;
use crate::database::Database;
use crate::error::AppError;
use crate::services::secret_store::{count_secrets, provider_ref_base};
use rusqlite::{params_from_iter, Connection, OpenFlags};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Device-local setting: when the automatic scrub last completed without
/// failures (RFC 3339; empty or missing = still to do). Its prefix keeps it
/// out of sync imports, like the keychain flag itself.
pub(crate) const BACKUPS_SCRUBBED_KEY: &str = "secrets_in_keychain_backups_scrubbed";

/// The legacy JSON config archived after the first-run migration.
const MIGRATED_CONFIG: &str = "config.json.migrated";
/// Suffix of the new file written before the atomic rename.
const TMP_SUFFIX: &str = ".scrub-tmp";

/// Outcome of scrubbing old backups.
#[derive(Debug, Clone, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupScrubReport {
    /// Backup files (and `config.json.migrated`) looked at.
    pub files_checked: usize,
    /// Files rewritten because they held plaintext secrets.
    pub files_scrubbed: usize,
    /// Secret fields replaced by references.
    pub secrets: usize,
    /// Files left unchanged because of an error.
    pub failures: Vec<BackupScrubFailure>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupScrubFailure {
    /// File name inside the config directory (`backups/x.db`, `config.json.migrated`).
    pub file: String,
    pub error: String,
}

/// One archive file and its plaintext secret count (Doctor).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArchivePlaintext {
    pub file: String,
    pub secrets: usize,
}

/// `backups/*.db` (sorted) and `config.json.migrated` if present.
fn archive_files(dir: &Path) -> (Vec<PathBuf>, Option<PathBuf>) {
    let mut dbs: Vec<PathBuf> = fs::read_dir(dir.join("backups"))
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext == "db"))
                .collect()
        })
        .unwrap_or_default();
    dbs.sort();
    let migrated = dir.join(MIGRATED_CONFIG);
    (dbs, migrated.is_file().then_some(migrated))
}

/// Display name of an archive relative to the config directory.
fn display_name(dir: &Path, path: &Path) -> String {
    path.strip_prefix(dir)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}

/// Every secret-holding row of an archived database; kinds whose table the
/// (possibly old) schema lacks are skipped.
fn archive_rows(conn: &Connection) -> Result<Vec<SecretRow>, String> {
    let mut out = Vec::new();
    for kind in SecretKind::ALL {
        if !table_exists(conn, kind.table().table) {
            continue;
        }
        out.extend(kind_rows(conn, kind, false).map_err(|e| e.to_string())?);
    }
    Ok(out)
}

fn plaintext_in_rows(rows: &[SecretRow]) -> usize {
    rows.iter()
        .filter_map(|r| serde_json::from_str::<Value>(&r.raw).ok())
        .map(|v| count_secrets(&v).1)
        .sum()
}

fn open_read_only(path: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())
}

/// Plaintext secrets in one archived database.
fn plaintext_in_db(path: &Path) -> Result<usize, String> {
    let conn = open_read_only(path)?;
    Ok(plaintext_in_rows(&archive_rows(&conn)?))
}

/// Visitor of one secret-holding part: (live reference base, fallback name, value).
type MigratedPartFn<'a> = dyn FnMut(Option<&str>, &str, &mut Value) -> Result<(), String> + 'a;

/// The parts of `config.json.migrated` that hold secrets: each provider's
/// `settingsConfig` (with its live reference base) and the `mcp` tree.
fn for_each_migrated_part(doc: &mut Value, f: &mut MigratedPartFn<'_>) -> Result<(), String> {
    let Value::Object(map) = doc else {
        return Ok(());
    };
    for (app, entry) in map.iter_mut() {
        if app == "mcp" {
            f(None, "mcp", entry)?;
            continue;
        }
        let Some(Value::Object(providers)) = entry.get_mut("providers") else {
            continue;
        };
        for (id, provider) in providers.iter_mut() {
            for key in ["settingsConfig", "settings_config"] {
                if let Some(config) = provider.get_mut(key) {
                    let base = provider_ref_base(app, id);
                    f(Some(&base), "", config)?;
                }
            }
        }
    }
    Ok(())
}

fn read_migrated(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

fn plaintext_in_migrated(path: &Path) -> Result<usize, String> {
    let mut doc = read_migrated(path)?;
    let mut n = 0;
    for_each_migrated_part(&mut doc, &mut |_, _, part| {
        n += count_secrets(part).1;
        Ok(())
    })?;
    Ok(n)
}

/// Plaintext secrets per archive under `dir` (unreadable files are skipped).
pub(crate) fn archived_plaintext_in(dir: &Path) -> Vec<ArchivePlaintext> {
    let (dbs, migrated) = archive_files(dir);
    let mut out = Vec::new();
    for path in &dbs {
        if let Ok(n) = plaintext_in_db(path) {
            if n > 0 {
                out.push(ArchivePlaintext {
                    file: display_name(dir, path),
                    secrets: n,
                });
            }
        }
    }
    if let Some(path) = migrated {
        if let Ok(n) = plaintext_in_migrated(&path) {
            if n > 0 {
                out.push(ArchivePlaintext {
                    file: display_name(dir, &path),
                    secrets: n,
                });
            }
        }
    }
    out
}

/// `<file>.scrub-tmp` next to `path`.
fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(TMP_SUFFIX);
    path.with_file_name(name)
}

/// Give `tmp` the permissions and modification time of `original`, flush it
/// and rename it over `original`.
fn replace_file(tmp: &Path, original: &Path) -> Result<(), String> {
    let meta = fs::metadata(original).map_err(|e| e.to_string())?;
    fs::set_permissions(tmp, meta.permissions()).map_err(|e| e.to_string())?;
    {
        let file = fs::OpenOptions::new()
            .write(true)
            .open(tmp)
            .map_err(|e| e.to_string())?;
        if let Ok(modified) = meta.modified() {
            file.set_modified(modified).map_err(|e| e.to_string())?;
        }
        file.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(tmp, original).map_err(|e| e.to_string())
}

impl Database {
    /// Scrub one archived database. Returns the number of secrets replaced
    /// (0 = no plaintext, file untouched).
    fn scrub_backup_db_file(&self, path: &Path) -> Result<usize, String> {
        if plaintext_in_db(path)? == 0 {
            return Ok(0);
        }
        let scope = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "backup".to_string());
        let tmp = tmp_path(path);
        let _ = fs::remove_file(&tmp);
        let result = (|| -> Result<usize, String> {
            {
                let src = open_read_only(path)?;
                let mut dst = Connection::open(&tmp).map_err(|e| e.to_string())?;
                rusqlite::backup::Backup::new(&src, &mut dst)
                    .and_then(|b| b.step(-1).map(|_| ()))
                    .map_err(|e| e.to_string())?;
            }
            let conn = Connection::open(&tmp).map_err(|e| e.to_string())?;
            conn.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))
                .map_err(|e| e.to_string())?;
            let mut moved = 0;
            for row in archive_rows(&conn)? {
                let Ok(value) = serde_json::from_str::<Value>(&row.raw) else {
                    continue;
                };
                let Some((stored, n)) =
                    self.secrets
                        .externalize_archived(Some(&row.base()), &scope, "", &value)?
                else {
                    continue;
                };
                let text = serde_json::to_string(&stored).map_err(|e| e.to_string())?;
                let mut values: Vec<&str> = vec![&text];
                values.extend(row.keys.iter().map(String::as_str));
                conn.execute(&update_sql(row.kind, false), params_from_iter(values))
                    .map_err(|e| e.to_string())?;
                moved += n;
            }
            // Rebuild the file so freed pages with the old plaintext are gone.
            conn.execute_batch("VACUUM;").map_err(|e| e.to_string())?;
            let left = plaintext_in_rows(&archive_rows(&conn)?);
            drop(conn);
            if left > 0 {
                return Err(format!("{left} secret(s) still in plaintext after scrub"));
            }
            replace_file(&tmp, path)?;
            Ok(moved)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    /// Scrub `config.json.migrated` (provider settings and MCP servers).
    fn scrub_migrated_config(&self, path: &Path) -> Result<usize, String> {
        let mut doc = read_migrated(path)?;
        let mut moved = 0;
        for_each_migrated_part(&mut doc, &mut |base, fallback, part| {
            if let Some((stored, n)) =
                self.secrets
                    .externalize_archived(base, MIGRATED_CONFIG, fallback, part)?
            {
                *part = stored;
                moved += n;
            }
            Ok(())
        })?;
        if moved == 0 {
            return Ok(0);
        }
        let text = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
        let tmp = tmp_path(path);
        let result = fs::write(&tmp, &text)
            .map_err(|e| e.to_string())
            .and_then(|()| replace_file(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result.map(|()| moved)
    }

    /// Scrub every archive under the config directory `dir`. Per-file errors
    /// are reported and leave that file unchanged.
    pub(crate) fn scrub_backup_secrets_in(&self, dir: &Path) -> BackupScrubReport {
        let (dbs, migrated) = archive_files(dir);
        let mut report = BackupScrubReport::default();
        let jobs = dbs
            .iter()
            .map(|p| (p, true))
            .chain(migrated.iter().map(|p| (p, false)));
        for (path, is_db) in jobs {
            report.files_checked += 1;
            let result = if is_db {
                self.scrub_backup_db_file(path)
            } else {
                self.scrub_migrated_config(path)
            };
            match result {
                Ok(0) => {}
                Ok(n) => {
                    report.files_scrubbed += 1;
                    report.secrets += n;
                }
                Err(error) => report.failures.push(BackupScrubFailure {
                    file: display_name(dir, path),
                    error,
                }),
            }
        }
        if report.files_scrubbed > 0 || !report.failures.is_empty() {
            log::info!(
                "旧备份密钥清理：检查 {} 个文件，改写 {} 个，替换 {} 个密钥，失败 {}",
                report.files_checked,
                report.files_scrubbed,
                report.secrets,
                report.failures.len()
            );
        }
        report
    }

    /// Manual "scrub old backups" (and the automatic run): only while keychain
    /// mode is on. Records completion when every file succeeded.
    pub fn scrub_backup_secrets(&self) -> Result<BackupScrubReport, AppError> {
        if !self.secrets_in_keychain_enabled() {
            return Err(AppError::localized(
                "secrets.keychain_disabled",
                "未开启“把密钥存入系统钥匙串”，旧备份保持原样",
                "Keychain storage is off; old backups are left as they are",
            ));
        }
        self.secrets.probe().map_err(|e| {
            AppError::localized(
                "secrets.keychain_unavailable",
                format!("系统钥匙串与加密文件后备都不可用，旧备份保持原样：{e}"),
                format!("Neither the OS keychain nor the encrypted-file fallback is usable; old backups are left as they are: {e}"),
            )
        })?;
        let report = self.scrub_backup_secrets_in(&get_app_config_dir());
        if report.failures.is_empty() {
            self.set_setting(BACKUPS_SCRUBBED_KEY, &chrono::Utc::now().to_rfc3339())?;
        }
        Ok(report)
    }

    /// At startup: run the scrub once while keychain mode is on and it has not
    /// completed yet. Errors are logged only.
    pub(crate) fn scrub_backup_secrets_if_pending(&self) {
        if !self.secrets_in_keychain_enabled() {
            return;
        }
        let done = self
            .get_setting(BACKUPS_SCRUBBED_KEY)
            .ok()
            .flatten()
            .is_some_and(|v| !v.is_empty());
        if done {
            return;
        }
        match self.scrub_backup_secrets() {
            Ok(r) if !r.failures.is_empty() => {
                log::warn!("旧备份中仍有 {} 个文件含明文密钥", r.failures.len())
            }
            Ok(_) => {}
            Err(e) => log::warn!("清理旧备份中的明文密钥失败: {e}"),
        }
    }

    /// Forget that the scrub ran (keychain mode turned off: the next enable
    /// runs it again).
    pub(crate) fn clear_backup_scrub_marker(&self) {
        if let Err(e) = self.set_setting(BACKUPS_SCRUBBED_KEY, "") {
            log::warn!("重置旧备份清理标记失败: {e}");
        }
    }

    /// Archives with plaintext secrets, for the Doctor. Empty while keychain
    /// mode is off (plaintext is then expected everywhere).
    pub(crate) fn archived_plaintext_secrets(&self) -> Vec<ArchivePlaintext> {
        if !self.secrets_in_keychain_enabled() {
            return Vec::new();
        }
        archived_plaintext_in(&get_app_config_dir())
    }

    /// The subset of `refs` that some archive (backup or migrated config)
    /// still contains: their keychain entries must stay so the archive can be
    /// restored. Files that are not databases are ignored; a query error
    /// counts every reference as held.
    pub(super) fn refs_held_by_archives(&self, refs: &[String]) -> HashSet<String> {
        refs_held_in(&get_app_config_dir(), refs)
    }
}

fn refs_held_in(dir: &Path, refs: &[String]) -> HashSet<String> {
    let mut held = HashSet::new();
    if refs.is_empty() {
        return held;
    }
    let (dbs, migrated) = archive_files(dir);
    for path in &dbs {
        let Ok(conn) = open_read_only(path) else {
            continue;
        };
        for kind in SecretKind::ALL {
            let t = kind.table();
            if !table_exists(&conn, t.table) {
                continue;
            }
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM {} WHERE {} AND instr({}, ?1) > 0)",
                t.table, t.filter, t.json_col
            );
            for r in refs {
                match conn.query_row(&sql, [r], |row| row.get::<_, bool>(0)) {
                    Ok(false) => {}
                    Ok(true) | Err(_) => {
                        held.insert(r.clone());
                    }
                }
            }
        }
    }
    if let Some(path) = migrated {
        match fs::read_to_string(&path) {
            Ok(text) => held.extend(refs.iter().filter(|r| text.contains(r.as_str())).cloned()),
            Err(_) => held.extend(refs.iter().cloned()),
        }
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use crate::services::secret_store::{MemoryStore, SecretStore};
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    struct TestHome {
        _dir: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { _dir: dir, old }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            match self.old.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn provider(id: &str, key: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": key, "ANTHROPIC_BASE_URL": "https://a"}}),
            None,
        )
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

    /// Write the in-memory database to `backups/<name>.db` like a binary backup.
    fn write_backup(db: &Database, name: &str) -> PathBuf {
        let dir = get_app_config_dir().join("backups");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.db"));
        db.copy_database_to(&path).unwrap();
        path
    }

    fn file_contains(path: &Path, needle: &str) -> bool {
        let bytes = fs::read(path).unwrap();
        bytes.windows(needle.len()).any(|w| w == needle.as_bytes())
    }

    #[test]
    #[serial]
    fn scrub_rewrites_backups_and_restoring_them_still_works() {
        let _home = TestHome::new();
        let store = Arc::new(MemoryStore::default());
        let db = Database::memory_with_secret_store(store.clone()).unwrap();
        db.save_provider("claude", &provider("scrub-same", "sk-same-111"))
            .unwrap();
        db.save_provider("claude", &provider("scrub-edit", "sk-old-222"))
            .unwrap();
        db.save_provider("claude", &provider("scrub-gone", "sk-gone-333"))
            .unwrap();
        // Backup taken before keychain mode: plaintext keys.
        let backup = write_backup(&db, "db_backup_20260101_000000");
        let mtime = fs::metadata(&backup).unwrap().modified().unwrap();
        assert!(file_contains(&backup, "sk-old-222"));

        // Keychain mode on, then one key edited and one provider deleted.
        db.migrate_secrets_to_keychain().unwrap();
        let mut edited = provider("scrub-edit", "sk-new-444");
        edited.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://a");
        db.save_provider("claude", &edited).unwrap();
        db.delete_provider("claude", "scrub-gone").unwrap();
        let entries_before = store.len();

        // Doctor sees the plaintext; the scrub removes it.
        let found = db.archived_plaintext_secrets();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].secrets, 3);
        let report = db.scrub_backup_secrets().unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert_eq!((report.files_scrubbed, report.secrets), (1, 3));
        assert!(db.archived_plaintext_secrets().is_empty());
        for key in ["sk-same-111", "sk-old-222", "sk-gone-333"] {
            assert!(!file_contains(&backup, key), "{key} still in backup");
        }
        assert!(!tmp_path(&backup).exists());
        assert_eq!(fs::metadata(&backup).unwrap().modified().unwrap(), mtime);
        // Same value → the live entry is shared; different / missing → backup-scoped.
        assert!(file_contains(
            &backup,
            "secret://provider/claude/scrub-same/env/ANTHROPIC_AUTH_TOKEN"
        ));
        assert!(file_contains(
            &backup,
            "secret://backup/db_backup_20260101_000000/provider/claude/scrub-edit/env/ANTHROPIC_AUTH_TOKEN"
        ));
        assert_eq!(store.len(), entries_before + 2);
        // The current entry was not touched.
        assert_eq!(token(&db, "scrub-edit"), "sk-new-444");
        assert!(db
            .get_setting(BACKUPS_SCRUBBED_KEY)
            .unwrap()
            .is_some_and(|v| !v.is_empty()));

        // Idempotent: nothing left to do, file untouched.
        let bytes = fs::read(&backup).unwrap();
        let again = db.scrub_backup_secrets().unwrap();
        assert_eq!((again.files_scrubbed, again.secrets), (0, 0));
        assert_eq!(fs::read(&backup).unwrap(), bytes);

        // Turning keychain mode off must not delete entries the backup uses.
        db.restore_secrets_from_keychain().unwrap();
        assert!(store
            .get("secret://provider/claude/scrub-same/env/ANTHROPIC_AUTH_TOKEN")
            .unwrap()
            .is_some());
        db.migrate_secrets_to_keychain().unwrap();

        // Restoring the scrubbed backup gives working providers with the old keys.
        db.secrets.clear_cache();
        db.restore_from_backup("db_backup_20260101_000000.db")
            .unwrap();
        assert_eq!(token(&db, "scrub-same"), "sk-same-111");
        assert_eq!(token(&db, "scrub-edit"), "sk-old-222");
        assert_eq!(token(&db, "scrub-gone"), "sk-gone-333");
    }

    #[test]
    #[serial]
    fn scrub_handles_migrated_config_and_does_nothing_when_keychain_is_off() {
        let _home = TestHome::new();
        let store = Arc::new(MemoryStore::default());
        let db = Database::memory_with_secret_store(store.clone()).unwrap();
        let dir = get_app_config_dir();
        fs::create_dir_all(&dir).unwrap();
        let migrated = dir.join(MIGRATED_CONFIG);
        let doc = json!({
            "version": 2,
            "claude": {"providers": {"legacy-p": {"id": "legacy-p", "name": "L",
                "settingsConfig": {"env": {"ANTHROPIC_AUTH_TOKEN": "sk-legacy-555"}}}},
                "current": "legacy-p"},
            "mcp": {"claude": {"servers": {"gh": {"server": {"env": {"GITHUB_TOKEN": "ghp-666"}}}}}},
            "prompts": {"claude": {"prompts": {"p": {"content": "keep: me\napi_key: not-touched\n"}}}}
        });
        fs::write(&migrated, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
        // A file in backups/ that is not a database cannot be restored: skipped.
        fs::create_dir_all(dir.join("backups")).unwrap();
        fs::write(dir.join("backups").join("garbage.db"), b"not a database").unwrap();

        // Keychain off: refused, nothing changes, Doctor stays quiet.
        assert!(db.scrub_backup_secrets().is_err());
        db.scrub_backup_secrets_if_pending();
        assert!(db.archived_plaintext_secrets().is_empty());
        assert!(file_contains(&migrated, "sk-legacy-555"));

        db.migrate_secrets_to_keychain().unwrap();
        assert_eq!(db.archived_plaintext_secrets().len(), 1);
        db.scrub_backup_secrets_if_pending();
        assert!(!file_contains(&migrated, "sk-legacy-555"));
        assert!(!file_contains(&migrated, "ghp-666"));
        assert!(file_contains(&migrated, "api_key: not-touched"));
        let text = fs::read_to_string(&migrated).unwrap();
        let parsed: Value = serde_json::from_str(&text).unwrap();
        let r = parsed["claude"]["providers"]["legacy-p"]["settingsConfig"]["env"]
            ["ANTHROPIC_AUTH_TOKEN"]
            .as_str()
            .unwrap();
        assert_eq!(
            r,
            "secret://backup/config.json.migrated/provider/claude/legacy-p/env/ANTHROPIC_AUTH_TOKEN"
        );
        assert_eq!(store.get(r).unwrap().as_deref(), Some("sk-legacy-555"));
        // The run completed (the non-database file is left alone).
        assert!(db
            .get_setting(BACKUPS_SCRUBBED_KEY)
            .unwrap()
            .is_some_and(|v| !v.is_empty()));
        assert_eq!(
            fs::read(dir.join("backups").join("garbage.db")).unwrap(),
            b"not a database"
        );
        // References held by the archive are reported as such.
        let held = refs_held_in(&dir, &[r.to_string(), "secret://mcp/none/x".to_string()]);
        assert_eq!(held.len(), 1);
    }

    #[test]
    #[serial]
    fn backup_scoped_names_never_overwrite_a_different_value() {
        let _home = TestHome::new();
        let store = Arc::new(MemoryStore::default());
        let db = Database::memory_with_secret_store(store.clone()).unwrap();
        db.save_provider("claude", &provider("scrub-x", "sk-a"))
            .unwrap();
        let backup = write_backup(&db, "pinned");
        db.migrate_secrets_to_keychain().unwrap();
        // Someone else's entry already sits at the first backup-scoped name.
        let taken = "secret://backup/pinned/provider/claude/scrub-x/env/ANTHROPIC_AUTH_TOKEN";
        store.set(taken, "unrelated").unwrap();
        let live = "secret://provider/claude/scrub-x/env/ANTHROPIC_AUTH_TOKEN";
        store.set(live, "sk-b").unwrap();
        db.secrets.clear_cache();
        let report = db.scrub_backup_secrets().unwrap();
        assert_eq!(report.secrets, 1);
        assert_eq!(store.get(taken).unwrap().as_deref(), Some("unrelated"));
        assert_eq!(store.get(live).unwrap().as_deref(), Some("sk-b"));
        let second = "secret://backup/pinned~2/provider/claude/scrub-x/env/ANTHROPIC_AUTH_TOKEN";
        assert_eq!(store.get(second).unwrap().as_deref(), Some("sk-a"));
        assert!(file_contains(&backup, second));
    }

    #[test]
    #[serial]
    fn large_values_in_backups_are_scrubbed_into_the_encrypted_file() {
        use crate::services::secret_backends::{FallbackStore, FileStore};
        let _home = TestHome::new();
        let dir = get_app_config_dir();
        fs::create_dir_all(&dir).unwrap();
        let keychain = Arc::new(MemoryStore::default());
        let store = Arc::new(FallbackStore::new(keychain.clone(), FileStore::new(&dir)));
        let db = Database::memory_with_secret_store(store.clone()).unwrap();
        let big = format!("sk-pem-{}", "P".repeat(4000));
        db.save_provider("claude", &provider("scrub-big", &big))
            .unwrap();
        let backup = write_backup(&db, "db_backup_big");
        assert!(file_contains(&backup, "sk-pem-"));

        db.migrate_secrets_to_keychain().unwrap();
        // The live value went to the file, not the keychain.
        assert_eq!(keychain.len(), 0);
        let report = db.scrub_backup_secrets().unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert_eq!(report.secrets, 1);
        assert!(!file_contains(&backup, "sk-pem-"));
        // Same value → the backup shares the live reference.
        assert!(file_contains(
            &backup,
            "secret://provider/claude/scrub-big/env/ANTHROPIC_AUTH_TOKEN"
        ));

        // Deleting the provider keeps the entry the backup still needs.
        db.delete_provider("claude", "scrub-big").unwrap();
        let live = "secret://provider/claude/scrub-big/env/ANTHROPIC_AUTH_TOKEN";
        assert_eq!(store.get(live).unwrap().as_deref(), Some(big.as_str()));

        // Restoring the scrubbed backup resolves the large value.
        db.secrets.clear_cache();
        db.restore_from_backup("db_backup_big.db").unwrap();
        assert_eq!(token(&db, "scrub-big"), big);
    }
}
