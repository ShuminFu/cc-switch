//! Session trash (CCS-722): deleting a session moves it to an app trash
//! that keeps it for [`RETENTION_DAYS`] days and can restore it.
//!
//! Layout: `<config>/session-trash/<entry id>/entry.json` plus
//! `files/<n>` — a copy of every path the provider's delete removes
//! ([`SessionProvider::trash_paths`]). The copy is made *before* the
//! provider's own (validated) delete runs; when that delete fails the trash
//! entry is dropped again, so the trash never holds a session that still
//! exists.
//!
//! Sessions stored as rows in a CLI's SQLite database (`sqlite:` sources of
//! OpenCode / Hermes) are moved out as rows: every row the delete removes
//! is copied to `rows.json` in the same transaction that deletes it, and
//! restoring re-inserts exactly those rows ([`super::sqlite_rows`]). A
//! JSON transcript is kept next to them for reference. Entries trashed
//! before this existed have no rows and stay not restorable.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::provider::SessionProvider;

/// Days a trashed session is kept.
pub const RETENTION_DAYS: i64 = 30;
const ENTRY_FILE: &str = "entry.json";
const FILES_DIR: &str = "files";
const TRANSCRIPT_FILE: &str = "transcript.json";
const ROWS_FILE: &str = "rows.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TrashItem {
    /// Absolute original path.
    pub original: String,
    /// Path inside the entry's `files/` directory.
    pub stored: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SessionTrashEntry"))]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    pub id: String,
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub project_dir: Option<String>,
    /// Unix ms.
    pub deleted_at: i64,
    /// Unix ms; the entry is purged after this.
    pub expires_at: i64,
    pub restorable: bool,
    #[serde(default)]
    pub items: Vec<TrashItem>,
}

/// Optional display data recorded with a trashed session.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashMeta {
    pub title: Option<String>,
    pub project_dir: Option<String>,
}

pub fn trash_dir() -> PathBuf {
    crate::config::get_app_config_dir().join("session-trash")
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn copy_recursive(from: &Path, to: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(from)?;
    if meta.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_recursive(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if meta.is_file() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(from, to)?;
    }
    // Symlinks are skipped: they never point at session data we own.
    Ok(())
}

fn write_entry(dir: &Path, entry: &TrashEntry) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(entry).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(ENTRY_FILE), bytes).map_err(|e| e.to_string())
}

