//! Folder sync transport (CL-06): merge sync through a folder that iCloud
//! Drive, Dropbox, OneDrive or a network share keeps in step between
//! machines.
//!
//! The folder holds the same files as a WebDAV/S3 remote (`manifest.json`,
//! `db.sql`, …, encrypted with the sync passphrase). Writes go to a temp
//! file in the same folder and are renamed over the target, so a cloud
//! client never uploads a half-written file. A lock file
//! (`.cc-switch-sync.lock`) keeps two machines that share a network folder
//! from merging at the same moment; a lock older than
//! [`LOCK_STALE_SECS`] is treated as abandoned.
//!
//! Cloud clients resolve simultaneous edits by keeping both files
//! (`manifest (1).json`, `db (Laptop's conflicted copy 2026-01-02).sql`,
//! `manifest-DESKTOP-1.json`, `manifest 2.json`). Those copies are never
//! read; they are listed by [`conflict_copies`] and shown to the user so
//! they can be deleted.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{channel, Receiver, Sender};

use crate::error::AppError;

use super::sync_local::{self, FolderSyncConfig};
use super::sync_protocol::{
    localized, REMOTE_CHANGELOG, REMOTE_DB_SQL, REMOTE_DEVICES, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
};
use super::sync_transport::{BoxFut, RemoteFile, SyncTransport, TransportLock};

pub(crate) const LOCK_FILE: &str = ".cc-switch-sync.lock";
/// A lock this old was left by a crashed or disconnected machine.
pub(crate) const LOCK_STALE_SECS: u64 = 10 * 60;

/// Files a remote may hold (conflict copies are looked for next to them).
const KNOWN_FILES: &[&str] = &[
    REMOTE_MANIFEST,
    REMOTE_DB_SQL,
    REMOTE_SKILLS_ZIP,
    REMOTE_CHANGELOG,
    REMOTE_DEVICES,
];

pub(crate) struct FolderTransport {
    root: PathBuf,
    device_id: String,
}

impl FolderTransport {
    pub fn new(root: impl Into<PathBuf>, device_id: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            device_id: device_id.into(),
        }
    }

    fn file(&self, name: &str) -> Result<PathBuf, AppError> {
        let plain = !name.is_empty()
            && !name.starts_with('.')
            && !name.contains(['/', '\\'])
            && name != "..";
        if !plain {
            return Err(AppError::InvalidInput(format!(
                "invalid sync file name: {name}"
            )));
        }
        Ok(self.root.join(name))
    }
}

fn io_err(path: &Path, e: std::io::Error) -> AppError {
    AppError::io(path, e)
}

/// Write `bytes` to a temp file next to `path`, flush it, then rename it
/// over `path` (atomic on the same file system).
fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let dir = path
        .parent()
        .ok_or_else(|| AppError::InvalidInput("sync file has no folder".into()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp).map_err(|e| io_err(&tmp, e))?;
        f.write_all(bytes).map_err(|e| io_err(&tmp, e))?;
        f.sync_all().map_err(|e| io_err(&tmp, e))?;
        drop(f);
        std::fs::rename(&tmp, path).map_err(|e| io_err(path, e))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LockInfo {
    device_id: String,
    acquired_at: i64,
}

/// Held while a merge runs; removes the lock file when dropped.
pub(crate) struct FolderLock {
    path: PathBuf,
}

impl Drop for FolderLock {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            log::debug!("[sync] folder lock removal failed: {e}");
        }
    }
}

fn lock_age(path: &Path) -> Option<Duration> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    SystemTime::now().duration_since(modified).ok()
}

