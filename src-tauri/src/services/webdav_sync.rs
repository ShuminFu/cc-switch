//! WebDAV v2 sync protocol layer with DB compatibility subdirectories.
//!
//! Implements manifest-based synchronization on top of the HTTP transport
//! primitives in [`super::webdav`]. Artifact set: `db.sql` + `skills.zip`.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::OnceLock;

use chrono::Utc;
use serde_json::Value;

use crate::error::AppError;
use crate::services::webdav::{
    auth_from_credentials, build_remote_url, delete_remote, ensure_remote_directories, get_bytes,
    get_to_file, head_etag, path_segments, put_bytes, put_file, test_connection, WebDavAuth,
};
use crate::settings::{update_webdav_sync_status, WebDavSyncSettings, WebDavSyncStatus};

use super::sync_protocol::{
    apply_snapshot, artifact_remote_name, effective_db_compat_version, localized,
    persist_sync_success_best_effort, sha256_hex, validate_artifact_size_limit,
    validate_manifest_compat, verify_artifact, verify_artifact_digest, ArtifactMeta,
    ArtifactSource, LocalSnapshot, RemoteLayout, SyncManifest, DB_COMPAT_VERSION,
    MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES, PROTOCOL_VERSION, REMOTE_DB_SQL, REMOTE_MANIFEST,
    REMOTE_SKILLS_ZIP,
};

pub(crate) mod archive;

// ─── Sync lock ───────────────────────────────────────────────

pub fn sync_mutex() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

pub async fn run_with_sync_lock<T, Fut>(operation: Fut) -> Result<T, AppError>
where
    Fut: Future<Output = Result<T, AppError>>,
{
    let _guard = sync_mutex().lock().await;
    operation.await
}

struct RemoteSnapshot {
    layout: RemoteLayout,
    manifest: SyncManifest,
    manifest_bytes: Vec<u8>,
    manifest_etag: Option<String>,
}
// ─── Public API ──────────────────────────────────────────────

/// Check WebDAV connectivity and ensure remote directory structure.
pub async fn check_connection(settings: &WebDavSyncSettings) -> Result<(), AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    test_connection(&settings.base_url, &auth).await?;
    let dir_segs = remote_dir_segments(settings, RemoteLayout::Current);
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;
    Ok(())
}

/// Upload local snapshot (db + skills) to remote（手动上传：用户已确认覆盖远端）。
pub async fn upload(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    upload_with_conflict_check(db, settings, false).await
}

