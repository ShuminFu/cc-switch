//! Storage of OAuth token blobs (CCS-209).
//!
//! The Copilot and Codex OAuth managers persist one JSON document each. They
//! used to carry their own copy of a temp-file-and-rename writer (with a
//! remove-then-rename step on Windows that could lose the file). Both now go
//! through [`SecureTokenStore`]; the file implementation writes atomically
//! via [`crate::config::atomic_write_with_mode`] (0600 on Unix, a single
//! replacing rename on Windows).

use std::io;
use std::path::{Path, PathBuf};

/// A store for one secret document (the serialized token store of a
/// provider).
pub trait SecureTokenStore: Send + Sync {
    /// Short backend identifier shown in the UI (`"file"`, `"keychain"`).
    #[allow(dead_code)] // surfaced in settings by the keychain backend (CCS-304)
    fn backend(&self) -> &'static str;
    /// The stored document, or `None` if nothing has been stored.
    fn load(&self) -> io::Result<Option<String>>;
    /// Replace the stored document.
    fn save(&self, content: &str) -> io::Result<()>;
    /// Remove the stored document (no error if it does not exist).
    fn delete(&self) -> io::Result<()>;
}

/// Plain file storage with owner-only permissions on Unix.
#[derive(Debug, Clone)]
pub struct FileTokenStore {
    path: PathBuf,
}

impl FileTokenStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[allow(dead_code)] // used by the keychain migration (CCS-304)
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl SecureTokenStore for FileTokenStore {
    fn backend(&self) -> &'static str {
        "file"
    }

    fn load(&self) -> io::Result<Option<String>> {
        match std::fs::read_to_string(&self.path) {
            Ok(content) => Ok(Some(content)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn save(&self, content: &str) -> io::Result<()> {
        crate::config::atomic_write_with_mode(&self.path, content.as_bytes(), 0o600)
            .map_err(|e| io::Error::other(e.to_string()))
    }

    fn delete(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_store_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileTokenStore::new(dir.path().join("nested").join("auth.json"));
        assert_eq!(store.load().unwrap(), None);
        store.save("{\"a\":1}").unwrap();
        assert_eq!(store.load().unwrap().as_deref(), Some("{\"a\":1}"));
        store.save("{\"a\":2}").unwrap();
        assert_eq!(store.load().unwrap().as_deref(), Some("{\"a\":2}"));
        // no temp files left behind
        assert_eq!(
            std::fs::read_dir(store.path().parent().unwrap())
                .unwrap()
                .count(),
            1
        );
        store.delete().unwrap();
        store.delete().unwrap();
        assert_eq!(store.load().unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn file_store_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.json");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        FileTokenStore::new(&path).save("new").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
