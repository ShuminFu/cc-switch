//! S3 v2 sync protocol layer.
//!
//! Implements manifest-based synchronization on top of the S3 transport
//! primitives in [`super::s3`]. Artifact set: `db.sql` + `skills.zip`.

use std::future::Future;

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::s3::{self, S3Credentials};
use crate::settings::{update_s3_sync_status, S3SyncSettings, WebDavSyncStatus};

use super::sync_engine::{self, SyncTransport};
use super::sync_protocol::{
    localized, persist_sync_success_best_effort, sha256_hex, ConditionalPutOutcome,
    PutPrecondition, RemoteLayout, DB_COMPAT_VERSION, PROTOCOL_VERSION,
};

// ─── Sync lock ───────────────────────────────────────────────

/// The process-wide sync lock, shared with WebDAV (CCS-413): both apply to
/// the same database and skills directory.
pub fn sync_mutex() -> &'static tokio::sync::Mutex<()> {
    sync_engine::sync_apply_lock()
}

pub async fn run_with_sync_lock<T, Fut>(operation: Fut) -> Result<T, AppError>
where
    Fut: Future<Output = Result<T, AppError>>,
{
    let _guard = sync_mutex().lock().await;
    operation.await
}

// ─── Transport ───────────────────────────────────────────────

/// S3 storage rooted at the profile prefix.
pub(crate) struct S3Transport<'a> {
    settings: &'a S3SyncSettings,
    creds: S3Credentials,
}

impl<'a> S3Transport<'a> {
    pub(crate) fn new(settings: &'a S3SyncSettings) -> Self {
        Self {
            settings,
            creds: creds_for(settings),
        }
    }
}

impl SyncTransport for S3Transport<'_> {
    fn name(&self) -> &'static str {
        "S3"
    }

    fn remote_key(&self) -> String {
        format!(
            "s3:{}|{}|{}",
            self.settings.endpoint,
            self.settings.bucket,
            s3_dir_display(self.settings)
        )
    }

    async fn ensure_dir(&self, _rel_dir: &str) -> Result<(), AppError> {
        Ok(())
    }

    async fn put(&self, rel: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError> {
        s3::put_object(
            &self.creds,
            &s3_key(self.settings, rel),
            bytes,
            content_type,
        )
        .await
    }

    async fn put_if(
        &self,
        rel: &str,
        bytes: Vec<u8>,
        content_type: &str,
        precondition: &PutPrecondition,
    ) -> Result<ConditionalPutOutcome, AppError> {
        s3::put_object_conditional(
            &self.creds,
            &s3_key(self.settings, rel),
            bytes,
            content_type,
            precondition,
        )
        .await
    }

    async fn get(
        &self,
        rel: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
        s3::get_object(&self.creds, &s3_key(self.settings, rel), max_bytes).await
    }

    async fn list_dir(&self, rel_dir: &str) -> Result<Vec<String>, AppError> {
        let prefix = format!(
            "{}/",
            s3_key(self.settings, rel_dir.trim_end_matches('/')).trim_end_matches('/')
        );
        s3::list_children(&self.creds, &prefix).await
    }

    async fn etag(&self, rel: &str) -> Result<Option<String>, AppError> {
        s3::head_object(&self.creds, &s3_key(self.settings, rel)).await
    }

    async fn delete(&self, rel: &str) -> Result<(), AppError> {
        // S3 has no directories: deleting the objects is enough.
        if rel.ends_with('/') {
            return Ok(());
        }
        s3::delete_object(&self.creds, &s3_key(self.settings, rel)).await
    }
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
    force: bool,
) -> Result<Value, AppError> {
    upload_with_options(db, settings, force, false).await
}

