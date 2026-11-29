//! RAII clean-up for directories created by skill operations (CCS-209).
//!
//! Temporary checkouts use `tempfile::TempDir`; directories that are created
//! at their final location (restores, backups, staged copies) use
//! [`DirCleanup`], which removes the directory on drop unless the operation
//! completed and called [`DirCleanup::disarm`]. Every `?`/early return
//! therefore cleans up without hand-written `remove_dir_all` calls.

use std::path::{Path, PathBuf};

#[must_use = "the directory is removed as soon as the guard is dropped"]
pub(crate) struct DirCleanup {
    path: PathBuf,
    armed: bool,
}

impl DirCleanup {
    pub(crate) fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            armed: true,
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Keep the directory: the operation succeeded.
    pub(crate) fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for DirCleanup {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let result = match std::fs::symlink_metadata(&self.path) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&self.path),
            Ok(_) => std::fs::remove_file(&self.path),
            Err(_) => return,
        };
        if let Err(e) = result {
            log::warn!("清理临时目录失败 {}: {e}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_on_drop_unless_disarmed() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a");
        std::fs::create_dir_all(a.join("nested")).unwrap();
        drop(DirCleanup::new(&a));
        assert!(!a.exists());

        let b = root.path().join("b");
        std::fs::create_dir_all(&b).unwrap();
        DirCleanup::new(&b).disarm();
        assert!(b.exists());

        // Missing path: nothing to do, no panic.
        drop(DirCleanup::new(root.path().join("missing")));
    }

    #[test]
    fn cleans_up_on_error_return() {
        fn op(path: &Path) -> anyhow::Result<()> {
            let guard = DirCleanup::new(path);
            std::fs::create_dir_all(guard.path())?;
            std::fs::write(guard.path().join("f"), "x")?;
            anyhow::bail!("boom");
        }
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("t");
        assert!(op(&target).is_err());
        assert!(!target.exists());
    }
}
