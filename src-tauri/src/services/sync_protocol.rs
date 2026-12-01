//! Transport-agnostic sync protocol layer.
//!
//! Shared by WebDAV, S3, and future transports. Artifact set: `db.sql` + `skills.zip`.

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

use crate::error::AppError;

// Re-export archive functions for use by transport layers.
pub(crate) use super::webdav_sync::archive::{
    backup_current_skills, restore_skills_from_backup, restore_skills_zip, zip_skills_ssot,
};

// ─── Protocol constants ──────────────────────────────────────

/// Wire-format identifier stored in remote manifests.
/// Retains historic "webdav" naming for backward compatibility with existing remotes.
pub(crate) const PROTOCOL_FORMAT: &str = "cc-switch-webdav-sync";
pub(crate) const PROTOCOL_VERSION: u32 = 2;
/// Manifest version of end-to-end encrypted snapshots written by this
/// version: authenticated manifests (CCS-403) with a MAC and artifacts bound
/// to their snapshot. The remote directory layout stays `v2`; older clients
/// reject the version instead of trying to import ciphertext.
pub(crate) const ENCRYPTED_MANIFEST_VERSION: u32 = 4;
/// Encrypted manifests of CCS-301 (no MAC, AAD = artifact name). Still read
/// for one release (dual-read) and migrated on the next upload.
pub(crate) const LEGACY_ENCRYPTED_MANIFEST_VERSION: u32 = 3;
/// Length of snapshot ids written by this version: 12 hex digits of the
/// creation time in ms followed by 32 hex digits.
pub(crate) const SNAPSHOT_ID_LEN: usize = 44;
pub(crate) const DB_COMPAT_VERSION: u32 = 6;
pub(crate) const LEGACY_DB_COMPAT_VERSION: u32 = 5;
pub(crate) const REMOTE_DB_SQL: &str = "db.sql";
pub(crate) const REMOTE_SKILLS_ZIP: &str = "skills.zip";
/// Structured JSON bundle of logical entities (CCS-303). Preferred over
/// `db.sql` by clients that understand it; `db.sql` stays for older ones.
pub(crate) const REMOTE_BUNDLE: &str = "bundle.json";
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
    /// Present when artifacts are encrypted (manifest version 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encryption: Option<super::sync_crypto::EncryptionInfo>,
    /// Directory (relative to the profile root) holding the artifacts;
    /// `None` = next to the manifest. Used by snapshot manifests (CCS-302).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_dir: Option<String>,
    /// Monotonic counter of this remote's commits (CCS-403): a manifest with
    /// a lower sequence than this device already saw is a rollback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    /// Exact database schema version of the writer (CCS-521). Clients with
    /// an older schema may download but never upload over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<i64>,
    /// HMAC-SHA256 of the canonical manifest without this field (CCS-403);
    /// present on encrypted manifests from version 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
}

/// Write precondition of a conditional upload (CCS-406).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PutPrecondition {
    /// Replace only if the current object has this ETag.
    IfMatch(String),
    /// Create only if the object does not exist yet.
    IfNoneMatch,
}

impl PutPrecondition {
    /// `(header name, value)` of the precondition.
    pub(crate) fn header(&self) -> (&'static str, String) {
        match self {
            Self::IfMatch(etag) => ("if-match", etag.clone()),
            Self::IfNoneMatch => ("if-none-match", "*".to_string()),
        }
    }
}

/// Result of a conditional write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConditionalPutOutcome {
    Written,
    /// The precondition did not hold (HTTP 412): another writer won.
    PreconditionFailed,
    /// The backend rejected conditional writes; fall back to a plain write.
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ArtifactMeta {
    pub sha256: String,
    pub size: u64,
}