/// 上传；`check_conflict` 为 true 时（自动同步），若远端 manifest 的 ETag 与本设备
/// 上次同步记录的不同（其他设备已上传），拒绝覆盖（SYNC-01）。
pub async fn upload_with_conflict_check(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
    check_conflict: bool,
) -> Result<Value, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let dir_segs = remote_dir_segments(settings, RemoteLayout::Current);
    ensure_remote_directories(&settings.base_url, &dir_segs, &auth).await?;

    if check_conflict {
        let manifest_url = remote_file_url(settings, RemoteLayout::Current, REMOTE_MANIFEST)?;
        let remote_etag = head_etag(&manifest_url, &auth).await.unwrap_or(None);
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

    // 原子上传（SYNC-04）：先传内容寻址文件，manifest 最后写。中途失败时远端的
    // manifest 仍指向上一份完整快照，其他设备照常可下载。
    let (previous, remote_unreadable) =
        match fetch_remote_snapshot(settings, &auth, RemoteLayout::Current).await {
            Ok(found) => (found, false),
            Err(e) => {
                log::debug!("[WebDAV] previous manifest unreadable, uploading without reuse: {e}");
                (None, true)
            }
        };
    // 合并设备列表并按远端设备能力选择加密格式（SYNC-10）
    snapshot.seal_for_upload(previous.as_ref().map(|s| &s.manifest), remote_unreadable)?;
    // 跨设备用量（SYNC-F4）：合并进远端 usage.json，或原样保留其他设备的数据
    let prev_manifest = previous.as_ref().map(|s| &s.manifest);
    let prev_usage = match prev_manifest {
        Some(prev) if crate::services::usage_sync::upload_needs_remote_usage(Some(prev)) => {
            download_and_verify(
                settings,
                &auth,
                RemoteLayout::Current,
                crate::services::usage_sync::REMOTE_USAGE_JSON,
                &prev.artifacts,
            )
            .await
            .map_err(|e| log::warn!("[WebDAV] remote usage.json unreadable: {e}"))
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
        previous.as_ref().map(|s| &s.manifest),
        previous.as_ref().map(|s| s.manifest_bytes.as_slice()),
        crate::services::sync_protocol::SNAPSHOT_HISTORY_KEEP,
    )?;
    for (remote_name, artifact_name) in &plan.uploads {
        let url = remote_file_url(settings, RemoteLayout::Current, remote_name)?;
        upload_artifact(&url, &auth, &snapshot, artifact_name).await?;
    }
    if let Some((name, bytes)) = &plan.archive {
        let url = remote_file_url(settings, RemoteLayout::Current, name)?;
        put_bytes(&url, &auth, bytes.clone(), "application/json").await?;
    }

    let manifest_url = remote_file_url(settings, RemoteLayout::Current, REMOTE_MANIFEST)?;
    put_bytes(
        &manifest_url,
        &auth,
        snapshot.manifest_bytes.clone(),
        "application/json",
    )
    .await?;

    // 旧版客户端读取固定文件名；它们会按 manifest 校验 sha256，副本未写完时只会报错重试。
    for artifact_name in &plan.legacy_copies {
        let url = remote_file_url(settings, RemoteLayout::Current, artifact_name)?;
        if let Err(e) = upload_artifact(&url, &auth, &snapshot, artifact_name).await {
            log::warn!("[WebDAV] legacy copy {artifact_name} not updated: {e}");
        }
    }
    for path in &plan.garbage {
        match remote_file_url(settings, RemoteLayout::Current, path) {
            Ok(url) => {
                if let Err(e) = delete_remote(&url, &auth).await {
                    log::debug!("[WebDAV] cleanup of {path} failed: {e}");
                }
            }
            Err(e) => log::debug!("[WebDAV] cleanup url for {path}: {e}"),
        }
    }

    // Fetch etag (best-effort, don't fail the upload)
    let etag = match head_etag(&manifest_url, &auth).await {
        Ok(e) => e,
        Err(e) => {
            log::debug!("[WebDAV] Failed to fetch ETag after upload: {e}");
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
    if let Err(e) = update_webdav_sync_status(settings.status.clone()) {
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
    settings: &mut WebDavSyncSettings,
) -> Result<Value, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let snapshot = find_remote_snapshot(settings, &auth)
        .await?
        .ok_or_else(|| {
            localized(
                "webdav.sync.remote_empty",
                "远端没有可下载的同步数据",
                "No downloadable sync data found on the remote.",
            )
        })?;

    validate_manifest_compat(&snapshot.manifest, snapshot.layout)?;

    // Download and verify artifacts（流式写入临时文件，SYNC-10）
    let db_sql = download_and_verify_to_file(
        settings,
        &auth,
        snapshot.layout,
        REMOTE_DB_SQL,
        &snapshot.manifest.artifacts,
    )
    .await?;
    let skills_zip = download_and_verify_to_file(
        settings,
        &auth,
        snapshot.layout,
        REMOTE_SKILLS_ZIP,
        &snapshot.manifest.artifacts,
    )
    .await?;

    // 加密快照先解密（FEAT-12）；口令缺失或错误时在改动任何本地数据前失败
    crate::services::sync_protocol::decrypt_downloaded(
        &snapshot.manifest,
        &db_sql,
        &skills_zip,
        crate::services::sync_protocol::configured_sync_passphrase().as_deref(),
    )?;

    // Apply snapshot（其写入不是用户修改，不触发自动上传，SYNC-09）
    let backup_id = crate::services::webdav_auto_sync::as_sync_own_writes(|| {
        apply_snapshot(
            db,
            &db_sql,
            &skills_zip,
            snapshot.manifest.categories.as_deref(),
        )
    })?;

    store_remote_usage(settings, &auth, snapshot.layout, &snapshot.manifest).await;

    let manifest_hash = sha256_hex(&snapshot.manifest_bytes);
    settings.status.last_snapshot_id = Some(
        crate::services::sync_protocol::local_snapshot_id_after_import(db)
            .unwrap_or_else(|| snapshot.manifest.snapshot_id.clone()),
    );
    let _persisted = persist_sync_success_best_effort(
        settings,
        manifest_hash,
        snapshot.manifest_etag,
        persist_sync_success,
    );
    Ok(serde_json::json!({
        "status": "downloaded",
        "sourceLayout": snapshot.layout.as_str(),
        "sourcePath": remote_dir_display(settings, snapshot.layout),
        "backupId": backup_id,
    }))
}

/// 下载远端 usage.json 存为本机侧车文件（SYNC-F4，尽力而为）
async fn store_remote_usage(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
    layout: RemoteLayout,
    manifest: &SyncManifest,
) -> bool {
    use crate::services::usage_sync::{store_downloaded, REMOTE_USAGE_JSON};
    if !manifest.artifacts.contains_key(REMOTE_USAGE_JSON) {
        return false;
    }
    match download_and_verify(
        settings,
        auth,
        layout,
        REMOTE_USAGE_JSON,
        &manifest.artifacts,
    )
    .await
    {
        Ok(bytes) => {
            store_downloaded(manifest, bytes);
            true
        }
        Err(e) => {
            log::warn!("[WebDAV] usage.json download failed: {e}");
            false
        }
    }
}

/// 只刷新跨设备用量，不导入数据库（SYNC-F4）。远端没有用量数据时返回 false
pub(crate) async fn refresh_remote_usage(settings: &WebDavSyncSettings) -> Result<bool, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let Some(snapshot) = find_remote_snapshot(settings, &auth).await? else {
        return Ok(false);
    };
    Ok(store_remote_usage(settings, &auth, snapshot.layout, &snapshot.manifest).await)
}

/// 远端快照列表：当前 + 历史（SYNC-F3）
pub(crate) async fn list_snapshots(
    settings: &WebDavSyncSettings,
) -> Result<Vec<crate::services::sync_protocol::RemoteSnapshotEntry>, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    Ok(find_remote_snapshot(settings, &auth)
        .await?
        .map(|s| crate::services::sync_protocol::list_remote_snapshots(&s.manifest))
        .unwrap_or_default())
}

/// 从远端历史快照还原（SYNC-F3）。导入前创建安全备份并返回其 ID。
/// 远端当前快照不变；本机的同步状态不更新为“已同步”，下次上传会把还原结果推上去。
pub(crate) async fn restore_snapshot(
    db: &crate::database::Database,
    settings: &mut WebDavSyncSettings,
    manifest_path: &str,
) -> Result<String, AppError> {
    settings.validate()?;
    crate::services::sync_protocol::validate_archived_manifest_name(manifest_path)?;
    let auth = auth_for(settings);
    let url = remote_file_url(settings, RemoteLayout::Current, manifest_path)?;
    let (bytes, _) = get_bytes(&url, &auth, MAX_MANIFEST_BYTES)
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
    let db_sql = download_and_verify_to_file(
        settings,
        &auth,
        RemoteLayout::Current,
        REMOTE_DB_SQL,
        &manifest.artifacts,
    )
    .await?;
    let skills_zip = download_and_verify_to_file(
        settings,
        &auth,
        RemoteLayout::Current,
        REMOTE_SKILLS_ZIP,
        &manifest.artifacts,
    )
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
    if let Err(e) = update_webdav_sync_status(settings.status.clone()) {
        log::debug!("persist sync status after snapshot restore failed: {e}");
    }
    Ok(backup_id)
}

/// 远端当前 manifest 与 ETag（SYNC-F1 冲突检查）；远端为空时返回 None
pub(crate) async fn fetch_remote_head(
    settings: &WebDavSyncSettings,
) -> Result<Option<crate::services::sync_conflict::RemoteHead>, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    Ok(find_remote_snapshot(settings, &auth).await?.map(|s| {
        crate::services::sync_conflict::RemoteHead {
            manifest: s.manifest,
            etag: s.manifest_etag,
        }
    }))
}

