//! Typed results of the WebDAV / S3 sync and config transfer commands (CA-09).
//!
//! These used to be ad-hoc `serde_json::json!` objects; the field names and
//! values are unchanged so the IPC payloads stay identical.

use serde::Serialize;

/// Result of a sync upload / download (`{ status, sourceLayout?, sourcePath?, warning? }`).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTransferResult {
    /// `uploaded` or `downloaded`.
    #[cfg_attr(test, ts(type = "\"uploaded\" | \"downloaded\""))]
    pub status: &'static str,
    /// Remote layout a WebDAV download was read from (`current` / `legacy`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "\"current\" | \"legacy\""))]
    pub source_layout: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub source_path: Option<String>,
    /// Set when the best-effort sync after a download failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub warning: Option<String>,
}

impl SyncTransferResult {
    pub fn uploaded() -> Self {
        Self {
            status: "uploaded",
            source_layout: None,
            source_path: None,
            warning: None,
        }
    }

    pub fn downloaded() -> Self {
        Self {
            status: "downloaded",
            ..Self::uploaded()
        }
    }
}

/// Summary of the remote snapshot manifest, shown before a download.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSnapshotInfo {
    pub device_name: String,
    pub created_at: String,
    pub snapshot_id: String,
    pub version: u32,
    pub protocol_version: u32,
    pub db_compat_version: Option<u32>,
    pub compatible: bool,
    pub artifacts: Vec<String>,
    #[cfg_attr(test, ts(type = "\"current\" | \"legacy\""))]
    pub layout: &'static str,
    pub remote_path: String,
}

/// `fetch_remote_info` answer: the manifest summary, or `{ "empty": true }`
/// when the remote has no snapshot yet.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum RemoteInfoResponse {
    Info(RemoteSnapshotInfo),
    Empty {
        #[cfg_attr(test, ts(type = "true"))]
        empty: bool,
    },
}

impl From<Option<RemoteSnapshotInfo>> for RemoteInfoResponse {
    fn from(info: Option<RemoteSnapshotInfo>) -> Self {
        info.map_or(Self::Empty { empty: true }, Self::Info)
    }
}

/// `{ success, message?, filePath?, backupId?, warning? }` of the config
/// import / export, connection test and settings save commands.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub file_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub backup_id: Option<String>,
    /// Set when the best-effort sync after an import failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub warning: Option<String>,
}

impl OperationResult {
    /// `{ "success": true }`
    pub fn ok() -> Self {
        Self {
            success: true,
            ..Self::default()
        }
    }

    /// `{ "success": true, "message": … }`
    pub fn ok_with(message: &str) -> Self {
        Self {
            message: Some(message.to_string()),
            ..Self::ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn v<T: Serialize>(x: &T) -> Value {
        serde_json::to_value(x).unwrap()
    }

    #[test]
    fn payloads_match_the_former_json_objects() {
        assert_eq!(v(&OperationResult::ok()), json!({ "success": true }));
        assert_eq!(
            v(&OperationResult::ok_with("WebDAV connection ok")),
            json!({ "success": true, "message": "WebDAV connection ok" })
        );
        assert_eq!(
            v(&SyncTransferResult::uploaded()),
            json!({ "status": "uploaded" })
        );
        assert_eq!(v(&RemoteInfoResponse::from(None)), json!({ "empty": true }));
        let info = RemoteSnapshotInfo {
            device_name: "d".into(),
            created_at: "t".into(),
            snapshot_id: "s".into(),
            version: 2,
            protocol_version: 2,
            db_compat_version: None,
            compatible: true,
            artifacts: vec!["db.sql".into()],
            layout: "current",
            remote_path: "/p".into(),
        };
        assert_eq!(
            v(&RemoteInfoResponse::from(Some(info))),
            json!({
                "deviceName": "d", "createdAt": "t", "snapshotId": "s", "version": 2,
                "protocolVersion": 2, "dbCompatVersion": null, "compatible": true,
                "artifacts": ["db.sql"], "layout": "current", "remotePath": "/p"
            })
        );
    }
}
