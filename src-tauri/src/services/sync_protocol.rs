//! Transport-agnostic sync protocol layer.
//!
//! Shared by WebDAV, S3, and future transports. Artifact set: `db.sql` + `skills.zip`.
//!
//! Manifest v2 stores the artifacts under fixed names next to `manifest.json`.
//! Manifest v3 (CCS-151) stores them content-addressed under
//! `artifacts/<sha256>.<ext>`, so an upload never overwrites a file that the
//! committed manifest references; see [`super::sync_artifacts`].

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;
use std::sync::Arc;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

use crate::error::AppError;

// The skills artifact; the bootstrap runs its startup recovery.
pub(crate) use super::webdav_sync::archive::recover_interrupted_restore;
use super::webdav_sync::archive::{
    extract_skills_zip, managed_skill_dirs, restore_managed_skills, snapshot_skill_dirs,
    zip_skills_ssot,
};

// ─── Protocol constants ──────────────────────────────────────

/// Wire-format identifier stored in remote manifests.
/// Retains historic "webdav" naming for backward compatibility with existing remotes.
pub(crate) const PROTOCOL_FORMAT: &str = "cc-switch-webdav-sync";
/// Manifest version written by this build.
pub(crate) const PROTOCOL_VERSION: u32 = 3;
/// Oldest manifest version this build can still download.
pub(crate) const MIN_READABLE_PROTOCOL_VERSION: u32 = 2;
/// First manifest version whose artifacts are content-addressed.
pub(crate) const CONTENT_ADDRESSED_PROTOCOL_VERSION: u32 = 3;
/// Version segment of the remote directory (`…/v2/db-v6/<profile>`). It stays at
/// 2 so v3 manifests replace v2 ones in place and older clients see a clear
/// "protocol version incompatible" error instead of a stale snapshot.
pub(crate) const REMOTE_LAYOUT_VERSION: u32 = 2;
/// Directory (relative to the snapshot directory) of content-addressed artifacts.
pub(crate) const REMOTE_ARTIFACTS_DIR: &str = "artifacts";
/// How many earlier snapshots keep their artifacts on the remote for rollback.
pub(crate) const RETAINED_PREVIOUS_SNAPSHOTS: usize = 2;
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
    /// Artifact sets of earlier snapshots (newest first) whose content-addressed
    /// files are kept on the remote; everything else is garbage-collected.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<BTreeMap<String, ArtifactMeta>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ArtifactMeta {
    pub sha256: String,
    pub size: u64,
}

