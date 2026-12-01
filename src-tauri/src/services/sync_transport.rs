//! Transport abstraction for the merge sync, background polling, device
//! list and passphrase rotation (TS-01/02/05): a remote folder of named
//! files. Implemented for WebDAV, S3, a local/cloud-drive folder (CL-06,
//! `sync_folder.rs`) and (tests) memory.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::AppError;
use crate::services::webdav::{ensure_remote_directories, get_bytes, put_bytes, WebDavAuth};
use crate::settings::{S3SyncSettings, WebDavSyncSettings, WebDavSyncStatus};

use super::sync_protocol::{RemoteLayout, REMOTE_MANIFEST};

pub(crate) type BoxFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, AppError>> + Send + 'a>>;

/// `(bytes, etag)` of a remote file.
pub(crate) type RemoteFile = Option<(Vec<u8>, Option<String>)>;

/// A guard held for the duration of one merge (released on drop), or
/// `None` for backends without a lock.
pub(crate) type TransportLock = Option<Box<dyn Send>>;

pub(crate) trait SyncTransport: Send + Sync {
    /// "WebDAV" / "S3" (activity payloads, logs).
    fn label(&self) -> &'static str;
    fn get<'a>(&'a self, name: &'a str, max_bytes: usize) -> BoxFut<'a, RemoteFile>;
    fn put<'a>(&'a self, name: &'a str, bytes: Vec<u8>, content_type: &'a str) -> BoxFut<'a, ()>;
    /// Create remote folders if the backend needs them.
    fn prepare(&self) -> BoxFut<'_, ()> {
        Box::pin(async { Ok(()) })
    }
    /// Exclusive access for one merge (CL-06 folder lock file).
    fn lock(&self) -> BoxFut<'_, TransportLock> {
        Box::pin(async { Ok(None) })
    }
}

// ─── WebDAV ──────────────────────────────────────────────────

pub(crate) struct WebDavTransport {
    settings: WebDavSyncSettings,
    auth: WebDavAuth,
    /// The manifest was only found in the legacy layout: read artifacts there.
    legacy_reads: AtomicBool,
}

impl WebDavTransport {
    pub fn new(settings: WebDavSyncSettings) -> Self {
        let auth = super::webdav_sync::auth_for(&settings);
        Self {
            settings,
            auth,
            legacy_reads: AtomicBool::new(false),
        }
    }

    fn url(&self, layout: RemoteLayout, name: &str) -> Result<String, AppError> {
        super::webdav_sync::remote_file_url(&self.settings, layout, name)
    }
}

impl SyncTransport for WebDavTransport {
    fn label(&self) -> &'static str {
        "WebDAV"
    }

    fn get<'a>(&'a self, name: &'a str, max_bytes: usize) -> BoxFut<'a, RemoteFile> {
        Box::pin(async move {
            let layout = if self.legacy_reads.load(Ordering::SeqCst) {
                RemoteLayout::Legacy
            } else {
                RemoteLayout::Current
            };
            let found = get_bytes(&self.url(layout, name)?, &self.auth, max_bytes).await?;
            if found.is_none() && name == REMOTE_MANIFEST && layout == RemoteLayout::Current {
                let legacy = get_bytes(
                    &self.url(RemoteLayout::Legacy, name)?,
                    &self.auth,
                    max_bytes,
                )
                .await?;
                if legacy.is_some() {
                    self.legacy_reads.store(true, Ordering::SeqCst);
                }
                return Ok(legacy);
            }
            Ok(found)
        })
    }

    fn put<'a>(&'a self, name: &'a str, bytes: Vec<u8>, content_type: &'a str) -> BoxFut<'a, ()> {
        Box::pin(async move {
            put_bytes(
                &self.url(RemoteLayout::Current, name)?,
                &self.auth,
                bytes,
                content_type,
            )
            .await
        })
    }

    fn prepare(&self) -> BoxFut<'_, ()> {
        Box::pin(async move {
            let segs =
                super::webdav_sync::remote_dir_segments(&self.settings, RemoteLayout::Current);
            ensure_remote_directories(&self.settings.base_url, &segs, &self.auth).await
        })
    }
}

// ─── S3 ──────────────────────────────────────────────────────

pub(crate) struct S3Transport {
    settings: S3SyncSettings,
}

impl S3Transport {
    pub fn new(settings: S3SyncSettings) -> Self {
        Self { settings }
    }
}

impl SyncTransport for S3Transport {
    fn label(&self) -> &'static str {
        "S3"
    }

    fn get<'a>(&'a self, name: &'a str, max_bytes: usize) -> BoxFut<'a, RemoteFile> {
        Box::pin(async move {
            let creds = super::s3_sync::creds_for(&self.settings);
            super::s3::get_object(
                &creds,
                &super::s3_sync::s3_key(&self.settings, name),
                max_bytes,
            )
            .await
        })
    }

    fn put<'a>(&'a self, name: &'a str, bytes: Vec<u8>, content_type: &'a str) -> BoxFut<'a, ()> {
        Box::pin(async move {
            let creds = super::s3_sync::creds_for(&self.settings);
            super::s3::put_object(
                &creds,
                &super::s3_sync::s3_key(&self.settings, name),
                bytes,
                content_type,
            )
            .await
        })
    }
}

