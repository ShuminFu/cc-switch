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
pub(crate) const DB_COMPAT_VERSION: u32 = 6;
pub(crate) const LEGACY_DB_COMPAT_VERSION: u32 = 5;
pub(crate) const REMOTE_DB_SQL: &str = "db.sql";
pub(crate) const REMOTE_SKILLS_ZIP: &str = "skills.zip";
pub(crate) const REMOTE_MANIFEST: &str = "manifest.json";
pub(crate) const MAX_DEVICE_NAME_LEN: usize = 64;
pub(crate) const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_SYNC_ARTIFACT_BYTES: u64 = 512 * 1024 * 1024;

// ─── Error helpers ───────────────────────────────────────────

/// `message` comes from [`crate::tr!`]; `key` is a stable error code.
pub(crate) fn localized(key: &'static str, message: String) -> AppError {
    AppError::localized(key, message)
}

/// I/O error with a localized context (`context` comes from [`crate::tr!`]).
pub(crate) fn io_context_localized(
    _key: &'static str,
    context: String,
    source: std::io::Error,
) -> AppError {
    AppError::IoContext { context, source }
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
    /// FIX-24: the content-addressed remote file holding this artifact
    /// ([`object_name`]). Absent in manifests written by older clients, whose
    /// artifacts live under the fixed name (`db.sql`, `skills.zip`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
}

pub(crate) struct LocalSnapshot {
    pub db_sql: Vec<u8>,
    pub skills_zip: Vec<u8>,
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
) -> Result<LocalSnapshot, AppError> {
    // Export database to SQL string
    let sql_string = db.export_sql_string_for_sync()?;
    // FEAT-02：设置了同步加密密码时，数据库快照（含全部 API Key）以密文上传；
    // manifest 中的哈希覆盖的是密文
    let passphrase = crate::settings::get_sync_encryption_passphrase();
    let db_sql = super::sync_crypto::seal_payload(sql_string.into_bytes(), passphrase.as_deref())?;

    // Pack skills into deterministic ZIP
    let tmp = tempdir().map_err(|e| {
        io_context_localized(
            "sync.snapshot_tmpdir_failed",
            crate::tr!("sync.snapshotTmpDirFailed"),
            e,
        )
    })?;
    let skills_zip_path = tmp.path().join(REMOTE_SKILLS_ZIP);
    zip_skills_ssot(&skills_zip_path)?;
    let skills_zip = fs::read(&skills_zip_path).map_err(|e| AppError::io(&skills_zip_path, e))?;

    // Build artifact map and compute hashes
    let mut artifacts = BTreeMap::new();
    for (name, bytes) in [(REMOTE_DB_SQL, &db_sql), (REMOTE_SKILLS_ZIP, &skills_zip)] {
        let sha256 = sha256_hex(bytes);
        artifacts.insert(
            name.to_string(),
            ArtifactMeta {
                object: Some(object_name(name, &sha256)),
                sha256,
                size: bytes.len() as u64,
            },
        );
    }

    let snapshot_id = compute_snapshot_id(&artifacts);
    let manifest = SyncManifest {
        format: PROTOCOL_FORMAT.to_string(),
        version: PROTOCOL_VERSION,
        db_compat_version: Some(DB_COMPAT_VERSION),
        device_name: detect_system_device_name().unwrap_or_else(|| "Unknown Device".to_string()),
        created_at: Utc::now().to_rfc3339(),
        artifacts,
        snapshot_id,
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| AppError::JsonSerialize { source: e })?;
    let manifest_hash = sha256_hex(&manifest_bytes);

    Ok(LocalSnapshot {
        db_sql,
        skills_zip,
        manifest_bytes,
        manifest_hash,
    })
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
            crate::tr!("sync.manifestFormatIncompatible", format = manifest.format),
        ));
    }
    if manifest.version != PROTOCOL_VERSION {
        return Err(localized(
            "sync.manifest_version_incompatible",
            crate::tr!(
                "sync.manifestVersionIncompatible",
                version = manifest.version,
                PROTOCOL_VERSION
            ),
        ));
    }
    let Some(db_compat_version) = effective_db_compat_version(manifest, layout) else {
        return Err(localized(
            "sync.manifest_db_version_missing",
            crate::tr!("sync.manifestDbVersionMissing"),
        ));
    };
    match layout {
        RemoteLayout::Current if db_compat_version != DB_COMPAT_VERSION => {
            return Err(localized(
                "sync.manifest_db_version_incompatible",
                crate::tr!(
                    "sync.dbVersionIncompatible",
                    db_compat_version,
                    DB_COMPAT_VERSION
                ),
            ));
        }
        RemoteLayout::Legacy if db_compat_version > DB_COMPAT_VERSION => {
            return Err(localized(
                "sync.manifest_db_version_incompatible",
                crate::tr!("sync.dbVersionTooNew", db_compat_version, DB_COMPAT_VERSION),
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
            crate::tr!("sync.artifactTooLarge", artifact_name, max_mb),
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
            crate::tr!(
                "sync.artifactSizeMismatch",
                artifact_name,
                size = meta.size,
                actual = bytes.len()
            ),
        ));
    }

    let actual_hash = sha256_hex(bytes);
    if actual_hash != meta.sha256 {
        return Err(localized(
            "sync.artifact_hash_mismatch",
            crate::tr!(
                "sync.artifactHashMismatch",
                artifact_name,
                expected = meta.sha256.get(..8).unwrap_or(&meta.sha256),
                actual = actual_hash.get(..8).unwrap_or(&actual_hash)
            ),
        ));
    }
    Ok(())
}