fn read_entry(dir: &Path) -> Option<TrashEntry> {
    let bytes = std::fs::read(dir.join(ENTRY_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn new_entry_dir(base: &Path) -> Result<(String, PathBuf), String> {
    crate::database::private_fs::create_private_dir_all(base).map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let dir = base.join(&id);
    std::fs::create_dir_all(dir.join(FILES_DIR)).map_err(|e| e.to_string())?;
    Ok((id, dir))
}

/// Move a session to the trash under `base`, then let `delete` remove the
/// originals. `paths` are the files/directories `delete` removes.
pub(crate) fn trash_with(
    base: &Path,
    provider_id: &str,
    session_id: &str,
    source_path: &str,
    meta: &TrashMeta,
    paths: &[PathBuf],
    delete: impl FnOnce() -> Result<bool, String>,
) -> Result<TrashEntry, String> {
    let (id, dir) = new_entry_dir(base)?;
    let mut items = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        if !path.exists() {
            continue;
        }
        let stored = format!("{FILES_DIR}/{index}");
        if let Err(e) = copy_recursive(path, &dir.join(&stored)) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("Failed to copy {} to trash: {e}", path.display()));
        }
        items.push(TrashItem {
            original: path.display().to_string(),
            stored,
            is_dir: path.is_dir(),
        });
    }
    let deleted_at = now_ms();
    let entry = TrashEntry {
        id,
        provider_id: provider_id.to_string(),
        session_id: session_id.to_string(),
        source_path: source_path.to_string(),
        title: meta.title.clone(),
        project_dir: meta.project_dir.clone(),
        deleted_at,
        expires_at: deleted_at + RETENTION_DAYS * 24 * 60 * 60 * 1000,
        restorable: !items.is_empty(),
        items,
    };
    write_entry(&dir, &entry)?;
    match delete() {
        Ok(true) => Ok(entry),
        Ok(false) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err("Session was not deleted".to_string())
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

/// Trash a session of `provider` (validated like a delete).
pub fn trash_session(
    provider: &dyn SessionProvider,
    session_id: &str,
    source_path: &str,
    meta: &TrashMeta,
) -> Result<TrashEntry, String> {
    let base = trash_dir();
    purge_expired_in(&base, now_ms());
    let filled;
    let meta = if meta.title.is_none() {
        filled = TrashMeta {
            title: first_user_message(provider, source_path),
            project_dir: meta.project_dir.clone(),
        };
        &filled
    } else {
        meta
    };

    if source_path.starts_with("sqlite:") {
        let store = provider
            .virtual_session_store(session_id, source_path)
            .unwrap_or_else(|| Err(format!("Unsupported session source: {source_path}")))?;
        let transcript = provider.load_messages(source_path).unwrap_or_default();
        return trash_rows_with(
            &base,
            provider.id(),
            session_id,
            source_path,
            meta,
            &transcript,
            &store,
        );
    }

    let (root, source) = super::validated_root_and_source(provider, Path::new(source_path))?;
    let paths = provider.trash_paths(&root, &source, session_id);
    trash_with(
        &base,
        provider.id(),
        session_id,
        source_path,
        meta,
        &paths,
        || provider.delete_session(&root, &source, session_id),
    )
}

/// Move a SQLite-backed session's rows into a trash entry under `base`.
/// The rows are deleted in the transaction that copied them, and only
/// after the entry (rows included) is written.
pub(crate) fn trash_rows_with(
    base: &Path,
    provider_id: &str,
    session_id: &str,
    source_path: &str,
    meta: &TrashMeta,
    transcript: &[super::SessionMessage],
    store: &super::sqlite_rows::SqliteSessionStore,
) -> Result<TrashEntry, String> {
    let (id, dir) = new_entry_dir(base)?;
    let deleted_at = now_ms();
    let entry = TrashEntry {
        id,
        provider_id: provider_id.to_string(),
        session_id: session_id.to_string(),
        source_path: source_path.to_string(),
        title: meta.title.clone(),
        project_dir: meta.project_dir.clone(),
        deleted_at,
        expires_at: deleted_at + RETENTION_DAYS * 24 * 60 * 60 * 1000,
        restorable: true,
        items: Vec::new(),
    };
    let taken = super::sqlite_rows::take_session(store, session_id, |rows| {
        let json = serde_json::to_vec(rows).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(ROWS_FILE), json).map_err(|e| e.to_string())?;
        let transcript = serde_json::to_vec_pretty(transcript).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(TRANSCRIPT_FILE), transcript).map_err(|e| e.to_string())?;
        write_entry(&dir, &entry)
    });
    match taken {
        Ok(Some(_)) => Ok(entry),
        Ok(None) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err("Session was not deleted".to_string())
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

/// Display title for the trash list: the first user message, shortened.
fn first_user_message(provider: &dyn SessionProvider, source_path: &str) -> Option<String> {
    let messages = provider.load_messages(source_path).ok()?;
    let text = messages.iter().find(|m| m.role == "user")?.content.trim();
    let mut title: String = text.chars().take(80).collect();
    if text.chars().count() > 80 {
        title.push('…');
    }
    (!title.is_empty()).then(|| super::mask::mask_secrets(&title).into_owned())
}

fn entries_in(base: &Path) -> Vec<(PathBuf, TrashEntry)> {
    let Ok(read) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    read.filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter_map(|p| read_entry(&p).map(|entry| (p, entry)))
        .collect()
}

/// Remove entries past their expiry; returns how many were purged.
pub(crate) fn purge_expired_in(base: &Path, now: i64) -> usize {
    let mut purged = 0;
    for (dir, entry) in entries_in(base) {
        if entry.expires_at <= now && std::fs::remove_dir_all(&dir).is_ok() {
            purged += 1;
        }
    }
    purged
}

pub(crate) fn list_in(base: &Path, now: i64) -> Vec<TrashEntry> {
    purge_expired_in(base, now);
    let mut entries: Vec<TrashEntry> = entries_in(base).into_iter().map(|(_, e)| e).collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.deleted_at));
    entries
}

