//! Auto-sync machinery shared by the WebDAV and S3 transports.
//!
//! Database writes to config tables are debounced into a single upload. Each
//! transport owns a `static` [`AutoSyncChannel`] and supplies the upload call;
//! signal handling, suppression, debouncing and status reporting live here.

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{channel, Receiver, Sender};

use crate::error::AppError;
use crate::settings::{S3SyncSettings, WebDavSyncSettings, WebDavSyncStatus};

const AUTO_SYNC_DEBOUNCE_MS: u64 = 1000;
pub(crate) const MAX_AUTO_SYNC_WAIT_MS: u64 = 10_000;

/// Waits before re-trying an auto upload that failed with a transient error;
/// the attempt after the last wait is the final one.
pub(crate) const AUTO_SYNC_RETRY_BACKOFF: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(120),
    Duration::from_secs(600),
];

/// Error keys of network failures and retryable HTTP statuses (5xx, 408,
/// 429) that an automatic retry may recover from.
const TRANSIENT_SYNC_ERROR_KEYS: &[&str] = &[
    "webdav.connection_failed",
    "webdav.mkcol_failed",
    "webdav.put_failed",
    "webdav.get_failed",
    "webdav.head_failed",
    "webdav.response_read_failed",
    "webdav.http.status_transient",
    "s3.connection_failed",
    "s3.put_failed",
    "s3.get_failed",
    "s3.head_failed",
    "s3.response_read_failed",
    "s3.http.status_transient",
];

/// Whether a failed upload is worth retrying automatically. Divergence,
/// authentication, configuration and size-limit errors are not.
pub(crate) fn is_transient_sync_error(err: &AppError) -> bool {
    matches!(err, AppError::Localized { key, .. } if TRANSIENT_SYNC_ERROR_KEYS.contains(key))
}

// ─── Change signals ──────────────────────────────────────────

/// Change-signal channel and suppression counter of one transport's worker.
pub(crate) struct AutoSyncChannel {
    tx: OnceLock<Sender<String>>,
    suppress_depth: AtomicUsize,
}

impl AutoSyncChannel {
    pub(crate) const fn new() -> Self {
        Self {
            tx: OnceLock::new(),
            suppress_depth: AtomicUsize::new(0),
        }
    }

    pub(crate) fn is_suppressed(&self) -> bool {
        self.suppress_depth.load(Ordering::SeqCst) > 0
    }

    /// Marks the config dirty after a write to `table`. Dropped while
    /// suppressed, before the worker started, or when a signal is already queued.
    pub(crate) fn notify(&self, table: &str) {
        if self.is_suppressed() || !should_trigger_for_table(table) {
            return;
        }
        if let Some(tx) = self.tx.get() {
            let _ = enqueue_change_signal(tx, table);
        }
    }

    /// Creates the signal channel; `None` when a worker was already started.
    pub(crate) fn open(&self) -> Option<Receiver<String>> {
        if self.tx.get().is_some() {
            return None;
        }
        // Buffer size 1 is enough: we only need "dirty" signals, not every event.
        let (tx, rx) = channel::<String>(1);
        self.tx.set(tx).ok()?;
        Some(rx)
    }
}

/// Suppresses auto-sync on one channel while alive (e.g. while a download
/// rewrites the database).
pub(crate) struct SuppressionGuard {
    channel: &'static AutoSyncChannel,
}

impl SuppressionGuard {
    pub(crate) fn new(channel: &'static AutoSyncChannel) -> Self {
        channel.suppress_depth.fetch_add(1, Ordering::SeqCst);
        Self { channel }
    }
}

impl Drop for SuppressionGuard {
    fn drop(&mut self) {
        let _ =
            self.channel
                .suppress_depth
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                    Some(value.saturating_sub(1))
                });
    }
}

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

// ─── Settings & status reporting ─────────────────────────────

/// Settings fields the shared auto-sync flow reads from every transport.
pub(crate) trait AutoSyncSettings {
    fn sync_enabled(&self) -> bool;
    fn auto_sync_requested(&self) -> bool;
}

impl AutoSyncSettings for WebDavSyncSettings {
    fn sync_enabled(&self) -> bool {
        self.enabled
    }
    fn auto_sync_requested(&self) -> bool {
        self.auto_sync
    }
}

impl AutoSyncSettings for S3SyncSettings {
    fn sync_enabled(&self) -> bool {
        self.enabled
    }
    fn auto_sync_requested(&self) -> bool {
        self.auto_sync
    }
}

pub(crate) fn should_run_auto_sync<S: AutoSyncSettings>(settings: Option<&S>) -> bool {
    settings.is_some_and(|sync| sync.sync_enabled() && sync.auto_sync_requested())
}

