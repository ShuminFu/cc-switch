//! Content-addressed snapshot upload/download shared by WebDAV and S3 (CCS-151).
//!
//! Upload order for a v3 snapshot:
//! 1. (auto upload) re-write the manifest that was read under `If-Match`, so
//!    an upload whose view is already stale stops before writing anything.
//!    This does not lock out a writer that read the same manifest: on S3 the
//!    ETag is the content MD5, so re-writing identical bytes keeps the ETag.
//!    The conditional manifest PUT in step 3 is what serializes writers;
//! 2. PUT each artifact to `artifacts/<sha256>.<ext>`, skipped when the
//!    manifest read before references it and a HEAD shows it with the expected
//!    size. An unreferenced object of that name (left by a failed upload) is
//!    written again, which renews its modification time for step 6;
//! 3. PUT `manifest.json` — the single commit point (conditional for auto upload);
//! 4. re-HEAD the committed manifest's artifacts and re-upload any that are
//!    missing (e.g. collected by a concurrent writer's GC);
//! 5. garbage collection of artifacts no longer referenced by the new manifest
//!    or its retained history — only after a commit under a strong `If-Match`,
//!    since an unconditional commit may race another writer that still
//!    references them — and a one-time removal of the legacy v2 objects;
//! 6. a sweep of `artifacts/` for objects that no manifest references and that
//!    are older than [`ORPHAN_ARTIFACT_GRACE_HOURS`]: what uploads that failed
//!    or lost a manifest conflict left behind (CCS-225). Each one is HEADed
//!    again right before its delete and kept if it was written since.
//!
//! Because artifacts are never overwritten in place, a failure before step 3
//! leaves the previously committed snapshot intact, and whichever manifest
//! wins a race references artifacts its writer uploaded (or found) first.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};

use crate::error::AppError;

use super::sync_protocol::{
    artifact_object_name, localized, serialize_manifest, sha256_hex, validate_artifact_size_limit,
    verify_artifact, ArtifactMeta, ConditionalPut, LocalSnapshot, PutPrecondition, RemoteManifest,
    SyncManifest, CONTENT_ADDRESSED_PROTOCOL_VERSION, MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES,
    PROTOCOL_FORMAT, REMOTE_ARTIFACTS_DIR, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
    RETAINED_PREVIOUS_SNAPSHOTS,
};

/// An unreferenced artifact younger than this is kept: an upload still in
/// progress writes its artifacts before it commits the manifest that
/// references them.
pub(crate) const ORPHAN_ARTIFACT_GRACE_HOURS: i64 = 24;

pub(crate) use super::remote_listing::ObjectHead;

/// An object found by [`SnapshotStore::list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListedObject {
    /// Relative to the snapshot directory, e.g. `artifacts/<sha256>.sql`.
    pub name: String,
    pub last_modified: Option<DateTime<Utc>>,
}

