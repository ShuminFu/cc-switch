//! Transport-independent sync engine.
//!
//! WebDAV and S3 only differ in how bytes are stored; everything else —
//! conflict detection (CCS-118), end-to-end encryption (CCS-301), artifact
//! verification and application — lives here and is shared through the
//! [`SyncTransport`] trait. Paths given to a transport are relative to the
//! sync profile directory (e.g. `manifest.json`, `db.sql`).

use std::collections::BTreeMap;

use crate::error::AppError;

use super::sync_crypto::{self, SyncCrypto};
use super::sync_protocol::{
    apply_snapshot, build_local_snapshot, detect_upload_conflict, localized, sha256_hex,
    sync_conflict_error, validate_artifact_size_limit, validate_manifest_compat, verify_artifact,
    ArtifactMeta, RemoteLayout, SyncManifest, MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES,
    REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
};

/// Storage primitives of a sync backend, rooted at the profile directory.
#[allow(async_fn_in_trait)]
pub(crate) trait SyncTransport {
    /// Short name used in error keys and logs (`webdav`, `s3`).
    fn name(&self) -> &'static str;
    /// Make sure the directory `rel_dir` (relative, may be empty) exists.
    async fn ensure_dir(&self, rel_dir: &str) -> Result<(), AppError>;
    async fn put(&self, rel: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), AppError>;
    /// `None` when the object does not exist.
    async fn get(
        &self,
        rel: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, Option<String>)>, AppError>;
    async fn etag(&self, rel: &str) -> Result<Option<String>, AppError>;
}

/// Result of a successful upload.
pub(crate) struct UploadOutcome {
    pub manifest_hash: String,
    pub etag: Option<String>,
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
pub(crate) async fn upload<T: SyncTransport>(
    transport: &T,
    db: &crate::database::Database,
    last_known_remote_hash: Option<&str>,
    force: bool,
) -> Result<UploadOutcome, AppError> {
    transport.ensure_dir("").await?;

    let remote_bytes = transport
        .get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES)
        .await?
        .map(|(bytes, _)| bytes);
    if !force {
        detect_upload_conflict(remote_bytes.as_deref(), last_known_remote_hash)?;
    }
    let remote_encryption = remote_bytes
        .as_deref()
        .and_then(|b| serde_json::from_slice::<SyncManifest>(b).ok())
        .and_then(|m| m.encryption);
    let crypto = sync_crypto::for_upload(remote_encryption.as_ref())?;

    let snapshot = build_local_snapshot(db, crypto.as_ref())?;
    let encrypted = crypto.is_some();

    // Artifacts first, manifest last (best-effort consistency).
    for (name, bytes) in snapshot.artifacts {
        transport
            .put(&name, bytes, content_type_for(&name, encrypted))
            .await?;
    }
    transport
        .put(
            REMOTE_MANIFEST,
            snapshot.manifest_bytes.clone(),
            "application/json",
        )
        .await?;

    // Race check: another device may have uploaded between our pre-check and
    // the manifest write. Read it back; if it is not ours, report a conflict.
    if let Some((remote, _)) = transport.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await? {
        if sha256_hex(&remote) != snapshot.manifest_hash {
            let (device, created_at) = serde_json::from_slice::<SyncManifest>(&remote)
                .map(|m| (m.device_name, m.created_at))
                .unwrap_or_else(|_| ("unknown".to_string(), "unknown".to_string()));
            return Err(sync_conflict_error(&device, &created_at));
        }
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
    })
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
    let manifest = &remote.manifest;
    validate_manifest_compat(manifest, layout)?;
    let crypto = sync_crypto::for_download(manifest.encryption.as_ref())?;

    let db_sql = fetch_artifact(transport, manifest, REMOTE_DB_SQL, crypto.as_ref()).await?;
    let skills_zip =
        fetch_artifact(transport, manifest, REMOTE_SKILLS_ZIP, crypto.as_ref()).await?;

    apply_snapshot(db, &db_sql, &skills_zip)
}

pub(crate) async fn fetch_artifact<T: SyncTransport>(
    transport: &T,
    manifest: &SyncManifest,
    name: &str,
    crypto: Option<&SyncCrypto>,
) -> Result<Vec<u8>, AppError> {
    let bytes = fetch_verified(transport, &manifest.artifacts, name).await?;
    match crypto {
        Some(crypto) => crypto.decrypt_artifact(name, &bytes),
        None => Ok(bytes),
    }
}

async fn fetch_verified<T: SyncTransport>(
    transport: &T,
    artifacts: &BTreeMap<String, ArtifactMeta>,
    name: &str,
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
        .get(name, MAX_SYNC_ARTIFACT_BYTES as usize)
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
        "compatible": compatible,
        "encrypted": manifest.encryption.is_some(),
        "artifacts": manifest.artifacts.keys().collect::<Vec<_>>(),
        "layout": layout.as_str(),
        "remotePath": remote_path,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// In-memory transport for engine tests.
    #[derive(Default)]
    pub(crate) struct MemoryTransport {
        pub objects: Mutex<HashMap<String, Vec<u8>>>,
    }

    impl SyncTransport for MemoryTransport {
        fn name(&self) -> &'static str {
            "memory"
        }
        async fn ensure_dir(&self, _rel_dir: &str) -> Result<(), AppError> {
            Ok(())
        }
        async fn put(&self, rel: &str, bytes: Vec<u8>, _ct: &str) -> Result<(), AppError> {
            self.objects.lock().unwrap().insert(rel.to_string(), bytes);
            Ok(())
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
                .map(|b| (b.clone(), Some(sha256_hex(b)))))
        }
        async fn etag(&self, rel: &str) -> Result<Option<String>, AppError> {
            Ok(self.objects.lock().unwrap().get(rel).map(|b| sha256_hex(b)))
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

    #[tokio::test]
    #[serial_test::serial]
    async fn plaintext_remote_is_still_downloadable_with_passphrase_set() {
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
        download_and_apply(&transport, &target, &remote, RemoteLayout::Current)
            .await
            .unwrap();
        assert_eq!(provider_count(&target), 1);
        sync_crypto::set_test_passphrase(None);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}
