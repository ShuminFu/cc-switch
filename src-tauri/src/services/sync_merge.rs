//! Conflict-aware sync (TS-01), background pull (TS-02), device list and
//! passphrase rotation (TS-05) on top of [`SyncTransport`].
//!
//! Merge, per record (see `sync_records`): with `L` = local hash, `R` =
//! remote hash and `B` = hash at the last successful sync,
//!
//! * `L == R` — in sync;
//! * `L == B` — only the remote changed: take the remote record;
//! * `R == B` — only the local record changed: keep it (and upload);
//! * otherwise — a true conflict: the user picks a side.
//!
//! Remote records come from the uploaded `db.sql`, so remotes written by
//! older versions (snapshot-only) merge too. The merged database is
//! uploaded as a normal snapshot, so older clients can still download it.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::database::Database;
use crate::error::AppError;

use super::sync_protocol::{
    build_local_snapshot_with, decode_and_verify_artifact_with, localized, sha256_hex,
    validate_artifact_size_limit, validate_manifest_compat, RemoteChange, RemoteLayout,
    SyncManifest, MAX_MANIFEST_BYTES, MAX_SYNC_ARTIFACT_BYTES, REMOTE_CHANGELOG, REMOTE_DB_SQL,
    REMOTE_DEVICES, REMOTE_MANIFEST, REMOTE_SKILLS_ZIP,
};
use super::sync_records::{self, ChangeEntry, Record, Records};
use super::sync_transport::SyncTransport;

// ─── DTOs ────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub enum ConflictSide {
    Local,
    Remote,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ConflictField {
    pub field: String,
    pub local: Option<String>,
    pub remote: Option<String>,
}

/// A record edited on both sides since the last sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct SyncConflict {
    pub key: String,
    pub kind: String,
    pub label: String,
    pub local_deleted: bool,
    pub remote_deleted: bool,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub local_updated_at: Option<i64>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub remote_updated_at: Option<i64>,
    pub remote_device: Option<String>,
    pub fields: Vec<ConflictField>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub enum SyncOutcomeStatus {
    /// Nothing changed on either side.
    Unchanged,
    /// Remote had nothing new; local changes were uploaded.
    Uploaded,
    /// Remote changes were applied; nothing local to upload.
    RemoteApplied,
    /// Both sides changed; merged and uploaded.
    Merged,
    /// True conflicts need a decision (nothing uploaded).
    Conflicts,
    /// Background pull skipped: local changes are not synced yet (TS-02).
    LocalChangesPending,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct SyncOutcome {
    pub status: SyncOutcomeStatus,
    pub applied_remote: u32,
    pub kept_local: u32,
    pub conflicts: Vec<SyncConflict>,
    /// Hash of the remote manifest after this run (persisted by the caller).
    pub manifest_hash: Option<String>,
}

impl SyncOutcome {
    fn new(status: SyncOutcomeStatus) -> Self {
        Self {
            status,
            applied_remote: 0,
            kept_local: 0,
            conflicts: Vec::new(),
            manifest_hash: None,
        }
    }
}

/// A device that synced (TS-05).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct SyncDevice {
    pub device_id: String,
    pub name: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub last_seen: i64,
    pub app_version: String,
    #[serde(default)]
    pub platform: String,
    /// Filled when listing: this machine.
    #[serde(default)]
    pub current: bool,
    /// Filled when listing: last seen before the latest passphrase rotation,
    /// so it will be asked for the new passphrase.
    #[serde(default)]
    pub needs_passphrase: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct DevicesFile {
    #[serde(default)]
    devices: Vec<SyncDevice>,
}

// ─── Context ─────────────────────────────────────────────────

pub(crate) struct MergeContext<'a> {
    pub db: &'a Database,
    pub device_id: &'a str,
    pub device_name: &'a str,
    pub passphrase: Option<&'a str>,
    /// `"<rotatedAt>|<device>"` this device knows about.
    pub known_rotation: Option<&'a str>,
    pub last_remote_hash: Option<&'a str>,
    pub resolutions: &'a HashMap<String, ConflictSide>,
    /// Never upload (background pull).
    pub pull_only: bool,
}

// ─── Plan ────────────────────────────────────────────────────

#[derive(Debug, Default)]
pub(crate) struct MergePlan {
    pub take_remote: Vec<String>,
    pub keep_local: Vec<String>,
    pub in_sync: Vec<String>,
    pub conflicts: Vec<String>,
}

/// Decide, per record, which side wins.
pub(crate) fn plan_merge(
    local: &Records,
    remote: &Records,
    log: &HashMap<String, ChangeEntry>,
    resolutions: &HashMap<String, ConflictSide>,
) -> MergePlan {
    let mut keys: Vec<&String> = local
        .keys()
        .chain(remote.keys())
        .chain(
            log.iter()
                .filter(|(_, e)| e.base_hash.is_some())
                .map(|(k, _)| k),
        )
        .collect();
    keys.sort();
    keys.dedup();
    let mut plan = MergePlan::default();
    for key in keys {
        let l = local.get(key).map(|r| r.hash.as_str());
        let r = remote.get(key).map(|r| r.hash.as_str());
        let b = log.get(key).and_then(|e| e.base_hash.as_deref());
        let bucket = if l == r {
            &mut plan.in_sync
        } else if l == b {
            &mut plan.take_remote
        } else if r == b {
            &mut plan.keep_local
        } else {
            match resolutions.get(key) {
                Some(ConflictSide::Local) => &mut plan.keep_local,
                Some(ConflictSide::Remote) => &mut plan.take_remote,
                None => &mut plan.conflicts,
            }
        };
        bucket.push(key.clone());
    }
    plan
}

