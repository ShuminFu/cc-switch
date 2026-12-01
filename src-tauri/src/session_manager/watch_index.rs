//! Incremental session index read for the auto-switch watcher (CCS-1302).
//!
//! The watcher only needs sessions that appeared since its last tick. A full
//! [`super::scan_sessions`] walks every provider, stats every file and
//! rebuilds resume commands; this reads the cached directory listings
//! (re-walked only when a directory changed) and parses only files it has
//! not seen before, plus files that were still incomplete (no creation time
//! or working directory yet) and changed since.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::index::FileStamp;
use super::SessionMeta;

/// The session files of one provider and how to read one of them.
#[derive(Clone, Copy)]
pub struct SessionFiles {
    pub provider_id: &'static str,
    pub list: fn() -> Vec<PathBuf>,
    pub parse: fn(&Path) -> Option<SessionMeta>,
}

/// Providers whose sessions can trigger an auto-switch (the apps that have
/// project-local provider files).
pub fn auto_switch_sources() -> Vec<SessionFiles> {
    use super::providers::{claude, codex, gemini};
    vec![
        SessionFiles {
            provider_id: "claude",
            list: claude::session_files,
            parse: claude::parse_file,
        },
        SessionFiles {
            provider_id: "codex",
            list: codex::session_files,
            parse: codex::parse_file,
        },
        SessionFiles {
            provider_id: "gemini",
            list: gemini::session_files,
            parse: gemini::parse_file,
        },
    ]
}

/// What the watcher knows about the session files between ticks.
#[derive(Default)]
pub struct IncrementalIndex {
    /// The previous listing per provider; an identical listing means no
    /// file was added or removed.
    listings: HashMap<&'static str, Vec<PathBuf>>,
    /// Files read while incomplete, with the stamp they were read at.
    pending: HashMap<PathBuf, (&'static str, Option<FileStamp>)>,
    /// Files parsed since creation (tests).
    parsed: u64,
}

fn complete(meta: &SessionMeta) -> bool {
    meta.created_at.is_some() && meta.project_dir.is_some()
}

fn modified_ms(stamp: Option<FileStamp>) -> i64 {
    stamp.map_or(i64::MAX, |s| s.mtime_ns / 1_000_000)
}

impl IncrementalIndex {
    /// Files parsed so far.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn parsed(&self) -> u64 {
        self.parsed
    }

