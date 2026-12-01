//! Transport-generic sync commands (SYNC-F1 and later): one command takes
//! `transport` instead of a WebDAV and an S3 copy of every command.

use serde::Deserialize;
use tauri::State;

use crate::error::AppError;
use crate::services::sync_conflict::{RemoteHead, SyncConflictInfo};
use crate::store::AppState;

/// Which configured sync backend a command acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum SyncTransport {
    Webdav,
    S3,
}

/// The remote head and this backend's persisted sync status.
async fn remote_head_and_status(
    transport: SyncTransport,
) -> Result<(Option<RemoteHead>, crate::settings::WebDavSyncStatus), AppError> {
    match transport {
        SyncTransport::Webdav => {
            let settings = crate::commands::webdav_sync::require_enabled_webdav_settings()?;
            let head = crate::services::webdav_sync::fetch_remote_head(&settings).await?;
            Ok((head, settings.status))
        }
        SyncTransport::S3 => {
            let settings = crate::commands::s3_sync::require_enabled_s3_settings()?;
            let head = crate::services::s3_sync::fetch_remote_head(&settings).await?;
            Ok((head, settings.status))
        }
    }
}

/// Compare the local data with the remote snapshot before uploading (SYNC-F1): device, time, schema version and provider / MCP counts of both sides, and whether another device uploaded since this device last synced
#[tauri::command]
#[specta::specta]
pub async fn sync_check_conflict(
    state: State<'_, AppState>,
    transport: SyncTransport,
) -> Result<SyncConflictInfo, AppError> {
    let (head, status) = remote_head_and_status(transport).await?;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::services::sync_conflict::conflict_info(&db, &status, head.as_ref())
    })
    .await
    .map_err(|e| AppError::Message(format!("Conflict check failed: {e}")))?
}
