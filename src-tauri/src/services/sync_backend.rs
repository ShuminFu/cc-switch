//! Transport-generic sync backends (CCS-609).
//!
//! The storage primitives of a remote live in
//! [`sync_engine::SyncTransport`](super::sync_engine::SyncTransport); this
//! module describes everything *around* them that the WebDAV and S3 targets
//! used to duplicate: where their settings are stored, their user-facing
//! names, the status event they emit, the auto-sync bookkeeping, and the
//! service entry points. The auto-sync worker ([`super::sync_auto`]) and the
//! command layer (`commands::sync_backend`) are written once against
//! [`SyncBackend`]; adding a transport means adding one implementation here.

use std::future::Future;
use std::sync::atomic::AtomicUsize;
use std::sync::OnceLock;

use serde_json::Value;
use tokio::sync::mpsc::Sender;

use crate::database::Database;
use crate::error::AppError;
use crate::services::sync_engine::SnapshotHistoryEntry;
use crate::services::{s3_sync, webdav_sync};
use crate::settings::{self, S3SyncSettings, WebDavSyncSettings, WebDavSyncStatus};

/// Per-backend auto-sync state: the change-signal channel of its worker and
/// the suppression depth (manual downloads/restores pause that backend's
/// auto upload while they run).
pub(crate) struct AutoSyncState {
    pub(crate) change_tx: OnceLock<Sender<String>>,
    pub(crate) suppress_depth: AtomicUsize,
}

impl AutoSyncState {
    pub(crate) const fn new() -> Self {
        Self {
            change_tx: OnceLock::new(),
            suppress_depth: AtomicUsize::new(0),
        }
    }
}