pub(crate) struct LocalSnapshot {
    pub db_sql: Vec<u8>,
    pub skills_zip: Vec<u8>,
    /// Manifest without `history`; the uploader fills it from the remote.
    pub manifest: SyncManifest,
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

/// Remote snapshot directory as normalized path segments, shared by WebDAV and S3.
///
/// `remote_root` and `profile` are split on `/` with empty segments dropped, so
/// `team/` and `team` (or `a//b`) address the same location.
/// Layout: `{remote_root…}/v{REMOTE_LAYOUT_VERSION}/[db-v{DB_COMPAT_VERSION}/]{profile…}`.
pub(crate) fn remote_snapshot_dir_segments(
    remote_root: &str,
    profile: &str,
    layout: RemoteLayout,
) -> Vec<String> {
    use crate::services::webdav::path_segments;
    let mut segs = Vec::new();
    segs.extend(path_segments(remote_root).map(str::to_string));
    segs.push(format!("v{REMOTE_LAYOUT_VERSION}"));
    if layout == RemoteLayout::Current {
        segs.push(format!("db-v{DB_COMPAT_VERSION}"));
    }
    segs.extend(path_segments(profile).map(str::to_string));
    segs
}

// ─── Snapshot building ───────────────────────────────────────

/// The MCP server and additive-app provider ids now in `db`, recorded with a
/// successful upload or download as what this device last synced (CCS-205
/// follow-up). `None` when the database cannot be read.
pub(crate) fn synced_live_ids(
    db: &crate::database::Database,
) -> Option<crate::settings::SyncedLiveIds> {
    let mcp_servers = db.get_all_mcp_servers().ok()?.into_keys().collect();
    let mut providers = BTreeMap::new();
    for app in crate::app_config::AppType::all().filter(|app| app.is_additive_mode()) {
        let ids = db
            .get_all_providers(app.as_str())
            .ok()?
            .into_keys()
            .collect();
        providers.insert(app.as_str().to_string(), ids);
    }
    Some(crate::settings::SyncedLiveIds {
        mcp_servers,
        providers,
    })
}

/// Build the local snapshot on a blocking thread: the skills `db` manages,
/// packed into the snapshot's deterministic ZIP, and the database export.
/// Both are taken while holding the skill mutation lock, so an install,
/// migration or restore running at the same time can neither leave half its
/// files in the ZIP (CCS-230) nor change the skills table between the ZIP and
/// the export. Other entries of the skills root, such as other tools' skills
/// in the Unified root, are not packed (CCS-207).
pub(crate) async fn pack_local_snapshot(
    db: &Arc<crate::database::Database>,
) -> Result<LocalSnapshot, AppError> {
    let db = Arc::clone(db);
    tokio::task::spawn_blocking(move || {
        let _skills_lock = crate::services::skill::SkillService::lock_mutations();
        let skills_zip = pack_managed_skills(&db)?;
        #[cfg(test)]
        test_hooks::after_skills_zip(&db);
        let db_sql = db.export_sql_string_for_sync()?.into_bytes();
        Ok(build_local_snapshot(db_sql, skills_zip))
    })
    .await
    .map_err(|e| {
        localized(
            "sync.snapshot_skills_pack_failed",
            format!("打包 Skills 快照失败: {e}"),
            format!("Failed to pack skills for the snapshot: {e}"),
        )
    })?
}

/// The ZIP of the skills `db` manages. The caller holds the skill lock.
fn pack_managed_skills(db: &crate::database::Database) -> Result<Vec<u8>, AppError> {
    let managed = managed_skill_dirs(db)?;
    let tmp = tempdir().map_err(|e| {
        io_context_localized(
            "sync.snapshot_tmpdir_failed",
            "创建快照临时目录失败",
            "Failed to create temporary directory for snapshot",
            e,
        )
    })?;
    let skills_zip_path = tmp.path().join(REMOTE_SKILLS_ZIP);
    zip_skills_ssot(&skills_zip_path, &managed)?;
    fs::read(&skills_zip_path).map_err(|e| AppError::io(&skills_zip_path, e))
}

/// The snapshot of `db_sql` and `skills_zip`, with its manifest.
fn build_local_snapshot(db_sql: Vec<u8>, skills_zip: Vec<u8>) -> LocalSnapshot {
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
        snapshot_id,
        history: Vec::new(),
    };

    LocalSnapshot {
        db_sql,
        skills_zip,
        manifest,
    }
}

/// A test can run code between the skills ZIP and the database export of
/// [`pack_local_snapshot`] for one database.
#[cfg(test)]
pub(crate) mod test_hooks {
    use std::sync::Mutex;

    type Hook = Box<dyn FnOnce() + Send>;

    /// `(database address, hook)`: other tests' databases are left alone.
    static AFTER_SKILLS_ZIP: Mutex<Option<(usize, Hook)>> = Mutex::new(None);

    pub(crate) fn set_after_skills_zip(
        db: &crate::database::Database,
        hook: impl FnOnce() + Send + 'static,
    ) {
        let key = db as *const _ as usize;
        *AFTER_SKILLS_ZIP.lock().unwrap() = Some((key, Box::new(hook)));
    }

    pub(super) fn after_skills_zip(db: &crate::database::Database) {
        let key = db as *const _ as usize;
        let hook = {
            let mut slot = AFTER_SKILLS_ZIP.lock().unwrap();
            match slot.take() {
                Some((owner, hook)) if owner == key => Some(hook),
                other => {
                    *slot = other;
                    None
                }
            }
        };
        if let Some(hook) = hook {
            hook();
        }
    }
}

pub(crate) fn serialize_manifest(manifest: &SyncManifest) -> Result<Vec<u8>, AppError> {
    serde_json::to_vec_pretty(manifest).map_err(|e| AppError::JsonSerialize { source: e })
}

