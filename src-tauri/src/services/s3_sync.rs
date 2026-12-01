//! S3 v2 sync protocol layer.
//!
//! Implements manifest-based synchronization on top of the S3 transport
//! primitives in [`super::s3`]. Artifact set: `db.sql` + `skills.zip`.

use std::collections::BTreeMap;
use std::future::Future;

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::s3::{self, S3Credentials};
use crate::settings::{update_s3_sync_status, S3SyncSettings, WebDavSyncStatus};

use super::sync_protocol::{
    apply_snapshot, artifact_remote_name, localized, persist_sync_success_best_effort, sha256_hex,
    validate_artifact_size_limit, validate_manifest_compat, verify_artifact,
    verify_artifact_digest, ArtifactMeta, ArtifactSource, LocalSnapshot, RemoteLayout,
    SyncManifest, DB_COMPAT_VERSION, MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES, PROTOCOL_VERSION,
    REMOTE_DB_SQL, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
};

// ─── Sync lock ───────────────────────────────────────────────

/// WebDAV 与 S3 共用同一把同步锁（SYNC-09）：两种传输都会改写本地数据库，
/// 并发执行（例如 WebDAV 下载与 S3 上传）会互相覆盖。
pub fn sync_mutex() -> &'static tokio::sync::Mutex<()> {
    crate::services::webdav_sync::sync_mutex()
}

pub async fn run_with_sync_lock<T, Fut>(operation: Fut) -> Result<T, AppError>
where
    Fut: Future<Output = Result<T, AppError>>,
{
    let _guard = sync_mutex().lock().await;
    operation.await
}

// ─── Public API ──────────────────────────────────────────────

/// Check S3 connectivity by issuing a HEAD request against the bucket.
pub async fn check_connection(settings: &S3SyncSettings) -> Result<(), AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    s3::test_connection(&creds).await
}

/// Upload local snapshot (db + skills) to remote S3（手动上传：用户已确认覆盖远端）。
pub async fn upload(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
) -> Result<Value, AppError> {
    upload_with_conflict_check(db, settings, false).await
}

