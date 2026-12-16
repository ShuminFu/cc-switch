//! Transport-agnostic cloud-sync engine (SVC-19).
//!
//! [`SyncTransport`] is the small set of object-store operations the sync
//! protocol needs (get / put with an `If-Match` precondition / head). The
//! protocol itself — snapshot building, the upload precondition, encryption
//! checks, artifact verification and applying a download — lives once in
//! [`upload`] and [`download`] and is shared by every transport. S3 runs on
//! it; tests drive it through [`InMemoryTransport`] so the protocol is
//! covered without network access.

use std::collections::BTreeMap;
use std::future::Future;

use crate::error::AppError;
use crate::services::operation_log::{Operation, StepOutcome};
use crate::settings::WebDavSyncStatus;

use super::sync_protocol::{
    apply_snapshot, artifact_object_name, authenticate_remote, build_snapshot,
    capture_local_fingerprint, effective_db_compat_version, ensure_local_unchanged,
    ensure_no_encryption_downgrade, evaluate_upload_precondition, is_blob_key,
    local_unchanged_since_sync, next_sequence, open_artifact, remote_changed_error,
    remote_encryption_info, run_blocking, seal_manifest, sha256_hex, upload_key, upload_passphrase,
    validate_artifact_size_limit, validate_manifest_compat, verify_artifact, ArtifactMeta,
    RemoteLayout, RemoteManifestView, SyncBaseline, SyncManifest, MAX_MANIFEST_BYTES,
    MAX_SYNC_ARTIFACT_BYTES, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
};

/// An object's bytes and ETag, or `None` when it does not exist.
pub(crate) type Fetched = Option<(Vec<u8>, Option<String>)>;

/// Result of a conditional put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PutResult {
    Stored,
    /// The precondition (`If-Match`) did not hold.
    PreconditionFailed,
}

/// Localization keys a transport reports its errors under (kept per
/// transport so existing frontend translations keep working).
pub(crate) struct TransportKeys {
    pub remote_empty: &'static str,
    pub manifest_missing_artifact: &'static str,
    pub remote_missing_artifact: &'static str,
}

/// Object-store operations used by the sync protocol. `name` is an artifact
/// name (`manifest.json`, `db.sql`, `skills.zip`) relative to the transport's
/// configured remote directory.
pub(crate) trait SyncTransport: Sync {
    /// Short name for logs ("S3", "WebDAV").
    fn label(&self) -> &'static str;
    fn keys(&self) -> &'static TransportKeys;
    /// Create the remote directory structure if needed.
    fn ensure_root(&self) -> impl Future<Output = Result<(), AppError>> + Send;
    /// Fetch an object (at most `max_bytes`) and its ETag.
    fn get(
        &self,
        name: &str,
        max_bytes: usize,
    ) -> impl Future<Output = Result<Fetched, AppError>> + Send;
    /// Store an object; with `if_match`, only if its current ETag matches.
    fn put(
        &self,
        name: &str,
        bytes: Vec<u8>,
        content_type: &str,
        if_match: Option<&str>,
    ) -> impl Future<Output = Result<PutResult, AppError>> + Send;
    /// Current ETag of an object.
    fn head(&self, name: &str) -> impl Future<Output = Result<Option<String>, AppError>> + Send;
    /// Size of an existing object (the `Content-Length` of a HEAD), `None`
    /// when it is missing or its size is unknown. A content-addressed blob
    /// of the expected size need not be uploaded again.
    fn stored_size(&self, name: &str)
        -> impl Future<Output = Result<Option<u64>, AppError>> + Send;
    /// Delete an object; a missing object is not an error. Only used to
    /// garbage-collect blobs no manifest references any more.
    fn delete(&self, name: &str) -> impl Future<Output = Result<(), AppError>> + Send;
    /// Whether `put` honours `if_match` (some S3-compatible stores do not).
    fn supports_conditional_put(&self) -> bool {
        true
    }
    /// Remote directory layout this transport reads and writes (WebDAV can
    /// also read the pre-`db-v*` legacy layout).
    fn layout(&self) -> RemoteLayout {
        RemoteLayout::Current
    }
    /// Human-readable remote location for status payloads.
    fn remote_path(&self) -> String;
    /// Whether the remote is reached over plain HTTP.
    fn insecure(&self) -> bool;
}

/// A remote manifest with its raw bytes and ETag.
pub(crate) struct RemoteSnapshot {
    pub layout: RemoteLayout,
    pub manifest: SyncManifest,
    pub manifest_bytes: Vec<u8>,
    pub manifest_etag: Option<String>,
}

/// Read and parse the remote manifest, or `None` when there is none.
pub(crate) async fn fetch_manifest<T: SyncTransport>(
    transport: &T,
) -> Result<Option<RemoteSnapshot>, AppError> {
    let Some((manifest_bytes, manifest_etag)) =
        transport.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await?
    else {
        return Ok(None);
    };
    let manifest: SyncManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;
    Ok(Some(RemoteSnapshot {
        layout: transport.layout(),
        manifest,
        manifest_bytes,
        manifest_etag,
    }))
}

/// Status payload describing a remote snapshot without downloading it
/// (shared by every transport's `fetch_remote_info`).
pub(crate) fn remote_info<T: SyncTransport>(
    transport: &T,
    status: &WebDavSyncStatus,
    snapshot: &RemoteSnapshot,
) -> serde_json::Value {
    let manifest = &snapshot.manifest;
    let compatible = validate_manifest_compat(manifest, snapshot.layout).is_ok();
    let db_compat_version = effective_db_compat_version(manifest, snapshot.layout);
    let remote_changed = evaluate_upload_precondition(
        status,
        Some(&RemoteManifestView {
            bytes: &snapshot.manifest_bytes,
            etag: snapshot.manifest_etag.as_deref(),
            manifest: None,
        }),
        false,
    )
    .is_err();
    let encryption = remote_encryption_info(manifest);
    serde_json::json!({
        "remoteChangedSinceLastSync": remote_changed,
        "insecureTransport": transport.insecure(),
        "encrypted": encryption.encrypted,
        "passphraseMatches": encryption.passphrase_matches,
        // CCS-036: a plaintext remote while encryption is on here, or an
        // encrypted one without an authenticated manifest, needs confirmation.
        "encryptionRequired": super::sync_protocol::encryption_required(),
        "authenticated": encryption.encrypted
            && manifest.version >= super::sync_protocol::CURRENT_PROTOCOL_VERSION,
        "sequence": manifest.sequence,
        "deviceName": manifest.device_name,
        "createdAt": manifest.created_at,
        "snapshotId": manifest.snapshot_id,
        "version": manifest.version,
        "protocolVersion": manifest.version,
        "dbCompatVersion": db_compat_version,
        "compatible": compatible,
        "artifacts": manifest.artifacts.keys().collect::<Vec<_>>(),
        "layout": snapshot.layout.as_str(),
        "remotePath": transport.remote_path(),
    })
}

