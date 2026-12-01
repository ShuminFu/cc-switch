//! Auto-sync: upload a snapshot shortly after config tables change (FIX-33).
//!
//! One generic worker, [`AutoSync<B>`], serves every sync backend (WebDAV,
//! S3); the per-backend parts are the [`SyncBackend`] impls at the bottom.
//!
//! - **Debounce:** change signals are merged for [`AUTO_SYNC_DEBOUNCE_MS`],
//!   at most [`MAX_AUTO_SYNC_WAIT_MS`] after the first one.
//! - **Downloads suppress every backend:** while a snapshot downloaded from
//!   one backend is applied ([`DownloadSuppressionGuard`]), no backend
//!   uploads it again — earlier builds only paused the backend that
//!   downloaded, so the other one re-uploaded at once.
//! - **Local-only writes do not sync:** settings that only describe this
//!   machine (e.g. `last_startup_maintenance_at`) are written under a
//!   thread-local [`LocalOnlyWriteGuard`], so the database change hook (which
//!   runs on the writing thread) ignores them.
//! - **Retry:** a failed upload is retried with backoff
//!   ([`RETRY_DELAYS_SECS`]); a conflict (FIX-24) is not retried — it waits
//!   for the user to keep local or take remote.

use std::cell::Cell;
use std::future::Future;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{channel, Receiver, Sender};

use crate::database::Database;
use crate::error::AppError;
use crate::services::sync_protocol::{UploadGuard, CONFLICT_ERROR_SOURCE};
use crate::settings::{self, S3SyncSettings, WebDavSyncSettings, WebDavSyncStatus};

pub(crate) const AUTO_SYNC_DEBOUNCE_MS: u64 = 1000;
pub(crate) const MAX_AUTO_SYNC_WAIT_MS: u64 = 10_000;
/// Backoff between retries of a failed upload; after the last one the
/// worker waits for the next change.
pub(crate) const RETRY_DELAYS_SECS: [u64; 3] = [5, 30, 120];

/// Settings keys that only describe this machine and never trigger a sync.
pub(crate) const LOCAL_ONLY_SETTING_KEYS: &[&str] = &[
    "last_startup_maintenance_at",
    "profile_last_rule_match",
    "skills_ssot_migration_snapshot",
    "skills_ssot_migration_pending",
    "bench_probe",
];

pub(crate) fn is_local_only_setting(key: &str) -> bool {
    LOCAL_ONLY_SETTING_KEYS.contains(&key)
}

// ─── Suppression ─────────────────────────────────────────────

/// Downloads in progress, and the first sync-table change that arrived from
/// outside a download meanwhile (see [`should_enqueue`]).
struct DownloadState {
    depth: usize,
    pending: Option<String>,
}

static DOWNLOAD_STATE: Mutex<DownloadState> = Mutex::new(DownloadState {
    depth: 0,
    pending: None,
});

fn download_state() -> std::sync::MutexGuard<'static, DownloadState> {
    DOWNLOAD_STATE.lock().unwrap_or_else(|e| e.into_inner())
}

