//! WebDAV sync protocol layer (v3 manifests, v2 directory layout) with DB
//! compatibility subdirectories.
//!
//! Implements manifest-based synchronization on top of the HTTP transport
//! primitives in [`super::webdav`]. Artifact set: `db.sql` + `skills.zip`.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::remote_listing::{parse_http_date, percent_decode, DavMember};
use crate::services::webdav::{
    auth_from_credentials, build_remote_url, delete_resource, ensure_remote_directories, get_bytes,
    head_meta, list_collection, parse_base_url, path_segments, put_bytes, put_bytes_conditional,
    test_connection, WebDavAuth,
};
use crate::settings::{
    update_webdav_sync_status, SyncedLiveIds, WebDavSyncSettings, WebDavSyncStatus,
};

use super::sync_artifacts::{
    commit_snapshot, download_artifact, CommitOutcome, ListedObject, ObjectHead, SnapshotStore,
};
use super::sync_protocol::{
    apply_downloaded_snapshot, effective_db_compat_version, localized, pack_local_snapshot,
    persist_sync_success_best_effort, remote_snapshot_dir_segments, sha256_hex, synced_live_ids,
    upload_unless_remote_diverged, validate_manifest_compat, AppliedSnapshot, AutoUploadOutcome,
    ConditionalPut, GuardedUpload, PutPrecondition, RemoteLayout, RemoteManifest, SyncManifest,
    MAX_MANIFEST_BYTES, REMOTE_ARTIFACTS_DIR, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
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
pub async fn upload(
    db: &Arc<crate::database::Database>,
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    upload_snapshot(db, settings, None).await?;
    Ok(serde_json::json!({ "status": "uploaded" }))
}

/// Upload the local snapshot (content-addressed artifacts, manifest last as
/// the commit point; see [`super::sync_artifacts`]). With `guard` (auto
/// upload) every manifest write is conditional on the manifest that was read
/// and a 412 is reported as [`GuardedUpload::PreconditionFailed`]. Without
/// `guard` (manual upload) the remote manifest is overwritten unconditionally.
async fn upload_snapshot(
    db: &Arc<crate::database::Database>,
    settings: &mut WebDavSyncSettings,
    guard: Option<Option<RemoteManifest>>,
) -> Result<GuardedUpload, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let mut dir_segs = remote_dir_segments(settings, RemoteLayout::Current);
    dir_segs.push(REMOTE_ARTIFACTS_DIR.to_string());
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;

    let synced_ids = synced_live_ids(db);
    let snapshot = pack_local_snapshot(db).await?;
    let store = DavStore {
        settings,
        auth: &auth,
        layout: RemoteLayout::Current,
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

/// One WebDAV snapshot directory as a [`SnapshotStore`].
struct DavStore<'a> {
    settings: &'a WebDavSyncSettings,
    auth: &'a WebDavAuth,
    layout: RemoteLayout,
}

impl SnapshotStore for DavStore<'_> {
    async fn get(
        &self,
        name: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
        let url = remote_file_url(self.settings, self.layout, name)?;
        get_bytes(&url, self.auth, max_bytes).await
    }

    async fn head(&self, name: &str) -> Result<Option<ObjectHead>, AppError> {
        let url = remote_file_url(self.settings, self.layout, name)?;
        head_meta(&url, self.auth).await
    }

    async fn put(&self, name: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError> {
        let url = remote_file_url(self.settings, self.layout, name)?;
        put_bytes(&url, self.auth, bytes, content_type).await
    }

    async fn put_conditional(
        &self,
        name: &str,
        bytes: Vec<u8>,
        content_type: &str,
        precondition: Option<&PutPrecondition>,
    ) -> Result<ConditionalPut, AppError> {
        let url = remote_file_url(self.settings, self.layout, name)?;
        put_bytes_conditional(&url, self.auth, bytes, content_type, precondition).await
    }

    async fn delete(&self, name: &str) -> Result<(), AppError> {
        let url = remote_file_url(self.settings, self.layout, name)?;
        delete_resource(&url, self.auth).await
    }

    async fn list(&self, dir: &str) -> Result<Vec<ListedObject>, AppError> {
        let mut segs = remote_dir_segments(self.settings, self.layout);
        segs.extend(path_segments(dir).map(str::to_string));
        segs.push(String::new()); // collection URL with a trailing slash
        let url = build_remote_url(&self.settings.base_url, &segs)?;
        let members = list_collection(&url, self.auth).await?;
        Ok(files_in_collection(&parse_base_url(&url)?, dir, members))
    }
}

/// The files directly inside `collection` among its `PROPFIND` members, named
/// `{dir}/{file}`. Paths are compared decoded, since servers differ in which
/// characters they escape in `href`s.
fn files_in_collection(
    collection: &url::Url,
    dir: &str,
    members: Vec<DavMember>,
) -> Vec<ListedObject> {
    let parent = percent_decode(collection.path().trim_end_matches('/'));
    members
        .into_iter()
        .filter(|member| !member.is_collection)
        .filter_map(|member| {
            let path = percent_decode(collection.join(&member.href).ok()?.path());
            let (member_parent, file) = path.rsplit_once('/')?;
            (member_parent == parent && !file.is_empty()).then(|| ListedObject {
                name: format!("{dir}/{file}"),
                last_modified: member.last_modified.as_deref().and_then(parse_http_date),
            })
        })
        .collect()
}

/// Auto-sync upload: skip (and report a conflict) when the remote manifest is not
/// the one this device last uploaded or downloaded, or when it changes while
/// uploading (conditional PUT refused with 412).
pub async fn auto_upload(
    db: &Arc<crate::database::Database>,
    settings: &mut WebDavSyncSettings,
) -> Result<AutoUploadOutcome, AppError> {
    settings.validate()?;
    let probe = settings.clone();
    let last_hash = settings.status.last_remote_manifest_hash.clone();
    let remote_conflict = settings.status.remote_conflict;
    upload_unless_remote_diverged(
        remote_conflict,
        last_hash.as_deref(),
        move || async move {
            let auth = auth_for(&probe);
            let url = remote_file_url(&probe, RemoteLayout::Current, REMOTE_MANIFEST)?;
            get_bytes(&url, &auth, MAX_MANIFEST_BYTES).await
        },
        |remote| upload_snapshot(db, settings, Some(remote)),
    )
    .await
}

/// Download remote snapshot and apply to local database + skills. Returns the
/// command result and what the applied snapshot tells about its uploader.
pub async fn download(
    db: &Arc<crate::database::Database>,
    settings: &mut WebDavSyncSettings,
) -> Result<(Value, AppliedSnapshot), AppError> {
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
    let store = DavStore {
        settings,
        auth: &auth,
        layout: snapshot.layout,
    };
    let db_sql = download_artifact(&store, &snapshot.manifest, REMOTE_DB_SQL).await?;
    let skills_zip = download_artifact(&store, &snapshot.manifest, REMOTE_SKILLS_ZIP).await?;

    // Apply snapshot
    let applied = apply_downloaded_snapshot(db, db_sql, skills_zip).await?;
    let synced_ids = synced_live_ids(db);

    let manifest_hash = sha256_hex(&snapshot.manifest_bytes);
    let _persisted = persist_sync_success_best_effort(
        settings,
        manifest_hash,
        snapshot.manifest_etag,
        |s, hash, etag| persist_sync_success(s, hash, etag, synced_ids),
    );
    let result = serde_json::json!({
        "status": "downloaded",
        "sourceLayout": snapshot.layout.as_str(),
        "sourcePath": remote_dir_display(settings, snapshot.layout),
    });
    Ok((result, applied))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &WebDavSyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let snapshot = match find_remote_snapshot(settings, &auth).await {
        Ok(Some(snapshot)) => snapshot,
        Ok(None) => return Ok(None),
        // A broken manifest must not block a manual upload that would repair it.
        Err(err @ AppError::Json { .. }) => {
            return Ok(Some(serde_json::json!({
                "unreadable": true,
                "error": err.to_string(),
                "remotePath": remote_dir_display(settings, RemoteLayout::Current),
            })))
        }
        Err(err) => return Err(err),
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
// ─── Remote path helpers ─────────────────────────────────────

fn remote_dir_segments(settings: &WebDavSyncSettings, layout: RemoteLayout) -> Vec<String> {
    remote_snapshot_dir_segments(&settings.remote_root, &settings.profile, layout)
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

    use crate::test_support::fake_object_store as fake_dav;

    async fn run_auto_upload_with_concurrent_remote_change(
        mode: fake_dav::Conditional,
    ) -> (
        AutoUploadOutcome,
        std::sync::Arc<std::sync::Mutex<fake_dav::State>>,
    ) {
        let state = std::sync::Arc::new(std::sync::Mutex::new(fake_dav::State::default()));
        let (base_url, server) = fake_dav::spawn(mode, state.clone()).await;

        let mut settings = WebDavSyncSettings {
            enabled: true,
            auto_sync: true,
            base_url: base_url.clone(),
            username: "u".to_string(),
            password: "p".to_string(),
            ..WebDavSyncSettings::default()
        };
        settings.normalize();
        let manifest_path = url::Url::parse(
            &remote_file_url(&settings, RemoteLayout::Current, REMOTE_MANIFEST).unwrap(),
        )
        .unwrap()
        .path()
        .to_string();
        let seen = b"{\"snapshotId\":\"seen-by-this-device\"}".to_vec();
        {
            let mut st = state.lock().unwrap();
            st.put_file(&manifest_path, seen.clone());
            st.replace_manifest_after_get = Some(b"{\"snapshotId\":\"other-device\"}".to_vec());
        }
        settings.status.last_remote_manifest_hash = Some(sha256_hex(&seen));

        let db = Arc::new(crate::database::Database::memory().expect("db"));
        let outcome = auto_upload(&db, &mut settings).await.expect("auto upload");
        server.abort();
        (outcome, state)
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn auto_upload_reports_conflict_on_412_without_overwriting() {
        let _home = crate::test_support::TestHome::new();
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let (outcome, state) =
            run_auto_upload_with_concurrent_remote_change(fake_dav::Conditional::Supported).await;

        assert_eq!(outcome, AutoUploadOutcome::Conflict);
        let st = state.lock().unwrap();
        assert!(st.puts.is_empty(), "nothing may be written: {:?}", st.puts);
        let manifest = st
            .files
            .iter()
            .find(|(path, _)| path.ends_with("manifest.json"))
            .map(|(_, (bytes, _))| bytes.clone())
            .unwrap();
        assert_eq!(manifest, b"{\"snapshotId\":\"other-device\"}".to_vec());
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn auto_upload_still_uploads_when_server_ignores_or_rejects_if_match() {
        let _home = crate::test_support::TestHome::new();
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        for mode in [
            fake_dav::Conditional::Ignored,
            fake_dav::Conditional::Rejected,
        ] {
            let (outcome, state) = run_auto_upload_with_concurrent_remote_change(mode).await;
            assert_eq!(outcome, AutoUploadOutcome::Uploaded);
            let st = state.lock().unwrap();
            assert!(st
                .puts
                .iter()
                .any(|p| p.contains("/artifacts/") && p.ends_with(".sql")));
            assert!(st
                .puts
                .iter()
                .any(|p| p.contains("/artifacts/") && p.ends_with(".zip")));
            let manifest = st
                .files
                .iter()
                .find(|(path, _)| path.ends_with("manifest.json"))
                .map(|(_, (bytes, _))| bytes.clone())
                .unwrap();
            assert!(
                !String::from_utf8_lossy(&manifest).contains("other-device"),
                "fallback uploads unconditionally, as before"
            );
        }
    }

    /// CCS-151 end to end over HTTP: content-addressed artifacts, an unchanged
    /// skills.zip is not uploaded again, and the result downloads.
    #[tokio::test]
    #[serial_test::serial]
    async fn manual_uploads_skip_unchanged_artifacts_and_download_back() {
        let _home = crate::test_support::TestHome::new();
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let state = std::sync::Arc::new(std::sync::Mutex::new(fake_dav::State::default()));
        let (base_url, server) =
            fake_dav::spawn(fake_dav::Conditional::Supported, state.clone()).await;
        let mut settings = WebDavSyncSettings {
            enabled: true,
            base_url,
            username: "u".to_string(),
            password: "p".to_string(),
            ..WebDavSyncSettings::default()
        };
        settings.normalize();

        let db = Arc::new(crate::database::Database::memory().expect("db"));
        let save_provider = |id: &str| {
            let provider = crate::provider::Provider::with_id(
                id.to_string(),
                format!("Provider {id}"),
                serde_json::json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "k" } }),
                None,
            );
            db.save_provider("claude", &provider)
                .expect("save provider");
        };
        save_provider("first");
        upload(&db, &mut settings).await.expect("first upload");
        save_provider("second");
        upload(&db, &mut settings).await.expect("second upload");

        {
            let st = state.lock().unwrap();
            let zip_puts = st.puts.iter().filter(|p| p.ends_with(".zip")).count();
            let sql_puts = st.puts.iter().filter(|p| p.ends_with(".sql")).count();
            assert_eq!(
                zip_puts, 1,
                "unchanged skills.zip uploaded again: {:?}",
                st.puts
            );
            assert_eq!(sql_puts, 2, "{:?}", st.puts);
            assert!(
                !st.files.keys().any(|p| p.ends_with("/db.sql")),
                "v3 never writes fixed artifact names"
            );
        }

        let fresh = Arc::new(crate::database::Database::memory().expect("db"));
        download(&fresh, &mut settings).await.expect("download");
        let ids: Vec<String> = fresh
            .get_all_providers("claude")
            .expect("providers")
            .into_keys()
            .collect();
        assert!(ids.contains(&"second".to_string()), "{ids:?}");
        server.abort();
    }

    /// CCS-225 over HTTP: an upload lists `artifacts/` with PROPFIND and
    /// removes what no manifest references once it is past the grace period.
    #[tokio::test]
    #[serial_test::serial]
    async fn upload_sweeps_old_orphaned_artifacts_found_by_propfind() {
        let _home = crate::test_support::TestHome::new();
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let state = std::sync::Arc::new(std::sync::Mutex::new(fake_dav::State::default()));
        let (base_url, server) =
            fake_dav::spawn(fake_dav::Conditional::Supported, state.clone()).await;
        let mut settings = WebDavSyncSettings {
            enabled: true,
            base_url,
            username: "u".to_string(),
            password: "p".to_string(),
            // Escaped in the listed hrefs.
            remote_root: "cc switch".to_string(),
            ..WebDavSyncSettings::default()
        };
        settings.normalize();
        let db = Arc::new(crate::database::Database::memory().expect("db"));
        upload(&db, &mut settings).await.expect("first upload");

        let path_of = |name: &str| {
            url::Url::parse(&remote_file_url(&settings, RemoteLayout::Current, name).unwrap())
                .unwrap()
                .path()
                .to_string()
        };
        let grace = super::super::sync_artifacts::ORPHAN_ARTIFACT_GRACE_HOURS;
        let old_orphan = path_of(&format!("artifacts/{}.sql", sha256_hex(b"old")));
        let young_orphan = path_of(&format!("artifacts/{}.zip", sha256_hex(b"young")));
        let not_ours = path_of("artifacts/notes.txt");
        let committed: Vec<String> = {
            let mut st = state.lock().unwrap();
            let committed: Vec<String> = st
                .files
                .keys()
                .filter(|path| path.contains("/artifacts/"))
                .cloned()
                .collect();
            assert_eq!(committed.len(), 2, "{committed:?}");
            for path in [&old_orphan, &young_orphan, &not_ours] {
                st.put_file(path, b"leftover".to_vec());
            }
            for path in committed.iter().chain([&old_orphan, &not_ours]) {
                st.backdate(path, grace + 1);
            }
            committed
        };

        upload(&db, &mut settings).await.expect("second upload");
        server.abort();
        let st = state.lock().unwrap();
        assert!(
            st.lists.iter().any(|path| path.ends_with("/artifacts/")),
            "{:?}",
            st.lists
        );
        assert!(!st.files.contains_key(&old_orphan), "old orphan removed");
        for kept in committed.iter().chain([&young_orphan, &not_ours]) {
            assert!(st.files.contains_key(kept), "{kept} kept");
        }
    }
}

/// Against a real WebDAV server (CCS-225): run with `cargo test --lib --
/// --ignored live_webdav`, `WEBDAV_TEST_URL` set (and `WEBDAV_TEST_USER` /
/// `WEBDAV_TEST_PASS` unless the server is anonymous). Each test works under
/// its own `cc-switch-it-<uuid>` root and deletes it at the end.
#[cfg(test)]
mod live_tests {
    use super::*;
    use crate::services::sync_artifacts::testing::{
        exercise_conflicts, exercise_round_trip_and_sweep,
    };

    fn live_settings(root: &str, profile: &str) -> WebDavSyncSettings {
        let mut settings = WebDavSyncSettings {
            enabled: true,
            base_url: std::env::var("WEBDAV_TEST_URL").expect("WEBDAV_TEST_URL env required"),
            username: std::env::var("WEBDAV_TEST_USER").unwrap_or_else(|_| "cc-switch".into()),
            password: std::env::var("WEBDAV_TEST_PASS").unwrap_or_default(),
            remote_root: root.to_string(),
            profile: profile.to_string(),
            allow_insecure_http: Some(true),
            ..WebDavSyncSettings::default()
        };
        settings.normalize();
        settings
    }

    fn unique_root() -> String {
        format!("cc-switch-it-{}", uuid::Uuid::new_v4())
    }

    /// Create the snapshot directory of `settings` with its `artifacts/`.
    async fn create_snapshot_dir(settings: &WebDavSyncSettings) -> WebDavAuth {
        let auth = auth_for(settings);
        let mut segs = remote_dir_segments(settings, RemoteLayout::Current);
        segs.push(REMOTE_ARTIFACTS_DIR.to_string());
        ensure_remote_directories(&settings.base_url, &segs, &auth)
            .await
            .expect("MKCOL");
        auth
    }

    async fn remove_root(settings: &WebDavSyncSettings) {
        let segs = [settings.remote_root.clone(), String::new()];
        let url = build_remote_url(&settings.base_url, &segs).expect("root URL");
        delete_resource(&url, &auth_for(settings))
            .await
            .expect("delete the test root");
    }

    fn live_provider() -> crate::provider::Provider {
        crate::provider::Provider::with_id(
            "live".to_string(),
            "Live".to_string(),
            serde_json::json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "live-key" } }),
            None,
        )
    }

    #[tokio::test]
    #[serial_test::serial]
    #[ignore = "needs a WebDAV server: WEBDAV_TEST_URL"]
    async fn live_webdav_sync_round_trip_and_orphan_sweep() {
        let _home = crate::test_support::TestHome::new();
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let root = unique_root();

        // A second device downloads what the first uploaded.
        let mut settings = live_settings(&root, "devices");
        let db = Arc::new(crate::database::Database::memory().expect("db"));
        db.save_provider("claude", &live_provider())
            .expect("save provider");
        upload(&db, &mut settings).await.expect("upload");
        let fresh = Arc::new(crate::database::Database::memory().expect("db"));
        download(&fresh, &mut settings).await.expect("download");
        let providers = fresh.get_all_providers("claude").expect("providers");
        assert!(providers.contains_key("live"), "{:?}", providers.keys());

        let settings = live_settings(&root, "store");
        let auth = create_snapshot_dir(&settings).await;
        let store = DavStore {
            settings: &settings,
            auth: &auth,
            layout: RemoteLayout::Current,
        };
        exercise_round_trip_and_sweep(&store, &root).await;
        remove_root(&settings).await;
    }

    #[tokio::test]
    #[serial_test::serial]
    #[ignore = "needs a WebDAV server: WEBDAV_TEST_URL"]
    async fn live_webdav_sync_conflicts() {
        let _home = crate::test_support::TestHome::new();
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let root = unique_root();
        let settings = live_settings(&root, "store");
        let auth = create_snapshot_dir(&settings).await;
        let store = DavStore {
            settings: &settings,
            auth: &auth,
            layout: RemoteLayout::Current,
        };
        exercise_conflicts(&store, &root).await;
        remove_root(&settings).await;
    }
}
