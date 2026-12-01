//! Transport-independent sync engine.
//!
//! WebDAV and S3 only differ in how bytes are stored; everything else —
//! conflict detection (CCS-118), end-to-end encryption (CCS-301), artifact
//! verification and application — lives here and is shared through the
//! [`SyncTransport`] trait. Paths given to a transport are relative to the
//! sync profile directory (e.g. `manifest.json`, `snapshots/<id>/db.sql`).
//!
//! Remote layout (CCS-406/CCS-522):
//! * `snapshots/<id>/` — immutable snapshot: the artifacts, then its own
//!   `manifest.json` (written last, marks the snapshot complete);
//! * `manifest.json` — a copy of the current snapshot's manifest pointing at
//!   it via `artifactDir`. Writing it is the single commit point, done with
//!   a conditional write where the backend supports it and verified by
//!   reading it back.
//!
//! Snapshot history is derived from listing `snapshots/`, and retention
//! prunes old snapshots and abandoned partial uploads after each commit.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::AppError;

use super::sync_crypto::{self, SyncCrypto};
use super::sync_protocol::{
    apply_bundle_snapshot, apply_snapshot, build_local_snapshot, detect_upload_conflict, localized,
    manifest_mac_input, sha256_hex, sync_conflict_error, validate_artifact_size_limit,
    validate_manifest_compat, verify_artifact, ArtifactMeta, ConditionalPutOutcome,
    PutPrecondition, RemoteLayout, SyncManifest, ENCRYPTED_MANIFEST_VERSION, MAX_MANIFEST_BYTES,
    MAX_SYNC_ARTIFACT_BYTES, REMOTE_BUNDLE, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
    SYNC_CONFLICT_MARKER,
};

/// Storage primitives of a sync backend, rooted at the profile directory.
#[allow(async_fn_in_trait)]
pub(crate) trait SyncTransport {
    /// Short name used in error keys and logs (`webdav`, `s3`).
    fn name(&self) -> &'static str;
    /// Stable identity of the remote location (used for local sync state).
    fn remote_key(&self) -> String;
    /// Make sure the directory `rel_dir` (relative, may be empty) exists.
    async fn ensure_dir(&self, rel_dir: &str) -> Result<(), AppError>;
    async fn put(&self, rel: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError>;
    /// Conditional write (`If-Match` / `If-None-Match: *`).
    async fn put_if(
        &self,
        rel: &str,
        bytes: Vec<u8>,
        content_type: &str,
        precondition: &PutPrecondition,
    ) -> Result<ConditionalPutOutcome, AppError>;
    /// `None` when the object does not exist.
    async fn get(
        &self,
        rel: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError>;
    async fn etag(&self, rel: &str) -> Result<Option<String>, AppError>;
    /// Names of the direct children (files and directories) of `rel_dir`;
    /// empty when it does not exist.
    async fn list_dir(&self, rel_dir: &str) -> Result<Vec<String>, AppError>;
    /// Delete a file, or a (now empty) directory when `rel` ends with `/`.
    /// Missing objects are not an error.
    async fn delete(&self, rel: &str) -> Result<(), AppError>;
}

/// Directory holding the immutable snapshots.
pub(crate) const SNAPSHOTS_DIR: &str = "snapshots";
/// Number of snapshots kept on the remote.
pub(crate) const MAX_REMOTE_SNAPSHOTS: usize = 5;
/// Partial uploads (no snapshot manifest yet) younger than this are assumed
/// to be in flight on another device and are not pruned.
const INCOMPLETE_SNAPSHOT_GRACE_MS: u64 = 6 * 60 * 60 * 1000;
/// Upper bound of snapshot directories inspected per listing.
const MAX_SCANNED_SNAPSHOTS: usize = 200;

/// One remote snapshot, newest first in listings.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RemoteSnapshotHistoryEntry"))]
#[serde(rename_all = "camelCase")]
pub struct SnapshotHistoryEntry {
    pub snapshot_id: String,
    pub created_at: String,
    pub device_name: String,
    #[serde(default)]
    pub encrypted: bool,
}

// ─── Sync apply lock (CCS-413) ───────────────────────────────

/// One process-wide lock for every sync operation. WebDAV and S3 apply to
/// the same database and skills directory, so they must never interleave.
pub fn sync_apply_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

// ─── Local sync state (CCS-403) ──────────────────────────────

/// What this device last saw of one remote; used for rollback detection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoteSyncState {
    /// Highest manifest sequence uploaded or applied by this device.
    #[serde(default)]
    pub last_sequence: u64,
    /// Hash of the manifest with `last_sequence`.
    #[serde(default)]
    pub last_manifest_hash: Option<String>,
    /// An authenticated (MAC'd) manifest was seen: legacy unauthenticated
    /// encrypted manifests are no longer accepted from this remote.
    #[serde(default)]
    pub authenticated: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SyncStateFile {
    #[serde(default)]
    remotes: BTreeMap<String, RemoteSyncState>,
}

fn sync_state_path() -> PathBuf {
    crate::config::get_app_config_dir().join("sync_state.json")
}

fn read_state_file() -> SyncStateFile {
    std::fs::read(sync_state_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(crate) fn load_remote_state(remote_key: &str) -> RemoteSyncState {
    read_state_file()
        .remotes
        .get(remote_key)
        .cloned()
        .unwrap_or_default()
}

fn save_remote_state(remote_key: &str, state: RemoteSyncState) -> Result<(), AppError> {
    let mut file = read_state_file();
    file.remotes.insert(remote_key.to_string(), state);
    let bytes =
        serde_json::to_vec_pretty(&file).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write_with_mode(&sync_state_path(), &bytes, 0o600)
}

/// Record a manifest this device uploaded or applied; never lowers the
/// remembered sequence.
fn remember_manifest(remote_key: &str, manifest: &SyncManifest, hash: &str) {
    let mut state = load_remote_state(remote_key);
    let sequence = manifest.sequence.unwrap_or(0);
    if sequence >= state.last_sequence {
        state.last_sequence = sequence;
        state.last_manifest_hash = Some(hash.to_string());
    }
    state.authenticated |= manifest.mac.is_some();
    if let Err(e) = save_remote_state(remote_key, state) {
        log::warn!("[sync] Failed to persist local sync state: {e}");
    }
}

/// Row hashes of the snapshot last uploaded to / applied from a remote: the
/// base of the per-entity merge (CCS-724), kept in the database itself.
fn remember_merge_base(
    db: &crate::database::Database,
    remote_key: &str,
    base: crate::database::sync_merge::MergeBase,
) {
    if let Err(e) = db.set_sync_merge_base(remote_key, &base) {
        log::warn!("[sync] Failed to persist the merge base: {e}");
    }
}

/// How a downloaded bundle is applied (CCS-724).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApplyMode {
    /// Replace the local data (restoring a chosen snapshot).
    Replace,
    /// Per-entity merge; same-row conflicts take the remote row.
    Merge,
    /// Per-entity merge that refuses any same-row conflict (automatic
    /// merge before an upload).
    MergeStrict,
}

pub(crate) fn rollback_error(remote_sequence: u64, last_sequence: u64) -> AppError {
    localized(
        "sync.rollback_detected",
        format!(
            "{SYNC_CONFLICT_MARKER} 远端快照（序号 {remote_sequence}）早于本机上次同步的快照（序号 {last_sequence}），可能被回滚、重放或由旧版本写入，已拒绝应用。请确认后用本机数据覆盖远端。"
        ),
        format!(
            "{SYNC_CONFLICT_MARKER} The remote snapshot (sequence {remote_sequence}) is older than the one this device last synced (sequence {last_sequence}); it may have been rolled back, replayed or written by an older version, so it was not applied. Review it and overwrite the remote with this device's data if appropriate."
        ),
    )
}

fn remote_schema_newer_error(remote: i64) -> AppError {
    localized(
        "sync.remote_schema_newer",
        format!(
            "远端数据来自更新版本的 CC Switch（数据库版本 {remote}，本机 {}）。为避免丢失新版本的数据，已拒绝上传：请先在本设备上更新 CC Switch。",
            crate::database::SCHEMA_VERSION
        ),
        format!(
            "The remote data was written by a newer CC Switch (schema v{remote}, this device v{}). Upload was refused so that data is not lost: update CC Switch on this device first.",
            crate::database::SCHEMA_VERSION
        ),
    )
}

fn manifest_auth_failed_error() -> AppError {
    localized(
        "sync.manifest_auth_failed",
        "远端 manifest 认证失败（数据被篡改或口令不匹配），未应用任何远端数据",
        "The remote manifest failed authentication (tampered data or mismatched passphrase); no remote data was applied.",
    )
}

fn snapshot_dir(snapshot_id: &str) -> String {
    format!("{SNAPSHOTS_DIR}/{snapshot_id}")
}

pub(crate) fn is_valid_snapshot_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Creation time (unix ms) encoded in snapshot ids written by this version
/// (`<12 hex ms><random>`, 44 chars); `None` for older content-hash ids.
fn snapshot_id_created_ms(id: &str) -> Option<u64> {
    if id.len() != super::sync_protocol::SNAPSHOT_ID_LEN {
        return None;
    }
    u64::from_str_radix(id.get(..12)?, 16).ok()
}

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

/// Path of `name` for a manifest, honouring `artifactDir`.
fn artifact_path(manifest: &SyncManifest, name: &str) -> Result<String, AppError> {
    match manifest.artifact_dir.as_deref() {
        None | Some("") => Ok(name.to_string()),
        Some(dir) => {
            let id = dir.strip_prefix("snapshots/").unwrap_or("");
            if !is_valid_snapshot_id(id) {
                return Err(localized(
                    "sync.manifest_artifact_dir_invalid",
                    format!("manifest 中的 artifactDir 无效: {dir}"),
                    format!("Invalid artifactDir in manifest: {dir}"),
                ));
            }
            Ok(format!("{dir}/{name}"))
        }
    }
}

/// Result of a successful upload.
#[derive(Debug)]
pub(crate) struct UploadOutcome {
    pub manifest_hash: String,
    pub etag: Option<String>,
    /// Another device's rows were merged into the local database before the
    /// upload (CCS-1018): the caller re-syncs the live files and the UI.
    pub merged_remote: bool,
}

/// Options of [`upload_with`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct UploadOptions<'a> {
    /// Hash of the remote manifest this device last uploaded/downloaded.
    pub last_known_remote_hash: Option<&'a str>,
    /// Overwrite a remote that changed on another device.
    pub force: bool,
    /// Explicit "re-initialise remote" (CCS-404): re-key the remote with
    /// this device's passphrase (or make it plaintext when none is set) and
    /// drop the snapshot history encrypted with the old key. Implies `force`.
    pub reinitialize: bool,
}

/// A parsed remote manifest.
pub(crate) struct RemoteManifest {
    pub manifest: SyncManifest,
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
}

fn content_type_for(name: &str, encrypted: bool) -> &'static str {
    if encrypted {
        return "application/octet-stream";
    }
    match name {
        n if n.ends_with(".sql") => "application/sql",
        n if n.ends_with(".zip") => "application/zip",
        n if n.ends_with(".json") => "application/json",
        _ => "application/octet-stream",
    }
}

pub(crate) async fn fetch_manifest<T: SyncTransport>(
    transport: &T,
) -> Result<Option<RemoteManifest>, AppError> {
    let Some((bytes, etag)) = transport.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await? else {
        return Ok(None);
    };
    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })?;
    Ok(Some(RemoteManifest {
        manifest,
        bytes,
        etag,
    }))
}

