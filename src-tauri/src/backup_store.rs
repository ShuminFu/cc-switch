//! One store for the pre-write backups cc-switch keeps of files it rewrites
//! (CCS-610): live config files before a switch, Hermes `config.yaml`,
//! OpenClaw `openclaw.json` and the env-variable cleanup backups.
//!
//! Every namespace is a directory under `~/.cc-switch/` (the historical
//! locations are kept, so existing backups stay listed and restorable). A
//! backup is a plain copy named `<series><timestamp>.<ext>`; a namespace can
//! hold several series (one per live file). All of them:
//! - are written 0600 in a 0700 directory (they can hold API keys),
//! - are pruned to the one user-facing retention setting
//!   ([`crate::settings::effective_backup_retain_count`]) per series,
//! - can be listed, restored and pinned (a pinned backup is never pruned).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::AppError;

const PINS_FILE: &str = "pins.json";

/// One stored backup.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    /// File name inside the namespace directory; stable identifier.
    pub id: String,
    pub series: String,
    pub path: PathBuf,
    pub size: u64,
    /// Seconds since the Unix epoch (file modification time).
    pub created_at: i64,
    pub pinned: bool,
}

/// A namespace of backups (one directory).
#[derive(Debug, Clone)]
pub struct BackupStore {
    namespace: String,
    dir: PathBuf,
}

impl BackupStore {
    /// Store rooted at an explicit directory (tests, custom locations).
    pub fn at(namespace: impl Into<String>, dir: impl Into<PathBuf>) -> Self {
        Self {
            namespace: namespace.into(),
            dir: dir.into(),
        }
    }

    /// Live files of an app before a switch overwrites them
    /// (`~/.cc-switch/live-backups/<app>/`).
    pub fn live(app: &str) -> Self {
        Self::at(
            format!("live/{app}"),
            crate::config::get_app_config_dir()
                .join("live-backups")
                .join(app),
        )
    }

    /// Hermes `config.yaml` (`~/.cc-switch/backups/hermes/`).
    pub fn hermes() -> Self {
        Self::at(
            "hermes",
            crate::config::get_app_config_dir()
                .join("backups")
                .join("hermes"),
        )
    }

    /// Env-variable cleanup backups (`<backups>/env/`; they hold the
    /// deleted values, so they live apart from other `*.json` backups).
    pub fn env(backups_root: &Path) -> Self {
        Self::at("env", backups_root.join("env"))
    }

    /// OpenClaw `openclaw.json` (`~/.cc-switch/backups/openclaw/`).
    pub fn openclaw() -> Self {
        Self::at(
            "openclaw",
            crate::config::get_app_config_dir()
                .join("backups")
                .join("openclaw"),
        )
    }

    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Writes `bytes` as a new backup of `series` (`<series><stamp>.<ext>`),
    /// then prunes the series to the retention setting. Never overwrites an
    /// existing backup.
    pub fn save(&self, series: &str, ext: &str, bytes: &[u8]) -> Result<BackupEntry, AppError> {
        self.save_with_retain(series, ext, bytes, retain_count())
    }

    pub(crate) fn save_with_retain(
        &self,
        series: &str,
        ext: &str,
        bytes: &[u8],
        retain: usize,
    ) -> Result<BackupEntry, AppError> {
        self.save_with_inner(series, ext, retain, |_| Ok(bytes.to_vec()))
    }

    /// Like [`Self::save`], for content that has to know its own backup path
    /// (e.g. a manifest recording where it is stored).
    pub fn save_with(
        &self,
        series: &str,
        ext: &str,
        content: impl FnOnce(&Path) -> Result<Vec<u8>, AppError>,
    ) -> Result<BackupEntry, AppError> {
        self.save_with_inner(series, ext, retain_count(), content)
    }

