//! Sync engine tests (moved out of `sync_engine.rs`, CCS-1203).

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
    assert!(matches!(&err, AppError::Localized { key, .. } if *key == "sync.passphrase_required"));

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
fn write_legacy_v3_remote(transport: &MemoryTransport, db: &crate::database::Database) -> String {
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