/// 上传；`check_conflict` 为 true 时（自动同步），远端 manifest 的 ETag 与本设备
/// 上次同步记录的不同则拒绝覆盖（SYNC-01）。
pub async fn upload_with_conflict_check(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
    check_conflict: bool,
) -> Result<Value, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);

    if check_conflict {
        let manifest_key = s3_key(settings, REMOTE_MANIFEST);
        let remote_etag = s3::head_object(&creds, &manifest_key).await.unwrap_or(None);
        if crate::services::sync_protocol::remote_changed_since_last_sync(
            settings.status.last_remote_etag.as_deref(),
            remote_etag.as_deref(),
        ) {
            return Err(AppError::localized(
                "sync.conflict",
                "远端数据在本设备上次同步后已被其他设备更新，已取消自动上传以免覆盖。请先下载远端数据，或手动上传覆盖。",
                "The remote snapshot was updated by another device since this device last synced. Auto-upload was cancelled to avoid overwriting it; download first or upload manually to overwrite.",
            ));
        }
    }

    let mut snapshot = crate::services::sync_protocol::build_upload_snapshot(db)?;

    // 自动同步：内容与上次成功同步的快照相同则不上传（只改了时间戳的写入、来回切换的开关等）
    // 例外：共享用量开启且本机用量变了，仍要上传以刷新其他设备看到的汇总（SYNC-F4）
    if check_conflict
        && settings.status.last_snapshot_id.as_deref() == Some(snapshot.snapshot_id.as_str())
        && !crate::services::usage_sync::shared_usage_stale(db)
    {
        return Ok(serde_json::json!({ "status": "unchanged" }));
    }
    let uploaded_snapshot_id = snapshot.snapshot_id.clone();

    // 原子上传（SYNC-04）：先传内容寻址对象，manifest 最后写。中途失败时远端的
    // manifest 仍指向上一份完整快照，其他设备照常可下载。
    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let (previous, remote_unreadable): (Option<(SyncManifest, Vec<u8>)>, bool) =
        match s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES).await {
            Ok(Some((bytes, _))) => match serde_json::from_slice::<SyncManifest>(&bytes) {
                Ok(m) => (Some((m, bytes)), false),
                Err(_) => (None, true),
            },
            Ok(None) => (None, false),
            Err(e) => {
                log::debug!("[S3] previous manifest unreadable, uploading without reuse: {e}");
                (None, true)
            }
        };
    // 合并设备列表并按远端设备能力选择加密格式（SYNC-10）
    snapshot.seal_for_upload(previous.as_ref().map(|(m, _)| m), remote_unreadable)?;
    // 跨设备用量（SYNC-F4）：合并进远端 usage.json，或原样保留其他设备的数据
    let prev_manifest = previous.as_ref().map(|(m, _)| m);
    let prev_usage = match prev_manifest {
        Some(prev) if crate::services::usage_sync::upload_needs_remote_usage(Some(prev)) => {
            download_and_verify(
                settings,
                &creds,
                crate::services::usage_sync::REMOTE_USAGE_JSON,
                &prev.artifacts,
            )
            .await
            .map_err(|e| log::warn!("[S3] remote usage.json unreadable: {e}"))
            .ok()
        }
        _ => None,
    };
    let usage_fingerprint = crate::services::usage_sync::attach_to_snapshot(
        db,
        &mut snapshot,
        prev_manifest,
        prev_usage,
    )?;

    // 保留历史快照（SYNC-F3）：上一份 manifest 归档后才写新 manifest
    let plan = snapshot.plan_upload_with_history(
        previous.as_ref().map(|(m, _)| m),
        previous.as_ref().map(|(_, b)| b.as_slice()),
        crate::services::sync_protocol::SNAPSHOT_HISTORY_KEEP,
    )?;
    for (remote_name, artifact_name) in &plan.uploads {
        let key = s3_key(settings, remote_name);
        upload_artifact(&creds, &key, &snapshot, artifact_name).await?;
    }
    if let Some((name, bytes)) = &plan.archive {
        s3::put_object(
            &creds,
            &s3_key(settings, name),
            bytes.clone(),
            "application/json",
        )
        .await?;
    }

    s3::put_object(
        &creds,
        &manifest_key,
        snapshot.manifest_bytes.clone(),
        "application/json",
    )
    .await?;

    // 旧版客户端读取固定对象名；它们会按 manifest 校验 sha256，副本未写完时只会报错重试。
    for artifact_name in &plan.legacy_copies {
        let key = s3_key(settings, artifact_name);
        if let Err(e) = upload_artifact(&creds, &key, &snapshot, artifact_name).await {
            log::warn!("[S3] legacy copy {artifact_name} not updated: {e}");
        }
    }
    for path in &plan.garbage {
        if let Err(e) = s3::delete_object(&creds, &s3_key(settings, path)).await {
            log::debug!("[S3] cleanup of {path} failed: {e}");
        }
    }

    // Fetch etag (best-effort, don't fail the upload)
    let etag = match s3::head_object(&creds, &manifest_key).await {
        Ok(e) => e,
        Err(e) => {
            log::debug!("[S3] Failed to fetch ETag after upload: {e}");
            None
        }
    };

    let _persisted = persist_sync_success_best_effort(
        settings,
        snapshot.manifest_hash,
        etag,
        persist_sync_success,
    );
    settings.status.last_snapshot_id = Some(uploaded_snapshot_id);
    if let Err(e) = update_s3_sync_status(settings.status.clone()) {
        log::debug!("persist last snapshot id failed: {e}");
    }
    if let Some(fingerprint) = usage_fingerprint {
        crate::services::usage_sync::record_shared_usage(&fingerprint);
    }
    Ok(serde_json::json!({ "status": "uploaded" }))
}