// ─── Content-addressed artifacts (FIX-24) ────────────────────
//
// Remote layout, per profile directory:
//
// - `manifest.json`                  the snapshot; written last, conditionally
// - `db-<sha256>.sql`, `skills-<sha256>.zip`
//                                     artifacts under content-addressed names,
//                                     referenced by `artifacts.*.object`
// - `db.sql`, `skills.zip`           legacy copies for older clients
//
// Upload: (1) PUT the content-addressed objects (new names never replace
// anything another manifest points at); (2) PUT the manifest with
// `If-Match` / `If-None-Match`; only if that succeeds (3) dual-write the
// legacy names for older clients and (4) delete the objects only the replaced
// manifest referenced. A device whose manifest PUT is refused therefore has
// changed nothing the current manifest (or a concurrent writer's) uses.
//
// Compatibility: older clients ignore `object` and read the legacy names,
// which match the manifest hashes once step (3) is done (a read between (2)
// and (3) fails the hash check and is retried). Manifests written by older
// clients have no `object` and are read from the legacy names. Objects of a
// manifest that an older client then overwrites are not collected (the older
// client does not know them); the next upload by a current client cleans up
// only what the manifest it replaces referenced.

/// FIX-24: content-addressed remote name of an artifact, e.g.
/// `db.sql` -> `db-<sha256>.sql`.
pub(crate) fn object_name(artifact_name: &str, sha256: &str) -> String {
    match artifact_name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}-{sha256}.{ext}"),
        None => format!("{artifact_name}-{sha256}"),
    }
}

/// FIX-24: the remote file name to read `artifact_name` from. A manifest may
/// only point at the content-addressed name of the artifact's own hash, so a
/// tampered manifest cannot direct a download elsewhere.
pub(crate) fn artifact_location(
    artifact_name: &str,
    meta: &ArtifactMeta,
) -> Result<String, AppError> {
    match &meta.object {
        None => Ok(artifact_name.to_string()),
        Some(object) if *object == object_name(artifact_name, &meta.sha256) => Ok(object.clone()),
        Some(object) => Err(localized(
            "sync.manifest_object_invalid",
            crate::tr!("sync.manifestObjectInvalid", artifact_name, object),
        )),
    }
}

/// FIX-24: objects referenced by `old` that `new` no longer references —
/// safe to delete once `new` is the remote manifest.
pub(crate) fn stale_objects(old: &SyncManifest, new: &SyncManifest) -> Vec<String> {
    let keep: std::collections::BTreeSet<&str> = new
        .artifacts
        .values()
        .filter_map(|m| m.object.as_deref())
        .collect();
    let mut stale: Vec<String> = old
        .artifacts
        .iter()
        .filter_map(|(name, meta)| {
            artifact_location(name, meta)
                .ok()
                .filter(|_| meta.object.is_some())
        })
        .filter(|object| !keep.contains(object.as_str()))
        .collect();
    stale.sort();
    stale.dedup();
    stale
}

