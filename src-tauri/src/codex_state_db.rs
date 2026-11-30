//! Locating Codex's per-thread state SQLite databases.
//!
//! Codex stores thread metadata in `state_5.sqlite`, normally inside the Codex
//! config dir (`CODEX_HOME` / `~/.codex`). The SQLite location can be moved with
//! the `sqlite_home` key in `config.toml` or the `CODEX_SQLITE_HOME` env var;
//! when set, a second DB lives there. Both history migration and the session
//! list's title lookup need the same resolution, so it lives here once.

use std::path::{Path, PathBuf};

use toml_edit::DocumentMut;

use crate::config::get_home_dir;

/// Filename of Codex's per-thread state database. Codex bumps the version
/// number across releases; update this single source of truth when a new state
/// DB version ships.
pub(crate) const CODEX_STATE_DB_FILENAME: &str = "state_5.sqlite";

/// Env var that overrides the Codex SQLite state directory.
const CODEX_SQLITE_HOME_ENV: &str = "CODEX_SQLITE_HOME";

/// Resolve every candidate `state_5.sqlite` path: the config-dir DB plus, when
/// Codex is configured to keep its SQLite state elsewhere, that DB too.
///
/// `config_dir` is the Codex config dir (`~/.codex`); `config_text` is the raw
/// `config.toml` contents, used to detect a `sqlite_home` override.
pub(crate) fn codex_state_db_paths(config_dir: &Path, config_text: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    push_unique_path(&mut paths, state_db_in(config_dir));
    // Codex lets SQLite state move away from CODEX_HOME; config takes precedence.
    if let Some(sqlite_home) = sqlite_home_from_codex_config(config_text) {
        push_unique_path(&mut paths, state_db_in(&sqlite_home));
    } else if let Some(sqlite_home) = sqlite_home_from_env() {
        push_unique_path(&mut paths, state_db_in(&sqlite_home));
    }
    paths
}

/// The state DB inside `dir`: the highest existing `state_<N>.sqlite`, so a
/// newer Codex release that bumps the schema version keeps working; falls back
/// to [`CODEX_STATE_DB_FILENAME`] when none exists yet.
pub(crate) fn state_db_in(dir: &Path) -> PathBuf {
    let newest = std::fs::read_dir(dir).ok().and_then(|entries| {
        entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let version = name
                    .to_str()?
                    .strip_prefix("state_")?
                    .strip_suffix(".sqlite")?
                    .parse::<u32>()
                    .ok()?;
                Some((version, entry.path()))
            })
            .max_by_key(|(version, _)| *version)
    });
    newest
        .map(|(_, path)| path)
        .unwrap_or_else(|| dir.join(CODEX_STATE_DB_FILENAME))
}

/// `state_<N>.sqlite` versions whose `threads` schema cc-switch has verified
/// (CCS-520). A newer Codex may change the table; writes to an unknown
/// version are skipped with a warning instead of guessing. Reads (session
/// titles) are unaffected.
pub(crate) const KNOWN_STATE_DB_VERSIONS: &[u32] = &[5];

/// Parses `N` out of a `state_<N>.sqlite` file name.
pub(crate) fn state_db_version(path: &Path) -> Option<u32> {
    path.file_name()?
        .to_str()?
        .strip_prefix("state_")?
        .strip_suffix(".sqlite")?
        .parse::<u32>()
        .ok()
}

/// Result of [`check_state_db_writable`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StateDbWriteCheck {
    /// Version known and `threads` has every required column.
    Writable,
    /// No `threads` table (fresh / empty DB): nothing to write, not a problem.
    NoThreadsTable,
    /// Must not be written; the message is a warning for the caller's report.
    Refused(String),
}

/// Checks that a Codex state DB may be written by cc-switch: its version is
/// known and `threads` has every column in `required_columns` (CCS-520).
pub(crate) fn check_state_db_writable(
    path: &Path,
    conn: &rusqlite::Connection,
    required_columns: &[&str],
) -> StateDbWriteCheck {
    match state_db_version(path) {
        Some(version) if KNOWN_STATE_DB_VERSIONS.contains(&version) => {}
        Some(version) => {
            return StateDbWriteCheck::Refused(format!(
                "codex_state_db_unknown_version:{version}:{}",
                path.display()
            ));
        }
        None => {
            return StateDbWriteCheck::Refused(format!(
                "codex_state_db_unrecognized_name:{}",
                path.display()
            ));
        }
    }

    let columns = match threads_columns(conn) {
        Ok(columns) => columns,
        Err(e) => {
            return StateDbWriteCheck::Refused(format!(
                "codex_state_db_schema_unreadable:{}:{e}",
                path.display()
            ));
        }
    };
    if columns.is_empty() {
        return StateDbWriteCheck::NoThreadsTable;
    }
    let missing: Vec<&str> = required_columns
        .iter()
        .copied()
        .filter(|col| !columns.iter().any(|c| c == col))
        .collect();
    if !missing.is_empty() {
        return StateDbWriteCheck::Refused(format!(
            "codex_state_db_schema_mismatch:{}:missing columns {}",
            path.display(),
            missing.join(",")
        ));
    }
    StateDbWriteCheck::Writable
}

fn threads_columns(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare("PRAGMA table_info(threads)")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    rows.collect()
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

    #[test]
    fn picks_newest_state_db_version() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            state_db_in(dir.path()),
            dir.path().join(CODEX_STATE_DB_FILENAME)
        );
        std::fs::write(dir.path().join("state_5.sqlite"), b"").unwrap();
        std::fs::write(dir.path().join("state_12.sqlite"), b"").unwrap();
        std::fs::write(dir.path().join("state_x.sqlite"), b"").unwrap();
        assert_eq!(state_db_in(dir.path()), dir.path().join("state_12.sqlite"));
    }
}
