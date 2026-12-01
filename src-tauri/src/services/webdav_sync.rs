//! WebDAV v2 sync protocol layer with DB compatibility subdirectories.
//!
//! Implements manifest-based synchronization on top of the HTTP transport
//! primitives in [`super::webdav`]. Artifact set: `db.sql` + `skills.zip`.

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::webdav::{
    auth_from_credentials, build_remote_url, delete_resource, ensure_remote_directories, get_bytes,
    head_etag, list_collection, path_segments, put_bytes, put_bytes_conditional, test_connection,
    WebDavAuth,
};
use crate::settings::{update_webdav_sync_status, WebDavSyncSettings, WebDavSyncStatus};

use super::sync_engine::{self, RemoteManifest, SyncTransport};
use super::sync_protocol::{
    localized, persist_sync_success_best_effort, sha256_hex, ConditionalPutOutcome,
    PutPrecondition, RemoteLayout, DB_COMPAT_VERSION, PROTOCOL_VERSION,
};

pub(crate) mod archive;

// ─── Transport ───────────────────────────────────────────────

/// WebDAV storage rooted at the profile directory of one layout.
pub(crate) struct WebDavTransport<'a> {
    settings: &'a WebDavSyncSettings,
    auth: WebDavAuth,
    layout: RemoteLayout,
}

impl<'a> WebDavTransport<'a> {
    pub(crate) fn new(settings: &'a WebDavSyncSettings, layout: RemoteLayout) -> Self {
        Self {
            settings,
            auth: auth_for(settings),
            layout,
        }
    }

    fn segments(&self, rel: &str) -> Vec<String> {
        let mut segs = remote_dir_segments(self.settings, self.layout);
        segs.extend(path_segments(rel).map(str::to_string));
        segs
    }

    fn url(&self, rel: &str) -> Result<String, AppError> {
        build_remote_url(&self.settings.base_url, &self.segments(rel))
    }
}

impl SyncTransport for WebDavTransport<'_> {
    fn name(&self) -> &'static str {
        "WebDAV"
    }

    fn remote_key(&self) -> String {
        format!(
            "webdav:{}|{}",
            self.settings.base_url.trim_end_matches('/'),
            remote_dir_segments(self.settings, self.layout).join("/")
        )
    }

    async fn ensure_dir(&self, rel_dir: &str) -> Result<(), AppError> {
        ensure_remote_directories(&self.settings.base_url, &self.segments(rel_dir), &self.auth)
            .await
    }

    async fn put(&self, rel: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError> {
        put_bytes(&self.url(rel)?, &self.auth, bytes, content_type).await
    }

    async fn put_if(
        &self,
        rel: &str,
        bytes: Vec<u8>,
        content_type: &str,
        precondition: &PutPrecondition,
    ) -> Result<ConditionalPutOutcome, AppError> {
        put_bytes_conditional(
            &self.url(rel)?,
            &self.auth,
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
        get_bytes(&self.url(rel)?, &self.auth, max_bytes).await
    }

    async fn list_dir(&self, rel_dir: &str) -> Result<Vec<String>, AppError> {
        list_collection(&self.url(rel_dir)?, &self.auth).await
    }

    async fn etag(&self, rel: &str) -> Result<Option<String>, AppError> {
        head_etag(&self.url(rel)?, &self.auth).await
    }

    async fn delete(&self, rel: &str) -> Result<(), AppError> {
        let mut url = self.url(rel.trim_end_matches('/'))?;
        if rel.ends_with('/') && !url.ends_with('/') {
            url.push('/');
        }
        delete_resource(&url, &self.auth).await
    }
}

// ─── Public API ──────────────────────────────────────────────

/// Check WebDAV connectivity and ensure remote directory structure.
pub async fn check_connection(settings: &WebDavSyncSettings) -> Result<(), AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    test_connection(&settings.base_url, &auth).await?;
    WebDavTransport::new(settings, RemoteLayout::Current)
        .ensure_dir("")
        .await
}

