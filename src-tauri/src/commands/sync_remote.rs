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

/// List the snapshots kept on the remote: the current one and up to five earlier restore points (SYNC-F3)
#[tauri::command]
#[specta::specta]
pub async fn sync_list_remote_snapshots(
    transport: SyncTransport,
) -> Result<Vec<crate::services::sync_protocol::RemoteSnapshotEntry>, AppError> {
    match transport {
        SyncTransport::Webdav => {
            let settings = crate::commands::webdav_sync::require_enabled_webdav_settings()?;
            crate::services::webdav_sync::list_snapshots(&settings).await
        }
        SyncTransport::S3 => {
            let settings = crate::commands::s3_sync::require_enabled_s3_settings()?;
            crate::services::s3_sync::list_snapshots(&settings).await
        }
    }
}

/// Restore an earlier remote snapshot into this device (SYNC-F3). A safety backup of the local database is made first; its id is returned. The remote itself is not changed
#[tauri::command]
#[specta::specta]
pub async fn sync_restore_remote_snapshot(
    state: State<'_, AppState>,
    transport: SyncTransport,
    #[allow(non_snake_case)] manifestPath: String,
) -> Result<String, AppError> {
    let db = state.db.clone();
    let _suppression = crate::services::webdav_auto_sync::AutoSyncSuppressionGuard::new();
    let backup_id = crate::services::webdav_sync::run_with_sync_lock(async {
        match transport {
            SyncTransport::Webdav => {
                let mut settings = crate::commands::webdav_sync::require_enabled_webdav_settings()?;
                crate::services::webdav_sync::restore_snapshot(&db, &mut settings, &manifestPath)
                    .await
            }
            SyncTransport::S3 => {
                let mut settings = crate::commands::s3_sync::require_enabled_s3_settings()?;
                crate::services::s3_sync::restore_snapshot(&db, &mut settings, &manifestPath).await
            }
        }
    })
    .await?;

    // 与下载一致：把当前供应商重新写入 live 配置（尽力而为）
    let db_for_sync = db.clone();
    let post = tauri::async_runtime::spawn_blocking(move || {
        crate::services::webdav_auto_sync::as_sync_own_writes(|| {
            crate::commands::sync_support::run_post_import_sync(db_for_sync)
        })
    })
    .await;
    match post {
        Ok(Ok(())) => {}
        Ok(Err(e)) => log::warn!("[Sync] post-restore live sync failed: {e}"),
        Err(e) => log::warn!("[Sync] post-restore live sync join failed: {e}"),
    }
    Ok(backup_id)
}

/// Usage totals of this device and of the other devices that share theirs through cloud sync, for the last `days` days (SYNC-F4)
#[tauri::command]
#[specta::specta]
pub async fn get_cross_device_usage(
    state: State<'_, AppState>,
    days: u32,
) -> Result<crate::services::usage_sync::CrossDeviceUsage, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::services::usage_sync::get_cross_device_usage(&db, days)
    })
    .await
    .map_err(|e| AppError::Message(format!("Cross-device usage failed: {e}")))?
}

/// Download only the shared usage totals from the enabled sync backend (WebDAV first, then S3), without importing anything else. Returns false when the remote has none (SYNC-F4)
#[tauri::command]
#[specta::specta]
pub async fn sync_refresh_remote_usage() -> Result<bool, AppError> {
    if let Some(settings) = crate::settings::get_webdav_sync_settings().filter(|s| s.enabled) {
        return crate::services::webdav_sync::refresh_remote_usage(&settings).await;
    }
    if let Some(settings) = crate::settings::get_s3_sync_settings().filter(|s| s.enabled) {
        return crate::services::s3_sync::refresh_remote_usage(&settings).await;
    }
    Err(AppError::localized(
        "sync.not_configured",
        "未启用云同步",
        "Cloud sync is not enabled.",
    ))
}