/// Name (relative to the snapshot directory) under which `logical_name`
/// (`db.sql`, `skills.zip`) of a manifest with `manifest_version` is stored.
///
/// v2 uses the fixed logical name; v3 uses `artifacts/<sha256>.<ext>`. The
/// hash comes from a remote manifest, so it must be exactly 64 lowercase hex
/// digits (no path tricks).
pub(crate) fn artifact_object_name(
    manifest_version: u32,
    logical_name: &str,
    meta: &ArtifactMeta,
) -> Result<String, AppError> {
    if manifest_version < CONTENT_ADDRESSED_PROTOCOL_VERSION {
        return Ok(logical_name.to_string());
    }
    let valid_hash = meta.sha256.len() == 64
        && meta
            .sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !valid_hash {
        return Err(localized(
            "sync.artifact_hash_invalid",
            format!("manifest 中 artifact {logical_name} 的 SHA256 无效"),
            format!("Manifest has an invalid SHA256 for artifact {logical_name}"),
        ));
    }
    let ext = logical_name
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| {
            !ext.is_empty() && ext.len() <= 8 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .unwrap_or("bin");
    Ok(format!("{REMOTE_ARTIFACTS_DIR}/{}.{ext}", meta.sha256))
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
    if !(MIN_READABLE_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&manifest.version) {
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

/// Replace this device's database and the skills it manages with a
/// downloaded snapshot. Blocks: [`apply_downloaded_snapshot`] runs it on a
/// blocking thread.
///
/// The snapshot is read and unpacked without the skill mutation lock; only the
/// skill directory swaps and the database import hold it, so that no other
/// skill mutation runs until both are in place (CCS-230). Skills are restored
/// one directory at a time, and only those either database manages (CCS-207).
pub(crate) fn apply_snapshot(
    db: &crate::database::Database,
    db_sql: &[u8],
    skills_zip: &[u8],
) -> Result<AppliedSnapshot, AppError> {
    let sql_str = std::str::from_utf8(db_sql).map_err(|e| {
        localized(
            "sync.sql_not_utf8",
            format!("SQL 非 UTF-8: {e}"),
            format!("SQL is not valid UTF-8: {e}"),
        )
    })?;
    let export = crate::database::Database::summarize_sync_export(sql_str)?;
    let snapshot_skills = snapshot_skill_dirs(&export);
    let extracted = extract_skills_zip(skills_zip)?;

    let _skills_lock = crate::services::skill::SkillService::lock_mutations();
    let local_skills = managed_skill_dirs(db)?;
    restore_managed_skills(&extracted, &snapshot_skills, &local_skills, || {
        db.import_sql_string_for_sync(sql_str)
    })?;
    // The import replaces the database wholesale, bypassing the update hook.
    crate::proxy::config_snapshot::invalidate();

    Ok(AppliedSnapshot {
        schema_version: export.schema_version,
    })
}

/// What [`apply_snapshot`] tells about the snapshot it applied.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AppliedSnapshot {
    /// The schema version of the database it was exported from: a client
    /// older than an app has no rows for that app in its snapshots, whatever
    /// its user did (CCS-205 follow-up).
    pub(crate) schema_version: i32,
}

/// [`apply_snapshot`] on a blocking thread, for the async transports.
pub(crate) async fn apply_downloaded_snapshot(
    db: &Arc<crate::database::Database>,
    db_sql: Vec<u8>,
    skills_zip: Vec<u8>,
) -> Result<AppliedSnapshot, AppError> {
    let db = Arc::clone(db);
    tokio::task::spawn_blocking(move || apply_snapshot(&db, &db_sql, &skills_zip))
        .await
        .map_err(|e| {
            localized(
                "sync.snapshot_apply_failed",
                format!("应用同步快照失败: {e}"),
                format!("Failed to apply the sync snapshot: {e}"),
            )
        })?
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

// ─── Auto-upload divergence guard ────────────────────────────

/// Result of an auto upload attempt guarded by [`upload_unless_remote_diverged`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AutoUploadOutcome {
    Uploaded,
    /// The remote manifest changed since this device last synced; nothing was uploaded.
    Conflict,
    /// An earlier conflict is still unresolved: auto upload stays paused and
    /// the remote is not contacted (no fetch, no new conflict event).
    PausedByConflict,
}

/// Whether the remote manifest (raw bytes, `None` = no remote snapshot) differs
/// from the one this device last uploaded or downloaded.
///
/// A remote snapshot that exists while no hash was ever recorded counts as
/// diverged: this device has never seen it, so overwriting it could lose data.
pub(crate) fn remote_manifest_diverged(
    remote_manifest: Option<&[u8]>,
    last_remote_manifest_hash: Option<&str>,
) -> bool {
    match remote_manifest {
        None => false,
        Some(bytes) => last_remote_manifest_hash != Some(sha256_hex(bytes).as_str()),
    }
}

/// Remote manifest as read before an auto upload: raw bytes plus the ETag the
/// server returned (if any).
pub(crate) type RemoteManifest = (Vec<u8>, Option<String>);

/// Precondition for a conditional PUT of the remote manifest (CCS-137).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PutPrecondition {
    /// `If-Match: <etag>`: only replace the exact version we read.
    IfMatch(String),
    /// `If-None-Match: *`: only create, never replace.
    IfNoneMatch,
}

impl PutPrecondition {
    pub(crate) fn header(&self) -> (&'static str, String) {
        match self {
            Self::IfMatch(etag) => ("if-match", etag.clone()),
            Self::IfNoneMatch => ("if-none-match", "*".to_string()),
        }
    }

    /// Precondition guarding the manifest the auto upload read. `None` when the
    /// server gave no usable (strong) ETag: weak ETags never match `If-Match`,
    /// so using one would turn every upload into a false conflict.
    pub(crate) fn for_remote(remote: Option<&RemoteManifest>) -> Option<Self> {
        match remote {
            None => Some(Self::IfNoneMatch),
            Some((_, Some(etag))) if is_strong_etag(etag) => Some(Self::IfMatch(etag.clone())),
            Some(_) => None,
        }
    }
}

fn is_strong_etag(etag: &str) -> bool {
    let etag = etag.trim();
    !etag.is_empty() && !etag.starts_with("W/")
}

/// Outcome of a conditional PUT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConditionalPut {
    /// Written; carries the new ETag from the response, if any.
    Written(Option<String>),
    /// The server answered 412: the remote changed since it was read.
    PreconditionFailed,
}

