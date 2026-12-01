//! Sync conflict details (SYNC-F1).
//!
//! When the remote snapshot changed since this device last synced, the UI
//! shows both sides (device, time, schema version, content counts) and lets
//! the user keep the local data (force upload) or take the remote snapshot
//! (download, which makes a safety backup first).

use serde::Serialize;

use crate::database::content_summary::ContentSummary;
use crate::database::Database;
use crate::error::AppError;
use crate::settings::WebDavSyncStatus;

use super::sync_protocol::{remote_changed_since_last_sync, SyncManifest};

/// One side of a conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncSnapshotSide {
    pub device_name: String,
    /// RFC 3339; for the local side the time of the last successful sync
    pub created_at: Option<String>,
    pub schema_version: Option<i32>,
    pub app_version: Option<String>,
    /// Counts; None for remote snapshots uploaded by versions without them
    pub summary: Option<ContentSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictInfo {
    /// Another device uploaded since this device last synced
    pub remote_changed: bool,
    /// The local data differs from what this device last synced
    pub local_changed: bool,
    /// Uploading now would overwrite someone else's changes
    pub conflict: bool,
    pub local: SyncSnapshotSide,
    pub remote: Option<SyncSnapshotSide>,
}

/// The remote manifest and the ETag it was served with.
pub(crate) struct RemoteHead {
    pub manifest: SyncManifest,
    pub etag: Option<String>,
}

pub(crate) fn remote_side(manifest: &SyncManifest) -> SyncSnapshotSide {
    SyncSnapshotSide {
        device_name: manifest.device_name.clone(),
        created_at: Some(manifest.created_at.clone()),
        schema_version: manifest.schema_version,
        app_version: manifest.app_version.clone(),
        summary: manifest.summary.clone(),
    }
}

/// Pure decision part, testable without a database.
pub(crate) fn decide(
    status: &WebDavSyncStatus,
    remote: Option<&RemoteHead>,
    local_snapshot_id: &str,
    local: SyncSnapshotSide,
) -> SyncConflictInfo {
    let remote_changed = remote.is_some_and(|head| {
        // Same content as what we last synced is not a change, even if the ETag
        // moved (e.g. our own re-upload of identical data from another session)
        let same_content =
            status.last_snapshot_id.as_deref() == Some(head.manifest.snapshot_id.as_str());
        !same_content
            && remote_changed_since_last_sync(
                status.last_remote_etag.as_deref(),
                head.etag.as_deref().or(Some("")),
            )
    });
    let local_changed = status.last_snapshot_id.as_deref() != Some(local_snapshot_id);
    SyncConflictInfo {
        remote_changed,
        local_changed,
        conflict: remote_changed,
        local,
        remote: remote.map(|head| remote_side(&head.manifest)),
    }
}

/// Build the conflict details for the current device state.
pub(crate) fn conflict_info(
    db: &Database,
    status: &WebDavSyncStatus,
    remote: Option<&RemoteHead>,
) -> Result<SyncConflictInfo, AppError> {
    let strip = super::sync_protocol::configured_sync_passphrase().is_none();
    let snapshot = super::sync_protocol::build_local_snapshot(db, strip)?;
    let local = SyncSnapshotSide {
        device_name: snapshot.manifest.device_name.clone(),
        created_at: status
            .last_sync_at
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.to_rfc3339())),
        schema_version: Some(crate::database::SCHEMA_VERSION),
        app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        summary: Some(db.content_summary()?),
    };
    Ok(decide(status, remote, &snapshot.snapshot_id, local))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(snapshot_id: &str, etag: &str) -> RemoteHead {
        RemoteHead {
            manifest: SyncManifest {
                device_name: "Laptop".into(),
                created_at: "2026-11-30T10:00:00Z".into(),
                snapshot_id: snapshot_id.into(),
                schema_version: Some(19),
                summary: Some(ContentSummary {
                    providers: 3,
                    ..ContentSummary::default()
                }),
                ..SyncManifest::default()
            },
            etag: Some(etag.into()),
        }
    }

    fn local() -> SyncSnapshotSide {
        SyncSnapshotSide {
            device_name: "Desktop".into(),
            created_at: None,
            schema_version: Some(19),
            app_version: None,
            summary: None,
        }
    }

    fn status(etag: Option<&str>, snap: Option<&str>) -> WebDavSyncStatus {
        WebDavSyncStatus {
            last_remote_etag: etag.map(String::from),
            last_snapshot_id: snap.map(String::from),
            ..WebDavSyncStatus::default()
        }
    }

    #[test]
    fn no_remote_is_never_a_conflict() {
        let info = decide(&status(None, None), None, "local", local());
        assert!(!info.conflict && info.remote.is_none());
        assert!(info.local_changed, "never synced");
    }

    #[test]
    fn remote_uploaded_by_another_device_is_a_conflict() {
        let remote = head("remote-snap", "\"e2\"");
        let info = decide(
            &status(Some("\"e1\""), Some("mine")),
            Some(&remote),
            "mine",
            local(),
        );
        assert!(info.remote_changed && info.conflict);
        assert!(!info.local_changed);
        let side = info.remote.unwrap();
        assert_eq!(side.device_name, "Laptop");
        assert_eq!(side.summary.unwrap().providers, 3);
    }

    #[test]
    fn unchanged_remote_and_local_edit_is_not_a_conflict() {
        let remote = head("mine", "W/\"e1\"");
        let info = decide(
            &status(Some("\"e1\""), Some("mine")),
            Some(&remote),
            "edited",
            local(),
        );
        assert!(!info.remote_changed && !info.conflict);
        assert!(info.local_changed);
    }

    #[test]
    fn first_sync_against_existing_remote_is_a_conflict() {
        let remote = head("remote-snap", "\"e2\"");
        let info = decide(&status(None, None), Some(&remote), "local", local());
        assert!(info.conflict);
    }
}
