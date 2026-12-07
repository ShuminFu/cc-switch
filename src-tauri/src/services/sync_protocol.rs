//! Transport-agnostic sync protocol layer.
//!
//! Shared by WebDAV, S3, and future transports. Artifact set: `db.sql` + `skills.zip`.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::future::Future;
use std::process::Command;
use std::sync::OnceLock;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::tempdir;

use crate::error::AppError;
use crate::settings::WebDavSyncStatus;

// Re-export archive functions for use by transport layers.
pub(crate) use super::webdav_sync::archive::{restore_skills_zip_into, zip_skills_ssot};

// ─── Protocol constants ──────────────────────────────────────

/// Wire-format identifier stored in remote manifests.
/// Retains historic "webdav" naming for backward compatibility with existing remotes.
pub(crate) const PROTOCOL_FORMAT: &str = "cc-switch-webdav-sync";
pub(crate) const PROTOCOL_VERSION: u32 = 2;
pub(crate) const DB_COMPAT_VERSION: u32 = 6;
pub(crate) const LEGACY_DB_COMPAT_VERSION: u32 = 5;
pub(crate) const REMOTE_DB_SQL: &str = "db.sql";
pub(crate) const REMOTE_SKILLS_ZIP: &str = "skills.zip";
pub(crate) const REMOTE_MANIFEST: &str = "manifest.json";
pub(crate) const MAX_DEVICE_NAME_LEN: usize = 64;
pub(crate) const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_SYNC_ARTIFACT_BYTES: u64 = 512 * 1024 * 1024;

// ─── Error helpers ───────────────────────────────────────────

pub(crate) fn localized(
    key: &'static str,
    zh: impl Into<String>,
    en: impl Into<String>,
) -> AppError {
    AppError::localized(key, zh, en)
}

pub(crate) fn io_context_localized(
    _key: &'static str,
    zh: impl Into<String>,
    en: impl Into<String>,
    source: std::io::Error,
) -> AppError {
    let zh_msg = zh.into();
    let en_msg = en.into();
    AppError::IoContext {
        context: format!("{zh_msg} ({en_msg})"),
        source,
    }
}

// ─── Types ───────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncManifest {
    pub format: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub db_compat_version: Option<u32>,
    pub device_name: String,
    pub created_at: String,
    pub artifacts: BTreeMap<String, ArtifactMeta>,
    pub snapshot_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ArtifactMeta {
    pub sha256: String,
    pub size: u64,
}

pub(crate) struct LocalSnapshot {
    pub db_sql: Vec<u8>,
    pub skills_zip: Vec<u8>,
    /// sha256 of `skills_zip` (also listed in the manifest).
    pub skills_zip_sha256: String,
    pub manifest_bytes: Vec<u8>,
    pub manifest_hash: String,
    pub snapshot_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RemoteLayout {
    Current,
    Legacy,
}

impl RemoteLayout {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Legacy => "legacy",
        }
    }
}

// ─── Sync lock ───────────────────────────────────────────────

/// The single sync lock shared by every transport (WebDAV and S3).
///
/// A download swaps the skills SSOT by rename: it unzips the archive into a
/// sibling `.<name>.incoming-<nonce>` directory, moves the unmanaged and hidden
/// entries of the old SSOT over into it, renames the old SSOT to
/// `<name>.bak-<nonce>` and renames the staging directory into place. The SQL
/// import follows; if it fails, the bak is renamed back. No full copy of the
/// skills tree is made at any point. While the swap is in progress the SSOT is
/// partial or missing (and `get_ssot_dir` would recreate it empty, since it
/// never recovers a backup owned by this process), so an upload on *any*
/// transport running in that window would zip an empty or partial SSOT and
/// publish it.
/// One process-wide lock therefore serializes all sync operations across
/// transports.
///
/// The lock does not cover `SkillService` install/uninstall: those can still
/// call `get_ssot_dir()` during a swap. That gap is known and not handled here.
///
/// Only the outermost entry points take this lock: the Tauri sync commands and
/// the auto-sync workers. Service functions (`upload`, `download`,
/// `upload_auto`, ...) must never take it themselves: the tokio mutex is not
/// re-entrant, so a nested acquisition would deadlock.
pub fn sync_mutex() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Run `operation` while holding the shared [`sync_mutex`].
///
/// See [`sync_mutex`] for who may call this (entry points only, never nested).
pub async fn run_with_sync_lock<T, Fut>(operation: Fut) -> Result<T, AppError>
where
    Fut: Future<Output = Result<T, AppError>>,
{
    let _guard = sync_mutex().lock().await;
    operation.await
}

// ─── Blocking work ───────────────────────────────────────────

/// Run CPU/IO-heavy sync work (snapshot build/apply) on the blocking thread pool.
///
/// `upload`/`download` run on the shared Tauri tokio runtime, which also hosts the
/// local proxy and IPC. Building a snapshot (DB copy, SQL dump, skills zip) or
/// applying one (unzip into staging, SQL import; the skills swap itself is only a
/// few renames) can take seconds, so it must not occupy an async worker thread.
///
/// Note on cancellation: if the awaiting future is dropped (e.g. the caller is
/// cancelled), the blocking closure keeps running to completion, possibly after the
/// sync-lock guard has been released. Sync commands and auto-sync workers are never
/// cancelled today, so this is acceptable.
pub(crate) async fn run_blocking<T, F>(f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    match tauri::async_runtime::spawn_blocking(f).await {
        Ok(result) => result,
        Err(err) => Err(localized(
            "sync.blocking_task_failed",
            format!("后台同步任务异常终止: {err}"),
            format!("Background sync task failed: {err}"),
        )),
    }
}

// ─── Snapshot building ───────────────────────────────────────

pub(crate) fn build_local_snapshot(
    db: &crate::database::Database,
) -> Result<LocalSnapshot, AppError> {
    // Export database to SQL string
    let sql_string = db.export_sql_string_for_sync()?;
    let db_sql = sql_string.into_bytes();

    // Pack skills into deterministic ZIP
    let tmp = tempdir().map_err(|e| {
        io_context_localized(
            "sync.snapshot_tmpdir_failed",
            "创建快照临时目录失败",
            "Failed to create temporary directory for snapshot",
            e,
        )
    })?;
    let skills_zip_path = tmp.path().join(REMOTE_SKILLS_ZIP);
    zip_skills_ssot(&skills_zip_path)?;
    let skills_zip = fs::read(&skills_zip_path).map_err(|e| AppError::io(&skills_zip_path, e))?;

    let device_name = detect_system_device_name().unwrap_or_else(|| "Unknown Device".to_string());
    assemble_snapshot(db_sql, skills_zip, &device_name)
}

/// Build a [`LocalSnapshot`] (artifact hashes, snapshot id, manifest) from the
/// raw artifact bytes. Pure apart from the `created_at` timestamp, so tests can
/// build snapshots without a database export or a skills SSOT.
pub(crate) fn assemble_snapshot(
    db_sql: Vec<u8>,
    skills_zip: Vec<u8>,
    device_name: &str,
) -> Result<LocalSnapshot, AppError> {
    // Build artifact map and compute hashes
    let skills_zip_sha256 = sha256_hex(&skills_zip);
    let mut artifacts = BTreeMap::new();
    artifacts.insert(
        REMOTE_DB_SQL.to_string(),
        ArtifactMeta {
            sha256: sha256_hex(&db_sql),
            size: db_sql.len() as u64,
        },
    );
    artifacts.insert(
        REMOTE_SKILLS_ZIP.to_string(),
        ArtifactMeta {
            sha256: skills_zip_sha256.clone(),
            size: skills_zip.len() as u64,
        },
    );

    let snapshot_id = compute_snapshot_id(&artifacts);
    let manifest = SyncManifest {
        format: PROTOCOL_FORMAT.to_string(),
        version: PROTOCOL_VERSION,
        db_compat_version: Some(DB_COMPAT_VERSION),
        device_name: device_name.to_string(),
        created_at: Utc::now().to_rfc3339(),
        artifacts,
        snapshot_id: snapshot_id.clone(),
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| AppError::JsonSerialize { source: e })?;
    let manifest_hash = sha256_hex(&manifest_bytes);

    Ok(LocalSnapshot {
        db_sql,
        skills_zip,
        skills_zip_sha256,
        manifest_bytes,
        manifest_hash,
        snapshot_id,
    })
}

// ─── Auto-upload guard ───────────────────────────────────────

/// Placeholder used when the remote manifest cannot be parsed.
const UNKNOWN_REMOTE_FIELD: &str = "unknown";

/// What an automatic upload should do, given the current remote manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UploadDecision {
    /// Remote is absent or is exactly what this device last synced: upload.
    Proceed,
    /// Remote already holds the same snapshot content: skip the PUTs, but record
    /// the remote manifest hash so the next real change is not falsely flagged.
    SkipUnchanged { remote_hash: String },
    /// Another device uploaded since this device last synced: do not overwrite.
    RemoteChanged { device: String, created_at: String },
}