/// Whether a failed conditional request looks like the server rejecting the
/// precondition header itself (rather than the request), so it should be
/// retried once without it.
pub(crate) fn conditional_header_unsupported(status: u16) -> bool {
    matches!(status, 400 | 405 | 501)
}

/// Result of the upload step of a guarded auto upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuardedUpload {
    Uploaded,
    /// A conditional write was refused (412); the remote changed concurrently.
    PreconditionFailed,
}

/// Read the remote manifest first and only run `upload` when the remote still
/// holds the snapshot this device last synced with. While `remote_conflict` is
/// set (an unresolved earlier conflict) nothing is fetched or uploaded.
///
/// `upload` receives the remote manifest that was read so it can make its
/// writes conditional on it (If-Match on the manifest ETag); a refused
/// precondition is reported as [`AutoUploadOutcome::Conflict`].
pub(crate) async fn upload_unless_remote_diverged<Fetch, FetchFut, Upload, UploadFut>(
    remote_conflict: bool,
    last_remote_manifest_hash: Option<&str>,
    fetch_remote_manifest: Fetch,
    upload: Upload,
) -> Result<AutoUploadOutcome, AppError>
where
    Fetch: FnOnce() -> FetchFut,
    FetchFut: std::future::Future<Output = Result<Option<RemoteManifest>, AppError>>,
    Upload: FnOnce(Option<RemoteManifest>) -> UploadFut,
    UploadFut: std::future::Future<Output = Result<GuardedUpload, AppError>>,
{
    if remote_conflict {
        return Ok(AutoUploadOutcome::PausedByConflict);
    }
    let remote = fetch_remote_manifest().await?;
    if remote_manifest_diverged(
        remote.as_ref().map(|(bytes, _)| bytes.as_slice()),
        last_remote_manifest_hash,
    ) {
        return Ok(AutoUploadOutcome::Conflict);
    }
    match upload(remote).await? {
        GuardedUpload::Uploaded => Ok(AutoUploadOutcome::Uploaded),
        GuardedUpload::PreconditionFailed => Ok(AutoUploadOutcome::Conflict),
    }
}

