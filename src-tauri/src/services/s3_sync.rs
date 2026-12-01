//! S3 v2 sync protocol layer.
//!
//! Implements manifest-based synchronization on top of the S3 transport
//! primitives in [`super::s3`]. Artifact set: `db.sql` + `skills.zip`.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::OnceLock;

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::s3::{self, S3Credentials};
use crate::settings::{update_s3_sync_status, S3SyncSettings, WebDavSyncStatus};

use crate::services::webdav::{PutOutcome, PutPrecondition};

use super::sync_protocol::{
    apply_snapshot, artifact_content_type, artifact_location, build_local_snapshot, conflict_json,
    is_upload_conflict, localized, mark_conflict, objects_to_upload,
    persist_sync_success_best_effort, sha256_hex, snapshot_manifest, stale_objects,
    unreferenced_objects, validate_artifact_size_limit, validate_manifest_compat, verify_artifact,
    ArtifactMeta, RemoteLayout, SnapshotOutcome, SyncManifest, UploadGuard, DB_COMPAT_VERSION,
    MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES, PROTOCOL_VERSION, REMOTE_DB_SQL, REMOTE_MANIFEST,
    REMOTE_SKILLS_ZIP,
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
///
/// FIX-24: refused (status `conflict`) when the remote manifest is not one
/// `guard` allows overwriting; the manifest PUT carries an ETag precondition
/// for providers that honour it. Artifacts go to content-addressed keys
/// first, so a refused upload has replaced nothing the remote uses (see
/// "Content-addressed artifacts" in `sync_protocol`).
pub async fn upload(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
    guard: &UploadGuard,
) -> Result<Value, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);

    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let remote = fetch_remote_manifest(&creds, &manifest_key).await?;
    if is_upload_conflict(
        guard,
        remote.as_ref().map(|(bytes, m, _)| (bytes.as_slice(), m)),
        settings.status.last_remote_manifest_hash.as_deref(),
    ) {
        return Ok(record_conflict(
            settings,
            remote.as_ref().map(|(_, m, _)| m),
        ));
    }
    let precondition = match (guard, &remote) {
        (UploadGuard::Force, _) => PutPrecondition::None,
        (_, None) => PutPrecondition::IfNoneMatchAny,
        (_, Some((_, _, etag))) => etag
            .clone()
            .map(PutPrecondition::IfMatch)
            .unwrap_or(PutPrecondition::None),
    };

    let snapshot = build_local_snapshot(db)?;
    let new_manifest = snapshot_manifest(&snapshot)?;
    let replaced = remote.as_ref().map(|(_, m, _)| m);

    // FIX-24 (1): artifacts under content-addressed keys first.
    let remote_unchanged = matches!(precondition, PutPrecondition::IfMatch(_));
    let mut written = Vec::new();
    for (_, object, bytes) in objects_to_upload(&snapshot, replaced, remote_unchanged) {
        let key = s3_key(settings, &object);
        s3::put_object(&creds, &key, bytes.to_vec(), artifact_content_type(&object)).await?;
        written.push(object);
    }

    // (2) The manifest, conditionally.
    let outcome = s3::put_object_if(
        &creds,
        &manifest_key,
        snapshot.manifest_bytes.clone(),
        "application/json",
        &precondition,
    )
    .await?;
    if outcome == PutOutcome::PreconditionFailed {
        let latest = fetch_remote_manifest(&creds, &manifest_key)
            .await
            .ok()
            .flatten();
        if let Some((_, latest_manifest, _)) = &latest {
            delete_objects(
                settings,
                &creds,
                unreferenced_objects(&written, latest_manifest),
            )
            .await;
        }
        return Ok(record_conflict(
            settings,
            latest.as_ref().map(|(_, m, _)| m),
        ));
    }

    // (3) Legacy keys for older clients (dual-write, after the manifest).
    for (name, bytes) in [
        (REMOTE_DB_SQL, &snapshot.db_sql),
        (REMOTE_SKILLS_ZIP, &snapshot.skills_zip),
    ] {
        let key = s3_key(settings, name);
        if let Err(e) =
            s3::put_object(&creds, &key, bytes.clone(), artifact_content_type(name)).await
        {
            log::warn!("[S3] legacy copy {name} for older clients failed: {e}");
        }
    }

    // (4) Collect the objects only the replaced manifest used.
    if let Some(old) = replaced {
        delete_objects(settings, &creds, stale_objects(old, &new_manifest)).await;
    }

    // Fetch etag (best-effort, don't fail the upload)
    let etag = match s3::head_object(&creds, &manifest_key).await {
        Ok(e) => e,
        Err(e) => {
            log::debug!("[S3] Failed to fetch ETag after upload: {e}");
            None
        }
    };

    let _persisted = persist_sync_success_best_effort(
        settings,
        snapshot.manifest_hash,
        etag,
        persist_sync_success,
    );
    Ok(serde_json::json!({ "status": "uploaded" }))
}

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
    confirmed_fingerprint: Option<&str>,
) -> Result<Value, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);

    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let (manifest_bytes, etag) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES)
        .await?
        .ok_or_else(|| localized("s3.sync.remote_empty", crate::tr!("sync.remoteEmpty")))?;

    let manifest: SyncManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;

    validate_manifest_compat(&manifest, RemoteLayout::Current)?;

    // Download and verify artifacts
    let db_sql = download_and_verify(settings, &creds, REMOTE_DB_SQL, &manifest.artifacts).await?;
    let skills_zip =
        download_and_verify(settings, &creds, REMOTE_SKILLS_ZIP, &manifest.artifacts).await?;

    // Apply snapshot
    let outcome = apply_snapshot(db, &db_sql, &skills_zip, confirmed_fingerprint)?;
    if let SnapshotOutcome::NeedsConfirmation { .. } = outcome {
        return Ok(outcome.to_json(serde_json::json!({})));
    }

    let manifest_hash = sha256_hex(&manifest_bytes);
    let _persisted =
        persist_sync_success_best_effort(settings, manifest_hash, etag, persist_sync_success);
    Ok(outcome.to_json(serde_json::json!({})))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &S3SyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    let manifest_key = s3_key(settings, REMOTE_MANIFEST);

    let Some((bytes, _)) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES).await? else {
        return Ok(None);
    };

    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })?;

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