/// Download remote snapshot and apply to local database + skills.
pub async fn download(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);

    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let (manifest_bytes, etag) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES)
        .await?
        .ok_or_else(|| {
            localized(
                "s3.sync.remote_empty",
                "远端没有可下载的同步数据",
                "No downloadable sync data found on the remote.",
            )
        })?;

    let manifest: SyncManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;

    validate_manifest_compat(&manifest, RemoteLayout::Current)?;

    // Download and verify artifacts
    let db_sql =
        download_and_verify_to_file(settings, &creds, REMOTE_DB_SQL, &manifest.artifacts).await?;
    let skills_zip =
        download_and_verify_to_file(settings, &creds, REMOTE_SKILLS_ZIP, &manifest.artifacts)
            .await?;

    // 加密快照先解密（FEAT-12）；口令缺失或错误时在改动任何本地数据前失败
    crate::services::sync_protocol::decrypt_downloaded(
        &manifest,
        &db_sql,
        &skills_zip,
        crate::services::sync_protocol::configured_sync_passphrase().as_deref(),
    )?;

    // Apply snapshot（其写入不是用户修改，不触发自动上传，SYNC-09）
    let backup_id = crate::services::webdav_auto_sync::as_sync_own_writes(|| {
        apply_snapshot(db, &db_sql, &skills_zip, manifest.categories.as_deref())
    })?;

    store_remote_usage(settings, &creds, &manifest).await;

    let manifest_hash = sha256_hex(&manifest_bytes);
    settings.status.last_snapshot_id = Some(
        crate::services::sync_protocol::local_snapshot_id_after_import(db)
            .unwrap_or_else(|| manifest.snapshot_id.clone()),
    );
    let _persisted =
        persist_sync_success_best_effort(settings, manifest_hash, etag, persist_sync_success);
    Ok(serde_json::json!({ "status": "downloaded", "backupId": backup_id }))
}

/// 下载远端 usage.json 存为本机侧车文件（SYNC-F4，尽力而为）
async fn store_remote_usage(
    settings: &S3SyncSettings,
    creds: &S3Credentials,
    manifest: &SyncManifest,
) -> bool {
    use crate::services::usage_sync::{store_downloaded, REMOTE_USAGE_JSON};
    if !manifest.artifacts.contains_key(REMOTE_USAGE_JSON) {
        return false;
    }
    match download_and_verify(settings, creds, REMOTE_USAGE_JSON, &manifest.artifacts).await {
        Ok(bytes) => {
            store_downloaded(manifest, bytes);
            true
        }
        Err(e) => {
            log::warn!("[S3] usage.json download failed: {e}");
            false
        }
    }
}

/// 只刷新跨设备用量，不导入数据库（SYNC-F4）。远端没有用量数据时返回 false
pub(crate) async fn refresh_remote_usage(settings: &S3SyncSettings) -> Result<bool, AppError> {
    let Some(head) = fetch_remote_head(settings).await? else {
        return Ok(false);
    };
    let creds = creds_for(settings);
    Ok(store_remote_usage(settings, &creds, &head.manifest).await)
}

/// 远端快照列表：当前 + 历史（SYNC-F3）
pub(crate) async fn list_snapshots(
    settings: &S3SyncSettings,
) -> Result<Vec<crate::services::sync_protocol::RemoteSnapshotEntry>, AppError> {
    Ok(fetch_remote_head(settings)
        .await?
        .map(|head| crate::services::sync_protocol::list_remote_snapshots(&head.manifest))
        .unwrap_or_default())
}

/// 从远端历史快照还原（SYNC-F3），返回导入前的安全备份 ID
pub(crate) async fn restore_snapshot(
    db: &crate::database::Database,
    settings: &mut S3SyncSettings,
    manifest_path: &str,
) -> Result<String, AppError> {
    settings.validate()?;
    crate::services::sync_protocol::validate_archived_manifest_name(manifest_path)?;
    let creds = creds_for(settings);
    let (bytes, _) = s3::get_object(&creds, &s3_key(settings, manifest_path), MAX_MANIFEST_BYTES)
        .await?
        .ok_or_else(|| {
            localized(
                "sync.snapshot_missing",
                "远端找不到该历史快照（可能已被清理）",
                "That snapshot is no longer on the remote (it may have been cleaned up).",
            )
        })?;
    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: manifest_path.to_string(),
        source: e,
    })?;
    validate_manifest_compat(&manifest, RemoteLayout::Current)?;
    let db_sql =
        download_and_verify_to_file(settings, &creds, REMOTE_DB_SQL, &manifest.artifacts).await?;
    let skills_zip =
        download_and_verify_to_file(settings, &creds, REMOTE_SKILLS_ZIP, &manifest.artifacts)
            .await?;
    crate::services::sync_protocol::decrypt_downloaded(
        &manifest,
        &db_sql,
        &skills_zip,
        crate::services::sync_protocol::configured_sync_passphrase().as_deref(),
    )?;
    let backup_id = crate::services::webdav_auto_sync::as_sync_own_writes(|| {
        apply_snapshot(db, &db_sql, &skills_zip, manifest.categories.as_deref())
    })?;
    settings.status.last_snapshot_id = None;
    if let Err(e) = update_s3_sync_status(settings.status.clone()) {
        log::debug!("persist sync status after snapshot restore failed: {e}");
    }
    Ok(backup_id)
}