/// Localized error stored in the sync status when auto upload detects a conflict.
pub(crate) fn auto_sync_conflict_error() -> AppError {
    localized(
        "sync.auto.remote_conflict",
        "远端数据已被其他设备更新，自动上传已暂停。请先下载远端数据，或手动上传以覆盖远端。",
        "The remote data was changed by another device, so auto upload was paused. Download the remote data first, or upload manually to overwrite it.",
    )
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// CCS-230 follow-up: packing the skills for a snapshot waits for a running
    /// skill mutation instead of zipping a half-changed skills root.
    #[test]
    #[serial_test::serial]
    fn packing_skills_waits_for_a_running_skill_mutation() {
        use std::time::Duration;

        let _home = crate::test_support::TestHome::new();
        let db = Arc::new(crate::database::Database::memory().expect("db"));
        let guard = crate::services::skill::SkillService::lock_mutations();
        let (packed_tx, packed_rx) = std::sync::mpsc::channel();
        let packer = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("runtime");
            let _ = packed_tx.send(
                runtime
                    .block_on(pack_local_snapshot(&db))
                    .map(|snapshot| snapshot.skills_zip.len()),
            );
        });
        let packed_while_locked = packed_rx.recv_timeout(Duration::from_millis(300)).ok();
        drop(guard);
        let packed = packed_rx
            .recv_timeout(Duration::from_secs(30))
            .expect("packs once the lock is released");
        packer.join().expect("packer thread");

        assert!(packed_while_locked.is_none(), "packed while locked");
        assert!(packed.expect("skills zip") > 0);
    }

    /// In-memory stand-in for a WebDAV/S3 remote holding just the manifest.
    struct FakeRemote {
        manifest: std::cell::RefCell<Option<Vec<u8>>>,
        uploads: std::cell::Cell<usize>,
    }

    impl FakeRemote {
        fn new(manifest: Option<&[u8]>) -> Self {
            Self {
                manifest: std::cell::RefCell::new(manifest.map(<[u8]>::to_vec)),
                uploads: std::cell::Cell::new(0),
            }
        }

        /// Run a guarded auto upload of `local_manifest`; on success record the hash
        /// the same way `persist_sync_success` does.
        async fn auto_upload(
            &self,
            last_hash: &mut Option<String>,
            local_manifest: &[u8],
        ) -> AutoUploadOutcome {
            let outcome = upload_unless_remote_diverged(
                false,
                last_hash.as_deref(),
                || async { Ok(self.manifest.borrow().clone().map(|m| (m, None))) },
                |_| async {
                    *self.manifest.borrow_mut() = Some(local_manifest.to_vec());
                    self.uploads.set(self.uploads.get() + 1);
                    Ok(GuardedUpload::Uploaded)
                },
            )
            .await
            .expect("fake transport never fails");
            if outcome == AutoUploadOutcome::Uploaded {
                *last_hash = Some(sha256_hex(local_manifest));
            }
            outcome
        }
    }

    #[tokio::test]
    async fn auto_upload_skips_when_remote_manifest_changed() {
        let remote = FakeRemote::new(Some(b"{\"snapshotId\":\"from-device-a\"}"));
        let mut last_hash = Some(sha256_hex(b"{\"snapshotId\":\"seen-earlier\"}"));

        let outcome = remote.auto_upload(&mut last_hash, b"local").await;

        assert_eq!(outcome, AutoUploadOutcome::Conflict);
        assert_eq!(remote.uploads.get(), 0, "remote must not be overwritten");
        assert_eq!(
            remote.manifest.borrow().as_deref(),
            Some(&b"{\"snapshotId\":\"from-device-a\"}"[..])
        );
    }

    #[tokio::test]
    async fn auto_upload_skips_when_remote_exists_but_was_never_synced() {
        let remote = FakeRemote::new(Some(b"remote"));
        let mut last_hash = None;
        assert_eq!(
            remote.auto_upload(&mut last_hash, b"local").await,
            AutoUploadOutcome::Conflict
        );
        assert_eq!(remote.uploads.get(), 0);
    }

    #[tokio::test]
    async fn auto_upload_proceeds_for_empty_remote_and_after_each_sync() {
        let remote = FakeRemote::new(None);
        let mut last_hash = None;

        assert_eq!(
            remote.auto_upload(&mut last_hash, b"v1").await,
            AutoUploadOutcome::Uploaded
        );
        // The next auto upload after our own upload proceeds.
        assert_eq!(
            remote.auto_upload(&mut last_hash, b"v2").await,
            AutoUploadOutcome::Uploaded
        );

        // Another device uploads; after a download records its hash we may upload again.
        *remote.manifest.borrow_mut() = Some(b"other-device".to_vec());
        assert_eq!(
            remote.auto_upload(&mut last_hash, b"v3").await,
            AutoUploadOutcome::Conflict
        );
        last_hash = Some(sha256_hex(b"other-device")); // what download persists
        assert_eq!(
            remote.auto_upload(&mut last_hash, b"v3").await,
            AutoUploadOutcome::Uploaded
        );
        assert_eq!(remote.uploads.get(), 3);
    }

    #[tokio::test]
    async fn auto_upload_propagates_fetch_errors_without_uploading() {
        let uploaded = std::cell::Cell::new(false);
        let result = upload_unless_remote_diverged(
            false,
            None,
            || async { Err(AppError::Config("offline".to_string())) },
            |_| async {
                uploaded.set(true);
                Ok(GuardedUpload::Uploaded)
            },
        )
        .await;
        assert!(result.is_err());
        assert!(!uploaded.get());
    }

    /// CCS-132: while a conflict is unresolved, a DB change must not hit the
    /// remote at all (no manifest fetch, no upload).
    #[tokio::test]
    async fn auto_upload_is_paused_without_fetching_while_conflict_is_pending() {
        let fetched = std::cell::Cell::new(0);
        let uploaded = std::cell::Cell::new(0);
        for _ in 0..3 {
            let outcome = upload_unless_remote_diverged(
                true,
                Some("stale"),
                || async {
                    fetched.set(fetched.get() + 1);
                    Ok(Some((b"remote".to_vec(), None)))
                },
                |_| async {
                    uploaded.set(uploaded.get() + 1);
                    Ok(GuardedUpload::Uploaded)
                },
            )
            .await
            .expect("paused");
            assert_eq!(outcome, AutoUploadOutcome::PausedByConflict);
        }
        assert_eq!(fetched.get(), 0, "manifest must not be fetched");
        assert_eq!(uploaded.get(), 0);
    }

    #[tokio::test]
    async fn refused_precondition_is_reported_as_conflict() {
        let hash = sha256_hex(b"seen");
        let outcome = upload_unless_remote_diverged(
            false,
            Some(hash.as_str()),
            || async { Ok(Some((b"seen".to_vec(), Some("\"v1\"".to_string())))) },
            |remote| async move {
                assert_eq!(
                    PutPrecondition::for_remote(remote.as_ref()),
                    Some(PutPrecondition::IfMatch("\"v1\"".to_string()))
                );
                Ok(GuardedUpload::PreconditionFailed)
            },
        )
        .await
        .expect("no transport error");
        assert_eq!(outcome, AutoUploadOutcome::Conflict);
    }

    #[test]
    fn precondition_uses_only_strong_etags() {
        assert_eq!(
            PutPrecondition::for_remote(None),
            Some(PutPrecondition::IfNoneMatch)
        );
        assert_eq!(
            PutPrecondition::for_remote(Some(&(b"m".to_vec(), Some("\"abc\"".to_string())))),
            Some(PutPrecondition::IfMatch("\"abc\"".to_string()))
        );
        assert_eq!(
            PutPrecondition::for_remote(Some(&(b"m".to_vec(), Some("W/\"abc\"".to_string())))),
            None
        );
        assert_eq!(
            PutPrecondition::for_remote(Some(&(b"m".to_vec(), None))),
            None
        );
    }

    #[test]
    fn missing_remote_manifest_is_not_a_divergence() {
        assert!(!remote_manifest_diverged(None, None));
        assert!(!remote_manifest_diverged(None, Some("abc")));
        assert!(remote_manifest_diverged(Some(b"x"), Some("abc")));
        assert!(!remote_manifest_diverged(
            Some(b"x"),
            Some(&sha256_hex(b"x"))
        ));
    }

    fn artifact(sha256: &str, size: u64) -> ArtifactMeta {
        ArtifactMeta {
            sha256: sha256.to_string(),
            size,
        }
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
            history: Vec::new(),
        }
    }

    #[test]
    fn validate_manifest_compat_still_accepts_v2_manifests() {
        let manifest = manifest_with(PROTOCOL_FORMAT, 2, Some(DB_COMPAT_VERSION));
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_ok());
        let manifest = manifest_with(PROTOCOL_FORMAT, 1, Some(DB_COMPAT_VERSION));
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
    }

    #[test]
    fn artifact_object_name_is_fixed_for_v2_and_content_addressed_for_v3() {
        let hash = "a".repeat(64);
        let meta = artifact(&hash, 1);
        assert_eq!(artifact_object_name(2, "db.sql", &meta).unwrap(), "db.sql");
        assert_eq!(
            artifact_object_name(3, "db.sql", &meta).unwrap(),
            format!("artifacts/{hash}.sql")
        );
        assert_eq!(
            artifact_object_name(3, "skills.zip", &meta).unwrap(),
            format!("artifacts/{hash}.zip")
        );
    }

    #[test]
    fn artifact_object_name_rejects_untrusted_hashes() {
        for bad in [
            "../../etc/passwd",
            "ABC",
            &"A".repeat(64),
            &format!("{}/", "a".repeat(63)),
        ] {
            assert!(
                artifact_object_name(3, "db.sql", &artifact(bad, 1)).is_err(),
                "{bad:?} must be rejected"
            );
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
}
