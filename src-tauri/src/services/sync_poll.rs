//! Background sync (TS-02): poll the remote manifest hash every
//! `pollIntervalMinutes` (default 10, exponential backoff on errors) and
//! pull remote changes when this device has no unsynced local changes.
//!
//! An unchanged manifest hash costs one small GET and never downloads the
//! artifacts (`sync_merge::tests::background_pull_skips_download_when_manifest_is_unchanged`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tauri::{AppHandle, Emitter};

use crate::database::Database;
use crate::services::sync_local;
use crate::services::sync_merge::{self, SyncOutcomeStatus};

static STARTED: AtomicBool = AtomicBool::new(false);

/// Emitted after a background pull applied remote changes or found
/// conflicts / a rotated passphrase (payload: `{status, changes, error?}`).
pub const SYNC_BACKGROUND_EVENT: &str = "sync-background-updated";

fn enabled() -> Option<Duration> {
    let cfg = sync_local::load();
    if !cfg.background_poll {
        return None;
    }
    let active = crate::services::sync_transport::active()?;
    if !active.auto_sync {
        return None;
    }
    Some(Duration::from_secs(
        u64::from(cfg.poll_interval_minutes.max(1)) * 60,
    ))
}

/// One background poll: a pull-only record merge (CA-12: the only mode).
pub(crate) async fn poll_outcome(
    db: &Arc<Database>,
) -> Result<sync_merge::SyncOutcome, crate::error::AppError> {
    let empty = std::collections::HashMap::new();
    sync_merge::run_active(db, &empty, "poll", true).await
}

async fn poll_once(db: &Arc<Database>, app: &AppHandle) -> Result<(), crate::error::AppError> {
    let outcome = poll_outcome(db).await?;
    if matches!(
        outcome.status,
        SyncOutcomeStatus::RemoteApplied | SyncOutcomeStatus::Conflicts
    ) {
        let _ = app.emit(
            SYNC_BACKGROUND_EVENT,
            json!({ "status": outcome.status, "changes": outcome.applied_remote }),
        );
        let _ = app.emit(
            "webdav-sync-status-updated",
            json!({ "source": "poll", "status": "success" }),
        );
    }
    Ok(())
}

/// Auto sync after a local change (used by the WebDAV/S3/folder auto-sync
/// workers).
pub(crate) async fn auto_merge(
    db: &Arc<Database>,
    app: &AppHandle,
) -> Result<(), crate::error::AppError> {
    let empty = std::collections::HashMap::new();
    let active = crate::services::sync_transport::active();
    let had_error = active
        .as_ref()
        .is_some_and(|a| a.status.last_error.is_some());
    match sync_merge::run_active(db, &empty, "auto", false).await {
        Ok(outcome) => {
            // FEAT-15: auto sync runs often; only report a recovery.
            if had_error {
                crate::services::activity::record(
                    db,
                    crate::services::activity::ActivityKind::SyncDone,
                    None,
                    json!({ "service": active.map(|a| a.transport.label()).unwrap_or("Sync") }),
                );
            }
            let _ = app.emit(
                "webdav-sync-status-updated",
                json!({ "source": "auto", "status": "success" }),
            );
            if matches!(
                outcome.status,
                SyncOutcomeStatus::RemoteApplied
                    | SyncOutcomeStatus::Merged
                    | SyncOutcomeStatus::Conflicts
            ) {
                let _ = app.emit(
                    SYNC_BACKGROUND_EVENT,
                    json!({ "status": outcome.status, "changes": outcome.applied_remote }),
                );
            }
            Ok(())
        }
        Err(err) => {
            let _ = app.emit(
                "webdav-sync-status-updated",
                json!({ "source": "auto", "status": "error", "error": err.to_string() }),
            );
            crate::services::activity::record(
                db,
                crate::services::activity::ActivityKind::SyncFailed,
                None,
                json!({ "service": "Sync", "error": err.to_string() }),
            );
            Err(err)
        }
    }
}

pub fn start_worker(db: Arc<Database>, app: AppHandle) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut failures = 0u32;
        // Give startup (and the startup download) a head start.
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            let Some(interval) = enabled() else {
                tokio::time::sleep(Duration::from_secs(60)).await;
                continue;
            };
            match poll_once(&db, &app).await {
                Ok(()) => failures = 0,
                Err(e) => {
                    failures = failures.saturating_add(1);
                    log::info!("[sync] background poll failed ({failures}x): {e}");
                    if e.code() == "sync.passphrase_rotated" {
                        let _ = app.emit(
                            SYNC_BACKGROUND_EVENT,
                            json!({ "status": "passphraseRotated", "error": e.to_string() }),
                        );
                    }
                }
            }
            tokio::time::sleep(sync_merge::next_poll_delay(interval, failures)).await;
        }
    });
}