/// Upload the local snapshot. Unless `force` is set, refuses with a conflict
/// error when the remote changed since `last_known_remote_hash`.
#[cfg(test)]
pub(crate) async fn upload<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    last_known_remote_hash: Option<&str>,
    force: bool,
) -> Result<UploadOutcome, AppError> {
    upload_with(
        transport,
        db,
        UploadOptions {
            last_known_remote_hash,
            force,
            reinitialize: false,
        },
    )
    .await
}

fn conflict_from_manifest_bytes(bytes: Option<&[u8]>) -> AppError {
    let (device, created_at) = bytes
        .and_then(|b| serde_json::from_slice::<SyncManifest>(b).ok())
        .map(|m| (m.device_name, m.created_at))
        .unwrap_or_else(|| ("unknown".to_string(), "unknown".to_string()));
    sync_conflict_error(&device, &created_at)
}

/// Upload: write the snapshot into its own immutable directory, then commit
/// it by replacing the root manifest (conditionally where supported).
pub(crate) async fn upload_with<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    options: UploadOptions<'_>,
) -> Result<UploadOutcome, AppError> {
    transport.ensure_dir("").await?;

    let (remote_bytes, remote_etag) =
        match transport.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await? {
            Some((bytes, etag)) => (Some(bytes), etag),
            None => (None, None),
        };
    let mut merged_remote = false;
    if !options.force && !options.reinitialize {
        if let Err(conflict) =
            detect_upload_conflict(remote_bytes.as_deref(), options.last_known_remote_hash)
        {
            // CCS-724: the remote changed on another device. When the two
            // sides edited different entities, merge the remote in and upload
            // the result; a same-row conflict still asks the user.
            let merged = match remote_bytes.as_deref().map(|bytes| {
                serde_json::from_slice::<SyncManifest>(bytes).map(|manifest| RemoteManifest {
                    manifest,
                    bytes: bytes.to_vec(),
                    etag: remote_etag.clone(),
                })
            }) {
                Some(Ok(remote)) if remote.manifest.artifacts.contains_key(REMOTE_BUNDLE) => {
                    download_and_apply_inner(
                        transport,
                        db,
                        &remote,
                        RemoteLayout::Current,
                        true,
                        ApplyMode::MergeStrict,
                    )
                    .await
                }
                _ => Err(AppError::Message(
                    "the remote has no structured bundle to merge".to_string(),
                )),
            };
            if let Err(e) = merged {
                log::info!("[{}] Automatic merge not possible: {e}", transport.name());
                return Err(conflict);
            }
            log::info!(
                "[{}] Merged remote changes from another device before uploading",
                transport.name()
            );
            merged_remote = true;
        }
    }
    let remote_manifest = remote_bytes
        .as_deref()
        .and_then(|b| serde_json::from_slice::<SyncManifest>(b).ok());

    // CCS-521: never overwrite data written by a newer schema, even when
    // forced or re-initialising: this version would drop what it does not
    // know about.
    if let Some(remote_schema) = remote_manifest.as_ref().and_then(|m| m.schema_version) {
        if remote_schema > i64::from(crate::database::SCHEMA_VERSION) {
            return Err(remote_schema_newer_error(remote_schema));
        }
    }

    let crypto = sync_crypto::for_upload(
        remote_manifest.as_ref().and_then(|m| m.encryption.as_ref()),
        options.reinitialize,
    )?;

    let remote_key = transport.remote_key();
    let state = load_remote_state(&remote_key);
    let sequence = remote_manifest
        .as_ref()
        .and_then(|m| m.sequence)
        .unwrap_or(0)
        .max(state.last_sequence)
        + 1;

    let snapshot = build_local_snapshot(db, crypto.as_ref(), sequence)?;
    let encrypted = crypto.is_some();
    let snapshot_id = snapshot.manifest.snapshot_id.clone();
    let dir = snapshot_dir(&snapshot_id);

    // 1. Immutable snapshot directory; its manifest last marks it complete.
    transport.ensure_dir(SNAPSHOTS_DIR).await?;
    transport.ensure_dir(&dir).await?;
    for (name, bytes) in snapshot.artifacts {
        transport
            .put(
                &format!("{dir}/{name}"),
                bytes,
                content_type_for(&name, encrypted),
            )
            .await?;
    }
    transport
        .put(
            &format!("{dir}/{REMOTE_MANIFEST}"),
            snapshot.manifest_bytes.clone(),
            "application/json",
        )
        .await?;

    // 2. Commit: replace the root manifest only if it is still the one we
    //    based this upload on.
    let precondition = match (&remote_bytes, &remote_etag) {
        (None, _) => Some(PutPrecondition::IfNoneMatch),
        // Weak ETags cannot be used with If-Match (strong comparison).
        (Some(_), Some(etag)) if !etag.starts_with("W/") => {
            Some(PutPrecondition::IfMatch(etag.clone()))
        }
        _ => None,
    };
    let outcome = match &precondition {
        Some(pre) => {
            transport
                .put_if(
                    REMOTE_MANIFEST,
                    snapshot.manifest_bytes.clone(),
                    "application/json",
                    pre,
                )
                .await?
        }
        None => ConditionalPutOutcome::Unsupported,
    };
    let outcome = if outcome == ConditionalPutOutcome::PreconditionFailed {
        let current = transport
            .get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES)
            .await?
            .map(|(b, _)| b);
        if current != remote_bytes {
            return Err(conflict_from_manifest_bytes(current.as_deref()));
        }
        // The root is still the one we based on: the server's ETag handling
        // is unreliable (e.g. ETag changes on read). Use the fallback.
        log::warn!(
            "[{}] Conditional write rejected although the remote is unchanged; falling back to write-then-verify",
            transport.name()
        );
        ConditionalPutOutcome::Unsupported
    } else {
        outcome
    };
    if outcome == ConditionalPutOutcome::Unsupported {
        // Fallback: narrow the race window by re-checking right before
        // the write, then verify by reading back below.
        let current = transport
            .get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES)
            .await?
            .map(|(b, _)| b);
        if current != remote_bytes {
            return Err(conflict_from_manifest_bytes(current.as_deref()));
        }
        transport
            .put(
                REMOTE_MANIFEST,
                snapshot.manifest_bytes.clone(),
                "application/json",
            )
            .await?;
    }

    // 3. Verify: another device may have committed concurrently (backends
    //    without conditional writes). The loser gets a conflict; the remote
    //    stays consistent because a manifest only references complete,
    //    immutable snapshot directories.
    let committed = transport
        .get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES)
        .await?
        .map(|(b, _)| b);
    if committed.as_deref() != Some(snapshot.manifest_bytes.as_slice()) {
        return Err(conflict_from_manifest_bytes(committed.as_deref()));
    }

    remember_manifest(&remote_key, &snapshot.manifest, &snapshot.manifest_hash);
    match super::sync_protocol::merge_base_of_local(db, encrypted) {
        Ok(base) => remember_merge_base(db, &remote_key, base),
        Err(e) => log::warn!("[sync] Failed to compute the merge base: {e}"),
    }

    // 4. Retention (CCS-522), best-effort.
    if let Err(e) = prune_snapshots(transport, &snapshot_id, options.reinitialize).await {
        log::warn!("[{}] Failed to prune old snapshots: {e}", transport.name());
    }

    let etag = match transport.etag(REMOTE_MANIFEST).await {
        Ok(e) => e,
        Err(e) => {
            log::debug!(
                "[{}] Failed to fetch ETag after upload: {e}",
                transport.name()
            );
            None
        }
    };
    Ok(UploadOutcome {
        manifest_hash: snapshot.manifest_hash,
        etag,
        merged_remote,
    })
}

