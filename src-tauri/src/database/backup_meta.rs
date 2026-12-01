//! Backup browser metadata (DB-F1).
//!
//! Pins and notes live in a sidecar `backups/backup-meta.json` instead of the
//! database, so they survive a restore (which replaces the database) and need
//! no schema migration. The per-backup schema version, content counts and
//! "contains logs" flag are read from the backup file itself.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use super::content_summary::ContentSummary;
use crate::error::AppError;

pub(crate) const BACKUP_META_FILE: &str = "backup-meta.json";
const MAX_NOTE_CHARS: usize = 500;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupMetaEntry {
    #[serde(default)]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl BackupMetaEntry {
    fn is_empty(&self) -> bool {
        !self.pinned && self.note.is_none()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct BackupMetaStore {
    #[serde(default)]
    pub entries: BTreeMap<String, BackupMetaEntry>,
}

impl BackupMetaStore {
    /// Missing or unreadable sidecar = no metadata (never fails a listing).
    pub fn load(dir: &Path) -> Self {
        std::fs::read(dir.join(BACKUP_META_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&mut self, dir: &Path) -> Result<(), AppError> {
        self.entries.retain(|_, e| !e.is_empty());
        let path = dir.join(BACKUP_META_FILE);
        if self.entries.is_empty() {
            if path.exists() {
                std::fs::remove_file(&path).map_err(|e| AppError::io(&path, e))?;
            }
            return Ok(());
        }
        std::fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|source| AppError::JsonSerialize { source })?;
        crate::config::atomic_write(&path, &bytes)
    }

    pub fn get(&self, filename: &str) -> BackupMetaEntry {
        self.entries.get(filename).cloned().unwrap_or_default()
    }

    pub fn set(&mut self, filename: &str, pinned: bool, note: Option<String>) {
        let note = note
            .map(|n| n.trim().chars().take(MAX_NOTE_CHARS).collect::<String>())
            .filter(|n| !n.is_empty());
        self.entries
            .insert(filename.to_string(), BackupMetaEntry { pinned, note });
    }

    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(entry) = self.entries.remove(old) {
            self.entries.insert(new.to_string(), entry);
        }
    }

    pub fn remove(&mut self, filename: &str) {
        self.entries.remove(filename);
    }

    pub fn pinned(&self) -> HashSet<String> {
        self.entries
            .iter()
            .filter(|(_, e)| e.pinned)
            .map(|(name, _)| name.clone())
            .collect()
    }
}

/// What a backup file contains, read without modifying it.
#[derive(Debug, Default)]
pub(crate) struct BackupInspection {
    pub schema_version: Option<i32>,
    pub contains_logs: bool,
    pub summary: Option<ContentSummary>,
}

pub(crate) fn inspect_backup(path: &Path) -> BackupInspection {
    let Ok(conn) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return BackupInspection::default();
    };
    let schema_version = conn
        .query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
        .ok();
    let has_rows = |table: &str| -> bool {
        conn.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM \"{table}\")"),
            [],
            |r| r.get::<_, bool>(0),
        )
        .unwrap_or(false)
    };
    let contains_logs = has_rows("proxy_request_logs") || has_rows("stream_check_logs");
    // A file that is not a CC Switch database has no providers table at all
    let looks_valid = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'providers')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .unwrap_or(false);
    BackupInspection {
        schema_version,
        contains_logs,
        summary: looks_valid.then(|| ContentSummary::from_conn(&conn)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_store_round_trip_rename_and_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = BackupMetaStore::load(dir.path());
        assert!(store.entries.is_empty());
        store.set("a.db", true, Some("  before upgrade  ".into()));
        store.set("b.db", false, Some("   ".into()));
        store.save(dir.path()).unwrap();

        let mut loaded = BackupMetaStore::load(dir.path());
        assert_eq!(loaded.get("a.db").note.as_deref(), Some("before upgrade"));
        assert!(loaded.get("a.db").pinned);
        assert!(
            !loaded.entries.contains_key("b.db"),
            "empty entries dropped"
        );
        assert_eq!(loaded.pinned(), HashSet::from(["a.db".to_string()]));

        loaded.rename("a.db", "c.db");
        loaded.save(dir.path()).unwrap();
        let mut renamed = BackupMetaStore::load(dir.path());
        assert!(renamed.get("c.db").pinned);
        assert!(!renamed.get("a.db").pinned);

        renamed.remove("c.db");
        renamed.save(dir.path()).unwrap();
        assert!(!dir.path().join(BACKUP_META_FILE).exists());
    }

    #[test]
    fn inspect_reads_version_counts_and_logs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "PRAGMA user_version = 7;
                 CREATE TABLE providers (id TEXT); INSERT INTO providers VALUES ('p');
                 CREATE TABLE proxy_request_logs (id TEXT); INSERT INTO proxy_request_logs VALUES ('r');",
            )
            .unwrap();
        }
        let info = inspect_backup(&path);
        assert_eq!(info.schema_version, Some(7));
        assert!(info.contains_logs);
        assert_eq!(info.summary.unwrap().providers, 1);

        let missing = inspect_backup(&dir.path().join("missing.db"));
        assert!(missing.summary.is_none());
    }
}
