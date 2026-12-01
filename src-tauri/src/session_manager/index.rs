//! Persistent, incremental session index (FEAT-05).
//!
//! Listing sessions used to re-parse every session file on each call. The
//! index remembers, per `(provider, path)`, the file's size and mtime and the
//! parsed [`SessionMeta`]; unchanged files are served from the index, so only
//! new or modified files are parsed. The index is kept in memory and persisted
//! to `<app config dir>/session_index.json` after each scan; entries for files
//! that disappeared are pruned.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use super::SessionMeta;

const INDEX_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    size: u64,
    mtime_ns: u128,
    /// `None` when the file is not a listable session (e.g. a sub-agent log).
    meta: Option<SessionMeta>,
    /// For [`cached_list`]: every session read from a store (e.g. SQLite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    list: Option<Vec<SessionMeta>>,
}

const LIST_MARKER: &str = "__list";

fn encode_meta(e: &Entry) -> Option<String> {
    match (&e.list, &e.meta) {
        (Some(list), _) => serde_json::to_string(&serde_json::json!({ LIST_MARKER: list })).ok(),
        (None, Some(m)) => serde_json::to_string(m).ok(),
        (None, None) => None,
    }
}

fn decode_meta(raw: &str) -> (Option<SessionMeta>, Option<Vec<SessionMeta>>) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (None, None);
    };
    if let Some(list) = v.get(LIST_MARKER) {
        return (None, serde_json::from_value(list.clone()).ok());
    }
    (serde_json::from_value(v).ok(), None)
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct IndexFile {
    version: u32,
    entries: HashMap<String, Entry>,
}

#[derive(Default)]
struct Index {
    /// Database the index persists to (set by [`attach_db`]).
    db: Option<std::sync::Arc<crate::database::Database>>,
    loaded: bool,
    path: Option<PathBuf>,
    entries: HashMap<String, Entry>,
    seen: HashSet<String>,
    dirty: bool,
}

fn index() -> &'static Mutex<Index> {
    static INDEX: OnceLock<Mutex<Index>> = OnceLock::new();
    INDEX.get_or_init(|| Mutex::new(Index::default()))
}

fn default_path() -> PathBuf {
    crate::config::get_app_config_dir().join("session_index.json")
}

fn key(provider: &str, path: &Path) -> String {
    format!("{provider}\u{1f}{}", path.display())
}

fn stamp(path: &Path) -> Option<(u64, u128)> {
    let md = std::fs::metadata(path).ok()?;
    let mtime = md
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((md.len(), mtime))
}

impl Index {
    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Some(db) = self.db.clone() {
            match db.load_session_index() {
                Ok(rows) => {
                    for (provider, path, size, mtime_ns, meta) in rows {
                        let (meta, list) = meta.as_deref().map(decode_meta).unwrap_or_default();
                        self.entries.insert(
                            key(&provider, Path::new(&path)),
                            Entry {
                                size,
                                mtime_ns,
                                meta,
                                list,
                            },
                        );
                    }
                }
                Err(e) => log::warn!("[sessions] failed to load index table: {e}"),
            }
            return;
        }
        let path = self.path.clone().unwrap_or_else(default_path);
        self.path = Some(path.clone());
        if let Ok(bytes) = std::fs::read(&path) {
            match serde_json::from_slice::<IndexFile>(&bytes) {
                Ok(file) if file.version == INDEX_VERSION => self.entries = file.entries,
                Ok(_) => log::info!("[sessions] index version changed, rebuilding"),
                Err(e) => log::warn!("[sessions] ignoring unreadable index: {e}"),
            }
        }
    }
}

/// Return the cached meta for `path` if the file is unchanged, otherwise
/// run `parse` and remember the result.
pub fn cached(
    provider: &str,
    path: &Path,
    parse: impl FnOnce() -> Option<SessionMeta>,
) -> Option<SessionMeta> {
    let Some((size, mtime_ns)) = stamp(path) else {
        return parse();
    };
    let k = key(provider, path);
    {
        let mut idx = index().lock().unwrap_or_else(|e| e.into_inner());
        idx.ensure_loaded();
        idx.seen.insert(k.clone());
        if let Some(e) = idx.entries.get(&k) {
            if e.size == size && e.mtime_ns == mtime_ns {
                return e.meta.clone();
            }
        }
    }
    let meta = parse();
    let mut idx = index().lock().unwrap_or_else(|e| e.into_inner());
    idx.entries.insert(
        k,
        Entry {
            size,
            mtime_ns,
            meta: meta.clone(),
            list: None,
        },
    );
    idx.dirty = true;
    meta
}