/// Fetch remote manifest info without downloading artifacts.
pub async fn fetch_remote_info(settings: &WebDavSyncSettings) -> Result<Option<Value>, AppError> {
    settings.validate()?;
    let auth = auth_for(settings);
    let Some(snapshot) = find_remote_snapshot(settings, &auth).await? else {
        return Ok(None);
    };
    let compatible = validate_manifest_compat(&snapshot.manifest, snapshot.layout).is_ok();
    let db_compat_version = effective_db_compat_version(&snapshot.manifest, snapshot.layout);

    let payload = serde_json::json!({
        "deviceName": snapshot.manifest.device_name,
        "createdAt": snapshot.manifest.created_at,
        "snapshotId": snapshot.manifest.snapshot_id,
        "version": snapshot.manifest.version,
        "protocolVersion": snapshot.manifest.version,
        "dbCompatVersion": db_compat_version,
        "compatible": compatible,
        "artifacts": snapshot.manifest.artifacts.keys().collect::<Vec<_>>(),
        "layout": snapshot.layout.as_str(),
        "remotePath": remote_dir_display(settings, snapshot.layout),
    });

    Ok(Some(payload))
}

// ─── Sync status persistence ─────────────────────────────────

fn persist_sync_success(
    settings: &mut WebDavSyncSettings,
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
    update_webdav_sync_status(status)
}