/// One snapshot directory on a remote. `name` is relative to that directory,
/// e.g. `manifest.json` or `artifacts/<sha256>.sql`.
pub(crate) trait SnapshotStore {
    async fn get(
        &self,
        name: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError>;
    async fn head(&self, name: &str) -> Result<Option<ObjectHead>, AppError>;
    async fn put(&self, name: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError>;
    async fn put_conditional(
        &self,
        name: &str,
        bytes: Vec<u8>,
        content_type: &str,
        precondition: Option<&PutPrecondition>,
    ) -> Result<ConditionalPut, AppError>;
    /// Delete an object; a missing object is not an error.
    async fn delete(&self, name: &str) -> Result<(), AppError>;
    /// Objects directly inside the directory `dir` (e.g. `artifacts`); a
    /// missing directory lists as empty.
    async fn list(&self, dir: &str) -> Result<Vec<ListedObject>, AppError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CommitOutcome {
    Committed {
        manifest_hash: String,
        etag: Option<String>,
    },
    /// A conditional manifest write was refused (412).
    PreconditionFailed,
}

/// Upload `snapshot` as a v3 snapshot and commit it by writing the manifest.
///
/// `guard` is `Some(remote manifest read before)` for auto upload (all manifest
/// writes conditional on it) and `None` for a manual upload (unconditional).
pub(crate) async fn commit_snapshot<S: SnapshotStore>(
    store: &S,
    snapshot: LocalSnapshot,
    guard: Option<Option<RemoteManifest>>,
) -> Result<CommitOutcome, AppError> {
    let previous_bytes = match &guard {
        Some(remote) => remote.as_ref().map(|(bytes, _)| bytes.clone()),
        None => store
            .get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES)
            .await?
            .map(|(bytes, _)| bytes),
    };
    let parsed_previous = previous_bytes
        .as_deref()
        .and_then(|bytes| serde_json::from_slice::<SyncManifest>(bytes).ok())
        .filter(|m| m.format == PROTOCOL_FORMAT);
    // A v2 remote keeps a full DB export (with keys) under fixed names.
    let legacy_previous = parsed_previous
        .clone()
        .filter(|m| m.version < CONTENT_ADDRESSED_PROTOCOL_VERSION);
    let previous = parsed_previous.filter(|m| m.version >= CONTENT_ADDRESSED_PROTOCOL_VERSION);

    let mut manifest = snapshot.manifest;
    manifest.history = previous
        .as_ref()
        .map(|prev| {
            std::iter::once(prev.artifacts.clone())
                .chain(prev.history.iter().cloned())
                .take(RETAINED_PREVIOUS_SNAPSHOTS)
                .collect()
        })
        .unwrap_or_default();
    let manifest_bytes = serialize_manifest(&manifest)?;
    let manifest_hash = sha256_hex(&manifest_bytes);

    // 1. Claim: re-write the manifest we read under If-Match.
    let mut precondition = guard
        .as_ref()
        .and_then(|remote| PutPrecondition::for_remote(remote.as_ref()));
    if let (Some(PutPrecondition::IfMatch(_)), Some(Some((remote_bytes, _)))) =
        (&precondition, &guard)
    {
        match store
            .put_conditional(
                REMOTE_MANIFEST,
                remote_bytes.clone(),
                "application/json",
                precondition.as_ref(),
            )
            .await?
        {
            ConditionalPut::PreconditionFailed => return Ok(CommitOutcome::PreconditionFailed),
            ConditionalPut::Written(etag) => {
                let etag = match etag {
                    Some(etag) => Some(etag),
                    None => store
                        .head(REMOTE_MANIFEST)
                        .await
                        .ok()
                        .flatten()
                        .and_then(|h| h.etag),
                };
                precondition = PutPrecondition::for_remote(Some(&(Vec::new(), etag)));
            }
        }
    }

    // 2. Content-addressed artifacts; skip what the manifest we read already
    //    keeps alive. An object that is present but unreferenced is an orphan
    //    that a concurrent sweep may have listed as old: writing it again
    //    renews its modification time, and the sweep re-checks that time right
    //    before it deletes anything (CCS-225).
    let reusable = previous
        .as_ref()
        .map(referenced_objects)
        .unwrap_or_default();
    let artifacts = [
        (REMOTE_DB_SQL, snapshot.db_sql, "application/sql"),
        (REMOTE_SKILLS_ZIP, snapshot.skills_zip, "application/zip"),
    ];
    let mut uploads = Vec::with_capacity(artifacts.len());
    for (logical, bytes, content_type) in artifacts {
        let meta = manifest.artifacts.get(logical).ok_or_else(|| {
            localized(
                "sync.manifest_missing_artifact",
                format!("manifest 中缺少 artifact: {logical}"),
                format!("Manifest missing artifact: {logical}"),
            )
        })?;
        let name = artifact_object_name(manifest.version, logical, meta)?;
        if reusable.contains(&name) && artifact_present(store, &name, meta.size).await? {
            log::debug!("[Sync] Artifact {name} already on remote, skipping upload");
        } else {
            store.put(&name, bytes.clone(), content_type).await?;
        }
        uploads.push((name, meta.size, bytes, content_type));
    }
    // Only a commit under a strong If-Match proves no other writer committed
    // in between; anything else must not delete what others may reference.
    let gc_allowed = matches!(precondition, Some(PutPrecondition::IfMatch(_)));

    // 3. Commit.
    let response_etag = match store
        .put_conditional(
            REMOTE_MANIFEST,
            manifest_bytes,
            "application/json",
            precondition.as_ref(),
        )
        .await?
    {
        ConditionalPut::PreconditionFailed => return Ok(CommitOutcome::PreconditionFailed),
        ConditionalPut::Written(etag) => etag,
    };
    let etag = match response_etag {
        Some(etag) => Some(etag),
        None => match store.head(REMOTE_MANIFEST).await {
            Ok(head) => head.and_then(|h| h.etag),
            Err(e) => {
                log::debug!("[Sync] Failed to fetch manifest ETag after upload: {e}");
                None
            }
        },
    };

    // 4. Repair: a concurrent writer's GC may have removed an artifact we
    //    found (and skipped) in step 2.
    for (name, size, bytes, content_type) in uploads {
        match artifact_present(store, &name, size).await {
            Ok(true) => {}
            Ok(false) => {
                log::warn!("[Sync] Committed artifact {name} is missing, re-uploading");
                store.put(&name, bytes, content_type).await?;
            }
            Err(e) => log::warn!("[Sync] Failed to verify artifact {name}: {e}"),
        }
    }

    // 5. Garbage-collect artifacts that dropped out of the retained window.
    if let Some(prev) = previous.as_ref().filter(|_| gc_allowed) {
        let referenced = referenced_objects(&manifest);
        let stale: BTreeSet<String> = referenced_objects(prev)
            .difference(&referenced)
            .cloned()
            .collect();
        for name in stale {
            if let Err(e) = store.delete(&name).await {
                log::warn!("[Sync] Failed to delete unreferenced artifact {name}: {e}");
            }
        }
    }

    // Once a v3 manifest is committed over a v2 one, remove the v2 objects
    // it referenced (a stale full DB export); no directory listing.
    if let Some(legacy) = &legacy_previous {
        for (logical, meta) in &legacy.artifacts {
            match artifact_object_name(legacy.version, logical, meta) {
                Ok(name) if name != REMOTE_MANIFEST => {
                    if let Err(e) = store.delete(&name).await {
                        log::warn!("[Sync] Failed to delete legacy object {name}: {e}");
                    }
                }
                _ => {}
            }
        }
    }

    // 6. Sweep what failed or conflicting uploads left behind. Unlike step 5
    //    this does not depend on the commit's precondition: the sweep checks
    //    that our manifest is still the committed one and spares young objects.
    match sweep_orphan_artifacts(store, &manifest_hash, Utc::now()).await {
        Ok(0) => {}
        Ok(removed) => log::info!("[Sync] Removed {removed} orphaned artifact(s)"),
        Err(e) => log::warn!("[Sync] Orphaned artifact sweep failed: {e}"),
    }

    Ok(CommitOutcome::Committed {
        manifest_hash,
        etag,
    })
}

/// Delete objects under `artifacts/` that the committed manifest (current
/// snapshot and retained history) does not reference and that were last
/// modified more than [`ORPHAN_ARTIFACT_GRACE_HOURS`] before `now`. Nothing is
/// deleted unless the remote manifest still hashes to `manifest_hash`, and only
/// names of the content-addressed shape are considered. Returns the number of
/// objects removed; a failed delete is logged and skipped.
///
/// An upload that reuses such an object writes it again before its commit
/// (step 2), and each object is HEADed again right before its delete and kept
/// when it was modified after the cutoff (or is gone, or the HEAD fails). A
/// HEAD without `Last-Modified` falls back to the listing's time. What remains
/// is an upload that rewrites the object, commits and re-checks it (step 4)
/// entirely between that HEAD and the delete.
pub(crate) async fn sweep_orphan_artifacts<S: SnapshotStore>(
    store: &S,
    manifest_hash: &str,
    now: DateTime<Utc>,
) -> Result<usize, AppError> {
    let cutoff = now - chrono::Duration::hours(ORPHAN_ARTIFACT_GRACE_HOURS);
    let candidates: Vec<String> = store
        .list(REMOTE_ARTIFACTS_DIR)
        .await?
        .into_iter()
        .filter(|object| object.last_modified.is_some_and(|at| at <= cutoff))
        .map(|object| object.name)
        .filter(|name| is_content_addressed(name))
        .collect();
    if candidates.is_empty() {
        return Ok(0);
    }

    // Read the manifest after listing: an object committed by another writer
    // in the meantime is then either referenced here or the sweep stops.
    let Some((bytes, _)) = store.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await? else {
        return Ok(0);
    };
    if sha256_hex(&bytes) != manifest_hash {
        log::debug!("[Sync] Remote manifest changed since commit, skipping orphan sweep");
        return Ok(0);
    }
    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })?;
    let referenced = referenced_objects(&manifest);

