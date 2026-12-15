//! S3 sync protocol layer (v3 manifests, v2 key layout).
//!
//! Implements manifest-based synchronization on top of the S3 transport
//! primitives in [`super::s3`]. Artifact set: `db.sql` + `skills.zip`.

use std::future::Future;
use std::sync::OnceLock;

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::s3::{self, S3Credentials};
use crate::settings::{update_s3_sync_status, S3SyncSettings, SyncedLiveIds, WebDavSyncStatus};

use super::sync_artifacts::{
    commit_snapshot, download_artifact, CommitOutcome, ObjectHead, SnapshotStore,
};
use super::sync_protocol::{
    apply_snapshot, build_local_snapshot, localized, pack_skills_zip,
    persist_sync_success_best_effort, remote_snapshot_dir_segments, sha256_hex, synced_live_ids,
    upload_unless_remote_diverged, validate_manifest_compat, AutoUploadOutcome, ConditionalPut,
    GuardedUpload, PutPrecondition, RemoteLayout, RemoteManifest, SyncManifest, MAX_MANIFEST_BYTES,
    REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
};

// ─── Sync lock ───────────────────────────────────────────────

pub fn sync_mutex() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

pub async fn run_with_sync_lock<T, Fut>(operation: Fut) -> Result<T, AppError>
where
    Fut: Future<Output = Result<T, AppError>>,
{
    let _guard = sync_mutex().lock().await;
    operation.await
}

// ─── Public API ──────────────────────────────────────────────

/// Check S3 connectivity by issuing a HEAD request against the bucket.
pub async fn check_connection(settings: &S3SyncSettings) -> Result<(), AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    s3::test_connection(&creds).await
}

/// Upload local snapshot (db + skills) to remote S3.
pub async fn upload(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
) -> Result<Value, AppError> {
    upload_snapshot(db, settings, None).await?;
    Ok(serde_json::json!({ "status": "uploaded" }))
}

/// Upload the local snapshot (content-addressed artifacts, manifest last as
/// the commit point; see [`super::sync_artifacts`]). With `guard` (auto
/// upload) every manifest write is conditional on the manifest that was read
/// (S3 conditional writes) and a 412 is reported as
/// [`GuardedUpload::PreconditionFailed`]. Without `guard` (manual upload) the
/// remote manifest is overwritten unconditionally.
async fn upload_snapshot(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
    guard: Option<Option<RemoteManifest>>,
) -> Result<GuardedUpload, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);

    let synced_ids = synced_live_ids(db);
    let skills_zip = pack_skills_zip().await?;
    let snapshot = build_local_snapshot(db, skills_zip)?;
    let store = S3Store {
        settings,
        creds: &creds,
    };
    let (manifest_hash, etag) = match commit_snapshot(&store, snapshot, guard).await? {
        CommitOutcome::PreconditionFailed => return Ok(GuardedUpload::PreconditionFailed),
        CommitOutcome::Committed {
            manifest_hash,
            etag,
        } => (manifest_hash, etag),
    };

    let _persisted =
        persist_sync_success_best_effort(settings, manifest_hash, etag, |s, hash, etag| {
            persist_sync_success(s, hash, etag, synced_ids)
        });
    Ok(GuardedUpload::Uploaded)
}

/// The S3 snapshot prefix as a [`SnapshotStore`].
struct S3Store<'a> {
    settings: &'a S3SyncSettings,
    creds: &'a S3Credentials,
}

impl SnapshotStore for S3Store<'_> {
    async fn get(
        &self,
        name: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
        s3::get_object(self.creds, &s3_key(self.settings, name), max_bytes).await
    }

    async fn head(&self, name: &str) -> Result<Option<ObjectHead>, AppError> {
        Ok(
            s3::head_object_meta(self.creds, &s3_key(self.settings, name))
                .await?
                .map(|(etag, size)| ObjectHead { etag, size }),
        )
    }

    async fn put(&self, name: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError> {
        s3::put_object(
            self.creds,
            &s3_key(self.settings, name),
            bytes,
            content_type,
        )
        .await
    }

    async fn put_conditional(
        &self,
        name: &str,
        bytes: Vec<u8>,
        content_type: &str,
        precondition: Option<&PutPrecondition>,
    ) -> Result<ConditionalPut, AppError> {
        s3::put_object_conditional(
            self.creds,
            &s3_key(self.settings, name),
            bytes,
            content_type,
            precondition,
        )
        .await
    }

    async fn delete(&self, name: &str) -> Result<(), AppError> {
        s3::delete_object(self.creds, &s3_key(self.settings, name)).await
    }
}