    fn save_with_inner(
        &self,
        series: &str,
        ext: &str,
        retain: usize,
        content: impl FnOnce(&Path) -> Result<Vec<u8>, AppError>,
    ) -> Result<BackupEntry, AppError> {
        if !crate::dry_run::active() {
            crate::database::private_fs::create_private_dir_all(&self.dir)?;
        }
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S%3f");
        let mut id = format!("{series}{stamp}.{ext}");
        let mut counter = 1;
        while self.dir.join(&id).exists() {
            id = format!("{series}{stamp}_{counter}.{ext}");
            counter += 1;
        }
        let path = self.dir.join(&id);
        let bytes = content(&path)?;
        // A switch preview (CCS-716) neither writes nor prunes backups.
        if crate::dry_run::active() {
            return Ok(BackupEntry {
                id,
                series: series.to_string(),
                path,
                size: bytes.len() as u64,
                created_at: chrono::Utc::now().timestamp(),
                pinned: false,
            });
        }
        crate::config::atomic_write_with_mode(&path, &bytes, 0o600)?;
        self.prune_series(series, ext, retain);
        self.entry(&id, series)
            .ok_or_else(|| AppError::Message(format!("backup {} vanished", path.display())))
    }

    fn entry(&self, id: &str, series: &str) -> Option<BackupEntry> {
        let path = self.dir.join(id);
        let meta = fs::metadata(&path).ok()?;
        let created_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or_default();
        Some(BackupEntry {
            id: id.to_string(),
            series: series.to_string(),
            path,
            size: meta.len(),
            created_at,
            pinned: self.pins().contains(id),
        })
    }

