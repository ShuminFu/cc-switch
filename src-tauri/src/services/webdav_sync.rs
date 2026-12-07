//! WebDAV v2 sync protocol layer with DB compatibility subdirectories.
//!
//! Implements manifest-based synchronization on top of the HTTP transport
//! primitives in [`super::webdav`]. Artifact set: `db.sql` + `skills.zip`.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;
use serde_json::Value;

use crate::database::Database;
use crate::error::AppError;
use crate::services::webdav::{
    auth_from_credentials, build_remote_url, ensure_remote_directories, get_bytes, head_etag,
    path_segments, put_bytes, test_connection, WebDavAuth,
};
use crate::settings::{update_webdav_sync_status, WebDavSyncSettings};

use super::sync_protocol::{
    apply_snapshot, build_local_snapshot, effective_db_compat_version, localized,
    persist_sync_success_best_effort, run_blocking, sha256_hex, upload_auto_with, upload_with,
    validate_artifact_size_limit, validate_manifest_compat, verify_artifact, ArtifactMeta,
    RemoteLayout, RemoteStore, SyncManifest, SyncRecord, DB_COMPAT_VERSION, MAX_MANIFEST_BYTES,
    MAX_SYNC_ARTIFACT_BYTES, PROTOCOL_VERSION, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
};

pub(crate) mod archive;

// ─── Sync lock ───────────────────────────────────────────────

// One lock shared with every other transport; see `sync_protocol::sync_mutex`.
pub use super::sync_protocol::run_with_sync_lock;
// Production code reaches the raw mutex via `sync_protocol::sync_mutex`; the
// old path stays available to tests to prove both transports share it.
#[cfg(test)]
pub use super::sync_protocol::sync_mutex;

struct RemoteSnapshot {
    layout: RemoteLayout,
    manifest: SyncManifest,
    manifest_bytes: Vec<u8>,
    manifest_etag: Option<String>,
}
// ─── Public API ──────────────────────────────────────────────

/// Check WebDAV connectivity and ensure remote directory structure.
pub async fn check_connection(settings: &WebDavSyncSettings) -> Result<(), AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    test_connection(&settings.base_url, &auth).await?;
    let dir_segs = remote_dir_segments(settings, RemoteLayout::Current);
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;
    Ok(())
}

/// Upload local snapshot (db + skills) to remote.
pub async fn upload(
    db: Arc<Database>,
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let store = WebDavStore::new(settings);
    let snapshot = run_blocking(move || build_local_snapshot(&db));
    upload_with(&store, snapshot, |record| {
        persist_sync_success(settings, record)
    })
    .await
}

