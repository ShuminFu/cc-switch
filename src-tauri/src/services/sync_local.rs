//! Device-local sync configuration (TS-01..TS-06).
//!
//! Stored in `~/.cc-switch/sync-local.json`, next to (not inside) the
//! database, because none of it may travel with a sync snapshot: the device
//! id identifies *this* machine in the per-record change log, and the backup
//! folder / git repository / sync folder paths only make sense here.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::AppError;

const FILE_NAME: &str = "sync-local.json";
const BACKUP_PASSPHRASE_ACCOUNT: &str = "settings/backup_passphrase";

/// CL-06: sync through a folder that a cloud client (iCloud Drive, Dropbox,
/// OneDrive) or a network share keeps in step between machines. The path is
/// specific to this machine, so it lives here and never travels.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSyncConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub path: String,
    /// Merge-sync after local changes (like WebDAV/S3 auto sync).
    #[serde(default = "default_true")]
    pub auto_sync: bool,
    #[serde(default)]
    pub status: crate::settings::WebDavSyncStatus,
}

/// Scheduled encrypted backups to a user folder (TS-06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledBackupConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub folder: String,
    #[serde(default = "default_backup_interval")]
    pub interval_hours: u32,
    #[serde(default = "default_backup_retain")]
    pub retain: u32,
    /// Keychain reference (or plaintext when no keychain is available).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_backup_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

fn default_backup_interval() -> u32 {
    24
}
fn default_backup_retain() -> u32 {
    7
}

impl Default for ScheduledBackupConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            folder: String::new(),
            interval_hours: default_backup_interval(),
            retain: default_backup_retain(),
            passphrase: None,
            last_backup_at: None,
            last_error: None,
        }
    }
}

/// Git-backed configuration export (TS-04).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitExportConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub repo_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_export_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSyncConfig {
    #[serde(default)]
    pub device_id: String,
    /// CA-12: the removed `syncMode` preference (`"merge"` / `"snapshot"`).
    /// Read only so [`migrate_legacy`] can drop it; never written back.
    #[serde(default, rename = "syncMode", skip_serializing)]
    pub legacy_sync_mode: Option<String>,
    /// TS-02: poll the remote manifest in the background.
    #[serde(default = "default_true")]
    pub background_poll: bool,
    #[serde(default = "default_poll_minutes")]
    pub poll_interval_minutes: u32,
    /// TS-05: the passphrase rotation (`passphraseRotatedAt` of a remote
    /// manifest) this device already knows about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_passphrase_rotation: Option<String>,
    #[serde(default)]
    pub scheduled_backup: ScheduledBackupConfig,
    #[serde(default)]
    pub git_export: GitExportConfig,
    #[serde(default)]
    pub folder_sync: FolderSyncConfig,
}

fn default_true() -> bool {
    true
}
fn default_poll_minutes() -> u32 {
    10
}

impl Default for LocalSyncConfig {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            legacy_sync_mode: None,
            background_poll: true,
            poll_interval_minutes: default_poll_minutes(),
            known_passphrase_rotation: None,
            scheduled_backup: ScheduledBackupConfig::default(),
            git_export: GitExportConfig::default(),
            folder_sync: FolderSyncConfig::default(),
        }
    }
}

/// What the UI sees and edits (no secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct SyncPreferences {
    pub device_id: String,
    pub background_poll: bool,
    pub poll_interval_minutes: u32,
}

fn lock() -> &'static Mutex<()> {
    static LOCK: Mutex<()> = Mutex::new(());
    &LOCK
}

fn path() -> PathBuf {
    crate::config::get_app_config_dir().join(FILE_NAME)
}