fn conflict_of(
    key: &str,
    local: Option<&Record>,
    remote: Option<&Record>,
    log: &HashMap<String, ChangeEntry>,
    meta: &BTreeMap<String, RemoteChange>,
) -> SyncConflict {
    let label = local
        .or(remote)
        .map(Record::label)
        .unwrap_or_else(|| key.to_string());
    SyncConflict {
        key: key.to_string(),
        kind: sync_records::kind_of_key(key).to_string(),
        label,
        local_deleted: local.is_none(),
        remote_deleted: remote.is_none(),
        local_updated_at: log.get(key).map(|e| e.updated_at),
        remote_updated_at: meta.get(key).map(|m| m.updated_at),
        remote_device: meta.get(key).map(|m| m.device_id.clone()),
        fields: sync_records::changed_fields(local, remote)
            .into_iter()
            .filter(|(f, _, _)| f != "_children" || local.is_some() && remote.is_some())
            .map(|(field, local, remote)| ConflictField {
                field,
                local,
                remote,
            })
            .collect(),
    }
}

// ─── Remote access ───────────────────────────────────────────

pub(crate) struct RemoteManifest {
    pub manifest: SyncManifest,
    pub hash: String,
}

pub(crate) async fn fetch_manifest(
    t: &dyn SyncTransport,
) -> Result<Option<RemoteManifest>, AppError> {
    let Some((bytes, _)) = t.get(REMOTE_MANIFEST, MAX_MANIFEST_BYTES).await? else {
        return Ok(None);
    };
    let manifest: SyncManifest = serde_json::from_slice(&bytes).map_err(|e| AppError::Json {
        path: REMOTE_MANIFEST.to_string(),
        source: e,
    })?;
    if validate_manifest_compat(&manifest, RemoteLayout::Current).is_err() {
        validate_manifest_compat(&manifest, RemoteLayout::Legacy)?;
    }
    let hash = sha256_hex(&bytes);
    Ok(Some(RemoteManifest { manifest, hash }))
}

fn rotation_mark(m: &SyncManifest) -> Option<String> {
    m.passphrase_rotated_at.as_ref().map(|at| {
        format!(
            "{at}|{}",
            m.passphrase_rotated_by.as_deref().unwrap_or_default()
        )
    })
}

/// Map a decryption failure to "the passphrase was rotated elsewhere" when
/// the manifest says so (TS-05), so the UI can prompt for the new one.
fn explain_decrypt_error(err: AppError, m: &SyncManifest, known: Option<&str>) -> AppError {
    let code = err.code();
    if code != "sync.passphrase_wrong" && code != "sync.passphrase_required" {
        return err;
    }
    let Some(mark) = rotation_mark(m) else {
        return err;
    };
    if known == Some(mark.as_str()) {
        return err;
    }
    let by = m.passphrase_rotated_by.clone().unwrap_or_default();
    localized(
        "sync.passphrase_rotated",
        format!("同步口令已在设备「{by}」上更换，请输入新口令"),
        format!("The sync passphrase was changed on \"{by}\". Enter the new passphrase."),
    )
}

pub(crate) async fn download_artifact(
    t: &dyn SyncTransport,
    m: &SyncManifest,
    name: &str,
    passphrase: Option<&str>,
    known_rotation: Option<&str>,
) -> Result<Option<Vec<u8>>, AppError> {
    let Some(meta) = m.artifacts.get(name) else {
        return Ok(None);
    };
    validate_artifact_size_limit(name, meta.size)?;
    let (bytes, _) = t
        .get(name, MAX_SYNC_ARTIFACT_BYTES as usize)
        .await?
        .ok_or_else(|| {
            localized(
                "sync.remote_missing_artifact",
                format!("远端缺少 artifact 文件: {name}"),
                format!("Remote artifact file missing: {name}"),
            )
        })?;
    decode_and_verify_artifact_with(bytes, name, meta, passphrase)
        .map(Some)
        .map_err(|e| explain_decrypt_error(e, m, known_rotation))
}

async fn upload_snapshot(
    t: &dyn SyncTransport,
    ctx: &MergeContext<'_>,
) -> Result<String, AppError> {
    t.prepare().await?;
    let snap =
        build_local_snapshot_with(ctx.db, ctx.passphrase, ctx.device_id, ctx.known_rotation)?;
    t.put(REMOTE_DB_SQL, snap.db_sql, "application/sql").await?;
    t.put(REMOTE_SKILLS_ZIP, snap.skills_zip, "application/zip")
        .await?;
    for (name, bytes) in snap.extra {
        t.put(&name, bytes, "application/octet-stream").await?;
    }
    t.put(REMOTE_MANIFEST, snap.manifest_bytes, "application/json")
        .await?;
    Ok(snap.manifest_hash)
}