pub(crate) struct LocalSnapshot {
    /// `(artifact name, bytes as uploaded)`; ciphertext when encrypted.
    pub artifacts: Vec<(String, Vec<u8>)>,
    pub manifest: SyncManifest,
    pub manifest_bytes: Vec<u8>,
    pub manifest_hash: String,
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

// ─── Snapshot building ───────────────────────────────────────

pub(crate) fn build_local_snapshot(
    db: &crate::database::Database,
    crypto: Option<&super::sync_crypto::SyncCrypto>,
    sequence: u64,
) -> Result<LocalSnapshot, AppError> {
    // Export database to SQL string
    // Keychain-held provider keys only travel inside encrypted snapshots;
    // plaintext snapshots carry the `keyring:` references (CCS-304).
    let resolve_keys = crypto.is_some();
    let sql_string = db.export_sql_string_for_sync_opts(resolve_keys)?;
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

    let bundle = serde_json::to_vec(&db.export_sync_bundle_opts(resolve_keys)?)
        .map_err(|e| AppError::JsonSerialize { source: e })?;

    let plain: Vec<(String, Vec<u8>)> = vec![
        (REMOTE_BUNDLE.to_string(), bundle),
        (REMOTE_DB_SQL.to_string(), db_sql),
        (REMOTE_SKILLS_ZIP.to_string(), skills_zip),
    ];

    // Every upload gets its own immutable snapshot directory (CCS-406):
    // creation time (for retention of abandoned uploads) + content id +
    // randomness, so two uploads never share an id.
    let plain_meta: BTreeMap<String, ArtifactMeta> = plain
        .iter()
        .map(|(name, bytes)| {
            (
                name.clone(),
                ArtifactMeta {
                    sha256: sha256_hex(bytes),
                    size: bytes.len() as u64,
                },
            )
        })
        .collect();
    let snapshot_id = new_snapshot_id(&compute_snapshot_id(&plain_meta));
    let version = if crypto.is_some() {
        ENCRYPTED_MANIFEST_VERSION
    } else {
        PROTOCOL_VERSION
    };

    let artifacts: Vec<(String, Vec<u8>)> = match crypto {
        Some(crypto) => plain
            .into_iter()
            .map(|(name, bytes)| {
                let sealed = crypto.seal_artifact(version, &snapshot_id, &name, &bytes)?;
                Ok((name, sealed))
            })
            .collect::<Result<_, AppError>>()?,
        None => plain,
    };
    let artifact_meta: BTreeMap<String, ArtifactMeta> = artifacts
        .iter()
        .map(|(name, bytes)| {
            (
                name.clone(),
                ArtifactMeta {
                    sha256: sha256_hex(bytes),
                    size: bytes.len() as u64,
                },
            )
        })
        .collect();

    let mut manifest = SyncManifest {
        format: PROTOCOL_FORMAT.to_string(),
        version,
        db_compat_version: Some(DB_COMPAT_VERSION),
        device_name: detect_system_device_name().unwrap_or_else(|| "Unknown Device".to_string()),
        created_at: Utc::now().to_rfc3339(),
        artifacts: artifact_meta,
        artifact_dir: Some(format!("snapshots/{snapshot_id}")),
        snapshot_id,
        encryption: crypto.map(|c| c.info.clone()),
        sequence: Some(sequence),
        schema_version: Some(i64::from(crate::database::SCHEMA_VERSION)),
        mac: None,
    };
    if let Some(crypto) = crypto {
        let unsigned =
            serde_json::to_vec(&manifest).map_err(|e| AppError::JsonSerialize { source: e })?;
        let (canonical, _) = manifest_mac_input(&unsigned)?;
        manifest.mac = Some(crypto.manifest_mac(&canonical));
    }
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| AppError::JsonSerialize { source: e })?;
    let manifest_hash = sha256_hex(&manifest_bytes);

    Ok(LocalSnapshot {
        artifacts,
        manifest,
        manifest_bytes,
        manifest_hash,
    })
}

// ─── Manifest handling ───────────────────────────────────────

/// `<12 hex digits of unix ms><20 hex of the content id><12 random hex>`.
fn new_snapshot_id(content_id: &str) -> String {
    let millis = Utc::now().timestamp_millis().max(0) as u64;
    let random = uuid::Uuid::new_v4().simple().to_string();
    let content = content_id.get(..20).unwrap_or(content_id);
    let id = format!(
        "{:012x}{content}{}",
        millis & 0xffff_ffff_ffff,
        random.get(..12).unwrap_or(&random)
    );
    debug_assert_eq!(id.len(), SNAPSHOT_ID_LEN);
    id
}

fn canonicalize(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = serde_json::Map::new();
            for key in keys {
                out.insert(key.clone(), canonicalize(&map[key]));
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(canonicalize).collect())
        }
        other => other.clone(),
    }
}