/// Check that a remote manifest may be trusted before anything is fetched:
/// plaintext remotes are refused once a passphrase is set, encrypted ones
/// must unlock and (v4+) carry a valid MAC; legacy unauthenticated manifests
/// are refused once this remote served an authenticated one.
fn authenticate_manifest(
    remote: &RemoteManifest,
    state: &RemoteSyncState,
) -> Result<Option<SyncCrypto>, AppError> {
    let manifest = &remote.manifest;
    let Some(info) = manifest.encryption.as_ref() else {
        if sync_crypto::load_passphrase()?.is_some() {
            return Err(sync_crypto::remote_unencrypted_error());
        }
        return Ok(None);
    };
    let crypto = sync_crypto::for_download(Some(info))?.ok_or_else(|| {
        // for_download only returns None for plaintext manifests.
        sync_crypto::passphrase_required_error()
    })?;
    if manifest.version >= ENCRYPTED_MANIFEST_VERSION {
        let (canonical, mac) = manifest_mac_input(&remote.bytes)?;
        let ok = mac
            .map(|mac| crypto.verify_manifest_mac(&canonical, &mac))
            .unwrap_or(false);
        if !ok {
            return Err(manifest_auth_failed_error());
        }
    } else if state.authenticated {
        // Downgrade to an unauthenticated (pre-CCS-403) manifest.
        return Err(rollback_error(
            manifest.sequence.unwrap_or(0),
            state.last_sequence,
        ));
    }
    Ok(Some(crypto))
}

/// A manifest older than what this device already saw is a rollback or a
/// replay: never apply it silently.
fn check_rollback(remote: &RemoteManifest, state: &RemoteSyncState) -> Result<(), AppError> {
    let Some(sequence) = remote.manifest.sequence else {
        // Legacy manifests carry no sequence; encrypted ones are handled in
        // `authenticate_manifest`, plaintext ones are unauthenticated anyway.
        return Ok(());
    };
    let replaced_same_sequence = sequence == state.last_sequence
        && state
            .last_manifest_hash
            .as_deref()
            .is_some_and(|h| h != sha256_hex(&remote.bytes));
    if sequence < state.last_sequence || replaced_same_sequence {
        return Err(rollback_error(sequence, state.last_sequence));
    }
    Ok(())
}

/// Download, verify, decrypt (when encrypted) and apply the snapshot that
/// `remote` describes. Every artifact is fetched and decrypted before
/// anything is applied, so a wrong passphrase or a corrupt artifact leaves
/// local data untouched.
pub(crate) async fn download_and_apply<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    remote: &RemoteManifest,
    layout: RemoteLayout,
) -> Result<(), AppError> {
    download_and_apply_inner(transport, db, remote, layout, true, ApplyMode::Merge).await
}

async fn download_and_apply_inner<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    remote: &RemoteManifest,
    layout: RemoteLayout,
    check_sequence: bool,
    mode: ApplyMode,
) -> Result<(), AppError> {
    let manifest = &remote.manifest;
    validate_manifest_compat(manifest, layout)?;
    let remote_key = transport.remote_key();
    let state = load_remote_state(&remote_key);
    let crypto = authenticate_manifest(remote, &state)?;
    if check_sequence {
        check_rollback(remote, &state)?;
    }

    let skills_zip =
        fetch_artifact(transport, manifest, REMOTE_SKILLS_ZIP, crypto.as_ref()).await?;

    // Prefer the structured bundle (CCS-303); fall back to db.sql for
    // remotes written by older clients.
    if manifest.artifacts.contains_key(REMOTE_BUNDLE) {
        let bundle = fetch_artifact(transport, manifest, REMOTE_BUNDLE, crypto.as_ref()).await?;
        let new_base = if mode == ApplyMode::Replace {
            apply_bundle_snapshot(db, &bundle, &skills_zip)?;
            None
        } else {
            Some(super::sync_protocol::apply_bundle_snapshot_merging(
                db,
                &bundle,
                &skills_zip,
                db.sync_merge_base(&remote_key).as_ref(),
                crypto.is_some(),
                mode == ApplyMode::MergeStrict,
            )?)
        };
        let base = match new_base {
            Some(base) => base,
            None => super::sync_protocol::merge_base_of_bundle(db, &bundle)?,
        };
        remember_merge_base(db, &remote_key, base);
    } else {
        let db_sql = fetch_artifact(transport, manifest, REMOTE_DB_SQL, crypto.as_ref()).await?;
        apply_snapshot(db, &db_sql, &skills_zip)?;
    }
    remember_manifest(&remote_key, manifest, &sha256_hex(&remote.bytes));
    Ok(())
}