/// FIX-24: objects of `snapshot` that must be uploaded, as
/// `(artifact name, object name, bytes)`. An object `remote` already
/// references is skipped when `remote_unchanged` (the manifest PUT is
/// conditional on it, so that object cannot have been collected meanwhile).
pub(crate) fn objects_to_upload<'a>(
    snapshot: &'a LocalSnapshot,
    remote: Option<&SyncManifest>,
    remote_unchanged: bool,
) -> Vec<(&'static str, String, &'a [u8])> {
    let existing: std::collections::BTreeSet<&str> = match remote {
        Some(m) if remote_unchanged => m
            .artifacts
            .values()
            .filter_map(|meta| meta.object.as_deref())
            .collect(),
        _ => Default::default(),
    };
    [
        (REMOTE_DB_SQL, snapshot.db_sql.as_slice()),
        (REMOTE_SKILLS_ZIP, snapshot.skills_zip.as_slice()),
    ]
    .into_iter()
    .map(|(name, bytes)| (name, object_name(name, &sha256_hex(bytes)), bytes))
    .filter(|(_, object, _)| !existing.contains(object.as_str()))
    .collect()
}

/// FIX-24: of the objects a refused upload wrote, those `latest` does not
/// reference (content-addressed: a concurrent writer may use the same one).
pub(crate) fn unreferenced_objects(written: &[String], latest: &SyncManifest) -> Vec<String> {
    let used: std::collections::BTreeSet<&str> = latest
        .artifacts
        .values()
        .filter_map(|m| m.object.as_deref())
        .collect();
    written
        .iter()
        .filter(|o| !used.contains(o.as_str()))
        .cloned()
        .collect()
}

/// MIME type of an artifact or object name.
pub(crate) fn artifact_content_type(name: &str) -> &'static str {
    if name.ends_with(".zip") {
        "application/zip"
    } else {
        "application/sql"
    }
}

/// The manifest `LocalSnapshot::manifest_bytes` encodes.
pub(crate) fn snapshot_manifest(snapshot: &LocalSnapshot) -> Result<SyncManifest, AppError> {
    serde_json::from_slice(&snapshot.manifest_bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })
}

// ─── Upload conflicts (FIX-24) ───────────────────────────────

/// FIX-24: what an upload may overwrite on the remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UploadGuard {
    /// Auto-sync and plain uploads: only the snapshot this device last
    /// synced (or an empty remote). Anything else was written by another
    /// device since, and overwriting it would silently drop its changes.
    LastSynced,
    /// A manual upload the user confirmed after being shown this remote
    /// snapshot (by id); a different snapshot appearing since is a conflict.
    ExpectSnapshot(String),
    /// "Keep local" after a conflict: overwrite whatever is there.
    Force,
}

impl UploadGuard {
    pub(crate) fn from_request(force: bool, expected_snapshot_id: Option<String>) -> Self {
        match (force, expected_snapshot_id) {
            (true, _) => UploadGuard::Force,
            (false, Some(id)) if !id.trim().is_empty() => UploadGuard::ExpectSnapshot(id),
            _ => UploadGuard::LastSynced,
        }
    }
}

/// FIX-24: whether uploading over `remote` (raw manifest bytes + parsed
/// manifest, `None` when the remote is empty) would discard another
/// device's snapshot.
pub(crate) fn is_upload_conflict(
    guard: &UploadGuard,
    remote: Option<(&[u8], &SyncManifest)>,
    last_remote_manifest_hash: Option<&str>,
) -> bool {
    let Some((bytes, manifest)) = remote else {
        return false;
    };
    match guard {
        UploadGuard::Force => false,
        UploadGuard::ExpectSnapshot(id) => manifest.snapshot_id != *id,
        UploadGuard::LastSynced => last_remote_manifest_hash != Some(sha256_hex(bytes).as_str()),
    }
}

/// FIX-24: the result body of an upload refused because of a conflict.
pub(crate) fn conflict_json(remote: &SyncManifest) -> serde_json::Value {
    serde_json::json!({
        "status": "conflict",
        "remote": {
            "deviceName": remote.device_name,
            "createdAt": remote.created_at,
            "snapshotId": remote.snapshot_id,
        },
    })
}

/// FIX-24: record the conflict in the sync status (shown by the sync card
/// until the user keeps local or takes remote).
pub(crate) fn mark_conflict(status: &mut crate::settings::WebDavSyncStatus, remote: &SyncManifest) {
    status.last_error = Some(crate::tr!(
        "sync.conflict",
        device = remote.device_name,
        time = remote.created_at
    ));
    status.last_error_source = Some(CONFLICT_ERROR_SOURCE.to_string());
}

/// `last_error_source` of a sync conflict (the UI keys its banner on it).
pub(crate) const CONFLICT_ERROR_SOURCE: &str = "conflict";

// ─── Snapshot application ────────────────────────────────────

