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

use super::sync_apply::{self, ApplyTransaction};
use super::sync_crypto::{self, SyncCrypto};
use super::sync_protocol::{
    build_local_snapshot, detect_upload_conflict, localized, manifest_mac_input, sha256_hex,
    sync_conflict_error, validate_artifact_size_limit, validate_manifest_compat, verify_artifact,
    ArtifactMeta, ConditionalPutOutcome, PutPrecondition, RemoteLayout, SyncManifest,
    ENCRYPTED_MANIFEST_VERSION, MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES, REMOTE_BUNDLE,
    REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP, SYNC_CONFLICT_MARKER,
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
    let manifest_hash = sha256_hex(&remote.bytes);

    // Prefer the structured bundle (CCS-303); fall back to db.sql for
    // remotes written by older clients. Every path applies through one
    // transaction (CCS-1203); its post-apply hook records what this device
    // now has.
    let payload = if manifest.artifacts.contains_key(REMOTE_BUNDLE) {
        Payload::Bundle(fetch_artifact(transport, manifest, REMOTE_BUNDLE, crypto.as_ref()).await?)
    } else {
        Payload::Sql(fetch_artifact(transport, manifest, REMOTE_DB_SQL, crypto.as_ref()).await?)
    };
    let tx = ApplyTransaction::begin(db)
        .on_applied(|_| remember_manifest(&remote_key, manifest, &manifest_hash));
    match payload {
        Payload::Bundle(bundle) => {
            let base = if mode == ApplyMode::Replace {
                sync_apply::apply_bundle_snapshot(tx, &bundle, &skills_zip)?;
                super::sync_protocol::merge_base_of_bundle(db, &bundle)?
            } else {
                sync_apply::apply_bundle_snapshot_merging(
                    tx,
                    &bundle,
                    &skills_zip,
                    db.sync_merge_base(&remote_key).as_ref(),
                    crypto.is_some(),
                    mode == ApplyMode::MergeStrict,
                )?
            };
            remember_merge_base(db, &remote_key, base);
        }
        Payload::Sql(db_sql) => sync_apply::apply_snapshot(tx, &db_sql, &skills_zip)?,
    }
    Ok(())
}

/// The database artifact of a downloaded snapshot.
enum Payload {
    Bundle(Vec<u8>),
    Sql(Vec<u8>),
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
#[path = "sync_engine/tests.rs"]
pub(crate) mod tests;