/// One sync target (WebDAV, S3, ...).
///
/// The futures are `Send` so the generic auto-sync worker and the Tauri
/// commands can run them on the async runtime.
pub(crate) trait SyncBackend: 'static {
    type Settings: Clone + std::fmt::Debug + Send + Sync + 'static;

    /// Target id used by the frontend and snapshot commands (`webdav`, `s3`).
    const ID: &'static str;
    /// Display name for logs and connection messages (`WebDAV`, `S3`).
    const LABEL: &'static str;
    /// Tauri event emitted after a background (auto) sync.
    const STATUS_EVENT: &'static str;

    fn auto_sync_state() -> &'static AutoSyncState;

    // ─── Settings storage ───────────────────────────────────
    fn load_settings() -> Option<Self::Settings>;
    fn store_settings(settings: Self::Settings) -> Result<(), AppError>;
    /// Update only the status, never the credentials/root/profile.
    fn store_status(status: WebDavSyncStatus) -> Result<(), AppError>;

    // ─── Settings accessors ─────────────────────────────────
    fn enabled(settings: &Self::Settings) -> bool;
    fn auto_sync(settings: &Self::Settings) -> bool;
    fn status(settings: &Self::Settings) -> &WebDavSyncStatus;
    fn status_mut(settings: &mut Self::Settings) -> &mut WebDavSyncStatus;
    /// The credential the frontend submits empty when it was not edited
    /// (WebDAV password, S3 secret access key).
    fn secret_mut(settings: &mut Self::Settings) -> &mut String;
    fn normalize(settings: &mut Self::Settings);
    fn validate(settings: &Self::Settings) -> Result<(), AppError>;
    /// Where the data lives (server or bucket, root, profile): a change
    /// makes it a new remote (CCS-914).
    fn remote_identity(settings: &Self::Settings) -> String;

    // ─── Localized errors ───────────────────────────────────
    fn not_configured_error() -> AppError;
    fn disabled_error() -> AppError;

    // ─── Service operations ─────────────────────────────────
    fn check_connection(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<(), AppError>> + Send + '_;
    fn upload<'a>(
        db: &'a Database,
        settings: &'a mut Self::Settings,
        force: bool,
        reinitialize: bool,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a;
    fn download<'a>(
        db: &'a Database,
        settings: &'a mut Self::Settings,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a;
    fn fetch_remote_info(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<Option<Value>, AppError>> + Send + '_;
    fn list_snapshots(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<Vec<SnapshotHistoryEntry>, AppError>> + Send + '_;
    fn restore_snapshot<'a>(
        db: &'a Database,
        settings: &'a Self::Settings,
        snapshot_id: &'a str,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a;
}

/// Run `operation` under the process-wide sync lock shared by all backends
/// (CCS-413): they apply to the same database and skills directory.
pub(crate) async fn run_with_sync_lock<T, Fut>(operation: Fut) -> Result<T, AppError>
where
    Fut: Future<Output = Result<T, AppError>>,
{
    let _guard = super::sync_engine::sync_apply_lock().lock().await;
    operation.await
}

/// Record a failed sync in the backend's status. Conflicts get their own
/// source: they pause auto-sync until resolved.
pub(crate) fn persist_sync_error<B: SyncBackend>(
    settings: &mut B::Settings,
    error: &AppError,
    source: &str,
) {
    let source = if crate::services::sync_protocol::is_sync_conflict(error) {
        "conflict"
    } else {
        source
    };
    let status = B::status_mut(settings);
    status.last_error = Some(error.to_string());
    status.last_error_source = Some(source.to_string());
    let _ = B::store_status(B::status(settings).clone());
}

// ─── WebDAV ──────────────────────────────────────────────────

pub(crate) struct WebDavBackend;

static WEBDAV_AUTO_SYNC: AutoSyncState = AutoSyncState::new();

impl SyncBackend for WebDavBackend {
    type Settings = WebDavSyncSettings;
    const ID: &'static str = "webdav";
    const LABEL: &'static str = "WebDAV";
    const STATUS_EVENT: &'static str = "webdav-sync-status-updated";

    fn auto_sync_state() -> &'static AutoSyncState {
        &WEBDAV_AUTO_SYNC
    }

    fn load_settings() -> Option<Self::Settings> {
        settings::get_webdav_sync_settings()
    }
    fn store_settings(settings: Self::Settings) -> Result<(), AppError> {
        settings::set_webdav_sync_settings(Some(settings))
    }
    fn store_status(status: WebDavSyncStatus) -> Result<(), AppError> {
        settings::update_webdav_sync_status(status)
    }

    fn enabled(settings: &Self::Settings) -> bool {
        settings.enabled
    }
    fn auto_sync(settings: &Self::Settings) -> bool {
        settings.auto_sync
    }
    fn status(settings: &Self::Settings) -> &WebDavSyncStatus {
        &settings.status
    }
    fn status_mut(settings: &mut Self::Settings) -> &mut WebDavSyncStatus {
        &mut settings.status
    }
    fn secret_mut(settings: &mut Self::Settings) -> &mut String {
        &mut settings.password
    }
    fn normalize(settings: &mut Self::Settings) {
        settings.normalize();
    }
    fn validate(settings: &Self::Settings) -> Result<(), AppError> {
        settings.validate()
    }
    fn remote_identity(settings: &Self::Settings) -> String {
        format!(
            "{}|{}|{}",
            settings.base_url.trim(),
            settings.remote_root.trim(),
            settings.profile.trim()
        )
    }

    fn not_configured_error() -> AppError {
        AppError::localized(
            "webdav.sync.not_configured",
            "未配置 WebDAV 同步",
            "WebDAV sync is not configured.",
        )
    }
    fn disabled_error() -> AppError {
        AppError::localized(
            "webdav.sync.disabled",
            "WebDAV 同步未启用",
            "WebDAV sync is disabled.",
        )
    }

    fn check_connection(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<(), AppError>> + Send + '_ {
        webdav_sync::check_connection(settings)
    }
    fn upload<'a>(
        db: &'a Database,
        settings: &'a mut Self::Settings,
        force: bool,
        reinitialize: bool,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a {
        webdav_sync::upload_with_options(db, settings, force, reinitialize)
    }
    fn download<'a>(
        db: &'a Database,
        settings: &'a mut Self::Settings,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a {
        webdav_sync::download(db, settings)
    }
    fn fetch_remote_info(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<Option<Value>, AppError>> + Send + '_ {
        webdav_sync::fetch_remote_info(settings)
    }
    fn list_snapshots(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<Vec<SnapshotHistoryEntry>, AppError>> + Send + '_ {
        webdav_sync::list_snapshots(settings)
    }
    fn restore_snapshot<'a>(
        db: &'a Database,
        settings: &'a Self::Settings,
        snapshot_id: &'a str,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a {
        webdav_sync::restore_snapshot(db, settings, snapshot_id)
    }
}

// ─── S3 ──────────────────────────────────────────────────────