/// Pull-before-push decision for automatic uploads.
///
/// - no remote manifest → [`UploadDecision::Proceed`]
/// - remote `snapshot_id` equals the local one → [`UploadDecision::SkipUnchanged`]
/// - sha256(remote manifest bytes) equals `status.last_remote_manifest_hash`
///   (the remote is what this device last uploaded or downloaded) → `Proceed`
/// - anything else, including no recorded hash → [`UploadDecision::RemoteChanged`]
pub(crate) fn decide_upload(
    remote: Option<(&SyncManifest, &[u8])>,
    local_snapshot_id: &str,
    status: &WebDavSyncStatus,
) -> UploadDecision {
    let Some((manifest, manifest_bytes)) = remote else {
        return UploadDecision::Proceed;
    };
    let remote_hash = sha256_hex(manifest_bytes);
    if manifest.snapshot_id == local_snapshot_id {
        return UploadDecision::SkipUnchanged { remote_hash };
    }
    if status.last_remote_manifest_hash.as_deref() == Some(remote_hash.as_str()) {
        return UploadDecision::Proceed;
    }
    UploadDecision::RemoteChanged {
        device: manifest.device_name.clone(),
        created_at: manifest.created_at.clone(),
    }
}

/// [`decide_upload`] on raw remote manifest bytes (as fetched from the remote).
///
/// A manifest that cannot be parsed is treated as [`UploadDecision::RemoteChanged`]:
/// an automatic upload must never overwrite remote data it does not understand.
pub(crate) fn decide_upload_from_remote_bytes(
    remote_manifest_bytes: Option<&[u8]>,
    local_snapshot_id: &str,
    status: &WebDavSyncStatus,
) -> UploadDecision {
    let Some(bytes) = remote_manifest_bytes else {
        return decide_upload(None, local_snapshot_id, status);
    };
    match serde_json::from_slice::<SyncManifest>(bytes) {
        Ok(manifest) => decide_upload(Some((&manifest, bytes)), local_snapshot_id, status),
        Err(err) => {
            log::warn!("[Sync] Remote manifest is not parseable, blocking auto upload: {err}");
            UploadDecision::RemoteChanged {
                device: UNKNOWN_REMOTE_FIELD.to_string(),
                created_at: UNKNOWN_REMOTE_FIELD.to_string(),
            }
        }
    }
}

/// Error returned by automatic uploads when another device changed the remote.
pub(crate) fn remote_changed_error(device: &str, created_at: &str) -> AppError {
    localized(
        "sync.remote_changed",
        format!(
            "远端同步数据已被其他设备更新（设备: {device}，时间: {created_at}），已跳过自动上传以免覆盖。请先下载远端数据，或手动上传以覆盖远端。"
        ),
        format!(
            "Remote sync data was updated by another device ({device}, {created_at}); auto upload was skipped to avoid overwriting it. Download the remote data first, or upload manually to overwrite the remote."
        ),
    )
}

// ─── Remote store & shared upload orchestration ──────────────

/// The transport operations the shared upload flows need.
///
/// Implemented by the WebDAV and S3 transports (and by an in-memory store in
/// tests). `name` is an artifact file name ([`REMOTE_DB_SQL`],
/// [`REMOTE_SKILLS_ZIP`], [`REMOTE_MANIFEST`]); each store maps it to its
/// Current-layout location. Static dispatch only.
///
/// Nothing here, nor in the shared flows below, takes the sync lock: the entry
/// points (Tauri commands, auto-sync workers) already hold it.
pub(crate) trait RemoteStore {
    /// Short transport label for log messages (`"WebDAV"`, `"S3"`).
    fn label(&self) -> &'static str;

    /// Whether the remote has directories that [`RemoteStore::prepare`]
    /// creates (WebDAV collections). When false, `prepare` is a no-op and an
    /// auto upload never re-fetches the manifest after it.
    fn has_directories(&self) -> bool;

    /// Make the remote ready for writes (WebDAV: create the directory chain;
    /// S3: nothing to do).
    async fn prepare(&self) -> Result<(), AppError>;

    /// GET an artifact: `Ok(None)` when it does not exist, otherwise the body
    /// and the ETag the server sent (if any).
    async fn get(
        &self,
        name: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError>;

    /// PUT an artifact.
    async fn put(&self, name: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError>;

    /// HEAD an artifact and return its ETag (`Ok(None)` when it does not exist
    /// or the server sends none).
    async fn head_etag(&self, name: &str) -> Result<Option<String>, AppError>;
}

/// What a successful sync (upload, skipped upload or download) records in the
/// sync status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyncRecord {
    /// sha256 of the manifest bytes now on the remote.
    pub manifest_hash: String,
    /// ETag of that manifest, if the server reported one.
    pub manifest_etag: Option<String>,
    /// sha256 of the skills.zip this device last uploaded (see
    /// [`can_skip_skills_zip`]).
    pub skills_zip_sha256: Option<String>,
    /// Remote ETag read back after that upload.
    pub skills_zip_etag: Option<String>,
}

impl SyncRecord {
    /// Record of a download. It clears the skills.zip proof, so the next
    /// upload sends skills.zip again (and records a fresh proof).
    pub(crate) fn downloaded(manifest_hash: String, manifest_etag: Option<String>) -> Self {
        Self {
            manifest_hash,
            manifest_etag,
            skills_zip_sha256: None,
            skills_zip_etag: None,
        }
    }