/// Auto-sync upload: skip (and report a conflict) when the remote manifest is not
/// the one this device last uploaded or downloaded, or when it changes while
/// uploading (conditional PUT refused with 412).
pub async fn auto_upload(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
) -> Result<AutoUploadOutcome, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let last_hash = settings.status.last_remote_manifest_hash.clone();
    let remote_conflict = settings.status.remote_conflict;
    upload_unless_remote_diverged(
        remote_conflict,
        last_hash.as_deref(),
        move || async move { s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES).await },
        |remote| upload_snapshot(db, settings, Some(remote)),
    )
    .await
}

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);

    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let (manifest_bytes, etag) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES)
        .await?
        .ok_or_else(|| {
            localized(
                "s3.sync.remote_empty",
                "远端没有可下载的同步数据",
                "No downloadable sync data found on the remote.",
            )
        })?;

    let manifest: SyncManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;

    validate_manifest_compat(&manifest, RemoteLayout::Current)?;

    // Download and verify artifacts
    let store = S3Store {
        settings,
        creds: &creds,
    };
    let db_sql = download_artifact(&store, &manifest, REMOTE_DB_SQL).await?;
    let skills_zip = download_artifact(&store, &manifest, REMOTE_SKILLS_ZIP).await?;

    // Apply snapshot
    apply_snapshot(db, &db_sql, &skills_zip)?;
    let synced_ids = synced_live_ids(db);

    let manifest_hash = sha256_hex(&manifest_bytes);
    let _persisted =
        persist_sync_success_best_effort(settings, manifest_hash, etag, |s, hash, etag| {
            persist_sync_success(s, hash, etag, synced_ids)
        });
    Ok(serde_json::json!({ "status": "downloaded" }))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &S3SyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    let manifest_key = s3_key(settings, REMOTE_MANIFEST);

    let Some((bytes, _)) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES).await? else {
        return Ok(None);
    };

    let manifest: SyncManifest = match serde_json::from_slice(&bytes) {
        Ok(manifest) => manifest,
        // A broken manifest must not block a manual upload that would repair it.
        Err(e) => {
            let err = AppError::Json {
                path: REMOTE_MANIFEST.to_string(),
                source: e,
            };
            return Ok(Some(serde_json::json!({
                "unreadable": true,
                "error": err.to_string(),
                "remotePath": s3_dir_display(settings),
            })));
        }
    };

    let compatible = validate_manifest_compat(&manifest, RemoteLayout::Current).is_ok();

    let payload = serde_json::json!({
        "deviceName": manifest.device_name,
        "createdAt": manifest.created_at,
        "snapshotId": manifest.snapshot_id,
        "version": manifest.version,
        "protocolVersion": manifest.version,
        "dbCompatVersion": manifest.db_compat_version,
        "compatible": compatible,
        "artifacts": manifest.artifacts.keys().collect::<Vec<_>>(),
        "layout": RemoteLayout::Current.as_str(),
        "remotePath": s3_dir_display(settings),
    });

    Ok(Some(payload))
}

// ─── Sync status persistence ─────────────────────────────────

fn persist_sync_success(
    settings: &mut S3SyncSettings,
    manifest_hash: String,
    etag: Option<String>,
    synced_live_ids: Option<SyncedLiveIds>,
) -> Result<(), AppError> {
    let status = WebDavSyncStatus {
        last_sync_at: Some(Utc::now().timestamp()),
        last_error: None,
        last_error_source: None,
        last_local_manifest_hash: Some(manifest_hash.clone()),
        last_remote_manifest_hash: Some(manifest_hash),
        last_remote_etag: etag,
        remote_conflict: false,
        synced_live_ids,
    };
    settings.status = status.clone();
    update_s3_sync_status(status)
}

// ─── S3 key helpers ──────────────────────────────────────────

/// Build the S3 object key for a given artifact.
///
/// Format: `{remote_root}/v{REMOTE_LAYOUT_VERSION}/db-v{DB_COMPAT_VERSION}/{profile}/{artifact}`
/// Example: `cc-switch-sync/v2/db-v6/default/manifest.json`
///
/// Slashes in `remote_root`/`profile` are normalized exactly like WebDAV. The
/// key is returned unencoded; the transport encodes each `/`-separated segment
/// (so `#`, `?`, `+`, spaces … stay inside their segment).
fn s3_key(settings: &S3SyncSettings, artifact: &str) -> String {
    let mut segs = s3_dir_segments(settings);
    segs.push(artifact.to_string());
    segs.join("/")
}

fn s3_dir_segments(settings: &S3SyncSettings) -> Vec<String> {
    remote_snapshot_dir_segments(
        &settings.remote_root,
        &settings.profile,
        RemoteLayout::Current,
    )
}

fn s3_dir_display(settings: &S3SyncSettings) -> String {
    s3_dir_segments(settings).join("/")
}