/// Like [`cached`] for stores that yield many sessions at once (OpenCode and
/// Hermes SQLite databases): `scan` re-runs only when one of `sources` (the
/// database and its WAL file) changed size or mtime.
pub fn cached_list(
    provider: &str,
    sources: &[PathBuf],
    scan: impl FnOnce() -> Vec<SessionMeta>,
) -> Vec<SessionMeta> {
    let Some(first) = sources.first() else {
        return scan();
    };
    let (size, mtime_ns) = sources
        .iter()
        .filter_map(|p| stamp(p))
        .fold((0u64, 0u128), |(s, m), (ps, pm)| {
            (s.wrapping_add(ps), m.max(pm))
        });
    if size == 0 && mtime_ns == 0 {
        return scan();
    }
    let k = key(provider, first);
    {
        let mut idx = index().lock().unwrap_or_else(|e| e.into_inner());
        idx.ensure_loaded();
        idx.seen.insert(k.clone());
        if let Some(e) = idx.entries.get(&k) {
            if e.size == size && e.mtime_ns == mtime_ns {
                if let Some(list) = &e.list {
                    return list.clone();
                }
            }
        }
    }
    let list = scan();
    let mut idx = index().lock().unwrap_or_else(|e| e.into_inner());
    idx.entries.insert(
        k,
        Entry {
            size,
            mtime_ns,
            meta: None,
            list: Some(list.clone()),
        },
    );
    idx.dirty = true;
    list
}

/// Finish a scan of `providers`: drop entries of theirs that were not seen
/// (deleted files) and persist the index if anything changed.
pub fn finish_scan(providers: &[&str]) {
    let mut idx = index().lock().unwrap_or_else(|e| e.into_inner());
    idx.ensure_loaded();
    let seen = std::mem::take(&mut idx.seen);
    let before = idx.entries.len();
    idx.entries.retain(|k, _| {
        let provider = k.split('\u{1f}').next().unwrap_or_default();
        !providers.contains(&provider) || seen.contains(k)
    });
    if idx.entries.len() != before {
        idx.dirty = true;
    }
    if !idx.dirty {
        return;
    }
    idx.dirty = false;
    if let Some(db) = idx.db.clone() {
        let rows: Vec<crate::database::dao::session_index::SessionIndexRow> = idx
            .entries
            .iter()
            .filter_map(|(k, e)| {
                let (provider, path) = k.split_once('\u{1f}')?;
                providers.contains(&provider).then(|| {
                    (
                        provider.to_string(),
                        path.to_string(),
                        e.size,
                        e.mtime_ns,
                        encode_meta(e),
                    )
                })
            })
            .collect();
        drop(idx);
        if let Err(e) = db.replace_session_index(providers, &rows) {
            log::warn!("[sessions] failed to persist index: {e}");
        }
        return;
    }
    let file = IndexFile {
        version: INDEX_VERSION,
        entries: idx.entries.clone(),
    };
    let path = idx.path.clone().unwrap_or_else(default_path);
    drop(idx);
    match serde_json::to_vec(&file) {
        Ok(bytes) => {
            if let Err(e) = crate::config::atomic_write(&path, &bytes) {
                log::warn!("[sessions] failed to persist index: {e}");
            }
        }
        Err(e) => log::warn!("[sessions] failed to serialize index: {e}"),
    }
}

/// Persist the index in the database from now on (called once at startup).
/// The legacy JSON file, if any, is removed.
pub fn attach_db(db: std::sync::Arc<crate::database::Database>) {
    let mut idx = index().lock().unwrap_or_else(|e| e.into_inner());
    idx.db = Some(db);
    idx.loaded = false;
    idx.entries.clear();
    let _ = std::fs::remove_file(default_path());
}

/// Number of indexed files (diagnostics/tests).
#[cfg(test)]
pub fn len() -> usize {
    index()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entries
        .len()
}

/// Point the index at `path` and forget in-memory state (tests).
#[cfg(test)]
pub fn reset_for_tests(path: PathBuf) {
    let mut idx = index().lock().unwrap_or_else(|e| e.into_inner());
    *idx = Index {
        path: Some(path),
        ..Default::default()
    };
}

