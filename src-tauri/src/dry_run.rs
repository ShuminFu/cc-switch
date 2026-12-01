//! Dry-run file overlay for switch previews (CCS-716).
//!
//! While a dry run is active on the current thread, every file write that
//! goes through [`crate::config::atomic_write`] (and every deletion through
//! [`remove_file`]) is recorded in an in-memory overlay instead of touching
//! the disk, and the readers used by the live-config writers consult the
//! overlay first. Running the real switch pipeline inside [`capture`]
//! therefore yields exactly the bytes the switch would write, without a
//! separate "what would happen" implementation that could drift from it.
//!
//! Outside a dry run every function here is a plain `std::fs` call.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// One planned change of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedWrite {
    pub path: PathBuf,
    /// New content; `None` when the file would be deleted.
    pub content: Option<Vec<u8>>,
}

#[derive(Default)]
struct Overlay {
    files: BTreeMap<PathBuf, Option<Vec<u8>>>,
    order: Vec<PathBuf>,
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

/// Whether a dry run is active on this thread.
pub fn active() -> bool {
    OVERLAY.with(|o| o.borrow().is_some())
}

struct Reset(Option<Overlay>);

impl Drop for Reset {
    fn drop(&mut self) {
        let previous = self.0.take();
        OVERLAY.with(|o| *o.borrow_mut() = previous);
    }
}

/// Runs `f` with a fresh overlay and returns its result together with the
/// writes it would have made (in first-write order, last content wins).
pub fn capture<T>(f: impl FnOnce() -> T) -> (T, Vec<PlannedWrite>) {
    let previous = OVERLAY.with(|o| o.borrow_mut().replace(Overlay::default()));
    let reset = Reset(previous);
    let result = f();
    let overlay = OVERLAY.with(|o| o.borrow_mut().take()).unwrap_or_default();
    drop(reset);
    let Overlay { mut files, order } = overlay;
    let writes = order
        .into_iter()
        .filter_map(|path| {
            files
                .remove(&path)
                .map(|content| PlannedWrite { path, content })
        })
        .collect();
    (result, writes)
}

fn record(path: &Path, content: Option<Vec<u8>>) -> bool {
    OVERLAY.with(|o| {
        let mut slot = o.borrow_mut();
        let Some(overlay) = slot.as_mut() else {
            return false;
        };
        let key = path.to_path_buf();
        if !overlay.files.contains_key(&key) {
            overlay.order.push(key.clone());
        }
        overlay.files.insert(key, content);
        true
    })
}

/// Records a write when a dry run is active; returns whether it did.
pub(crate) fn intercept_write(path: &Path, data: &[u8]) -> bool {
    record(path, Some(data.to_vec()))
}

/// Marker content of a directory a dry run would create (a linked or
/// copied skill); see [`plan_directory`].
pub const DIRECTORY_MARKER: &[u8] = b"(directory)\n";

/// Records that a dry run would create (`present`) or remove a directory.
pub fn plan_directory(path: &Path, present: bool) {
    record(path, present.then(|| DIRECTORY_MARKER.to_vec()));
}

/// Overlay state of `path`: `Some(Some(bytes))` written, `Some(None)`
/// deleted, `None` not touched (or no dry run).
fn overlaid(path: &Path) -> Option<Option<Vec<u8>>> {
    OVERLAY.with(|o| {
        o.borrow()
            .as_ref()
            .and_then(|overlay| overlay.files.get(path).cloned())
    })
}

fn not_found(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("{} (deleted in dry run)", path.display()),
    )
}

/// Overlay-aware [`std::fs::read`].
pub fn read<P: AsRef<Path>>(path: P) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    match overlaid(path) {
        Some(Some(bytes)) => Ok(bytes),
        Some(None) => Err(not_found(path)),
        None => std::fs::read(path),
    }
}

/// Overlay-aware [`std::fs::read_to_string`].
pub fn read_to_string<P: AsRef<Path>>(path: P) -> io::Result<String> {
    let path = path.as_ref();
    match overlaid(path) {
        Some(Some(bytes)) => {
            String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }
        Some(None) => Err(not_found(path)),
        None => std::fs::read_to_string(path),
    }
}

/// Overlay-aware `Path::exists`.
pub fn exists<P: AsRef<Path>>(path: P) -> bool {
    let path = path.as_ref();
    match overlaid(path) {
        Some(content) => content.is_some(),
        None => path.exists(),
    }
}

/// Overlay-aware [`std::fs::remove_file`].
pub fn remove_file<P: AsRef<Path>>(path: P) -> io::Result<()> {
    let path = path.as_ref();
    if active() {
        if !exists(path) {
            return Err(not_found(path));
        }
        record(path, None);
        return Ok(());
    }
    std::fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_records_writes_and_reads_see_them() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.json");
        let b = dir.path().join("b.json");
        std::fs::write(&b, "disk").unwrap();

        let ((), writes) = capture(|| {
            crate::config::atomic_write(&a, b"one").unwrap();
            crate::config::atomic_write(&a, b"two").unwrap();
            assert_eq!(read_to_string(&a).unwrap(), "two");
            assert!(exists(&a));
            remove_file(&b).unwrap();
            assert!(!exists(&b));
            assert!(read(&b).is_err());
        });

        assert!(!a.exists(), "nothing written to disk");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "disk");
        assert_eq!(
            writes,
            vec![
                PlannedWrite {
                    path: a,
                    content: Some(b"two".to_vec())
                },
                PlannedWrite {
                    path: b,
                    content: None
                },
            ]
        );
        assert!(!active());
    }
}