/// Upload local snapshot (db + skills) to remote.
///
/// Unless `force` is set, the upload is refused with a conflict error when the
/// remote manifest changed since this device last synced.
#[cfg(test)]
pub async fn upload(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
    force: bool,
) -> Result<Value, AppError> {
    upload_with_options(db, settings, force, false).await
}

/// [`upload`] with the explicit "re-initialise remote" option (CCS-404).
pub async fn upload_with_options(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
    force: bool,
    reinitialize: bool,
) -> Result<Value, AppError> {
    settings.validate()?;
    let outcome = {
        let transport = WebDavTransport::new(settings, RemoteLayout::Current);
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
    let merged_remote = outcome.merged_remote;
    let _persisted = persist_sync_success_best_effort(
        settings,
        outcome.manifest_hash,
        outcome.etag,
        persist_sync_success,
    );
    Ok(serde_json::json!({ "status": "uploaded", "mergedRemote": merged_remote }))
}

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let (layout, remote) = find_remote_snapshot(settings).await?.ok_or_else(|| {
        localized(
            "webdav.sync.remote_empty",
            "远端没有可下载的同步数据",
            "No downloadable sync data found on the remote.",
        )
    })?;

    {
        let transport = WebDavTransport::new(settings, layout);
        sync_engine::download_and_apply(&transport, db, &remote, layout).await?;
    }

    let manifest_hash = sha256_hex(&remote.bytes);
    let _persisted = persist_sync_success_best_effort(
        settings,
        manifest_hash,
        remote.etag,
        persist_sync_success,
    );
    Ok(serde_json::json!({
        "status": "downloaded",
        "sourceLayout": layout.as_str(),
        "sourcePath": remote_dir_display(settings, layout),
    }))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &WebDavSyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let Some((layout, remote)) = find_remote_snapshot(settings).await? else {
        return Ok(None);
    };
    Ok(Some(sync_engine::remote_info_json(
        &remote.manifest,
        layout,
        remote_dir_display(settings, layout),
    )))
}

/// Remote snapshot history (CCS-302), newest first.
pub async fn list_snapshots(
    settings: &WebDavSyncSettings,
) -> Result<Vec<sync_engine::SnapshotHistoryEntry>, AppError> {
    settings.validate()?;
    sync_engine::list_snapshots(&WebDavTransport::new(settings, RemoteLayout::Current)).await
}

/// Apply snapshot `snapshot_id` from the remote history. The remote's
/// current manifest is left untouched, so the next upload is not a conflict
/// and publishes the restored state.
pub async fn restore_snapshot(
    db: &crate::database::Database,
    settings: &WebDavSyncSettings,
    snapshot_id: &str,
) -> Result<Value, AppError> {
    settings.validate()?;
    let transport = WebDavTransport::new(settings, RemoteLayout::Current);
    sync_engine::restore_snapshot(&transport, db, snapshot_id).await?;
    Ok(serde_json::json!({ "status": "restored", "snapshotId": snapshot_id }))
}