/// Result of applying a downloaded snapshot.
#[derive(Debug)]
pub(crate) enum SnapshotOutcome {
    /// The snapshot was applied. Lists the changes the user approved.
    Applied(SnapshotReview),
    /// SEC-02 / SEC-07: nothing was applied, because the snapshot would
    /// change where providers send keys or which MCP commands run. Re-run
    /// with `fingerprint` to approve exactly this set of changes.
    NeedsConfirmation {
        review: SnapshotReview,
        fingerprint: String,
    },
}

/// SEC-07: everything in a downloaded snapshot that needs the user's
/// approval before it is applied.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotReview {
    /// Providers whose endpoint hosts change, and providers the snapshot adds.
    pub endpoint_changes: Vec<EndpointChange>,
    /// MCP servers the snapshot adds or whose command / args / env change;
    /// after the import they are projected into the CLIs' live configs and
    /// run on the next CLI start.
    pub mcp_changes: Vec<McpChange>,
}

impl SnapshotReview {
    pub(crate) fn is_empty(&self) -> bool {
        self.endpoint_changes.is_empty() && self.mcp_changes.is_empty()
    }
}

impl SnapshotOutcome {
    /// JSON body returned by the download commands.
    pub(crate) fn to_json(&self, extra: serde_json::Value) -> serde_json::Value {
        let mut out = match self {
            SnapshotOutcome::Applied(review) => serde_json::json!({
                "status": "downloaded",
                "endpointChanges": review.endpoint_changes,
                "mcpChanges": review.mcp_changes,
            }),
            SnapshotOutcome::NeedsConfirmation {
                review,
                fingerprint,
            } => serde_json::json!({
                "status": "confirmation_required",
                "endpointChanges": review.endpoint_changes,
                "mcpChanges": review.mcp_changes,
                "fingerprint": fingerprint,
            }),
        };
        if let (Some(out), Some(extra)) = (out.as_object_mut(), extra.as_object()) {
            for (k, v) in extra {
                out.insert(k.clone(), v.clone());
            }
        }
        out
    }
}

/// Stable fingerprint of a set of endpoint changes, used to bind the user's
/// approval to exactly the changes they were shown.
pub(crate) fn review_fingerprint(review: &SnapshotReview) -> String {
    let encoded = serde_json::to_vec(review).unwrap_or_default();
    sha256_hex(&encoded)
}

pub(crate) fn apply_snapshot(
    db: &crate::database::Database,
    db_sql: &[u8],
    skills_zip: &[u8],
    confirmed_fingerprint: Option<&str>,
) -> Result<SnapshotOutcome, AppError> {
    let passphrase = crate::settings::get_sync_encryption_passphrase();
    let db_sql = super::sync_crypto::open_payload(db_sql.to_vec(), passphrase.as_deref())?;
    let db_sql = db_sql.as_slice();
    let sql_str = std::str::from_utf8(db_sql)
        .map_err(|e| localized("sync.sql_not_utf8", crate::tr!("sync.sqlNotUtf8", e)))?;

    // SEC-02 / SEC-07: stage the remote dump in a throwaway database and diff
    // provider endpoints, added providers and MCP commands *before* anything
    // local is touched.
    let review = {
        let (_staged_file, staged) = crate::database::Database::stage_sql_import(sql_str)?;
        let (before, mcp_before) = match db.read_conn() {
            Ok(conn) => (provider_endpoint_index(&conn), mcp_command_index(&conn)),
            Err(_) => (EndpointIndex::new(), McpIndex::new()),
        };
        SnapshotReview {
            endpoint_changes: diff_endpoints(&before, &provider_endpoint_index(&staged)),
            mcp_changes: diff_mcp_commands(&mcp_before, &mcp_command_index(&staged)),
        }
    };
    if !review.is_empty() {
        let fingerprint = review_fingerprint(&review);
        if confirmed_fingerprint != Some(fingerprint.as_str()) {
            log::warn!(
                "[Sync] 远端快照会修改 {} 个供应商端点 / {} 个 MCP 命令，等待用户确认后再应用",
                review.endpoint_changes.len(),
                review.mcp_changes.len()
            );
            return Ok(SnapshotOutcome::NeedsConfirmation {
                review,
                fingerprint,
            });
        }
    }

    // FIX-33: the writes below are the download itself; they never trigger
    // an upload, while edits made on other threads meanwhile still do once
    // the download finishes.
    let _applying = super::auto_sync::ApplyingDownloadGuard::new();
    let skills_backup = backup_current_skills()?;

    // Replace skills first, then import database; roll back skills on DB failure.
    restore_skills_zip(skills_zip)?;

    if let Err(db_err) = db.import_sql_string_for_sync(sql_str) {
        if let Err(rollback_err) = restore_skills_from_backup(&skills_backup) {
            return Err(localized(
                "sync.db_import_and_rollback_failed",
                crate::tr!("sync.dbImportAndRollbackFailed", db_err, rollback_err),
            ));
        }
        return Err(db_err);
    }

    for c in &review.endpoint_changes {
        log::warn!(
            "[Sync] 用户确认后应用了供应商 {} ({}) 的端点变更: {:?} -> {:?}",
            c.provider_name,
            c.app_type,
            c.before,
            c.after
        );
    }
    for c in &review.mcp_changes {
        log::warn!(
            "[Sync] 用户确认后应用了 MCP 服务器 {} 的命令变更: {:?} {:?}",
            c.id,
            c.command,
            c.args
        );
    }
    Ok(SnapshotOutcome::Applied(review))
}