thread_local! {
    static LOCAL_ONLY_DEPTH: Cell<usize> = const { Cell::new(0) };
    static APPLYING_DOWNLOAD_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// Held while a download is in progress: no backend uploads while it runs.
///
/// FIX-33: a change the user makes meanwhile (any sync-table write that is
/// not the snapshot being applied, see [`ApplyingDownloadGuard`]) is marked
/// pending and uploaded when the last download finishes, instead of being
/// dropped until the next edit.
pub(crate) struct DownloadSuppressionGuard(());

impl DownloadSuppressionGuard {
    pub(crate) fn new() -> Self {
        download_state().depth += 1;
        Self(())
    }
}

impl Drop for DownloadSuppressionGuard {
    fn drop(&mut self) {
        let pending = {
            let mut state = download_state();
            state.depth = state.depth.saturating_sub(1);
            if state.depth == 0 {
                state.pending.take()
            } else {
                None
            }
        };
        if let Some(table) = pending {
            log::info!("[AutoSync] uploading a change made during the download (table={table})");
            flush_pending_change(&table);
        }
    }
}

/// Held (on the applying thread) while a downloaded snapshot is written to
/// the database: these writes are the download itself and never sync.
pub(crate) struct ApplyingDownloadGuard(());

impl ApplyingDownloadGuard {
    pub(crate) fn new() -> Self {
        APPLYING_DOWNLOAD_DEPTH.with(|d| d.set(d.get() + 1));
        Self(())
    }
}

impl Drop for ApplyingDownloadGuard {
    fn drop(&mut self) {
        APPLYING_DOWNLOAD_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

#[cfg(test)]
thread_local! {
    /// Pending changes flushed when a download finished (tests).
    pub(crate) static FLUSHED: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn flush_pending_change(table: &str) {
    #[cfg(test)]
    FLUSHED.with(|f| f.borrow_mut().push(table.to_string()));
    route_change(table, &[WEBDAV.sender(), S3.sender()]);
}

/// Held (on the writing thread) around a write of a local-only setting.
pub(crate) struct LocalOnlyWriteGuard(());

impl LocalOnlyWriteGuard {
    pub(crate) fn new() -> Self {
        LOCAL_ONLY_DEPTH.with(|d| d.set(d.get() + 1));
        Self(())
    }
}

impl Drop for LocalOnlyWriteGuard {
    fn drop(&mut self) {
        LOCAL_ONLY_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

#[cfg(test)]
pub(crate) fn is_auto_sync_suppressed() -> bool {
    download_state().depth > 0 || is_local_or_download_write()
}

/// Whether the current thread is writing local-only data or applying a
/// downloaded snapshot.
fn is_local_or_download_write() -> bool {
    LOCAL_ONLY_DEPTH.with(|d| d.get() > 0) || APPLYING_DOWNLOAD_DEPTH.with(|d| d.get() > 0)
}

/// Tables whose changes are part of a sync snapshot.
pub fn should_trigger_for_table(table: &str) -> bool {
    let normalized = table.trim().to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "providers"
            | "provider_endpoints"
            | "mcp_servers"
            | "prompts"
            | "skills"
            | "skill_repos"
            | "settings"
            | "proxy_config"
    )
}

/// Whether a change to `table` (on the current thread) should be uploaded
/// now. A change made while a download runs is not, but it is remembered and
/// uploaded once the download finishes (FIX-33).
pub(crate) fn should_enqueue(table: &str) -> bool {
    if !should_trigger_for_table(table) || is_local_or_download_write() {
        return false;
    }
    let mut state = download_state();
    if state.depth > 0 {
        state.pending.get_or_insert_with(|| table.to_string());
        return false;
    }
    true
}

#[cfg(test)]
thread_local! {
    /// Decisions of `notify_db_changed` on this thread (tests).
    pub(crate) static DECISIONS: std::cell::RefCell<Vec<(String, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Called by the database update hook for every changed row.
pub fn notify_db_changed(table: &str) {
    let enqueue = should_enqueue(table);
    #[cfg(test)]
    DECISIONS.with(|d| d.borrow_mut().push((table.to_string(), enqueue)));
    if !enqueue {
        return;
    }
    route_change(table, &[WEBDAV.sender(), S3.sender()]);
}

/// Send a change signal to every running backend worker; returns how many
/// accepted it (a full channel already holds a pending signal).
pub(crate) fn route_change(table: &str, senders: &[Option<&Sender<String>>]) -> usize {
    senders
        .iter()
        .flatten()
        .filter(|tx| enqueue_change_signal(tx, table))
        .count()
}

pub(crate) fn enqueue_change_signal(tx: &Sender<String>, table: &str) -> bool {
    match tx.try_send(table.to_string()) {
        Ok(()) => true,
        Err(TrySendError::Full(_)) | Err(TrySendError::Closed(_)) => false,
    }
}

pub(crate) fn auto_sync_wait_duration(started_at: Instant, now: Instant) -> Option<Duration> {
    let max_wait = Duration::from_millis(MAX_AUTO_SYNC_WAIT_MS);
    let debounce = Duration::from_millis(AUTO_SYNC_DEBOUNCE_MS);
    let elapsed = now.saturating_duration_since(started_at);
    if elapsed >= max_wait {
        return None;
    }
    Some(debounce.min(max_wait - elapsed))
}

/// Delay before retry number `attempt` (0-based), or `None` to give up.
pub(crate) fn retry_delay(attempt: usize) -> Option<Duration> {
    RETRY_DELAYS_SECS
        .get(attempt)
        .map(|s| Duration::from_secs(*s))
}

// ─── Generic worker ──────────────────────────────────────────

/// What differs between sync backends.
pub(crate) trait SyncBackend: Send + Sync + 'static {
    /// Log prefix, e.g. `WebDAV`.
    const NAME: &'static str;
    /// Event the sync card listens to.
    const STATUS_EVENT: &'static str;
    type Settings: Send + 'static;

    fn load() -> Option<Self::Settings>;
    fn auto_sync_enabled(settings: &Self::Settings) -> bool;
    fn status_mut(settings: &mut Self::Settings) -> &mut WebDavSyncStatus;
    fn persist_status(status: WebDavSyncStatus) -> Result<(), AppError>;
    fn upload<'a>(
        db: &'a Database,
        settings: &'a mut Self::Settings,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a;
}

/// Outcome of one auto-sync attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttemptOutcome {
    /// Uploaded, or nothing to do (auto-sync off).
    Done,
    /// FIX-24: the remote changed elsewhere; waits for the user.
    Conflict,
    /// Failed; worth retrying.
    Failed,
}

pub(crate) struct AutoSync<B: SyncBackend> {
    tx: OnceLock<Sender<String>>,
    _backend: PhantomData<B>,
}

impl<B: SyncBackend> AutoSync<B> {
    const fn new() -> Self {
        Self {
            tx: OnceLock::new(),
            _backend: PhantomData,
        }
    }

    fn sender(&self) -> Option<&Sender<String>> {
        self.tx.get()
    }

    fn start(&'static self, db: Arc<Database>, app: AppHandle) {
        if self.tx.get().is_some() {
            return;
        }
        // Buffer size 1 is enough: we only need "dirty" signals, not every event.
        let (tx, rx) = channel::<String>(1);
        if self.tx.set(tx).is_err() {
            return;
        }
        tauri::async_runtime::spawn(async move {
            Self::run_worker_loop(db, rx, app).await;
        });
    }

    async fn run_worker_loop(db: Arc<Database>, mut rx: Receiver<String>, app: AppHandle) {
        while let Some(first_table) = rx.recv().await {
            let started_at = Instant::now();
            let mut merged_count = 1usize;
            while let Some(wait_for) = auto_sync_wait_duration(started_at, Instant::now()) {
                match tokio::time::timeout(wait_for, rx.recv()).await {
                    Ok(Some(_)) => merged_count += 1,
                    Ok(None) => return,
                    Err(_) => break,
                }
            }
            log::debug!(
                "[{}][AutoSync] Triggered by table={first_table}, merged_changes={merged_count}",
                B::NAME
            );

            let mut attempt = 0usize;
            loop {
                if Self::attempt(&db, &app).await != AttemptOutcome::Failed {
                    break;
                }
                let Some(delay) = retry_delay(attempt) else {
                    log::warn!("[{}][AutoSync] giving up until the next change", B::NAME);
                    break;
                };
                attempt += 1;
                // A new change during the backoff retries right away.
                if let Ok(None) = tokio::time::timeout(delay, rx.recv()).await {
                    return; // channel closed
                }
            }
        }
    }

    async fn attempt(db: &Database, app: &AppHandle) -> AttemptOutcome {
        let Some(mut settings) = B::load() else {
            return AttemptOutcome::Done;
        };
        if !B::auto_sync_enabled(&settings) {
            return AttemptOutcome::Done;
        }
        let outcome = Self::upload_once(db, &mut settings).await;
        match &outcome {
            (AttemptOutcome::Done, _) => emit_status(app, B::STATUS_EVENT, "success", None),
            (AttemptOutcome::Conflict, message) => {
                emit_status(app, B::STATUS_EVENT, "conflict", message.as_deref())
            }
            (AttemptOutcome::Failed, message) => {
                emit_status(app, B::STATUS_EVENT, "error", message.as_deref())
            }
        }
        outcome.0
    }

    /// One upload with the auto-sync guard; persists errors.
    pub(crate) async fn upload_once(
        db: &Database,
        settings: &mut B::Settings,
    ) -> (AttemptOutcome, Option<String>) {
        let result = B::upload(db, settings).await;
        match result {
            Ok(value) if value.get("status").and_then(|s| s.as_str()) == Some("conflict") => {
                let message = B::status_mut(settings).last_error.clone();
                (AttemptOutcome::Conflict, message)
            }
            Ok(_) => (AttemptOutcome::Done, None),
            Err(err) => {
                log::warn!("[{}][AutoSync] Upload failed: {err}", B::NAME);
                let status = B::status_mut(settings);
                status.last_error = Some(err.to_string());
                status.last_error_source = Some("auto".to_string());
                let _ = B::persist_status(status.clone());
                (AttemptOutcome::Failed, Some(err.to_string()))
            }
        }
    }
}

fn emit_status(app: &AppHandle, event: &str, status: &str, error: Option<&str>) {
    let mut payload = json!({ "source": "auto", "status": status });
    if let Some(message) = error {
        payload["error"] = json!(message);
    }
    if status == "conflict" {
        payload["source"] = json!(CONFLICT_ERROR_SOURCE);
    }
    if let Err(err) = app.emit(event, payload) {
        log::debug!("[AutoSync] failed to emit {event}: {err}");
    }
}

// ─── Backends ────────────────────────────────────────────────

pub(crate) struct WebDavBackend;

impl SyncBackend for WebDavBackend {
    const NAME: &'static str = "WebDAV";
    const STATUS_EVENT: &'static str = "webdav-sync-status-updated";
    type Settings = WebDavSyncSettings;

    fn load() -> Option<Self::Settings> {
        settings::get_webdav_sync_settings()
    }
    fn auto_sync_enabled(s: &Self::Settings) -> bool {
        s.enabled && s.auto_sync
    }
    fn status_mut(s: &mut Self::Settings) -> &mut WebDavSyncStatus {
        &mut s.status
    }
    fn persist_status(status: WebDavSyncStatus) -> Result<(), AppError> {
        settings::update_webdav_sync_status(status)
    }
    fn upload<'a>(
        db: &'a Database,
        s: &'a mut Self::Settings,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a {
        use crate::services::webdav_sync as svc;
        svc::run_with_sync_lock(svc::upload(db, s, &UploadGuard::LastSynced))
    }
}

pub(crate) struct S3Backend;

impl SyncBackend for S3Backend {
    const NAME: &'static str = "S3";
    const STATUS_EVENT: &'static str = "s3-sync-status-updated";
    type Settings = S3SyncSettings;

    fn load() -> Option<Self::Settings> {
        settings::get_s3_sync_settings()
    }
    fn auto_sync_enabled(s: &Self::Settings) -> bool {
        s.enabled && s.auto_sync
    }
    fn status_mut(s: &mut Self::Settings) -> &mut WebDavSyncStatus {
        &mut s.status
    }
    fn persist_status(status: WebDavSyncStatus) -> Result<(), AppError> {
        settings::update_s3_sync_status(status)
    }
    fn upload<'a>(
        db: &'a Database,
        s: &'a mut Self::Settings,
    ) -> impl Future<Output = Result<Value, AppError>> + Send + 'a {
        use crate::services::s3_sync as svc;
        svc::run_with_sync_lock(svc::upload(db, s, &UploadGuard::LastSynced))
    }
}

static WEBDAV: AutoSync<WebDavBackend> = AutoSync::new();
static S3: AutoSync<S3Backend> = AutoSync::new();

/// Start the auto-sync workers of every backend.
pub fn start_workers(db: Arc<Database>, app: AppHandle) {
    WEBDAV.start(db.clone(), app.clone());
    S3.start(db, app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    fn should_trigger_sync_for_config_tables_only() {
        assert!(should_trigger_for_table("providers"));
        assert!(should_trigger_for_table("settings"));
        assert!(!should_trigger_for_table("proxy_request_logs"));
        assert!(!should_trigger_for_table("provider_health"));
    }

    #[test]
    fn max_wait_caps_flush_latency_for_continuous_events() {
        let started = Instant::now();
        let later = started + Duration::from_millis(MAX_AUTO_SYNC_WAIT_MS + 1);
        assert!(auto_sync_wait_duration(started, later).is_none());
    }

    #[test]
    fn retries_back_off_then_stop() {
        let delays: Vec<_> = (0..4).map(retry_delay).collect();
        assert_eq!(
            delays,
            vec![
                Some(Duration::from_secs(5)),
                Some(Duration::from_secs(30)),
                Some(Duration::from_secs(120)),
                None
            ]
        );
    }

    #[tokio::test]
    async fn enqueue_change_signal_drops_when_channel_is_full() {
        let (tx, _rx) = channel::<String>(1);
        assert!(enqueue_change_signal(&tx, "providers"));
        assert!(!enqueue_change_signal(&tx, "providers"));
    }

    /// FIX-33 AC: a download on one backend does not upload on the other.
    /// The download commands hold a `DownloadSuppressionGuard` while the
    /// snapshot is applied; with it held, a change reaches neither worker.
    #[tokio::test]
    #[serial]
    async fn download_suppresses_every_backend() {
        let (webdav_tx, mut webdav_rx) = channel::<String>(1);
        let (s3_tx, mut s3_rx) = channel::<String>(1);
        let senders = [Some(&webdav_tx), Some(&s3_tx)];
        {
            let _download = DownloadSuppressionGuard::new();
            // What the DB hook does for a row the download writes.
            if should_enqueue("providers") {
                route_change("providers", &senders);
            }
            assert!(webdav_rx.try_recv().is_err(), "WebDAV would re-upload");
            assert!(s3_rx.try_recv().is_err(), "S3 would re-upload");
        }
        // After the download an ordinary edit reaches both again.
        assert!(should_enqueue("providers"));
        assert_eq!(route_change("providers", &senders), 2);
        assert!(webdav_rx.try_recv().is_ok());
        assert!(s3_rx.try_recv().is_ok());
    }

    /// FIX-33 AC: the same through a real database — rows applied from a
    /// downloaded snapshot are not enqueued, while a later edit is.
    #[test]
    #[serial]
    fn snapshot_import_under_download_guard_is_not_enqueued() {
        let source = Database::memory().unwrap();
        let provider = crate::provider::Provider::with_id(
            "p1".into(),
            "P1".into(),
            serde_json::json!({"env": {}}),
            None,
        );
        source.save_provider("claude", &provider).unwrap();
        let sql = source.export_sql_string_for_sync().unwrap();

        let target = Database::memory().unwrap();
        DECISIONS.with(|d| d.borrow_mut().clear());
        FLUSHED.with(|f| f.borrow_mut().clear());
        {
            let _download = DownloadSuppressionGuard::new();
            let _applying = ApplyingDownloadGuard::new();
            target.import_sql_string_for_sync(&sql).unwrap();
        }
        let during: Vec<(String, bool)> = DECISIONS.with(|d| d.borrow_mut().drain(..).collect());
        assert!(
            during.iter().all(|(_, enqueued)| !enqueued),
            "download writes were enqueued: {during:?}"
        );
        assert!(
            FLUSHED.with(|f| f.borrow().is_empty()),
            "the download's own writes must not be uploaded afterwards"
        );

        target.set_setting("user_edit", "1").unwrap();
        let after: Vec<(String, bool)> = DECISIONS.with(|d| d.borrow_mut().drain(..).collect());
        assert!(
            after.iter().any(|(t, e)| t == "settings" && *e),
            "{after:?}"
        );
    }

    /// FIX-33: an edit the user makes while a download runs (on another
    /// thread than the one applying the snapshot) is not uploaded during the
    /// download, but it is marked and uploaded once the download finishes.
    #[test]
    #[serial]
    fn edit_during_download_is_uploaded_after_it() {
        let db = Arc::new(Database::memory().unwrap());
        FLUSHED.with(|f| f.borrow_mut().clear());
        let download = DownloadSuppressionGuard::new();

        let writer = db.clone();
        let decisions = std::thread::spawn(move || {
            writer.set_setting("rectifier_config", "{}").unwrap();
            DECISIONS.with(|d| d.borrow_mut().drain(..).collect::<Vec<_>>())
        })
        .join()
        .unwrap();
        assert!(!decisions.is_empty(), "the hook should have fired");
        assert!(
            decisions.iter().all(|(_, e)| !e),
            "uploaded during the download: {decisions:?}"
        );
        assert!(FLUSHED.with(|f| f.borrow().is_empty()));

        // A nested download keeps it pending until the last one ends.
        let nested = DownloadSuppressionGuard::new();
        drop(nested);
        assert!(FLUSHED.with(|f| f.borrow().is_empty()));

        drop(download);
        // One upload for the marked change (other tests running in parallel
        // may have written a different sync table first; any one triggers
        // the same full-snapshot upload).
        assert_eq!(FLUSHED.with(|f| f.borrow_mut().drain(..).count()), 1);
    }

    /// FIX-33 AC: maintenance writes don't trigger a sync.
    #[test]
    #[serial]
    fn local_only_settings_do_not_trigger_sync() {
        let db = Database::memory().unwrap();
        DECISIONS.with(|d| d.borrow_mut().clear());
        db.set_setting("last_startup_maintenance_at", "123")
            .unwrap();
        db.delete_setting("last_startup_maintenance_at").unwrap();
        db.set_setting("profile_last_rule_match", "{}").unwrap();
        let local: Vec<(String, bool)> = DECISIONS.with(|d| d.borrow_mut().drain(..).collect());
        assert!(!local.is_empty(), "the hook should have fired");
        assert!(local.iter().all(|(_, e)| !e), "{local:?}");

        db.set_setting("rectifier_config", "{}").unwrap();
        let synced: Vec<(String, bool)> = DECISIONS.with(|d| d.borrow_mut().drain(..).collect());
        assert!(synced.iter().any(|(_, e)| *e), "{synced:?}");
    }

    #[test]
    fn local_only_guard_is_per_thread() {
        let _guard = LocalOnlyWriteGuard::new();
        assert!(is_auto_sync_suppressed());
        let other = std::thread::spawn(is_auto_sync_suppressed).join().unwrap();
        assert!(!other || download_state().depth > 0);
    }

    #[test]
    fn service_layer_does_not_depend_on_commands_layer() {
        let source = include_str!("auto_sync.rs");
        let needle = ["crate", "commands", ""].join("::");
        assert!(
            !source.contains(&needle),
            "services layer should not depend on commands layer"
        );
    }
}