    /// Sessions of the files that are new since the previous call, or were
    /// incomplete and changed. On the first call for a provider every file
    /// is new, but only those modified after `since_ms` are read.
    pub fn changed_sessions(
        &mut self,
        sources: &[SessionFiles],
        since_ms: i64,
    ) -> Vec<SessionMeta> {
        let mut out = Vec::new();
        for source in sources {
            let listing = (source.list)();
            let previous = self.listings.remove(source.provider_id);
            if previous.as_ref() == Some(&listing) {
                self.listings.insert(source.provider_id, listing);
            } else {
                let known: HashSet<&PathBuf> = previous.iter().flatten().collect();
                let first = previous.is_none();
                for path in listing.iter().filter(|p| !known.contains(p)) {
                    let stamp = FileStamp::of(path);
                    if first && modified_ms(stamp) <= since_ms {
                        continue;
                    }
                    self.read(source, path, stamp, &mut out);
                }
                let present: HashSet<&PathBuf> = listing.iter().collect();
                self.pending.retain(|path, (provider, _)| {
                    *provider != source.provider_id || present.contains(path)
                });
                self.listings.insert(source.provider_id, listing);
            }
        }
        // Incomplete files are re-read once they change.
        let changed: Vec<(PathBuf, &'static str, Option<FileStamp>)> = self
            .pending
            .iter()
            .filter_map(|(path, (provider, stamp))| {
                let now = FileStamp::of(path);
                (now != *stamp).then(|| (path.clone(), *provider, now))
            })
            .collect();
        for (path, provider, stamp) in changed {
            if let Some(source) = sources.iter().find(|s| s.provider_id == provider) {
                self.read(source, &path, stamp, &mut out);
            }
        }
        out
    }

    fn read(
        &mut self,
        source: &SessionFiles,
        path: &Path,
        stamp: Option<FileStamp>,
        out: &mut Vec<SessionMeta>,
    ) {
        self.parsed += 1;
        match (source.parse)(path) {
            Some(meta) if complete(&meta) => {
                self.pending.remove(path);
                out.push(meta);
            }
            // Not a session yet (or never one): read again when it changes.
            _ => {
                self.pending
                    .insert(path.to_path_buf(), (source.provider_id, stamp));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

    fn list() -> Vec<PathBuf> {
        let dir = DIR.lock().unwrap().clone().unwrap();
        crate::session_manager::providers::utils::collect_files_cached(&dir, 2, "watch-test", |p| {
            p.extension().is_some_and(|e| e == "txt")
        })
    }

    /// A file holds "<created_at> <cwd>"; an empty file is incomplete.
    fn parse(path: &Path) -> Option<SessionMeta> {
        let text = std::fs::read_to_string(path).ok()?;
        let (created, cwd) = text.trim().split_once(' ')?;
        Some(SessionMeta {
            provider_id: "claude".into(),
            session_id: path.file_stem()?.to_string_lossy().into_owned(),
            title: None,
            summary: None,
            project_dir: Some(cwd.into()),
            created_at: created.parse().ok(),
            last_active_at: None,
            source_path: Some(path.to_string_lossy().into_owned()),
            resume_command: None,
        })
    }

    fn sources() -> [SessionFiles; 1] {
        [SessionFiles {
            provider_id: "claude",
            list,
            parse,
        }]
    }

    fn write(dir: &Path, name: &str, text: &str) {
        static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        std::fs::write(dir.join(name), text).unwrap();
        // Directory mtimes can be coarser than the test's pace; give the
        // directory a distinct mtime so the cached listing sees the change.
        let n = TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::fs::File::open(dir)
            .and_then(|f| {
                f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000 + n))
            })
            .unwrap();
    }

    /// CCS-1302: a tick with no changes parses nothing; a new session file
    /// is the only one read on the next tick; an incomplete file is read
    /// again once it changes.
    #[test]
    #[serial_test::serial]
    fn only_new_or_changed_files_are_read() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("projects");
        std::fs::create_dir_all(&dir).unwrap();
        *DIR.lock().unwrap() = Some(dir.clone());
        write(&dir, "old.txt", "100 /work");

        let mut index = IncrementalIndex::default();
        // First tick: the existing file is older than `since`, not read.
        let since = chrono::Utc::now().timestamp_millis() + 60_000;
        assert!(index.changed_sessions(&sources(), since).is_empty());
        assert_eq!(index.parsed(), 0);

        // No changes: nothing is parsed.
        assert!(index.changed_sessions(&sources(), since).is_empty());
        assert_eq!(index.parsed(), 0);

        // A new session: only that file is read.
        write(&dir, "new.txt", "200 /work/api");
        let found = index.changed_sessions(&sources(), since);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].session_id, "new");
        assert_eq!(index.parsed(), 1);
        assert!(index.changed_sessions(&sources(), since).is_empty());
        assert_eq!(index.parsed(), 1);

        // An empty (just created) file is retried once it has content.
        write(&dir, "later.txt", "");
        assert!(index.changed_sessions(&sources(), since).is_empty());
        assert_eq!(index.parsed(), 2);
        assert!(index.changed_sessions(&sources(), since).is_empty());
        assert_eq!(
            index.parsed(),
            2,
            "unchanged incomplete file is not re-read"
        );
        std::fs::write(dir.join("later.txt"), "300 /work/web").unwrap();
        let found = index.changed_sessions(&sources(), since);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].project_dir.as_deref(), Some("/work/web"));
        *DIR.lock().unwrap() = None;
    }
}