    /// The complete status to persist after this sync succeeded. Fields not
    /// set from the record are cleared, so everything a sync must keep has to
    /// be part of the record.
    pub(crate) fn into_status(self, synced_at: i64) -> WebDavSyncStatus {
        WebDavSyncStatus {
            last_sync_at: Some(synced_at),
            last_error: None,
            last_error_source: None,
            last_local_manifest_hash: Some(self.manifest_hash.clone()),
            last_remote_manifest_hash: Some(self.manifest_hash),
            last_remote_etag: self.manifest_etag,
            last_skills_zip_sha256: self.skills_zip_sha256,
            last_skills_zip_etag: self.skills_zip_etag,
        }
    }
}

/// Whether an auto upload must run the directory check ([`RemoteStore::prepare`])
/// and fetch the manifest again, given the result of its first manifest GET.
///
/// A manifest that was found proves the directories exist. A missing manifest
/// (first upload) or a failed GET (some WebDAV servers answer GET below a
/// missing collection with an error instead of 404) does not.
pub(crate) fn needs_directory_check<T>(manifest_get: &Result<Option<T>, AppError>) -> bool {
    !matches!(manifest_get, Ok(Some(_)))
}

/// Whether an auto upload may skip the skills.zip PUT.
///
/// Only when the local archive is the one this device recorded after its own
/// successful upload **and** the remote still reports the ETag recorded right
/// after that PUT. Comparing with the remote manifest is not enough: another
/// device may have replaced skills.zip and failed before writing its manifest;
/// a fresh PUT heals that, a skip would not. No recorded or remote ETag (HEAD
/// failed, or the server sends none) means no skip.
pub(crate) fn can_skip_skills_zip(
    local_sha: &str,
    status: &WebDavSyncStatus,
    remote_etag: Option<&str>,
) -> bool {
    if status.last_skills_zip_sha256.as_deref() != Some(local_sha) {
        return false;
    }
    match (status.last_skills_zip_etag.as_deref(), remote_etag) {
        (Some(recorded), Some(remote)) => recorded == remote,
        _ => false,
    }
}

/// How [`put_snapshot_with`] treats skills.zip.
#[derive(Debug, Clone, Copy)]
enum SkillsZipUpload<'a> {
    /// Always PUT it (manual uploads).
    Always,
    /// Skip the PUT when this status and a HEAD prove the remote still holds
    /// the same archive (auto uploads; see [`can_skip_skills_zip`]).
    SkipIfProvenUnchanged(&'a WebDavSyncStatus),
}

/// Manual upload: prepare the remote, build the snapshot, PUT everything.
///
/// `snapshot` is only awaited after `prepare` succeeded, so an unreachable
/// remote fails before the (expensive) snapshot is built.
pub(crate) async fn upload_with<S, B, P>(
    store: &S,
    snapshot: B,
    persist: P,
) -> Result<Value, AppError>
where
    S: RemoteStore,
    B: Future<Output = Result<LocalSnapshot, AppError>>,
    P: FnOnce(SyncRecord) -> Result<(), AppError>,
{
    store.prepare().await?;
    let snapshot = snapshot.await?;
    put_snapshot_with(store, snapshot, SkillsZipUpload::Always, persist).await
}

/// Automatic upload with a pull-before-push guard.
///
/// Fetches the remote manifest and only uploads when the remote is absent or
/// is exactly what this device last synced (see [`decide_upload`]). If another
/// device uploaded in the meantime, nothing is written and a
/// `sync.remote_changed` error tells the user to download first or upload
/// manually. When the remote already holds the local snapshot, nothing is
/// written either, and `persist` records the remote manifest hash.
///
/// Fewer round trips than [`upload_with`]: the directory check runs only when
/// the manifest GET does not find a manifest (see [`needs_directory_check`]),
/// and skills.zip is not re-sent while the remote provably holds the same
/// archive (see [`can_skip_skills_zip`]).
///
/// Known limitation: there is a TOCTOU window between the manifest GET and the
/// PUTs; another device uploading in that window can still be overwritten.
/// Conditional (`If-Match`) PUTs are out of scope.
pub(crate) async fn upload_auto_with<S, B, P>(
    store: &S,
    snapshot: B,
    status: &WebDavSyncStatus,
    persist: P,
) -> Result<Value, AppError>
where
    S: RemoteStore,
    B: Future<Output = Result<LocalSnapshot, AppError>>,
    P: FnOnce(SyncRecord) -> Result<(), AppError>,
{
    let snapshot = snapshot.await?;

    let first_get = store.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await;
    let remote = if store.has_directories() && needs_directory_check(&first_get) {
        // No manifest found: make sure the directories exist, then ask again
        // (some WebDAV servers answer GET below a missing collection with an
        // error, not 404; the second GET's error, if any, is returned).
        store.prepare().await?;
        store.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await?
    } else {
        first_get?
    };
    let decision = decide_upload_from_remote_bytes(
        remote.as_ref().map(|(bytes, _)| bytes.as_slice()),
        &snapshot.snapshot_id,
        status,
    );

    match decision {
        UploadDecision::Proceed => {
            let skills = SkillsZipUpload::SkipIfProvenUnchanged(status);
            put_snapshot_with(store, snapshot, skills, persist).await
        }
        UploadDecision::SkipUnchanged { remote_hash } => {
            let manifest_etag = remote.and_then(|(_, etag)| etag);
            persist_best_effort(
                persist,
                SyncRecord {
                    manifest_hash: remote_hash,
                    manifest_etag,
                    // Nothing was written: the skills.zip proof stays valid.
                    skills_zip_sha256: status.last_skills_zip_sha256.clone(),
                    skills_zip_etag: status.last_skills_zip_etag.clone(),
                },
            );
            Ok(serde_json::json!({ "status": "unchanged" }))
        }
        UploadDecision::RemoteChanged { device, created_at } => {
            Err(remote_changed_error(&device, &created_at))
        }
    }
}

/// PUT a built snapshot to the remote and persist the sync status.
///
/// Artifacts first, manifest last (best-effort consistency): if any PUT fails,
/// the manifest is not written and `persist` is not called, so no skills.zip
/// ETag is recorded for a failed upload.
///
/// After a skills.zip PUT, its ETag is read back with a HEAD and recorded
/// (with the archive's sha256) once the whole snapshot is uploaded. Known
/// limitation: another device writing skills.zip between that PUT and the HEAD
/// would make this device record the other archive's ETag (the same TOCTOU
/// window `upload_auto_with` documents for the manifest).
async fn put_snapshot_with<S, P>(
    store: &S,
    snapshot: LocalSnapshot,
    skills: SkillsZipUpload<'_>,
    persist: P,
) -> Result<Value, AppError>
where
    S: RemoteStore,
    P: FnOnce(SyncRecord) -> Result<(), AppError>,
{
    // `Some(etag)` when the remote provably holds this skills.zip already.
    let unchanged_skills_zip_etag = match skills {
        SkillsZipUpload::Always => None,
        SkillsZipUpload::SkipIfProvenUnchanged(status) => {
            remote_skills_zip_unchanged(store, &snapshot.skills_zip_sha256, status)
                .await
                .then(|| status.last_skills_zip_etag.clone())
        }
    };

    store
        .put(REMOTE_DB_SQL, snapshot.db_sql, "application/sql")
        .await?;
    let skills_zip_etag = match unchanged_skills_zip_etag {
        Some(etag) => {
            // Carry the proof forward: the remote still reports this ETag.
            log::debug!("[{}] skills.zip unchanged, not uploading it", store.label());
            etag
        }
        None => {
            store
                .put(REMOTE_SKILLS_ZIP, snapshot.skills_zip, "application/zip")
                .await?;
            match store.head_etag(REMOTE_SKILLS_ZIP).await {
                Ok(etag) => etag,
                Err(e) => {
                    log::debug!(
                        "[{}] Failed to fetch skills.zip ETag after upload: {e}",
                        store.label()
                    );
                    None
                }
            }
        }
    };
    store
        .put(REMOTE_MANIFEST, snapshot.manifest_bytes, "application/json")
        .await?;

    // Fetch etag (best-effort, don't fail the upload)
    let manifest_etag = match store.head_etag(REMOTE_MANIFEST).await {
        Ok(etag) => etag,
        Err(e) => {
            log::debug!("[{}] Failed to fetch ETag after upload: {e}", store.label());
            None
        }
    };

    persist_best_effort(
        persist,
        SyncRecord {
            manifest_hash: snapshot.manifest_hash,
            manifest_etag,
            skills_zip_sha256: Some(snapshot.skills_zip_sha256),
            skills_zip_etag,
        },
    );
    Ok(serde_json::json!({ "status": "uploaded" }))
}

/// HEAD the remote skills.zip and apply [`can_skip_skills_zip`]. No HEAD is
/// sent unless the status could prove anything (same local archive, recorded
/// ETag); a HEAD error means no skip.
async fn remote_skills_zip_unchanged<S: RemoteStore>(
    store: &S,
    local_sha: &str,
    status: &WebDavSyncStatus,
) -> bool {
    if status.last_skills_zip_sha256.as_deref() != Some(local_sha)
        || status.last_skills_zip_etag.is_none()
    {
        return false;
    }
    match store.head_etag(REMOTE_SKILLS_ZIP).await {
        Ok(remote_etag) => can_skip_skills_zip(local_sha, status, remote_etag.as_deref()),
        Err(e) => {
            log::debug!(
                "[{}] skills.zip HEAD failed, uploading it again: {e}",
                store.label()
            );
            false
        }
    }
}

// ─── Manifest handling ───────────────────────────────────────

/// Compute a deterministic snapshot identity from artifact hashes.
///
/// BTreeMap iteration order is sorted by key, ensuring stability.
pub(crate) fn compute_snapshot_id(artifacts: &BTreeMap<String, ArtifactMeta>) -> String {
    let parts: Vec<String> = artifacts
        .iter()
        .map(|(name, meta)| format!("{}:{}", name, meta.sha256))
        .collect();
    sha256_hex(parts.join("|").as_bytes())
}

pub(crate) fn effective_db_compat_version(
    manifest: &SyncManifest,
    layout: RemoteLayout,
) -> Option<u32> {
    manifest
        .db_compat_version
        .or_else(|| (layout == RemoteLayout::Legacy).then_some(LEGACY_DB_COMPAT_VERSION))
}

pub(crate) fn validate_manifest_compat(
    manifest: &SyncManifest,
    layout: RemoteLayout,
) -> Result<(), AppError> {
    if manifest.format != PROTOCOL_FORMAT {
        return Err(localized(
            "sync.manifest_format_incompatible",
            format!("远端 manifest 格式不兼容: {}", manifest.format),
            format!(
                "Remote manifest format is incompatible: {}",
                manifest.format
            ),
        ));
    }
    if manifest.version != PROTOCOL_VERSION {
        return Err(localized(
            "sync.manifest_version_incompatible",
            format!(
                "远端 manifest 协议版本不兼容: v{} (本地 v{PROTOCOL_VERSION})",
                manifest.version
            ),
            format!(
                "Remote manifest protocol version is incompatible: v{} (local v{PROTOCOL_VERSION})",
                manifest.version
            ),
        ));
    }
    let Some(db_compat_version) = effective_db_compat_version(manifest, layout) else {
        return Err(localized(
            "sync.manifest_db_version_missing",
            "远端 manifest 缺少数据库兼容版本",
            "Remote manifest is missing the database compatibility version.",
        ));
    };
    match layout {
        RemoteLayout::Current if db_compat_version != DB_COMPAT_VERSION => {
            return Err(localized(
                "sync.manifest_db_version_incompatible",
                format!(
                    "远端数据库快照版本不兼容: db-v{db_compat_version} (本地 db-v{DB_COMPAT_VERSION})"
                ),
                format!(
                    "Remote database snapshot version is incompatible: db-v{db_compat_version} (local db-v{DB_COMPAT_VERSION})"
                ),
            ));
        }
        RemoteLayout::Legacy if db_compat_version > DB_COMPAT_VERSION => {
            return Err(localized(
                "sync.manifest_db_version_incompatible",
                format!(
                    "远端数据库快照版本不兼容: db-v{db_compat_version} (本地最高支持 db-v{DB_COMPAT_VERSION})"
                ),
                format!(
                    "Remote database snapshot version is incompatible: db-v{db_compat_version} (local supports up to db-v{DB_COMPAT_VERSION})"
                ),
            ));
        }
        _ => {}
    }
    Ok(())
}

// ─── Artifact verification ───────────────────────────────────

pub(crate) fn validate_artifact_size_limit(artifact_name: &str, size: u64) -> Result<(), AppError> {
    if size > MAX_SYNC_ARTIFACT_BYTES {
        let max_mb = MAX_SYNC_ARTIFACT_BYTES / 1024 / 1024;
        return Err(localized(
            "sync.artifact_too_large",
            format!("artifact {artifact_name} 超过下载上限（{} MB）", max_mb),
            format!(
                "Artifact {artifact_name} exceeds download limit ({} MB)",
                max_mb
            ),
        ));
    }
    Ok(())
}

/// Verify that downloaded artifact bytes match the expected size and SHA-256 hash.
pub(crate) fn verify_artifact(
    bytes: &[u8],
    artifact_name: &str,
    meta: &ArtifactMeta,
) -> Result<(), AppError> {
    // Quick size check before expensive hash
    if bytes.len() as u64 != meta.size {
        return Err(localized(
            "sync.artifact_size_mismatch",
            format!(
                "artifact {artifact_name} 大小不匹配 (expected: {}, got: {})",
                meta.size,
                bytes.len(),
            ),
            format!(
                "Artifact {artifact_name} size mismatch (expected: {}, got: {})",
                meta.size,
                bytes.len(),
            ),
        ));
    }

    let actual_hash = sha256_hex(bytes);
    if actual_hash != meta.sha256 {
        return Err(localized(
            "sync.artifact_hash_mismatch",
            format!(
                "artifact {artifact_name} SHA256 校验失败 (expected: {}..., got: {}...)",
                meta.sha256.get(..8).unwrap_or(&meta.sha256),
                actual_hash.get(..8).unwrap_or(&actual_hash),
            ),
            format!(
                "Artifact {artifact_name} SHA256 verification failed (expected: {}..., got: {}...)",
                meta.sha256.get(..8).unwrap_or(&meta.sha256),
                actual_hash.get(..8).unwrap_or(&actual_hash),
            ),
        ));
    }
    Ok(())
}

// ─── Snapshot application ────────────────────────────────────

pub(crate) fn apply_snapshot(
    db: &crate::database::Database,
    db_sql: &[u8],
    skills_zip: &[u8],
) -> Result<(), AppError> {
    let sql_str = std::str::from_utf8(db_sql).map_err(|e| {
        localized(
            "sync.sql_not_utf8",
            format!("SQL 非 UTF-8: {e}"),
            format!("SQL is not valid UTF-8: {e}"),
        )
    })?;
    let ssot = crate::services::skill::SkillService::get_ssot_dir().map_err(|e| {
        localized(
            "webdav.sync.skills_ssot_dir_failed",
            format!("获取 Skills SSOT 目录失败: {e}"),
            format!("Failed to resolve Skills SSOT directory: {e}"),
        )
    })?;
    // Skills managed by the local DB *before* the import: only these may be removed from the
    // SSOT. Unmanaged entries (e.g. installed by other tools into ~/.agents/skills) and hidden
    // entries are preserved unless the archive brings an entry with the same name.
    let managed: HashSet<String> = db
        .get_all_installed_skills()?
        .values()
        .map(|skill| skill.directory.to_lowercase())
        .collect();

    // Swap skills in first (rename on the same filesystem), then import the database;
    // roll the swap back on DB failure.
    let swap = restore_skills_zip_into(&ssot, skills_zip, &managed)?;

    if let Err(db_err) = db.import_sql_string_for_sync(sql_str) {
        if let Err(rollback_err) = swap.rollback() {
            return Err(localized(
                "sync.db_import_and_rollback_failed",
                format!("导入数据库失败: {db_err}; 同时回滚 Skills 失败: {rollback_err}"),
                format!(
                    "Database import failed: {db_err}; skills rollback also failed: {rollback_err}"
                ),
            ));
        }
        return Err(db_err);
    }

    swap.commit();
    Ok(())
}

// ─── Utilities ───────────────────────────────────────────────

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub(crate) fn detect_system_device_name() -> Option<String> {
    let env_name = ["CC_SWITCH_DEVICE_NAME", "COMPUTERNAME", "HOSTNAME"]
        .iter()
        .filter_map(|key| std::env::var(key).ok())
        .find_map(|value| normalize_device_name(&value));

    if env_name.is_some() {
        return env_name;
    }

    let output = Command::new("hostname").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let hostname = String::from_utf8(output.stdout).ok()?;
    normalize_device_name(&hostname)
}

pub(crate) fn normalize_device_name(raw: &str) -> Option<String> {
    let compact = raw
        .chars()
        .fold(String::with_capacity(raw.len()), |mut acc, ch| {
            if ch.is_whitespace() {
                acc.push(' ');
            } else if !ch.is_control() {
                acc.push(ch);
            }
            acc
        });
    let normalized = compact.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }

