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
/// Default size cap of the trash (`sessionTrashMaxMb`).
pub const DEFAULT_MAX_TRASH_MB: u32 = 1024;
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
        let entry = trash_rows_with(
            &base,
            provider.id(),
            session_id,
            source_path,
            meta,
            &transcript,
            &store,
        )?;
        prune_to_size_in(&base, max_trash_bytes());
        return Ok(entry);
    }

    let (root, source) = super::validated_root_and_source(provider, Path::new(source_path))?;
    let paths = provider.trash_paths(&root, &source, session_id);
    let entry = trash_with(
        &base,
        provider.id(),
        session_id,
        source_path,
        meta,
        &paths,
        || provider.delete_session(&root, &source, session_id),
    )?;
    prune_to_size_in(&base, max_trash_bytes());
    Ok(entry)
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

fn dir_size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() {
        std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| dir_size(&e.path()))
            .sum()
    } else {
        meta.len()
    }
}

/// Size cap of the trash in bytes (`sessionTrashMaxMb`, CCS-915).
pub fn max_trash_bytes() -> u64 {
    let mb = crate::settings::get_session_manager_settings()
        .session_trash_max_mb
        .unwrap_or(DEFAULT_MAX_TRASH_MB);
    u64::from(mb.max(1)) * 1024 * 1024
}

/// Deletes the oldest entries until the trash fits in `max_bytes`; the
/// newest entry is always kept. Returns how many were purged.
pub(crate) fn prune_to_size_in(base: &Path, max_bytes: u64) -> usize {
    let mut entries: Vec<(PathBuf, TrashEntry, u64)> = entries_in(base)
        .into_iter()
        .map(|(dir, entry)| {
            let size = dir_size(&dir);
            (dir, entry, size)
        })
        .collect();
    entries.sort_by_key(|(_, e, _)| e.deleted_at);
    let mut total: u64 = entries.iter().map(|(_, _, size)| size).sum();
    let mut purged = 0;
    let keep_newest = entries.len().saturating_sub(1);
    for (dir, _, size) in entries.into_iter().take(keep_newest) {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_dir_all(&dir).is_ok() {
            total = total.saturating_sub(size);
            purged += 1;
        }
    }
    purged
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

/// Whether `path` lies below one of `roots` (CCS-915). `..` components are
/// refused outright; the nearest existing ancestor is canonicalized so a
/// symlink cannot lead outside, and an empty `roots` contains nothing.
pub(crate) fn contained_in(path: &Path, roots: &[PathBuf]) -> bool {
    use std::path::Component;
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return false;
    }
    let mut existing = path;
    let mut rest = Vec::new();
    while !existing.exists() {
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                existing = parent;
            }
            _ => return false,
        }
    }
    let Ok(mut resolved) = std::fs::canonicalize(existing) else {
        return false;
    };
    for name in rest.iter().rev() {
        resolved.push(name);
    }
    roots.iter().any(|root| {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        resolved.starts_with(&root)
    })
}

/// Session roots of a provider (empty when the provider is unknown).
fn provider_roots(provider_id: &str) -> Vec<PathBuf> {
    super::provider::provider(provider_id)
        .map(|p| p.roots())
        .unwrap_or_default()
}

/// Put a trashed session back where it was. Refuses to overwrite anything.
pub(crate) fn restore_in(base: &Path, id: &str) -> Result<TrashEntry, String> {
    restore_in_with(base, id, provider_roots)
}