    let mut removed = 0;
    for name in candidates.iter().filter(|name| !referenced.contains(*name)) {
        match store.head(name).await {
            Ok(Some(head)) if head.last_modified.is_some_and(|at| at > cutoff) => {
                log::debug!("[Sync] Orphaned artifact {name} was written again, keeping it");
                continue;
            }
            Ok(Some(_)) => {}
            Ok(None) => continue,
            Err(e) => {
                log::warn!("[Sync] Failed to re-check orphaned artifact {name}: {e}");
                continue;
            }
        }
        match store.delete(name).await {
            Ok(()) => removed += 1,
            Err(e) => log::warn!("[Sync] Failed to delete orphaned artifact {name}: {e}"),
        }
    }
    Ok(removed)
}

/// Whether `name` is `artifacts/<sha256>.<ext>` as [`artifact_object_name`]
/// builds it, i.e. an object only sync uploads create.
fn is_content_addressed(name: &str) -> bool {
    let Some((hash, ext)) = name
        .strip_prefix(REMOTE_ARTIFACTS_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|file| file.split_once('.'))
    else {
        return false;
    };
    let meta = ArtifactMeta {
        sha256: hash.to_string(),
        size: 0,
    };
    artifact_object_name(
        CONTENT_ADDRESSED_PROTOCOL_VERSION,
        &format!("artifact.{ext}"),
        &meta,
    )
    .is_ok_and(|rebuilt| rebuilt == name)
}

/// Whether `name` exists with exactly `size` bytes. A HEAD without a size
/// counts as absent: a truncated leftover must be replaced, not trusted.
async fn artifact_present<S: SnapshotStore>(
    store: &S,
    name: &str,
    size: u64,
) -> Result<bool, AppError> {
    Ok(store
        .head(name)
        .await?
        .is_some_and(|head| head.size == Some(size)))
}

/// Content-addressed object names a manifest keeps alive (current + history).
fn referenced_objects(manifest: &SyncManifest) -> BTreeSet<String> {
    std::iter::once(&manifest.artifacts)
        .chain(manifest.history.iter())
        .flat_map(|set| set.iter())
        .filter_map(|(logical, meta)| {
            artifact_object_name(CONTENT_ADDRESSED_PROTOCOL_VERSION, logical, meta).ok()
        })
        .collect()
}

/// Download and verify one artifact referenced by `manifest`.
pub(crate) async fn download_artifact<S: SnapshotStore>(
    store: &S,
    manifest: &SyncManifest,
    logical: &str,
) -> Result<Vec<u8>, AppError> {
    let meta = manifest_artifact(&manifest.artifacts, logical)?;
    validate_artifact_size_limit(logical, meta.size)?;
    let name = artifact_object_name(manifest.version, logical, meta)?;
    let (bytes, _) = store
        .get(&name, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {logical}"),
                format!("Remote artifact file missing: {logical}"),
            )
        })?;
    verify_artifact(&bytes, logical, meta)?;
    Ok(bytes)
}

fn manifest_artifact<'a>(
    artifacts: &'a BTreeMap<String, ArtifactMeta>,
    logical: &str,
) -> Result<&'a ArtifactMeta, AppError> {
    artifacts.get(logical).ok_or_else(|| {
        localized(
            "sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {logical}"),
            format!("Manifest missing artifact: {logical}"),
        )
    })
}

// ─── Tests ───────────────────────────────────────────────────