// ─── Sync status persistence ─────────────────────────────────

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
) -> Result<Option<(RemoteLayout, RemoteManifest)>, AppError> {
    for layout in [RemoteLayout::Current, RemoteLayout::Legacy] {
        let transport = WebDavTransport::new(settings, layout);
        if let Some(remote) = sync_engine::fetch_manifest(&transport).await? {
            return Ok(Some((layout, remote)));
        }
    }
    Ok(None)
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

    /// Minimal in-memory WebDAV server: MKCOL/PROPFIND succeed, PUT stores,
    /// GET/HEAD serve stored bodies with a content-hash ETag.
    type MockStore = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>>;

    async fn spawn_mock_webdav() -> String {
        spawn_mock_webdav_with_store().await.0
    }

    async fn spawn_mock_webdav_with_store() -> (String, MockStore) {
        use axum::body::Bytes;
        use axum::http::{Method, StatusCode, Uri};

        let store: MockStore = Default::default();
        let handle = store.clone();
        let app = axum::Router::new().fallback(move |method: Method, uri: Uri, body: Bytes| {
            let store = store.clone();
            async move {
                let path = uri.path().to_string();
                match method.as_str() {
                    "MKCOL" => (StatusCode::CREATED, Vec::new()).into_response_parts(),
                    "PROPFIND" => {
                        // Depth-1 listing of the stored objects below `path`.
                        let dir = format!("{}/", path.trim_end_matches('/'));
                        let mut children: Vec<String> = store
                            .lock()
                            .unwrap()
                            .keys()
                            .filter_map(|k| k.strip_prefix(&dir))
                            .filter_map(|rest| {
                                let mut parts = rest.splitn(2, '/');
                                let name = parts.next()?;
                                Some(match parts.next() {
                                    Some(_) => format!("{dir}{name}/"),
                                    None => format!("{dir}{name}"),
                                })
                            })
                            .collect();
                        children.sort();
                        children.dedup();
                        let body = std::iter::once(dir.clone())
                            .chain(children)
                            .map(|href| format!("<D:response><D:href>{href}</D:href></D:response>"))
                            .collect::<String>();
                        let xml = format!(
                            "<?xml version=\"1.0\"?><D:multistatus xmlns:D=\"DAV:\">{body}</D:multistatus>"
                        );
                        (StatusCode::MULTI_STATUS, xml.into_bytes()).into_response_parts()
                    }
                    "PUT" => {
                        store.lock().unwrap().insert(path, body.to_vec());
                        (StatusCode::CREATED, Vec::new()).into_response_parts()
                    }
                    "DELETE" => {
                        let mut store = store.lock().unwrap();
                        if path.ends_with('/') {
                            store.retain(|k, _| !k.starts_with(&path));
                        } else {
                            store.remove(&path);
                        }
                        (StatusCode::NO_CONTENT, Vec::new()).into_response_parts()
                    }
                    "GET" | "HEAD" => match store.lock().unwrap().get(&path) {
                        Some(data) => (StatusCode::OK, data.clone()).into_response_parts(),
                        None => (StatusCode::NOT_FOUND, Vec::new()).into_response_parts(),
                    },
                    _ => (StatusCode::METHOD_NOT_ALLOWED, Vec::new()).into_response_parts(),
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}/dav/"), handle)
    }

    trait IntoParts {
        fn into_response_parts(self) -> axum::response::Response;
    }
    impl IntoParts for (axum::http::StatusCode, Vec<u8>) {
        fn into_response_parts(self) -> axum::response::Response {
            use axum::response::IntoResponse;
            let etag = format!("\"{}\"", super::super::sync_protocol::sha256_hex(&self.1));
            (self.0, [("etag", etag)], self.1).into_response()
        }
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn second_device_gets_conflict_instead_of_overwriting() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        let base_url = spawn_mock_webdav().await;
        let settings_template = WebDavSyncSettings {
            enabled: true,
            base_url,
            username: "u".to_string(),
            password: "p".to_string(),
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };

        let db_a = crate::database::Database::memory().unwrap();
        let db_b = crate::database::Database::memory().unwrap();
        let mut device_a = settings_template.clone();
        let mut device_b = settings_template.clone();

        upload(&db_a, &mut device_a, false)
            .await
            .expect("first upload");
        // Device B never synced but the remote has data → must not overwrite.
        let err = upload(&db_b, &mut device_b, false).await.unwrap_err();
        assert!(
            crate::services::sync_protocol::is_sync_conflict(&err),
            "{err}"
        );
        // Device A is still in sync with the remote → its next upload works.
        upload(&db_a, &mut device_a, false)
            .await
            .expect("A re-upload");
        // B explicitly chooses to overwrite.
        upload(&db_b, &mut device_b, true)
            .await
            .expect("forced upload");
        // Now A is the stale one.
        let err = upload(&db_a, &mut device_a, false).await.unwrap_err();
        assert!(
            crate::services::sync_protocol::is_sync_conflict(&err),
            "{err}"
        );
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    fn set_provider_name(db: &crate::database::Database, name: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute("DELETE FROM providers", []).unwrap();
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p1', 'claude', ?1, '{}')",
            [name],
        )
        .unwrap();
    }

    fn provider_name(db: &crate::database::Database) -> Option<String> {
        let conn = db.conn.lock().unwrap();
        conn.query_row("SELECT name FROM providers WHERE id = 'p1'", [], |r| {
            r.get(0)
        })
        .ok()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn keeps_last_five_snapshots_prunes_older_and_restores() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        let (base_url, store) = spawn_mock_webdav_with_store().await;
        let mut settings = WebDavSyncSettings {
            enabled: true,
            base_url,
            username: "u".to_string(),
            password: "p".to_string(),
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };

        let db = crate::database::Database::memory().unwrap();
        for i in 0..7 {
            set_provider_name(&db, &format!("version-{i}"));
            upload(&db, &mut settings, false).await.expect("upload");
        }

        let history = list_snapshots(&settings).await.unwrap();
        assert_eq!(history.len(), sync_engine::MAX_REMOTE_SNAPSHOTS);
        let snapshot_dirs: std::collections::HashSet<String> = store
            .lock()
            .unwrap()
            .keys()
            .filter_map(|k| k.split("/snapshots/").nth(1))
            .filter_map(|rest| rest.split('/').next())
            .map(str::to_string)
            .collect();
        let listed: std::collections::HashSet<String> =
            history.iter().map(|e| e.snapshot_id.clone()).collect();
        assert_eq!(snapshot_dirs, listed, "older snapshot dirs must be pruned");

        // Restore the oldest retained snapshot (version-2) into a fresh DB.
        let target = crate::database::Database::memory().unwrap();
        let oldest = history.last().unwrap().snapshot_id.clone();
        restore_snapshot(&target, &settings, &oldest).await.unwrap();
        assert_eq!(provider_name(&target).as_deref(), Some("version-2"));

        // The newest snapshot equals the current root data.
        restore_snapshot(&target, &settings, &history[0].snapshot_id)
            .await
            .unwrap();
        assert_eq!(provider_name(&target).as_deref(), Some("version-6"));

        // Unknown / malformed ids are rejected.
        assert!(restore_snapshot(&target, &settings, "deadbeef")
            .await
            .is_err());
        assert!(restore_snapshot(&target, &settings, "../db.sql")
            .await
            .is_err());

        // Regular download (root manifest) still works.
        let fresh = crate::database::Database::memory().unwrap();
        let mut other = settings.clone();
        download(&fresh, &mut other).await.unwrap();
        assert_eq!(provider_name(&fresh).as_deref(), Some("version-6"));
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    fn set_name(db: &crate::database::Database, id: &str, name: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO providers (id, app_type, name, settings_config) VALUES (?1, 'claude', ?2, '{}')",
            [id, name],
        )
        .unwrap();
    }

    fn name_of(db: &crate::database::Database, id: &str) -> Option<String> {
        let conn = db.conn.lock().unwrap();
        conn.query_row("SELECT name FROM providers WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .ok()
    }

    /// CCS-724: edits to different providers on two devices merge without a
    /// conflict prompt; the same provider edited on both still prompts.
    #[tokio::test]
    #[serial_test::serial]
    async fn edits_to_different_providers_on_two_devices_merge() {
        // Each device has its own app directory (sync state, merge base).
        let home_a = tempfile::tempdir().unwrap();
        let home_b = tempfile::tempdir().unwrap();
        let on_a = || std::env::set_var("CC_SWITCH_TEST_HOME", home_a.path());
        let on_b = || std::env::set_var("CC_SWITCH_TEST_HOME", home_b.path());
        on_a();
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        let base_url = spawn_mock_webdav().await;
        let template = WebDavSyncSettings {
            enabled: true,
            base_url,
            username: "u".to_string(),
            password: "p".to_string(),
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        let db_a = crate::database::Database::memory().unwrap();
        let db_b = crate::database::Database::memory().unwrap();
        let mut device_a = template.clone();
        let mut device_b = template.clone();

        set_name(&db_a, "p1", "One");
        set_name(&db_a, "p2", "Two");
        on_a();
        upload(&db_a, &mut device_a, false)
            .await
            .expect("A uploads");
        on_b();
        download(&db_b, &mut device_b).await.expect("B downloads");
        assert_eq!(name_of(&db_b, "p2").as_deref(), Some("Two"));

        // Both devices edit different providers; A uploads first.
        set_name(&db_a, "p1", "One (A)");
        set_name(&db_b, "p2", "Two (B)");
        on_a();
        upload(&db_a, &mut device_a, false)
            .await
            .expect("A uploads edit");
        on_b();
        upload(&db_b, &mut device_b, false)
            .await
            .expect("B's upload merges A's edit instead of a conflict");
        assert_eq!(name_of(&db_b, "p1").as_deref(), Some("One (A)"));
        assert_eq!(name_of(&db_b, "p2").as_deref(), Some("Two (B)"));

        // A pulls the merged result.
        on_a();
        download(&db_a, &mut device_a).await.expect("A downloads");
        assert_eq!(name_of(&db_a, "p1").as_deref(), Some("One (A)"));
        assert_eq!(name_of(&db_a, "p2").as_deref(), Some("Two (B)"));

        // Same provider on both devices: still a conflict.
        set_name(&db_a, "p1", "A wins?");
        set_name(&db_b, "p1", "B wins?");
        on_a();
        upload(&db_a, &mut device_a, false)
            .await
            .expect("A uploads");
        on_b();
        let err = upload(&db_b, &mut device_b, false).await.unwrap_err();
        assert!(
            crate::services::sync_protocol::is_sync_conflict(&err),
            "{err}"
        );
        assert_eq!(
            name_of(&db_b, "p1").as_deref(),
            Some("B wins?"),
            "nothing applied"
        );
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    /// CCS-905: two devices that each switch to a different provider both
    /// upload (as auto-sync does) without a conflict, and each keeps its
    /// own current provider.
    #[tokio::test]
    #[serial_test::serial]
    async fn provider_switches_on_two_devices_auto_sync_without_conflict() {
        let home_a = tempfile::tempdir().unwrap();
        let home_b = tempfile::tempdir().unwrap();
        let on_a = || std::env::set_var("CC_SWITCH_TEST_HOME", home_a.path());
        let on_b = || std::env::set_var("CC_SWITCH_TEST_HOME", home_b.path());
        on_a();
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        let base_url = spawn_mock_webdav().await;
        let template = WebDavSyncSettings {
            enabled: true,
            auto_sync: true,
            base_url,
            username: "u".to_string(),
            password: "p".to_string(),
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        // Fully migrated schemas, as `Database::init` leaves them.
        let migrated = || {
            let db = crate::database::Database::memory().unwrap();
            crate::database::Database::apply_schema_migrations_on_conn(&db.conn.lock().unwrap())
                .unwrap();
            db
        };
        let db_a = migrated();
        let db_b = migrated();
        let mut device_a = template.clone();
        let mut device_b = template.clone();
        let current = |db: &crate::database::Database| db.get_current_provider("claude").unwrap();

        set_name(&db_a, "p1", "One");
        set_name(&db_a, "p2", "Two");
        db_a.set_current_provider("claude", "p1").unwrap();
        on_a();
        upload(&db_a, &mut device_a, false)
            .await
            .expect("A uploads");
        on_b();
        download(&db_b, &mut device_b).await.expect("B downloads");

        for round in 0..2 {
            db_a.set_current_provider("claude", if round == 0 { "p2" } else { "p1" })
                .unwrap();
            db_b.set_current_provider("claude", if round == 0 { "p1" } else { "p2" })
                .unwrap();
            on_a();
            upload(&db_a, &mut device_a, false)
                .await
                .expect("A's auto upload");
            on_b();
            upload(&db_b, &mut device_b, false)
                .await
                .expect("B's auto upload must not conflict");
            on_a();
            upload(&db_a, &mut device_a, false)
                .await
                .expect("A's next auto upload must not conflict");
            let (a_now, b_now) = if round == 0 {
                ("p2", "p1")
            } else {
                ("p1", "p2")
            };
            assert_eq!(current(&db_a).as_deref(), Some(a_now));
            assert_eq!(current(&db_b).as_deref(), Some(b_now));
        }
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}
