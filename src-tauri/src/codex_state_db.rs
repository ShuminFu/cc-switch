//! Locating Codex's per-thread state SQLite databases.
//!
//! Codex stores thread metadata in `state_<n>.sqlite` (`state_5.sqlite` when
//! this was written), normally inside the Codex config dir (`CODEX_HOME` /
//! `~/.codex`). The SQLite location can be moved with the `sqlite_home` key in
//! `config.toml` or the `CODEX_SQLITE_HOME` env var; when set, a second DB lives
//! there. Both history migration and the session list's title lookup need the
//! same resolution, so it lives here once.
//!
//! Codex bumps `<n>` across releases, so each directory is scanned for the
//! newest version whose schema cc-switch knows (CCS-258).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use rusqlite::{Connection, OpenFlags};
use toml_edit::DocumentMut;

use crate::config::get_home_dir;
use crate::database::Database;

/// The state DB version this build was written against.
const KNOWN_CODEX_STATE_DB_VERSION: u32 = 5;

/// Filename of the known state DB version; used when a directory has no
/// `state_<n>.sqlite` at all.
pub(crate) const CODEX_STATE_DB_FILENAME: &str = "state_5.sqlite";

/// Env var that overrides the Codex SQLite state directory.
const CODEX_SQLITE_HOME_ENV: &str = "CODEX_SQLITE_HOME";

/// Resolve the state DB of every candidate directory: the config dir plus,
/// when Codex is configured to keep its SQLite state elsewhere, that directory
/// too. Each directory contributes the newest `state_<n>.sqlite` with the
/// schema cc-switch reads (a `threads` table with `model_provider`); failing
/// that, its newest state DB; failing that, `state_5.sqlite`, which may not exist.
///
/// `config_dir` is the Codex config dir (`~/.codex`); `config_text` is the raw
/// `config.toml` contents, used to detect a `sqlite_home` override.
pub(crate) fn codex_state_db_paths(config_dir: &Path, config_text: &str) -> Vec<PathBuf> {
    candidate_dirs(config_dir, config_text)
        .iter()
        .map(|dir| scan_state_dbs(dir).0)
        .collect()
}

/// State DBs whose schema cc-switch does not know, newer than every one it
/// does in their directory: Codex has probably moved to them, so a migration
/// that skipped them is not complete (CCS-258).
pub(crate) fn codex_state_dbs_with_unknown_schema(
    config_dir: &Path,
    config_text: &str,
) -> Vec<PathBuf> {
    candidate_dirs(config_dir, config_text)
        .iter()
        .flat_map(|dir| scan_state_dbs(dir).1)
        .collect()
}

fn candidate_dirs(config_dir: &Path, config_text: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    push_unique_path(&mut dirs, config_dir.to_path_buf());
    // Codex lets SQLite state move away from CODEX_HOME; config takes precedence.
    if let Some(sqlite_home) = sqlite_home_from_codex_config(config_text) {
        push_unique_path(&mut dirs, sqlite_home);
    } else if let Some(sqlite_home) = sqlite_home_from_env() {
        push_unique_path(&mut dirs, sqlite_home);
    }
    dirs
}

/// `state_<n>.sqlite` -> `n`.
fn state_db_version(file_name: &str) -> Option<u32> {
    let digits = file_name.strip_prefix("state_")?.strip_suffix(".sqlite")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Whether the DB has the `threads.model_provider` column the history
/// migrations rewrite. An unreadable DB counts as not having it.
fn has_known_schema(path: &Path) -> bool {
    let Ok(conn) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return false;
    };
    Database::table_exists(&conn, "threads").unwrap_or(false)
        && Database::has_column(&conn, "threads", "model_provider").unwrap_or(false)
}

/// The DB to use in `dir` (see [`codex_state_db_paths`]) and the newer state
/// DBs there whose schema is unknown. Empty files are skipped: SQLite reads a
/// 0-byte file as an empty database, so it holds no threads to migrate.
fn scan_state_dbs(dir: &Path) -> (PathBuf, Vec<PathBuf>) {
    let mut found: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let version = state_db_version(entry.file_name().to_str()?)?;
            // Read from the file, not the directory listing: on Windows the
            // listing's size can be stale (0) while Codex holds the file open.
            // Like the listing, it does not follow symlinks.
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path).ok()?;
            (meta.is_file() && meta.len() > 0).then_some((version, path))
        })
        .collect();
    // Newest first.
    found.sort_by_key(|(version, _)| std::cmp::Reverse(*version));

    let mut unknown = Vec::new();
    for (version, path) in &found {
        if has_known_schema(path) {
            log_version_in_use(*version, path);
            return (path.clone(), unknown);
        }
        unknown.push(path.clone());
    }
    if let Some(path) = unknown.first() {
        static WARNED: AtomicBool = AtomicBool::new(false);
        if !WARNED.swap(true, Ordering::Relaxed) {
            log::warn!(
                "No Codex state DB in {} has threads.model_provider; CC Switch does \
                 not know the schema of {}",
                dir.display(),
                path.display()
            );
        }
        return (path.clone(), unknown);
    }
    (dir.join(CODEX_STATE_DB_FILENAME), unknown)
}

/// Log once per version when Codex uses a state DB version other than the
/// one this build was written against.
fn log_version_in_use(version: u32, path: &Path) {
    static LOGGED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    if version == KNOWN_CODEX_STATE_DB_VERSION {
        return;
    }
    let mut logged = LOGGED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !logged.contains(&version) {
        logged.push(version);
        log::info!(
            "Using Codex state DB {} (version {version}; this build knows version \
             {KNOWN_CODEX_STATE_DB_VERSION})",
            path.display()
        );
    }
}

