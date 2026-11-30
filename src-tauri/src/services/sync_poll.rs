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
use crate::services::sync_local::{self, SyncMode};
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

async fn poll_once(db: &Arc<Database>, app: &AppHandle) -> Result<(), crate::error::AppError> {
    let empty = std::collections::HashMap::new();
    let outcome = match sync_local::sync_mode() {
        SyncMode::Merge => sync_merge::run_active(db, &empty, "poll", true).await?,
        SyncMode::Snapshot => snapshot_pull(db).await?,
    };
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

/// Snapshot mode: download the whole remote snapshot when its manifest
/// changed and nothing local is waiting to be uploaded.
async fn snapshot_pull(
    db: &Arc<Database>,
) -> Result<sync_merge::SyncOutcome, crate::error::AppError> {
    use crate::services::sync_transport::TransportKind;
    let mut none = sync_merge::SyncOutcome {
        status: SyncOutcomeStatus::Unchanged,
        applied_remote: 0,
        kept_local: 0,
        conflicts: Vec::new(),
        manifest_hash: None,
    };
    let Some(active) = crate::services::sync_transport::active() else {
        return Ok(none);
    };
    let Some(remote) = sync_merge::fetch_manifest(active.transport.as_ref()).await? else {
        return Ok(none);
    };
    if active.status.last_remote_manifest_hash.as_deref() == Some(remote.hash.as_str()) {
        return Ok(none);
    }
    let device = sync_local::device_id();
    if crate::services::sync_records::unsynced_changes(db, &device)? > 0 {
        none.status = SyncOutcomeStatus::LocalChangesPending;
        return Ok(none);
    }
    let _w = crate::services::webdav_auto_sync::AutoSyncSuppressionGuard::new();
    let _s = crate::services::s3_auto_sync::AutoSyncSuppressionGuard::new();
    match active.kind {
        TransportKind::WebDav => {
            let Some(mut s) = crate::settings::get_webdav_sync_settings() else {
                return Ok(none);
            };
            crate::services::webdav_sync::run_with_sync_lock(
                crate::services::webdav_sync::download(db, &mut s),
            )
            .await?;
        }
        TransportKind::S3 => {
            let Some(mut s) = crate::settings::get_s3_sync_settings() else {
                return Ok(none);
            };
            crate::services::s3_sync::run_with_sync_lock(crate::services::s3_sync::download(
                db, &mut s,
            ))
            .await?;
        }
    }
    sync_merge::post_apply_sync(db);
    crate::services::activity::record(
        db,
        crate::services::activity::ActivityKind::SyncRemoteApplied,
        None,
        json!({ "service": active.transport.label(), "changes": 1, "source": "poll" }),
    );
    none.status = SyncOutcomeStatus::RemoteApplied;
    none.applied_remote = 1;
    Ok(none)
}

/// Auto sync after a local change in merge mode (used by the WebDAV/S3
/// auto-sync workers).
pub(crate) async fn auto_merge(
    db: &Arc<Database>,
    app: &AppHandle,
) -> Result<(), crate::error::AppError> {
    let empty = std::collections::HashMap::new();
    match sync_merge::run_active(db, &empty, "auto", false).await {
        Ok(outcome) => {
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