/// [`upload`] with the explicit "re-initialise remote" option (CCS-404).
pub async fn upload_with_options(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
    force: bool,
    reinitialize: bool,
) -> Result<Value, AppError> {
    settings.validate()?;
    let outcome = {
        let transport = S3Transport::new(settings);
        sync_engine::upload_with(
            &transport,
            db,
            sync_engine::UploadOptions {
                last_known_remote_hash: settings.status.last_remote_manifest_hash.as_deref(),
                force,
                reinitialize,
            },
        )
        .await?
    };
    let _persisted = persist_sync_success_best_effort(
        settings,
        outcome.manifest_hash,
        outcome.etag,
        persist_sync_success,
    );
    Ok(serde_json::json!({ "status": "uploaded" }))
}

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let remote = {
        let transport = S3Transport::new(settings);
        let remote = sync_engine::fetch_manifest(&transport)
            .await?
            .ok_or_else(|| {
                localized(
                    "s3.sync.remote_empty",
                    "远端没有可下载的同步数据",
                    "No downloadable sync data found on the remote.",
                )
            })?;
        sync_engine::download_and_apply(&transport, db, &remote, RemoteLayout::Current).await?;
        remote
    };

    let manifest_hash = sha256_hex(&remote.bytes);
    let _persisted = persist_sync_success_best_effort(
        settings,
        manifest_hash,
        remote.etag,
        persist_sync_success,
    );
    Ok(serde_json::json!({ "status": "downloaded" }))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &S3SyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let transport = S3Transport::new(settings);
    let Some(remote) = sync_engine::fetch_manifest(&transport).await? else {
        return Ok(None);
    };
    Ok(Some(sync_engine::remote_info_json(
        &remote.manifest,
        RemoteLayout::Current,
        s3_dir_display(settings),
    )))
}

/// Remote snapshot history (CCS-302), newest first.
pub async fn list_snapshots(
    settings: &S3SyncSettings,
) -> Result<Vec<sync_engine::SnapshotHistoryEntry>, AppError> {
    settings.validate()?;
    sync_engine::list_snapshots(&S3Transport::new(settings)).await
}

/// Apply snapshot `snapshot_id` from the remote history.
pub async fn restore_snapshot(
    db: &crate::database::Database,
    settings: &S3SyncSettings,
    snapshot_id: &str,
) -> Result<Value, AppError> {
    settings.validate()?;
    sync_engine::restore_snapshot(&S3Transport::new(settings), db, snapshot_id).await?;
    Ok(serde_json::json!({ "status": "restored", "snapshotId": snapshot_id }))
}

// ─── Sync status persistence ─────────────────────────────────

fn persist_sync_success(
    settings: &mut S3SyncSettings,
    manifest_hash: String,
    etag: Option<String>,
) -> Result<(), AppError> {
    let status = WebDavSyncStatus {
        last_sync_at: Some(Utc::now().timestamp()),
        last_error: None,
        last_error_source: None,
        last_local_manifest_hash: Some(manifest_hash.clone()),
        last_remote_manifest_hash: Some(manifest_hash),
        last_remote_etag: etag,
    };
    settings.status = status.clone();
    update_s3_sync_status(status)
}

// ─── S3 key helpers ──────────────────────────────────────────

/// Build the S3 object key for a given artifact.
///
/// Format: `{remote_root}/v{PROTOCOL_VERSION}/db-v{DB_COMPAT_VERSION}/{profile}/{artifact}`
/// Example: `cc-switch-sync/v2/db-v6/default/manifest.json`
fn s3_key(settings: &S3SyncSettings, artifact: &str) -> String {
    format!(
        "{}/v{}/db-v{}/{}/{}",
        settings.remote_root, PROTOCOL_VERSION, DB_COMPAT_VERSION, settings.profile, artifact
    )
}

fn s3_dir_display(settings: &S3SyncSettings) -> String {
    format!(
        "{}/v{}/db-v{}/{}",
        settings.remote_root, PROTOCOL_VERSION, DB_COMPAT_VERSION, settings.profile
    )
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

    /// CCS-413: a WebDAV and an S3 sync never apply at the same time.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_webdav_and_s3_apply_serialises() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        assert!(std::ptr::eq(
            sync_mutex(),
            crate::services::webdav_sync::sync_mutex()
        ));
        let active = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for i in 0..8 {
            let active = active.clone();
            let max_seen = max_seen.clone();
            tasks.push(tokio::spawn(async move {
                let op = async move {
                    let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_seen.fetch_max(now, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                    active.fetch_sub(1, Ordering::SeqCst);
                    Ok::<(), AppError>(())
                };
                if i % 2 == 0 {
                    crate::services::webdav_sync::run_with_sync_lock(op).await
                } else {
                    run_with_sync_lock(op).await
                }
            }));
        }
        for t in tasks {
            t.await.unwrap().unwrap();
        }
        assert_eq!(max_seen.load(Ordering::SeqCst), 1);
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