/// Transport-specific pieces of the auto-sync status reporting.
pub(crate) struct AutoSyncTarget {
    /// Log prefix, e.g. `WebDAV`.
    pub tag: &'static str,
    /// Event the frontend listens to for sync status changes.
    pub status_event: &'static str,
    /// Persists only the status block of the transport's settings.
    pub persist_status: fn(WebDavSyncStatus) -> Result<(), AppError>,
}

fn persist_auto_sync_error(
    target: &AutoSyncTarget,
    status: &mut WebDavSyncStatus,
    error: &AppError,
) {
    status.last_error = Some(error.to_string());
    status.last_error_source = Some("auto".to_string());
    let _ = (target.persist_status)(status.clone());
}

fn emit_auto_sync_status_updated(app: &AppHandle, target: &AutoSyncTarget, payload: Value) {
    if let Err(err) = app.emit(target.status_event, payload) {
        log::debug!(
            "[{}] failed to emit sync status update event: {err}",
            target.tag
        );
    }
}

/// Status event payload for a failed auto upload; must be built before the
/// error is persisted. A divergence is reported as `conflict`, flagged
/// `firstOccurrence` unless the same message (same remote device and time) is
/// already the persisted last error, so repeated flushes do not re-notify.
fn auto_sync_error_payload(status: &WebDavSyncStatus, error: &AppError) -> Value {
    let message = error.to_string();
    match error {
        AppError::RemoteDiverged { device_name, .. } => json!({
            "source": "auto",
            "status": "conflict",
            "error": message,
            "deviceName": device_name,
            "firstOccurrence": status.last_error.as_deref() != Some(message.as_str()),
        }),
        _ => json!({ "source": "auto", "status": "error", "error": message }),
    }
}

/// Whether the worker retries a failed auto upload, in which case the failure
/// is reported as `retrying` and not persisted as the last error.
fn will_retry_auto_upload(error: &AppError, final_attempt: bool) -> bool {
    !final_attempt && is_transient_sync_error(error)
}

/// Reports the outcome of an auto upload to the frontend and persists
/// failures with source `auto`, except transient failures of a non-final
/// attempt, which the worker retries.
pub(crate) fn finish_auto_upload(
    app: &AppHandle,
    target: &AutoSyncTarget,
    status: &mut WebDavSyncStatus,
    result: Result<Value, AppError>,
    final_attempt: bool,
) -> Result<(), AppError> {
    match result {
        Ok(_) => {
            emit_auto_sync_status_updated(
                app,
                target,
                json!({ "source": "auto", "status": "success" }),
            );
            Ok(())
        }
        Err(err) if will_retry_auto_upload(&err, final_attempt) => {
            emit_auto_sync_status_updated(
                app,
                target,
                json!({ "source": "auto", "status": "retrying", "error": err.to_string() }),
            );
            Err(err)
        }
        Err(err) => {
            let payload = auto_sync_error_payload(status, &err);
            persist_auto_sync_error(target, status, &err);
            emit_auto_sync_status_updated(app, target, payload);
            Err(err)
        }
    }
}

// ─── Worker ──────────────────────────────────────────────────