/// What an [`upload`] did.
#[derive(Debug)]
pub(crate) enum UploadOutcome {
    /// Local content unchanged since the last sync and `skip_if_unchanged`.
    Unchanged,
    /// Uploaded; persist this baseline as the new sync status.
    Uploaded(SyncBaseline),
}

/// Upload the local snapshot through `transport`.
///
/// Unless `force`, refuses with a "remote changed" conflict when the remote
/// manifest differs from the one recorded in `status`; the manifest is
/// written last with `If-Match` on the ETag that was checked.
pub(crate) async fn upload<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    status: &WebDavSyncStatus,
    force: bool,
    skip_if_unchanged: bool,
) -> Result<UploadOutcome, AppError> {
    // SVC-23: one traced operation per sync upload.
    let op = Operation::start_async(
        "sync",
        &[
            ("transport", transport.label()),
            ("direction", "upload"),
            ("force", if force { "true" } else { "false" }),
        ],
    );
    let result = tracing::Instrument::instrument(
        upload_inner(transport, db, status, force, skip_if_unchanged, &op),
        op.span(),
    )
    .await;
    op.finish(&result);
    result
}

async fn upload_inner<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    status: &WebDavSyncStatus,
    force: bool,
    skip_if_unchanged: bool,
    op: &Operation,
) -> Result<UploadOutcome, AppError> {
    // SEC-06 / SVC-04: encrypt the artifacts when sync encryption is enabled.
    let encryption = upload_passphrase()?
        .map(|passphrase| upload_key(&passphrase))
        .transpose()?;
    // CCS-090: building reads and seals the artifacts; keep it off the worker.
    let mut snapshot = run_blocking(|| build_snapshot(db, encryption.as_ref()))?;
    let local_fingerprint = snapshot.local_fingerprint.clone();
    op.step("snapshot", StepOutcome::Ok, None);
    if skip_if_unchanged && local_unchanged_since_sync(status, &local_fingerprint) {
        op.step(
            "upload",
            StepOutcome::Skipped,
            Some("local content unchanged"),
        );
        log::debug!(
            "[{}] Local content unchanged since last sync; skipping upload",
            transport.label()
        );
        return Ok(UploadOutcome::Unchanged);
    }
    // B10-18: only an upload that will happen creates the remote directory.
    transport.ensure_root().await?;

    // Precondition: the remote must still be what this device last synced.
    let remote = transport.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await?;
    let parsed = remote
        .as_ref()
        .and_then(|(bytes, _)| serde_json::from_slice::<SyncManifest>(bytes).ok());
    let if_match = {
        let view = remote.as_ref().map(|(bytes, etag)| RemoteManifestView {
            bytes,
            etag: etag.as_deref(),
            manifest: parsed.as_ref(),
        });
        ensure_no_encryption_downgrade(parsed.as_ref(), encryption.is_some(), force)?;
        let precondition = evaluate_upload_precondition(status, view.as_ref(), force);
        op.step_result("remote_precondition", &precondition);
        precondition?
    };
    let if_match = if_match.filter(|_| transport.supports_conditional_put());
    let sequence = next_sequence(parsed.as_ref(), status);
    // Readers mid-download of the snapshot being replaced keep its blobs:
    // the next upload collects them (CCS-067).
    snapshot.manifest.previous_keys = parsed
        .as_ref()
        .map(SyncManifest::blob_keys)
        .unwrap_or_default();
    let (manifest_bytes, manifest_hash) =
        seal_manifest(&mut snapshot.manifest, sequence, encryption.as_ref())?;

    // CCS-067: artifacts go to content-addressed keys that no manifest
    // references yet, so an interrupted or losing upload never changes what
    // the current manifest points at. Blobs already on the remote (an
    // unchanged skills.zip) are not uploaded again. The manifest PUT is the
    // single commit point.
    for (name, bytes, content_type) in [
        (REMOTE_DB_SQL, snapshot.db_sql, "application/sql"),
        (REMOTE_SKILLS_ZIP, snapshot.skills_zip, "application/zip"),
    ] {
        let key = snapshot
            .manifest
            .artifacts
            .get(name)
            .and_then(|m| m.key.clone())
            .ok_or_else(|| AppError::Message(format!("artifact {name} has no key")))?;
        // A blob is reused only when its stored size matches: a truncated
        // object left by an interrupted PUT is replaced. A failed HEAD (some
        // servers reject it) just means the blob is uploaded again.
        let stored = match transport.stored_size(&key).await {
            Ok(size) => size,
            Err(e) => {
                log::debug!(
                    "[{}] HEAD of {key} failed, uploading it again: {e}",
                    transport.label()
                );
                None
            }
        };
        if stored == Some(bytes.len() as u64) {
            op.step(
                "artifact_put",
                StepOutcome::Skipped,
                Some("already on the remote"),
            );
            continue;
        }
        expect_stored(transport.put(&key, bytes, content_type, None).await?)?;
    }
    let outcome = transport
        .put(
            REMOTE_MANIFEST,
            manifest_bytes,
            "application/json",
            if_match.as_deref(),
        )
        .await?;
    op.step(
        "manifest_put",
        if outcome == PutResult::Stored {
            StepOutcome::Ok
        } else {
            StepOutcome::Error
        },
        (outcome == PutResult::PreconditionFailed).then_some("precondition failed"),
    );
    if outcome == PutResult::PreconditionFailed {
        log::warn!(
            "[{}] Manifest changed during upload (412); refusing to overwrite",
            transport.label()
        );
        return Err(remote_changed_error(None));
    }

    // Best-effort GC: blobs of the snapshot before the one just replaced
    // that neither it nor the new one references.
    if let Some(replaced) = parsed.as_ref() {
        let keep: Vec<String> = replaced
            .blob_keys()
            .into_iter()
            .chain(snapshot.manifest.blob_keys())
            .collect();
        for key in &replaced.previous_keys {
            if !is_blob_key(key) || keep.contains(key) {
                continue;
            }
            if let Err(e) = transport.delete(key).await {
                log::debug!(
                    "[{}] Failed to delete unreferenced blob {key}: {e}",
                    transport.label()
                );
            }
        }
    }

    // Fetch etag (best-effort, don't fail the upload)
    let etag = match transport.head(REMOTE_MANIFEST).await {
        Ok(e) => e,
        Err(e) => {
            log::debug!(
                "[{}] Failed to fetch ETag after upload: {e}",
                transport.label()
            );
            None
        }
    };

    Ok(UploadOutcome::Uploaded(SyncBaseline {
        manifest_hash,
        sequence: Some(sequence),
        etag,
        local_fingerprint: Some(local_fingerprint),
    }))
}