pub(crate) async fn fetch_artifact<T: SyncTransport>(
    transport: &T,
    manifest: &SyncManifest,
    name: &str,
    crypto: Option<&SyncCrypto>,
) -> Result<Vec<u8>, AppError> {
    let path = artifact_path(manifest, name)?;
    let bytes = fetch_verified(transport, &manifest.artifacts, name, &path).await?;
    match crypto {
        Some(crypto) => crypto.open_artifact(manifest.version, &manifest.snapshot_id, name, &bytes),
        None => Ok(bytes),
    }
}

async fn fetch_verified<T: SyncTransport>(
    transport: &T,
    artifacts: &BTreeMap<String, ArtifactMeta>,
    name: &str,
    path: &str,
) -> Result<Vec<u8>, AppError> {
    let meta = artifacts.get(name).ok_or_else(|| {
        localized(
            "sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {name}"),
            format!("Manifest missing artifact: {name}"),
        )
    })?;
    validate_artifact_size_limit(name, meta.size)?;
    let (bytes, _) = transport
        .get(path, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {name}"),
                format!("Remote artifact file missing: {name}"),
            )
        })?;
    verify_artifact(&bytes, name, meta)?;
    Ok(bytes)
}

// ─── Snapshot listing and retention (CCS-522) ────────────────

struct ScannedSnapshot {
    id: String,
    /// `None` = no (valid) snapshot manifest: an incomplete upload.
    manifest: Option<SyncManifest>,
}

fn newest_first(a: &SyncManifest, b: &SyncManifest) -> std::cmp::Ordering {
    (b.sequence.unwrap_or(0), &b.created_at).cmp(&(a.sequence.unwrap_or(0), &a.created_at))
}

async fn scan_snapshots<T: SyncTransport>(transport: &T) -> Result<Vec<ScannedSnapshot>, AppError> {
    let mut ids: Vec<String> = transport
        .list_dir(SNAPSHOTS_DIR)
        .await?
        .into_iter()
        .filter(|id| is_valid_snapshot_id(id))
        .collect();
    ids.sort();
    ids.dedup();
    // Newest ids (time-prefixed) sort last; inspect those first.
    ids.reverse();
    ids.truncate(MAX_SCANNED_SNAPSHOTS);
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let path = format!("{}/{REMOTE_MANIFEST}", snapshot_dir(&id));
        let manifest = transport
            .get(&path, MAX_MANIFEST_BYTES)
            .await?
            .and_then(|(bytes, _)| serde_json::from_slice::<SyncManifest>(&bytes).ok())
            .filter(|m| m.snapshot_id == id);
        out.push(ScannedSnapshot { id, manifest });
    }
    Ok(out)
}

/// Delete snapshots beyond the newest [`MAX_REMOTE_SNAPSHOTS`] and stale
/// incomplete uploads. `keep_id` (the snapshot just committed) is always
/// kept; with `only_keep` everything else is deleted (re-initialisation).
async fn prune_snapshots<T: SyncTransport>(
    transport: &T,
    keep_id: &str,
    only_keep: bool,
) -> Result<(), AppError> {
    let scanned = scan_snapshots(transport).await?;
    let mut complete: Vec<&SyncManifest> =
        scanned.iter().filter_map(|s| s.manifest.as_ref()).collect();
    complete.sort_by(|a, b| newest_first(a, b));
    let mut keep: HashSet<&str> = HashSet::from([keep_id]);
    if !only_keep {
        keep.extend(
            complete
                .iter()
                .take(MAX_REMOTE_SNAPSHOTS)
                .map(|m| m.snapshot_id.as_str()),
        );
    }
    let now = now_ms();
    for snapshot in &scanned {
        if keep.contains(snapshot.id.as_str()) {
            continue;
        }
        let deletable = snapshot.manifest.is_some()
            || only_keep
            || match snapshot_id_created_ms(&snapshot.id) {
                Some(created) => now.saturating_sub(created) > INCOMPLETE_SNAPSHOT_GRACE_MS,
                // Ids of older versions: no upload of ours can be in flight.
                None => true,
            };
        if !deletable {
            continue;
        }
        if let Err(e) = delete_snapshot(transport, &snapshot.id).await {
            log::warn!(
                "[{}] Failed to prune snapshot {}: {e}",
                transport.name(),
                snapshot.id
            );
        }
    }
    Ok(())
}

async fn delete_snapshot<T: SyncTransport>(
    transport: &T,
    snapshot_id: &str,
) -> Result<(), AppError> {
    let dir = snapshot_dir(snapshot_id);
    let mut names: Vec<String> = transport.list_dir(&dir).await.unwrap_or_default();
    for known in [REMOTE_BUNDLE, REMOTE_DB_SQL, REMOTE_SKILLS_ZIP] {
        if !names.iter().any(|n| n == known) {
            names.push(known.to_string());
        }
    }
    // The manifest goes last, so an interrupted prune still looks incomplete.
    names.retain(|n| n != REMOTE_MANIFEST && !n.contains('/') && !n.is_empty());
    for name in names {
        transport.delete(&format!("{dir}/{name}")).await?;
    }
    transport
        .delete(&format!("{dir}/{REMOTE_MANIFEST}"))
        .await?;
    transport.delete(&format!("{dir}/")).await
}

/// Complete snapshots available on the remote, newest first, derived from
/// listing `snapshots/` (each snapshot carries its own manifest).
pub(crate) async fn list_snapshots<T: SyncTransport>(
    transport: &T,
) -> Result<Vec<SnapshotHistoryEntry>, AppError> {
    let scanned = scan_snapshots(transport).await?;
    let mut complete: Vec<SyncManifest> = scanned.into_iter().filter_map(|s| s.manifest).collect();
    complete.sort_by(newest_first);
    Ok(complete
        .into_iter()
        .map(|m| SnapshotHistoryEntry {
            encrypted: m.encryption.is_some(),
            snapshot_id: m.snapshot_id,
            created_at: m.created_at,
            device_name: m.device_name,
        })
        .collect())
}

/// Download and apply snapshot `snapshot_id` from the remote history. This
/// is an explicit choice of an older snapshot, so the rollback check does
/// not apply (the manifest is still authenticated).
pub(crate) async fn restore_snapshot<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    snapshot_id: &str,
) -> Result<(), AppError> {
    if !is_valid_snapshot_id(snapshot_id) {
        return Err(localized(
            "sync.snapshot_id_invalid",
            format!("无效的快照 ID: {snapshot_id}"),
            format!("Invalid snapshot id: {snapshot_id}"),
        ));
    }
    let path = format!("{}/{REMOTE_MANIFEST}", snapshot_dir(snapshot_id));
    let (bytes, etag) = transport
        .get(&path, MAX_MANIFEST_BYTES)
        .await?
        .ok_or_else(|| {
            localized(
                "sync.snapshot_not_found",
                format!("远端不存在快照: {snapshot_id}"),
                format!("Snapshot not found on the remote: {snapshot_id}"),
            )
        })?;
    let manifest: SyncManifest =
        serde_json::from_slice(&bytes).map_err(|e| AppError::Json { path, source: e })?;
    if manifest.snapshot_id != snapshot_id {
        return Err(localized(
            "sync.snapshot_not_found",
            format!("远端不存在快照: {snapshot_id}"),
            format!("Snapshot not found on the remote: {snapshot_id}"),
        ));
    }
    let remote = RemoteManifest {
        manifest,
        bytes,
        etag,
    };
    download_and_apply_inner(
        transport,
        db,
        &remote,
        RemoteLayout::Current,
        false,
        ApplyMode::Replace,
    )
    .await
}