/// 远端当前 manifest 与 ETag（SYNC-F1 冲突检查）；远端为空时返回 None
pub(crate) async fn fetch_remote_head(
    settings: &S3SyncSettings,
) -> Result<Option<crate::services::sync_conflict::RemoteHead>, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    let manifest_key = s3_key(settings, REMOTE_MANIFEST);
    let Some((bytes, etag)) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES).await?
    else {
        return Ok(None);
    };
    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })?;
    Ok(Some(crate::services::sync_conflict::RemoteHead {
        manifest,
        etag,
    }))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &S3SyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let creds = creds_for(settings);
    let manifest_key = s3_key(settings, REMOTE_MANIFEST);

    let Some((bytes, _)) = s3::get_object(&creds, &manifest_key, MAX_MANIFEST_BYTES).await? else {
        return Ok(None);
    };

    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })?;

    let compatible = validate_manifest_compat(&manifest, RemoteLayout::Current).is_ok();

    let payload = serde_json::json!({
        "deviceName": manifest.device_name,
        "createdAt": manifest.created_at,
        "snapshotId": manifest.snapshot_id,
        "version": manifest.version,
        "protocolVersion": manifest.version,
        "dbCompatVersion": manifest.db_compat_version,
        "compatible": compatible,
        "artifacts": manifest.artifacts.keys().collect::<Vec<_>>(),
        "layout": RemoteLayout::Current.as_str(),
        "remotePath": s3_dir_display(settings),
    });

    Ok(Some(payload))
}

// ─── Sync status persistence ─────────────────────────────────

fn persist_sync_success(
    settings: &mut S3SyncSettings,
    manifest_hash: String,
    etag: Option<String>,
) -> Result<(), AppError> {
    let status = WebDavSyncStatus {
        last_sync_at: Some(Utc::now().timestamp()),
        last_error: None,
        last_error_source: None,
        last_local_manifest_hash: Some(manifest_hash.clone()),
        last_remote_manifest_hash: Some(manifest_hash),
        last_remote_etag: etag,
        last_snapshot_id: settings.status.last_snapshot_id.clone(),
    };
    settings.status = status.clone();
    update_s3_sync_status(status)
}

// ─── Download & verify ───────────────────────────────────────

async fn download_and_verify(
    settings: &S3SyncSettings,
    creds: &S3Credentials,
    artifact_name: &str,
    artifacts: &BTreeMap<String, ArtifactMeta>,
) -> Result<Vec<u8>, AppError> {
    let meta = artifacts.get(artifact_name).ok_or_else(|| {
        localized(
            "s3.sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {artifact_name}"),
            format!("Manifest missing artifact: {artifact_name}"),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;

    let key = s3_key(settings, &artifact_remote_name(artifact_name, meta)?);
    let (bytes, _) = s3::get_object(creds, &key, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "s3.sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {artifact_name}"),
                format!("Remote artifact file missing: {artifact_name}"),
            )
        })?;

    verify_artifact(&bytes, artifact_name, meta)?;
    Ok(bytes)
}

/// 下载 artifact 到临时文件并流式校验（SYNC-10）
async fn download_and_verify_to_file(
    settings: &S3SyncSettings,
    creds: &S3Credentials,
    artifact_name: &str,
    artifacts: &BTreeMap<String, ArtifactMeta>,
) -> Result<tempfile::TempPath, AppError> {
    let meta = artifacts.get(artifact_name).ok_or_else(|| {
        localized(
            "s3.sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {artifact_name}"),
            format!("Manifest missing artifact: {artifact_name}"),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;
    let key = s3_key(settings, &artifact_remote_name(artifact_name, meta)?);
    let dest = tempfile::NamedTempFile::new()
        .map_err(|e| AppError::Message(format!("创建临时文件失败: {e}")))?
        .into_temp_path();
    let (sha, size) = s3::get_object_to_file(creds, &key, MAX_SYNC_ARTIFACT_BYTES as usize, &dest)
        .await?
        .ok_or_else(|| {
            localized(
                "s3.sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {artifact_name}"),
                format!("Remote artifact file missing: {artifact_name}"),
            )
        })?;
    verify_artifact_digest(&sha, size, artifact_name, meta)?;
    Ok(dest)
}

async fn upload_artifact(
    creds: &S3Credentials,
    key: &str,
    snapshot: &LocalSnapshot,
    artifact_name: &str,
) -> Result<(), AppError> {
    let content_type = artifact_content_type(artifact_name);
    match snapshot.artifact_source(artifact_name) {
        Some(ArtifactSource::Bytes(bytes)) => {
            s3::put_object(creds, key, bytes.to_vec(), content_type).await
        }
        Some(ArtifactSource::File(path)) => {
            s3::put_object_file(creds, key, path, content_type).await
        }
        None => Ok(()),
    }
}

// ─── S3 key helpers ──────────────────────────────────────────

fn artifact_content_type(artifact_name: &str) -> &'static str {
    if artifact_name.ends_with(".zip") {
        "application/zip"
    } else {
        "application/sql"
    }
}