// ─── Merge ───────────────────────────────────────────────────

fn apply_remote(
    db: &Database,
    keys: &[String],
    local: &Records,
    remote: &Records,
    meta: &BTreeMap<String, RemoteChange>,
    in_sync: &[String],
) -> Result<(), AppError> {
    let _w = super::webdav_auto_sync::AutoSyncSuppressionGuard::new();
    let _s = super::s3_auto_sync::AutoSyncSuppressionGuard::new();
    let conn = crate::database::lock_conn!(db.conn);
    conn.execute_batch("SAVEPOINT sync_merge_apply;")
        .map_err(|e| AppError::Database(e.to_string()))?;
    let result = (|| {
        let now = chrono::Utc::now().timestamp_millis();
        let mut entries = Vec::new();
        for key in keys {
            match (remote.get(key), local.get(key)) {
                (Some(rec), _) => sync_records::upsert_record(&conn, rec)?,
                (None, Some(rec)) => sync_records::delete_record(&conn, rec)?,
                (None, None) => {}
            }
            let hash = remote.get(key).map(|r| r.hash.clone());
            let m = meta.get(key);
            entries.push((
                key.clone(),
                ChangeEntry {
                    content_hash: hash.clone(),
                    base_hash: hash,
                    updated_at: m.map(|m| m.updated_at).unwrap_or(now),
                    device_id: m.map(|m| m.device_id.clone()).unwrap_or_default(),
                },
            ));
        }
        Database::protect_secrets_on_conn(&conn)?;
        let log = sync_records::read_changelog(&conn)?;
        for key in in_sync {
            if let Some(e) = log.get(key) {
                let mut e = e.clone();
                e.base_hash = e.content_hash.clone();
                entries.push((key.clone(), e));
            } else {
                let hash = local.get(key).map(|r| r.hash.clone());
                entries.push((
                    key.clone(),
                    ChangeEntry {
                        content_hash: hash.clone(),
                        base_hash: hash,
                        updated_at: now,
                        device_id: String::new(),
                    },
                ));
            }
        }
        sync_records::set_entries(&conn, &entries)
    })();
    match result {
        Ok(()) => conn
            .execute_batch("RELEASE sync_merge_apply;")
            .map_err(|e| AppError::Database(e.to_string())),
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK TO sync_merge_apply; RELEASE sync_merge_apply;");
            Err(e)
        }
    }
}

fn skill_dir(rec: &Record) -> Option<String> {
    rec.str_field("directory")
        .filter(|d| !d.is_empty())
        .map(str::to_string)
}

/// Run one merge sync against `t`.
pub(crate) async fn merge_sync(
    t: &dyn SyncTransport,
    ctx: &MergeContext<'_>,
) -> Result<SyncOutcome, AppError> {
    // CL-06: one machine at a time on a shared folder.
    let _lock = t.lock().await?;
    let out = merge_sync_inner(t, ctx).await?;
    // TS-05: remember this device (not on every idle background poll).
    if !ctx.pull_only || out.applied_remote > 0 {
        if let Err(e) = touch_device(t, ctx.device_id, ctx.device_name).await {
            log::debug!("[sync] device list update failed: {e}");
        }
    }
    Ok(out)
}