/// Summary of a remote manifest for the UI.
pub(crate) fn remote_info_json(
    manifest: &SyncManifest,
    layout: RemoteLayout,
    remote_path: String,
) -> serde_json::Value {
    let compatible = validate_manifest_compat(manifest, layout).is_ok();
    serde_json::json!({
        "deviceName": manifest.device_name,
        "createdAt": manifest.created_at,
        "snapshotId": manifest.snapshot_id,
        "version": manifest.version,
        "protocolVersion": manifest.version,
        "dbCompatVersion": super::sync_protocol::effective_db_compat_version(manifest, layout),
        "sequence": manifest.sequence,
        "schemaVersion": manifest.schema_version,
        "compatible": compatible,
        "encrypted": manifest.encryption.is_some(),
        "authenticated": manifest.mac.is_some(),
        "artifacts": manifest.artifacts.keys().collect::<Vec<_>>(),
        "layout": layout.as_str(),
        "remotePath": remote_path,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// In-memory transport for engine tests. Several instances can share one
    /// store (`sharing`) to model devices syncing against the same remote;
    /// `conditional` toggles If-Match support and the gates inject
    /// interleavings around the root-manifest commit (CCS-406).
    pub(crate) struct MemoryTransport {
        pub objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        pub key: String,
        pub conditional: bool,
        /// Awaited right before the root manifest is written.
        pub commit_gate: Option<Arc<tokio::sync::Barrier>>,
        /// Awaited right after a plain (non-conditional) root manifest write.
        pub verify_gate: Option<Arc<tokio::sync::Barrier>>,
    }

    impl Default for MemoryTransport {
        fn default() -> Self {
            Self {
                objects: Default::default(),
                key: format!("memory:{}", uuid::Uuid::new_v4()),
                conditional: true,
                commit_gate: None,
                verify_gate: None,
            }
        }
    }

    fn etag_of(bytes: &[u8]) -> String {
        format!("\"{}\"", sha256_hex(bytes))
    }

    impl SyncTransport for MemoryTransport {
        fn name(&self) -> &'static str {
            "memory"
        }
        fn remote_key(&self) -> String {
            self.key.clone()
        }
        async fn ensure_dir(&self, _rel_dir: &str) -> Result<(), AppError> {
            Ok(())
        }
        async fn put(&self, rel: &str, bytes: Vec<u8>, _ct: &str) -> Result<(), AppError> {
            let is_commit = rel == REMOTE_MANIFEST;
            if is_commit {
                if let Some(gate) = &self.commit_gate {
                    gate.wait().await;
                }
            }
            self.objects.lock().unwrap().insert(rel.to_string(), bytes);
            if is_commit {
                if let Some(gate) = &self.verify_gate {
                    gate.wait().await;
                }
            }
            Ok(())
        }
        async fn put_if(
            &self,
            rel: &str,
            bytes: Vec<u8>,
            _ct: &str,
            precondition: &PutPrecondition,
        ) -> Result<ConditionalPutOutcome, AppError> {
            if !self.conditional {
                return Ok(ConditionalPutOutcome::Unsupported);
            }
            if rel == REMOTE_MANIFEST {
                if let Some(gate) = &self.commit_gate {
                    gate.wait().await;
                }
            }
            let mut objects = self.objects.lock().unwrap();
            let current = objects.get(rel).map(|b| etag_of(b));
            let ok = match precondition {
                PutPrecondition::IfMatch(etag) => current.as_deref() == Some(etag.as_str()),
                PutPrecondition::IfNoneMatch => current.is_none(),
            };
            if !ok {
                return Ok(ConditionalPutOutcome::PreconditionFailed);
            }
            objects.insert(rel.to_string(), bytes);
            Ok(ConditionalPutOutcome::Written)
        }
        async fn get(
            &self,
            rel: &str,
            _max: usize,
        ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
            Ok(self
                .objects
                .lock()
                .unwrap()
                .get(rel)
                .map(|b| (b.clone(), Some(etag_of(b)))))
        }
        async fn etag(&self, rel: &str) -> Result<Option<String>, AppError> {
            Ok(self.objects.lock().unwrap().get(rel).map(|b| etag_of(b)))
        }
        async fn list_dir(&self, rel_dir: &str) -> Result<Vec<String>, AppError> {
            let prefix = format!("{}/", rel_dir.trim_end_matches('/'));
            let mut names: Vec<String> = self
                .objects
                .lock()
                .unwrap()
                .keys()
                .filter_map(|k| k.strip_prefix(&prefix))
                .filter_map(|rest| rest.split('/').next())
                .map(str::to_string)
                .collect();
            names.sort();
            names.dedup();
            Ok(names)
        }
        async fn delete(&self, rel: &str) -> Result<(), AppError> {
            self.objects.lock().unwrap().remove(rel);
            Ok(())
        }
    }

    impl MemoryTransport {
        pub(crate) fn all_bytes(&self) -> Vec<u8> {
            self.objects
                .lock()
                .unwrap()
                .values()
                .flat_map(|b| b.iter().copied())
                .collect()
        }

        /// Another device (own local sync state) on the same remote.
        pub(crate) fn sharing(&self) -> Self {
            Self {
                objects: self.objects.clone(),
                conditional: self.conditional,
                ..Self::default()
            }
        }
    }

    const SECRET_KEY: &str = "sk-e2e-PLAINTEXT-PROVIDER-KEY-123456";

    fn db_with_secret() -> crate::database::Database {
        let db = crate::database::Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p1', 'claude', 'Secret', ?1)",
            [serde_json::json!({"env": {"ANTHROPIC_AUTH_TOKEN": SECRET_KEY}}).to_string()],
        )
        .unwrap();
        drop(conn);
        db
    }

    fn contains(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|w| w == needle.as_bytes())
    }

    fn provider_count(db: &crate::database::Database) -> i64 {
        let conn = db.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM providers", [], |r| r.get(0))
            .unwrap()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn encrypted_upload_contains_no_plaintext_and_round_trips() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let transport = MemoryTransport::default();
        let source = db_with_secret();

        // Plaintext upload contains the key (baseline for the grep).
        sync_crypto::set_test_passphrase(None);
        upload(&transport, &source, None, true).await.unwrap();
        assert!(contains(&transport.all_bytes(), SECRET_KEY));

        // Encrypted upload: nothing on the remote contains the key.
        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let transport = MemoryTransport::default();
        upload(&transport, &source, None, true).await.unwrap();
        let all = transport.all_bytes();
        assert!(!contains(&all, SECRET_KEY), "plaintext key leaked");
        assert!(!contains(&all, "ANTHROPIC_AUTH_TOKEN"));
        let remote = fetch_manifest(&transport).await.unwrap().unwrap();
        assert_eq!(
            remote.manifest.version,
            super::super::sync_protocol::ENCRYPTED_MANIFEST_VERSION
        );
        assert!(remote.manifest.encryption.is_some());

        // Wrong passphrase: clear error, nothing applied.
        let target = crate::database::Database::memory().unwrap();
        sync_crypto::set_test_passphrase(Some("wrong passphrase!"));
        let err = download_and_apply(&transport, &target, &remote, RemoteLayout::Current)
            .await
            .unwrap_err();
        assert!(
            matches!(&err, AppError::Localized { key, .. } if *key == "sync.wrong_passphrase"),
            "{err}"
        );
        assert_eq!(provider_count(&target), 0);

        // No passphrase configured.
        sync_crypto::set_test_passphrase(None);
        let err = download_and_apply(&transport, &target, &remote, RemoteLayout::Current)
            .await
            .unwrap_err();
        assert!(
            matches!(&err, AppError::Localized { key, .. } if *key == "sync.passphrase_required")
        );

        // Correct passphrase restores the data.
        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        download_and_apply(&transport, &target, &remote, RemoteLayout::Current)
            .await
            .unwrap();
        assert_eq!(provider_count(&target), 1);

        // Re-upload keeps the remote's salt so other devices stay unlocked.
        let before = remote.manifest.encryption.clone().unwrap();
        upload(&transport, &source, Some(&sha256_hex(&remote.bytes)), false)
            .await
            .unwrap();
        let after = fetch_manifest(&transport).await.unwrap().unwrap();
        assert_eq!(after.manifest.encryption.unwrap().salt, before.salt);

        sync_crypto::set_test_passphrase(None);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    /// CCS-403: once a passphrase is set locally, a plaintext remote is an
    /// error (it could have been planted by anyone with storage access)
    /// instead of being applied. Inverts the former
    /// `plaintext_remote_is_still_downloadable_with_passphrase_set`.
    #[tokio::test]
    #[serial_test::serial]
    async fn plaintext_remote_is_rejected_with_passphrase_set() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let transport = MemoryTransport::default();
        sync_crypto::set_test_passphrase(None);
        upload(&transport, &db_with_secret(), None, true)
            .await
            .unwrap();

        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let remote = fetch_manifest(&transport).await.unwrap().unwrap();
        assert!(remote.manifest.encryption.is_none());
        let target = crate::database::Database::memory().unwrap();
        let err = download_and_apply(&transport, &target, &remote, RemoteLayout::Current)
            .await
            .unwrap_err();
        assert!(
            matches!(&err, AppError::Localized { key, .. } if *key == "sync.remote_unencrypted"),
            "{err}"
        );
        assert_eq!(provider_count(&target), 0, "nothing applied");
        sync_crypto::set_test_passphrase(None);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn bundle_is_preferred_and_sql_remains_supported() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        sync_crypto::set_test_passphrase(None);
        let transport = MemoryTransport::default();
        upload(&transport, &db_with_secret(), None, true)
            .await
            .unwrap();
        let remote = fetch_manifest(&transport).await.unwrap().unwrap();
        assert!(remote.manifest.artifacts.contains_key(REMOTE_BUNDLE));
        assert!(remote.manifest.artifacts.contains_key(REMOTE_DB_SQL));

        // A broken db.sql proves the bundle path was used.
        transport
            .objects
            .lock()
            .unwrap()
            .insert(REMOTE_DB_SQL.to_string(), b"garbage".to_vec());
        let target = crate::database::Database::memory().unwrap();
        // Hash check would fail for db.sql, so success means it was never read.
        download_and_apply(&transport, &target, &remote, RemoteLayout::Current)
            .await
            .unwrap();
        assert_eq!(provider_count(&target), 1);

        // Old remote (no bundle in the manifest) uses db.sql.
        let transport = MemoryTransport::default();
        upload(&transport, &db_with_secret(), None, true)
            .await
            .unwrap();
        let mut old = fetch_manifest(&transport).await.unwrap().unwrap();
        old.manifest.artifacts.remove(REMOTE_BUNDLE);
        transport.objects.lock().unwrap().remove(REMOTE_BUNDLE);
        let target = crate::database::Database::memory().unwrap();
        download_and_apply(&transport, &target, &old, RemoteLayout::Current)
            .await
            .unwrap();
        assert_eq!(provider_count(&target), 1);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    // ─── CCS-403 / 404 / 406 / 521 / 522 ─────────────────────

    struct TestHome(#[allow(dead_code)] tempfile::TempDir);

    impl TestHome {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
            Self(home)
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            sync_crypto::set_test_passphrase(None);
            std::env::remove_var("CC_SWITCH_TEST_HOME");
        }
    }

    fn error_key(err: &AppError) -> &'static str {
        err.code().unwrap_or("")
    }

    fn root_manifest(transport: &MemoryTransport) -> Vec<u8> {
        transport
            .objects
            .lock()
            .unwrap()
            .get(REMOTE_MANIFEST)
            .cloned()
            .unwrap()
    }

    fn snapshot_ids(transport: &MemoryTransport) -> HashSet<String> {
        transport
            .objects
            .lock()
            .unwrap()
            .keys()
            .filter_map(|k| k.strip_prefix("snapshots/"))
            .filter_map(|rest| rest.split('/').next())
            .map(str::to_string)
            .collect()
    }

    /// The root manifest references a complete snapshot whose files all
    /// match their recorded hashes.
    fn assert_remote_consistent(transport: &MemoryTransport) {
        let objects = transport.objects.lock().unwrap();
        let manifest: SyncManifest =
            serde_json::from_slice(objects.get(REMOTE_MANIFEST).expect("root manifest")).unwrap();
        let dir = manifest.artifact_dir.clone().expect("artifactDir");
        for (name, meta) in &manifest.artifacts {
            let bytes = objects
                .get(&format!("{dir}/{name}"))
                .unwrap_or_else(|| panic!("missing {dir}/{name}"));
            assert_eq!(sha256_hex(bytes), meta.sha256, "{dir}/{name}");
        }
        assert_eq!(
            objects.get(&format!("{dir}/{REMOTE_MANIFEST}")),
            objects.get(REMOTE_MANIFEST),
            "root manifest is a copy of the snapshot manifest"
        );
    }

    async fn download(
        transport: &MemoryTransport,
        db: &crate::database::Database,
    ) -> Result<(), AppError> {
        let remote = fetch_manifest(transport).await?.unwrap();
        download_and_apply(transport, db, &remote, RemoteLayout::Current).await
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn tampered_manifest_is_rejected_before_any_fetch() {
        let _home = TestHome::new();
        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let transport = MemoryTransport::default();
        upload(&transport, &db_with_secret(), None, true)
            .await
            .unwrap();
        let original = root_manifest(&transport);
        let target = crate::database::Database::memory().unwrap();

        // Any change to a covered field breaks the MAC.
        let mut value: serde_json::Value = serde_json::from_slice(&original).unwrap();
        value["deviceName"] = "attacker".into();
        transport
            .objects
            .lock()
            .unwrap()
            .insert(REMOTE_MANIFEST.into(), serde_json::to_vec(&value).unwrap());
        let err = download(&transport.sharing(), &target).await.unwrap_err();
        assert_eq!(error_key(&err), "sync.manifest_auth_failed", "{err}");

        // Fields unknown to this version are covered too.
        let mut value: serde_json::Value = serde_json::from_slice(&original).unwrap();
        value["futureField"] = 1.into();
        transport
            .objects
            .lock()
            .unwrap()
            .insert(REMOTE_MANIFEST.into(), serde_json::to_vec(&value).unwrap());
        let err = download(&transport.sharing(), &target).await.unwrap_err();
        assert_eq!(error_key(&err), "sync.manifest_auth_failed", "{err}");

        // Stripping the MAC is rejected as incompatible.
        let mut value: serde_json::Value = serde_json::from_slice(&original).unwrap();
        value.as_object_mut().unwrap().remove("mac");
        transport
            .objects
            .lock()
            .unwrap()
            .insert(REMOTE_MANIFEST.into(), serde_json::to_vec(&value).unwrap());
        assert!(download(&transport.sharing(), &target).await.is_err());

        // Downgrading to the legacy unauthenticated format is refused by a
        // device that has seen authenticated manifests, and cannot decrypt
        // on a fresh one (the artifacts are bound to the v4 AAD).
        value["version"] = 3.into();
        transport
            .objects
            .lock()
            .unwrap()
            .insert(REMOTE_MANIFEST.into(), serde_json::to_vec(&value).unwrap());
        let err = download(&transport, &target).await.unwrap_err();
        assert_eq!(error_key(&err), "sync.rollback_detected", "{err}");
        let err = download(&transport.sharing(), &target).await.unwrap_err();
        assert_eq!(error_key(&err), "sync.decrypt_failed", "{err}");

        assert_eq!(provider_count(&target), 0, "nothing applied");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn file_swapped_between_snapshots_is_rejected() {
        let _home = TestHome::new();
        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let transport = MemoryTransport::default();
        let source = db_with_secret();
        upload(&transport, &source, None, true).await.unwrap();
        let first: SyncManifest = serde_json::from_slice(&root_manifest(&transport)).unwrap();
        {
            let conn = source.conn.lock().unwrap();
            conn.execute("UPDATE providers SET name = 'Changed'", [])
                .unwrap();
        }
        upload(&transport, &source, None, true).await.unwrap();
        let second: SyncManifest = serde_json::from_slice(&root_manifest(&transport)).unwrap();
        assert_ne!(first.snapshot_id, second.snapshot_id);

        // Plant the first snapshot's bundle into the current snapshot.
        let first_dir = first.artifact_dir.unwrap();
        let second_dir = second.artifact_dir.unwrap();
        {
            let mut objects = transport.objects.lock().unwrap();
            let old = objects
                .get(&format!("{first_dir}/{REMOTE_BUNDLE}"))
                .unwrap()
                .clone();
            objects.insert(format!("{second_dir}/{REMOTE_BUNDLE}"), old);
        }
        let target = crate::database::Database::memory().unwrap();
        let err = download(&transport.sharing(), &target).await.unwrap_err();
        assert!(
            matches!(
                error_key(&err),
                "sync.artifact_hash_mismatch" | "sync.artifact_size_mismatch"
            ),
            "{err}"
        );

        // Rewriting the hash in the manifest to match breaks its MAC.
        {
            let mut objects = transport.objects.lock().unwrap();
            let mut value: serde_json::Value =
                serde_json::from_slice(objects.get(REMOTE_MANIFEST).unwrap()).unwrap();
            value["artifacts"][REMOTE_BUNDLE] =
                serde_json::to_value(&first.artifacts[REMOTE_BUNDLE]).unwrap();
            objects.insert(REMOTE_MANIFEST.into(), serde_json::to_vec(&value).unwrap());
        }
        let err = download(&transport.sharing(), &target).await.unwrap_err();
        assert_eq!(error_key(&err), "sync.manifest_auth_failed", "{err}");
        assert_eq!(provider_count(&target), 0);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn replayed_old_manifest_is_a_rollback() {
        let _home = TestHome::new();
        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let remote = MemoryTransport::default();
        let source = db_with_secret();
        upload(&remote, &source, None, true).await.unwrap();
        let old_manifest = root_manifest(&remote);
        upload(&remote, &source, None, true).await.unwrap();

        // Another device follows the remote up to the second snapshot.
        let device_b = remote.sharing();
        let target = crate::database::Database::memory().unwrap();
        download(&device_b, &target).await.unwrap();

        // The storage owner replays the first (still valid, MAC'd) manifest.
        remote
            .objects
            .lock()
            .unwrap()
            .insert(REMOTE_MANIFEST.into(), old_manifest.clone());
        for device in [&remote, &device_b] {
            let err = download(device, &target).await.unwrap_err();
            assert_eq!(error_key(&err), "sync.rollback_detected", "{err}");
            assert!(super::super::sync_protocol::is_sync_conflict(&err));
        }
        // An explicit restore of the old snapshot is still possible.
        let old: SyncManifest = serde_json::from_slice(&old_manifest).unwrap();
        restore_snapshot(&device_b, &target, &old.snapshot_id)
            .await
            .unwrap();
        // A forced upload heals the remote with a higher sequence.
        let healed = upload(&device_b, &target, None, true).await.unwrap();
        let after: SyncManifest = serde_json::from_slice(&root_manifest(&remote)).unwrap();
        assert_eq!(after.sequence, Some(3));
        assert_eq!(healed.manifest_hash, sha256_hex(&root_manifest(&remote)));
        download(&remote, &target).await.unwrap();
    }

    /// A remote written by the CCS-301 format: v3, AAD = artifact name, no
    /// MAC, no sequence, artifacts next to the manifest.
    fn write_legacy_v3_remote(
        transport: &MemoryTransport,
        db: &crate::database::Database,
    ) -> String {
        let crypto = SyncCrypto::create_with_cost("correct horse battery", 64, 1, 1).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let zip_path = tmp.path().join(REMOTE_SKILLS_ZIP);
        super::super::sync_protocol::zip_skills_ssot(&zip_path).unwrap();
        let plain = vec![
            (
                REMOTE_BUNDLE.to_string(),
                serde_json::to_vec(&db.export_sync_bundle().unwrap()).unwrap(),
            ),
            (
                REMOTE_DB_SQL.to_string(),
                db.export_sql_string_for_sync().unwrap().into_bytes(),
            ),
            (
                REMOTE_SKILLS_ZIP.to_string(),
                std::fs::read(&zip_path).unwrap(),
            ),
        ];
        let mut artifacts = BTreeMap::new();
        let mut objects = transport.objects.lock().unwrap();
        for (name, bytes) in plain {
            let sealed = crypto.encrypt_artifact(&name, &bytes).unwrap();
            artifacts.insert(
                name.clone(),
                ArtifactMeta {
                    sha256: sha256_hex(&sealed),
                    size: sealed.len() as u64,
                },
            );
            objects.insert(name, sealed);
        }
        let manifest = serde_json::json!({
            "format": super::super::sync_protocol::PROTOCOL_FORMAT,
            "version": 3,
            "dbCompatVersion": super::super::sync_protocol::DB_COMPAT_VERSION,
            "deviceName": "old device",
            "createdAt": "2026-01-01T00:00:00+00:00",
            "artifacts": artifacts,
            "snapshotId": "abcdef",
            "encryption": crypto.info,
        });
        let bytes = serde_json::to_vec_pretty(&manifest).unwrap();
        objects.insert(REMOTE_MANIFEST.into(), bytes.clone());
        crypto.info.salt.clone()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn existing_v3_remote_is_read_and_migrates_on_next_upload() {
        let _home = TestHome::new();
        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let transport = MemoryTransport::default();
        let salt = write_legacy_v3_remote(&transport, &db_with_secret());

        // Dual-read.
        let target = crate::database::Database::memory().unwrap();
        download(&transport, &target).await.unwrap();
        assert_eq!(provider_count(&target), 1);

        // Next regular (non-forced) upload migrates without user action.
        let last = sha256_hex(&root_manifest(&transport));
        upload(&transport, &target, Some(&last), false)
            .await
            .unwrap();
        let migrated: SyncManifest = serde_json::from_slice(&root_manifest(&transport)).unwrap();
        assert_eq!(
            migrated.version,
            super::super::sync_protocol::ENCRYPTED_MANIFEST_VERSION
        );
        assert!(migrated.mac.is_some());
        assert_eq!(migrated.encryption.unwrap().salt, salt, "same key");
        assert_remote_consistent(&transport);

        // Other devices with the same passphrase keep working.
        let other = crate::database::Database::memory().unwrap();
        download(&transport.sharing(), &other).await.unwrap();
        assert_eq!(provider_count(&other), 1);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn wrong_passphrase_upload_is_refused_and_reinit_rekeys() {
        let _home = TestHome::new();
        let device_a = MemoryTransport::default();
        sync_crypto::set_test_passphrase(Some("passphrase of device A"));
        upload(&device_a, &db_with_secret(), None, true)
            .await
            .unwrap();
        upload(&device_a, &db_with_secret(), None, true)
            .await
            .unwrap();
        let before = device_a.objects.lock().unwrap().clone();

        // Device B has another passphrase: even a forced upload is refused.
        let device_b = device_a.sharing();
        sync_crypto::set_test_passphrase(Some("passphrase of device B"));
        let err = upload(&device_b, &db_with_secret(), None, true)
            .await
            .unwrap_err();
        assert_eq!(error_key(&err), "sync.passphrase_mismatch", "{err}");
        assert_eq!(
            *device_a.objects.lock().unwrap(),
            before,
            "remote unchanged"
        );

        // Explicit re-initialisation re-keys the remote.
        upload_with(
            &device_b,
            &db_with_secret(),
            UploadOptions {
                reinitialize: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_remote_consistent(&device_b);
        let remote: SyncManifest = serde_json::from_slice(&root_manifest(&device_b)).unwrap();
        let old: SyncManifest = serde_json::from_slice(&before[REMOTE_MANIFEST]).unwrap();
        assert_ne!(
            remote.encryption.as_ref().unwrap().salt,
            old.encryption.as_ref().unwrap().salt
        );
        // History encrypted with the old key is gone.
        assert_eq!(list_snapshots(&device_b).await.unwrap().len(), 1);
        let target = crate::database::Database::memory().unwrap();
        download(&device_b, &target).await.unwrap();

        // Device A now needs the new passphrase.
        sync_crypto::set_test_passphrase(Some("passphrase of device A"));
        let err = download(&device_a, &target).await.unwrap_err();
        assert_eq!(error_key(&err), "sync.wrong_passphrase", "{err}");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn reinit_encrypts_a_plaintext_remote() {
        let _home = TestHome::new();
        let transport = MemoryTransport::default();
        upload(&transport, &db_with_secret(), None, true)
            .await
            .unwrap();
        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let target = crate::database::Database::memory().unwrap();
        let err = download(&transport, &target).await.unwrap_err();
        assert_eq!(error_key(&err), "sync.remote_unencrypted");

        upload_with(
            &transport,
            &db_with_secret(),
            UploadOptions {
                reinitialize: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(
            !contains(&transport.all_bytes(), SECRET_KEY),
            "old plaintext pruned"
        );
        download(&transport, &target).await.unwrap();
        assert_eq!(provider_count(&target), 1);
    }

    /// Two devices that are both in sync with the remote upload at the same
    /// time: exactly one commit wins, the other gets a conflict, the remote
    /// stays consistent and both snapshots are in the history.
    async fn concurrent_uploads(conditional: bool) {
        let _home = TestHome::new();
        let remote = MemoryTransport {
            conditional,
            ..Default::default()
        };
        let db_a = db_with_secret();
        let base = upload(&remote, &db_a, None, true).await.unwrap();
        let db_b = crate::database::Database::memory().unwrap();
        let mut device_b = remote.sharing();
        download(&device_b, &db_b).await.unwrap();
        {
            let conn = db_b.conn.lock().unwrap();
            conn.execute("UPDATE providers SET name = 'From B'", [])
                .unwrap();
        }

        let commit = Arc::new(tokio::sync::Barrier::new(2));
        let mut device_a = remote.sharing();
        device_a.key = remote.key.clone();
        device_a.commit_gate = Some(commit.clone());
        device_b.commit_gate = Some(commit);
        if !conditional {
            let verify = Arc::new(tokio::sync::Barrier::new(2));
            device_a.verify_gate = Some(verify.clone());
            device_b.verify_gate = Some(verify);
        }
        let (a, b) = tokio::join!(
            upload(&device_a, &db_a, Some(&base.manifest_hash), false),
            upload(&device_b, &db_b, Some(&base.manifest_hash), false),
        );
        let results = [a.as_ref().err(), b.as_ref().err()];
        let losers: Vec<&AppError> = results.iter().flatten().copied().collect();
        assert_eq!(losers.len(), 1, "exactly one writer wins: {results:?}");
        assert!(super::super::sync_protocol::is_sync_conflict(losers[0]));
        assert_remote_consistent(&remote);

        // The winner's data is what a third device downloads.
        let winner_name = if a.is_ok() { "Secret" } else { "From B" };
        let fresh = crate::database::Database::memory().unwrap();
        download(&remote.sharing(), &fresh).await.unwrap();
        let name: String = {
            let conn = fresh.conn.lock().unwrap();
            conn.query_row("SELECT name FROM providers", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(name, winner_name);

        // Both concurrent snapshots (plus the base) are in the history.
        assert_eq!(list_snapshots(&remote).await.unwrap().len(), 3);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn concurrent_uploads_with_conditional_writes() {
        concurrent_uploads(true).await;
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn concurrent_uploads_with_write_then_verify_fallback() {
        concurrent_uploads(false).await;
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn retention_prunes_old_snapshots_and_orphans() {
        let _home = TestHome::new();
        let transport = MemoryTransport::default();
        // Orphans: an abandoned partial upload from long ago, one in flight
        // right now, and a leftover of an older version without manifest.
        let old_ms = now_ms() - INCOMPLETE_SNAPSHOT_GRACE_MS - 60_000;
        let stale = format!("{old_ms:012x}{}", "a".repeat(32));
        let in_flight = format!("{:012x}{}", now_ms(), "b".repeat(32));
        let legacy = "c".repeat(64);
        {
            let mut objects = transport.objects.lock().unwrap();
            for id in [&stale, &in_flight, &legacy] {
                objects.insert(format!("snapshots/{id}/{REMOTE_BUNDLE}"), b"x".to_vec());
            }
        }
        let db = db_with_secret();
        for _ in 0..(MAX_REMOTE_SNAPSHOTS + 2) {
            upload(&transport, &db, None, true).await.unwrap();
        }
        let ids = snapshot_ids(&transport);
        assert!(!ids.contains(&stale), "stale orphan pruned");
        assert!(!ids.contains(&legacy), "legacy orphan pruned");
        assert!(ids.contains(&in_flight), "in-flight upload kept");
        let history = list_snapshots(&transport).await.unwrap();
        assert_eq!(history.len(), MAX_REMOTE_SNAPSHOTS);
        assert_eq!(ids.len(), MAX_REMOTE_SNAPSHOTS + 1);
        let root: SyncManifest = serde_json::from_slice(&root_manifest(&transport)).unwrap();
        assert_eq!(history[0].snapshot_id, root.snapshot_id);
        assert_remote_consistent(&transport);
        // history.json is no longer used.
        assert!(!transport
            .objects
            .lock()
            .unwrap()
            .contains_key("history.json"));
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn older_client_cannot_overwrite_newer_schema_remote() {
        let _home = TestHome::new();
        let transport = MemoryTransport::default();
        upload(&transport, &db_with_secret(), None, true)
            .await
            .unwrap();
        let ours: SyncManifest = serde_json::from_slice(&root_manifest(&transport)).unwrap();
        assert_eq!(
            ours.schema_version,
            Some(i64::from(crate::database::SCHEMA_VERSION))
        );
        // A remote written by the next schema version (e.g. v18 vs v17).
        let newer = {
            let mut value: serde_json::Value =
                serde_json::from_slice(&root_manifest(&transport)).unwrap();
            value["schemaVersion"] = (i64::from(crate::database::SCHEMA_VERSION) + 1).into();
            serde_json::to_vec(&value).unwrap()
        };
        transport
            .objects
            .lock()
            .unwrap()
            .insert(REMOTE_MANIFEST.into(), newer);
        let before = transport.objects.lock().unwrap().clone();

        // Downloading is allowed…
        let target = crate::database::Database::memory().unwrap();
        download(&transport.sharing(), &target).await.unwrap();
        assert_eq!(provider_count(&target), 1);
        // …overwriting is not, not even forced or re-initialised.
        for options in [
            UploadOptions {
                force: true,
                ..Default::default()
            },
            UploadOptions {
                reinitialize: true,
                ..Default::default()
            },
        ] {
            let err = upload_with(&transport, &target, options).await.unwrap_err();
            assert_eq!(error_key(&err), "sync.remote_schema_newer", "{err}");
        }
        assert_eq!(*transport.objects.lock().unwrap(), before);
    }
}