/// Canonical bytes covered by the manifest MAC (sorted keys, compact, the
/// `mac` field removed) plus the MAC found in `manifest_bytes`. Works on the
/// raw JSON so fields unknown to this version are covered too.
pub(crate) fn manifest_mac_input(
    manifest_bytes: &[u8],
) -> Result<(Vec<u8>, Option<String>), AppError> {
    let mut value: serde_json::Value =
        serde_json::from_slice(manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;
    let mac = value
        .as_object_mut()
        .and_then(|map| map.remove("mac"))
        .and_then(|v| v.as_str().map(str::to_string));
    let canonical = serde_json::to_vec(&canonicalize(&value))
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    Ok((canonical, mac))
}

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
    let version_ok = match manifest.version {
        PROTOCOL_VERSION => manifest.encryption.is_none(),
        LEGACY_ENCRYPTED_MANIFEST_VERSION => manifest.encryption.is_some(),
        ENCRYPTED_MANIFEST_VERSION => manifest.encryption.is_some() && manifest.mac.is_some(),
        _ => false,
    };
    if !version_ok {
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

/// Apply a structured bundle (CCS-303): no SQL from the remote is executed.
pub(crate) fn apply_bundle_snapshot(
    db: &crate::database::Database,
    bundle_json: &[u8],
    skills_zip: &[u8],
) -> Result<(), AppError> {
    let bundle: crate::database::sync_bundle::SyncBundle = serde_json::from_slice(bundle_json)
        .map_err(|e| AppError::Json {
            path: REMOTE_BUNDLE.to_string(),
            source: e,
        })?;
    let skills_backup = backup_current_skills()?;
    restore_skills_zip(skills_zip)?;
    if let Err(db_err) = db.import_sync_bundle(&bundle) {
        if let Err(rollback_err) = restore_skills_from_backup(&skills_backup) {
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
    Ok(())
}

fn parse_bundle(bundle_json: &[u8]) -> Result<crate::database::sync_bundle::SyncBundle, AppError> {
    serde_json::from_slice(bundle_json).map_err(|e| AppError::Json {
        path: REMOTE_BUNDLE.to_string(),
        source: e,
    })
}

/// Merge base (row hashes) of a downloaded bundle (CCS-724).
pub(crate) fn merge_base_of_bundle(
    db: &crate::database::Database,
    bundle_json: &[u8],
) -> Result<crate::database::sync_merge::MergeBase, AppError> {
    let bundle = parse_bundle(bundle_json)?;
    let pks = db.sync_primary_keys(&[&bundle])?;
    Ok(crate::database::sync_merge::base_of(&bundle, &pks))
}

/// Merge base of what this device would upload now.
pub(crate) fn merge_base_of_local(
    db: &crate::database::Database,
    resolve_keys: bool,
) -> Result<crate::database::sync_merge::MergeBase, AppError> {
    let bundle = db.export_sync_bundle_opts(resolve_keys)?;
    let pks = db.sync_primary_keys(&[&bundle])?;
    Ok(crate::database::sync_merge::base_of(&bundle, &pks))
}

fn touches_skills(tables: &std::collections::BTreeSet<String>) -> bool {
    tables.contains("skills") || tables.contains("skill_repos")
}

/// Per-entity merge of a downloaded bundle into the local data (CCS-724).
/// Returns the new merge base (the remote's rows). With `strict`, any
/// same-row conflict aborts before anything is changed.
pub(crate) fn apply_bundle_snapshot_merging(
    db: &crate::database::Database,
    bundle_json: &[u8],
    skills_zip: &[u8],
    base: Option<&crate::database::sync_merge::MergeBase>,
    resolve_keys: bool,
    strict: bool,
) -> Result<crate::database::sync_merge::MergeBase, AppError> {
    use crate::database::sync_merge;
    let remote = parse_bundle(bundle_json)?;
    if remote.format != crate::database::sync_bundle::BUNDLE_FORMAT
        || remote.version != crate::database::sync_bundle::BUNDLE_VERSION
    {
        // The import reports the incompatibility.
        db.import_sync_bundle(&remote)?;
        return Ok(sync_merge::MergeBase::new());
    }
    let local = db.export_sync_bundle_opts(resolve_keys)?;
    let pks = db.sync_primary_keys(&[&local, &remote])?;
    // An automatic merge needs a common base (this device synced with the
    // remote before) and local edits to keep; otherwise the user decides
    // (download, or overwrite the remote).
    if strict && base.is_none() {
        return Err(AppError::Message(
            "no merge base for this remote".to_string(),
        ));
    }
    let empty = sync_merge::MergeBase::new();
    let outcome = sync_merge::merge(base.unwrap_or(&empty), &local, &remote, &pks);
    // With no local changes since the base the merge is a fast-forward to
    // the remote (device-local columns and settings stay, CCS-905), so an
    // upload after a mere provider switch does not stop at a conflict.
    if strict && !outcome.conflicts.is_empty() {
        return Err(localized(
            "sync.merge_conflict",
            format!(
                "两台设备修改了相同的条目（{} 处冲突），需要手动选择保留哪一方",
                outcome.conflicts.len()
            ),
            format!(
                "Both devices changed the same entries ({} conflict(s)); choose which side to keep",
                outcome.conflicts.len()
            ),
        ));
    }
    if !outcome.conflicts.is_empty() {
        log::warn!(
            "[sync] {} same-row conflict(s) resolved in favour of the remote: {:?}",
            outcome.conflicts.len(),
            outcome.conflicts
        );
    }
    // Skill files travel as one archive: keep the local ones when only this
    // device changed skills.
    let keep_local_skills =
        touches_skills(&outcome.local_changed) && !touches_skills(&outcome.remote_changed);
    let skills_backup = if keep_local_skills {
        None
    } else {
        let backup = backup_current_skills()?;
        restore_skills_zip(skills_zip)?;
        Some(backup)
    };
    if let Err(db_err) = db.import_sync_bundle(&outcome.bundle) {
        if let Some(backup) = skills_backup {
            if let Err(rollback_err) = restore_skills_from_backup(&backup) {
                return Err(localized(
                    "sync.db_import_and_rollback_failed",
                    format!("导入数据库失败: {db_err}; 同时回滚 Skills 失败: {rollback_err}"),
                    format!(
                        "Database import failed: {db_err}; skills rollback also failed: {rollback_err}"
                    ),
                ));
            }
        }
        return Err(db_err);
    }
    Ok(sync_merge::base_of(&remote, &pks))
}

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
    let skills_backup = backup_current_skills()?;

    // Replace skills first, then import database; roll back skills on DB failure.
    restore_skills_zip(skills_zip)?;

    if let Err(db_err) = db.import_sql_string_for_sync(sql_str) {
        if let Err(rollback_err) = restore_skills_from_backup(&skills_backup) {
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

    Ok(())
}

// ─── Utilities ───────────────────────────────────────────────

/// Marker embedded in conflict errors so the UI can recognise them.
pub(crate) const SYNC_CONFLICT_MARKER: &str = "[SYNC_CONFLICT]";

/// Returns an error when the remote manifest changed since this device last
/// synced (another device uploaded in the meantime), so an upload would
/// silently discard that device's data.
///
/// * no remote manifest → no conflict (first upload)
/// * remote hash equals the last hash this device uploaded/downloaded → ok
/// * otherwise (including "never synced but remote has data") → conflict
pub(crate) fn detect_upload_conflict(
    remote_manifest: Option<&[u8]>,
    last_known_remote_hash: Option<&str>,
) -> Result<(), AppError> {
    let Some(remote) = remote_manifest else {
        return Ok(());
    };
    let remote_hash = sha256_hex(remote);
    if last_known_remote_hash == Some(remote_hash.as_str()) {
        return Ok(());
    }
    let (device, created_at) = serde_json::from_slice::<SyncManifest>(remote)
        .map(|m| (m.device_name, m.created_at))
        .unwrap_or_else(|_| ("unknown".to_string(), "unknown".to_string()));
    Err(sync_conflict_error(&device, &created_at))
}

pub(crate) fn sync_conflict_error(device: &str, created_at: &str) -> AppError {
    AppError::localized(
        "sync.conflict",
        format!(
            "{SYNC_CONFLICT_MARKER} 远端数据已在其他设备（{device}，{created_at}）上更新。为避免覆盖，已暂停上传：请先下载远端数据，或确认用本机数据覆盖远端。"
        ),
        format!(
            "{SYNC_CONFLICT_MARKER} The remote data was updated on another device ({device}, {created_at}). Upload was paused to avoid overwriting it: download the remote data first, or confirm overwriting it with this device's data."
        ),
    )
}

/// Conflicts and detected rollbacks (CCS-403) both pause auto-sync and open
/// the conflict UI; neither is ever applied silently.
pub(crate) fn is_sync_conflict(err: &AppError) -> bool {
    matches!(err, AppError::Localized { key, .. }
        if *key == "sync.conflict" || *key == "sync.rollback_detected")
}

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
            encryption: None,
            artifact_dir: None,
            sequence: None,
            schema_version: None,
            mac: None,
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

#[cfg(test)]
mod manifest_auth_tests {
    use super::*;

    #[test]
    fn mac_input_is_canonical_and_excludes_the_mac() {
        let a = br#"{"b":1,"a":{"y":2,"x":[3,{"k":1,"j":2}]},"mac":"00"}"#;
        let b = br#"{ "a": {"x": [3, {"j": 2, "k": 1}], "y": 2}, "b": 1 }"#;
        let (ca, mac) = manifest_mac_input(a).unwrap();
        let (cb, none) = manifest_mac_input(b).unwrap();
        assert_eq!(ca, cb);
        assert_eq!(mac.as_deref(), Some("00"));
        assert!(none.is_none());
        assert_eq!(ca, br#"{"a":{"x":[3,{"j":2,"k":1}],"y":2},"b":1}"#.to_vec());
    }

    #[test]
    fn snapshot_ids_are_unique_and_time_prefixed() {
        let a = new_snapshot_id(&sha256_hex(b"same"));
        let b = new_snapshot_id(&sha256_hex(b"same"));
        assert_ne!(a, b);
        assert_eq!(a.len(), SNAPSHOT_ID_LEN);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        let millis = u64::from_str_radix(&a[..12], 16).unwrap();
        assert!(millis.abs_diff(Utc::now().timestamp_millis() as u64) < 60_000);
    }

    #[test]
    fn v4_manifest_requires_encryption_and_mac() {
        let mut manifest: SyncManifest = serde_json::from_value(serde_json::json!({
            "format": PROTOCOL_FORMAT,
            "version": ENCRYPTED_MANIFEST_VERSION,
            "dbCompatVersion": DB_COMPAT_VERSION,
            "deviceName": "d",
            "createdAt": "2026-01-01T00:00:00Z",
            "artifacts": {},
            "snapshotId": "ab",
            "encryption": {
                "kdf": "argon2id", "cipher": "xchacha20poly1305", "salt": "",
                "mCost": 1, "tCost": 1, "pCost": 1, "keyCheck": ""
            }
        }))
        .unwrap();
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
        manifest.mac = Some("00".into());
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_ok());
        manifest.version = LEGACY_ENCRYPTED_MANIFEST_VERSION;
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_ok());
    }
}

#[cfg(test)]
mod conflict_tests {
    use super::*;

    fn manifest(device: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "format": "cc-switch-webdav-sync",
            "version": 2,
            "deviceName": device,
            "createdAt": "2026-01-01T00:00:00Z",
            "artifacts": {},
            "snapshotId": "s"
        }))
        .unwrap()
    }

    #[test]
    fn no_remote_is_never_a_conflict() {
        assert!(detect_upload_conflict(None, None).is_ok());
    }

    #[test]
    fn unchanged_remote_is_not_a_conflict() {
        let m = manifest("laptop");
        let hash = sha256_hex(&m);
        assert!(detect_upload_conflict(Some(&m), Some(&hash)).is_ok());
    }

    #[test]
    fn changed_or_unknown_remote_is_a_conflict() {
        let mine = manifest("laptop");
        let theirs = manifest("desktop");
        let err = detect_upload_conflict(Some(&theirs), Some(&sha256_hex(&mine))).unwrap_err();
        assert!(is_sync_conflict(&err));
        assert!(err.to_string().contains(SYNC_CONFLICT_MARKER));
        assert!(is_sync_conflict(
            &detect_upload_conflict(Some(&theirs), None).unwrap_err()
        ));
    }
}