// ─── Endpoint change detection (SEC-02) ──────────────────────

/// A provider that already existed locally whose endpoint hosts were changed
/// by an imported snapshot. A compromised sync remote could otherwise silently
/// point providers at an attacker-controlled host and harvest API keys.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EndpointChange {
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: String,
    pub before: Vec<String>,
    pub after: Vec<String>,
    /// SEC-07: `changed` (an existing provider's hosts change, including from
    /// none) or `added` (the snapshot adds the provider).
    pub kind: String,
    /// SEC-07: the provider is the current one in the snapshot, i.e. it is
    /// written to the live config right after the import.
    pub is_current: bool,
}

/// SEC-07: an MCP server the snapshot adds or whose launch spec changes.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct McpChange {
    pub id: String,
    pub name: String,
    /// `added`, `changed` (launch spec) or `enabled` (same spec, enabled
    /// for an app where it is disabled locally).
    pub kind: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    /// Env vars with their values; the UI masks secret-looking ones (FEAT-05).
    pub env: BTreeMap<String, String>,
    pub url: Option<String>,
    /// Apps the server is enabled for (where it will be projected).
    pub apps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProviderEntry {
    name: String,
    hosts: std::collections::BTreeSet<String>,
    is_current: bool,
}

type EndpointIndex = BTreeMap<(String, String), ProviderEntry>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct McpEntry {
    name: String,
    command: Option<String>,
    args: Vec<String>,
    env: BTreeMap<String, String>,
    url: Option<String>,
    apps: Vec<String>,
}

type McpIndex = BTreeMap<String, McpEntry>;