fn creds_for(settings: &S3SyncSettings) -> S3Credentials {
    S3Credentials {
        access_key_id: settings.access_key_id.clone(),
        secret_access_key: settings.secret_access_key.clone(),
        region: settings.region.clone(),
        bucket: settings.bucket.clone(),
        endpoint: settings.endpoint.clone(),
    }
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn test_settings() -> S3SyncSettings {
        S3SyncSettings {
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..S3SyncSettings::default()
        }
    }

    #[test]
    fn s3_key_uses_v2_and_correct_format() {
        let settings = test_settings();
        let key = s3_key(&settings, "manifest.json");
        assert_eq!(key, "cc-switch-sync/v2/db-v6/default/manifest.json");
    }

    #[test]
    fn s3_key_with_custom_profile() {
        let settings = S3SyncSettings {
            remote_root: "my-root".to_string(),
            profile: "work".to_string(),
            ..S3SyncSettings::default()
        };
        assert_eq!(s3_key(&settings, "db.sql"), "my-root/v2/db-v6/work/db.sql");
    }

    #[test]
    fn s3_key_matches_expected_pattern() {
        let settings = test_settings();
        let key = s3_key(&settings, "skills.zip");
        // Should follow {remote_root}/v{version}/db-v{db}/{profile}/{artifact}
        let parts: Vec<&str> = key.splitn(5, '/').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[0], "cc-switch-sync");
        assert_eq!(parts[1], "v2");
        assert_eq!(parts[2], "db-v6");
        assert_eq!(parts[3], "default");
        assert_eq!(parts[4], "skills.zip");
    }

    #[test]
    fn s3_keys_are_distinct_per_artifact_for_any_profile() {
        for (root, profile) in [
            ("cc-switch-sync", "work#2"),
            ("root?x=1", "a+b (mac)#1"),
            ("team/", "p?q"),
            ("/a//b/", "#"),
        ] {
            let settings = S3SyncSettings {
                remote_root: root.to_string(),
                profile: profile.to_string(),
                ..S3SyncSettings::default()
            };
            let keys: std::collections::BTreeSet<String> =
                [REMOTE_DB_SQL, REMOTE_SKILLS_ZIP, REMOTE_MANIFEST]
                    .into_iter()
                    .map(|a| s3_key(&settings, a))
                    .collect();
            assert_eq!(keys.len(), 3, "keys collided for {root:?}/{profile:?}");
            let creds = S3Credentials {
                access_key_id: String::new(),
                secret_access_key: String::new(),
                region: "us-east-1".to_string(),
                bucket: "b".to_string(),
                endpoint: String::new(),
            };
            let urls: std::collections::BTreeSet<String> = keys
                .iter()
                .map(|key| {
                    let url = url::Url::parse(&s3::object_url_for_test(&creds, key)).unwrap();
                    assert!(url.query().is_none() && url.fragment().is_none(), "{url}");
                    url.path().to_string()
                })
                .collect();
            assert_eq!(
                urls.len(),
                3,
                "request paths collided for {root:?}/{profile:?}"
            );
        }
    }

    #[test]
    fn s3_key_normalizes_slashes_like_webdav() {
        let a = S3SyncSettings {
            remote_root: "team/".to_string(),
            profile: "/work/".to_string(),
            ..S3SyncSettings::default()
        };
        let b = S3SyncSettings {
            remote_root: "team".to_string(),
            profile: "work".to_string(),
            ..S3SyncSettings::default()
        };
        assert_eq!(s3_key(&a, "db.sql"), "team/v2/db-v6/work/db.sql");
        assert_eq!(s3_key(&a, "db.sql"), s3_key(&b, "db.sql"));
        assert_eq!(s3_dir_display(&a), "team/v2/db-v6/work");
    }

    #[test]
    fn sync_mutex_is_singleton() {
        let m1 = sync_mutex();
        let m2 = sync_mutex();
        assert!(
            std::ptr::eq(m1, m2),
            "sync_mutex must return the same instance"
        );
    }

    #[test]
    fn creds_for_maps_all_fields() {
        let settings = S3SyncSettings {
            access_key_id: "AKID".to_string(),
            secret_access_key: "SECRET".to_string(),
            region: "us-west-2".to_string(),
            bucket: "my-bucket".to_string(),
            endpoint: "minio.local:9000".to_string(),
            ..S3SyncSettings::default()
        };
        let creds = creds_for(&settings);
        assert_eq!(creds.access_key_id, "AKID");
        assert_eq!(creds.secret_access_key, "SECRET");
        assert_eq!(creds.region, "us-west-2");
        assert_eq!(creds.bucket, "my-bucket");
        assert_eq!(creds.endpoint, "minio.local:9000");
    }
}
