//! WebDAV sync protocol layer (v3 manifests, v2 directory layout) with DB
//! compatibility subdirectories.
//!
//! Implements manifest-based synchronization on top of the HTTP transport
//! primitives in [`super::webdav`]. Artifact set: `db.sql` + `skills.zip`.

use std::future::Future;
use std::sync::OnceLock;

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::webdav::{
    auth_from_credentials, build_remote_url, delete_resource, ensure_remote_directories, get_bytes,
    head_meta, path_segments, put_bytes, put_bytes_conditional, test_connection, WebDavAuth,
};
use crate::settings::{update_webdav_sync_status, WebDavSyncSettings, WebDavSyncStatus};

use super::sync_artifacts::{
    commit_snapshot, download_artifact, CommitOutcome, ObjectHead, SnapshotStore,
};
use super::sync_protocol::{
    apply_snapshot, build_local_snapshot, effective_db_compat_version, localized,
    persist_sync_success_best_effort, remote_snapshot_dir_segments, sha256_hex,
    upload_unless_remote_diverged, validate_manifest_compat, AutoUploadOutcome, ConditionalPut,
    GuardedUpload, PutPrecondition, RemoteLayout, RemoteManifest, SyncManifest, MAX_MANIFEST_BYTES,
    REMOTE_ARTIFACTS_DIR, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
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
    db: &crate::database::Database,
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
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
    guard: Option<Option<RemoteManifest>>,
) -> Result<GuardedUpload, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let mut dir_segs = remote_dir_segments(settings, RemoteLayout::Current);
    dir_segs.push(REMOTE_ARTIFACTS_DIR.to_string());
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;

    let snapshot = build_local_snapshot(db)?;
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
        persist_sync_success_best_effort(settings, manifest_hash, etag, persist_sync_success);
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
        Ok(head_meta(&url, self.auth)
            .await?
            .map(|(etag, size)| ObjectHead { etag, size }))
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
}

