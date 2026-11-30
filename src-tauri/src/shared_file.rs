//! Safe read-modify-write for files that are co-written by other programs
//! (CCS-116).
//!
//! Files such as `~/.claude.json` are rewritten constantly by the CLIs that own
//! them. A naive "read → mutate → write" loses any change the CLI makes between
//! our read and our write. The helpers here:
//!
//! 1. serialise cc-switch's own writers with a process-wide lock,
//! 2. fingerprint the file (mtime + size) before reading,
//! 3. apply the caller's mutation to the freshly read content,
//! 4. re-check the fingerprint immediately before the atomic replace and, if the
//!    file changed underneath us, start over from step 2 (re-read and re-merge),
//!    up to [`MAX_MERGE_RETRIES`] times.

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::config::atomic_write;
use crate::error::AppError;

/// Number of re-read-and-merge retries after a concurrent modification.
pub const MAX_MERGE_RETRIES: usize = 3;

static SHARED_FILE_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Cheap identity of a file's content version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFingerprint {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

/// Returns `None` when the file does not exist (or cannot be stat'ed).
pub fn fingerprint(path: &Path) -> Option<FileFingerprint> {
    let meta = fs::metadata(path).ok()?;
    Some(FileFingerprint {
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

/// True when the file was modified less than `window` ago.
pub fn modified_within(path: &Path, window: Duration) -> bool {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age < window)
}

/// Re-read-and-merge update of a text file.
///
/// `mutate` receives the current content (`None` if the file is missing) and
/// returns the new content, or `None` when nothing needs to change. It may be
/// invoked several times if the file changes concurrently, so it must be a pure
/// function of its input. Returns whether the file was written.
pub fn update_text_file<F>(path: &Path, mutate: F) -> Result<bool, AppError>
where
    F: FnMut(Option<&str>) -> Result<Option<String>, AppError>,
{
    update_text_file_with_backup(path, mutate, |_| Ok(()))
}

/// Like [`update_text_file`], calling `before_write` with the content about to
/// be replaced (`None`: the file is missing) right before the atomic replace,
/// after the changed-on-disk check, under the shared-file lock. Used to back
/// up the exact bytes that get overwritten; an error aborts the write.
pub fn update_text_file_with_backup<F, B>(
    path: &Path,
    mut mutate: F,
    mut before_write: B,
) -> Result<bool, AppError>
where
    F: FnMut(Option<&str>) -> Result<Option<String>, AppError>,
    B: FnMut(Option<&str>) -> Result<(), AppError>,
{
    update_text_file_inner(
        path,
        &mut mutate,
        &mut || {
            #[cfg(test)]
            test_hooks::run(path);
        },
        &mut before_write,
    )
}

/// Test-only injection of a concurrent writer (CCS-611): per-file tests in
/// other modules use it to prove their writes go through the re-read-and-merge
/// path. The hook runs on the current thread between computing the new
/// content and the pre-write fingerprint check, until the guard is dropped.
#[cfg(test)]
pub(crate) mod test_hooks {
    use std::cell::RefCell;
    use std::path::Path;

    type Hook = Box<dyn FnMut(&Path)>;

    thread_local! {
        static BEFORE_COMMIT: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    pub(crate) struct HookGuard;

    impl Drop for HookGuard {
        fn drop(&mut self) {
            BEFORE_COMMIT.with(|hook| hook.borrow_mut().take());
        }
    }

    #[must_use]
    pub(crate) fn set_before_commit(hook: impl FnMut(&Path) + 'static) -> HookGuard {
        BEFORE_COMMIT.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
        HookGuard
    }

    pub(super) fn run(path: &Path) {
        BEFORE_COMMIT.with(|slot| {
            if let Some(hook) = slot.borrow_mut().as_mut() {
                hook(path);
            }
        });
    }

    /// A hook that rewrites `path` once with `content`, as a CLI would.
    pub(crate) fn rewrite_once(content: String) -> impl FnMut(&Path) {
        let mut done = false;
        move |path: &Path| {
            if !done {
                done = true;
                std::fs::write(path, &content).expect("simulate concurrent writer");
            }
        }
    }
}

/// Same as [`update_text_file`], with a hook invoked between computing the
/// new content and the pre-write fingerprint check (used by tests to simulate a
/// concurrent writer).
#[cfg(test)]
fn update_text_file_with_hook<F, H>(
    path: &Path,
    mutate: &mut F,
    before_commit: &mut H,
) -> Result<bool, AppError>
where
    F: FnMut(Option<&str>) -> Result<Option<String>, AppError>,
    H: FnMut(),
{
    update_text_file_inner(path, mutate, before_commit, &mut |_| Ok(()))
}

fn update_text_file_inner<F, H, B>(
    path: &Path,
    mutate: &mut F,
    before_commit: &mut H,
    before_write: &mut B,
) -> Result<bool, AppError>
where
    F: FnMut(Option<&str>) -> Result<Option<String>, AppError>,
    H: FnMut(),
    B: FnMut(Option<&str>) -> Result<(), AppError>,
{
    let _guard = SHARED_FILE_WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    for attempt in 0..=MAX_MERGE_RETRIES {
        let before = fingerprint(path);
        // A switch preview (CCS-716) reads what the dry run already wrote.
        let current = if crate::dry_run::active() {
            match crate::dry_run::read_to_string(path) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(AppError::io(path, e)),
            }
        } else {
            match before {
                Some(_) => Some(fs::read_to_string(path).map_err(|e| AppError::io(path, e))?),
                None => None,
            }
        };

        let Some(next) = mutate(current.as_deref())? else {
            return Ok(false);
        };

        before_commit();

        if fingerprint(path) != before {
            log::info!(
                "{} changed while being updated; re-reading and merging (attempt {})",
                path.display(),
                attempt + 1
            );
            std::thread::sleep(Duration::from_millis(10 * (attempt as u64 + 1)));
            continue;
        }

        before_write(current.as_deref())?;
        atomic_write(path, next.as_bytes())?;
        return Ok(true);
    }

    Err(AppError::Message(format!(
        "{} kept changing while cc-switch tried to update it; please retry",
        path.display()
    )))
}

/// Re-read-and-merge update of a JSON object file.
///
/// `mutate` receives the current root (an empty object when the file is
/// missing) and whether the file existed; it returns whether it changed the
/// value. The file is written pretty-printed only when something changed.
pub fn update_json_file<F>(path: &Path, mut mutate: F) -> Result<bool, AppError>
where
    F: FnMut(&mut Value, bool) -> Result<bool, AppError>,
{
    update_text_file(path, |current| json_mutation(path, current, &mut mutate))
}

fn json_mutation<F>(
    path: &Path,
    current: Option<&str>,
    mutate: &mut F,
) -> Result<Option<String>, AppError>
where
    F: FnMut(&mut Value, bool) -> Result<bool, AppError>,
{
    let existed = current.is_some();
    let mut root = match current {
        Some(text) if !text.trim().is_empty() => {
            serde_json::from_str(text).map_err(|e| AppError::json(path, e))?
        }
        _ => Value::Object(Default::default()),
    };
    if !mutate(&mut root, existed)? {
        return Ok(None);
    }
    let json =
        serde_json::to_string_pretty(&root).map_err(|e| AppError::JsonSerialize { source: e })?;
    Ok(Some(json))
}

#[cfg(test)]
#[path = "shared_file_concurrency_tests.rs"]
mod concurrency_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn concurrent_external_modification_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        fs::write(&path, r#"{"numStartups":1}"#).unwrap();

        let mut external_writes = 0;
        let mut mutate = |current: Option<&str>| {
            json_mutation(&path, current, &mut |root: &mut Value, _| {
                root["mcpServers"] = json!({"demo": {"command": "x"}});
                Ok(true)
            })
        };
        let mut hook = || {
            // Simulate the CLI rewriting the file between our read and write
            // (only once, and with a different size so the change is visible
            // even on coarse-mtime filesystems).
            if external_writes == 0 {
                external_writes += 1;
                fs::write(&path, r#"{"numStartups":2,"tipsHistory":{"a":1}}"#).unwrap();
            }
        };

        let written = update_text_file_with_hook(&path, &mut mutate, &mut hook).unwrap();
        assert!(written);

        let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["numStartups"], json!(2), "external change kept");
        assert_eq!(
            value["tipsHistory"],
            json!({"a": 1}),
            "external change kept"
        );
        assert_eq!(value["mcpServers"]["demo"]["command"], json!("x"));
    }

    #[test]
    fn gives_up_when_file_never_settles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("busy.json");
        fs::write(&path, "{}").unwrap();

        let mut counter = 0usize;
        let mut mutate = |_: Option<&str>| Ok(Some("{\"ours\":true}".to_string()));
        let mut hook = || {
            counter += 1;
            fs::write(&path, format!("{{\"n\":\"{}\"}}", "x".repeat(counter))).unwrap();
        };
        let err = update_text_file_with_hook(&path, &mut mutate, &mut hook).unwrap_err();
        assert!(err.to_string().contains("kept changing"));
        assert!(!fs::read_to_string(&path).unwrap().contains("ours"));
    }

    #[test]
    fn json_update_skips_write_when_unchanged_and_creates_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg.json");

        let written = update_json_file(&path, |root, existed| {
            assert!(!existed);
            root["a"] = json!(1);
            Ok(true)
        })
        .unwrap();
        assert!(written);

        let written = update_json_file(&path, |root, existed| {
            assert!(existed);
            Ok(root["a"] != json!(1))
        })
        .unwrap();
        assert!(!written);
    }
}