fn push_unique_path(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.contains(&path) {
        paths.push(path);
    }
}

fn sqlite_home_from_codex_config(config_text: &str) -> Option<PathBuf> {
    let doc = config_text.parse::<DocumentMut>().ok()?;
    let raw = doc.get("sqlite_home")?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    Some(resolve_user_path(raw))
}

fn sqlite_home_from_env() -> Option<PathBuf> {
    let raw = std::env::var(CODEX_SQLITE_HOME_ENV).ok()?;
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    Some(resolve_user_path(raw))
}

fn resolve_user_path(raw: &str) -> PathBuf {
    if raw == "~" {
        return get_home_dir();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return get_home_dir().join(rest);
    }
    if let Some(rest) = raw.strip_prefix("~\\") {
        return get_home_dir().join(rest);
    }
    PathBuf::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn includes_config_sqlite_home() {
        let temp = tempdir().expect("tempdir");
        let sqlite_home = temp.path().join("sqlite-home");
        // 用 TOML 字面量字符串(单引号)承载路径：Windows 路径含反斜杠，basic string(双引号)
        // 会把 `\U`/`\s` 等当作非法转义导致解析失败。
        let config_text = format!("sqlite_home = '{}'\n", sqlite_home.display());

        let paths = codex_state_db_paths(temp.path(), &config_text);

        assert_eq!(
            paths,
            vec![
                temp.path().join(CODEX_STATE_DB_FILENAME),
                sqlite_home.join(CODEX_STATE_DB_FILENAME),
            ]
        );
    }

    fn state_db(dir: &Path, name: &str, threads: &str) -> PathBuf {
        let path = dir.join(name);
        Connection::open(&path)
            .unwrap()
            .execute_batch(&format!("CREATE TABLE threads ({threads});"))
            .unwrap();
        path
    }

    const KNOWN: &str = "id TEXT PRIMARY KEY, model_provider TEXT NOT NULL";
    const CHANGED: &str = "id TEXT PRIMARY KEY, provider_id TEXT NOT NULL";

    #[test]
    fn a_newer_state_db_alone_is_found() {
        let temp = tempdir().expect("tempdir");
        let state_6 = state_db(temp.path(), "state_6.sqlite", KNOWN);

        let paths = codex_state_db_paths(temp.path(), "");

        assert_eq!(paths.first(), Some(&state_6));
        assert!(codex_state_dbs_with_unknown_schema(temp.path(), "").is_empty());
    }

    #[test]
    fn the_newest_state_db_with_the_known_schema_is_used() {
        let temp = tempdir().expect("tempdir");
        state_db(temp.path(), "state_5.sqlite", KNOWN);
        let state_6 = state_db(temp.path(), "state_6.sqlite", KNOWN);
        std::fs::write(temp.path().join("state_6.sqlite-wal"), "").unwrap();
        std::fs::write(temp.path().join("state_x.sqlite"), "").unwrap();

        assert_eq!(
            codex_state_db_paths(temp.path(), "").first(),
            Some(&state_6)
        );

        // A newer DB whose schema changed is not used, and is reported.
        let state_7 = state_db(temp.path(), "state_7.sqlite", CHANGED);
        assert_eq!(
            codex_state_db_paths(temp.path(), "").first(),
            Some(&state_6)
        );
        assert_eq!(
            codex_state_dbs_with_unknown_schema(temp.path(), ""),
            vec![state_7]
        );
    }

    /// CCS-258 follow-up: an empty newer file is not a Codex database.
    #[test]
    fn empty_state_db_files_are_ignored() {
        let temp = tempdir().expect("tempdir");
        let state_6 = state_db(temp.path(), "state_6.sqlite", KNOWN);
        std::fs::write(temp.path().join("state_7.sqlite"), "").unwrap();

        assert_eq!(
            codex_state_db_paths(temp.path(), "").first(),
            Some(&state_6)
        );
        assert!(codex_state_dbs_with_unknown_schema(temp.path(), "").is_empty());

        // Alone, it is not used either.
        std::fs::remove_file(&state_6).unwrap();
        assert_eq!(
            codex_state_db_paths(temp.path(), "").first(),
            Some(&temp.path().join(CODEX_STATE_DB_FILENAME))
        );
        assert!(codex_state_dbs_with_unknown_schema(temp.path(), "").is_empty());
    }

    /// A symlink named like a state DB is not followed (CCS-258 follow-up).
    #[cfg(unix)]
    #[test]
    fn state_db_symlinks_are_not_followed() {
        let temp = tempdir().expect("tempdir");
        let state_6 = state_db(temp.path(), "state_6.sqlite", KNOWN);
        std::os::unix::fs::symlink(&state_6, temp.path().join("state_9.sqlite")).unwrap();

        assert_eq!(
            codex_state_db_paths(temp.path(), "").first(),
            Some(&state_6)
        );
        assert!(codex_state_dbs_with_unknown_schema(temp.path(), "").is_empty());
    }

    #[test]
    fn state_dbs_without_the_known_schema_are_reported() {
        let temp = tempdir().expect("tempdir");
        let state_6 = state_db(temp.path(), "state_6.sqlite", CHANGED);

        assert_eq!(
            codex_state_db_paths(temp.path(), "").first(),
            Some(&state_6)
        );
        assert_eq!(
            codex_state_dbs_with_unknown_schema(temp.path(), ""),
            vec![state_6]
        );
    }
}
