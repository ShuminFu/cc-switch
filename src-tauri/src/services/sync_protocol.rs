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

    // Build artifact map and compute hashes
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
            sha256: sha256_hex(&skills_zip),
            size: skills_zip.len() as u64,
        },
    );

    let snapshot_id = compute_snapshot_id(&artifacts);
    let manifest = SyncManifest {
        format: PROTOCOL_FORMAT.to_string(),
        version: PROTOCOL_VERSION,
        db_compat_version: Some(DB_COMPAT_VERSION),
        device_name: detect_system_device_name().unwrap_or_else(|| "Unknown Device".to_string()),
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
    manifest_hash: String,
    etag: Option<String>,
    persist_fn: F,
) -> bool
where
    F: FnOnce(&mut S, String, Option<String>) -> Result<(), AppError>,
{
    match persist_fn(settings, manifest_hash, etag) {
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

    #[test]
    fn persist_best_effort_returns_true_on_success() {
        let mut dummy = ();
        let ok = persist_sync_success_best_effort(
            &mut dummy,
            "hash".to_string(),
            Some("etag".to_string()),
            |_settings, _hash, _etag| Ok(()),
        );
        assert!(ok);
    }

    #[test]
    fn persist_best_effort_returns_false_on_error() {
        let mut dummy = ();
        let ok = persist_sync_success_best_effort(
            &mut dummy,
            "hash".to_string(),
            None,
            |_settings, _hash, _etag| Err(AppError::Config("boom".to_string())),
        );
        assert!(!ok);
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