/// Helpers shared by the tests below and the live-server tests of the WebDAV
/// and S3 stores (CCS-225).
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::services::sync_protocol::{
        compute_snapshot_id, DB_COMPAT_VERSION, PROTOCOL_VERSION,
    };
    use std::cell::RefCell;

    /// A snapshot whose two artifacts hold `db` and `skills`.
    pub(crate) fn snapshot(db: &str, skills: &str) -> LocalSnapshot {
        let mut artifacts = BTreeMap::new();
        for (name, bytes) in [(REMOTE_DB_SQL, db), (REMOTE_SKILLS_ZIP, skills)] {
            artifacts.insert(
                name.to_string(),
                ArtifactMeta {
                    sha256: sha256_hex(bytes.as_bytes()),
                    size: bytes.len() as u64,
                },
            );
        }
        LocalSnapshot {
            db_sql: db.as_bytes().to_vec(),
            skills_zip: skills.as_bytes().to_vec(),
            manifest: SyncManifest {
                format: PROTOCOL_FORMAT.to_string(),
                version: PROTOCOL_VERSION,
                db_compat_version: Some(DB_COMPAT_VERSION),
                device_name: "test".to_string(),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                snapshot_id: compute_snapshot_id(&artifacts),
                artifacts,
                history: Vec::new(),
            },
        }
    }

    /// Download and verify the committed snapshot like a second device would,
    /// as `(db, skills)`.
    pub(crate) async fn download<S: SnapshotStore>(
        store: &S,
    ) -> Result<(String, String), AppError> {
        let (bytes, _) = store
            .get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES)
            .await?
            .expect("a committed manifest");
        let manifest: SyncManifest = serde_json::from_slice(&bytes).expect("manifest JSON");
        let db = download_artifact(store, &manifest, REMOTE_DB_SQL).await?;
        let skills = download_artifact(store, &manifest, REMOTE_SKILLS_ZIP).await?;
        Ok((
            String::from_utf8(db).unwrap(),
            String::from_utf8(skills).unwrap(),
        ))
    }

    /// `inner`, except that right before the first artifact PUT another writer
    /// commits `rival` in full: the upload then loses the manifest race after
    /// it wrote its artifacts.
    pub(crate) struct RivalCommit<'a, S> {
        inner: &'a S,
        rival: RefCell<Option<LocalSnapshot>>,
    }

    impl<'a, S> RivalCommit<'a, S> {
        pub(crate) fn new(inner: &'a S, rival: LocalSnapshot) -> Self {
            Self {
                inner,
                rival: RefCell::new(Some(rival)),
            }
        }
    }

    impl<S: SnapshotStore> SnapshotStore for RivalCommit<'_, S> {
        async fn get(
            &self,
            name: &str,
            max_bytes: usize,
        ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
            self.inner.get(name, max_bytes).await
        }
        async fn head(&self, name: &str) -> Result<Option<ObjectHead>, AppError> {
            self.inner.head(name).await
        }
        async fn put(
            &self,
            name: &str,
            bytes: Vec<u8>,
            content_type: &str,
        ) -> Result<(), AppError> {
            let rival = self.rival.borrow_mut().take();
            if let Some(rival) = rival {
                commit_snapshot(self.inner, rival, None).await?;
            }
            self.inner.put(name, bytes, content_type).await
        }
        async fn put_conditional(
            &self,
            name: &str,
            bytes: Vec<u8>,
            content_type: &str,
            precondition: Option<&PutPrecondition>,
        ) -> Result<ConditionalPut, AppError> {
            self.inner
                .put_conditional(name, bytes, content_type, precondition)
                .await
        }
        async fn delete(&self, name: &str) -> Result<(), AppError> {
            self.inner.delete(name).await
        }
        async fn list(&self, dir: &str) -> Result<Vec<ListedObject>, AppError> {
            self.inner.list(dir).await
        }
    }

    fn manifest_hash(outcome: CommitOutcome) -> String {
        match outcome {
            CommitOutcome::Committed { manifest_hash, .. } => manifest_hash,
            other => panic!("expected commit, got {other:?}"),
        }
    }

    /// The remote object name of one of the snapshot's artifacts.
    pub(crate) fn object_name(snapshot: &LocalSnapshot, logical: &str) -> String {
        let manifest = &snapshot.manifest;
        artifact_object_name(manifest.version, logical, &manifest.artifacts[logical]).unwrap()
    }

    async fn exists<S: SnapshotStore>(store: &S, name: &str) -> bool {
        store.head(name).await.expect("HEAD").is_some()
    }

    async fn read_manifest<S: SnapshotStore>(store: &S) -> Option<RemoteManifest> {
        store
            .get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES)
            .await
            .expect("manifest GET")
    }

    /// A time at which everything written so far is past the grace period.
    fn after_grace() -> DateTime<Utc> {
        Utc::now() + chrono::Duration::hours(ORPHAN_ARTIFACT_GRACE_HOURS + 1)
    }

    /// Delete the manifest and every artifact of the snapshot directory.
    pub(crate) async fn remove_all<S: SnapshotStore>(store: &S) {
        for object in store.list(REMOTE_ARTIFACTS_DIR).await.expect("list") {
            store.delete(&object.name).await.expect("delete artifact");
        }
        store
            .delete(REMOTE_MANIFEST)
            .await
            .expect("delete manifest");
    }

    /// Upload, download, and the sweep of what a failed upload left behind.
    /// Needs no conditional writes. `tag` makes the contents unique per run.
    pub(crate) async fn exercise_round_trip_and_sweep<S: SnapshotStore>(store: &S, tag: &str) {
        let v = |name: &str| format!("{name}-{tag}");
        manifest_hash(
            commit_snapshot(store, snapshot(&v("db-1"), &v("skills")), None)
                .await
                .expect("first upload"),
        );
        assert_eq!(
            download(store).await.expect("download"),
            (v("db-1"), v("skills"))
        );

        // An upload that failed after writing its db.sql.
        let failed = snapshot(&v("db-failed"), &v("skills"));
        let orphan = object_name(&failed, REMOTE_DB_SQL);
        store
            .put(&orphan, failed.db_sql, "application/sql")
            .await
            .expect("orphan PUT");

        let hash = manifest_hash(
            commit_snapshot(store, snapshot(&v("db-2"), &v("skills")), None)
                .await
                .expect("second upload"),
        );
        assert!(exists(store, &orphan).await, "young orphan is kept");
        let removed = sweep_orphan_artifacts(store, &hash, after_grace())
            .await
            .expect("sweep");
        assert_eq!(removed, 1);
        assert!(!exists(store, &orphan).await);
        assert_eq!(
            download(store).await.expect("download"),
            (v("db-2"), v("skills"))
        );
        remove_all(store).await;
    }

    /// A guarded upload over a stale manifest is refused before it writes
    /// anything; one that loses the race after writing its artifacts leaves
    /// orphans that the sweep after the next commit removes. Needs
    /// conditional writes.
    pub(crate) async fn exercise_conflicts<S: SnapshotStore>(store: &S, tag: &str) {
        let v = |name: &str| format!("{name}-{tag}");
        let commit = |db: String, guard| commit_snapshot(store, snapshot(&db, &v("skills")), guard);
        manifest_hash(commit(v("db-1"), None).await.expect("upload 1"));
        let stale = read_manifest(store).await;
        manifest_hash(commit(v("db-2"), None).await.expect("upload 2"));
        let refused = commit(v("db-3"), Some(stale)).await.expect("stale upload");
        assert_eq!(refused, CommitOutcome::PreconditionFailed);
        assert_eq!(download(store).await.unwrap(), (v("db-2"), v("skills")));
        let db3 = object_name(&snapshot(&v("db-3"), ""), REMOTE_DB_SQL);
        assert!(
            !exists(store, &db3).await,
            "refused before writing artifacts"
        );

        let read = read_manifest(store).await;
        let racing = RivalCommit::new(store, snapshot(&v("db-rival"), &v("skills")));
        let lost = snapshot(&v("db-lost"), &v("skills-lost"));
        let orphans = [
            object_name(&lost, REMOTE_DB_SQL),
            object_name(&lost, REMOTE_SKILLS_ZIP),
        ];
        let outcome = commit_snapshot(&racing, lost, Some(read))
            .await
            .expect("racing upload");
        assert_eq!(outcome, CommitOutcome::PreconditionFailed);
        assert_eq!(download(store).await.unwrap(), (v("db-rival"), v("skills")));
        for orphan in &orphans {
            assert!(exists(store, orphan).await, "{orphan} left behind");
        }

        let read = read_manifest(store).await;
        let hash = manifest_hash(commit(v("db-4"), Some(read)).await.expect("upload 4"));
        for orphan in &orphans {
            assert!(exists(store, orphan).await, "{orphan} is still young");
        }
        let removed = sweep_orphan_artifacts(store, &hash, after_grace())
            .await
            .expect("sweep");
        assert_eq!(removed, orphans.len());
        for orphan in &orphans {
            assert!(!exists(store, orphan).await, "{orphan} swept");
        }
        assert_eq!(download(store).await.unwrap(), (v("db-4"), v("skills")));
        remove_all(store).await;
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use crate::services::sync_protocol::PROTOCOL_VERSION;
    use std::cell::RefCell;

    /// In-memory remote with ETags, conditional writes and fault injection.
    #[derive(Default)]
    struct FakeStore {
        objects: RefCell<BTreeMap<String, (Vec<u8>, u64)>>,
        /// HEAD omits Content-Length (some WebDAV servers).
        head_without_size: std::cell::Cell<bool>,
        /// Objects removed right after the next manifest commit (a concurrent
        /// writer's GC).
        delete_after_commit: RefCell<Vec<String>>,
        next_version: std::cell::Cell<u64>,
        puts: RefCell<Vec<String>>,
        /// Fail the PUT of any object whose name starts with this prefix.
        fail_put_prefix: RefCell<Option<String>>,
        modified: RefCell<BTreeMap<String, DateTime<Utc>>>,
    }

    impl FakeStore {
        fn etag(version: u64) -> String {
            format!("\"v{version}\"")
        }
        fn write(&self, name: &str, bytes: Vec<u8>) -> u64 {
            let v = self.next_version.get() + 1;
            self.next_version.set(v);
            self.objects
                .borrow_mut()
                .insert(name.to_string(), (bytes, v));
            self.modified
                .borrow_mut()
                .insert(name.to_string(), Utc::now());
            v
        }
        fn has(&self, name: &str) -> bool {
            self.objects.borrow().contains_key(name)
        }
        fn backdate(&self, name: &str, hours: i64) {
            let at = Utc::now() - chrono::Duration::hours(hours);
            self.modified.borrow_mut().insert(name.to_string(), at);
        }
        fn manifest(&self) -> Option<RemoteManifest> {
            self.objects
                .borrow()
                .get(REMOTE_MANIFEST)
                .map(|(b, v)| (b.clone(), Some(Self::etag(*v))))
        }
        fn puts_of(&self, prefix: &str) -> usize {
            self.puts
                .borrow()
                .iter()
                .filter(|n| n.starts_with(prefix))
                .count()
        }
    }

    impl SnapshotStore for FakeStore {
        async fn get(
            &self,
            name: &str,
            _max: usize,
        ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
            Ok(self
                .objects
                .borrow()
                .get(name)
                .map(|(b, v)| (b.clone(), Some(Self::etag(*v)))))
        }
        async fn head(&self, name: &str) -> Result<Option<ObjectHead>, AppError> {
            Ok(self.objects.borrow().get(name).map(|(b, v)| ObjectHead {
                etag: Some(Self::etag(*v)),
                size: (!self.head_without_size.get()).then_some(b.len() as u64),
                last_modified: self.modified.borrow().get(name).copied(),
            }))
        }
        async fn put(&self, name: &str, bytes: Vec<u8>, _ct: &str) -> Result<(), AppError> {
            self.puts.borrow_mut().push(name.to_string());
            if let Some(prefix) = self.fail_put_prefix.borrow().as_deref() {
                if name.starts_with(prefix) {
                    return Err(AppError::Config(format!("injected failure for {name}")));
                }
            }
            self.write(name, bytes);
            Ok(())
        }
        async fn put_conditional(
            &self,
            name: &str,
            bytes: Vec<u8>,
            _ct: &str,
            precondition: Option<&PutPrecondition>,
        ) -> Result<ConditionalPut, AppError> {
            self.puts.borrow_mut().push(name.to_string());
            let current = self.objects.borrow().get(name).map(|(_, v)| *v);
            let ok = match precondition {
                None => true,
                Some(PutPrecondition::IfNoneMatch) => current.is_none(),
                Some(PutPrecondition::IfMatch(etag)) => {
                    current.map(Self::etag).as_deref() == Some(etag.as_str())
                }
            };
            if !ok {
                return Ok(ConditionalPut::PreconditionFailed);
            }
            let v = self.write(name, bytes);
            if name == REMOTE_MANIFEST {
                for gone in self.delete_after_commit.borrow_mut().drain(..) {
                    self.objects.borrow_mut().remove(&gone);
                }
            }
            Ok(ConditionalPut::Written(Some(Self::etag(v))))
        }
        async fn delete(&self, name: &str) -> Result<(), AppError> {
            self.objects.borrow_mut().remove(name);
            Ok(())
        }
        async fn list(&self, dir: &str) -> Result<Vec<ListedObject>, AppError> {
            let prefix = format!("{dir}/");
            Ok(self
                .objects
                .borrow()
                .keys()
                .filter(|name| {
                    name.strip_prefix(&prefix)
                        .is_some_and(|file| !file.contains('/'))
                })
                .map(|name| ListedObject {
                    name: name.clone(),
                    last_modified: self.modified.borrow().get(name).copied(),
                })
                .collect())
        }
    }

    fn committed(outcome: CommitOutcome) -> String {
        match outcome {
            CommitOutcome::Committed { manifest_hash, .. } => manifest_hash,
            other => panic!("expected commit, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn failure_after_first_artifact_keeps_previous_snapshot_downloadable() {
        let store = FakeStore::default();
        committed(
            commit_snapshot(&store, snapshot("db-1", "skills-1"), None)
                .await
                .unwrap(),
        );

        *store.fail_put_prefix.borrow_mut() =
            Some("artifacts/".to_string() + &sha256_hex(b"skills-2"));
        let err = commit_snapshot(&store, snapshot("db-2", "skills-2"), None).await;
        assert!(err.is_err(), "skills upload failure must surface");
        // db-2 was uploaded, but the manifest still points at snapshot 1.
        assert!(store.has(&format!("artifacts/{}.sql", sha256_hex(b"db-2"))));
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-1".to_string(), "skills-1".to_string())
        );
    }

    #[tokio::test]
    async fn unchanged_skills_zip_is_not_reuploaded() {
        let store = FakeStore::default();
        committed(
            commit_snapshot(&store, snapshot("db-1", "skills"), None)
                .await
                .unwrap(),
        );
        assert_eq!(store.puts_of("artifacts/"), 2);
        committed(
            commit_snapshot(&store, snapshot("db-2", "skills"), None)
                .await
                .unwrap(),
        );
        assert_eq!(
            store.puts_of("artifacts/"),
            3,
            "only the changed db.sql is uploaded again"
        );
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-2".to_string(), "skills".to_string())
        );
    }

    /// The interleaving from the ticket: A.db, B.db, B.zip, B.manifest,
    /// A.zip, A.manifest. Whatever manifest wins must reference artifacts that
    /// exist and verify.
    #[tokio::test]
    async fn interleaved_uploads_leave_a_consistent_manifest() {
        let store = FakeStore::default();
        let a = snapshot("db-A", "skills-A");
        let b = snapshot("db-B", "skills-B");
        // A writes its db.sql, then B runs a full upload, then A finishes.
        store
            .put(
                &format!("artifacts/{}.sql", sha256_hex(b"db-A")),
                b"db-A".to_vec(),
                "",
            )
            .await
            .unwrap();
        committed(commit_snapshot(&store, b, None).await.unwrap());
        committed(commit_snapshot(&store, a, None).await.unwrap());
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-A".to_string(), "skills-A".to_string())
        );
        // B's snapshot stays in history and its artifacts are kept.
        assert!(store.has(&format!("artifacts/{}.zip", sha256_hex(b"skills-B"))));
    }

    #[tokio::test]
    async fn guarded_upload_loses_cleanly_to_a_concurrent_commit() {
        let store = FakeStore::default();
        committed(
            commit_snapshot(&store, snapshot("db-0", "s-0"), None)
                .await
                .unwrap(),
        );
        let read_by_a = store.manifest();
        // B commits after A read the manifest.
        committed(
            commit_snapshot(&store, snapshot("db-B", "s-B"), None)
                .await
                .unwrap(),
        );
        let outcome = commit_snapshot(&store, snapshot("db-A", "s-A"), Some(read_by_a))
            .await
            .unwrap();
        assert_eq!(outcome, CommitOutcome::PreconditionFailed);
        assert!(
            !store.has(&format!("artifacts/{}.sql", sha256_hex(b"db-A"))),
            "the claim fails before any artifact is written"
        );
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-B".to_string(), "s-B".to_string())
        );
    }

    #[tokio::test]
    async fn guarded_upload_commits_when_remote_is_unchanged() {
        let store = FakeStore::default();
        committed(
            commit_snapshot(&store, snapshot("db-0", "s-0"), None)
                .await
                .unwrap(),
        );
        let read = store.manifest();
        let hash = committed(
            commit_snapshot(&store, snapshot("db-1", "s-0"), Some(read))
                .await
                .unwrap(),
        );
        let (bytes, _) = store.manifest().unwrap();
        assert_eq!(sha256_hex(&bytes), hash);
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-1".to_string(), "s-0".to_string())
        );
    }

    #[tokio::test]
    async fn old_artifacts_are_collected_after_the_retained_window() {
        let store = FakeStore::default();
        for i in 0..=RETAINED_PREVIOUS_SNAPSHOTS + 1 {
            let read = store.manifest();
            committed(
                commit_snapshot(&store, snapshot(&format!("db-{i}"), "skills"), Some(read))
                    .await
                    .unwrap(),
            );
        }
        // db-0 dropped out of the window; the newest RETAINED+1 db snapshots stay.
        assert!(!store.has(&format!("artifacts/{}.sql", sha256_hex(b"db-0"))));
        for i in 1..=RETAINED_PREVIOUS_SNAPSHOTS + 1 {
            assert!(store.has(&format!(
                "artifacts/{}.sql",
                sha256_hex(format!("db-{i}").as_bytes())
            )));
        }
        // Still-referenced shared artifact is kept.
        assert!(store.has(&format!("artifacts/{}.zip", sha256_hex(b"skills"))));
        let (bytes, _) = store.manifest().unwrap();
        let manifest: SyncManifest = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(manifest.history.len(), RETAINED_PREVIOUS_SNAPSHOTS);
    }

    #[tokio::test]
    async fn v2_remotes_remain_downloadable_and_are_migrated_on_upload() {
        let store = FakeStore::default();
        let legacy = snapshot("db-v2", "skills-v2");
        let mut manifest = legacy.manifest.clone();
        manifest.version = 2;
        store.write(REMOTE_DB_SQL, legacy.db_sql.clone());
        store.write(REMOTE_SKILLS_ZIP, legacy.skills_zip.clone());
        store.write(REMOTE_MANIFEST, serialize_manifest(&manifest).unwrap());

        assert_eq!(
            download(&store).await.unwrap(),
            ("db-v2".to_string(), "skills-v2".to_string())
        );

        committed(
            commit_snapshot(&store, snapshot("db-v3", "skills-v2"), None)
                .await
                .unwrap(),
        );
        let (bytes, _) = store.manifest().unwrap();
        let manifest: SyncManifest = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(manifest.version, PROTOCOL_VERSION);
        assert!(manifest.history.is_empty());
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-v3".to_string(), "skills-v2".to_string())
        );
        // The v2 fixed-name objects (a stale full DB export) are gone.
        assert!(!store.has(REMOTE_DB_SQL));
        assert!(!store.has(REMOTE_SKILLS_ZIP));
    }

    /// An unconditional (manual) commit may race another writer, so it never
    /// deletes objects.
    #[tokio::test]
    async fn unconditional_commits_do_not_collect_garbage() {
        let store = FakeStore::default();
        for i in 0..=RETAINED_PREVIOUS_SNAPSHOTS + 1 {
            committed(
                commit_snapshot(&store, snapshot(&format!("db-{i}"), "skills"), None)
                    .await
                    .unwrap(),
            );
        }
        assert!(store.has(&format!("artifacts/{}.sql", sha256_hex(b"db-0"))));
    }

    /// An artifact found in step 2 but removed by a concurrent GC before the
    /// commit is uploaded again after the commit.
    #[tokio::test]
    async fn artifact_collected_during_commit_is_reuploaded() {
        let store = FakeStore::default();
        committed(
            commit_snapshot(&store, snapshot("db-1", "skills"), None)
                .await
                .unwrap(),
        );
        let zip = format!("artifacts/{}.zip", sha256_hex(b"skills"));
        store.delete_after_commit.borrow_mut().push(zip.clone());
        committed(
            commit_snapshot(&store, snapshot("db-2", "skills"), None)
                .await
                .unwrap(),
        );
        assert!(store.has(&zip));
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-2".to_string(), "skills".to_string())
        );
    }

    /// A HEAD without Content-Length must not count as "already uploaded".
    #[tokio::test]
    async fn head_without_size_reuploads_the_artifact() {
        let store = FakeStore::default();
        let name = format!("artifacts/{}.sql", sha256_hex(b"db-1"));
        store.write(&name, b"db".to_vec()); // truncated leftover
        store.head_without_size.set(true);
        committed(
            commit_snapshot(&store, snapshot("db-1", "s"), None)
                .await
                .unwrap(),
        );
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-1".to_string(), "s".to_string())
        );
    }

    fn artifact(content: &str, ext: &str) -> String {
        format!("artifacts/{}.{ext}", sha256_hex(content.as_bytes()))
    }

    /// CCS-225: a guarded upload that loses the manifest race after writing
    /// its artifacts leaves them behind; the next successful upload removes
    /// those older than the grace period and nothing that is still needed.
    #[tokio::test]
    async fn orphans_of_a_lost_upload_are_swept_after_the_grace_period() {
        let store = FakeStore::default();
        committed(
            commit_snapshot(&store, snapshot("db-0", "s-0"), None)
                .await
                .unwrap(),
        );

        let racing = RivalCommit::new(&store, snapshot("db-B", "s-0"));
        let lost = snapshot("db-A", "s-A");
        let (orphan_db, orphan_zip) = (
            object_name(&lost, REMOTE_DB_SQL),
            object_name(&lost, REMOTE_SKILLS_ZIP),
        );
        let outcome = commit_snapshot(&racing, lost, Some(store.manifest()))
            .await
            .unwrap();
        assert_eq!(outcome, CommitOutcome::PreconditionFailed);
        assert!(store.has(&orphan_db) && store.has(&orphan_zip));

        let grace = ORPHAN_ARTIFACT_GRACE_HOURS;
        store.backdate(&orphan_db, grace + 1);
        store.backdate(&orphan_zip, grace - 1);
        // Old but still referenced, or not an artifact this code wrote.
        let (db_0, s_0) = (artifact("db-0", "sql"), artifact("s-0", "zip"));
        store.backdate(&db_0, grace * 10);
        store.backdate(&s_0, grace * 10);
        store.write("artifacts/README.txt", b"keep".to_vec());
        store.backdate("artifacts/README.txt", grace * 10);
        let foreign = format!("artifacts/{}.sql", "A".repeat(64));
        store.write(&foreign, b"keep".to_vec());
        store.backdate(&foreign, grace * 10);

        committed(
            commit_snapshot(&store, snapshot("db-1", "s-0"), Some(store.manifest()))
                .await
                .unwrap(),
        );
        assert!(!store.has(&orphan_db), "orphan past the grace period");
        assert!(store.has(&orphan_zip), "orphan within the grace period");
        assert!(store.has(&db_0), "kept in history");
        assert!(store.has(&s_0), "current snapshot");
        assert!(store.has("artifacts/README.txt") && store.has(&foreign));
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-1".to_string(), "s-0".to_string())
        );

        // Once it ages, a manual (unconditional) upload removes it as well.
        store.backdate(&orphan_zip, grace + 1);
        committed(
            commit_snapshot(&store, snapshot("db-2", "s-0"), None)
                .await
                .unwrap(),
        );
        assert!(!store.has(&orphan_zip));
    }

    /// `inner`, except that once the sweep has read the manifest, another
    /// device runs a full auto upload of `upload` at the sweep's first HEAD or
    /// DELETE of an artifact.
    struct UploadDuringSweep<'a> {
        inner: &'a FakeStore,
        manifest_read: std::cell::Cell<bool>,
        upload: RefCell<Option<LocalSnapshot>>,
    }

    impl UploadDuringSweep<'_> {
        async fn upload_once(&self, name: &str) {
            if !self.manifest_read.get() || !name.starts_with(REMOTE_ARTIFACTS_DIR) {
                return;
            }
            let upload = self.upload.borrow_mut().take();
            if let Some(snapshot) = upload {
                let read = self.inner.manifest();
                committed(
                    commit_snapshot(self.inner, snapshot, Some(read))
                        .await
                        .unwrap(),
                );
            }
        }
    }

    impl SnapshotStore for UploadDuringSweep<'_> {
        async fn get(
            &self,
            name: &str,
            max_bytes: usize,
        ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
            let got = self.inner.get(name, max_bytes).await;
            if name == REMOTE_MANIFEST {
                self.manifest_read.set(true);
            }
            got
        }
        async fn head(&self, name: &str) -> Result<Option<ObjectHead>, AppError> {
            self.upload_once(name).await;
            self.inner.head(name).await
        }
        async fn put(&self, name: &str, bytes: Vec<u8>, ct: &str) -> Result<(), AppError> {
            self.inner.put(name, bytes, ct).await
        }
        async fn put_conditional(
            &self,
            name: &str,
            bytes: Vec<u8>,
            ct: &str,
            precondition: Option<&PutPrecondition>,
        ) -> Result<ConditionalPut, AppError> {
            self.inner
                .put_conditional(name, bytes, ct, precondition)
                .await
        }
        async fn delete(&self, name: &str) -> Result<(), AppError> {
            self.upload_once(name).await;
            self.inner.delete(name).await
        }
        async fn list(&self, dir: &str) -> Result<Vec<ListedObject>, AppError> {
            self.inner.list(dir).await
        }
    }

    /// CCS-225 follow-up: a sweep lists two old orphans and checks its
    /// manifest; then another device uploads a snapshot made of exactly those
    /// orphans. The upload writes them again before committing and the sweep
    /// re-checks their age before deleting, so the new manifest stays whole.
    #[tokio::test]
    async fn sweep_spares_orphans_that_an_upload_reuses_meanwhile() {
        let store = FakeStore::default();
        let hash = committed(
            commit_snapshot(&store, snapshot("db-0", "s-0"), None)
                .await
                .unwrap(),
        );
        // Left two days ago by an upload that failed before its commit.
        let reused = snapshot("db-B", "s-B");
        let orphans = [
            object_name(&reused, REMOTE_DB_SQL),
            object_name(&reused, REMOTE_SKILLS_ZIP),
        ];
        store.write(&orphans[0], reused.db_sql.clone());
        store.write(&orphans[1], reused.skills_zip.clone());
        for orphan in &orphans {
            store.backdate(orphan, 2 * ORPHAN_ARTIFACT_GRACE_HOURS);
        }

        let racing = UploadDuringSweep {
            inner: &store,
            manifest_read: std::cell::Cell::new(false),
            upload: RefCell::new(Some(reused)),
        };
        let removed = sweep_orphan_artifacts(&racing, &hash, Utc::now())
            .await
            .unwrap();
        assert!(racing.upload.borrow().is_none(), "the upload ran mid-sweep");
        assert_eq!(removed, 0);
        for orphan in &orphans {
            assert!(
                store.has(orphan),
                "{orphan} is referenced by the new manifest"
            );
        }
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-B".to_string(), "s-B".to_string())
        );
    }

    /// An object the previous manifest does not reference is written again
    /// even when it is present with the right size; a referenced one is not.
    #[tokio::test]
    async fn present_but_unreferenced_artifact_is_written_again() {
        let store = FakeStore::default();
        let leftover = artifact("db-1", "sql");
        store.write(&leftover, b"db-1".to_vec());
        store.backdate(&leftover, 2 * ORPHAN_ARTIFACT_GRACE_HOURS);
        committed(
            commit_snapshot(&store, snapshot("db-1", "s"), None)
                .await
                .unwrap(),
        );
        assert_eq!(store.puts_of(&leftover), 1, "the leftover is rewritten");
        let head = store.head(&leftover).await.unwrap().unwrap();
        assert!(head.last_modified.unwrap() > Utc::now() - chrono::Duration::hours(1));

        committed(
            commit_snapshot(&store, snapshot("db-1", "s-2"), None)
                .await
                .unwrap(),
        );
        assert_eq!(store.puts_of(&leftover), 1, "referenced now, so skipped");
    }

    /// The scenarios the live WebDAV/S3 tests run, against the fake store.
    #[tokio::test]
    async fn live_server_scenarios_pass_against_the_fake_store() {
        exercise_round_trip_and_sweep(&FakeStore::default(), "fake").await;
        exercise_conflicts(&FakeStore::default(), "fake").await;
    }

    /// The sweep deletes nothing once another writer has replaced the
    /// manifest it committed, or when the manifest is gone.
    #[tokio::test]
    async fn sweep_stops_when_the_committed_manifest_changed() {
        let store = FakeStore::default();
        let hash = committed(
            commit_snapshot(&store, snapshot("db-0", "s-0"), None)
                .await
                .unwrap(),
        );
        let orphan = artifact("db-lost", "sql");
        store.write(&orphan, b"db-lost".to_vec());
        let later = Utc::now() + chrono::Duration::hours(ORPHAN_ARTIFACT_GRACE_HOURS + 1);

        let other = sha256_hex(b"someone else's manifest");
        assert_eq!(
            sweep_orphan_artifacts(&store, &other, later).await.unwrap(),
            0
        );
        assert!(store.has(&orphan));

        assert_eq!(
            sweep_orphan_artifacts(&store, &hash, later).await.unwrap(),
            1
        );
        assert!(!store.has(&orphan));
        assert!(store.has(&artifact("db-0", "sql")));

        store.write(&orphan, b"db-lost".to_vec());
        store.delete(REMOTE_MANIFEST).await.unwrap();
        assert_eq!(
            sweep_orphan_artifacts(&store, &hash, later).await.unwrap(),
            0
        );
        assert!(store.has(&orphan));
    }

    #[test]
    fn only_content_addressed_names_are_swept() {
        let hash = sha256_hex(b"x");
        assert!(is_content_addressed(&format!("artifacts/{hash}.sql")));
        assert!(is_content_addressed(&format!("artifacts/{hash}.bin")));
        for name in [
            format!("artifacts/{hash}"),
            format!("artifacts/{hash}.sql.bak"),
            format!("artifacts/{hash}.toolongext"),
            format!("artifacts/{}.sql", hash.to_uppercase()),
            format!("artifacts/{}.sql", &hash[1..]),
            format!("artifacts/sub/{hash}.sql"),
            format!("other/{hash}.sql"),
            "manifest.json".to_string(),
        ] {
            assert!(!is_content_addressed(&name), "{name}");
        }
    }

    #[tokio::test]
    async fn truncated_object_at_content_address_is_replaced() {
        let store = FakeStore::default();
        let name = format!("artifacts/{}.sql", sha256_hex(b"db-1"));
        store.write(&name, b"db".to_vec()); // partial leftover
        committed(
            commit_snapshot(&store, snapshot("db-1", "s"), None)
                .await
                .unwrap(),
        );
        assert_eq!(
            download(&store).await.unwrap(),
            ("db-1".to_string(), "s".to_string())
        );
    }
}