/// Auto-sync upload: skip (and report a conflict) when the remote manifest is not
/// the one this device last uploaded or downloaded, or when it changes while
/// uploading (conditional PUT refused with 412).
pub async fn auto_upload(
    db: &crate::database::Database,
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

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: &crate::database::Database,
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
    let store = DavStore {
        settings,
        auth: &auth,
        layout: snapshot.layout,
    };
    let db_sql = download_artifact(&store, &snapshot.manifest, REMOTE_DB_SQL).await?;
    let skills_zip = download_artifact(&store, &snapshot.manifest, REMOTE_SKILLS_ZIP).await?;

    // Apply snapshot
    apply_snapshot(db, &db_sql, &skills_zip)?;

    let manifest_hash = sha256_hex(&snapshot.manifest_bytes);
    let _persisted = persist_sync_success_best_effort(
        settings,
        manifest_hash,
        snapshot.manifest_etag,
        persist_sync_success,
    );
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
) -> Result<(), AppError> {
    let status = WebDavSyncStatus {
        last_sync_at: Some(Utc::now().timestamp()),
        last_error: None,
        last_error_source: None,
        last_local_manifest_hash: Some(manifest_hash.clone()),
        last_remote_manifest_hash: Some(manifest_hash),
        last_remote_etag: etag,
        remote_conflict: false,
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

    /// Minimal in-memory WebDAV server for conditional-PUT tests (CCS-137).
    mod fake_dav {
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(super) enum Conditional {
            /// Honors If-Match / If-None-Match.
            Supported,
            /// Ignores the headers entirely.
            Ignored,
            /// Answers 501 to any PUT that carries a precondition.
            Rejected,
        }

        #[derive(Default)]
        pub(super) struct State {
            pub files: HashMap<String, (Vec<u8>, u64)>,
            pub puts: Vec<String>,
            pub deletes: Vec<String>,
            pub next_version: u64,
            /// After the first manifest GET, replace the manifest with these bytes
            /// (another device uploading between fetch and PUT).
            pub replace_manifest_after_get: Option<Vec<u8>>,
        }

        impl State {
            pub fn put_file(&mut self, path: &str, bytes: Vec<u8>) -> u64 {
                self.next_version += 1;
                self.files
                    .insert(path.to_string(), (bytes, self.next_version));
                self.next_version
            }
        }

        fn etag(version: u64) -> String {
            format!("\"v{version}\"")
        }

        pub(super) async fn spawn(
            mode: Conditional,
            state: Arc<Mutex<State>>,
        ) -> (String, tokio::task::JoinHandle<()>) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let handle = tokio::spawn(async move {
                while let Ok((mut socket, _)) = listener.accept().await {
                    let state = state.clone();
                    tokio::spawn(async move {
                        let mut buf = Vec::new();
                        let mut chunk = [0u8; 8192];
                        let (method, path, headers, body_start) = loop {
                            let n = socket.read(&mut chunk).await.unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            buf.extend_from_slice(&chunk[..n]);
                            let mut hdrs = [httparse::EMPTY_HEADER; 64];
                            let mut req = httparse::Request::new(&mut hdrs);
                            if let Ok(httparse::Status::Complete(len)) = req.parse(&buf) {
                                let headers: HashMap<String, String> = req
                                    .headers
                                    .iter()
                                    .map(|h| {
                                        (
                                            h.name.to_ascii_lowercase(),
                                            String::from_utf8_lossy(h.value).to_string(),
                                        )
                                    })
                                    .collect();
                                break (
                                    req.method.unwrap().to_string(),
                                    req.path.unwrap().to_string(),
                                    headers,
                                    len,
                                );
                            }
                        };
                        let content_length: usize = headers
                            .get("content-length")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        while buf.len() < body_start + content_length {
                            let n = socket.read(&mut chunk).await.unwrap_or(0);
                            if n == 0 {
                                break;
                            }
                            buf.extend_from_slice(&chunk[..n]);
                        }
                        let body = buf[body_start..].to_vec();

                        let mut head_len = None;
                        let (status, etag_header, resp_body) = {
                            let mut st = state.lock().unwrap();
                            match method.as_str() {
                                "MKCOL" => ("201 Created", None, Vec::new()),
                                "GET" | "HEAD" => match st.files.get(&path).cloned() {
                                    Some((bytes, version)) => {
                                        if method == "GET" && path.ends_with("manifest.json") {
                                            if let Some(next) = st.replace_manifest_after_get.take()
                                            {
                                                st.put_file(&path, next);
                                            }
                                        }
                                        let body = if method == "GET" {
                                            bytes
                                        } else {
                                            head_len = Some(bytes.len());
                                            Vec::new()
                                        };
                                        ("200 OK", Some(etag(version)), body)
                                    }
                                    None => ("404 Not Found", None, Vec::new()),
                                },
                                "PUT" => {
                                    let if_match = headers.get("if-match").cloned();
                                    let if_none = headers.get("if-none-match").cloned();
                                    let current = st.files.get(&path).map(|(_, v)| etag(*v));
                                    let has_precondition = if_match.is_some() || if_none.is_some();
                                    if mode == Conditional::Rejected && has_precondition {
                                        ("501 Not Implemented", None, Vec::new())
                                    } else if mode == Conditional::Supported
                                        && ((if_match.is_some() && if_match != current)
                                            || (if_none.as_deref() == Some("*")
                                                && current.is_some()))
                                    {
                                        ("412 Precondition Failed", None, Vec::new())
                                    } else {
                                        st.puts.push(path.clone());
                                        let version = st.put_file(&path, body);
                                        ("201 Created", Some(etag(version)), Vec::new())
                                    }
                                }
                                "DELETE" => {
                                    st.deletes.push(path.clone());
                                    match st.files.remove(&path) {
                                        Some(_) => ("204 No Content", None, Vec::new()),
                                        None => ("404 Not Found", None, Vec::new()),
                                    }
                                }
                                _ => ("405 Method Not Allowed", None, Vec::new()),
                            }
                        };
                        let mut resp = format!(
                            "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n",
                            head_len.unwrap_or(resp_body.len())
                        );
                        if let Some(etag) = etag_header {
                            resp.push_str(&format!("etag: {etag}\r\n"));
                        }
                        resp.push_str("\r\n");
                        let _ = socket.write_all(resp.as_bytes()).await;
                        let _ = socket.write_all(&resp_body).await;
                        let _ = socket.flush().await;
                    });
                }
            });
            (base, handle)
        }
    }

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

        let db = crate::database::Database::memory().expect("db");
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

        let db = crate::database::Database::memory().expect("db");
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

        let fresh = crate::database::Database::memory().expect("db");
        download(&fresh, &mut settings).await.expect("download");
        let ids: Vec<String> = fresh
            .get_all_providers("claude")
            .expect("providers")
            .into_keys()
            .collect();
        assert!(ids.contains(&"second".to_string()), "{ids:?}");
        server.abort();
    }
}