/// Debounces change signals from `rx` and calls `flush` once per burst.
///
/// A transient failure is retried after each wait in `backoff`; `flush`
/// receives `true` for the last allowed attempt. A change signal arriving
/// during a wait abandons the retry and starts a new debounced upload.
pub(crate) async fn run_worker_loop<F, Fut>(
    mut rx: Receiver<String>,
    tag: &'static str,
    backoff: &[Duration],
    flush: F,
) where
    F: Fn(bool) -> Fut,
    Fut: Future<Output = Result<(), AppError>>,
{
    let mut pending_signal: Option<String> = None;
    loop {
        let first_table = match pending_signal.take() {
            Some(table) => table,
            None => match rx.recv().await {
                Some(table) => table,
                None => return,
            },
        };
        let started_at = Instant::now();
        let mut merged_count = 1usize;

        while let Some(wait_for) = auto_sync_wait_duration(started_at, Instant::now()) {
            let timeout = tokio::time::timeout(wait_for, rx.recv()).await;

            match timeout {
                Ok(Some(_)) => merged_count += 1,
                Ok(None) => return,
                Err(_) => break,
            }
        }

        log::debug!(
            "[{tag}][AutoSync] Triggered by table={first_table}, merged_changes={merged_count}"
        );

        for attempt in 0..=backoff.len() {
            let final_attempt = attempt == backoff.len();
            let Err(err) = flush(final_attempt).await else {
                break;
            };
            log::warn!(
                "[{tag}][AutoSync] Upload failed (attempt {}): {err}",
                attempt + 1
            );
            if final_attempt || !is_transient_sync_error(&err) {
                break;
            }

            match tokio::time::timeout(backoff[attempt], rx.recv()).await {
                Ok(Some(table)) => {
                    log::debug!("[{tag}][AutoSync] Retry superseded by a new change");
                    pending_signal = Some(table);
                    break;
                }
                Ok(None) => return,
                Err(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        auto_sync_error_payload, auto_sync_wait_duration, enqueue_change_signal,
        is_transient_sync_error, persist_auto_sync_error, run_worker_loop, should_run_auto_sync,
        should_trigger_for_table, will_retry_auto_upload, AutoSyncChannel, AutoSyncTarget,
        SuppressionGuard, AUTO_SYNC_DEBOUNCE_MS, MAX_AUTO_SYNC_WAIT_MS,
    };
    use crate::error::AppError;
    use crate::services::sync_protocol::remote_diverged_error;
    use crate::settings::{S3SyncSettings, WebDavSyncSettings, WebDavSyncStatus};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use tokio::sync::mpsc::{channel, Sender};

    #[test]
    fn should_trigger_sync_for_config_tables_only() {
        assert!(should_trigger_for_table("providers"));
        assert!(should_trigger_for_table("settings"));
        assert!(!should_trigger_for_table("proxy_request_logs"));
        assert!(!should_trigger_for_table("provider_health"));
    }

    #[test]
    fn suppression_guard_enables_and_restores_state() {
        static CHANNEL: AutoSyncChannel = AutoSyncChannel::new();
        assert!(!CHANNEL.is_suppressed());
        {
            let _guard = SuppressionGuard::new(&CHANNEL);
            assert!(CHANNEL.is_suppressed());
        }
        assert!(!CHANNEL.is_suppressed());
    }

    #[test]
    fn suppression_guard_only_affects_its_own_channel() {
        static SUPPRESSED: AutoSyncChannel = AutoSyncChannel::new();
        static OTHER: AutoSyncChannel = AutoSyncChannel::new();
        let _guard = SuppressionGuard::new(&SUPPRESSED);
        assert!(SUPPRESSED.is_suppressed());
        assert!(!OTHER.is_suppressed());
    }

    #[tokio::test]
    async fn channel_opens_once_and_drops_signals_while_suppressed() {
        static CHANNEL: AutoSyncChannel = AutoSyncChannel::new();
        let mut rx = CHANNEL.open().expect("first open creates the channel");
        assert!(CHANNEL.open().is_none(), "second open must not replace it");

        {
            let _guard = SuppressionGuard::new(&CHANNEL);
            CHANNEL.notify("providers");
        }
        assert!(rx.try_recv().is_err(), "suppressed signal must be dropped");

        CHANNEL.notify("proxy_request_logs");
        assert!(rx.try_recv().is_err(), "non-config table must be ignored");

        CHANNEL.notify("providers");
        assert_eq!(rx.try_recv().ok().as_deref(), Some("providers"));
    }

    #[test]
    fn max_wait_caps_flush_latency_for_continuous_events() {
        let started = Instant::now();
        let later = started + Duration::from_millis(MAX_AUTO_SYNC_WAIT_MS + 1);
        assert!(auto_sync_wait_duration(started, later).is_none());
    }

    #[tokio::test]
    async fn enqueue_change_signal_drops_when_channel_is_full() {
        let (tx, _rx) = channel::<String>(1);
        assert!(enqueue_change_signal(&tx, "providers"));
        assert!(!enqueue_change_signal(&tx, "providers"));
    }

    #[test]
    fn should_run_auto_sync_requires_enabled_and_auto_sync_flag() {
        assert!(!should_run_auto_sync::<WebDavSyncSettings>(None));
        assert!(!should_run_auto_sync::<S3SyncSettings>(None));

        for (enabled, auto_sync, expected) in [
            (false, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            let webdav = WebDavSyncSettings {
                enabled,
                auto_sync,
                ..WebDavSyncSettings::default()
            };
            let s3 = S3SyncSettings {
                enabled,
                auto_sync,
                ..S3SyncSettings::default()
            };
            assert_eq!(should_run_auto_sync(Some(&webdav)), expected);
            assert_eq!(should_run_auto_sync(Some(&s3)), expected);
        }
    }

    fn discard_status(_: WebDavSyncStatus) -> Result<(), AppError> {
        Ok(())
    }

    const TEST_TARGET: AutoSyncTarget = AutoSyncTarget {
        tag: "Test",
        status_event: "test-sync-status-updated",
        persist_status: discard_status,
    };

    #[test]
    fn conflict_is_first_occurrence_only_until_persisted() {
        let mut status = WebDavSyncStatus::default();
        let conflict = remote_diverged_error("Laptop", "2026-12-01T10:00:00Z");

        let first = auto_sync_error_payload(&status, &conflict);
        assert_eq!(first["status"], "conflict");
        assert_eq!(first["source"], "auto");
        assert_eq!(first["deviceName"], "Laptop");
        assert_eq!(first["error"], conflict.to_string());
        assert_eq!(first["firstOccurrence"], true);

        persist_auto_sync_error(&TEST_TARGET, &mut status, &conflict);
        assert_eq!(status.last_error_source.as_deref(), Some("auto"));
        let repeated = auto_sync_error_payload(&status, &conflict);
        assert_eq!(repeated["firstOccurrence"], false);

        let newer = remote_diverged_error("Laptop", "2026-12-02T08:00:00Z");
        assert_eq!(
            auto_sync_error_payload(&status, &newer)["firstOccurrence"],
            true,
            "a newer remote upload starts a new divergence episode"
        );
    }

    #[test]
    fn other_errors_are_reported_as_plain_errors() {
        let status = WebDavSyncStatus::default();
        let payload = auto_sync_error_payload(&status, &AppError::Config("boom".to_string()));
        assert_eq!(payload["status"], "error");
        assert!(payload.get("firstOccurrence").is_none());
        assert!(payload.get("deviceName").is_none());
    }

    // ── Worker retries ──

    const FAST_BACKOFF: [Duration; 3] = [Duration::from_millis(5); 3];
    /// Longer than any remaining fast backoff, so a wrongful retry shows up.
    const SETTLE: Duration = Duration::from_millis(150);
    const TEST_DEADLINE: Duration = Duration::from_secs(20);

    fn transient_error() -> AppError {
        AppError::localized("webdav.put_failed", "PUT 失败", "PUT failed")
    }

    /// Scripted flush: records `(final_attempt, time)` per call and returns
    /// the next scripted result (`Ok` once the script is exhausted).
    #[derive(Clone)]
    struct ScriptedFlush {
        calls: Arc<Mutex<Vec<(bool, Instant)>>>,
        results: Arc<Mutex<VecDeque<Result<(), AppError>>>>,
    }

    impl ScriptedFlush {
        fn new(results: Vec<Result<(), AppError>>) -> Self {
            Self {
                calls: Arc::default(),
                results: Arc::new(Mutex::new(results.into())),
            }
        }

        fn flush(&self, final_attempt: bool) -> std::future::Ready<Result<(), AppError>> {
            self.calls
                .lock()
                .unwrap()
                .push((final_attempt, Instant::now()));
            std::future::ready(self.results.lock().unwrap().pop_front().unwrap_or(Ok(())))
        }

        fn call_count(&self) -> usize {
            self.calls.lock().unwrap().len()
        }

        fn flags(&self) -> Vec<bool> {
            self.calls.lock().unwrap().iter().map(|c| c.0).collect()
        }

        fn call_time(&self, index: usize) -> Instant {
            self.calls.lock().unwrap()[index].1
        }

        async fn wait_for_calls(&self, count: usize) {
            while self.call_count() < count {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        }
    }

    /// Runs the worker with `backoff` until `drive` finishes and closes the
    /// channel by dropping the sender; fails if the worker does not return.
    async fn run_worker_with<D, DFut>(backoff: &[Duration], flush: &ScriptedFlush, drive: D)
    where
        D: FnOnce(Sender<String>) -> DFut,
        DFut: std::future::Future<Output = ()>,
    {
        let (tx, rx) = channel::<String>(1);
        let worker = run_worker_loop(rx, "Test", backoff, |final_attempt| {
            flush.flush(final_attempt)
        });
        tokio::time::timeout(TEST_DEADLINE, async { tokio::join!(worker, drive(tx)) })
            .await
            .expect("worker must return once the channel is closed");
    }

    /// Sends one change signal, waits for `expected_calls` flushes plus a
    /// settle period, then closes the channel.
    async fn run_single_burst(flush: &ScriptedFlush, expected_calls: usize) {
        run_worker_with(&FAST_BACKOFF, flush, |tx| async move {
            tx.send("providers".to_string()).await.unwrap();
            flush.wait_for_calls(expected_calls).await;
            tokio::time::sleep(SETTLE).await;
            drop(tx);
        })
        .await;
    }

    #[tokio::test]
    async fn worker_retries_transient_error_then_succeeds() {
        let flush =
            ScriptedFlush::new(vec![Err(transient_error()), Err(transient_error()), Ok(())]);
        run_single_burst(&flush, 3).await;
        assert_eq!(flush.flags(), vec![false, false, false]);
    }

    #[tokio::test]
    async fn worker_does_not_retry_remote_diverged() {
        let flush = ScriptedFlush::new(vec![Err(remote_diverged_error(
            "Laptop",
            "2026-12-01T10:00:00Z",
        ))]);
        run_single_burst(&flush, 1).await;
        assert_eq!(flush.flags(), vec![false]);
    }

    #[tokio::test]
    async fn worker_does_not_retry_auth_status() {
        let flush = ScriptedFlush::new(vec![Err(AppError::localized(
            "webdav.http.status",
            "WebDAV PUT 失败: 401 Unauthorized",
            "WebDAV PUT failed: 401 Unauthorized",
        ))]);
        run_single_burst(&flush, 1).await;
        assert_eq!(flush.flags(), vec![false]);
    }

    #[tokio::test]
    async fn worker_gives_up_after_schedule() {
        let flush = ScriptedFlush::new((0..10).map(|_| Err(transient_error())).collect());
        run_single_burst(&flush, 4).await;
        assert_eq!(flush.flags(), vec![false, false, false, true]);
    }

    #[tokio::test]
    async fn new_signal_cancels_backoff() {
        let backoff = [Duration::from_millis(200); 3];
        let flush = ScriptedFlush::new(vec![Err(transient_error()), Ok(())]);
        let mut signal_at = None;
        run_worker_with(&backoff, &flush, |tx| {
            let signal_at = &mut signal_at;
            let flush = &flush;
            async move {
                tx.send("providers".to_string()).await.unwrap();
                flush.wait_for_calls(1).await;
                *signal_at = Some(Instant::now());
                tx.send("mcp_servers".to_string()).await.unwrap();
                flush.wait_for_calls(2).await;
                tokio::time::sleep(SETTLE).await;
                drop(tx);
            }
        })
        .await;

        assert_eq!(flush.flags(), vec![false, false]);
        let waited = flush
            .call_time(1)
            .duration_since(signal_at.expect("second signal sent"));
        assert!(
            waited >= Duration::from_millis(AUTO_SYNC_DEBOUNCE_MS),
            "the new signal must start a debounced upload instead of the 200 ms retry (waited {waited:?})"
        );
    }

    #[test]
    fn is_transient_sync_error_table() {
        for key in [
            "webdav.connection_failed",
            "webdav.mkcol_failed",
            "webdav.put_failed",
            "webdav.get_failed",
            "webdav.head_failed",
            "webdav.response_read_failed",
            "webdav.http.status_transient",
            "s3.connection_failed",
            "s3.put_failed",
            "s3.get_failed",
            "s3.head_failed",
            "s3.response_read_failed",
            "s3.http.status_transient",
        ] {
            assert!(
                is_transient_sync_error(&AppError::localized(key, "zh", "en")),
                "{key} should be transient"
            );
        }

        for key in [
            "webdav.http.status",
            "s3.http.status",
            "webdav.response_too_large",
            "s3.response_too_large",
            "webdav.base_url.invalid",
            "s3.url.invalid",
        ] {
            assert!(
                !is_transient_sync_error(&AppError::localized(key, "zh", "en")),
                "{key} should not be transient"
            );
        }
        assert!(!is_transient_sync_error(&remote_diverged_error(
            "Laptop",
            "2026-12-01T10:00:00Z"
        )));
        assert!(!is_transient_sync_error(&AppError::Config(
            "webdav.put_failed".to_string()
        )));
    }

    #[test]
    fn only_non_final_transient_failures_are_reported_as_retrying() {
        assert!(will_retry_auto_upload(&transient_error(), false));
        assert!(!will_retry_auto_upload(&transient_error(), true));
        let conflict = remote_diverged_error("Laptop", "2026-12-01T10:00:00Z");
        assert!(!will_retry_auto_upload(&conflict, false));
    }

    #[test]
    fn service_layer_does_not_depend_on_commands_layer() {
        let needle = ["crate", "commands", ""].join("::");
        for (name, source) in [
            ("auto_sync.rs", include_str!("auto_sync.rs")),
            ("webdav_auto_sync.rs", include_str!("webdav_auto_sync.rs")),
            ("s3_auto_sync.rs", include_str!("s3_auto_sync.rs")),
        ] {
            assert!(
                !source.contains(&needle),
                "services layer should not depend on commands layer ({name})"
            );
        }
    }
}