// ─── Active transport ────────────────────────────────────────

/// Which configured backend is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransportKind {
    WebDav,
    S3,
    /// CL-06: a folder kept in step by a cloud client or network share.
    Folder,
}

pub(crate) struct ActiveTransport {
    pub kind: TransportKind,
    pub transport: Box<dyn SyncTransport>,
    pub status: WebDavSyncStatus,
    pub auto_sync: bool,
}

/// The enabled sync backend (WebDAV wins over S3, S3 over a folder).
pub(crate) fn active() -> Option<ActiveTransport> {
    if let Some(w) = crate::settings::get_webdav_sync_settings().filter(|w| w.enabled) {
        if w.validate().is_ok() {
            return Some(ActiveTransport {
                kind: TransportKind::WebDav,
                status: w.status.clone(),
                auto_sync: w.auto_sync,
                transport: Box::new(WebDavTransport::new(w)),
            });
        }
    }
    if let Some(s) = crate::settings::get_s3_sync_settings().filter(|s| s.enabled) {
        if s.validate().is_ok() {
            return Some(ActiveTransport {
                kind: TransportKind::S3,
                status: s.status.clone(),
                auto_sync: s.auto_sync,
                transport: Box::new(S3Transport::new(s)),
            });
        }
    }
    if let Some((transport, cfg)) = super::sync_folder::configured() {
        return Some(ActiveTransport {
            kind: TransportKind::Folder,
            status: cfg.status,
            auto_sync: cfg.auto_sync,
            transport: Box::new(transport),
        });
    }
    None
}

/// The per-backend sync lock (shared with the manual upload/download).
pub(crate) fn mutex_for(kind: TransportKind) -> &'static tokio::sync::Mutex<()> {
    match kind {
        TransportKind::WebDav => super::webdav_sync::sync_mutex(),
        TransportKind::S3 => super::s3_sync::sync_mutex(),
        TransportKind::Folder => super::sync_folder::sync_mutex(),
    }
}

/// Persist a successful sync for the backend.
pub(crate) fn persist_success(
    kind: TransportKind,
    manifest_hash: String,
    etag: Option<String>,
) -> Result<(), AppError> {
    let status = WebDavSyncStatus {
        last_sync_at: Some(chrono::Utc::now().timestamp()),
        last_error: None,
        last_error_source: None,
        last_local_manifest_hash: Some(manifest_hash.clone()),
        last_remote_manifest_hash: Some(manifest_hash),
        last_remote_etag: etag,
    };
    match kind {
        TransportKind::WebDav => crate::settings::update_webdav_sync_status(status),
        TransportKind::S3 => crate::settings::update_s3_sync_status(status),
        TransportKind::Folder => super::sync_folder::update_status(status),
    }
}

/// Persist a failed sync for the backend.
pub(crate) fn persist_error(
    kind: TransportKind,
    mut status: WebDavSyncStatus,
    error: &AppError,
    source: &str,
) {
    status.last_error = Some(error.to_string());
    status.last_error_source = Some(source.to_string());
    let _ = match kind {
        TransportKind::WebDav => crate::settings::update_webdav_sync_status(status),
        TransportKind::S3 => crate::settings::update_s3_sync_status(status),
        TransportKind::Folder => super::sync_folder::update_status(status),
    };
}

// ─── Memory (tests) ──────────────────────────────────────────

#[cfg(test)]
#[derive(Default)]
pub(crate) struct MemoryTransport {
    pub files: std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>,
    /// Names fetched, in order (to assert what was downloaded).
    pub gets: std::sync::Mutex<Vec<String>>,
}

#[cfg(test)]
impl MemoryTransport {
    pub fn gets(&self) -> Vec<String> {
        self.gets.lock().unwrap().clone()
    }
    pub fn clear_gets(&self) {
        self.gets.lock().unwrap().clear();
    }
}

#[cfg(test)]
impl SyncTransport for MemoryTransport {
    fn label(&self) -> &'static str {
        "Memory"
    }
    fn get<'a>(&'a self, name: &'a str, _max: usize) -> BoxFut<'a, RemoteFile> {
        Box::pin(async move {
            self.gets.lock().unwrap().push(name.to_string());
            Ok(self
                .files
                .lock()
                .unwrap()
                .get(name)
                .cloned()
                .map(|b| (b, None)))
        })
    }
    fn put<'a>(&'a self, name: &'a str, bytes: Vec<u8>, _ct: &'a str) -> BoxFut<'a, ()> {
        Box::pin(async move {
            self.files.lock().unwrap().insert(name.to_string(), bytes);
            Ok(())
        })
    }
}
