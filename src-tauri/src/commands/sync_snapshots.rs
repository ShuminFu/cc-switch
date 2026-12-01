//! Remote snapshot history commands (CCS-302).
//!
//! `target` selects the sync backend: `"webdav"` or `"s3"`.

use serde_json::Value;
use tauri::State;

use super::sync_backend;
use crate::services::sync_backend::{S3Backend, SyncBackend, WebDavBackend};
use crate::services::sync_engine::SnapshotHistoryEntry;
use crate::store::AppState;

fn unknown_target(target: &str) -> String {
    format!("Unknown sync target: {target}")
}

/// The last remote snapshots (at most 5), newest first.
#[tauri::command]
pub async fn list_remote_snapshots(target: String) -> Result<Vec<SnapshotHistoryEntry>, String> {
    match target.as_str() {
        WebDavBackend::ID => sync_backend::list_snapshots::<WebDavBackend>().await,
        S3Backend::ID => sync_backend::list_snapshots::<S3Backend>().await,
        other => Err(unknown_target(other)),
    }
}

/// Download and apply a snapshot from the remote history. The remote's
/// current state is not modified; the next upload publishes the restored data.
#[tauri::command]
pub async fn restore_remote_snapshot(
    state: State<'_, AppState>,
    target: String,
    #[allow(non_snake_case)] snapshotId: String,
) -> Result<Value, String> {
    match target.as_str() {
        WebDavBackend::ID => {
            sync_backend::restore_snapshot::<WebDavBackend>(state, snapshotId).await
        }
        S3Backend::ID => sync_backend::restore_snapshot::<S3Backend>(state, snapshotId).await,
        other => Err(unknown_target(other)),
    }
}