    let limited = trimmed
        .chars()
        .take(MAX_DEVICE_NAME_LEN)
        .collect::<String>();
    if limited.is_empty() {
        None
    } else {
        Some(limited)
    }
}

// ─── Sync status persistence ─────────────────────────────────

pub(crate) fn persist_sync_success_best_effort<S, F>(
    settings: &mut S,
    record: SyncRecord,
    persist_fn: F,
) -> bool
where
    F: FnOnce(&mut S, SyncRecord) -> Result<(), AppError>,
{
    persist_best_effort(|record| persist_fn(settings, record), record)
}

/// Run `persist`, logging (not returning) a failure: the sync itself already
/// succeeded, so a failed status write must not turn it into an error.
fn persist_best_effort<P>(persist: P, record: SyncRecord) -> bool
where
    P: FnOnce(SyncRecord) -> Result<(), AppError>,
{
    match persist(record) {
        Ok(()) => true,
        Err(err) => {
            log::warn!("[Sync] Persist sync status failed, keep operation success: {err}");
            false
        }
    }
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn sync_mutex_is_shared_across_transports() {
        let webdav = crate::services::webdav_sync::sync_mutex();
        let s3 = crate::services::s3_sync::sync_mutex();
        assert!(
            std::ptr::eq(webdav, s3),
            "WebDAV and S3 must share one sync lock"
        );
        assert!(std::ptr::eq(webdav, sync_mutex()));
    }

    #[tokio::test]
    #[serial]
    async fn shared_lock_serializes_webdav_and_s3_operations() {
        let guard = crate::services::webdav_sync::sync_mutex().lock().await;
        let completed = Arc::new(AtomicBool::new(false));
        let completed_bg = Arc::clone(&completed);

        let s3_operation = tokio::spawn(async move {
            crate::services::s3_sync::run_with_sync_lock(async move {
                completed_bg.store(true, Ordering::SeqCst);
                Ok::<(), AppError>(())
            })
            .await
        });

        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(
            !completed.load(Ordering::SeqCst),
            "S3 operation must wait while the WebDAV lock is held"
        );

        drop(guard);
        tokio::time::timeout(Duration::from_secs(1), s3_operation)
            .await
            .expect("S3 operation should complete after the lock is released")
            .expect("S3 operation task should not panic")
            .expect("S3 operation should succeed");

        assert!(completed.load(Ordering::SeqCst));
    }

    fn artifact(sha256: &str, size: u64) -> ArtifactMeta {
        ArtifactMeta {
            sha256: sha256.to_string(),
            size,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_blocking_executes_on_a_different_thread() {
        let caller = std::thread::current().id();
        let inner = run_blocking(|| Ok(std::thread::current().id()))
            .await
            .expect("blocking task should succeed");
        assert_ne!(caller, inner, "closure must not run on the caller thread");
    }

    #[tokio::test]
    async fn run_blocking_propagates_closure_errors() {
        let err = run_blocking(|| Err::<(), AppError>(AppError::Config("boom".to_string())))
            .await
            .expect_err("closure error should propagate");
        assert!(err.to_string().contains("boom"), "unexpected error: {err}");
    }

    #[tokio::test]
    async fn run_blocking_maps_panics_to_error() {
        let err = run_blocking(|| -> Result<(), AppError> { panic!("snapshot exploded") })
            .await
            .expect_err("panic should be mapped to an error");
        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "sync.blocking_task_failed",
                    ..
                }
            ),
            "unexpected error: {err:?}"
        );
    }

    fn status_with_remote_hash(hash: Option<&str>) -> WebDavSyncStatus {
        WebDavSyncStatus {
            last_remote_manifest_hash: hash.map(str::to_string),
            ..WebDavSyncStatus::default()
        }
    }

    fn remote_manifest(snapshot_id: &str) -> (SyncManifest, Vec<u8>) {
        let mut manifest =
            manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, Some(DB_COMPAT_VERSION));
        manifest.snapshot_id = snapshot_id.to_string();
        manifest.device_name = "Other Laptop".to_string();
        manifest.created_at = "2026-03-01T08:00:00Z".to_string();
        let bytes = serde_json::to_vec_pretty(&manifest).expect("serialize manifest");
        (manifest, bytes)
    }

    #[test]
    fn decide_upload_proceeds_without_remote() {
        let status = status_with_remote_hash(None);
        assert_eq!(
            decide_upload(None, "local-snap", &status),
            UploadDecision::Proceed
        );
        assert_eq!(
            decide_upload_from_remote_bytes(None, "local-snap", &status),
            UploadDecision::Proceed
        );
    }

    #[test]
    fn decide_upload_skips_when_snapshot_matches() {
        let (manifest, bytes) = remote_manifest("same-snap");
        // Even with no recorded hash (e.g. another device uploaded identical content),
        // a matching snapshot is skipped, and the remote hash is reported for persisting.
        let status = status_with_remote_hash(None);
        assert_eq!(
            decide_upload(Some((&manifest, &bytes)), "same-snap", &status),
            UploadDecision::SkipUnchanged {
                remote_hash: sha256_hex(&bytes)
            }
        );
    }

    #[test]
    fn decide_upload_proceeds_when_remote_hash_matches_status() {
        let (manifest, bytes) = remote_manifest("old-snap");
        let status = status_with_remote_hash(Some(&sha256_hex(&bytes)));
        assert_eq!(
            decide_upload(Some((&manifest, &bytes)), "new-snap", &status),
            UploadDecision::Proceed
        );
    }

    #[test]
    fn decide_upload_blocks_on_unknown_remote() {
        let (manifest, bytes) = remote_manifest("their-snap");

        // No recorded hash + differing remote → blocked.
        let never_synced = status_with_remote_hash(None);
        assert_eq!(
            decide_upload(Some((&manifest, &bytes)), "my-snap", &never_synced),
            UploadDecision::RemoteChanged {
                device: "Other Laptop".to_string(),
                created_at: "2026-03-01T08:00:00Z".to_string(),
            }
        );

        // Recorded hash of an older remote → blocked as well.
        let stale = status_with_remote_hash(Some("0123456789abcdef"));
        assert!(matches!(
            decide_upload(Some((&manifest, &bytes)), "my-snap", &stale),
            UploadDecision::RemoteChanged { .. }
        ));
    }

    #[test]
    fn decide_upload_blocks_on_unparseable_remote_manifest() {
        let garbage = b"<html>not a manifest</html>";
        // Even if the status somehow recorded this hash, garbage is never overwritten.
        let status = status_with_remote_hash(Some(&sha256_hex(garbage)));
        assert!(matches!(
            decide_upload_from_remote_bytes(Some(garbage), "my-snap", &status),
            UploadDecision::RemoteChanged { .. }
        ));
    }

    #[test]
    fn decide_upload_from_remote_bytes_parses_valid_manifest() {
        let (_, bytes) = remote_manifest("same-snap");
        assert_eq!(
            decide_upload_from_remote_bytes(
                Some(&bytes),
                "same-snap",
                &status_with_remote_hash(None)
            ),
            UploadDecision::SkipUnchanged {
                remote_hash: sha256_hex(&bytes)
            }
        );
    }

    #[test]
    fn remote_changed_error_names_device_and_time() {
        let err = remote_changed_error("Other Laptop", "2026-03-01T08:00:00Z");
        let text = err.to_string();
        assert!(text.contains("Other Laptop"), "unexpected error: {text}");
        assert!(
            text.contains("2026-03-01T08:00:00Z"),
            "unexpected error: {text}"
        );
        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "sync.remote_changed",
                    ..
                }
            ),
            "unexpected error: {err:?}"
        );
    }

    #[test]
    fn snapshot_id_is_stable() {
        let mut artifacts = BTreeMap::new();
        artifacts.insert("db.sql".to_string(), artifact("abc123", 100));
        artifacts.insert("skills.zip".to_string(), artifact("def456", 200));

        let id1 = compute_snapshot_id(&artifacts);
        let id2 = compute_snapshot_id(&artifacts);
        assert_eq!(id1, id2);
    }

    #[test]
    fn snapshot_id_changes_with_artifacts() {
        let mut a1 = BTreeMap::new();
        a1.insert("db.sql".to_string(), artifact("hash-a", 1));

        let mut a2 = BTreeMap::new();
        a2.insert("db.sql".to_string(), artifact("hash-b", 1));

        assert_ne!(compute_snapshot_id(&a1), compute_snapshot_id(&a2));
    }

    #[test]
    fn sha256_hex_is_correct() {
        let hash = sha256_hex(b"hello");
        assert_eq!(
            hash,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    fn record(hash: &str, etag: Option<&str>) -> SyncRecord {
        SyncRecord::downloaded(hash.to_string(), etag.map(str::to_string))
    }

    #[test]
    fn persist_best_effort_returns_true_on_success() {
        let mut dummy = ();
        let ok = persist_sync_success_best_effort(
            &mut dummy,
            record("hash", Some("etag")),
            |_settings, _record| Ok(()),
        );
        assert!(ok);
    }

    #[test]
    fn persist_best_effort_returns_false_on_error() {
        let mut dummy = ();
        let ok = persist_sync_success_best_effort(&mut dummy, record("hash", None), |_s, _r| {
            Err(AppError::Config("boom".to_string()))
        });
        assert!(!ok);
    }

    #[test]
    fn sync_record_into_status_sets_hashes_and_clears_error() {
        let status = record("hash-1", Some("\"etag-1\"")).into_status(42);
        assert_eq!(status.last_sync_at, Some(42));
        assert_eq!(status.last_error, None);
        assert_eq!(status.last_error_source, None);
        assert_eq!(status.last_local_manifest_hash.as_deref(), Some("hash-1"));
        assert_eq!(status.last_remote_manifest_hash.as_deref(), Some("hash-1"));
        assert_eq!(status.last_remote_etag.as_deref(), Some("\"etag-1\""));
    }

    // ─── Shared upload orchestration (MemoryStore) ───────────

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum StoreOp {
        Prepare,
        Get,
        Put,
        Head,
    }

    /// In-memory [`RemoteStore`]: objects with a per-write ETag, a request log
    /// and per-(operation, name) failure injection.
    ///
    /// By default it behaves like S3 (no directories). [`MemoryStore::webdav`]
    /// simulates collections: `prepare` creates them, and until then every GET
    /// fails, like WebDAV servers that answer GET below a missing collection
    /// with an error.
    #[derive(Default)]
    struct MemoryStore {
        objects: std::sync::Mutex<std::collections::HashMap<String, (Vec<u8>, String)>>,
        failing: std::sync::Mutex<HashSet<(StoreOp, String)>>,
        requests: std::sync::Mutex<Vec<(StoreOp, String)>>,
        writes: std::sync::atomic::AtomicUsize,
        has_directories: bool,
        directories_exist: AtomicBool,
    }

    impl MemoryStore {
        fn webdav(directories_exist: bool) -> Self {
            Self {
                has_directories: true,
                directories_exist: AtomicBool::new(directories_exist),
                ..Self::default()
            }
        }

        fn fail(&self, op: StoreOp, name: &str) {
            self.failing.lock().unwrap().insert((op, name.to_string()));
        }

        fn record_request(&self, op: StoreOp, name: &str) -> Result<(), AppError> {
            self.requests.lock().unwrap().push((op, name.to_string()));
            if self
                .failing
                .lock()
                .unwrap()
                .contains(&(op, name.to_string()))
            {
                return Err(AppError::Message(format!(
                    "injected {op:?} failure: {name}"
                )));
            }
            Ok(())
        }

        fn object(&self, name: &str) -> Option<Vec<u8>> {
            self.objects
                .lock()
                .unwrap()
                .get(name)
                .map(|(bytes, _)| bytes.clone())
        }

        fn take_requests(&self) -> Vec<(StoreOp, String)> {
            std::mem::take(&mut *self.requests.lock().unwrap())
        }
    }

    impl RemoteStore for MemoryStore {
        fn label(&self) -> &'static str {
            "Memory"
        }

        fn has_directories(&self) -> bool {
            self.has_directories
        }

        async fn prepare(&self) -> Result<(), AppError> {
            self.record_request(StoreOp::Prepare, "")?;
            self.directories_exist.store(true, Ordering::SeqCst);
            Ok(())
        }

        async fn get(
            &self,
            name: &str,
            max_bytes: usize,
        ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
            self.record_request(StoreOp::Get, name)?;
            if self.has_directories && !self.directories_exist.load(Ordering::SeqCst) {
                return Err(AppError::Message(format!("409 Conflict: GET {name}")));
            }
            let objects = self.objects.lock().unwrap();
            let Some((bytes, etag)) = objects.get(name) else {
                return Ok(None);
            };
            assert!(bytes.len() <= max_bytes, "{name} exceeds max_bytes");
            Ok(Some((bytes.clone(), Some(etag.clone()))))
        }

        async fn put(
            &self,
            name: &str,
            bytes: Vec<u8>,
            _content_type: &str,
        ) -> Result<(), AppError> {
            self.record_request(StoreOp::Put, name)?;
            // Every write gets a fresh ETag, like servers that derive it from mtime.
            let version = self
                .writes
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                + 1;
            self.objects
                .lock()
                .unwrap()
                .insert(name.to_string(), (bytes, format!("\"v{version}\"")));
            Ok(())
        }

        async fn head_etag(&self, name: &str) -> Result<Option<String>, AppError> {
            self.record_request(StoreOp::Head, name)?;
            Ok(self
                .objects
                .lock()
                .unwrap()
                .get(name)
                .map(|(_, etag)| etag.clone()))
        }
    }

    fn snapshot(db_sql: &str, skills_zip: &str, device: &str) -> LocalSnapshot {
        assemble_snapshot(
            db_sql.as_bytes().to_vec(),
            skills_zip.as_bytes().to_vec(),
            device,
        )
        .expect("assemble snapshot")
    }

    /// Run `upload_with` and return the status its persist closure recorded.
    async fn manual_upload(store: &MemoryStore, snap: LocalSnapshot) -> WebDavSyncStatus {
        let mut persisted = None;
        let result = upload_with(store, async { Ok(snap) }, |record| {
            persisted = Some(record);
            Ok(())
        })
        .await
        .expect("manual upload");
        assert_eq!(result["status"], "uploaded");
        persisted
            .expect("manual upload must persist")
            .into_status(0)
    }

    /// Run `upload_auto_with`; returns the result and the record it persisted.
    async fn auto_upload(
        store: &MemoryStore,
        snap: LocalSnapshot,
        status: &WebDavSyncStatus,
    ) -> (Result<Value, AppError>, Option<SyncRecord>) {
        let mut persisted = None;
        let result = upload_auto_with(store, async { Ok(snap) }, status, |record| {
            persisted = Some(record);
            Ok(())
        })
        .await;
        (result, persisted)
    }

    fn puts(requests: &[(StoreOp, String)]) -> Vec<&str> {
        requests
            .iter()
            .filter(|(op, _)| *op == StoreOp::Put)
            .map(|(_, name)| name.as_str())
            .collect()
    }

    #[test]
    fn assemble_snapshot_hashes_artifacts_into_manifest() {
        let snap = snapshot("sql", "zip", "This Laptop");
        let manifest: SyncManifest =
            serde_json::from_slice(&snap.manifest_bytes).expect("parse manifest");
        assert_eq!(manifest.device_name, "This Laptop");
        assert_eq!(manifest.snapshot_id, snap.snapshot_id);
        assert_eq!(manifest.artifacts[REMOTE_DB_SQL].sha256, sha256_hex(b"sql"));
        assert_eq!(manifest.artifacts[REMOTE_SKILLS_ZIP].size, 3);
        assert_eq!(snap.manifest_hash, sha256_hex(&snap.manifest_bytes));
        // The snapshot id depends on the artifacts only, not on device or time.
        assert_eq!(
            snapshot("sql", "zip", "Other Laptop").snapshot_id,
            snap.snapshot_id
        );
    }

    #[tokio::test]
    async fn memory_store_manual_upload_prepares_then_puts_manifest_last() {
        let store = MemoryStore::default();
        let snap = snapshot("sql-1", "zip-1", "This Laptop");
        let manifest_bytes = snap.manifest_bytes.clone();
        let status = manual_upload(&store, snap).await;

        assert_eq!(
            store.take_requests(),
            vec![
                (StoreOp::Prepare, String::new()),
                (StoreOp::Put, REMOTE_DB_SQL.to_string()),
                (StoreOp::Put, REMOTE_SKILLS_ZIP.to_string()),
                (StoreOp::Head, REMOTE_SKILLS_ZIP.to_string()),
                (StoreOp::Put, REMOTE_MANIFEST.to_string()),
                (StoreOp::Head, REMOTE_MANIFEST.to_string()),
            ]
        );
        assert_eq!(store.object(REMOTE_MANIFEST), Some(manifest_bytes.clone()));
        assert_eq!(
            status.last_remote_manifest_hash,
            Some(sha256_hex(&manifest_bytes))
        );
        assert_eq!(status.last_remote_etag.as_deref(), Some("\"v3\""));
        // The skills.zip proof: its sha and the ETag read back after the PUT.
        assert_eq!(status.last_skills_zip_sha256, Some(sha256_hex(b"zip-1")));
        assert_eq!(status.last_skills_zip_etag.as_deref(), Some("\"v2\""));
    }

    #[tokio::test]
    async fn manual_upload_always_puts_skills_zip() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql-1", "zip", "This Laptop")).await;
        assert!(status.last_skills_zip_etag.is_some());
        store.take_requests();

        manual_upload(&store, snapshot("sql-2", "zip", "This Laptop")).await;

        let requests = store.take_requests();
        assert_eq!(
            puts(&requests),
            vec![REMOTE_DB_SQL, REMOTE_SKILLS_ZIP, REMOTE_MANIFEST],
            "manual uploads send everything: {requests:?}"
        );
    }

    #[tokio::test]
    async fn memory_store_upload_auto_unchanged_persists_hash() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql", "zip", "This Laptop")).await;
        let remote_manifest = store.object(REMOTE_MANIFEST).expect("manifest uploaded");
        store.take_requests();

        // Same artifacts, rebuilt later (new created_at, so new manifest bytes).
        let rebuilt = snapshot("sql", "zip", "This Laptop");
        let (result, persisted) = auto_upload(&store, rebuilt, &status).await;

        assert_eq!(result.expect("unchanged upload")["status"], "unchanged");
        assert!(puts(&store.take_requests()).is_empty(), "nothing is PUT");
        let persisted = persisted.expect("the unchanged path must persist");
        assert_eq!(persisted.manifest_hash, sha256_hex(&remote_manifest));
        assert_eq!(persisted.manifest_etag.as_deref(), Some("\"v3\""));
        assert_eq!(store.object(REMOTE_MANIFEST), Some(remote_manifest));
    }

    #[tokio::test]
    async fn memory_store_upload_auto_blocks_on_remote_change() {
        let store = MemoryStore::default();
        let this_device = manual_upload(&store, snapshot("sql-a", "zip", "This Laptop")).await;
        // Another device uploads its own snapshot over it.
        let other = snapshot("sql-b", "zip", "Other Laptop");
        let other_manifest = other.manifest_bytes.clone();
        manual_upload(&store, other).await;
        store.take_requests();

        let (result, persisted) = auto_upload(
            &store,
            snapshot("sql-a2", "zip", "This Laptop"),
            &this_device,
        )
        .await;

        let err = result.expect_err("a remote changed by another device blocks auto upload");
        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "sync.remote_changed",
                    ..
                }
            ),
            "unexpected error: {err:?}"
        );
        assert!(err.to_string().contains("Other Laptop"), "{err}");
        assert!(puts(&store.take_requests()).is_empty(), "nothing is PUT");
        assert!(persisted.is_none(), "a blocked upload persists nothing");
        assert_eq!(store.object(REMOTE_MANIFEST), Some(other_manifest));
    }

    #[tokio::test]
    async fn memory_store_upload_auto_proceeds_after_recorded_hash() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql-1", "zip", "This Laptop")).await;
        store.take_requests();

        let next = snapshot("sql-2", "zip-2", "This Laptop");
        let next_manifest = next.manifest_bytes.clone();
        let next_hash = next.manifest_hash.clone();
        let (result, persisted) = auto_upload(&store, next, &status).await;

        assert_eq!(result.expect("auto upload")["status"], "uploaded");
        let requests = store.take_requests();
        assert_eq!(
            requests.first(),
            Some(&(StoreOp::Get, REMOTE_MANIFEST.to_string())),
            "the manifest is fetched before anything is written: {requests:?}"
        );
        assert_eq!(
            puts(&requests),
            vec![REMOTE_DB_SQL, REMOTE_SKILLS_ZIP, REMOTE_MANIFEST]
        );
        assert_eq!(store.object(REMOTE_MANIFEST), Some(next_manifest));
        assert_eq!(store.object(REMOTE_DB_SQL), Some(b"sql-2".to_vec()));
        let persisted = persisted.expect("a completed upload persists");
        assert_eq!(persisted.manifest_hash, next_hash);
    }

    #[tokio::test]
    async fn memory_store_failed_put_keeps_manifest_and_status() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql-1", "zip-1", "This Laptop")).await;
        let old_manifest = store.object(REMOTE_MANIFEST);
        store.fail(StoreOp::Put, REMOTE_SKILLS_ZIP);
        store.take_requests();

        let (result, persisted) =
            auto_upload(&store, snapshot("sql-2", "zip-2", "This Laptop"), &status).await;

        assert!(result.is_err(), "a failed PUT fails the upload");
        let requests = store.take_requests();
        assert!(
            !puts(&requests).contains(&REMOTE_MANIFEST),
            "the manifest must not be written after a failed artifact PUT: {requests:?}"
        );
        assert_eq!(store.object(REMOTE_MANIFEST), old_manifest);
        assert!(persisted.is_none(), "a failed upload persists nothing");
    }

    // ─── Fewer auto-upload round trips (SYNC-26) ─────────────

    fn proof(sha: Option<&str>, etag: Option<&str>) -> WebDavSyncStatus {
        WebDavSyncStatus {
            last_skills_zip_sha256: sha.map(str::to_string),
            last_skills_zip_etag: etag.map(str::to_string),
            ..WebDavSyncStatus::default()
        }
    }

    #[test]
    fn can_skip_skills_zip_truth_table() {
        let recorded = proof(Some("sha-1"), Some("\"e1\""));
        // Same archive, remote still reports the recorded ETag.
        assert!(can_skip_skills_zip("sha-1", &recorded, Some("\"e1\"")));
        // Remote ETag differs (e.g. another device's partial upload replaced it).
        assert!(!can_skip_skills_zip("sha-1", &recorded, Some("\"e2\"")));
        // Remote ETag absent, or the HEAD failed (callers pass None).
        assert!(!can_skip_skills_zip("sha-1", &recorded, None));
        // Local archive changed.
        assert!(!can_skip_skills_zip("sha-2", &recorded, Some("\"e1\"")));
        // Nothing recorded, or no ETag recorded.
        assert!(!can_skip_skills_zip(
            "sha-1",
            &proof(None, None),
            Some("\"e1\"")
        ));
        assert!(!can_skip_skills_zip(
            "sha-1",
            &proof(Some("sha-1"), None),
            Some("\"e1\"")
        ));
        assert!(!can_skip_skills_zip(
            "sha-1",
            &proof(None, Some("\"e1\"")),
            Some("\"e1\"")
        ));
    }

    #[test]
    fn status_without_skills_zip_fields_deserializes() {
        // A status written by an older build.
        let old: WebDavSyncStatus = serde_json::from_value(serde_json::json!({
            "lastSyncAt": 1,
            "lastRemoteEtag": "\"m1\"",
            "lastLocalManifestHash": "h",
            "lastRemoteManifestHash": "h",
        }))
        .expect("old status deserializes");
        assert_eq!(old.last_remote_manifest_hash.as_deref(), Some("h"));
        assert_eq!(old.last_skills_zip_sha256, None);
        assert_eq!(old.last_skills_zip_etag, None);
        let value = serde_json::to_value(&old).expect("serialize");
        assert!(value.get("lastSkillsZipSha256").is_none(), "{value}");
        assert!(value.get("lastSkillsZipEtag").is_none(), "{value}");

        // A status with the new fields round-trips.
        let status = WebDavSyncStatus {
            last_skills_zip_sha256: Some("sha-1".to_string()),
            last_skills_zip_etag: Some("\"e1\"".to_string()),
            ..old
        };
        let value = serde_json::to_value(&status).expect("serialize");
        assert_eq!(value["lastSkillsZipSha256"], "sha-1");
        assert_eq!(value["lastSkillsZipEtag"], "\"e1\"");
        let back: WebDavSyncStatus = serde_json::from_value(value).expect("deserialize");
        assert_eq!(back.last_skills_zip_sha256.as_deref(), Some("sha-1"));
        assert_eq!(back.last_skills_zip_etag.as_deref(), Some("\"e1\""));
    }

    #[test]
    fn download_record_clears_skills_zip_fields() {
        let status =
            SyncRecord::downloaded("h".to_string(), Some("\"m\"".to_string())).into_status(7);
        assert_eq!(status.last_remote_manifest_hash.as_deref(), Some("h"));
        assert_eq!(status.last_skills_zip_sha256, None);
        assert_eq!(status.last_skills_zip_etag, None);
    }

    #[test]
    fn needs_directory_check_only_when_manifest_not_found() {
        assert!(!needs_directory_check(&Ok(Some(()))));
        assert!(needs_directory_check(&Ok(None::<()>)));
        assert!(needs_directory_check(&Err::<Option<()>, _>(
            AppError::Message("409".to_string())
        )));
    }

    #[tokio::test]
    async fn directory_check_skipped_when_manifest_found() {
        let store = MemoryStore::webdav(false);
        let status = manual_upload(&store, snapshot("sql-1", "zip", "This Laptop")).await;
        store.take_requests();

        let (result, _) =
            auto_upload(&store, snapshot("sql-2", "zip", "This Laptop"), &status).await;

        assert_eq!(result.expect("auto upload")["status"], "uploaded");
        let requests = store.take_requests();
        assert!(
            !requests.iter().any(|(op, _)| *op == StoreOp::Prepare),
            "a found manifest proves the directories exist: {requests:?}"
        );
        // Steady state with unchanged skills: 5 requests, no archive transfer.
        assert_eq!(
            requests,
            vec![
                (StoreOp::Get, REMOTE_MANIFEST.to_string()),
                (StoreOp::Head, REMOTE_SKILLS_ZIP.to_string()),
                (StoreOp::Put, REMOTE_DB_SQL.to_string()),
                (StoreOp::Put, REMOTE_MANIFEST.to_string()),
                (StoreOp::Head, REMOTE_MANIFEST.to_string()),
            ]
        );
    }

    #[tokio::test]
    async fn directory_check_runs_on_missing_or_failed_manifest() {
        // Directories exist but no manifest yet (404): check, then GET again.
        let store = MemoryStore::webdav(true);
        let (result, _) = auto_upload(
            &store,
            snapshot("sql", "zip", "This Laptop"),
            &WebDavSyncStatus::default(),
        )
        .await;
        assert_eq!(result.expect("first auto upload")["status"], "uploaded");
        let requests = store.take_requests();
        assert_eq!(
            requests[..3],
            [
                (StoreOp::Get, REMOTE_MANIFEST.to_string()),
                (StoreOp::Prepare, String::new()),
                (StoreOp::Get, REMOTE_MANIFEST.to_string()),
            ]
        );

        // Missing collection: the GET fails, the check creates it, the second
        // GET's answer is used.
        let store = MemoryStore::webdav(false);
        let (result, _) = auto_upload(
            &store,
            snapshot("sql", "zip", "This Laptop"),
            &WebDavSyncStatus::default(),
        )
        .await;
        assert_eq!(
            result.expect("auto upload after check")["status"],
            "uploaded"
        );
        let requests = store.take_requests();
        assert_eq!(
            requests[..3],
            [
                (StoreOp::Get, REMOTE_MANIFEST.to_string()),
                (StoreOp::Prepare, String::new()),
                (StoreOp::Get, REMOTE_MANIFEST.to_string()),
            ]
        );
        assert_eq!(
            puts(&requests),
            vec![REMOTE_DB_SQL, REMOTE_SKILLS_ZIP, REMOTE_MANIFEST]
        );

        // The GET still fails after the check: its error is returned, nothing is PUT.
        let store = MemoryStore::webdav(true);
        store.fail(StoreOp::Get, REMOTE_MANIFEST);
        let (result, persisted) = auto_upload(
            &store,
            snapshot("sql", "zip", "This Laptop"),
            &WebDavSyncStatus::default(),
        )
        .await;
        let err = result.expect_err("a failing manifest GET fails the upload");
        assert!(err.to_string().contains("injected Get failure"), "{err}");
        let requests = store.take_requests();
        assert_eq!(
            requests
                .iter()
                .filter(|(op, _)| *op == StoreOp::Prepare)
                .count(),
            1
        );
        assert!(puts(&requests).is_empty(), "{requests:?}");
        assert!(persisted.is_none());

        // A failing directory check is returned as well.
        let store = MemoryStore::webdav(false);
        store.fail(StoreOp::Prepare, "");
        let (result, _) = auto_upload(
            &store,
            snapshot("sql", "zip", "This Laptop"),
            &WebDavSyncStatus::default(),
        )
        .await;
        let err = result.expect_err("a failing directory check fails the upload");
        assert!(
            err.to_string().contains("injected Prepare failure"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn store_without_directories_never_prepares_on_auto_upload() {
        let store = MemoryStore::default();
        let (result, _) = auto_upload(
            &store,
            snapshot("sql", "zip", "This Laptop"),
            &WebDavSyncStatus::default(),
        )
        .await;
        assert_eq!(result.expect("auto upload")["status"], "uploaded");
        let requests = store.take_requests();
        assert_eq!(
            requests.first(),
            Some(&(StoreOp::Get, REMOTE_MANIFEST.to_string()))
        );
        assert_eq!(
            requests
                .iter()
                .filter(|(op, _)| matches!(op, StoreOp::Prepare | StoreOp::Get))
                .count(),
            1,
            "a single manifest GET and no directory check: {requests:?}"
        );
    }

    #[tokio::test]
    async fn unchanged_skills_zip_is_not_put() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql-1", "zip", "This Laptop")).await;
        let remote_zip_etag = status.last_skills_zip_etag.clone();
        assert!(remote_zip_etag.is_some());
        store.take_requests();

        let (result, persisted) =
            auto_upload(&store, snapshot("sql-2", "zip", "This Laptop"), &status).await;

        assert_eq!(result.expect("auto upload")["status"], "uploaded");
        let requests = store.take_requests();
        assert_eq!(
            puts(&requests),
            vec![REMOTE_DB_SQL, REMOTE_MANIFEST],
            "db.sql and the manifest are always PUT, the manifest last: {requests:?}"
        );
        assert_eq!(store.object(REMOTE_DB_SQL), Some(b"sql-2".to_vec()));
        assert_eq!(store.object(REMOTE_SKILLS_ZIP), Some(b"zip".to_vec()));
        // The proof is carried forward, so the next upload can skip again.
        let persisted = persisted
            .expect("a completed upload persists")
            .into_status(0);
        assert_eq!(persisted.last_skills_zip_sha256, Some(sha256_hex(b"zip")));
        assert_eq!(persisted.last_skills_zip_etag, remote_zip_etag);

        let (result, _) =
            auto_upload(&store, snapshot("sql-3", "zip", "This Laptop"), &persisted).await;
        assert_eq!(result.expect("next auto upload")["status"], "uploaded");
        assert_eq!(
            puts(&store.take_requests()),
            vec![REMOTE_DB_SQL, REMOTE_MANIFEST]
        );
    }

    #[tokio::test]
    async fn skills_zip_put_when_remote_etag_changed() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql-1", "zip-a", "This Laptop")).await;
        // Another device replaced skills.zip and failed before writing its
        // manifest: the remote manifest is still this device's own.
        store
            .put(REMOTE_SKILLS_ZIP, b"zip-b".to_vec(), "application/zip")
            .await
            .expect("other device PUT");
        store.take_requests();

        let (result, persisted) =
            auto_upload(&store, snapshot("sql-2", "zip-a", "This Laptop"), &status).await;

        assert_eq!(result.expect("auto upload")["status"], "uploaded");
        let requests = store.take_requests();
        assert_eq!(
            puts(&requests),
            vec![REMOTE_DB_SQL, REMOTE_SKILLS_ZIP, REMOTE_MANIFEST],
            "a changed remote ETag forces the PUT: {requests:?}"
        );
        assert_eq!(store.object(REMOTE_SKILLS_ZIP), Some(b"zip-a".to_vec()));
        let persisted = persisted.expect("a completed upload persists");
        assert_ne!(persisted.skills_zip_etag, status.last_skills_zip_etag);
        assert_eq!(
            persisted.skills_zip_etag,
            store
                .head_etag(REMOTE_SKILLS_ZIP)
                .await
                .expect("head skills.zip")
        );
    }

    #[tokio::test]
    async fn skills_zip_put_when_head_fails_or_archive_changed() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql-1", "zip-a", "This Laptop")).await;

        // HEAD fails: no skip.
        store.fail(StoreOp::Head, REMOTE_SKILLS_ZIP);
        store.take_requests();
        let (result, persisted) =
            auto_upload(&store, snapshot("sql-2", "zip-a", "This Laptop"), &status).await;
        assert_eq!(result.expect("auto upload")["status"], "uploaded");
        assert!(puts(&store.take_requests()).contains(&REMOTE_SKILLS_ZIP));
        // The ETag could not be read back, so nothing proves the next skip.
        let status = persisted.expect("persisted").into_status(0);
        assert_eq!(status.last_skills_zip_etag, None);

        // Local archive changed: PUT without asking the remote first.
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql-1", "zip-a", "This Laptop")).await;
        store.take_requests();
        let (result, _) =
            auto_upload(&store, snapshot("sql-2", "zip-b", "This Laptop"), &status).await;
        assert_eq!(result.expect("auto upload")["status"], "uploaded");
        let requests = store.take_requests();
        assert_eq!(
            requests[..3],
            [
                (StoreOp::Get, REMOTE_MANIFEST.to_string()),
                (StoreOp::Put, REMOTE_DB_SQL.to_string()),
                (StoreOp::Put, REMOTE_SKILLS_ZIP.to_string()),
            ],
            "no HEAD before the PUT of a changed archive"
        );
    }

    #[tokio::test]
    async fn unchanged_snapshot_carries_skills_zip_proof_forward() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql", "zip", "This Laptop")).await;

        let (result, persisted) =
            auto_upload(&store, snapshot("sql", "zip", "This Laptop"), &status).await;

        assert_eq!(result.expect("unchanged")["status"], "unchanged");
        let persisted = persisted.expect("persisted").into_status(0);
        assert_eq!(
            persisted.last_skills_zip_sha256,
            status.last_skills_zip_sha256
        );
        assert_eq!(persisted.last_skills_zip_etag, status.last_skills_zip_etag);
    }

    #[tokio::test]
    async fn failed_manifest_put_records_no_skills_zip_etag() {
        let store = MemoryStore::default();
        let status = manual_upload(&store, snapshot("sql-1", "zip-a", "This Laptop")).await;
        store.fail(StoreOp::Put, REMOTE_MANIFEST);

        let (result, persisted) =
            auto_upload(&store, snapshot("sql-2", "zip-b", "This Laptop"), &status).await;

        assert!(result.is_err());
        // skills.zip was replaced, but nothing is recorded: the next attempt
        // compares against the old proof and uploads skills.zip again.
        assert_eq!(store.object(REMOTE_SKILLS_ZIP), Some(b"zip-b".to_vec()));
        assert!(persisted.is_none());
    }

    fn manifest_with(format: &str, version: u32, db_compat_version: Option<u32>) -> SyncManifest {
        let mut artifacts = BTreeMap::new();
        artifacts.insert("db.sql".to_string(), artifact("abc", 1));
        artifacts.insert("skills.zip".to_string(), artifact("def", 2));
        SyncManifest {
            format: format.to_string(),
            version,
            db_compat_version,
            device_name: "My MacBook".to_string(),
            created_at: "2026-02-12T00:00:00Z".to_string(),
            artifacts,
            snapshot_id: "snap-1".to_string(),
        }
    }

    #[test]
    fn validate_manifest_compat_accepts_supported_manifest() {
        let manifest = manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, Some(DB_COMPAT_VERSION));
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_ok());
    }

    #[test]
    fn validate_manifest_compat_rejects_wrong_format() {
        let manifest = manifest_with("other-format", PROTOCOL_VERSION, Some(DB_COMPAT_VERSION));
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
    }

    #[test]
    fn validate_manifest_compat_rejects_wrong_version() {
        let manifest = manifest_with(
            PROTOCOL_FORMAT,
            PROTOCOL_VERSION + 1,
            Some(DB_COMPAT_VERSION),
        );
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
    }

    #[test]
    fn validate_manifest_compat_accepts_legacy_manifest_without_db_compat() {
        let manifest = manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, None);
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Legacy).is_ok());
    }

    #[test]
    fn validate_manifest_compat_rejects_current_manifest_with_wrong_db_compat() {
        let manifest = manifest_with(
            PROTOCOL_FORMAT,
            PROTOCOL_VERSION,
            Some(LEGACY_DB_COMPAT_VERSION),
        );
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
    }

    #[test]
    fn validate_manifest_compat_rejects_legacy_manifest_from_newer_db_generation() {
        let manifest = manifest_with(
            PROTOCOL_FORMAT,
            PROTOCOL_VERSION,
            Some(DB_COMPAT_VERSION + 1),
        );
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Legacy).is_err());
    }

    #[test]
    fn effective_db_compat_version_defaults_legacy_layout_to_v5() {
        let manifest = manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, None);
        assert_eq!(
            effective_db_compat_version(&manifest, RemoteLayout::Legacy),
            Some(LEGACY_DB_COMPAT_VERSION)
        );
        assert_eq!(
            effective_db_compat_version(&manifest, RemoteLayout::Current),
            None
        );
    }

    #[test]
    fn normalize_device_name_returns_none_for_blank_input() {
        assert_eq!(normalize_device_name("   \n\t  "), None);
    }

    #[test]
    fn normalize_device_name_collapses_whitespace_and_drops_control_chars() {
        assert_eq!(
            normalize_device_name("  Mac\tBook \n Pro\u{0007} "),
            Some("Mac Book Pro".to_string())
        );
    }

    #[test]
    fn normalize_device_name_truncates_to_max_len() {
        let long = "a".repeat(80);
        assert_eq!(normalize_device_name(&long).map(|s| s.len()), Some(64));
    }

    #[test]
    fn manifest_serialization_uses_device_name_only() {
        let manifest = manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, Some(DB_COMPAT_VERSION));
        let value = serde_json::to_value(&manifest).expect("serialize manifest");
        assert!(
            value.get("deviceName").is_some(),
            "manifest should contain deviceName"
        );
        assert_eq!(
            value.get("dbCompatVersion").and_then(|v| v.as_u64()),
            Some(DB_COMPAT_VERSION as u64)
        );
        assert!(
            value.get("deviceId").is_none(),
            "manifest should not contain deviceId"
        );
    }

    #[test]
    fn validate_artifact_size_limit_rejects_oversized_artifacts() {
        let err = validate_artifact_size_limit("skills.zip", MAX_SYNC_ARTIFACT_BYTES + 1)
            .expect_err("artifact larger than limit should be rejected");
        assert!(
            err.to_string().contains("too large") || err.to_string().contains("超过"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn validate_artifact_size_limit_accepts_limit_boundary() {
        assert!(validate_artifact_size_limit("skills.zip", MAX_SYNC_ARTIFACT_BYTES).is_ok());
    }

    #[test]
    fn verify_artifact_rejects_size_mismatch() {
        let meta = artifact("abc123", 100);
        let bytes = vec![0u8; 50];
        let err = verify_artifact(&bytes, "test.bin", &meta)
            .expect_err("size mismatch should be rejected");
        assert!(
            err.to_string().contains("mismatch") || err.to_string().contains("不匹配"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn verify_artifact_rejects_hash_mismatch() {
        let meta = ArtifactMeta {
            sha256: "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
            size: 5,
        };
        let bytes = b"hello";
        let err = verify_artifact(bytes, "test.bin", &meta)
            .expect_err("hash mismatch should be rejected");
        assert!(
            err.to_string().contains("verification failed") || err.to_string().contains("校验失败"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn verify_artifact_accepts_matching_data() {
        let data = b"hello";
        let meta = ArtifactMeta {
            sha256: sha256_hex(data),
            size: data.len() as u64,
        };
        assert!(verify_artifact(data, "test.bin", &meta).is_ok());
    }

    #[test]
    #[serial_test::serial]
    fn apply_snapshot_rolls_back_skills_when_db_import_fails() {
        use crate::app_config::{InstalledSkill, SkillApps};
        use std::io::Write;

        struct HomeGuard(Option<std::ffi::OsString>);
        impl Drop for HomeGuard {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
            }
        }
        let home = tempdir().expect("tempdir");
        let _guard = HomeGuard(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

        let ssot = crate::services::skill::SkillService::get_ssot_dir().expect("ssot");
        assert!(ssot.starts_with(home.path()), "{}", ssot.display());
        for (rel, body) in [
            ("a/SKILL.md", "managed a"),
            ("foreign/SKILL.md", "foreign"),
            (".hidden/state.json", "{}"),
        ] {
            let path = ssot.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, body).unwrap();
        }
        let snapshot = |dir: &std::path::Path| {
            let mut files = BTreeMap::new();
            for top in fs::read_dir(dir).unwrap().flatten() {
                for entry in fs::read_dir(top.path()).unwrap().flatten() {
                    files.insert(
                        entry.path().strip_prefix(dir).unwrap().to_path_buf(),
                        fs::read(entry.path()).unwrap(),
                    );
                }
            }
            files
        };
        let before = snapshot(&ssot);

        let db = crate::database::Database::memory().expect("memory db");
        db.save_skill(&InstalledSkill {
            id: "local:a".to_string(),
            name: "A".to_string(),
            description: None,
            directory: "a".to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
        })
        .expect("save skill");

        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("b/SKILL.md", options).unwrap();
        writer.write_all(b"remote b").unwrap();
        let skills_zip = writer.finish().unwrap().into_inner();

        let err = apply_snapshot(&db, b"-- not a cc-switch export\n", &skills_zip)
            .expect_err("invalid SQL must fail the import");
        assert!(!err.to_string().is_empty());

        assert_eq!(
            snapshot(&ssot),
            before,
            "SSOT must be restored byte-for-byte"
        );
        let parent = ssot.parent().unwrap();
        let leftovers: Vec<String> = fs::read_dir(parent)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".incoming-") || n.contains(".bak-") || n.contains(".failed-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }
}
