//! Content-addressed snapshot upload/download shared by WebDAV and S3 (CCS-151).
//!
//! Upload order for a v3 snapshot:
//! 1. (auto upload) re-write the manifest that was read under `If-Match`, so
//!    an upload whose view is already stale stops before writing anything.
//!    This does not lock out a writer that read the same manifest: on S3 the
//!    ETag is the content MD5, so re-writing identical bytes keeps the ETag.
//!    The conditional manifest PUT in step 3 is what serializes writers;
//! 2. PUT each artifact to `artifacts/<sha256>.<ext>`, skipped when a HEAD
//!    shows the object already exists with the expected size;
//! 3. PUT `manifest.json` — the single commit point (conditional for auto upload);
//! 4. re-HEAD the committed manifest's artifacts and re-upload any that are
//!    missing (e.g. collected by a concurrent writer's GC);
//! 5. garbage collection of artifacts no longer referenced by the new manifest
//!    or its retained history — only after a commit under a strong `If-Match`,
//!    since an unconditional commit may race another writer that still
//!    references them — and a one-time removal of the legacy v2 objects.
//!
//! Because artifacts are never overwritten in place, a failure before step 3
//! leaves the previously committed snapshot intact, and whichever manifest
//! wins a race references artifacts its writer uploaded (or found) first.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::AppError;

use super::sync_protocol::{
    artifact_object_name, localized, serialize_manifest, sha256_hex, validate_artifact_size_limit,
    verify_artifact, ArtifactMeta, ConditionalPut, LocalSnapshot, PutPrecondition, RemoteManifest,
    SyncManifest, CONTENT_ADDRESSED_PROTOCOL_VERSION, MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES,
    PROTOCOL_FORMAT, REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
    RETAINED_PREVIOUS_SNAPSHOTS,
};

/// Metadata from a HEAD request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ObjectHead {
    pub etag: Option<String>,
    pub size: Option<u64>,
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

    // 2. Content-addressed artifacts; skip what is already there.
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
        if artifact_present(store, &name, meta.size).await? {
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

    Ok(CommitOutcome::Committed {
        manifest_hash,
        etag,
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::sync_protocol::{DB_COMPAT_VERSION, PROTOCOL_VERSION};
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
            v
        }
        fn has(&self, name: &str) -> bool {
            self.objects.borrow().contains_key(name)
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
    }

    fn snapshot(db: &str, skills: &str) -> LocalSnapshot {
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
                snapshot_id: crate::services::sync_protocol::compute_snapshot_id(&artifacts),
                artifacts,
                history: Vec::new(),
            },
        }
    }

    /// Download and verify the committed snapshot like a second device would.
    async fn download(store: &FakeStore) -> Result<(String, String), AppError> {
        let (bytes, _) = store.manifest().expect("manifest");
        let manifest: SyncManifest = serde_json::from_slice(&bytes).unwrap();
        let db = download_artifact(store, &manifest, REMOTE_DB_SQL).await?;
        let skills = download_artifact(store, &manifest, REMOTE_SKILLS_ZIP).await?;
        Ok((
            String::from_utf8(db).unwrap(),
            String::from_utf8(skills).unwrap(),
        ))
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