/// FIX-24: best-effort removal of content-addressed objects.
async fn delete_objects(settings: &S3SyncSettings, creds: &S3Credentials, objects: Vec<String>) {
    for object in objects {
        if let Err(e) = s3::delete_object(creds, &s3_key(settings, &object)).await {
            log::warn!("[S3] failed to delete unused sync object {object}: {e}");
        }
    }
}

// ─── Sync status persistence ─────────────────────────────────

type RemoteManifest = (Vec<u8>, SyncManifest, Option<String>);

/// The remote manifest (raw bytes, parsed, ETag), or `None` when empty.
async fn fetch_remote_manifest(
    creds: &S3Credentials,
    manifest_key: &str,
) -> Result<Option<RemoteManifest>, AppError> {
    let Some((bytes, etag)) = s3::get_object(creds, manifest_key, MAX_MANIFEST_BYTES).await? else {
        return Ok(None);
    };
    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })?;
    Ok(Some((bytes, manifest, etag)))
}

/// FIX-24: persist the conflict state and build the `conflict` result.
fn record_conflict(settings: &mut S3SyncSettings, remote: Option<&SyncManifest>) -> Value {
    log::warn!("[S3] upload refused: the remote snapshot changed since the last sync");
    match remote {
        Some(manifest) => {
            mark_conflict(&mut settings.status, manifest);
            if let Err(e) = update_s3_sync_status(settings.status.clone()) {
                log::warn!("[S3] failed to persist the conflict state: {e}");
            }
            conflict_json(manifest)
        }
        None => serde_json::json!({ "status": "conflict" }),
    }
}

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

// ─── Download & verify ───────────────────────────────────────