/// Build the S3 object key for a given artifact.
///
/// Format: `{remote_root}/v{PROTOCOL_VERSION}/db-v{DB_COMPAT_VERSION}/{profile}/{artifact}`
/// Example: `cc-switch-sync/v2/db-v6/default/manifest.json`
fn s3_key(settings: &S3SyncSettings, artifact: &str) -> String {
    format!(
        "{}/v{}/db-v{}/{}/{}",
        settings.remote_root, PROTOCOL_VERSION, DB_COMPAT_VERSION, settings.profile, artifact
    )
}

fn s3_dir_display(settings: &S3SyncSettings) -> String {
    format!(
        "{}/v{}/db-v{}/{}",
        settings.remote_root, PROTOCOL_VERSION, DB_COMPAT_VERSION, settings.profile
    )
}

fn creds_for(settings: &S3SyncSettings) -> S3Credentials {
    S3Credentials {
        access_key_id: settings.access_key_id.clone(),
        secret_access_key: settings.secret_access_key.clone(),
        region: settings.region.clone(),
        bucket: settings.bucket.clone(),
        endpoint: settings.endpoint.clone(),
    }
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn test_settings() -> S3SyncSettings {
        S3SyncSettings {
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..S3SyncSettings::default()
        }
    }

    #[test]
    fn s3_key_uses_v2_and_correct_format() {
        let settings = test_settings();
        let key = s3_key(&settings, "manifest.json");
        assert_eq!(key, "cc-switch-sync/v2/db-v6/default/manifest.json");
    }

    #[test]
    fn s3_key_with_custom_profile() {
        let settings = S3SyncSettings {
            remote_root: "my-root".to_string(),
            profile: "work".to_string(),
            ..S3SyncSettings::default()
        };
        assert_eq!(s3_key(&settings, "db.sql"), "my-root/v2/db-v6/work/db.sql");
    }

    #[test]
    fn s3_key_matches_expected_pattern() {
        let settings = test_settings();
        let key = s3_key(&settings, "skills.zip");
        // Should follow {remote_root}/v{version}/db-v{db}/{profile}/{artifact}
        let parts: Vec<&str> = key.splitn(5, '/').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[0], "cc-switch-sync");
        assert_eq!(parts[1], "v2");
        assert_eq!(parts[2], "db-v6");
        assert_eq!(parts[3], "default");
        assert_eq!(parts[4], "skills.zip");
    }

    #[test]
    fn sync_mutex_is_shared_with_webdav() {
        assert!(std::ptr::eq(
            sync_mutex(),
            crate::services::webdav_sync::sync_mutex()
        ));
    }

    #[test]
    fn sync_mutex_is_singleton() {
        let m1 = sync_mutex();
        let m2 = sync_mutex();
        assert!(
            std::ptr::eq(m1, m2),
            "sync_mutex must return the same instance"
        );
    }

    #[test]
    fn creds_for_maps_all_fields() {
        let settings = S3SyncSettings {
            access_key_id: "AKID".to_string(),
            secret_access_key: "SECRET".to_string(),
            region: "us-west-2".to_string(),
            bucket: "my-bucket".to_string(),
            endpoint: "minio.local:9000".to_string(),
            ..S3SyncSettings::default()
        };
        let creds = creds_for(&settings);
        assert_eq!(creds.access_key_id, "AKID");
        assert_eq!(creds.secret_access_key, "SECRET");
        assert_eq!(creds.region, "us-west-2");
        assert_eq!(creds.bucket, "my-bucket");
        assert_eq!(creds.endpoint, "minio.local:9000");
    }
}