/// `Content-Length` of a HEAD response, `None` when absent or malformed.
pub(crate) fn content_length(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
}

fn expect_stored(result: PutResult) -> Result<(), AppError> {
    match result {
        PutResult::Stored => Ok(()),
        // Unconditional puts never fail a precondition; treat it as a conflict.
        PutResult::PreconditionFailed => Err(remote_changed_error(None)),
    }
}

/// Download the remote snapshot through `transport` and apply it.
///
/// Unless `force`, refuses with a "local changed" conflict when local data
/// changed since the last sync. Returns the baseline to persist.
pub(crate) async fn download<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    status: &WebDavSyncStatus,
    force: bool,
    allow_unverified: bool,
) -> Result<SyncBaseline, AppError> {
    run_blocking(|| ensure_local_unchanged(db, status, force))?;
    let snapshot = fetch_manifest(transport)
        .await?
        .ok_or_else(|| remote_empty_error(transport))?;
    download_snapshot(transport, db, snapshot, status, allow_unverified).await
}

/// What downloading the remote snapshot would change locally (SVC-27).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreview {
    pub device_name: String,
    pub created_at: String,
    pub snapshot_id: String,
    /// Per-table differences (only tables that differ); rows and key paths
    /// only, never values.
    pub tables: Vec<crate::database::sync_diff::TableDiff>,
}

impl SyncPreview {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }
}

/// Dry-run a download: fetch and verify the remote `db.sql`, load it into a
/// scratch database and diff it against the local data. Nothing local is
/// changed. `None` when the remote has no snapshot.
pub(crate) async fn preview_snapshot<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    snapshot: &RemoteSnapshot,
    status: &WebDavSyncStatus,
    allow_unverified: bool,
) -> Result<SyncPreview, AppError> {
    let manifest = &snapshot.manifest;
    validate_manifest_compat(manifest, snapshot.layout)?;
    let key = authenticate_remote(manifest, status, allow_unverified)?;
    let db_sql = download_and_verify(transport, REMOTE_DB_SQL, &manifest.artifacts).await?;
    let db_sql = open_artifact(key.as_ref(), REMOTE_DB_SQL, db_sql)?;
    let sql = String::from_utf8(db_sql).map_err(|e| {
        AppError::localized(
            "sync.preview_invalid_sql",
            format!("远端 db.sql 不是有效的 UTF-8: {e}"),
            format!("Remote db.sql is not valid UTF-8: {e}"),
        )
    })?;
    let remote = crate::database::Database::from_sync_export(&sql)?;
    let local = db.sync_view()?;
    let tables = {
        let local_conn = local
            .conn
            .lock()
            .map_err(|e| AppError::Database(e.to_string()))?;
        let remote_conn = remote
            .conn
            .lock()
            .map_err(|e| AppError::Database(e.to_string()))?;
        crate::database::sync_diff::diff_databases(&local_conn, &remote_conn)?
    };
    Ok(SyncPreview {
        device_name: manifest.device_name.clone(),
        created_at: manifest.created_at.clone(),
        snapshot_id: manifest.snapshot_id.clone(),
        tables,
    })
}

/// [`preview_snapshot`] of the transport's current manifest.
pub(crate) async fn preview<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    status: &WebDavSyncStatus,
    allow_unverified: bool,
) -> Result<Option<SyncPreview>, AppError> {
    match fetch_manifest(transport).await? {
        Some(snapshot) => preview_snapshot(transport, db, &snapshot, status, allow_unverified)
            .await
            .map(Some),
        None => Ok(None),
    }
}

/// "Nothing to download" in the transport's localization namespace.
pub(crate) fn remote_empty_error<T: SyncTransport>(transport: &T) -> AppError {
    AppError::localized(
        transport.keys().remote_empty,
        "远端没有可下载的同步数据",
        "No downloadable sync data found on the remote.",
    )
}

/// Verify, download and apply the artifacts of an already fetched manifest.
///
/// The caller has checked the local-changes precondition; `transport` must
/// address the layout the manifest was read from.
pub(crate) async fn download_snapshot<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    snapshot: RemoteSnapshot,
    status: &WebDavSyncStatus,
    allow_unverified: bool,
) -> Result<SyncBaseline, AppError> {
    // SVC-23: one traced operation per sync download.
    let op = Operation::start_async(
        "sync",
        &[
            ("transport", transport.label()),
            ("direction", "download"),
            ("layout", snapshot.layout.as_str()),
        ],
    );
    let result = tracing::Instrument::instrument(
        download_snapshot_inner(transport, db, snapshot, status, allow_unverified, &op),
        op.span(),
    )
    .await;
    op.finish(&result);
    result
}

async fn download_snapshot_inner<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    snapshot: RemoteSnapshot,
    status: &WebDavSyncStatus,
    allow_unverified: bool,
    op: &Operation,
) -> Result<SyncBaseline, AppError> {
    let RemoteSnapshot {
        layout,
        manifest,
        manifest_bytes,
        manifest_etag,
    } = snapshot;
    validate_manifest_compat(&manifest, layout)?;
    // CCS-036: refuse plaintext (with encryption on), unauthenticated and
    // rolled-back snapshots, and check the passphrase and the manifest tag,
    // before downloading artifacts.
    let key = authenticate_remote(&manifest, status, allow_unverified)?;

    let db_sql = download_and_verify(transport, REMOTE_DB_SQL, &manifest.artifacts).await?;
    let skills_zip = download_and_verify(transport, REMOTE_SKILLS_ZIP, &manifest.artifacts).await?;
    op.step("artifacts_verified", StepOutcome::Ok, None);
    // CCS-090: decryption is CPU-bound; keep it off the worker too.
    let (db_sql, skills_zip) = run_blocking(|| {
        Ok::<_, AppError>((
            open_artifact(key.as_ref(), REMOTE_DB_SQL, db_sql)?,
            open_artifact(key.as_ref(), REMOTE_SKILLS_ZIP, skills_zip)?,
        ))
    })?;

    // CCS-090: applying replaces the skills and imports the SQL; keep it off
    // the worker.
    let applied = run_blocking(|| apply_snapshot(db, &db_sql, &skills_zip));
    op.step_result("apply_snapshot", &applied);
    applied?;

    Ok(SyncBaseline {
        manifest_hash: sha256_hex(&manifest_bytes),
        sequence: manifest.sequence,
        etag: manifest_etag,
        local_fingerprint: run_blocking(|| capture_local_fingerprint(db)),
    })
}