async fn download_and_verify(
    settings: &S3SyncSettings,
    creds: &S3Credentials,
    artifact_name: &str,
    artifacts: &BTreeMap<String, ArtifactMeta>,
) -> Result<Vec<u8>, AppError> {
    let meta = artifacts.get(artifact_name).ok_or_else(|| {
        localized(
            "s3.sync.manifest_missing_artifact",
            crate::tr!("sync.manifestMissingArtifact", artifact_name),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;

    let key = s3_key(settings, &artifact_location(artifact_name, meta)?);
    let (bytes, _) = s3::get_object(creds, &key, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "s3.sync.remote_missing_artifact",
                crate::tr!("sync.remoteMissingArtifact", artifact_name),
            )
        })?;

    verify_artifact(&bytes, artifact_name, meta)?;
    Ok(bytes)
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

    // ─── Against an in-process S3 mock (FIX-24) ──────────────────

    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    type Store = Arc<Mutex<HashMap<String, Vec<u8>>>>;

    fn mock_etag(bytes: &[u8]) -> String {
        format!("\"{}\"", &sha256_hex(bytes)[..16])
    }

    /// Runs once, on the store, at the first PUT of a non-manifest object: a
    /// concurrent writer landing between the check and the manifest PUT.
    type Hook = Box<dyn FnOnce(&mut HashMap<String, Vec<u8>>) + Send>;
    type HookSlot = Arc<Mutex<Option<Hook>>>;

    async fn mock_s3() -> (String, Store) {
        let (endpoint, store, _) = mock_s3_hooked().await;
        (endpoint, store)
    }

    /// Path-style S3: HEAD bucket succeeds; PUT stores (412 when an
    /// `If-Match` / `If-None-Match: *` precondition fails); GET/HEAD object
    /// serve what was stored; DELETE removes. Signatures are not checked.
    async fn mock_s3_hooked() -> (String, Store, HookSlot) {
        use axum::body::Bytes;
        use axum::http::{HeaderMap, Method, StatusCode, Uri};
        use axum::response::IntoResponse;

        let store: Store = Arc::new(Mutex::new(HashMap::new()));
        let hook: HookSlot = Arc::new(Mutex::new(None));
        let handler_store = store.clone();
        let handler_hook = hook.clone();
        let app = axum::Router::new().fallback(
            move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
                let store = handler_store.clone();
                let hook = handler_hook.clone();
                async move {
                    let path = uri.path().to_string();
                    let header = |name: &str| {
                        headers
                            .get(name)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string)
                    };
                    match method.as_str() {
                        "PUT" => {
                            let mut store = store.lock().unwrap();
                            if !path.ends_with(REMOTE_MANIFEST) {
                                if let Some(hook) = hook.lock().unwrap().take() {
                                    hook(&mut store);
                                }
                            }
                            let current = store.get(&path).map(|b| mock_etag(b));
                            if let Some(expected) = header("if-match") {
                                if current.as_deref() != Some(expected.as_str()) {
                                    return StatusCode::PRECONDITION_FAILED.into_response();
                                }
                            }
                            if header("if-none-match").as_deref() == Some("*") && current.is_some()
                            {
                                return StatusCode::PRECONDITION_FAILED.into_response();
                            }
                            let etag = mock_etag(&body);
                            store.insert(path, body.to_vec());
                            ([("etag", etag)], StatusCode::OK).into_response()
                        }
                        "GET" | "HEAD" => match store.lock().unwrap().get(&path) {
                            Some(bytes) => (
                                [("etag", mock_etag(bytes))],
                                if method == Method::HEAD {
                                    Vec::new()
                                } else {
                                    bytes.clone()
                                },
                            )
                                .into_response(),
                            None if path.trim_end_matches('/').matches('/').count() <= 1 => {
                                StatusCode::OK.into_response()
                            }
                            None => StatusCode::NOT_FOUND.into_response(),
                        },
                        "DELETE" => {
                            store.lock().unwrap().remove(&path);
                            StatusCode::NO_CONTENT.into_response()
                        }
                        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
                    }
                }
            },
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), store, hook)
    }

    struct TestHome {
        _dir: tempfile::TempDir,
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut saved = Vec::new();
            for key in ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"] {
                saved.push((key, std::env::var_os(key)));
                std::env::set_var(key, dir.path());
            }
            Self { _dir: dir, saved }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            for (key, value) in self.saved.drain(..) {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    fn mock_settings(endpoint: &str) -> S3SyncSettings {
        S3SyncSettings {
            enabled: true,
            access_key_id: "AKID".into(),
            secret_access_key: "SECRET".into(),
            region: "us-east-1".into(),
            bucket: "bucket".into(),
            endpoint: endpoint.into(),
            remote_root: "cc-switch-sync".into(),
            profile: "default".into(),
            ..S3SyncSettings::default()
        }
    }

    fn db_with_provider(id: &str) -> crate::database::Database {
        let db = crate::database::Database::memory().unwrap();
        let provider = crate::provider::Provider::with_id(
            id.to_string(),
            id.to_uppercase(),
            serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://api.example.com"}}),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db
    }

    fn remote_manifest(store: &Store) -> SyncManifest {
        let store = store.lock().unwrap();
        let key = store
            .keys()
            .find(|k| k.ends_with(REMOTE_MANIFEST))
            .cloned()
            .unwrap();
        serde_json::from_slice(&store[&key]).unwrap()
    }

    /// FIX-24 AC (S3): a stale device's upload is refused and reported, and
    /// the remote keeps the other device's snapshot; "keep local" overwrites.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn stale_device_upload_is_refused_and_reported() {
        let _home = TestHome::new();
        let (endpoint, store) = mock_s3().await;
        let mut device_a = mock_settings(&endpoint);
        let mut device_b = mock_settings(&endpoint);
        let db_a = db_with_provider("p1");
        let db_b = db_with_provider("p1");

        let first = upload(&db_a, &mut device_a, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert_eq!(first["status"], "uploaded");

        let pulled = download(&db_b, &mut device_b, None).await.unwrap();
        assert_eq!(pulled["status"], "downloaded", "{pulled}");
        db_b.set_setting("rectifier_config", "{}").unwrap();
        let b_upload = upload(&db_b, &mut device_b, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert_eq!(b_upload["status"], "uploaded");
        let b_snapshot = remote_manifest(&store).snapshot_id;

        let result = upload(&db_a, &mut device_a, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert_eq!(result["status"], "conflict", "{result}");
        assert_eq!(result["remote"]["snapshotId"], b_snapshot.as_str());
        assert_eq!(remote_manifest(&store).snapshot_id, b_snapshot);
        assert_eq!(
            device_a.status.last_error_source.as_deref(),
            Some("conflict")
        );

        let forced = upload(&db_a, &mut device_a, &UploadGuard::Force)
            .await
            .unwrap();
        assert_eq!(forced["status"], "uploaded");
        assert_ne!(remote_manifest(&store).snapshot_id, b_snapshot);
    }

    fn stored(store: &Store, name: &str) -> Option<Vec<u8>> {
        let store = store.lock().unwrap();
        store
            .iter()
            .find(|(k, _)| k.ends_with(&format!("/default/{name}")))
            .map(|(_, v)| v.clone())
    }

    fn file_names(store: &Store, prefix: &str) -> Vec<String> {
        let mut names: Vec<String> = store
            .lock()
            .unwrap()
            .keys()
            .filter_map(|k| k.rsplit('/').next())
            .filter(|f| f.starts_with(prefix))
            .map(str::to_string)
            .collect();
        names.sort();
        names
    }

    /// FIX-24 (S3): content-addressed objects referenced by the manifest,
    /// legacy keys dual-written for older clients, old objects collected,
    /// and a manifest from an older client (no `object`) still downloads.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn upload_writes_content_addressed_objects_and_collects_old_ones() {
        let _home = TestHome::new();
        let (endpoint, store) = mock_s3().await;
        let mut settings = mock_settings(&endpoint);
        let db = db_with_provider("p1");

        upload(&db, &mut settings, &UploadGuard::LastSynced)
            .await
            .unwrap();
        let first = remote_manifest(&store);
        for (name, meta) in &first.artifacts {
            let object = meta.object.clone().expect("object name");
            verify_artifact(&stored(&store, &object).expect("object"), name, meta).unwrap();
            verify_artifact(&stored(&store, name).expect("legacy"), name, meta).unwrap();
        }

        db.set_setting("rectifier_config", "{}").unwrap();
        upload(&db, &mut settings, &UploadGuard::LastSynced)
            .await
            .unwrap();
        let second = remote_manifest(&store);
        let new_db = second.artifacts[REMOTE_DB_SQL].object.clone().unwrap();
        assert_ne!(
            first.artifacts[REMOTE_DB_SQL].object.as_ref(),
            Some(&new_db)
        );
        assert_eq!(
            file_names(&store, "db-"),
            vec![new_db],
            "old object not collected"
        );
        assert_eq!(file_names(&store, "skills-").len(), 1);

        // Older-client manifest: no `object`, artifacts under the fixed keys.
        {
            let mut store = store.lock().unwrap();
            let key = store
                .keys()
                .find(|k| k.ends_with(REMOTE_MANIFEST))
                .cloned()
                .unwrap();
            let mut manifest: serde_json::Value = serde_json::from_slice(&store[&key]).unwrap();
            for meta in manifest["artifacts"].as_object_mut().unwrap().values_mut() {
                meta.as_object_mut().unwrap().remove("object");
            }
            store.insert(key, serde_json::to_vec(&manifest).unwrap());
            store.retain(|k, _| {
                let file = k.rsplit('/').next().unwrap_or_default();
                !(file.starts_with("db-") || file.starts_with("skills-"))
            });
        }
        let target = db_with_provider("p1");
        let pulled = download(&target, &mut mock_settings(&endpoint), None)
            .await
            .unwrap();
        assert_eq!(pulled["status"], "downloaded", "{pulled}");
    }

    /// FIX-24 (S3): a writer caught only at the manifest PUT keeps its
    /// artifacts; the refused upload's own object is removed again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn writer_caught_at_manifest_put_keeps_its_artifacts() {
        let _home = TestHome::new();
        let (endpoint, store, hook) = mock_s3_hooked().await;
        let mut device_a = mock_settings(&endpoint);
        let db_a = db_with_provider("p1");
        upload(&db_a, &mut device_a, &UploadGuard::LastSynced)
            .await
            .unwrap();
        let s0 = remote_manifest(&store);

        let b_db = b"-- device B database".to_vec();
        let b_skills = b"device B skills".to_vec();
        let mut b_artifacts = BTreeMap::new();
        for (name, bytes) in [(REMOTE_DB_SQL, &b_db), (REMOTE_SKILLS_ZIP, &b_skills)] {
            b_artifacts.insert(
                name.to_string(),
                ArtifactMeta {
                    sha256: sha256_hex(bytes),
                    size: bytes.len() as u64,
                    object: None,
                },
            );
        }
        let b_manifest = SyncManifest {
            snapshot_id: super::super::sync_protocol::compute_snapshot_id(&b_artifacts),
            artifacts: b_artifacts,
            device_name: "device-b".into(),
            ..s0.clone()
        };
        let b_manifest_bytes = serde_json::to_vec(&b_manifest).unwrap();
        let (b_db2, b_skills2, b_bytes2) =
            (b_db.clone(), b_skills.clone(), b_manifest_bytes.clone());
        *hook.lock().unwrap() = Some(Box::new(move |store| {
            let dir = store
                .keys()
                .find(|k| k.ends_with(REMOTE_MANIFEST))
                .map(|k| k.trim_end_matches(REMOTE_MANIFEST).to_string())
                .unwrap();
            store.insert(format!("{dir}{REMOTE_DB_SQL}"), b_db2);
            store.insert(format!("{dir}{REMOTE_SKILLS_ZIP}"), b_skills2);
            store.insert(format!("{dir}{REMOTE_MANIFEST}"), b_bytes2);
        }));

        db_a.set_setting("rectifier_config", "{}").unwrap();
        let result = upload(&db_a, &mut device_a, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert!(
            hook.lock().unwrap().is_none(),
            "the concurrent write did not happen"
        );
        assert_eq!(result["status"], "conflict", "{result}");
        assert_eq!(stored(&store, REMOTE_MANIFEST).unwrap(), b_manifest_bytes);
        assert_eq!(stored(&store, REMOTE_DB_SQL).unwrap(), b_db);
        assert_eq!(stored(&store, REMOTE_SKILLS_ZIP).unwrap(), b_skills);
        assert_eq!(
            file_names(&store, "db-"),
            vec![s0.artifacts[REMOTE_DB_SQL].object.clone().unwrap()],
            "only S0's object is left: A's refused object was removed"
        );
    }

    /// FIX-24 (S3): the manifest PUT carries the ETag precondition, so a
    /// write that lands between the check and the PUT is detected.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn conditional_put_detects_a_concurrent_writer() {
        use crate::services::webdav::{PutOutcome, PutPrecondition};
        let (endpoint, _store) = mock_s3().await;
        let creds = creds_for(&mock_settings(&endpoint));
        let put = |pre: PutPrecondition, body: &'static [u8]| {
            let creds = creds.clone();
            async move {
                s3::put_object_if(
                    &creds,
                    "k/manifest.json",
                    body.to_vec(),
                    "application/json",
                    &pre,
                )
                .await
            }
        };
        assert_eq!(
            put(PutPrecondition::IfNoneMatchAny, b"a").await.unwrap(),
            PutOutcome::Written
        );
        assert_eq!(
            put(PutPrecondition::IfNoneMatchAny, b"b").await.unwrap(),
            PutOutcome::PreconditionFailed
        );
        assert_eq!(
            put(PutPrecondition::None, b"c").await.unwrap(),
            PutOutcome::Written
        );
        assert_eq!(
            put(PutPrecondition::IfMatch(mock_etag(b"a")), b"d")
                .await
                .unwrap(),
            PutOutcome::PreconditionFailed
        );
    }
}