/// Use `db` for persistence without touching files (tests).
#[cfg(test)]
pub fn reset_with_db_for_tests(db: std::sync::Arc<crate::database::Database>) {
    let mut idx = index().lock().unwrap_or_else(|e| e.into_inner());
    *idx = Index {
        db: Some(db),
        ..Default::default()
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn meta(id: &str) -> SessionMeta {
        SessionMeta {
            skipped_lines: None,
            provider_id: "claude".into(),
            session_id: id.into(),
            title: Some(id.into()),
            summary: None,
            project_dir: None,
            created_at: None,
            last_active_at: Some(1),
            source_path: None,
            resume_command: None,
        }
    }

    #[test]
    #[serial_test::serial(session_index)]
    fn unchanged_files_are_not_reparsed_and_index_persists() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.jsonl");
        std::fs::write(&file, "x").unwrap();
        let index_path = dir.path().join("index.json");
        reset_for_tests(index_path.clone());

        let parses = AtomicUsize::new(0);
        let parse = || {
            parses.fetch_add(1, Ordering::SeqCst);
            Some(meta("a"))
        };
        assert_eq!(cached("claude", &file, parse).unwrap().session_id, "a");
        assert_eq!(cached("claude", &file, parse).unwrap().session_id, "a");
        assert_eq!(
            parses.load(Ordering::SeqCst),
            1,
            "second call served from index"
        );
        finish_scan(&["claude"]);
        assert!(index_path.exists());

        // A fresh process (reset) reloads from disk without parsing.
        reset_for_tests(index_path.clone());
        cached("claude", &file, parse);
        assert_eq!(parses.load(Ordering::SeqCst), 1);

        // Modifying the file triggers a re-parse.
        std::fs::write(&file, "xy").unwrap();
        cached("claude", &file, parse);
        assert_eq!(parses.load(Ordering::SeqCst), 2);
    }

    #[test]
    #[serial_test::serial(session_index)]
    fn index_persists_in_the_database_table() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.jsonl");
        std::fs::write(&file, "x").unwrap();
        let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());

        reset_with_db_for_tests(db.clone());
        let parses = AtomicUsize::new(0);
        let parse = || {
            parses.fetch_add(1, Ordering::SeqCst);
            Some(meta("a"))
        };
        cached("claude", &file, parse);
        finish_scan(&["claude"]);
        let rows = db.load_session_index().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "claude");

        // A "restart" reloads from the table: no re-parse.
        reset_with_db_for_tests(db.clone());
        assert_eq!(cached("claude", &file, parse).unwrap().session_id, "a");
        assert_eq!(parses.load(Ordering::SeqCst), 1);
        finish_scan(&["claude"]);

        // A later scan that no longer sees the file prunes its row.
        std::fs::remove_file(&file).unwrap();
        finish_scan(&["claude"]);
        assert!(db.load_session_index().unwrap().is_empty());
    }

    #[test]
    #[serial_test::serial(session_index)]
    fn list_cache_reruns_only_when_a_source_changes() {
        let dir = tempfile::tempdir().unwrap();
        let db_file = dir.path().join("state.db");
        let wal = dir.path().join("state.db-wal");
        std::fs::write(&db_file, "db").unwrap();
        let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
        reset_with_db_for_tests(db.clone());
        let scans = AtomicUsize::new(0);
        let scan = || {
            scans.fetch_add(1, Ordering::SeqCst);
            vec![meta("x"), meta("y")]
        };
        let sources = vec![db_file.clone(), wal.clone()];
        assert_eq!(cached_list("hermes-db", &sources, scan).len(), 2);
        assert_eq!(cached_list("hermes-db", &sources, scan).len(), 2);
        assert_eq!(scans.load(Ordering::SeqCst), 1);
        finish_scan(&["hermes-db"]);

        // Survives a restart through the table.
        reset_with_db_for_tests(db.clone());
        assert_eq!(cached_list("hermes-db", &sources, scan).len(), 2);
        assert_eq!(scans.load(Ordering::SeqCst), 1);

        // A WAL write invalidates it.
        std::fs::write(&wal, "wal").unwrap();
        cached_list("hermes-db", &sources, scan);
        assert_eq!(scans.load(Ordering::SeqCst), 2);
    }

    #[test]
    #[serial_test::serial(session_index)]
    fn deleted_files_are_pruned() {
        let dir = tempfile::tempdir().unwrap();
        reset_for_tests(dir.path().join("index.json"));
        let a = dir.path().join("a.jsonl");
        let b = dir.path().join("b.jsonl");
        std::fs::write(&a, "1").unwrap();
        std::fs::write(&b, "2").unwrap();
        cached("claude", &a, || Some(meta("a")));
        cached("claude", &b, || Some(meta("b")));
        finish_scan(&["claude"]);
        assert_eq!(len(), 2);
        std::fs::remove_file(&b).unwrap();
        cached("claude", &a, || Some(meta("a")));
        finish_scan(&["claude"]);
        assert_eq!(len(), 1);
    }
}