fn read_file() -> LocalSyncConfig {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_file(cfg: &LocalSyncConfig) -> Result<(), AppError> {
    let p = path();
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write(&p, json.as_bytes())
}

/// CA-12: the whole-snapshot sync mode was removed one release after TS-01.
/// A config that still names it is moved to the record merge (the only
/// mode). Returns whether anything changed.
pub(crate) fn migrate_legacy(cfg: &mut LocalSyncConfig) -> bool {
    match cfg.legacy_sync_mode.take() {
        Some(mode) => {
            if mode == "snapshot" {
                log::info!("[sync] snapshot sync mode was removed; using merge sync");
            }
            true
        }
        None => false,
    }
}

/// Current config; generates and persists a device id on first use and
/// migrates removed preferences (CA-12).
pub fn load() -> LocalSyncConfig {
    let _g = lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = read_file();
    let mut dirty = migrate_legacy(&mut cfg);
    if cfg.device_id.is_empty() {
        cfg.device_id = uuid::Uuid::new_v4().to_string();
        dirty = true;
    }
    if dirty {
        if let Err(e) = write_file(&cfg) {
            log::warn!("[sync] failed to persist sync config: {e}");
        }
    }
    cfg
}

/// Read-modify-write the config.
pub fn update<R>(f: impl FnOnce(&mut LocalSyncConfig) -> R) -> Result<R, AppError> {
    let _g = lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = read_file();
    migrate_legacy(&mut cfg);
    if cfg.device_id.is_empty() {
        cfg.device_id = uuid::Uuid::new_v4().to_string();
    }
    let r = f(&mut cfg);
    write_file(&cfg)?;
    Ok(r)
}

pub fn device_id() -> String {
    load().device_id
}

pub fn preferences() -> SyncPreferences {
    let cfg = load();
    SyncPreferences {
        device_id: cfg.device_id,
        background_poll: cfg.background_poll,
        poll_interval_minutes: cfg.poll_interval_minutes,
    }
}

pub fn set_preferences(p: &SyncPreferences) -> Result<SyncPreferences, AppError> {
    update(|cfg| {
        cfg.background_poll = p.background_poll;
        cfg.poll_interval_minutes = p.poll_interval_minutes.clamp(1, 24 * 60);
    })?;
    Ok(preferences())
}

/// Store the backup passphrase (keychain when available). `None` clears it.
pub fn set_backup_passphrase(passphrase: Option<&str>) -> Result<(), AppError> {
    let stored = passphrase
        .filter(|p| !p.is_empty())
        .map(|p| crate::secrets::protect_str(BACKUP_PASSPHRASE_ACCOUNT, p));
    update(|cfg| {
        if let Some(old) = cfg.scheduled_backup.passphrase.take() {
            if stored.as_deref() != Some(old.as_str()) {
                crate::secrets::forget(&old);
            }
        }
        cfg.scheduled_backup.passphrase = stored;
    })
}

pub fn backup_passphrase() -> Option<String> {
    load()
        .scheduled_backup
        .passphrase
        .map(|p| crate::secrets::reveal_str(&p))
        .filter(|p| !p.is_empty() && !crate::secrets::is_ref(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    #[serial]
    fn device_id_is_generated_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        let a = device_id();
        assert!(!a.is_empty());
        assert_eq!(device_id(), a);
        let prefs = set_preferences(&SyncPreferences {
            device_id: "ignored".into(),
            background_poll: false,
            poll_interval_minutes: 0,
        })
        .unwrap();
        assert_eq!(prefs.device_id, a);
        assert_eq!(prefs.poll_interval_minutes, 1);
    }

    #[test]
    #[serial]
    fn backup_passphrase_round_trips_through_the_keychain() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::secrets::install_memory_for_tests();
        set_backup_passphrase(Some("hunter2-long")).unwrap();
        let raw = std::fs::read_to_string(dir.path().join(".cc-switch").join(FILE_NAME)).unwrap();
        assert!(!raw.contains("hunter2-long"));
        assert_eq!(backup_passphrase().as_deref(), Some("hunter2-long"));
        set_backup_passphrase(None).unwrap();
        assert_eq!(backup_passphrase(), None);
    }
}
