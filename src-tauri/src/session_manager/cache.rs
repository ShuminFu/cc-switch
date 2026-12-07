//! In-memory cache of parsed session metadata, keyed by provider and file path.
//!
//! A cached entry is reused as long as the file's size and modification time
//! are unchanged, so rescanning the session list only re-parses files that
//! changed since the previous scan. Message loading and deletion never go
//! through this cache.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::SystemTime;

use super::SessionMeta;

struct Entry {
    len: u64,
    mtime: Option<SystemTime>,
    meta: Option<SessionMeta>,
}

type Cache = HashMap<(&'static str, PathBuf), Entry>;

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

fn lock() -> MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Return the metadata for `path`, calling `parse` only when the file is new
/// to the cache or its size or modification time changed since it was cached.
/// Negative results (`None`) are cached as well. A file that cannot be stat'ed
/// is evicted and yields `None`.
pub(crate) fn cached_parse(
    provider: &'static str,
    path: &Path,
    parse: impl FnOnce(&Path) -> Option<SessionMeta>,
) -> Option<SessionMeta> {
    let key = (provider, path.to_path_buf());
    let Ok(stat) = fs::metadata(path) else {
        lock().remove(&key);
        return None;
    };
    let len = stat.len();
    let mtime = stat.modified().ok();

    {
        let cache = lock();
        if let Some(entry) = cache.get(&key) {
            // Without a modification time a size match alone is not trusted.
            if mtime.is_some() && entry.mtime == mtime && entry.len == len {
                return entry.meta.clone();
            }
        }
    }

    let meta = parse(path);
    lock().insert(
        key,
        Entry {
            len,
            mtime,
            meta: meta.clone(),
        },
    );
    meta
}

/// Drop every cached entry of `provider` whose path is not in `seen`.
pub(crate) fn retain_seen(provider: &'static str, seen: &HashSet<PathBuf>) {
    lock().retain(|(entry_provider, path), _| *entry_provider != provider || seen.contains(path));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use tempfile::tempdir;

    fn meta_for(path: &Path) -> SessionMeta {
        SessionMeta {
            provider_id: "test".to_string(),
            session_id: path.file_stem().unwrap().to_string_lossy().to_string(),
            title: Some(fs::read_to_string(path).unwrap_or_default()),
            summary: None,
            project_dir: None,
            created_at: None,
            last_active_at: None,
            source_path: Some(path.to_string_lossy().to_string()),
            resume_command: None,
        }
    }

    fn counting_parse(counter: &AtomicUsize) -> impl Fn(&Path) -> Option<SessionMeta> + '_ {
        move |path| {
            counter.fetch_add(1, Ordering::SeqCst);
            Some(meta_for(path))
        }
    }

    fn is_cached(provider: &'static str, path: &Path) -> bool {
        lock().contains_key(&(provider, path.to_path_buf()))
    }

    #[test]
    fn hit_skips_parse() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("a.jsonl");
        fs::write(&path, "first").expect("write");
        let parses = AtomicUsize::new(0);

        let first = cached_parse("test_hit", &path, counting_parse(&parses));
        let second = cached_parse("test_hit", &path, counting_parse(&parses));

        assert_eq!(parses.load(Ordering::SeqCst), 1);
        assert_eq!(first.unwrap().title.as_deref(), Some("first"));
        assert_eq!(second.unwrap().title.as_deref(), Some("first"));
    }

    #[test]
    fn mtime_change_reparses() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("a.jsonl");
        let other = temp.path().join("b.jsonl");
        fs::write(&path, "same").expect("write");
        fs::write(&other, "same").expect("write");
        let parses = AtomicUsize::new(0);

        cached_parse("test_mtime", &path, counting_parse(&parses));
        cached_parse("test_mtime", &other, counting_parse(&parses));
        assert_eq!(parses.load(Ordering::SeqCst), 2);

        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified + Duration::from_secs(60))
            .expect("set mtime");

        cached_parse("test_mtime", &path, counting_parse(&parses));
        cached_parse("test_mtime", &other, counting_parse(&parses));
        assert_eq!(parses.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn size_change_reparses() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("a.jsonl");
        fs::write(&path, "short").expect("write");
        let parses = AtomicUsize::new(0);

        cached_parse("test_size", &path, counting_parse(&parses));
        let modified = fs::metadata(&path).unwrap().modified().unwrap();

        fs::write(&path, "much longer").expect("rewrite");
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .expect("restore mtime");

        let meta = cached_parse("test_size", &path, counting_parse(&parses));
        assert_eq!(parses.load(Ordering::SeqCst), 2);
        assert_eq!(meta.unwrap().title.as_deref(), Some("much longer"));
    }

    #[test]
    fn retain_seen_prunes_deleted() {
        let temp = tempdir().expect("tempdir");
        let kept = temp.path().join("kept.jsonl");
        let dropped = temp.path().join("dropped.jsonl");
        fs::write(&kept, "kept").expect("write");
        fs::write(&dropped, "dropped").expect("write");
        let parses = AtomicUsize::new(0);

        cached_parse("test_retain", &kept, counting_parse(&parses));
        cached_parse("test_retain", &dropped, counting_parse(&parses));
        cached_parse("test_retain_other", &dropped, counting_parse(&parses));

        retain_seen("test_retain", &HashSet::from([kept.clone()]));

        assert!(is_cached("test_retain", &kept));
        assert!(!is_cached("test_retain", &dropped));
        assert!(is_cached("test_retain_other", &dropped));
    }

    #[test]
    fn negative_result_cached() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("agent-1.jsonl");
        fs::write(&path, "{}").expect("write");
        let parses = AtomicUsize::new(0);
        let parse_none = |_: &Path| {
            parses.fetch_add(1, Ordering::SeqCst);
            None
        };

        assert!(cached_parse("test_negative", &path, parse_none).is_none());
        assert!(cached_parse("test_negative", &path, parse_none).is_none());
        assert_eq!(parses.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stat_error_evicts_entry() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("a.jsonl");
        fs::write(&path, "content").expect("write");
        let parses = AtomicUsize::new(0);

        assert!(cached_parse("test_evict", &path, counting_parse(&parses)).is_some());
        assert!(is_cached("test_evict", &path));

        fs::remove_file(&path).expect("remove");
        assert!(cached_parse("test_evict", &path, counting_parse(&parses)).is_none());
        assert_eq!(parses.load(Ordering::SeqCst), 1);
        assert!(!is_cached("test_evict", &path));
    }
}