pub(crate) fn restore_in_with(
    base: &Path,
    id: &str,
    roots_of: impl Fn(&str) -> Vec<PathBuf>,
) -> Result<TrashEntry, String> {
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
    let roots = roots_of(&entry.provider_id);
    if roots.is_empty() {
        return Err(format!(
            "Cannot restore: no session directories are known for {}",
            entry.provider_id
        ));
    }
    for item in &entry.items {
        let original = Path::new(&item.original);
        if original.exists() {
            return Err(format!(
                "Cannot restore: {} already exists",
                original.display()
            ));
        }
        if !contained_in(original, &roots) {
            return Err(format!(
                "Cannot restore outside the session directories: {}",
                original.display()
            ));
        }
        let stored = Path::new(&item.stored);
        let valid_stored = stored.starts_with(FILES_DIR)
            && stored
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !valid_stored {
            return Err("Corrupted trash entry".to_string());
        }
    }
    restore_items_staged(&dir, &entry)?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(entry)
}

/// Copies every item next to its target first, then renames them all into
/// place; a failure leaves neither half-restored files nor a damaged trash
/// entry (CCS-915).
fn restore_items_staged(dir: &Path, entry: &TrashEntry) -> Result<(), String> {
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    let discard = |staged: &[(PathBuf, PathBuf)]| {
        for (stage, _) in staged {
            let _ = remove_any(stage);
        }
    };
    for (index, item) in entry.items.iter().enumerate() {
        let from = dir.join(&item.stored);
        let to = PathBuf::from(&item.original);
        let parent = to
            .parent()
            .ok_or_else(|| format!("Cannot restore {}", to.display()))?;
        let staging = parent.join(format!(".cc-switch-restore-{}-{index}", entry.id));
        let result = std::fs::create_dir_all(parent)
            .and_then(|_| copy_recursive(&from, &staging))
            .map_err(|e| format!("Failed to restore {}: {e}", to.display()));
        if let Err(e) = result {
            let _ = remove_any(&staging);
            discard(&staged);
            return Err(e);
        }
        staged.push((staging, to));
    }
    let mut placed: Vec<&PathBuf> = Vec::new();
    for (stage, to) in &staged {
        let result = if to.exists() {
            Err(format!("Cannot restore: {} already exists", to.display()))
        } else {
            std::fs::rename(stage, to)
                .map_err(|e| format!("Failed to restore {}: {e}", to.display()))
        };
        if let Err(e) = result {
            for done in &placed {
                let _ = remove_any(done);
            }
            discard(&staged);
            return Err(e);
        }
        placed.push(to);
    }
    Ok(())
}