/// Automatic upload with a pull-before-push guard.
///
/// Used by the auto-sync worker instead of [`upload`]: it first fetches the
/// Current-layout remote manifest and only uploads when the remote is absent or
/// is exactly what this device last synced (see `sync_protocol::decide_upload`
/// and `sync_protocol::upload_auto_with`). If another device uploaded in the
/// meantime, nothing is written and a `sync.remote_changed` error tells the
/// user to download first or upload manually. Manual uploads keep using
/// [`upload`].
///
/// Must not take the sync lock: the caller (the auto-sync worker) already holds it.
pub async fn upload_auto(
    db: Arc<Database>,
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let store = WebDavStore::new(settings);
    let status = settings.status.clone();
    let snapshot = run_blocking(move || build_local_snapshot(&db));
    upload_auto_with(&store, snapshot, &status, |record| {
        persist_sync_success(settings, record)
    })
    .await
}

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: Arc<Database>,
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let snapshot = find_remote_snapshot(settings, &auth)
        .await?
        .ok_or_else(|| {
            localized(
                "webdav.sync.remote_empty",
                "远端没有可下载的同步数据",
                "No downloadable sync data found on the remote.",
            )
        })?;

    validate_manifest_compat(&snapshot.manifest, snapshot.layout)?;

    // Download and verify artifacts
    let db_sql = download_and_verify(
        settings,
        &auth,
        snapshot.layout,
        REMOTE_DB_SQL,
        &snapshot.manifest.artifacts,
    )
    .await?;
    let skills_zip = download_and_verify(
        settings,
        &auth,
        snapshot.layout,
        REMOTE_SKILLS_ZIP,
        &snapshot.manifest.artifacts,
    )
    .await?;

    // Apply snapshot (off the async workers: unzip and SQL import block; the skills
    // swap is a rename)
    run_blocking(move || apply_snapshot(&db, &db_sql, &skills_zip)).await?;

    let record =
        SyncRecord::downloaded(sha256_hex(&snapshot.manifest_bytes), snapshot.manifest_etag);
    let _persisted = persist_sync_success_best_effort(settings, record, persist_sync_success);
    Ok(serde_json::json!({
        "status": "downloaded",
        "sourceLayout": snapshot.layout.as_str(),
        "sourcePath": remote_dir_display(settings, snapshot.layout),
    }))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &WebDavSyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let Some(snapshot) = find_remote_snapshot(settings, &auth).await? else {
        return Ok(None);
    };
    let compatible = validate_manifest_compat(&snapshot.manifest, snapshot.layout).is_ok();
    let db_compat_version = effective_db_compat_version(&snapshot.manifest, snapshot.layout);

    let payload = serde_json::json!({
        "deviceName": snapshot.manifest.device_name,
        "createdAt": snapshot.manifest.created_at,
        "snapshotId": snapshot.manifest.snapshot_id,
        "version": snapshot.manifest.version,
        "protocolVersion": snapshot.manifest.version,
        "dbCompatVersion": db_compat_version,
        "compatible": compatible,
        "artifacts": snapshot.manifest.artifacts.keys().collect::<Vec<_>>(),
        "layout": snapshot.layout.as_str(),
        "remotePath": remote_dir_display(settings, snapshot.layout),
    });

    Ok(Some(payload))
}

// ─── Sync status persistence ─────────────────────────────────

fn persist_sync_success(
    settings: &mut WebDavSyncSettings,
    record: SyncRecord,
) -> Result<(), AppError> {
    let status = record.into_status(Utc::now().timestamp());
    settings.status = status.clone();
    update_webdav_sync_status(status)
}

async fn find_remote_snapshot(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
) -> Result<Option<RemoteSnapshot>, AppError> {
    if let Some(snapshot) = fetch_remote_snapshot(settings, auth, RemoteLayout::Current).await? {
        return Ok(Some(snapshot));
    }
    fetch_remote_snapshot(settings, auth, RemoteLayout::Legacy).await
}

async fn fetch_remote_snapshot(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
    layout: RemoteLayout,
) -> Result<Option<RemoteSnapshot>, AppError> {
    let manifest_url = remote_file_url(settings, layout, REMOTE_MANIFEST)?;
    let Some((manifest_bytes, manifest_etag)) =
        get_bytes(&manifest_url, auth, MAX_MANIFEST_BYTES).await?
    else {
        return Ok(None);
    };

    let manifest: SyncManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;

    Ok(Some(RemoteSnapshot {
        layout,
        manifest,
        manifest_bytes,
        manifest_etag,
    }))
}
// ─── Download & verify ───────────────────────────────────────

async fn download_and_verify(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
    layout: RemoteLayout,
    artifact_name: &str,
    artifacts: &BTreeMap<String, ArtifactMeta>,
) -> Result<Vec<u8>, AppError> {
    let meta = artifacts.get(artifact_name).ok_or_else(|| {
        localized(
            "webdav.sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {artifact_name}"),
            format!("Manifest missing artifact: {artifact_name}"),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;

    let url = remote_file_url(settings, layout, artifact_name)?;
    let (bytes, _) = get_bytes(&url, auth, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "webdav.sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {artifact_name}"),
                format!("Remote artifact file missing: {artifact_name}"),
            )
        })?;

    verify_artifact(&bytes, artifact_name, meta)?;
    Ok(bytes)
}

// ─── Remote store ────────────────────────────────────────────

/// The Current-layout directory of a WebDAV remote, as a [`RemoteStore`].
///
/// Owns copies of what it needs, so the caller can keep `&mut` access to the
/// settings (the persist closure writes the sync status).
struct WebDavStore {
    base_url: String,
    dir_segs: Vec<String>,
    auth: WebDavAuth,
}

