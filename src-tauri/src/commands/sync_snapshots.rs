//! Remote snapshot history commands (CCS-302).
//!
//! `target` selects the sync backend: `"webdav"` or `"s3"`.

use serde_json::Value;
use tauri::State;

use crate::services::sync_engine::SnapshotHistoryEntry;
use crate::store::AppState;

fn unknown_target(target: &str) -> String {
    format!("Unknown sync target: {target}")
}

/// The last remote snapshots (at most 5), newest first.
#[tauri::command]
pub async fn list_remote_snapshots(target: String) -> Result<Vec<SnapshotHistoryEntry>, String> {
    match target.as_str() {
        "webdav" => super::webdav_sync::webdav_list_snapshots_impl().await,
        "s3" => super::s3_sync::s3_list_snapshots_impl().await,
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
        "webdav" => super::webdav_sync::webdav_restore_snapshot_impl(state, snapshotId).await,
        "s3" => super::s3_sync::s3_restore_snapshot_impl(state, snapshotId).await,
        other => Err(unknown_target(other)),
    }
}