    /// Backups of `series` with extension `ext`, oldest first.
    fn series_entries(&self, series: &str, exts: &[&str]) -> Vec<BackupEntry> {
        let Ok(read) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut entries: Vec<BackupEntry> = read
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| {
                name.starts_with(series)
                    && exts
                        .iter()
                        .any(|ext| name.len() > series.len() && name.ends_with(&format!(".{ext}")))
            })
            .filter_map(|name| self.entry(&name, series))
            .collect();
        entries.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        entries
    }

    /// Every backup of `series`, newest first.
    pub fn list(&self, series: &str, ext: &str) -> Vec<BackupEntry> {
        let mut entries = self.series_entries(series, &[ext]);
        entries.reverse();
        entries
    }

    /// Deletes the oldest unpinned backups of a series beyond `retain`.
    pub(crate) fn prune_series(&self, series: &str, ext: &str, retain: usize) {
        self.prune_series_exts(series, &[ext], retain);
    }

    pub(crate) fn prune_series_exts(&self, series: &str, exts: &[&str], retain: usize) {
        let retain = retain.max(1);
        let unpinned: Vec<BackupEntry> = self
            .series_entries(series, exts)
            .into_iter()
            .filter(|e| !e.pinned)
            .collect();
        if unpinned.len() <= retain {
            return;
        }
        let excess = unpinned.len() - retain;
        for entry in unpinned.into_iter().take(excess) {
            if let Err(err) = fs::remove_file(&entry.path) {
                log::warn!(
                    "Failed to prune {} backup {}: {err}",
                    self.namespace,
                    entry.path.display()
                );
            }
        }
    }

    fn checked_path(&self, id: &str) -> Result<PathBuf, AppError> {
        let valid = !id.is_empty()
            && id != PINS_FILE
            && !id.contains(['/', '\\'])
            && !id.starts_with('.')
            && Path::new(id).file_name().and_then(|n| n.to_str()) == Some(id);
        if !valid {
            return Err(AppError::InvalidInput(format!("invalid backup id: {id}")));
        }
        let path = self.dir.join(id);
        if !path.is_file() {
            return Err(AppError::Message(format!(
                "backup {id} not found in {}",
                self.namespace
            )));
        }
        Ok(path)
    }

    /// Copies backup `id` over `target` (atomic replace, keeps a symlinked
    /// target a symlink).
    pub fn restore(&self, id: &str, target: &Path) -> Result<(), AppError> {
        let path = self.checked_path(id)?;
        let bytes = fs::read(&path).map_err(|e| AppError::io(&path, e))?;
        crate::config::atomic_write(target, &bytes)
    }

    /// Deletes backup `id` (and its pin).
    pub fn remove(&self, id: &str) -> Result<(), AppError> {
        let path = self.checked_path(id)?;
        fs::remove_file(&path).map_err(|e| AppError::io(&path, e))?;
        if self.pins().contains(id) {
            self.set_pinned_unchecked(id, false)?;
        }
        Ok(())
    }

    /// Reads backup `id`.
    pub fn read(&self, id: &str) -> Result<Vec<u8>, AppError> {
        let path = self.checked_path(id)?;
        fs::read(&path).map_err(|e| AppError::io(&path, e))
    }

    fn pins(&self) -> BTreeSet<String> {
        fs::read_to_string(self.dir.join(PINS_FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Pins (never pruned) or unpins backup `id`.
    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<(), AppError> {
        self.checked_path(id)?;
        self.set_pinned_unchecked(id, pinned)
    }

    fn set_pinned_unchecked(&self, id: &str, pinned: bool) -> Result<(), AppError> {
        let mut pins = self.pins();
        let changed = if pinned {
            pins.insert(id.to_string())
        } else {
            pins.remove(id)
        };
        if !changed {
            return Ok(());
        }
        // Drop pins of backups that no longer exist.
        pins.retain(|p| self.dir.join(p).is_file());
        let json = serde_json::to_string_pretty(&pins)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        crate::config::atomic_write_with_mode(&self.dir.join(PINS_FILE), json.as_bytes(), 0o600)
    }
}

/// The one retention setting (Settings → backups), shared by every namespace.
pub fn retain_count() -> usize {
    crate::settings::effective_backup_retain_count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, BackupStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = BackupStore::at("test", dir.path().join("ns"));
        (dir, store)
    }

    #[test]
    fn save_is_private_unique_and_listed_newest_first() {
        let (_tmp, store) = store();
        let a = store
            .save_with_retain("settings.json.", "bak", b"a", 10)
            .unwrap();
        let b = store
            .save_with_retain("settings.json.", "bak", b"b", 10)
            .unwrap();
        assert_ne!(a.id, b.id);
        assert!(a.id.starts_with("settings.json.") && a.id.ends_with(".bak"));
        let listed = store.list("settings.json.", "bak");
        assert_eq!(listed.len(), 2);
        assert_eq!(store.read(&listed[0].id).unwrap(), b"b");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&a.path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            let dir_mode = fs::metadata(store.dir()).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
        }
    }

    #[test]
    fn retention_is_per_series_and_skips_pinned() {
        let (_tmp, store) = store();
        let first = store
            .save_with_retain("config.toml.", "bak", b"0", 100)
            .unwrap();
        store.set_pinned(&first.id, true).unwrap();
        for i in 1..6 {
            store
                .save_with_retain("config.toml.", "bak", format!("{i}").as_bytes(), 100)
                .unwrap();
        }
        store
            .save_with_retain("auth.json.", "bak", b"x", 100)
            .unwrap();
        store.prune_series("config.toml.", "bak", 2);

        let left = store.list("config.toml.", "bak");
        let contents: Vec<Vec<u8>> = left.iter().map(|e| store.read(&e.id).unwrap()).collect();
        assert_eq!(contents, vec![b"5".to_vec(), b"4".to_vec(), b"0".to_vec()]);
        assert!(left.iter().any(|e| e.pinned && e.id == first.id));
        assert_eq!(
            store.list("auth.json.", "bak").len(),
            1,
            "other series kept"
        );

        store.set_pinned(&first.id, false).unwrap();
        store.prune_series("config.toml.", "bak", 2);
        assert_eq!(store.list("config.toml.", "bak").len(), 2);
    }

    #[test]
    fn restore_copies_back_and_rejects_bad_ids() {
        let (tmp, store) = store();
        let entry = store
            .save_with_retain("hermes_", "yaml", b"old: 1\n", 10)
            .unwrap();
        let target = tmp.path().join("config.yaml");
        fs::write(&target, "new: 2\n").unwrap();
        store.restore(&entry.id, &target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "old: 1\n");

        for bad in ["", "../x", "a/b", PINS_FILE, ".hidden", "missing.yaml"] {
            assert!(store.restore(bad, &target).is_err(), "{bad}");
        }
    }
}
