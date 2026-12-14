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
    auth_from_credentials, build_remote_url, ensure_remote_directories, get_bytes, head_etag,
    path_segments, put_bytes, put_bytes_conditional, test_connection, WebDavAuth,
};
use crate::settings::{update_webdav_sync_status, WebDavSyncSettings, WebDavSyncStatus};

use super::sync_protocol::{
    apply_snapshot, build_local_snapshot, effective_db_compat_version, localized,
    persist_sync_success_best_effort, remote_snapshot_dir_segments, sha256_hex,
    upload_unless_remote_diverged, validate_artifact_size_limit, validate_manifest_compat,
    verify_artifact, ArtifactMeta, AutoUploadOutcome, ConditionalPut, GuardedUpload,
    PutPrecondition, RemoteLayout, RemoteManifest, SyncManifest, MAX_MANIFEST_BYTES,
    MAX_SYNC_ARTIFACT_BYTES, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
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

/// Upload the local snapshot. With `guard` (auto upload), the manifest this
/// device read is first re-written under `If-Match` (a "claim" that makes a
/// concurrent writer fail before any artifact is touched) and the final
/// manifest PUT is conditional too; a 412 is reported as
/// [`GuardedUpload::PreconditionFailed`]. Without `guard` (manual upload) the
/// remote is overwritten unconditionally.
async fn upload_snapshot(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
    guard: Option<Option<RemoteManifest>>,
) -> Result<GuardedUpload, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let dir_segs = remote_dir_segments(settings, RemoteLayout::Current);
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;

    let snapshot = build_local_snapshot(db)?;
    let manifest_url = remote_file_url(settings, RemoteLayout::Current, REMOTE_MANIFEST)?;

    let mut precondition = guard
        .as_ref()
        .and_then(|remote| PutPrecondition::for_remote(remote.as_ref()));
    if let (Some(PutPrecondition::IfMatch(_)), Some(Some((remote_bytes, _)))) =
        (&precondition, &guard)
    {
        match put_bytes_conditional(
            &manifest_url,
            &auth,
            remote_bytes.clone(),
            "application/json",
            precondition.as_ref(),
        )
        .await?
        {
            ConditionalPut::PreconditionFailed => return Ok(GuardedUpload::PreconditionFailed),
            ConditionalPut::Written(etag) => {
                precondition = next_if_match(etag, &manifest_url, &auth).await;
            }
        }
    }

    // Upload order: artifacts first, manifest last (best-effort consistency)
    let db_url = remote_file_url(settings, RemoteLayout::Current, REMOTE_DB_SQL)?;
    put_bytes(&db_url, &auth, snapshot.db_sql, "application/sql").await?;

    let skills_url = remote_file_url(settings, RemoteLayout::Current, REMOTE_SKILLS_ZIP)?;
    put_bytes(&skills_url, &auth, snapshot.skills_zip, "application/zip").await?;

    let written = put_bytes_conditional(
        &manifest_url,
        &auth,
        snapshot.manifest_bytes,
        "application/json",
        precondition.as_ref(),
    )
    .await?;
    let response_etag = match written {
        ConditionalPut::PreconditionFailed => return Ok(GuardedUpload::PreconditionFailed),
        ConditionalPut::Written(etag) => etag,
    };

    // Fetch etag (best-effort, don't fail the upload)
    let etag = match response_etag {
        Some(etag) => Some(etag),
        None => match head_etag(&manifest_url, &auth).await {
            Ok(e) => e,
            Err(e) => {
                log::debug!("[WebDAV] Failed to fetch ETag after upload: {e}");
                None
            }
        },
    };

    let _persisted = persist_sync_success_best_effort(
        settings,
        snapshot.manifest_hash,
        etag,
        persist_sync_success,
    );
    Ok(GuardedUpload::Uploaded)
}

/// `If-Match` for the next write after a successful conditional write; falls
/// back to a HEAD when the PUT response carried no ETag. `None` (unconditional)
/// when the server exposes no strong ETag.
async fn next_if_match(
    etag: Option<String>,
    url: &str,
    auth: &WebDavAuth,
) -> Option<PutPrecondition> {
    let etag = match etag {
        Some(etag) => Some(etag),
        None => head_etag(url, auth).await.ok().flatten(),
    };
    PutPrecondition::for_remote(Some(&(Vec::new(), etag)))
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
                                        let body = if method == "GET" { bytes } else { Vec::new() };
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
                                _ => ("405 Method Not Allowed", None, Vec::new()),
                            }
                        };
                        let mut resp = format!(
                            "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n",
                            resp_body.len()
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
            assert!(st.puts.iter().any(|p| p.ends_with("db.sql")));
            assert!(st.puts.iter().any(|p| p.ends_with("skills.zip")));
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
}
