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

/// Reports the outcome of an auto upload to the frontend and persists
/// failures with source `auto`.
pub(crate) fn finish_auto_upload(
    app: &AppHandle,
    target: &AutoSyncTarget,
    status: &mut WebDavSyncStatus,
    result: Result<Value, AppError>,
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
pub(crate) async fn run_worker_loop<F, Fut>(mut rx: Receiver<String>, tag: &'static str, flush: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<(), AppError>>,
{
    while let Some(first_table) = rx.recv().await {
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

        if let Err(err) = flush().await {
            log::warn!("[{tag}][AutoSync] Upload failed: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        auto_sync_error_payload, auto_sync_wait_duration, enqueue_change_signal,
        persist_auto_sync_error, should_run_auto_sync, should_trigger_for_table, AutoSyncChannel,
        AutoSyncTarget, SuppressionGuard, MAX_AUTO_SYNC_WAIT_MS,
    };
    use crate::error::AppError;
    use crate::services::sync_protocol::remote_diverged_error;
    use crate::settings::{S3SyncSettings, WebDavSyncSettings, WebDavSyncStatus};
    use std::time::{Duration, Instant};
    use tokio::sync::mpsc::channel;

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