pub(crate) struct S3Backend;

static S3_AUTO_SYNC: AutoSyncState = AutoSyncState::new();

impl SyncBackend for S3Backend {
    type Settings = S3SyncSettings;
    const ID: &'static str = "s3";
    const LABEL: &'static str = "S3";
    const STATUS_EVENT: &'static str = "s3-sync-status-updated";

    fn auto_sync_state() -> &'static AutoSyncState {
        &S3_AUTO_SYNC
    }

    fn load_settings() -> Option<Self::Settings> {
        settings::get_s3_sync_settings()
    }
    fn store_settings(settings: Self::Settings) -> Result<(), AppError> {
        settings::set_s3_sync_settings(Some(settings))
    }
    fn store_status(status: WebDavSyncStatus) -> Result<(), AppError> {
        settings::update_s3_sync_status(status)
    }

    fn enabled(settings: &Self::Settings) -> bool {
        settings.enabled
    }
    fn auto_sync(settings: &Self::Settings) -> bool {
        settings.auto_sync
    }
    fn status(settings: &Self::Settings) -> &WebDavSyncStatus {
        &settings.status
    }
    fn status_mut(settings: &mut Self::Settings) -> &mut WebDavSyncStatus {
        &mut settings.status
    }
    fn secret_mut(settings: &mut Self::Settings) -> &mut String {
        &mut settings.secret_access_key
    }
    fn normalize(settings: &mut Self::Settings) {
        settings.normalize();
    }
    fn validate(settings: &Self::Settings) -> Result<(), AppError> {
        settings.validate()
    }
    fn remote_identity(settings: &Self::Settings) -> String {
        format!(
            "{}|{}|{}|{}|{}",
            settings.endpoint.trim(),
            settings.region.trim(),
            settings.bucket.trim(),
            settings.remote_root.trim(),
            settings.profile.trim()
        )
    }

    fn not_configured_error() -> AppError {
        AppError::localized(
            "s3.sync.not_configured",
            "未配置 S3 同步",
            "S3 sync is not configured.",
        )
    }
    fn disabled_error() -> AppError {
        AppError::localized("s3.sync.disabled", "S3 同步未启用", "S3 sync is disabled.")
    }

    fn check_connection(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<(), AppError>> + Send + '_ {
        s3_sync::check_connection(settings)
    }
    fn upload<'a>(
        db: &'a Database,
        settings: &'a mut Self::Settings,
        force: bool,
        reinitialize: bool,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a {
        s3_sync::upload_with_options(db, settings, force, reinitialize)
    }
    fn download<'a>(
        db: &'a Database,
        settings: &'a mut Self::Settings,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a {
        s3_sync::download(db, settings)
    }
    fn fetch_remote_info(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<Option<Value>, AppError>> + Send + '_ {
        s3_sync::fetch_remote_info(settings)
    }
    fn list_snapshots(
        settings: &Self::Settings,
    ) -> impl Future<Output = Result<Vec<SnapshotHistoryEntry>, AppError>> + Send + '_ {
        s3_sync::list_snapshots(settings)
    }
    fn restore_snapshot<'a>(
        db: &'a Database,
        settings: &'a Self::Settings,
        snapshot_id: &'a str,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a {
        s3_sync::restore_snapshot(db, settings, snapshot_id)
    }
}

/// CCS-914: a new remote (none saved before, or a different server,
/// bucket, root or profile) is end-to-end encrypted by default. Saving one
/// while this device has no sync passphrase needs the explicit
/// `plaintext_opt_out`; an existing remote keeps working as it is.
pub(crate) fn check_new_remote_encryption<B: SyncBackend>(
    existing: Option<&B::Settings>,
    next: &B::Settings,
    plaintext_opt_out: bool,
) -> Result<(), AppError> {
    let is_new = existing.is_none_or(|e| B::remote_identity(e) != B::remote_identity(next));
    if !is_new || plaintext_opt_out {
        return Ok(());
    }
    if super::sync_crypto::load_passphrase()?.is_some() {
        return Ok(());
    }
    Err(AppError::localized(
        "sync.e2e_passphrase_required",
        "新的同步远端默认启用端到端加密：请先设置同步密码，或明确选择不加密。",
        "New sync remotes use end-to-end encryption by default: set a sync passphrase first, or explicitly choose to sync without encryption.",
    ))
}