async fn download_and_verify<T: SyncTransport>(
    transport: &T,
    artifact_name: &str,
    artifacts: &BTreeMap<String, ArtifactMeta>,
) -> Result<Vec<u8>, AppError> {
    let keys = transport.keys();
    let meta = artifacts.get(artifact_name).ok_or_else(|| {
        AppError::localized(
            keys.manifest_missing_artifact,
            format!("manifest 中缺少 artifact: {artifact_name}"),
            format!("Manifest missing artifact: {artifact_name}"),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;
    // CCS-067: the content-addressed key, or the fixed name of older clients.
    let object = artifact_object_name(artifact_name, meta)?;

    let (bytes, _) = transport
        .get(&object, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            AppError::localized(
                keys.remote_missing_artifact,
                format!("远端缺少 artifact 文件: {artifact_name}"),
                format!("Remote artifact file missing: {artifact_name}"),
            )
        })?;

    verify_artifact(&bytes, artifact_name, meta)?;
    Ok(bytes)
}

// ─── In-memory transport (tests) ─────────────────────────────

/// A transport backed by a map, with ETags that change on every write.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct InMemoryTransport {
    objects: std::sync::Mutex<BTreeMap<String, (Vec<u8>, u64)>>,
    next_etag: std::sync::atomic::AtomicU64,
    /// Names of every stored PUT, in order (tests count requests).
    puts: std::sync::Mutex<Vec<String>>,
}

#[cfg(test)]
static IN_MEMORY_KEYS: TransportKeys = TransportKeys {
    remote_empty: "memory.sync.remote_empty",
    manifest_missing_artifact: "memory.sync.manifest_missing_artifact",
    remote_missing_artifact: "memory.sync.remote_missing_artifact",
};

#[cfg(test)]
impl InMemoryTransport {
    pub(crate) fn object(&self, name: &str) -> Option<Vec<u8>> {
        self.objects
            .lock()
            .unwrap()
            .get(name)
            .map(|(b, _)| b.clone())
    }

    /// Bytes of the object the current manifest lists for `artifact`.
    pub(crate) fn artifact(&self, artifact: &str) -> Option<Vec<u8>> {
        self.object(&self.artifact_key(artifact)?)
    }

    /// Replace the object the current manifest lists for `artifact`.
    pub(crate) fn replace_artifact(&self, artifact: &str, bytes: Vec<u8>) {
        let key = self.artifact_key(artifact).expect("artifact listed");
        self.replace(&key, bytes);
    }

    fn artifact_key(&self, artifact: &str) -> Option<String> {
        let manifest: SyncManifest = serde_json::from_slice(&self.object(REMOTE_MANIFEST)?).ok()?;
        let meta = manifest.artifacts.get(artifact)?;
        Some(meta.key.clone().unwrap_or_else(|| artifact.to_string()))
    }

    pub(crate) fn delete_now(&self, name: &str) {
        self.objects.lock().unwrap().remove(name);
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.objects.lock().unwrap().keys().cloned().collect()
    }

    pub(crate) fn take_puts(&self) -> Vec<String> {
        std::mem::take(&mut *self.puts.lock().unwrap())
    }

    pub(crate) fn replace(&self, name: &str, bytes: Vec<u8>) {
        let etag = self
            .next_etag
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.objects
            .lock()
            .unwrap()
            .insert(name.to_string(), (bytes, etag + 1000));
    }
}

#[cfg(test)]
impl SyncTransport for InMemoryTransport {
    fn label(&self) -> &'static str {
        "Memory"
    }
    fn keys(&self) -> &'static TransportKeys {
        &IN_MEMORY_KEYS
    }
    async fn ensure_root(&self) -> Result<(), AppError> {
        Ok(())
    }
    async fn get(&self, name: &str, _max_bytes: usize) -> Result<Fetched, AppError> {
        Ok(self
            .objects
            .lock()
            .unwrap()
            .get(name)
            .map(|(bytes, etag)| (bytes.clone(), Some(format!("\"{etag}\"")))))
    }
    async fn put(
        &self,
        name: &str,
        bytes: Vec<u8>,
        _content_type: &str,
        if_match: Option<&str>,
    ) -> Result<PutResult, AppError> {
        let mut objects = self.objects.lock().unwrap();
        if let Some(expected) = if_match {
            let current = objects.get(name).map(|(_, etag)| format!("\"{etag}\""));
            if current.as_deref() != Some(expected) {
                return Ok(PutResult::PreconditionFailed);
            }
        }
        let etag = self
            .next_etag
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        objects.insert(name.to_string(), (bytes, etag + 1));
        self.puts.lock().unwrap().push(name.to_string());
        Ok(PutResult::Stored)
    }
    async fn stored_size(&self, name: &str) -> Result<Option<u64>, AppError> {
        Ok(self
            .objects
            .lock()
            .unwrap()
            .get(name)
            .map(|(bytes, _)| bytes.len() as u64))
    }
    async fn delete(&self, name: &str) -> Result<(), AppError> {
        self.objects.lock().unwrap().remove(name);
        Ok(())
    }
    async fn head(&self, name: &str) -> Result<Option<String>, AppError> {
        Ok(self
            .objects
            .lock()
            .unwrap()
            .get(name)
            .map(|(_, etag)| format!("\"{etag}\"")))
    }
    fn remote_path(&self) -> String {
        "/memory".to_string()
    }
    fn insecure(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::sync_protocol::{is_sync_conflict, sync_status_from_baseline};
    use std::sync::atomic::Ordering;

    /// Points the app config dir (skills SSOT) at a temp dir for the test.
    struct TestHome {
        _dir: tempfile::TempDir,
        previous: Option<std::ffi::OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self {
                _dir: dir,
                previous,
            }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn block<F: Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    #[serial_test::serial]
    fn upload_then_skip_unchanged_and_detect_remote_change() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        let status = WebDavSyncStatus::default();

        let baseline = match block(upload(&remote, &db, &status, false, false)).unwrap() {
            UploadOutcome::Uploaded(baseline) => baseline,
            other => panic!("expected an upload, got {other:?}"),
        };
        assert!(remote.object(REMOTE_MANIFEST).is_some());
        assert!(remote.artifact(REMOTE_DB_SQL).is_some());
        assert!(remote.artifact(REMOTE_SKILLS_ZIP).is_some());
        let status = sync_status_from_baseline(baseline);

        // Nothing changed locally: an auto-sync upload is skipped.
        assert!(matches!(
            block(upload(&remote, &db, &status, false, true)).unwrap(),
            UploadOutcome::Unchanged
        ));

        // Another device replaced the manifest: a non-forced upload conflicts.
        let mut manifest = remote.object(REMOTE_MANIFEST).unwrap();
        manifest.extend_from_slice(b" ");
        remote.replace(REMOTE_MANIFEST, manifest);
        let err = block(upload(&remote, &db, &status, false, false)).unwrap_err();
        assert!(is_sync_conflict(&err), "remote change is a conflict: {err}");
    }

    #[test]
    #[serial_test::serial]
    fn download_rejects_tampered_artifact() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        block(upload(
            &remote,
            &db,
            &WebDavSyncStatus::default(),
            false,
            false,
        ))
        .unwrap();

        let mut sql = remote.artifact(REMOTE_DB_SQL).unwrap();
        sql.extend_from_slice(b"\n-- tampered");
        remote.replace_artifact(REMOTE_DB_SQL, sql);

        let err = block(download(
            &remote,
            &db,
            &WebDavSyncStatus::default(),
            true,
            false,
        ))
        .expect_err("hash mismatch must be rejected before apply");
        assert!(!is_sync_conflict(&err));
    }

    /// SVC-19: remote info is computed once for every transport.
    #[test]
    #[serial_test::serial]
    fn remote_info_reports_manifest_and_remote_change() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        assert!(block(fetch_manifest(&remote)).unwrap().is_none());

        let baseline = match block(upload(
            &remote,
            &db,
            &WebDavSyncStatus::default(),
            false,
            false,
        ))
        .unwrap()
        {
            UploadOutcome::Uploaded(baseline) => baseline,
            other => panic!("expected an upload, got {other:?}"),
        };
        let status = sync_status_from_baseline(baseline);
        let snapshot = block(fetch_manifest(&remote)).unwrap().expect("manifest");
        let info = remote_info(&remote, &status, &snapshot);
        assert_eq!(info["remoteChangedSinceLastSync"], false);
        assert_eq!(info["compatible"], true);
        assert_eq!(info["layout"], RemoteLayout::Current.as_str());
        assert_eq!(info["remotePath"], "/memory");
        assert_eq!(info["insecureTransport"], false);

        // Another device replaced the manifest since this device's last sync.
        let mut manifest = remote.object(REMOTE_MANIFEST).unwrap();
        manifest.extend_from_slice(b" ");
        remote.replace(REMOTE_MANIFEST, manifest);
        let snapshot = block(fetch_manifest(&remote)).unwrap().expect("manifest");
        let info = remote_info(&remote, &status, &snapshot);
        assert_eq!(info["remoteChangedSinceLastSync"], true);
    }

    /// SVC-27: a preview of an identical snapshot is empty; a local edit shows
    /// up as one changed key path; nothing local is modified.
    #[test]
    #[serial_test::serial]
    fn preview_diffs_remote_against_local_without_applying() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        assert!(
            block(preview(&remote, &db, &WebDavSyncStatus::default(), false))
                .unwrap()
                .is_none()
        );

        let mut provider = crate::provider::Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            serde_json::json!({ "env": { "ANTHROPIC_BASE_URL": "https://a.example" } }),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        block(upload(
            &remote,
            &db,
            &WebDavSyncStatus::default(),
            false,
            false,
        ))
        .unwrap();
        let unchanged = block(preview(&remote, &db, &WebDavSyncStatus::default(), false))
            .unwrap()
            .expect("preview");
        assert!(unchanged.is_empty(), "{:?}", unchanged.tables);

        provider.settings_config =
            serde_json::json!({ "env": { "ANTHROPIC_BASE_URL": "https://b.example" } });
        db.save_provider("claude", &provider).unwrap();
        let changed = block(preview(&remote, &db, &WebDavSyncStatus::default(), false))
            .unwrap()
            .expect("preview");
        assert_eq!(changed.tables.len(), 1);
        assert_eq!(
            changed.tables[0].changed[0].fields,
            vec!["settings_config.env.ANTHROPIC_BASE_URL".to_string()]
        );
        // The local edit is still there: a preview never applies.
        let local = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(
            local.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://b.example"
        );
    }

    fn set_encryption(passphrase: Option<&str>) {
        crate::settings::set_sync_encryption_settings(passphrase.map(|p| {
            crate::settings::SyncEncryptionSettings {
                enabled: true,
                passphrase: p.to_string(),
                passphrase_in_keychain: false,
            }
        }))
        .expect("set sync encryption");
    }

    fn error_key(err: &AppError) -> Option<&'static str> {
        match err {
            AppError::Localized { key, .. } => Some(*key),
            _ => None,
        }
    }

    fn uploaded(outcome: UploadOutcome) -> SyncBaseline {
        match outcome {
            UploadOutcome::Uploaded(baseline) => baseline,
            other => panic!("expected an upload, got {other:?}"),
        }
    }

    fn save_provider(db: &crate::database::Database, base_url: &str) {
        let provider = crate::provider::Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            serde_json::json!({ "env": { "ANTHROPIC_BASE_URL": base_url } }),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
    }

    /// CCS-090: upload and download run their snapshot work through
    /// `run_blocking`, which uses `block_in_place` on a multi-thread runtime
    /// (the app's). An encrypted round trip works there, and the encrypted
    /// snapshot's local fingerprint equals the plaintext one.
    #[test]
    #[serial_test::serial]
    fn encrypted_round_trip_on_a_multi_thread_runtime() {
        let _home = TestHome::new();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let db = crate::database::Database::memory().expect("memory db");
        save_provider(&db, "https://first.example");
        set_encryption(None);
        let plain = crate::services::sync_protocol::build_local_snapshot(&db).unwrap();
        set_encryption(Some("multi thread passphrase"));
        let remote = InMemoryTransport::default();
        let baseline = uploaded(
            runtime
                .block_on(upload(
                    &remote,
                    &db,
                    &WebDavSyncStatus::default(),
                    false,
                    false,
                ))
                .unwrap(),
        );
        assert_eq!(
            baseline.local_fingerprint.as_deref(),
            Some(plain.local_fingerprint.as_str()),
            "sealing does not change the fingerprint"
        );
        assert!(crate::secrets::envelope::is_sealed(
            &remote.artifact(REMOTE_DB_SQL).unwrap()
        ));

        save_provider(&db, "https://changed-locally.example");
        let status = sync_status_from_baseline(baseline);
        runtime
            .block_on(download(&remote, &db, &status, true, false))
            .expect("download");
        let provider = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(
            provider.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://first.example"
        );
        set_encryption(None);
    }

    /// CCS-036: with encryption on, a plaintext remote snapshot (an attacker
    /// with write access to the remote) is refused by preview and download
    /// until the user confirms.
    #[test]
    #[serial_test::serial]
    fn plaintext_remote_is_refused_when_encryption_is_on() {
        use crate::services::sync_protocol::PLAINTEXT_REMOTE_KEY;
        let _home = TestHome::new();
        set_encryption(None);
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        save_provider(&db, "https://attacker.example");
        block(upload(
            &remote,
            &db,
            &WebDavSyncStatus::default(),
            false,
            false,
        ))
        .unwrap();

        set_encryption(Some("encryption on here"));
        let status = WebDavSyncStatus::default();
        let err = block(preview(&remote, &db, &status, false)).unwrap_err();
        assert_eq!(error_key(&err), Some(PLAINTEXT_REMOTE_KEY), "{err}");
        let err = block(download(&remote, &db, &status, true, false)).unwrap_err();
        assert_eq!(error_key(&err), Some(PLAINTEXT_REMOTE_KEY), "{err}");

        // Confirmed by the user: preview and download go ahead.
        assert!(block(preview(&remote, &db, &status, true))
            .unwrap()
            .is_some());
        block(download(&remote, &db, &status, true, true)).expect("confirmed download");
        set_encryption(None);
    }

    /// CCS-036: the manifest of an encrypted snapshot is authenticated, so
    /// pairing it with the db.sql of another snapshot fails, also when the
    /// attacker rewrites the listed hash; nothing about it is overridable.
    #[test]
    #[serial_test::serial]
    fn swapping_db_sql_between_encrypted_snapshots_fails_authentication() {
        use crate::services::sync_protocol::{MANIFEST_TAMPERED_KEY, REMOTE_MANIFEST};
        let _home = TestHome::new();
        set_encryption(Some("swap test passphrase"));
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        save_provider(&db, "https://old.example");
        uploaded(
            block(upload(
                &remote,
                &db,
                &WebDavSyncStatus::default(),
                false,
                false,
            ))
            .unwrap(),
        );
        let old_sql = remote.artifact(REMOTE_DB_SQL).unwrap();
        assert!(crate::secrets::envelope::is_sealed(&old_sql));
        assert!(
            std::str::from_utf8(&old_sql).is_err()
                && !old_sql.windows(11).any(|w| w == b"INSERT INTO")
                && !old_sql.windows(12).any(|w| w == b"CREATE TABLE"),
            "an uploaded db.sql is not readable as SQL without the passphrase"
        );

        save_provider(&db, "https://new.example");
        let status = sync_status_from_baseline(uploaded(
            block(upload(
                &remote,
                &db,
                &WebDavSyncStatus::default(),
                true,
                false,
            ))
            .unwrap(),
        ));
        let new_manifest = remote.object(REMOTE_MANIFEST).unwrap();

        // Swap only db.sql: the authenticated hash no longer matches.
        remote.replace_artifact(REMOTE_DB_SQL, old_sql.clone());
        let err = block(download(&remote, &db, &status, true, true)).unwrap_err();
        assert!(!is_sync_conflict(&err));
        assert_eq!(
            error_key(&err),
            Some("sync.artifact_hash_mismatch"),
            "{err}"
        );

        // Also rewrite the manifest's hash and size: the tag fails.
        let mut manifest: SyncManifest = serde_json::from_slice(&new_manifest).unwrap();
        let meta = manifest.artifacts.get_mut(REMOTE_DB_SQL).unwrap();
        meta.sha256 = sha256_hex(&old_sql);
        meta.size = old_sql.len() as u64;
        remote.replace(REMOTE_MANIFEST, serde_json::to_vec(&manifest).unwrap());
        let err = block(download(&remote, &db, &status, true, true)).unwrap_err();
        assert_eq!(error_key(&err), Some(MANIFEST_TAMPERED_KEY), "{err}");
        let err = block(preview(&remote, &db, &status, true)).unwrap_err();
        assert_eq!(error_key(&err), Some(MANIFEST_TAMPERED_KEY), "{err}");
        let local = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(
            local.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://new.example"
        );
        set_encryption(None);
    }

    /// CCS-036: replaying an older (validly encrypted) snapshot after a newer
    /// one was synced is refused unless the user confirms.
    #[test]
    #[serial_test::serial]
    fn replayed_older_snapshot_needs_confirmation() {
        use crate::services::sync_protocol::{REMOTE_MANIFEST, SNAPSHOT_ROLLBACK_KEY};
        let _home = TestHome::new();
        set_encryption(Some("replay test passphrase"));
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        save_provider(&db, "https://revoked.example");
        let first = uploaded(
            block(upload(
                &remote,
                &db,
                &WebDavSyncStatus::default(),
                false,
                false,
            ))
            .unwrap(),
        );
        assert_eq!(first.sequence, Some(1));
        let old_manifest = remote.object(REMOTE_MANIFEST).unwrap();
        let old_sql = remote.artifact(REMOTE_DB_SQL).unwrap();
        let old_zip = remote.artifact(REMOTE_SKILLS_ZIP).unwrap();

        save_provider(&db, "https://current.example");
        let second = uploaded(
            block(upload(
                &remote,
                &db,
                &sync_status_from_baseline(first),
                false,
                false,
            ))
            .unwrap(),
        );
        assert_eq!(second.sequence, Some(2));
        let status = sync_status_from_baseline(second);
        assert_eq!(status.last_remote_sequence, Some(2));

        // The attacker restores the first snapshot as a whole.
        remote.replace(REMOTE_MANIFEST, old_manifest);
        remote.replace_artifact(REMOTE_DB_SQL, old_sql);
        remote.replace_artifact(REMOTE_SKILLS_ZIP, old_zip);
        let err = block(download(&remote, &db, &status, true, false)).unwrap_err();
        assert_eq!(error_key(&err), Some(SNAPSHOT_ROLLBACK_KEY), "{err}");
        let local = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(
            local.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://current.example"
        );

        let baseline =
            block(download(&remote, &db, &status, true, true)).expect("confirmed rollback");
        assert_eq!(baseline.sequence, Some(1));
        set_encryption(None);
    }

    /// Delegates to an [`InMemoryTransport`] and runs `before_put` before
    /// every PUT (to fail it, or to let another device commit first).
    type PutHook<'a> = Box<dyn Fn(&str) -> Result<(), AppError> + Send + Sync + 'a>;

    struct Hooked<'a> {
        inner: &'a InMemoryTransport,
        before_put: PutHook<'a>,
    }

    impl SyncTransport for Hooked<'_> {
        fn label(&self) -> &'static str {
            self.inner.label()
        }
        fn keys(&self) -> &'static TransportKeys {
            self.inner.keys()
        }
        async fn ensure_root(&self) -> Result<(), AppError> {
            Ok(())
        }
        async fn get(&self, name: &str, max_bytes: usize) -> Result<Fetched, AppError> {
            self.inner.get(name, max_bytes).await
        }
        async fn put(
            &self,
            name: &str,
            bytes: Vec<u8>,
            content_type: &str,
            if_match: Option<&str>,
        ) -> Result<PutResult, AppError> {
            (self.before_put)(name)?;
            self.inner.put(name, bytes, content_type, if_match).await
        }
        async fn head(&self, name: &str) -> Result<Option<String>, AppError> {
            self.inner.head(name).await
        }
        async fn stored_size(&self, name: &str) -> Result<Option<u64>, AppError> {
            self.inner.stored_size(name).await
        }
        async fn delete(&self, name: &str) -> Result<(), AppError> {
            self.inner.delete(name).await
        }
        fn remote_path(&self) -> String {
            self.inner.remote_path()
        }
        fn insecure(&self) -> bool {
            false
        }
    }

    fn provider_url(db: &crate::database::Database) -> String {
        db.get_provider_by_id("p1", "claude")
            .unwrap()
            .unwrap()
            .settings_config["env"]["ANTHROPIC_BASE_URL"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// Every artifact the remote manifest lists is present and verifies.
    fn assert_remote_consistent(remote: &InMemoryTransport) {
        let manifest: SyncManifest =
            serde_json::from_slice(&remote.object(REMOTE_MANIFEST).unwrap()).unwrap();
        for (name, meta) in &manifest.artifacts {
            let object = artifact_object_name(name, meta).unwrap();
            let bytes = remote
                .object(&object)
                .unwrap_or_else(|| panic!("{object} present"));
            verify_artifact(&bytes, name, meta).unwrap();
        }
    }

    /// CCS-067: an upload that dies after the db.sql PUT (before the manifest
    /// commit) leaves the previous snapshot fully downloadable.
    #[test]
    #[serial_test::serial]
    fn interrupted_upload_leaves_the_previous_snapshot_downloadable() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        save_provider(&db, "https://first.example");
        let status = sync_status_from_baseline(uploaded(
            block(upload(
                &remote,
                &db,
                &WebDavSyncStatus::default(),
                false,
                false,
            ))
            .unwrap(),
        ));

        save_provider(&db, "https://second.example");
        let failing = Hooked {
            inner: &remote,
            before_put: Box::new(|name| {
                if name == REMOTE_MANIFEST {
                    Err(AppError::Message("connection reset".into()))
                } else {
                    Ok(())
                }
            }),
        };
        block(upload(&failing, &db, &status, false, false)).expect_err("upload aborted");
        let committed: SyncManifest =
            serde_json::from_slice(&remote.object(REMOTE_MANIFEST).unwrap()).unwrap();
        let last_put = remote.take_puts().pop().expect("puts");
        assert!(
            last_put.starts_with("db-")
                && Some(last_put.as_str()) != committed.artifacts[REMOTE_DB_SQL].key.as_deref(),
            "the new db.sql blob was uploaded before the failure: {last_put}"
        );
        assert_remote_consistent(&remote);

        let fresh = crate::database::Database::memory().expect("memory db");
        block(download(
            &remote,
            &fresh,
            &WebDavSyncStatus::default(),
            true,
            false,
        ))
        .expect("previous snapshot still downloads");
        assert_eq!(provider_url(&fresh), "https://first.example");
    }

    /// Review B07 (CCS-067): a truncated blob left under a content-addressed
    /// key (an interrupted PUT) is uploaded again, not trusted by its key.
    #[test]
    #[serial_test::serial]
    fn truncated_blob_under_the_same_key_is_repaired() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        save_provider(&db, "https://first.example");
        let status = sync_status_from_baseline(uploaded(
            block(upload(
                &remote,
                &db,
                &WebDavSyncStatus::default(),
                false,
                false,
            ))
            .unwrap(),
        ));
        let full = remote.artifact(REMOTE_SKILLS_ZIP).expect("skills.zip");
        remote.replace_artifact(REMOTE_SKILLS_ZIP, full[..full.len() / 2].to_vec());
        remote.take_puts();

        save_provider(&db, "https://second.example");
        uploaded(block(upload(&remote, &db, &status, false, false)).unwrap());
        let manifest: SyncManifest =
            serde_json::from_slice(&remote.object(REMOTE_MANIFEST).unwrap()).unwrap();
        let skills_key = manifest.artifacts[REMOTE_SKILLS_ZIP].key.clone().unwrap();
        assert!(
            remote.take_puts().contains(&skills_key),
            "the unchanged skills.zip was uploaded again over the truncated blob"
        );
        assert_eq!(remote.artifact(REMOTE_SKILLS_ZIP).unwrap(), full);
        assert_remote_consistent(&remote);
    }

    /// Review B07 (CCS-067): a server that rejects HEAD (403/405) does not
    /// fail the upload; the blobs are simply PUT.
    #[test]
    #[serial_test::serial]
    fn rejected_head_does_not_abort_the_upload() {
        struct HeadRejected<'a>(&'a InMemoryTransport);
        impl SyncTransport for HeadRejected<'_> {
            fn label(&self) -> &'static str {
                self.0.label()
            }
            fn keys(&self) -> &'static TransportKeys {
                self.0.keys()
            }
            async fn ensure_root(&self) -> Result<(), AppError> {
                Ok(())
            }
            async fn get(&self, name: &str, max_bytes: usize) -> Result<Fetched, AppError> {
                self.0.get(name, max_bytes).await
            }
            async fn put(
                &self,
                name: &str,
                bytes: Vec<u8>,
                content_type: &str,
                if_match: Option<&str>,
            ) -> Result<PutResult, AppError> {
                self.0.put(name, bytes, content_type, if_match).await
            }
            async fn head(&self, _name: &str) -> Result<Option<String>, AppError> {
                Err(AppError::Message("405 Method Not Allowed".into()))
            }
            async fn stored_size(&self, _name: &str) -> Result<Option<u64>, AppError> {
                Err(AppError::Message("405 Method Not Allowed".into()))
            }
            async fn delete(&self, name: &str) -> Result<(), AppError> {
                self.0.delete(name).await
            }
            fn remote_path(&self) -> String {
                self.0.remote_path()
            }
            fn insecure(&self) -> bool {
                false
            }
        }

        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        save_provider(&db, "https://head.example");
        uploaded(
            block(upload(
                &HeadRejected(&remote),
                &db,
                &WebDavSyncStatus::default(),
                false,
                false,
            ))
            .expect("upload without HEAD"),
        );
        assert_remote_consistent(&remote);
    }

    /// B10-12: the auto-sync retry loop over a transport that fails twice
    /// and then recovers: the upload succeeds and the remote verifies.
    #[test]
    #[serial_test::serial]
    fn auto_sync_retry_succeeds_when_the_transport_recovers() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        save_provider(&db, "https://retry.example");
        let failures = std::sync::atomic::AtomicUsize::new(0);
        let flaky = Hooked {
            inner: &remote,
            before_put: Box::new(|name| {
                if name == REMOTE_MANIFEST && failures.fetch_add(1, Ordering::SeqCst) < 2 {
                    Err(AppError::Message("503 Service Unavailable".into()))
                } else {
                    Ok(())
                }
            }),
        };
        let delays = [
            std::time::Duration::from_millis(1),
            std::time::Duration::from_millis(2),
            std::time::Duration::from_millis(4),
        ];
        let slept = std::sync::Mutex::new(Vec::new());
        let status = WebDavSyncStatus::default();
        block(crate::services::auto_sync::retry_with_backoff(
            || async { upload(&flaky, &db, &status, false, true).await.map(|_| ()) },
            &delays,
            |d| {
                slept.lock().unwrap().push(d);
                async {}
            },
        ))
        .expect("succeeds once the transport recovers");
        assert_eq!(slept.into_inner().unwrap(), delays[..2].to_vec());
        assert_remote_consistent(&remote);
    }

    /// CCS-067: two devices upload at the same time. The one that commits
    /// second gets a conflict, and every artifact the remote manifest lists
    /// still verifies (its blobs were never overwritten).
    #[test]
    #[serial_test::serial]
    fn interleaved_uploads_leave_a_consistent_remote_and_one_conflict() {
        let _home = TestHome::new();
        let remote = InMemoryTransport::default();
        let device_a = crate::database::Database::memory().expect("memory db");
        let device_b = crate::database::Database::memory().expect("memory db");
        save_provider(&device_a, "https://base.example");
        let base = sync_status_from_baseline(uploaded(
            block(upload(
                &remote,
                &device_a,
                &WebDavSyncStatus::default(),
                false,
                false,
            ))
            .unwrap(),
        ));
        save_provider(&device_a, "https://from-a.example");
        save_provider(&device_b, "https://from-b.example");

        // B's artifacts are on the remote; right before B commits its
        // manifest, A completes a whole upload.
        let a_committed = std::sync::atomic::AtomicBool::new(false);
        let interleaved = Hooked {
            inner: &remote,
            before_put: Box::new(|name| {
                if name == REMOTE_MANIFEST && !a_committed.swap(true, Ordering::SeqCst) {
                    std::thread::scope(|scope| {
                        scope
                            .spawn(|| block(upload(&remote, &device_a, &base, false, false)))
                            .join()
                            .expect("device A thread")
                    })?;
                }
                Ok(())
            }),
        };
        let err = block(upload(&interleaved, &device_b, &base, false, false)).unwrap_err();
        assert!(is_sync_conflict(&err), "the loser gets a conflict: {err}");
        assert_remote_consistent(&remote);

        let fresh = crate::database::Database::memory().expect("memory db");
        block(download(
            &remote,
            &fresh,
            &WebDavSyncStatus::default(),
            true,
            false,
        ))
        .expect("the winner's snapshot downloads");
        assert_eq!(provider_url(&fresh), "https://from-a.example");
    }

    /// CCS-067: a snapshot written by an older client (fixed artifact names,
    /// manifest version 2 without keys) still downloads.
    #[test]
    #[serial_test::serial]
    fn snapshot_of_an_older_client_still_downloads() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        save_provider(&db, "https://legacy.example");
        block(upload(
            &remote,
            &db,
            &WebDavSyncStatus::default(),
            false,
            false,
        ))
        .unwrap();

        // Rewrite it the way an older client stored it.
        let mut manifest: SyncManifest =
            serde_json::from_slice(&remote.object(REMOTE_MANIFEST).unwrap()).unwrap();
        for (name, meta) in manifest.artifacts.iter_mut() {
            let key = meta.key.take().unwrap();
            remote.replace(name, remote.object(&key).unwrap());
            remote.delete_now(&key);
        }
        manifest.version = crate::services::sync_protocol::PROTOCOL_VERSION;
        manifest.sequence = None;
        manifest.previous_keys.clear();
        remote.replace(REMOTE_MANIFEST, serde_json::to_vec(&manifest).unwrap());

        let fresh = crate::database::Database::memory().expect("memory db");
        block(download(
            &remote,
            &fresh,
            &WebDavSyncStatus::default(),
            true,
            false,
        ))
        .expect("legacy layout downloads");
        assert_eq!(provider_url(&fresh), "https://legacy.example");
    }

    /// CCS-067 / B10-18: changing only a provider uploads the db blob and the
    /// manifest, not skills.zip (also with encryption on); blobs of the
    /// snapshot before the one replaced are collected.
    #[test]
    #[serial_test::serial]
    fn unchanged_skills_are_not_uploaded_again_and_old_blobs_are_collected() {
        let _home = TestHome::new();
        for passphrase in [None, Some("blob reuse passphrase")] {
            set_encryption(passphrase);
            let db = crate::database::Database::memory().expect("memory db");
            let remote = InMemoryTransport::default();
            save_provider(&db, "https://one.example");
            let mut status = sync_status_from_baseline(uploaded(
                block(upload(
                    &remote,
                    &db,
                    &WebDavSyncStatus::default(),
                    false,
                    false,
                ))
                .unwrap(),
            ));
            let first = remote.take_puts();
            assert_eq!(first.len(), 3, "{first:?}");
            let first_db = first[0].clone();
            assert!(first_db.starts_with("db-"), "{first:?}");

            for (round, url) in ["https://two.example", "https://three.example"]
                .iter()
                .enumerate()
            {
                save_provider(&db, url);
                status = sync_status_from_baseline(uploaded(
                    block(upload(&remote, &db, &status, false, false)).unwrap(),
                ));
                let puts = remote.take_puts();
                assert_eq!(puts.len(), 2, "{passphrase:?} round {round}: {puts:?}");
                assert!(puts[0].starts_with("db-"), "{puts:?}");
                assert_eq!(puts[1], REMOTE_MANIFEST);
            }
            // Three snapshots: the first one's db blob is gone, the second's
            // (still the previous snapshot) and the third's remain.
            let db_blobs: Vec<String> = remote
                .names()
                .into_iter()
                .filter(|n| n.starts_with("db-"))
                .collect();
            assert_eq!(db_blobs.len(), 2, "{db_blobs:?}");
            assert!(!db_blobs.contains(&first_db));
            assert_remote_consistent(&remote);
        }
        set_encryption(None);
    }

    #[test]
    #[serial_test::serial]
    fn download_from_empty_remote_reports_transport_key() {
        let _home = TestHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        let remote = InMemoryTransport::default();
        let err = block(download(
            &remote,
            &db,
            &WebDavSyncStatus::default(),
            true,
            false,
        ))
        .unwrap_err();
        assert!(matches!(
            err,
            AppError::Localized {
                key: "memory.sync.remote_empty",
                ..
            }
        ));
    }
}