/// Take the folder lock, or fail with `sync.folder_locked` when another
/// machine holds a fresh one.
pub(crate) fn acquire_lock(root: &Path, device_id: &str) -> Result<FolderLock, AppError> {
    let path = root.join(LOCK_FILE);
    for _ in 0..2 {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                let info = LockInfo {
                    device_id: device_id.to_string(),
                    acquired_at: chrono::Utc::now().timestamp_millis(),
                };
                let text =
                    serde_json::to_vec(&info).map_err(|e| AppError::JsonSerialize { source: e })?;
                f.write_all(&text).map_err(|e| io_err(&path, e))?;
                return Ok(FolderLock { path });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let holder: Option<LockInfo> = std::fs::read(&path)
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok());
                let stale =
                    lock_age(&path).is_some_and(|age| age >= Duration::from_secs(LOCK_STALE_SECS));
                // Our own lock from a crashed run is not a reason to wait.
                let ours = holder.as_ref().is_some_and(|h| h.device_id == device_id);
                if stale || ours {
                    let _ = std::fs::remove_file(&path);
                    continue;
                }
                let by = holder.map(|h| h.device_id).unwrap_or_default();
                return Err(localized(
                    "sync.folder_locked",
                    format!("同步文件夹正被另一台设备（{by}）使用，请稍后重试"),
                    format!(
                        "Another device ({by}) is syncing through this folder; try again shortly."
                    ),
                ));
            }
            Err(e) => return Err(io_err(&path, e)),
        }
    }
    Err(localized(
        "sync.folder_locked",
        "无法获取同步文件夹锁",
        "Could not lock the sync folder.",
    ))
}

impl SyncTransport for FolderTransport {
    fn label(&self) -> &'static str {
        "Folder"
    }

    fn get<'a>(&'a self, name: &'a str, max_bytes: usize) -> BoxFut<'a, RemoteFile> {
        Box::pin(async move {
            let path = self.file(name)?;
            let meta = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(io_err(&path, e)),
            };
            if meta.len() > max_bytes as u64 {
                return Err(localized(
                    "sync.remote_too_large",
                    format!("同步文件过大: {name}"),
                    format!("Sync file is too large: {name}"),
                ));
            }
            let bytes = std::fs::read(&path).map_err(|e| io_err(&path, e))?;
            Ok(Some((bytes, None)))
        })
    }

    fn put<'a>(&'a self, name: &'a str, bytes: Vec<u8>, _ct: &'a str) -> BoxFut<'a, ()> {
        Box::pin(async move { write_atomically(&self.file(name)?, &bytes) })
    }

    fn prepare(&self) -> BoxFut<'_, ()> {
        Box::pin(
            async move { std::fs::create_dir_all(&self.root).map_err(|e| io_err(&self.root, e)) },
        )
    }

    fn lock(&self) -> BoxFut<'_, TransportLock> {
        Box::pin(async move {
            if !self.root.is_dir() {
                return Err(localized(
                    "sync.folder_missing",
                    format!("同步文件夹不存在: {}", self.root.display()),
                    format!("The sync folder does not exist: {}", self.root.display()),
                ));
            }
            let lock = acquire_lock(&self.root, &self.device_id)?;
            Ok(Some(Box::new(lock) as Box<dyn Send>))
        })
    }
}

// ─── Conflict copies ─────────────────────────────────────────

fn is_copy_marker(middle: &str) -> bool {
    let lower = middle.to_ascii_lowercase();
    if lower.contains("conflict") {
        return true; // Dropbox / Nextcloud / Syncthing ("sync-conflict")
    }
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if let Some(n) = middle
        .strip_prefix(" (")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return digits(n); // "manifest (1).json"
    }
    if let Some(n) = middle.strip_prefix(' ') {
        return digits(n); // iCloud: "manifest 2.json"
    }
    if let Some(host) = middle.strip_prefix('-') {
        // OneDrive: "manifest-DESKTOP-AB12.json"
        return !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    }
    false
}

/// Names of files in `root` that a cloud client created as conflict copies
/// of the sync files.
pub(crate) fn conflict_copies(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| {
            KNOWN_FILES.iter().any(|known| {
                if name == known {
                    return false;
                }
                let (stem, ext) = known.rsplit_once('.').unwrap_or((known, ""));
                let Some(rest) = name.strip_prefix(stem) else {
                    return false;
                };
                let Some(middle) = rest.strip_suffix(&format!(".{ext}")) else {
                    return false;
                };
                is_copy_marker(middle)
            })
        })
        .collect();
    out.sort();
    out
}

// ─── Settings ────────────────────────────────────────────────

/// What the UI shows and edits (CL-06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct FolderSyncSettings {
    pub enabled: bool,
    pub path: String,
    pub auto_sync: bool,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub last_sync_at: Option<i64>,
    pub last_error: Option<String>,
    /// Conflict copies the cloud client left in the folder.
    pub conflict_copies: Vec<String>,
}