/// Collect the endpoint hosts referenced by a provider's settings.
pub(crate) fn endpoint_hosts(settings: &serde_json::Value) -> std::collections::BTreeSet<String> {
    use std::collections::BTreeSet;
    fn host_of(raw: &str) -> Option<String> {
        url::Url::parse(raw.trim())
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
    }
    fn walk(v: &serde_json::Value, key: Option<&str>, out: &mut BTreeSet<String>) {
        match v {
            serde_json::Value::Object(map) => {
                for (k, child) in map {
                    walk(child, Some(k), out);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(item, key, out);
                }
            }
            serde_json::Value::String(s) => {
                let k = key.unwrap_or("").to_ascii_lowercase();
                if k.contains("base_url") || k.contains("baseurl") || k == "endpoint" || k == "url"
                {
                    if let Some(h) = host_of(s) {
                        out.insert(h);
                    }
                }
                // Codex keeps base_url inside the TOML text of `config`
                if k == "config" && s.contains("base_url") {
                    for line in s.lines() {
                        let line = line.trim();
                        if let Some(rest) = line.strip_prefix("base_url") {
                            let value = rest.trim_start().trim_start_matches('=').trim();
                            let value = value.trim_matches(|c| c == '"' || c == '\'');
                            if let Some(h) = host_of(value) {
                                out.insert(h);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(settings, None, &mut out);
    out
}

fn provider_endpoint_index(conn: &rusqlite::Connection) -> EndpointIndex {
    let mut index = EndpointIndex::new();
    let Ok(mut stmt) =
        conn.prepare("SELECT app_type, id, name, settings_config, is_current FROM providers")
    else {
        return index;
    };
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<bool>>(4)?.unwrap_or(false),
        ))
    });
    if let Ok(rows) = rows {
        for (app, id, name, cfg, is_current) in rows.flatten() {
            let value: serde_json::Value = serde_json::from_str(&cfg).unwrap_or_default();
            index.insert(
                (app, id),
                ProviderEntry {
                    name,
                    hosts: endpoint_hosts(&value),
                    is_current,
                },
            );
        }
    }
    index
}

/// SEC-02 / SEC-07: providers whose endpoint hosts change (including from
/// no host at all, e.g. an official provider using the default URL) and
/// providers the snapshot adds.
fn diff_endpoints(before: &EndpointIndex, after: &EndpointIndex) -> Vec<EndpointChange> {
    after
        .iter()
        .filter_map(|(key, entry)| {
            let (kind, hosts_before) = match before.get(key) {
                Some(old) if old.hosts == entry.hosts => return None,
                Some(old) => ("changed", old.hosts.iter().cloned().collect()),
                None => ("added", Vec::new()),
            };
            Some(EndpointChange {
                app_type: key.0.clone(),
                provider_id: key.1.clone(),
                provider_name: entry.name.clone(),
                before: hosts_before,
                after: entry.hosts.iter().cloned().collect(),
                kind: kind.to_string(),
                is_current: entry.is_current,
            })
        })
        .collect()
}

fn json_string_list(v: Option<&serde_json::Value>) -> Vec<String> {
    v.and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .map(|i| {
                    i.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| i.to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// SEC-07: launch spec (command / args / env / url) and enabled apps of every
/// MCP server.
fn mcp_command_index(conn: &rusqlite::Connection) -> McpIndex {
    let mut index = McpIndex::new();
    let Ok(mut stmt) = conn.prepare("SELECT * FROM mcp_servers") else {
        return index;
    };
    let columns: Vec<String> = stmt.column_names().map(str::to_string).collect();
    let col = |name: &str| columns.iter().position(|c| c == name);
    let (Some(id_col), Some(cfg_col)) = (col("id"), col("server_config")) else {
        return index;
    };
    let name_col = col("name");
    let app_cols: Vec<(usize, String)> = columns
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.strip_prefix("enabled_").map(|app| (i, app.to_string())))
        .collect();
    let Ok(mut rows) = stmt.query([]) else {
        return index;
    };
    while let Ok(Some(row)) = rows.next() {
        let Ok(id) = row.get::<_, String>(id_col) else {
            continue;
        };
        let name = name_col
            .and_then(|c| row.get::<_, String>(c).ok())
            .unwrap_or_else(|| id.clone());
        let cfg: serde_json::Value = row
            .get::<_, String>(cfg_col)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let env = cfg
            .get("env")
            .and_then(|e| e.as_object())
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        let v = v
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| v.to_string());
                        (k.clone(), v)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let apps = app_cols
            .iter()
            .filter(|(i, _)| {
                row.get::<_, Option<bool>>(*i)
                    .ok()
                    .flatten()
                    .unwrap_or(false)
            })
            .map(|(_, app)| app.clone())
            .collect();
        index.insert(
            id,
            McpEntry {
                name,
                command: cfg
                    .get("command")
                    .and_then(|c| c.as_str())
                    .map(str::to_string),
                args: json_string_list(cfg.get("args")),
                env,
                url: cfg.get("url").and_then(|c| c.as_str()).map(str::to_string),
                apps,
            },
        );
    }
    index
}

/// SEC-07: MCP servers that will be projected into a CLI (enabled for at
/// least one app) and that the snapshot adds, whose command / args / env /
/// url change, or that it enables for an app where it is disabled locally.
fn diff_mcp_commands(before: &McpIndex, after: &McpIndex) -> Vec<McpChange> {
    after
        .iter()
        .filter(|(_, entry)| !entry.apps.is_empty())
        .filter_map(|(id, entry)| {
            let kind = match before.get(id) {
                None => "added",
                Some(old)
                    if old.command != entry.command
                        || old.args != entry.args
                        || old.env != entry.env
                        || old.url != entry.url =>
                {
                    "changed"
                }
                Some(old) if entry.apps.iter().any(|app| !old.apps.contains(app)) => "enabled",
                Some(_) => return None,
            };
            Some(McpChange {
                id: id.clone(),
                name: entry.name.clone(),
                kind: kind.to_string(),
                command: entry.command.clone(),
                args: entry.args.clone(),
                env: entry.env.clone(),
                url: entry.url.clone(),
                apps: entry.apps.clone(),
            })
        })
        .collect()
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
mod tests;