async fn find_remote_snapshot(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
) -> Result<Option<RemoteSnapshot>, AppError> {
    if let Some(snapshot) = fetch_remote_snapshot(settings, auth, RemoteLayout::Current).await? {
        return Ok(Some(snapshot));
    }
    fetch_remote_snapshot(settings, auth, RemoteLayout::Legacy).await
}

async fn fetch_remote_snapshot(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
    layout: RemoteLayout,
) -> Result<Option<RemoteSnapshot>, AppError> {
    let manifest_url = remote_file_url(settings, layout, REMOTE_MANIFEST)?;
    let Some((manifest_bytes, manifest_etag)) =
        get_bytes(&manifest_url, auth, MAX_MANIFEST_BYTES).await?
    else {
        return Ok(None);
    };

    let manifest: SyncManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| AppError::Json {
            path: REMOTE_MANIFEST.to_string(),
            source: e,
        })?;

    Ok(Some(RemoteSnapshot {
        layout,
        manifest,
        manifest_bytes,
        manifest_etag,
    }))
}
// ─── Download & verify ───────────────────────────────────────

async fn download_and_verify(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
    layout: RemoteLayout,
    artifact_name: &str,
    artifacts: &BTreeMap<String, ArtifactMeta>,
) -> Result<Vec<u8>, AppError> {
    let meta = artifacts.get(artifact_name).ok_or_else(|| {
        localized(
            "webdav.sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {artifact_name}"),
            format!("Manifest missing artifact: {artifact_name}"),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;

    let url = remote_file_url(
        settings,
        layout,
        &artifact_remote_name(artifact_name, meta)?,
    )?;
    let (bytes, _) = get_bytes(&url, auth, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "webdav.sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {artifact_name}"),
                format!("Remote artifact file missing: {artifact_name}"),
            )
        })?;

    verify_artifact(&bytes, artifact_name, meta)?;
    Ok(bytes)
}