fn to_settings(c: &FolderSyncConfig) -> FolderSyncSettings {
    FolderSyncSettings {
        enabled: c.enabled,
        path: c.path.clone(),
        auto_sync: c.auto_sync,
        last_sync_at: c.status.last_sync_at,
        last_error: c.status.last_error.clone(),
        conflict_copies: if c.path.is_empty() {
            Vec::new()
        } else {
            conflict_copies(Path::new(&c.path))
        },
    }
}

pub fn settings() -> FolderSyncSettings {
    to_settings(&sync_local::load().folder_sync)
}

pub fn set_settings(
    enabled: bool,
    path: String,
    auto_sync: bool,
) -> Result<FolderSyncSettings, AppError> {
    let path = path.trim().to_string();
    if enabled {
        let p = Path::new(&path);
        if path.is_empty() || !p.is_absolute() {
            return Err(localized(
                "sync.folder_invalid",
                "请选择一个绝对路径的同步文件夹",
                "Choose an absolute folder path for folder sync.",
            ));
        }
        std::fs::create_dir_all(p).map_err(|e| io_err(p, e))?;
    }
    let cfg = sync_local::update(|c| {
        if c.folder_sync.path != path {
            c.folder_sync.status = Default::default();
        }
        c.folder_sync.enabled = enabled;
        c.folder_sync.path = path;
        c.folder_sync.auto_sync = auto_sync;
        c.folder_sync.clone()
    })?;
    Ok(to_settings(&cfg))
}

/// The enabled folder transport, if usable.
pub(crate) fn configured() -> Option<(FolderTransport, FolderSyncConfig)> {
    let cfg = sync_local::load();
    let f = cfg.folder_sync;
    if !f.enabled || f.path.trim().is_empty() || !Path::new(&f.path).is_dir() {
        return None;
    }
    Some((FolderTransport::new(&f.path, cfg.device_id), f))
}

pub(crate) fn sync_mutex() -> &'static tokio::sync::Mutex<()> {
    static M: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    M.get_or_init(|| tokio::sync::Mutex::new(()))
}

pub(crate) fn update_status(status: crate::settings::WebDavSyncStatus) -> Result<(), AppError> {
    sync_local::update(|c| c.folder_sync.status = status)
}

// ─── Auto sync after local changes ───────────────────────────

static DB_CHANGE_TX: OnceLock<Sender<String>> = OnceLock::new();

pub fn notify_db_changed(table: &str) {
    use super::webdav_auto_sync as w;
    if w::is_auto_sync_suppressed() || !w::should_trigger_for_table(table) {
        return;
    }
    if let Some(tx) = DB_CHANGE_TX.get() {
        let _ = w::enqueue_change_signal(tx, table);
    }
}

fn folder_is_active_with_auto_sync() -> bool {
    super::sync_transport::active()
        .is_some_and(|a| a.kind == super::sync_transport::TransportKind::Folder && a.auto_sync)
}

pub fn start_worker(db: Arc<crate::database::Database>, app: tauri::AppHandle) {
    if DB_CHANGE_TX.get().is_some() {
        return;
    }
    let (tx, rx) = channel::<String>(1);
    if DB_CHANGE_TX.set(tx).is_err() {
        return;
    }
    tauri::async_runtime::spawn(run_worker(db, rx, app));
}

async fn run_worker(
    db: Arc<crate::database::Database>,
    mut rx: Receiver<String>,
    app: tauri::AppHandle,
) {
    use super::webdav_auto_sync::auto_sync_wait_duration;
    while rx.recv().await.is_some() {
        let started = Instant::now();
        while let Some(wait) = auto_sync_wait_duration(started, Instant::now()) {
            match tokio::time::timeout(wait, rx.recv()).await {
                Ok(Some(_)) => {}
                Ok(None) => return,
                Err(_) => break,
            }
        }
        if !folder_is_active_with_auto_sync() {
            continue;
        }
        if let Err(e) = super::sync_poll::auto_merge(&db, &app).await {
            log::warn!("[sync] folder auto sync failed: {e}");
        }
    }
}

#[cfg(test)]
#[path = "sync_folder_tests.rs"]
mod tests;