pub fn list() -> Vec<TrashEntry> {
    list_in(&trash_dir(), now_ms())
}

fn entry_dir(base: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("Invalid trash entry id: {id}"));
    }
    let dir = base.join(id);
    if !dir.join(ENTRY_FILE).is_file() {
        return Err(format!("Trash entry not found: {id}"));
    }
    Ok(dir)
}

/// Put a trashed session back where it was. Refuses to overwrite anything.
pub(crate) fn restore_in(base: &Path, id: &str) -> Result<TrashEntry, String> {
    let dir = entry_dir(base, id)?;
    let entry = read_entry(&dir).ok_or_else(|| format!("Trash entry is unreadable: {id}"))?;
    if !entry.restorable {
        return Err("This session was stored in a database and cannot be restored".to_string());
    }
    if entry.source_path.starts_with("sqlite:") {
        // The store is validated again: the rows only ever go back into the
        // provider's own database.
        let store = super::provider::provider(&entry.provider_id)?
            .virtual_session_store(&entry.session_id, &entry.source_path)
            .unwrap_or_else(|| Err("Unsupported session source".to_string()))?;
        restore_rows_in(&dir, &entry, &store)?;
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(entry);
    }
    // Restored files must go back below the provider's own roots.
    let roots: Vec<PathBuf> = super::provider::provider(&entry.provider_id)
        .map(|p| p.roots())
        .unwrap_or_default();
    for item in &entry.items {
        let original = Path::new(&item.original);
        if original.exists() {
            return Err(format!(
                "Cannot restore: {} already exists",
                original.display()
            ));
        }
        if !roots.is_empty() && !roots.iter().any(|root| original.starts_with(root)) {
            return Err(format!(
                "Cannot restore outside the session directories: {}",
                original.display()
            ));
        }
        if !item.stored.starts_with(FILES_DIR) || item.stored.contains("..") {
            return Err("Corrupted trash entry".to_string());
        }
    }
    for item in &entry.items {
        let from = dir.join(&item.stored);
        let to = Path::new(&item.original);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if std::fs::rename(&from, to).is_err() {
            copy_recursive(&from, to)
                .map_err(|e| format!("Failed to restore {}: {e}", to.display()))?;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(entry)
}

fn restore_rows_in(
    dir: &Path,
    entry: &TrashEntry,
    store: &super::sqlite_rows::SqliteSessionStore,
) -> Result<(), String> {
    let bytes = std::fs::read(dir.join(ROWS_FILE))
        .map_err(|_| "This session was stored in a database and cannot be restored".to_string())?;
    let rows: super::sqlite_rows::SessionRows =
        serde_json::from_slice(&bytes).map_err(|_| "Corrupted trash entry".to_string())?;
    if rows.session_id != entry.session_id {
        return Err("Corrupted trash entry".to_string());
    }
    super::sqlite_rows::restore_session(store, &rows)
}

pub fn restore(id: &str) -> Result<TrashEntry, String> {
    restore_in(&trash_dir(), id)
}

/// Permanently delete one entry (`Some(id)`) or the whole trash (`None`).
pub(crate) fn purge_in(base: &Path, id: Option<&str>) -> Result<usize, String> {
    match id {
        Some(id) => {
            let dir = entry_dir(base, id)?;
            std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
            Ok(1)
        }
        None => {
            let mut purged = 0;
            for (dir, _) in entries_in(base) {
                if std::fs::remove_dir_all(&dir).is_ok() {
                    purged += 1;
                }
            }
            Ok(purged)
        }
    }
}

pub fn purge(id: Option<&str>) -> Result<usize, String> {
    purge_in(&trash_dir(), id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn claude_session(dir: &Path) -> PathBuf {
        let path = dir.join("abc123-session.jsonl");
        let sidecar = dir.join("abc123-session").join("subagents");
        std::fs::create_dir_all(&sidecar).unwrap();
        std::fs::write(sidecar.join("agent-1.jsonl"), "{}").unwrap();
        std::fs::write(
            &path,
            concat!(
                "{\"sessionId\":\"session-123\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"message\":{\"role\":\"user\",\"content\":\"hello\"},\"timestamp\":\"2026-03-06T10:01:00Z\"}\n"
            ),
        )
        .unwrap();
        path
    }

    #[test]
    fn deleted_session_is_restorable() {
        let root = tempdir().unwrap();
        let trash = tempdir().unwrap();
        let path = claude_session(root.path());
        let provider = super::super::provider::provider("claude").unwrap();
        let paths = provider.trash_paths(root.path(), &path, "session-123");
        let entry = trash_with(
            trash.path(),
            "claude",
            "session-123",
            &path.display().to_string(),
            &TrashMeta {
                title: Some("hello".into()),
                project_dir: None,
            },
            &paths,
            || provider.delete_session(root.path(), &path, "session-123"),
        )
        .unwrap();
        assert!(!path.exists(), "deleted from the CLI directory");
        assert!(!root.path().join("abc123-session").exists());
        assert!(entry.restorable);

        let listed = list_in(trash.path(), now_ms());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title.as_deref(), Some("hello"));

        // Restore checks roots only for registered providers' real roots;
        // use the generic entry path with no root restriction by editing it.
        let dir = trash.path().join(&entry.id);
        let mut stored = read_entry(&dir).unwrap();
        stored.provider_id = "unknown-test-provider".into();
        write_entry(&dir, &stored).unwrap();

        restore_in(trash.path(), &entry.id).unwrap();
        assert!(path.exists());
        assert!(root
            .path()
            .join("abc123-session/subagents/agent-1.jsonl")
            .exists());
        let messages = super::super::providers::claude::load_messages(&path).unwrap();
        assert_eq!(messages.len(), 1);
        assert!(list_in(trash.path(), now_ms()).is_empty());
    }

    /// SQLite-backed sessions (Hermes `state.db`) go to the trash as rows
    /// and come back unchanged; the other session is never touched.
    #[test]
    #[serial_test::serial]
    fn sqlite_session_is_trashed_as_rows_and_restored() {
        let home = tempdir().unwrap();
        let hermes = tempdir().unwrap();
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        let old_hermes = std::env::var_os("HERMES_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        std::env::set_var("HERMES_HOME", hermes.path());
        let db_path = hermes.path().join("state.db");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT, started_at REAL);
             CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT NOT NULL, role TEXT, content TEXT, timestamp REAL);
             INSERT INTO sessions VALUES ('s1', 'One', 1.0), ('s2', 'Two', 2.0);
             INSERT INTO messages (session_id, role, content, timestamp) VALUES
               ('s1', 'user', 'hello', 1.0), ('s1', 'assistant', 'hi', 2.0), ('s2', 'user', 'other', 3.0);",
        )
        .unwrap();
        let dump = || -> Vec<String> {
            let mut stmt = conn
                .prepare(
                    "SELECT s.id || '|' || s.title || '|' || m.id || '|' || m.role || '|' || m.content
                     FROM messages m JOIN sessions s ON s.id = m.session_id ORDER BY m.id",
                )
                .unwrap();
            stmt.query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        let before = dump();
        let source = format!("sqlite:{}#s1", db_path.canonicalize().unwrap().display());

        assert!(super::super::delete_session_with("hermes", "s1", &source, false).unwrap());
        assert_eq!(dump(), vec![before[2].clone()], "only s1 was removed");
        let entries = list();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].restorable);

        restore(&entries[0].id).unwrap();
        assert_eq!(dump(), before);
        assert!(list().is_empty());

        for (key, old) in [
            ("CC_SWITCH_TEST_HOME", old_home),
            ("HERMES_HOME", old_hermes),
        ] {
            match old {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
    }

    /// End to end through the public delete path: the delete command moves
    /// the session to the trash and restore puts it back byte-identical.
    #[test]
    #[serial_test::serial]
    fn delete_command_trashes_and_restore_brings_it_back() {
        let home = tempdir().unwrap();
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let projects = crate::config::get_claude_config_dir()
            .join("projects")
            .join("-tmp-project");
        std::fs::create_dir_all(&projects).unwrap();
        let path = claude_session(&projects);
        let original = std::fs::read(&path).unwrap();

        assert!(super::super::delete_session_with(
            "claude",
            "session-123",
            &path.display().to_string(),
            false
        )
        .unwrap());
        assert!(!path.exists());
        let entries = list();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title.as_deref(), Some("hello"));
        assert!(entries[0].restorable);

        restore(&entries[0].id).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert!(projects
            .join("abc123-session/subagents/agent-1.jsonl")
            .exists());
        assert!(list().is_empty());

        // `permanent` bypasses the trash.
        assert!(super::super::delete_session_with(
            "claude",
            "session-123",
            &path.display().to_string(),
            true
        )
        .unwrap());
        assert!(!path.exists());
        assert!(list().is_empty());

        match old_home {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    fn failed_delete_leaves_no_trash_entry() {
        let root = tempdir().unwrap();
        let trash = tempdir().unwrap();
        let path = claude_session(root.path());
        let provider = super::super::provider::provider("claude").unwrap();
        let paths = provider.trash_paths(root.path(), &path, "wrong-id");
        let err = trash_with(
            trash.path(),
            "claude",
            "wrong-id",
            &path.display().to_string(),
            &TrashMeta::default(),
            &paths,
            || provider.delete_session(root.path(), &path, "wrong-id"),
        )
        .unwrap_err();
        assert!(err.contains("mismatch"), "{err}");
        assert!(path.exists());
        assert!(list_in(trash.path(), now_ms()).is_empty());
    }

    #[test]
    fn restore_refuses_to_overwrite_and_expired_entries_are_purged() {
        let root = tempdir().unwrap();
        let trash = tempdir().unwrap();
        let file = root.path().join("s.json");
        std::fs::write(&file, "one").unwrap();
        let entry = trash_with(
            trash.path(),
            "unknown-test-provider",
            "s",
            &file.display().to_string(),
            &TrashMeta::default(),
            std::slice::from_ref(&file),
            || {
                std::fs::remove_file(&file)
                    .map(|_| true)
                    .map_err(|e| e.to_string())
            },
        )
        .unwrap();
        std::fs::write(&file, "new").unwrap();
        assert!(restore_in(trash.path(), &entry.id)
            .unwrap_err()
            .contains("already exists"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");

        // Not yet expired at day 29, purged at day 30.
        let day = 24 * 60 * 60 * 1000;
        assert_eq!(list_in(trash.path(), entry.deleted_at + 29 * day).len(), 1);
        assert_eq!(
            purge_expired_in(trash.path(), entry.deleted_at + 30 * day),
            1
        );
        assert!(list_in(trash.path(), now_ms()).is_empty());
    }

    #[test]
    fn restore_stays_inside_provider_roots_and_rejects_bad_ids() {
        let trash = tempdir().unwrap();
        assert!(restore_in(trash.path(), "../etc").is_err());
        assert!(purge_in(trash.path(), Some("nope")).is_err());

        let outside = tempdir().unwrap();
        let file = outside.path().join("x.jsonl");
        std::fs::write(&file, "x").unwrap();
        let entry = trash_with(
            trash.path(),
            "claude",
            "x",
            &file.display().to_string(),
            &TrashMeta::default(),
            std::slice::from_ref(&file),
            || {
                std::fs::remove_file(&file)
                    .map(|_| true)
                    .map_err(|e| e.to_string())
            },
        )
        .unwrap();
        let err = restore_in(trash.path(), &entry.id).unwrap_err();
        assert!(err.contains("outside"), "{err}");
        assert_eq!(purge_in(trash.path(), None).unwrap(), 1);
    }
}
