//! WebDAV v2 sync protocol layer with DB compatibility subdirectories.
//!
//! Implements manifest-based synchronization on top of the HTTP transport
//! primitives in [`super::webdav`]. Artifact set: `db.sql` + `skills.zip`.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::OnceLock;

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::webdav::{
    auth_from_credentials, build_remote_url, delete_resource, ensure_remote_directories, get_bytes,
    head_etag, path_segments, put_bytes, put_bytes_if, test_connection, PutOutcome,
    PutPrecondition, WebDavAuth,
};
use crate::settings::{update_webdav_sync_status, WebDavSyncSettings, WebDavSyncStatus};

use super::sync_protocol::{
    apply_snapshot, artifact_content_type, artifact_location, build_local_snapshot, conflict_json,
    effective_db_compat_version, is_upload_conflict, localized, mark_conflict, objects_to_upload,
    persist_sync_success_best_effort, sha256_hex, snapshot_manifest, stale_objects,
    unreferenced_objects, validate_artifact_size_limit, validate_manifest_compat, verify_artifact,
    ArtifactMeta, RemoteLayout, SnapshotOutcome, SyncManifest, UploadGuard, DB_COMPAT_VERSION,
    MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES, PROTOCOL_VERSION, REMOTE_DB_SQL, REMOTE_MANIFEST,
    REMOTE_SKILLS_ZIP,
};