impl WebDavStore {
    fn new(settings: &WebDavSyncSettings) -> Self {
        Self {
            base_url: settings.base_url.clone(),
            dir_segs: remote_dir_segments(settings, RemoteLayout::Current),
            auth: auth_for(settings),
        }
    }

    fn file_url(&self, name: &str) -> Result<String, AppError> {
        let mut segs = self.dir_segs.clone();
        segs.extend(path_segments(name).map(str::to_string));
        build_remote_url(&self.base_url, &segs)
    }
}

impl RemoteStore for WebDavStore {
    fn label(&self) -> &'static str {
        "WebDAV"
    }

    fn has_directories(&self) -> bool {
        true
    }

    async fn prepare(&self) -> Result<(), AppError> {
        ensure_remote_directories(&self.base_url, &self.dir_segs, &self.auth).await
    }

    async fn get(
        &self,
        name: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
        get_bytes(&self.file_url(name)?, &self.auth, max_bytes).await
    }

    async fn put(&self, name: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError> {
        put_bytes(&self.file_url(name)?, &self.auth, bytes, content_type).await
    }

    async fn head_etag(&self, name: &str) -> Result<Option<String>, AppError> {
        head_etag(&self.file_url(name)?, &self.auth).await
    }
}

// ─── Remote path helpers ─────────────────────────────────────

fn remote_dir_segments(settings: &WebDavSyncSettings, layout: RemoteLayout) -> Vec<String> {
    let mut segs = Vec::new();
    segs.extend(path_segments(&settings.remote_root).map(str::to_string));
    segs.push(format!("v{PROTOCOL_VERSION}"));
    if layout == RemoteLayout::Current {
        segs.push(format!("db-v{DB_COMPAT_VERSION}"));
    }
    segs.extend(path_segments(&settings.profile).map(str::to_string));
    segs
}

fn remote_file_url(
    settings: &WebDavSyncSettings,
    layout: RemoteLayout,
    file_name: &str,
) -> Result<String, AppError> {
    let mut segs = remote_dir_segments(settings, layout);
    segs.extend(path_segments(file_name).map(str::to_string));
    build_remote_url(&settings.base_url, &segs)
}

fn remote_dir_display(settings: &WebDavSyncSettings, layout: RemoteLayout) -> String {
    let segs = remote_dir_segments(settings, layout);
    format!("/{}", segs.join("/"))
}

fn auth_for(settings: &WebDavSyncSettings) -> WebDavAuth {
    auth_from_credentials(&settings.username, &settings.password)
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_dir_segments_uses_current_layout() {
        let settings = WebDavSyncSettings {
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        let segs = remote_dir_segments(&settings, RemoteLayout::Current);
        assert_eq!(segs, vec!["cc-switch-sync", "v2", "db-v6", "default"]);
    }

    #[test]
    fn remote_dir_segments_uses_legacy_layout() {
        let settings = WebDavSyncSettings {
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        let segs = remote_dir_segments(&settings, RemoteLayout::Legacy);
        assert_eq!(segs, vec!["cc-switch-sync", "v2", "default"]);
    }

    #[test]
    fn store_urls_match_current_layout_file_urls() {
        let settings = WebDavSyncSettings {
            base_url: "https://dav.example.com/dav/".to_string(),
            remote_root: "cc-switch-sync".to_string(),
            profile: "a b/c".to_string(),
            ..WebDavSyncSettings::default()
        };
        let store = WebDavStore::new(&settings);
        for name in [REMOTE_DB_SQL, REMOTE_SKILLS_ZIP, REMOTE_MANIFEST] {
            assert_eq!(
                store.file_url(name).expect("store url"),
                remote_file_url(&settings, RemoteLayout::Current, name).expect("file url"),
            );
        }
        assert_eq!(
            store.dir_segs,
            remote_dir_segments(&settings, RemoteLayout::Current)
        );
        // WebDAV collections must exist before a write: an auto upload whose
        // manifest GET finds nothing runs the directory check (SYNC-26).
        assert!(store.has_directories());
    }
}