async fn merge_sync_inner(
    t: &dyn SyncTransport,
    ctx: &MergeContext<'_>,
) -> Result<SyncOutcome, AppError> {
    for _attempt in 0..3 {
        let local = sync_records::local_records(ctx.db)?;
        let log = {
            let conn = crate::database::lock_conn!(ctx.db.conn);
            sync_records::refresh_changelog(
                &conn,
                &local,
                ctx.device_id,
                chrono::Utc::now().timestamp_millis(),
            )?
        };
        let unsynced = log.values().filter(|e| e.unsynced()).count() as u32;

        let Some(remote_m) = fetch_manifest(t).await? else {
            if ctx.pull_only {
                return Ok(SyncOutcome::new(SyncOutcomeStatus::Unchanged));
            }
            let hash = upload_snapshot(t, ctx).await?;
            sync_records::mark_all_synced(ctx.db, ctx.device_id)?;
            let mut out = SyncOutcome::new(SyncOutcomeStatus::Uploaded);
            out.kept_local = unsynced;
            out.manifest_hash = Some(hash);
            return Ok(out);
        };

        if ctx.last_remote_hash == Some(remote_m.hash.as_str()) {
            // Remote unchanged since our last sync: it equals the base.
            if unsynced == 0 || ctx.pull_only {
                let mut out = SyncOutcome::new(if unsynced == 0 {
                    SyncOutcomeStatus::Unchanged
                } else {
                    SyncOutcomeStatus::LocalChangesPending
                });
                out.manifest_hash = Some(remote_m.hash);
                return Ok(out);
            }
            let hash = upload_snapshot(t, ctx).await?;
            sync_records::mark_all_synced(ctx.db, ctx.device_id)?;
            let mut out = SyncOutcome::new(SyncOutcomeStatus::Uploaded);
            out.kept_local = unsynced;
            out.manifest_hash = Some(hash);
            return Ok(out);
        }

        if ctx.pull_only && unsynced > 0 {
            let mut out = SyncOutcome::new(SyncOutcomeStatus::LocalChangesPending);
            out.kept_local = unsynced;
            return Ok(out);
        }

        let m = &remote_m.manifest;
        let sql = download_artifact(t, m, REMOTE_DB_SQL, ctx.passphrase, ctx.known_rotation)
            .await?
            .ok_or_else(|| {
                localized(
                    "sync.manifest_missing_artifact",
                    "manifest 中缺少 db.sql",
                    "Manifest is missing db.sql",
                )
            })?;
        let sql = String::from_utf8(sql).map_err(|e| {
            localized(
                "sync.sql_not_utf8",
                format!("SQL 非 UTF-8: {e}"),
                format!("SQL is not valid UTF-8: {e}"),
            )
        })?;
        let remote = sync_records::records_from_sql(&sql)?;
        let meta: BTreeMap<String, RemoteChange> =
            download_artifact(t, m, REMOTE_CHANGELOG, ctx.passphrase, ctx.known_rotation)
                .await
                .ok()
                .flatten()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();

        let plan = plan_merge(&local, &remote, &log, ctx.resolutions);

        // Skill files travel in skills.zip.
        let skill_take: Vec<String> = plan
            .take_remote
            .iter()
            .filter_map(|k| remote.get(k))
            .filter(|r| r.kind == "skill")
            .filter_map(skill_dir)
            .collect();
        let skill_remove: Vec<String> = plan
            .take_remote
            .iter()
            .filter(|k| !remote.contains_key(*k))
            .filter_map(|k| local.get(k))
            .filter(|r| r.kind == "skill")
            .filter_map(skill_dir)
            .collect();
        if !skill_take.is_empty() || !skill_remove.is_empty() {
            let zip =
                download_artifact(t, m, REMOTE_SKILLS_ZIP, ctx.passphrase, ctx.known_rotation)
                    .await?
                    .unwrap_or_default();
            super::webdav_sync::archive::apply_skill_dirs(&zip, &skill_take, &skill_remove)?;
        }

        apply_remote(
            ctx.db,
            &plan.take_remote,
            &local,
            &remote,
            &meta,
            &plan.in_sync,
        )?;

        let mut out = SyncOutcome::new(SyncOutcomeStatus::RemoteApplied);
        out.applied_remote = plan.take_remote.len() as u32;
        out.kept_local = plan.keep_local.len() as u32;
        if !plan.conflicts.is_empty() {
            out.status = SyncOutcomeStatus::Conflicts;
            out.conflicts = plan
                .conflicts
                .iter()
                .map(|k| conflict_of(k, local.get(k), remote.get(k), &log, &meta))
                .collect();
            return Ok(out);
        }
        if plan.keep_local.is_empty() {
            sync_records::mark_all_synced(ctx.db, ctx.device_id)?;
            out.manifest_hash = Some(remote_m.hash);
            return Ok(out);
        }
        if ctx.pull_only {
            out.status = SyncOutcomeStatus::LocalChangesPending;
            return Ok(out);
        }
        // Someone uploaded meanwhile: merge again on top of their snapshot.
        let still = fetch_manifest(t).await?.map(|r| r.hash);
        if still.as_deref() != Some(remote_m.hash.as_str()) {
            continue;
        }
        let hash = upload_snapshot(t, ctx).await?;
        sync_records::mark_all_synced(ctx.db, ctx.device_id)?;
        out.status = SyncOutcomeStatus::Merged;
        out.manifest_hash = Some(hash);
        return Ok(out);
    }
    Err(localized(
        "sync.remote_busy",
        "远端在同步期间被其他设备反复更新，请稍后重试",
        "The remote kept changing during sync; try again shortly.",
    ))
}

// ─── Devices & passphrase rotation (TS-05) ───────────────────

fn platform() -> String {
    std::env::consts::OS.to_string()
}