fn remove_any(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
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

        // The test session lives outside the provider's real roots.
        let root_dir = root.path().to_path_buf();
        restore_in_with(trash.path(), &entry.id, |_| vec![root_dir.clone()]).unwrap();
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
        let root_dir = root.path().to_path_buf();
        assert!(
            restore_in_with(trash.path(), &entry.id, |_| vec![root_dir.clone()])
                .unwrap_err()
                .contains("already exists")
        );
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

    fn trash_file(trash: &Path, file: &Path) -> TrashEntry {
        trash_with(
            trash,
            "claude",
            "s",
            &file.display().to_string(),
            &TrashMeta::default(),
            &[file.to_path_buf()],
            || {
                std::fs::remove_file(file)
                    .map(|_| true)
                    .map_err(|e| e.to_string())
            },
        )
        .unwrap()
    }

    /// CCS-915: a tampered `entry.json` pointing at `<root>/../x` is refused,
    /// and so is any restore when no session root is known.
    #[test]
    fn restore_refuses_parent_components_and_empty_roots() {
        let root = tempdir().unwrap();
        let trash = tempdir().unwrap();
        let file = root.path().join("s.jsonl");
        std::fs::write(&file, "x").unwrap();
        let entry = trash_file(trash.path(), &file);
        let roots = || vec![root.path().to_path_buf()];

        // Empty roots (unknown provider): no restore at all.
        let err = restore_in_with(trash.path(), &entry.id, |_| Vec::new()).unwrap_err();
        assert!(err.contains("no session directories"), "{err}");

        // `<root>/../escaped` passes a lexical prefix check but not this one.
        let dir = trash.path().join(&entry.id);
        let mut tampered = read_entry(&dir).unwrap();
        let escaped = root.path().join("..").join("escaped.jsonl");
        tampered.items[0].original = escaped.display().to_string();
        write_entry(&dir, &tampered).unwrap();
        let err = restore_in_with(trash.path(), &entry.id, |_| roots()).unwrap_err();
        assert!(err.contains("outside"), "{err}");
        assert!(!root.path().parent().unwrap().join("escaped.jsonl").exists());

        // A stored path leaving the entry directory is refused too.
        tampered.items[0].original = file.display().to_string();
        tampered.items[0].stored = "files/../../x".into();
        write_entry(&dir, &tampered).unwrap();
        assert!(restore_in_with(trash.path(), &entry.id, |_| roots()).is_err());

        assert!(!contained_in(Path::new("relative/x"), &roots()));
        assert!(contained_in(&root.path().join("new/dir/x"), &roots()));
    }

    /// CCS-915: a symlink inside the root that points outside does not
    /// make an outside path look contained.
    #[cfg(unix)]
    #[test]
    fn containment_follows_symlinks() {
        let root = tempdir().unwrap();
        let outside = tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("link")).unwrap();
        assert!(!contained_in(
            &root.path().join("link").join("x.jsonl"),
            &[root.path().to_path_buf()]
        ));
    }

    /// CCS-915: a multi-item restore that cannot finish leaves nothing
    /// half-restored and keeps the trash entry.
    #[test]
    fn failed_multi_item_restore_leaves_no_partial_files() {
        let root = tempdir().unwrap();
        let trash = tempdir().unwrap();
        let a = root.path().join("a.jsonl");
        let b = root.path().join("b.jsonl");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let entry = trash_with(
            trash.path(),
            "claude",
            "s",
            &a.display().to_string(),
            &TrashMeta::default(),
            &[a.clone(), b.clone()],
            || {
                std::fs::remove_file(&a).unwrap();
                std::fs::remove_file(&b).unwrap();
                Ok(true)
            },
        )
        .unwrap();
        // The second item's stored copy is gone: staging it fails.
        let dir = trash.path().join(&entry.id);
        std::fs::remove_file(dir.join(&entry.items[1].stored)).unwrap();
        let roots = vec![root.path().to_path_buf()];
        assert!(restore_in_with(trash.path(), &entry.id, |_| roots.clone()).is_err());
        assert!(!a.exists() && !b.exists(), "nothing half-restored");
        let leftovers: Vec<_> = std::fs::read_dir(root.path()).unwrap().collect();
        assert!(leftovers.is_empty(), "no staging files left: {leftovers:?}");
        assert!(dir.join(ENTRY_FILE).is_file(), "trash entry kept");
    }

    /// CCS-915: the trash is pruned to its size cap, oldest first.
    #[test]
    fn trash_is_pruned_to_its_size_cap() {
        let root = tempdir().unwrap();
        let trash = tempdir().unwrap();
        let mut ids = Vec::new();
        for i in 0..4 {
            let file = root.path().join(format!("s{i}.jsonl"));
            std::fs::write(&file, vec![b'x'; 4096]).unwrap();
            let entry = trash_file(trash.path(), &file);
            // Distinct, increasing deletion times.
            let dir = trash.path().join(&entry.id);
            let mut stored = read_entry(&dir).unwrap();
            stored.deleted_at = 1_000 + i;
            stored.expires_at = i64::MAX;
            write_entry(&dir, &stored).unwrap();
            ids.push(entry.id);
        }
        // Room for about two entries.
        assert_eq!(prune_to_size_in(trash.path(), 10_000), 2);
        let left: Vec<String> = list_in(trash.path(), now_ms())
            .into_iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(left, vec![ids[3].clone(), ids[2].clone()]);
        // The newest entry survives even when it alone exceeds the cap.
        assert_eq!(prune_to_size_in(trash.path(), 1), 1);
        assert_eq!(list_in(trash.path(), now_ms()).len(), 1);
    }
}