/// 下载 artifact 到临时文件并流式校验（SYNC-10）
async fn download_and_verify_to_file(
    settings: &WebDavSyncSettings,
    auth: &WebDavAuth,
    layout: RemoteLayout,
    artifact_name: &str,
    artifacts: &BTreeMap<String, ArtifactMeta>,
) -> Result<tempfile::TempPath, AppError> {
    let meta = artifacts.get(artifact_name).ok_or_else(|| {
        localized(
            "webdav.sync.manifest_missing_artifact",
            format!("manifest 中缺少 artifact: {artifact_name}"),
            format!("Manifest missing artifact: {artifact_name}"),
        )
    })?;
    validate_artifact_size_limit(artifact_name, meta.size)?;
    let url = remote_file_url(
        settings,
        layout,
        &artifact_remote_name(artifact_name, meta)?,
    )?;
    let dest = tempfile::NamedTempFile::new()
        .map_err(|e| AppError::Message(format!("创建临时文件失败: {e}")))?
        .into_temp_path();
    let (sha, size) = get_to_file(&url, auth, MAX_SYNC_ARTIFACT_BYTES as usize, &dest)
        .await?
        .ok_or_else(|| {
            localized(
                "webdav.sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {artifact_name}"),
                format!("Remote artifact file missing: {artifact_name}"),
            )
        })?;
    verify_artifact_digest(&sha, size, artifact_name, meta)?;
    Ok(dest)
}

async fn upload_artifact(
    url: &str,
    auth: &WebDavAuth,
    snapshot: &LocalSnapshot,
    artifact_name: &str,
) -> Result<(), AppError> {
    let content_type = artifact_content_type(artifact_name);
    match snapshot.artifact_source(artifact_name) {
        Some(ArtifactSource::Bytes(bytes)) => {
            put_bytes(url, auth, bytes.to_vec(), content_type).await
        }
        Some(ArtifactSource::File(path)) => put_file(url, auth, path, content_type).await,
        None => Ok(()),
    }
}

// ─── Remote path helpers ─────────────────────────────────────

fn artifact_content_type(artifact_name: &str) -> &'static str {
    if artifact_name.ends_with(".zip") {
        "application/zip"
    } else {
        "application/sql"
    }
}

fn remote_dir_segments(settings: &WebDavSyncSettings, layout: RemoteLayout) -> Vec<String> {
    let mut segs = Vec::new();
    segs.extend(path_segments(&settings.remote_root).map(str::to_string));
    segs.push(format!("v{PROTOCOL_VERSION}"));
    if layout == RemoteLayout::Current {
        segs.push(format!("db-v{DB_COMPAT_VERSION}"));
    }
    segs.extend(path_segments(&settings.profile).map(str::to_string));
    segs
}

fn remote_file_url(
    settings: &WebDavSyncSettings,
    layout: RemoteLayout,
    file_name: &str,
) -> Result<String, AppError> {
    let mut segs = remote_dir_segments(settings, layout);
    segs.extend(path_segments(file_name).map(str::to_string));
    build_remote_url(&settings.base_url, &segs)
}

fn remote_dir_display(settings: &WebDavSyncSettings, layout: RemoteLayout) -> String {
    let segs = remote_dir_segments(settings, layout);
    format!("/{}", segs.join("/"))
}

fn auth_for(settings: &WebDavSyncSettings) -> WebDavAuth {
    auth_from_credentials(&settings.username, &settings.password)
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_dir_segments_uses_current_layout() {
        let settings = WebDavSyncSettings {
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        let segs = remote_dir_segments(&settings, RemoteLayout::Current);
        assert_eq!(segs, vec!["cc-switch-sync", "v2", "db-v6", "default"]);
    }

    #[test]
    fn remote_dir_segments_uses_legacy_layout() {
        let settings = WebDavSyncSettings {
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..WebDavSyncSettings::default()
        };
        let segs = remote_dir_segments(&settings, RemoteLayout::Legacy);
        assert_eq!(segs, vec!["cc-switch-sync", "v2", "default"]);
    }
}