pub(crate) async fn touch_device(
    t: &dyn SyncTransport,
    device_id: &str,
    name: &str,
) -> Result<(), AppError> {
    let mut file: DevicesFile = t
        .get(REMOTE_DEVICES, MAX_MANIFEST_BYTES)
        .await?
        .and_then(|(b, _)| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    file.devices.retain(|d| d.device_id != device_id);
    file.devices.push(SyncDevice {
        device_id: device_id.to_string(),
        name: name.to_string(),
        last_seen: chrono::Utc::now().timestamp_millis(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        platform: platform(),
        current: false,
        needs_passphrase: false,
    });
    file.devices.sort_by_key(|d| std::cmp::Reverse(d.last_seen));
    file.devices.truncate(50);
    let bytes =
        serde_json::to_vec_pretty(&file).map_err(|e| AppError::JsonSerialize { source: e })?;
    t.put(REMOTE_DEVICES, bytes, "application/json").await
}

pub(crate) async fn list_devices(
    t: &dyn SyncTransport,
    device_id: &str,
) -> Result<Vec<SyncDevice>, AppError> {
    let rotated_at: Option<i64> = fetch_manifest(t)
        .await?
        .and_then(|m| m.manifest.passphrase_rotated_at)
        .and_then(|s| s.parse().ok());
    let file: DevicesFile = t
        .get(REMOTE_DEVICES, MAX_MANIFEST_BYTES)
        .await?
        .and_then(|(b, _)| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    Ok(file
        .devices
        .into_iter()
        .map(|mut d| {
            d.current = d.device_id == device_id;
            d.needs_passphrase = rotated_at.is_some_and(|at| d.last_seen < at);
            d
        })
        .collect())
}

/// Re-encrypt every remote artifact with `new` and stamp the manifest with
/// a rotation mark (TS-05). Returns `(rotation mark, new manifest hash)`;
/// the hash is `None` when the remote is empty.
pub(crate) async fn rotate_passphrase(
    t: &dyn SyncTransport,
    old: Option<&str>,
    new: &str,
    device_id: &str,
    device_name: &str,
    known_rotation: Option<&str>,
) -> Result<(String, Option<String>), AppError> {
    if new.chars().count() < 8 {
        return Err(localized(
            "sync.passphrase_too_short",
            "同步口令至少需要 8 个字符",
            "The sync passphrase needs at least 8 characters.",
        ));
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mark = format!("{now}|{device_name}");
    let Some(remote) = fetch_manifest(t).await? else {
        return Ok((mark, None));
    };
    let mut manifest = remote.manifest;
    let mut reencrypted = Vec::new();
    for name in manifest.artifacts.keys() {
        let plain = download_artifact(t, &manifest, name, old, known_rotation)
            .await?
            .unwrap_or_default();
        reencrypted.push((name.clone(), super::sync_crypto::encrypt(&plain, new)?));
    }
    for (name, bytes) in reencrypted {
        t.put(&name, bytes, "application/octet-stream").await?;
    }
    manifest.passphrase_rotated_at = Some(now.to_string());
    manifest.passphrase_rotated_by = Some(device_name.to_string());
    manifest.created_at = chrono::Utc::now().to_rfc3339();
    let bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| AppError::JsonSerialize { source: e })?;
    let hash = sha256_hex(&bytes);
    t.put(REMOTE_MANIFEST, bytes, "application/json").await?;
    touch_device(t, device_id, device_name).await?;
    Ok((mark, Some(hash)))
}

/// The rotation mark of the remote manifest, if any.
pub(crate) async fn remote_rotation_mark(
    t: &dyn SyncTransport,
) -> Result<Option<String>, AppError> {
    Ok(fetch_manifest(t)
        .await?
        .and_then(|m| rotation_mark(&m.manifest)))
}

// ─── Background pull helpers (TS-02) ─────────────────────────

/// Delay before the next poll: the interval, doubled per consecutive
/// failure (up to 32x), capped at 6 hours.
pub(crate) fn next_poll_delay(interval: std::time::Duration, failures: u32) -> std::time::Duration {
    let factor = 1u32 << failures.min(5);
    (interval * factor).min(std::time::Duration::from_secs(6 * 3600))
}

// ─── Running against the configured backend ──────────────────

/// Merge-sync the active backend and persist its status. `source` is
/// `manual`, `auto` or `poll`.
pub(crate) async fn run_active(
    db: &Arc<Database>,
    resolutions: &HashMap<String, ConflictSide>,
    source: &str,
    pull_only: bool,
) -> Result<SyncOutcome, AppError> {
    let active = super::sync_transport::active().ok_or_else(|| {
        localized(
            "sync.not_configured",
            "未配置或未启用云同步",
            "Cloud sync is not configured or not enabled.",
        )
    })?;
    let _guard = super::sync_transport::mutex_for(active.kind).lock().await;
    let local = super::sync_local::load();
    let device_name = super::sync_protocol::detect_system_device_name()
        .unwrap_or_else(|| "Unknown Device".to_string());
    let passphrase = crate::settings::get_sync_passphrase();
    let ctx = MergeContext {
        db,
        device_id: &local.device_id,
        device_name: &device_name,
        passphrase: passphrase.as_deref(),
        known_rotation: local.known_passphrase_rotation.as_deref(),
        last_remote_hash: active.status.last_remote_manifest_hash.as_deref(),
        resolutions,
        pull_only,
    };
    let result = merge_sync(active.transport.as_ref(), &ctx).await;
    let label = active.transport.label();
    match &result {
        Ok(out) => {
            if let Some(hash) = &out.manifest_hash {
                if let Err(e) =
                    super::sync_transport::persist_success(active.kind, hash.clone(), None)
                {
                    log::warn!("[sync] persist status failed: {e}");
                }
            }
            if out.applied_remote > 0 {
                post_apply_sync(db);
                record_remote_applied(db, label, out, source);
            }
        }
        Err(err) => {
            super::sync_transport::persist_error(active.kind, active.status.clone(), err, source);
        }
    }
    result
}

/// TS-02: activity event for changes that arrived from other devices.
pub(crate) fn record_remote_applied(db: &Database, label: &str, out: &SyncOutcome, source: &str) {
    if out.applied_remote == 0 {
        return;
    }
    super::activity::record(
        db,
        super::activity::ActivityKind::SyncRemoteApplied,
        None,
        serde_json::json!({
            "service": label,
            "changes": out.applied_remote,
            "source": source,
        }),
    );
}

/// Re-write live configs after records changed underneath (best effort).
pub(crate) fn post_apply_sync(db: &Arc<Database>) {
    let state = crate::store::AppState::new(db.clone());
    if let Err(e) = crate::services::provider::ProviderService::sync_current_to_live(&state) {
        log::warn!("[sync] post-merge live sync failed: {e}");
    }
    // AG-06 / AG-07: write library items whose rows arrived or changed.
    crate::services::library::resync_all(db);
    if let Err(e) = crate::settings::reload_settings() {
        log::warn!("[sync] settings reload failed: {e}");
    }
}

/// After a manual snapshot upload/download: local and remote agree.
pub(crate) async fn after_snapshot_transfer(db: &Database, t: &dyn SyncTransport) {
    let local = super::sync_local::load();
    if let Err(e) = sync_records::mark_all_synced(db, &local.device_id) {
        log::warn!("[sync] change log update failed: {e}");
    }
    let name = super::sync_protocol::detect_system_device_name()
        .unwrap_or_else(|| "Unknown Device".to_string());
    if let Err(e) = touch_device(t, &local.device_id, &name).await {
        log::debug!("[sync] device list update failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::sync_records::tests::add_provider;
    use crate::services::sync_transport::MemoryTransport;
    use serial_test::serial;

    struct Device {
        db: Database,
        id: &'static str,
        last_hash: Option<String>,
        rotation: Option<String>,
    }

    impl Device {
        fn new(id: &'static str) -> Self {
            Self {
                db: Database::memory().unwrap(),
                id,
                last_hash: None,
                rotation: None,
            }
        }

        async fn sync_with(
            &mut self,
            t: &MemoryTransport,
            pass: Option<&str>,
            resolutions: &HashMap<String, ConflictSide>,
            pull_only: bool,
        ) -> Result<SyncOutcome, AppError> {
            let ctx = MergeContext {
                db: &self.db,
                device_id: self.id,
                device_name: self.id,
                passphrase: pass,
                known_rotation: self.rotation.as_deref(),
                last_remote_hash: self.last_hash.as_deref(),
                resolutions,
                pull_only,
            };
            let out = merge_sync(t, &ctx).await?;
            if let Some(h) = &out.manifest_hash {
                self.last_hash = Some(h.clone());
            }
            Ok(out)
        }

        async fn sync(&mut self, t: &MemoryTransport) -> SyncOutcome {
            self.sync_with(t, Some("passphrase-1"), &HashMap::new(), false)
                .await
                .unwrap()
        }

        fn name_of(&self, id: &str) -> Option<String> {
            self.db
                .get_provider_by_id(id, "claude")
                .unwrap()
                .map(|p| p.name)
        }
    }

    fn home() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        dir
    }

    #[tokio::test]
    #[serial]
    async fn edits_to_different_providers_on_two_devices_both_survive() {
        let _h = home();
        let t = MemoryTransport::default();
        let mut a = Device::new("dev-a");
        let mut b = Device::new("dev-b");
        add_provider(&a.db, "claude", "p1", "Provider 1", "sk-1");
        add_provider(&a.db, "claude", "p2", "Provider 2", "sk-2");
        assert_eq!(a.sync(&t).await.status, SyncOutcomeStatus::Uploaded);
        let first = b.sync(&t).await;
        assert_eq!(first.status, SyncOutcomeStatus::RemoteApplied);
        assert_eq!(b.name_of("p1").as_deref(), Some("Provider 1"));

        // Concurrent edits of different records.
        add_provider(&a.db, "claude", "p1", "Edited on A", "sk-1");
        add_provider(&b.db, "claude", "p2", "Edited on B", "sk-2");
        assert_eq!(a.sync(&t).await.status, SyncOutcomeStatus::Uploaded);
        let merged = b.sync(&t).await;
        assert_eq!(merged.status, SyncOutcomeStatus::Merged);
        assert_eq!(merged.applied_remote, 1);
        assert_eq!(merged.kept_local, 1);
        assert_eq!(a.sync(&t).await.status, SyncOutcomeStatus::RemoteApplied);

        for d in [&a, &b] {
            assert_eq!(d.name_of("p1").as_deref(), Some("Edited on A"));
            assert_eq!(d.name_of("p2").as_deref(), Some("Edited on B"));
        }
        assert_eq!(a.sync(&t).await.status, SyncOutcomeStatus::Unchanged);
    }

    #[tokio::test]
    #[serial]
    async fn same_record_edited_on_both_sides_asks_the_user() {
        let _h = home();
        let t = MemoryTransport::default();
        let mut a = Device::new("dev-a");
        let mut b = Device::new("dev-b");
        add_provider(&a.db, "claude", "p1", "Original", "sk-1");
        a.sync(&t).await;
        b.sync(&t).await;

        add_provider(&a.db, "claude", "p1", "A's name", "sk-1");
        add_provider(&b.db, "claude", "p1", "B's name", "sk-b");
        a.sync(&t).await;
        let out = b.sync(&t).await;
        assert_eq!(out.status, SyncOutcomeStatus::Conflicts);
        let c = &out.conflicts[0];
        assert_eq!(c.key, "provider:claude/p1");
        assert_eq!(c.label, "B's name");
        assert_eq!(c.remote_device.as_deref(), Some("dev-a"));
        let fields: Vec<&str> = c.fields.iter().map(|f| f.field.as_str()).collect();
        assert!(fields.contains(&"name") && fields.contains(&"settings_config"));
        let json = serde_json::to_string(c).unwrap();
        assert!(!json.contains("sk-b"), "conflict details mask secrets");
        // Nothing was uploaded and the local edit is untouched.
        assert_eq!(b.name_of("p1").as_deref(), Some("B's name"));

        // The user keeps the remote side.
        let mut pick = HashMap::new();
        pick.insert(c.key.clone(), ConflictSide::Remote);
        let out = b
            .sync_with(&t, Some("passphrase-1"), &pick, false)
            .await
            .unwrap();
        assert_eq!(out.status, SyncOutcomeStatus::RemoteApplied);
        assert_eq!(b.name_of("p1").as_deref(), Some("A's name"));

        // Next time, B edits again and A also: A picks its own side.
        add_provider(&a.db, "claude", "p1", "A again", "sk-1");
        add_provider(&b.db, "claude", "p1", "B again", "sk-1");
        b.sync(&t).await;
        let out = a.sync(&t).await;
        assert_eq!(out.status, SyncOutcomeStatus::Conflicts);
        let mut pick = HashMap::new();
        pick.insert("provider:claude/p1".to_string(), ConflictSide::Local);
        let out = a
            .sync_with(&t, Some("passphrase-1"), &pick, false)
            .await
            .unwrap();
        assert_eq!(out.status, SyncOutcomeStatus::Merged);
        b.sync(&t).await;
        assert_eq!(b.name_of("p1").as_deref(), Some("A again"));
    }

    #[tokio::test]
    #[serial]
    async fn deletions_propagate() {
        let _h = home();
        let t = MemoryTransport::default();
        let mut a = Device::new("dev-a");
        let mut b = Device::new("dev-b");
        add_provider(&a.db, "claude", "p1", "One", "sk-1");
        a.sync(&t).await;
        b.sync(&t).await;
        b.db.delete_provider("claude", "p1").unwrap();
        assert_eq!(b.sync(&t).await.status, SyncOutcomeStatus::Uploaded);
        a.sync(&t).await;
        assert_eq!(a.name_of("p1"), None);
    }

    #[tokio::test]
    #[serial]
    async fn background_pull_skips_download_when_manifest_is_unchanged() {
        let _h = home();
        let t = MemoryTransport::default();
        let mut a = Device::new("dev-a");
        let mut b = Device::new("dev-b");
        add_provider(&a.db, "claude", "p1", "One", "sk-1");
        a.sync(&t).await;
        b.sync(&t).await;

        t.clear_gets();
        let out = b
            .sync_with(&t, Some("passphrase-1"), &HashMap::new(), true)
            .await
            .unwrap();
        assert_eq!(out.status, SyncOutcomeStatus::Unchanged);
        assert_eq!(t.gets(), vec![REMOTE_MANIFEST.to_string()]);

        // Remote change + no local changes: applied without uploading.
        add_provider(&a.db, "claude", "p1", "Changed", "sk-1");
        a.sync(&t).await;
        let before = t.files.lock().unwrap().get(REMOTE_MANIFEST).cloned();
        let out = b
            .sync_with(&t, Some("passphrase-1"), &HashMap::new(), true)
            .await
            .unwrap();
        assert_eq!(out.status, SyncOutcomeStatus::RemoteApplied);
        assert_eq!(b.name_of("p1").as_deref(), Some("Changed"));
        assert_eq!(
            t.files.lock().unwrap().get(REMOTE_MANIFEST).cloned(),
            before
        );
        record_remote_applied(&b.db, "WebDAV", &out, "poll");
        let events = b.db.list_activity(10).unwrap();
        assert_eq!(events[0].kind, "sync_remote_applied");

        // Local unsynced changes: the pull leaves everything alone.
        add_provider(&a.db, "claude", "p1", "Changed again", "sk-1");
        a.sync(&t).await;
        add_provider(&b.db, "claude", "p9", "Local only", "sk-9");
        let out = b
            .sync_with(&t, Some("passphrase-1"), &HashMap::new(), true)
            .await
            .unwrap();
        assert_eq!(out.status, SyncOutcomeStatus::LocalChangesPending);
        assert_eq!(b.name_of("p1").as_deref(), Some("Changed"));
    }

    #[tokio::test]
    #[serial]
    async fn passphrase_rotation_reencrypts_and_prompts_other_devices() {
        let _h = home();
        let t = MemoryTransport::default();
        let mut a = Device::new("dev-a");
        let mut b = Device::new("dev-b");
        add_provider(&a.db, "claude", "p1", "One", "sk-1");
        a.sync(&t).await;
        b.sync(&t).await;

        let (mark, hash) = rotate_passphrase(
            &t,
            Some("passphrase-1"),
            "passphrase-2",
            "dev-a",
            "dev-a",
            None,
        )
        .await
        .unwrap();
        a.rotation = Some(mark.clone());
        a.last_hash = hash;
        let db_sql = t.files.lock().unwrap()[REMOTE_DB_SQL].clone();
        assert!(super::super::sync_crypto::decrypt(db_sql.clone(), Some("passphrase-1")).is_err());
        assert!(super::super::sync_crypto::decrypt(db_sql, Some("passphrase-2")).is_ok());

        // A keeps working with the new passphrase.
        add_provider(&a.db, "claude", "p1", "After rotation", "sk-1");
        a.sync_with(&t, Some("passphrase-2"), &HashMap::new(), false)
            .await
            .unwrap();

        // B, still on the old passphrase, is told to enter the new one.
        let err = b
            .sync_with(&t, Some("passphrase-1"), &HashMap::new(), false)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "sync.passphrase_rotated");
        b.rotation = remote_rotation_mark(&t).await.unwrap();
        assert_eq!(b.rotation.as_deref(), Some(mark.as_str()));
        b.sync_with(&t, Some("passphrase-2"), &HashMap::new(), false)
            .await
            .unwrap();
        assert_eq!(b.name_of("p1").as_deref(), Some("After rotation"));

        let devices = list_devices(&t, "dev-b").await.unwrap();
        assert_eq!(devices.len(), 2);
        assert!(devices.iter().any(|d| d.device_id == "dev-b" && d.current));
    }

    fn hook(script: &str) -> crate::proxy::hooks::ProviderHook {
        crate::proxy::hooks::ProviderHook {
            app_type: "claude".into(),
            provider_id: "p1".into(),
            enabled: true,
            script: script.into(),
            updated_at: 0,
        }
    }

    fn rule(id: &str, name: &str) -> crate::proxy::routing::RoutingRule {
        crate::proxy::routing::RoutingRule {
            id: id.into(),
            name: name.into(),
            enabled: true,
            conditions: Default::default(),
            target_provider_id: "p1".into(),
            model_rewrite: None,
        }
    }

    /// CL-01: routing rules, provider hooks and prompt history are records.
    #[tokio::test]
    #[serial]
    async fn routing_rules_hooks_and_prompt_versions_merge_across_devices() {
        use crate::proxy::{hooks, routing};
        let _h = home();
        let t = MemoryTransport::default();
        let mut a = Device::new("dev-a");
        let mut b = Device::new("dev-b");
        add_provider(&a.db, "claude", "p1", "One", "sk-1");
        hooks::save_hook(&a.db, &hook("function onRequest(r) { return r; }")).unwrap();
        a.db.add_prompt_version("claude", "pr1", "Main", "v1", "edit")
            .unwrap();
        a.sync(&t).await;
        b.sync(&t).await;
        assert!(hooks::active_hook(&b.db, "claude", "p1").is_some());

        // A creates a routing rule while B edits the hook.
        routing::save_rules(&a.db, "claude", &[rule("r1", "Long context")]).unwrap();
        hooks::save_hook(&b.db, &hook("function onRequest(r) { r.headers.x = '1'; }")).unwrap();
        b.db.add_prompt_version("claude", "pr1", "Main", "v2 from B", "edit")
            .unwrap();
        assert_eq!(a.sync(&t).await.status, SyncOutcomeStatus::Uploaded);
        let merged = b.sync(&t).await;
        assert_eq!(merged.status, SyncOutcomeStatus::Merged);
        a.sync(&t).await;
        for d in [&a, &b] {
            let rules = routing::list_rules(&d.db, "claude").unwrap();
            assert_eq!(rules.len(), 1, "{}", d.id);
            assert_eq!(rules[0].name, "Long context");
            let h = hooks::active_hook(&d.db, "claude", "p1").unwrap();
            assert!(h.script.contains("r.headers.x"), "{}", d.id);
            let versions = d.db.list_prompt_versions("claude", "pr1").unwrap();
            assert_eq!(versions.len(), 2, "{}", d.id);
            assert_eq!(versions[0].content, "v2 from B");
        }

        // Saving the rules again unchanged is not a change.
        routing::save_rules(&b.db, "claude", &[rule("r1", "Long context")]).unwrap();
        assert_eq!(
            crate::services::sync_records::unsynced_changes(&b.db, "dev-b").unwrap(),
            0
        );

        // Both edit the same rule: the conflict reaches the dialog.
        routing::save_rules(&a.db, "claude", &[rule("r1", "A's rule")]).unwrap();
        routing::save_rules(&b.db, "claude", &[rule("r1", "B's rule")]).unwrap();
        a.sync(&t).await;
        let out = b.sync(&t).await;
        assert_eq!(out.status, SyncOutcomeStatus::Conflicts);
        assert_eq!(out.conflicts.len(), 1);
        assert_eq!(out.conflicts[0].key, "routing_rule:r1");
        assert_eq!(out.conflicts[0].kind, "routing_rule");
        assert_eq!(out.conflicts[0].label, "B's rule");
    }

    #[test]
    fn poll_backoff_doubles_and_caps() {
        let base = std::time::Duration::from_secs(600);
        assert_eq!(next_poll_delay(base, 0), base);
        assert_eq!(next_poll_delay(base, 1), base * 2);
        assert_eq!(next_poll_delay(base, 3), base * 8);
        assert_eq!(next_poll_delay(base, 30), base * 32);
        assert_eq!(
            next_poll_delay(std::time::Duration::from_secs(3600), 30),
            std::time::Duration::from_secs(6 * 3600)
        );
    }
}