pub(crate) mod archive;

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
///
/// FIX-24: refused (status `conflict`, nothing written) when the remote holds
/// a snapshot `guard` does not allow overwriting — typically one another
/// device uploaded since this one last synced. The manifest is written with
/// `If-Match` / `If-None-Match`, so a snapshot that lands between the check
/// and the write is caught too; artifacts go to content-addressed names
/// first, so such a refused upload has replaced nothing the remote uses (see
/// "Content-addressed artifacts" in `sync_protocol`).
pub async fn upload(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
    guard: &UploadGuard,
) -> Result<Value, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let dir_segs = remote_dir_segments(settings, RemoteLayout::Current);
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;

    let remote = fetch_remote_snapshot(settings, &auth, RemoteLayout::Current).await?;
    if is_upload_conflict(
        guard,
        remote
            .as_ref()
            .map(|r| (r.manifest_bytes.as_slice(), &r.manifest)),
        settings.status.last_remote_manifest_hash.as_deref(),
    ) {
        return Ok(record_conflict(
            settings,
            remote.as_ref().map(|r| &r.manifest),
        ));
    }
    let precondition = match (guard, &remote) {
        (UploadGuard::Force, _) => PutPrecondition::None,
        (_, None) => PutPrecondition::IfNoneMatchAny,
        (_, Some(r)) => r
            .manifest_etag
            .clone()
            .map(PutPrecondition::IfMatch)
            .unwrap_or(PutPrecondition::None),
    };

    let snapshot = build_local_snapshot(db)?;
    let new_manifest = snapshot_manifest(&snapshot)?;
    let replaced = remote.as_ref().map(|r| &r.manifest);

    // FIX-24 (1): artifacts under content-addressed names. They replace
    // nothing a manifest points at, so a refused upload leaves the remote
    // snapshot (and a concurrent writer's) intact.
    let remote_unchanged = matches!(precondition, PutPrecondition::IfMatch(_));
    let mut written = Vec::new();
    for (_, object, bytes) in objects_to_upload(&snapshot, replaced, remote_unchanged) {
        let url = remote_file_url(settings, RemoteLayout::Current, &object)?;
        put_bytes(&url, &auth, bytes.to_vec(), artifact_content_type(&object)).await?;
        written.push(object);
    }

    // (2) The manifest, conditionally.
    let manifest_url = remote_file_url(settings, RemoteLayout::Current, REMOTE_MANIFEST)?;
    let outcome = put_bytes_if(
        &manifest_url,
        &auth,
        snapshot.manifest_bytes.clone(),
        "application/json",
        &precondition,
    )
    .await?;
    if outcome == PutOutcome::PreconditionFailed {
        let latest = fetch_remote_snapshot(settings, &auth, RemoteLayout::Current)
            .await
            .ok()
            .flatten();
        if let Some(latest) = &latest {
            delete_objects(
                settings,
                &auth,
                unreferenced_objects(&written, &latest.manifest),
            )
            .await;
        }
        return Ok(record_conflict(
            settings,
            latest.as_ref().map(|r| &r.manifest),
        ));
    }

    // (3) Legacy names for older clients (dual-write, after the manifest).
    for (name, bytes) in [
        (REMOTE_DB_SQL, &snapshot.db_sql),
        (REMOTE_SKILLS_ZIP, &snapshot.skills_zip),
    ] {
        let url = remote_file_url(settings, RemoteLayout::Current, name)?;
        if let Err(e) = put_bytes(&url, &auth, bytes.clone(), artifact_content_type(name)).await {
            log::warn!("[WebDAV] legacy copy {name} for older clients failed: {e}");
        }
    }

    // (4) Collect the objects only the replaced manifest used.
    if let Some(old) = replaced {
        delete_objects(settings, &auth, stale_objects(old, &new_manifest)).await;
    }

    // Fetch etag (best-effort, don't fail the upload)
    let etag = match head_etag(&manifest_url, &auth).await {
        Ok(e) => e,
        Err(e) => {
            log::debug!("[WebDAV] Failed to fetch ETag after upload: {e}");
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
    settings: &mut WebDavSyncSettings,
    confirmed_fingerprint: Option<&str>,
) -> Result<Value, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let snapshot = find_remote_snapshot(settings, &auth)
        .await?
        .ok_or_else(|| localized("webdav.sync.remote_empty", crate::tr!("sync.remoteEmpty")))?;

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

    // Apply snapshot
    let outcome = apply_snapshot(db, &db_sql, &skills_zip, confirmed_fingerprint)?;
    let location = serde_json::json!({
        "sourceLayout": snapshot.layout.as_str(),
        "sourcePath": remote_dir_display(settings, snapshot.layout),
    });
    if let SnapshotOutcome::NeedsConfirmation { .. } = outcome {
        return Ok(outcome.to_json(location));
    }

    let manifest_hash = sha256_hex(&snapshot.manifest_bytes);
    let _persisted = persist_sync_success_best_effort(
        settings,
        manifest_hash,
        snapshot.manifest_etag,
        persist_sync_success,
    );
    Ok(outcome.to_json(location))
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

/// FIX-24: best-effort removal of content-addressed objects.
async fn delete_objects(settings: &WebDavSyncSettings, auth: &WebDavAuth, objects: Vec<String>) {
    for object in objects {
        let result = match remote_file_url(settings, RemoteLayout::Current, &object) {
            Ok(url) => delete_resource(&url, auth).await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            log::warn!("[WebDAV] failed to delete unused sync object {object}: {e}");
        }
    }
}

// ─── Sync status persistence ─────────────────────────────────

/// FIX-24: persist the conflict state and build the `conflict` result.
fn record_conflict(settings: &mut WebDavSyncSettings, remote: Option<&SyncManifest>) -> Value {
    log::warn!("[WebDAV] upload refused: the remote snapshot changed since the last sync");
    match remote {
        Some(manifest) => {
            mark_conflict(&mut settings.status, manifest);
            if let Err(e) = update_webdav_sync_status(settings.status.clone()) {
                log::warn!("[WebDAV] failed to persist the conflict state: {e}");
            }
            conflict_json(manifest)
        }
        None => serde_json::json!({ "status": "conflict" }),
    }
}

fn persist_sync_success(
    settings: &mut WebDavSyncSettings,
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
            crate::tr!("sync.manifestMissingArtifact", artifact_name),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;

    let url = remote_file_url(settings, layout, &artifact_location(artifact_name, meta)?)?;
    let (bytes, _) = get_bytes(&url, auth, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "webdav.sync.remote_missing_artifact",
                crate::tr!("sync.remoteMissingArtifact", artifact_name),
            )
        })?;

    verify_artifact(&bytes, artifact_name, meta)?;
    Ok(bytes)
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

    // ─── Against an in-process WebDAV mock (QA-06) ───────────────

    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    type Store = Arc<Mutex<HashMap<String, Vec<u8>>>>;

    /// ETag the mocks serve: a hash of the content.
    pub(crate) fn mock_etag(bytes: &[u8]) -> String {
        format!("\"{}\"", &sha256_hex(bytes)[..16])
    }

    /// Runs once, on the store, at the first PUT of a non-manifest file: a
    /// concurrent writer that lands between the conflict check and the
    /// manifest PUT (FIX-24).
    pub(crate) type Hook = Box<dyn FnOnce(&mut HashMap<String, Vec<u8>>) + Send>;
    type HookSlot = Arc<Mutex<Option<Hook>>>;

    async fn mock_webdav() -> (String, Store) {
        let (base, store, _) = mock_webdav_hooked().await;
        (base, store)
    }

    /// Minimal WebDAV server: PROPFIND/MKCOL succeed, PUT stores (honouring
    /// `If-Match` / `If-None-Match: *` with 412), GET/HEAD serve what was
    /// stored (404 otherwise), DELETE removes. Listens on an ephemeral port.
    async fn mock_webdav_hooked() -> (String, Store, HookSlot) {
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
                    match method.as_str() {
                        "PROPFIND" => StatusCode::MULTI_STATUS.into_response(),
                        "MKCOL" => StatusCode::CREATED.into_response(),
                        "PUT" => {
                            let mut store = store.lock().unwrap();
                            if !path.ends_with(REMOTE_MANIFEST) {
                                if let Some(hook) = hook.lock().unwrap().take() {
                                    hook(&mut store);
                                }
                            }
                            let current = store.get(&path).map(|b| mock_etag(b));
                            let header = |name: &str| {
                                headers
                                    .get(name)
                                    .and_then(|v| v.to_str().ok())
                                    .map(str::to_string)
                            };
                            if let Some(expected) = header("if-match") {
                                if current.as_deref() != Some(expected.as_str()) {
                                    return StatusCode::PRECONDITION_FAILED.into_response();
                                }
                            }
                            if header("if-none-match").as_deref() == Some("*") && current.is_some()
                            {
                                return StatusCode::PRECONDITION_FAILED.into_response();
                            }
                            store.insert(path, body.to_vec());
                            StatusCode::CREATED.into_response()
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
                            None => StatusCode::NOT_FOUND.into_response(),
                        },
                        "DELETE" => match store.lock().unwrap().remove(&path) {
                            Some(_) => StatusCode::NO_CONTENT.into_response(),
                            None => StatusCode::NOT_FOUND.into_response(),
                        },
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
        (format!("http://{addr}/dav"), store, hook)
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

    fn settings_for(base_url: &str) -> WebDavSyncSettings {
        WebDavSyncSettings {
            enabled: true,
            base_url: base_url.to_string(),
            username: "user".to_string(),
            password: "pass".to_string(),
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        }
    }

    fn db_with_provider(base_url: &str) -> crate::database::Database {
        let db = crate::database::Database::memory().unwrap();
        let provider = crate::provider::Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            serde_json::json!({"env": {"ANTHROPIC_BASE_URL": base_url}}),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db
    }

    #[tokio::test]
    async fn invalid_settings_fail_before_any_request() {
        let mut settings = WebDavSyncSettings::default();
        let db = crate::database::Database::memory().unwrap();
        assert!(upload(&db, &mut settings, &UploadGuard::LastSynced)
            .await
            .is_err());
        assert!(download(&db, &mut settings, None).await.is_err());
        assert!(fetch_remote_info(&settings).await.is_err());
        settings.base_url = "https://dav.example.com".to_string();
        let err = check_connection(&settings).await.unwrap_err();
        assert!(err.to_string().contains("username") || err.to_string().contains("用户名"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn remote_info_is_none_on_an_empty_server() {
        let (base, _store) = mock_webdav().await;
        let settings = settings_for(&base);
        check_connection(&settings).await.expect("connect");
        assert!(fetch_remote_info(&settings).await.unwrap().is_none());
        let db = crate::database::Database::memory().unwrap();
        let mut settings = settings;
        let err = download(&db, &mut settings, None).await.unwrap_err();
        assert!(err.to_string().contains("No downloadable") || err.to_string().contains("没有"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn upload_then_download_round_trips_providers() {
        let _home = TestHome::new();
        let (base, store) = mock_webdav().await;
        let mut settings = settings_for(&base);

        let source = db_with_provider("https://api.example.com");
        upload(&source, &mut settings, &UploadGuard::LastSynced)
            .await
            .expect("upload");
        let keys: Vec<String> = store.lock().unwrap().keys().cloned().collect();
        for name in [REMOTE_DB_SQL, REMOTE_SKILLS_ZIP, REMOTE_MANIFEST] {
            assert!(
                keys.iter()
                    .any(|k| k.ends_with(&format!("/db-v{DB_COMPAT_VERSION}/default/{name}"))),
                "{name} not uploaded: {keys:?}"
            );
        }

        let info = fetch_remote_info(&settings).await.unwrap().expect("info");
        assert_eq!(info["compatible"], true);
        assert_eq!(info["layout"], "current");

        // Same base URLs on both sides: applied without confirmation.
        let target = db_with_provider("https://api.example.com");
        let result = download(&target, &mut settings, None)
            .await
            .expect("download");
        assert_eq!(result["status"], "downloaded", "{result}");
        assert!(target.get_provider_by_id("p1", "claude").unwrap().is_some());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn tampered_artifact_is_rejected() {
        let _home = TestHome::new();
        let (base, store) = mock_webdav().await;
        let mut settings = settings_for(&base);
        let source = db_with_provider("https://api.example.com");
        upload(&source, &mut settings, &UploadGuard::LastSynced)
            .await
            .expect("upload");

        {
            // The content-addressed object and the legacy copy alike.
            let mut store = store.lock().unwrap();
            for (key, bytes) in store.iter_mut() {
                if key.ends_with(".sql") {
                    bytes.extend_from_slice(b"\n-- tampered\n");
                }
            }
        }
        let target = db_with_provider("https://api.example.com");
        let err = download(&target, &mut settings, None).await.unwrap_err();
        let msg = err.to_string().to_lowercase();
        assert!(
            msg.contains("hash")
                || msg.contains("size")
                || msg.contains("校验")
                || msg.contains("大小"),
            "{err}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn manifest_without_artifact_is_rejected() {
        let _home = TestHome::new();
        let (base, store) = mock_webdav().await;
        let mut settings = settings_for(&base);
        let source = db_with_provider("https://api.example.com");
        upload(&source, &mut settings, &UploadGuard::LastSynced)
            .await
            .expect("upload");

        {
            let mut store = store.lock().unwrap();
            let key = store
                .keys()
                .find(|k| k.ends_with(REMOTE_MANIFEST))
                .cloned()
                .unwrap();
            let mut manifest: serde_json::Value = serde_json::from_slice(&store[&key]).unwrap();
            manifest["artifacts"]
                .as_object_mut()
                .unwrap()
                .remove(REMOTE_SKILLS_ZIP);
            store.insert(key, serde_json::to_vec(&manifest).unwrap());
        }
        let target = db_with_provider("https://api.example.com");
        let err = download(&target, &mut settings, None).await.unwrap_err();
        assert!(err.to_string().contains(REMOTE_SKILLS_ZIP), "{err}");
    }

    fn manifest_in(store: &Store) -> SyncManifest {
        let store = store.lock().unwrap();
        let key = store
            .keys()
            .find(|k| k.ends_with(REMOTE_MANIFEST))
            .cloned()
            .unwrap();
        serde_json::from_slice(&store[&key]).unwrap()
    }

    /// FIX-24 AC (WebDAV): a stale device's upload is refused and reported.
    /// A and B share a remote; B syncs and uploads after A did, so A's next
    /// upload would discard B's changes. It is refused with `conflict`, the
    /// remote keeps B's snapshot, the conflict is recorded in A's status, and
    /// "keep local" (Force) then overwrites on purpose.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn stale_device_upload_is_refused_and_reported() {
        let _home = TestHome::new();
        let (base, store) = mock_webdav().await;
        let mut device_a = settings_for(&base);
        let mut device_b = settings_for(&base);
        let db_a = db_with_provider("https://api.example.com");
        let db_b = db_with_provider("https://api.example.com");

        let first = upload(&db_a, &mut device_a, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert_eq!(first["status"], "uploaded");

        // B has never synced: uploading over A's snapshot is a conflict too.
        let refused = upload(&db_b, &mut device_b, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert_eq!(refused["status"], "conflict");

        // B takes the remote, edits, uploads.
        let pulled = download(&db_b, &mut device_b, None).await.unwrap();
        assert_eq!(pulled["status"], "downloaded", "{pulled}");
        db_b.save_provider(
            "claude",
            &crate::provider::Provider::with_id(
                "p2".into(),
                "P2".into(),
                serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://api.example.com"}}),
                None,
            ),
        )
        .unwrap();
        let b_upload = upload(&db_b, &mut device_b, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert_eq!(b_upload["status"], "uploaded");
        let b_snapshot = manifest_in(&store).snapshot_id;

        // A is stale now.
        let result = upload(&db_a, &mut device_a, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert_eq!(result["status"], "conflict", "{result}");
        assert_eq!(result["remote"]["snapshotId"], b_snapshot.as_str());
        assert_eq!(
            manifest_in(&store).snapshot_id,
            b_snapshot,
            "remote was overwritten"
        );
        assert_eq!(
            device_a.status.last_error_source.as_deref(),
            Some("conflict")
        );
        assert!(device_a.status.last_error.is_some());

        // A manual upload confirmed against an older snapshot is refused too…
        let old = UploadGuard::ExpectSnapshot("not-the-current-one".into());
        assert_eq!(
            upload(&db_a, &mut device_a, &old).await.unwrap()["status"],
            "conflict"
        );
        // …and allowed against the snapshot the user was shown.
        let shown = UploadGuard::ExpectSnapshot(b_snapshot.clone());
        assert_eq!(
            upload(&db_a, &mut device_a, &shown).await.unwrap()["status"],
            "uploaded"
        );
        assert_ne!(manifest_in(&store).snapshot_id, b_snapshot);
        assert_eq!(
            device_a.status.last_error_source, None,
            "success clears the conflict"
        );

        // B is the stale one now; "keep local" overwrites deliberately.
        assert_eq!(
            upload(&db_b, &mut device_b, &UploadGuard::LastSynced)
                .await
                .unwrap()["status"],
            "conflict"
        );
        assert_eq!(
            upload(&db_b, &mut device_b, &UploadGuard::Force)
                .await
                .unwrap()["status"],
            "uploaded"
        );
    }

    fn stored(store: &Store, name: &str) -> Option<Vec<u8>> {
        let store = store.lock().unwrap();
        store
            .iter()
            .find(|(k, _)| k.ends_with(&format!("/default/{name}")))
            .map(|(_, v)| v.clone())
    }

    /// FIX-24: artifacts go to content-addressed names the manifest points
    /// at, the legacy names are dual-written for older clients (and verify
    /// against the manifest the way an older client checks them), and the
    /// objects only the replaced manifest used are deleted.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn upload_writes_content_addressed_objects_and_collects_old_ones() {
        let _home = TestHome::new();
        let (base, store) = mock_webdav().await;
        let mut settings = settings_for(&base);
        let db = db_with_provider("https://api.example.com");

        upload(&db, &mut settings, &UploadGuard::LastSynced)
            .await
            .unwrap();
        let first = manifest_in(&store);
        for (name, meta) in &first.artifacts {
            let object = meta.object.clone().expect("object name in manifest");
            assert_eq!(
                object,
                super::super::sync_protocol::object_name(name, &meta.sha256)
            );
            let bytes = stored(&store, &object).expect("object uploaded");
            verify_artifact(&bytes, name, meta).unwrap();
            // An older client reads the fixed name and checks the same hash.
            let legacy = stored(&store, name).expect("legacy copy");
            verify_artifact(&legacy, name, meta).unwrap();
        }

        db.save_provider(
            "claude",
            &crate::provider::Provider::with_id(
                "p2".into(),
                "P2".into(),
                serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://api.example.com"}}),
                None,
            ),
        )
        .unwrap();
        upload(&db, &mut settings, &UploadGuard::LastSynced)
            .await
            .unwrap();
        let second = manifest_in(&store);
        let old_db = first.artifacts[REMOTE_DB_SQL].object.clone().unwrap();
        let new_db = second.artifacts[REMOTE_DB_SQL].object.clone().unwrap();
        assert_ne!(old_db, new_db);
        assert!(
            stored(&store, &old_db).is_none(),
            "old object not collected"
        );
        assert!(stored(&store, &new_db).is_some());
        // Unchanged skills keep their object (same content, same name).
        assert_eq!(
            first.artifacts[REMOTE_SKILLS_ZIP].object,
            second.artifacts[REMOTE_SKILLS_ZIP].object
        );
        assert!(stored(
            &store,
            second.artifacts[REMOTE_SKILLS_ZIP].object.as_ref().unwrap()
        )
        .is_some());
        verify_artifact(
            &stored(&store, REMOTE_DB_SQL).unwrap(),
            REMOTE_DB_SQL,
            &second.artifacts[REMOTE_DB_SQL],
        )
        .unwrap();

        // A manifest written by an older client (no `object`) is read from the
        // legacy names.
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
        let target = db_with_provider("https://api.example.com");
        let pulled = download(&target, &mut settings_for(&base), Some("x"))
            .await
            .unwrap();
        assert!(
            pulled["status"] == "downloaded" || pulled["status"] == "confirmation_required",
            "{pulled}"
        );
    }

    /// FIX-24: a concurrent writer that is caught only at the manifest PUT has
    /// not had its artifacts replaced: the refused upload wrote only new,
    /// content-addressed objects (and removes them again).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn writer_caught_at_manifest_put_keeps_its_artifacts() {
        let _home = TestHome::new();
        let (base, store, hook) = mock_webdav_hooked().await;
        let mut device_a = settings_for(&base);
        let db_a = db_with_provider("https://api.example.com");
        upload(&db_a, &mut device_a, &UploadGuard::LastSynced)
            .await
            .unwrap();
        let s0 = manifest_in(&store);

        // Device B (an older client, fixed names) uploads while A is uploading.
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

        db_a.save_provider(
            "claude",
            &crate::provider::Provider::with_id(
                "p3".into(),
                "P3".into(),
                serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://api.example.com"}}),
                None,
            ),
        )
        .unwrap();
        let result = upload(&db_a, &mut device_a, &UploadGuard::LastSynced)
            .await
            .unwrap();
        assert!(
            hook.lock().unwrap().is_none(),
            "the concurrent write did not happen"
        );
        assert_eq!(result["status"], "conflict", "{result}");
        assert_eq!(stored(&store, REMOTE_MANIFEST).unwrap(), b_manifest_bytes);
        assert_eq!(
            stored(&store, REMOTE_DB_SQL).unwrap(),
            b_db,
            "B's db.sql was replaced"
        );
        assert_eq!(stored(&store, REMOTE_SKILLS_ZIP).unwrap(), b_skills);
        // A's refused object is cleaned up; nothing else was deleted.
        let leftover: Vec<String> = store
            .lock()
            .unwrap()
            .keys()
            .filter(|k| k.rsplit('/').next().unwrap_or_default().starts_with("db-"))
            .cloned()
            .collect();
        assert_eq!(
            leftover,
            vec![format!(
                "/dav/cc-switch-sync/v2/db-v{DB_COMPAT_VERSION}/default/{}",
                s0.artifacts[REMOTE_DB_SQL].object.as_ref().unwrap()
            )]
        );
    }

    /// FIX-24: the manifest PUT is conditional, so a snapshot written between
    /// the check and the write is not overwritten either.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn conditional_put_detects_a_concurrent_writer() {
        let (base, _store) = mock_webdav().await;
        let auth = auth_from_credentials("user", "pass");
        let url = format!("{base}/x/manifest.json");
        let put = |pre: PutPrecondition, body: &'static [u8]| {
            let (url, auth) = (url.clone(), auth.clone());
            async move { put_bytes_if(&url, &auth, body.to_vec(), "application/json", &pre).await }
        };
        assert_eq!(
            put(PutPrecondition::IfNoneMatchAny, b"a").await.unwrap(),
            PutOutcome::Written
        );
        let etag_a = mock_etag(b"a");
        assert_eq!(
            put(PutPrecondition::IfNoneMatchAny, b"b").await.unwrap(),
            PutOutcome::PreconditionFailed
        );
        // Another device writes "c" after we read "a".
        assert_eq!(
            put(PutPrecondition::None, b"c").await.unwrap(),
            PutOutcome::Written
        );
        assert_eq!(
            put(PutPrecondition::IfMatch(etag_a), b"d").await.unwrap(),
            PutOutcome::PreconditionFailed
        );
        assert_eq!(
            put(PutPrecondition::IfMatch(mock_etag(b"c")), b"d")
                .await
                .unwrap(),
            PutOutcome::Written
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sync_lock_serialises_operations() {
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for i in 0..4 {
            let order = order.clone();
            handles.push(tokio::spawn(run_with_sync_lock(async move {
                order.lock().unwrap().push(format!("start{i}"));
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                order.lock().unwrap().push(format!("end{i}"));
                Ok::<_, AppError>(i)
            })));
        }
        for h in handles {
            h.await.unwrap().unwrap();
        }
        let order = order.lock().unwrap();
        for pair in order.chunks(2) {
            assert_eq!(
                pair[0].replace("start", ""),
                pair[1].replace("end", ""),
                "{order:?}"
            );
        }
    }

    #[test]
    fn remote_file_url_and_display() {
        let settings = settings_for("https://dav.example.com/remote.php/dav/");
        let url = remote_file_url(&settings, RemoteLayout::Current, REMOTE_MANIFEST).unwrap();
        assert!(url.starts_with("https://dav.example.com/remote.php/dav/cc-switch-sync/v2/"));
        assert!(url.ends_with(&format!("/default/{REMOTE_MANIFEST}")));
        assert_eq!(
            remote_dir_display(&settings, RemoteLayout::Legacy),
            "/cc-switch-sync/v2/default"
        );
    }
}
