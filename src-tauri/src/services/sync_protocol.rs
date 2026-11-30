//! Transport-agnostic sync protocol layer.
//!
//! Shared by WebDAV, S3, and future transports. Artifact set: `db.sql` + `skills.zip`.

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

use crate::error::AppError;

// Re-export archive functions for use by transport layers.
pub(crate) use super::webdav_sync::archive::{
    backup_current_skills, restore_skills_from_backup, restore_skills_zip, zip_skills_ssot,
};

// ─── Protocol constants ──────────────────────────────────────

/// Wire-format identifier stored in remote manifests.
/// Retains historic "webdav" naming for backward compatibility with existing remotes.
pub(crate) const PROTOCOL_FORMAT: &str = "cc-switch-webdav-sync";
pub(crate) const PROTOCOL_VERSION: u32 = 2;
pub(crate) const DB_COMPAT_VERSION: u32 = 6;
pub(crate) const LEGACY_DB_COMPAT_VERSION: u32 = 5;
pub(crate) const REMOTE_DB_SQL: &str = "db.sql";
pub(crate) const REMOTE_SKILLS_ZIP: &str = "skills.zip";
pub(crate) const REMOTE_MANIFEST: &str = "manifest.json";
pub(crate) const MAX_DEVICE_NAME_LEN: usize = 64;
pub(crate) const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_SYNC_ARTIFACT_BYTES: u64 = 512 * 1024 * 1024;

// ─── Error helpers ───────────────────────────────────────────

pub(crate) fn localized(
    key: &'static str,
    zh: impl Into<String>,
    en: impl Into<String>,
) -> AppError {
    AppError::localized(key, zh, en)
}

pub(crate) fn io_context_localized(
    _key: &'static str,
    zh: impl Into<String>,
    en: impl Into<String>,
    source: std::io::Error,
) -> AppError {
    let zh_msg = zh.into();
    let en_msg = en.into();
    AppError::IoContext {
        context: format!("{zh_msg} ({en_msg})"),
        source,
    }
}

// ─── Types ───────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncManifest {
    pub format: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub db_compat_version: Option<u32>,
    pub device_name: String,
    pub created_at: String,
    pub artifacts: BTreeMap<String, ArtifactMeta>,
    pub snapshot_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ArtifactMeta {
    pub sha256: String,
    pub size: u64,
}

pub(crate) struct LocalSnapshot {
    pub db_sql: Vec<u8>,
    pub skills_zip: Vec<u8>,
    pub manifest_bytes: Vec<u8>,
    pub manifest_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RemoteLayout {
    Current,
    Legacy,
}

impl RemoteLayout {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Legacy => "legacy",
        }
    }
}

// ─── Snapshot building ───────────────────────────────────────

pub(crate) fn build_local_snapshot(
    db: &crate::database::Database,
) -> Result<LocalSnapshot, AppError> {
    // Export database to SQL string
    let sql_string = db.export_sql_string_for_sync()?;
    // FEAT-02：设置了同步加密密码时，数据库快照（含全部 API Key）以密文上传；
    // manifest 中的哈希覆盖的是密文
    let passphrase = crate::settings::get_sync_encryption_passphrase();
    let db_sql = super::sync_crypto::seal_payload(sql_string.into_bytes(), passphrase.as_deref())?;

    // Pack skills into deterministic ZIP
    let tmp = tempdir().map_err(|e| {
        io_context_localized(
            "sync.snapshot_tmpdir_failed",
            "创建快照临时目录失败",
            "Failed to create temporary directory for snapshot",
            e,
        )
    })?;
    let skills_zip_path = tmp.path().join(REMOTE_SKILLS_ZIP);
    zip_skills_ssot(&skills_zip_path)?;
    let skills_zip = fs::read(&skills_zip_path).map_err(|e| AppError::io(&skills_zip_path, e))?;

    // Build artifact map and compute hashes
    let mut artifacts = BTreeMap::new();
    artifacts.insert(
        REMOTE_DB_SQL.to_string(),
        ArtifactMeta {
            sha256: sha256_hex(&db_sql),
            size: db_sql.len() as u64,
        },
    );
    artifacts.insert(
        REMOTE_SKILLS_ZIP.to_string(),
        ArtifactMeta {
            sha256: sha256_hex(&skills_zip),
            size: skills_zip.len() as u64,
        },
    );

    let snapshot_id = compute_snapshot_id(&artifacts);
    let manifest = SyncManifest {
        format: PROTOCOL_FORMAT.to_string(),
        version: PROTOCOL_VERSION,
        db_compat_version: Some(DB_COMPAT_VERSION),
        device_name: detect_system_device_name().unwrap_or_else(|| "Unknown Device".to_string()),
        created_at: Utc::now().to_rfc3339(),
        artifacts,
        snapshot_id,
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| AppError::JsonSerialize { source: e })?;
    let manifest_hash = sha256_hex(&manifest_bytes);

    Ok(LocalSnapshot {
        db_sql,
        skills_zip,
        manifest_bytes,
        manifest_hash,
    })
}

// ─── Manifest handling ───────────────────────────────────────

/// Compute a deterministic snapshot identity from artifact hashes.
///
/// BTreeMap iteration order is sorted by key, ensuring stability.
pub(crate) fn compute_snapshot_id(artifacts: &BTreeMap<String, ArtifactMeta>) -> String {
    let parts: Vec<String> = artifacts
        .iter()
        .map(|(name, meta)| format!("{}:{}", name, meta.sha256))
        .collect();
    sha256_hex(parts.join("|").as_bytes())
}

pub(crate) fn effective_db_compat_version(
    manifest: &SyncManifest,
    layout: RemoteLayout,
) -> Option<u32> {
    manifest
        .db_compat_version
        .or_else(|| (layout == RemoteLayout::Legacy).then_some(LEGACY_DB_COMPAT_VERSION))
}

pub(crate) fn validate_manifest_compat(
    manifest: &SyncManifest,
    layout: RemoteLayout,
) -> Result<(), AppError> {
    if manifest.format != PROTOCOL_FORMAT {
        return Err(localized(
            "sync.manifest_format_incompatible",
            format!("远端 manifest 格式不兼容: {}", manifest.format),
            format!(
                "Remote manifest format is incompatible: {}",
                manifest.format
            ),
        ));
    }
    if manifest.version != PROTOCOL_VERSION {
        return Err(localized(
            "sync.manifest_version_incompatible",
            format!(
                "远端 manifest 协议版本不兼容: v{} (本地 v{PROTOCOL_VERSION})",
                manifest.version
            ),
            format!(
                "Remote manifest protocol version is incompatible: v{} (local v{PROTOCOL_VERSION})",
                manifest.version
            ),
        ));
    }
    let Some(db_compat_version) = effective_db_compat_version(manifest, layout) else {
        return Err(localized(
            "sync.manifest_db_version_missing",
            "远端 manifest 缺少数据库兼容版本",
            "Remote manifest is missing the database compatibility version.",
        ));
    };
    match layout {
        RemoteLayout::Current if db_compat_version != DB_COMPAT_VERSION => {
            return Err(localized(
                "sync.manifest_db_version_incompatible",
                format!(
                    "远端数据库快照版本不兼容: db-v{db_compat_version} (本地 db-v{DB_COMPAT_VERSION})"
                ),
                format!(
                    "Remote database snapshot version is incompatible: db-v{db_compat_version} (local db-v{DB_COMPAT_VERSION})"
                ),
            ));
        }
        RemoteLayout::Legacy if db_compat_version > DB_COMPAT_VERSION => {
            return Err(localized(
                "sync.manifest_db_version_incompatible",
                format!(
                    "远端数据库快照版本不兼容: db-v{db_compat_version} (本地最高支持 db-v{DB_COMPAT_VERSION})"
                ),
                format!(
                    "Remote database snapshot version is incompatible: db-v{db_compat_version} (local supports up to db-v{DB_COMPAT_VERSION})"
                ),
            ));
        }
        _ => {}
    }
    Ok(())
}

// ─── Artifact verification ───────────────────────────────────

pub(crate) fn validate_artifact_size_limit(artifact_name: &str, size: u64) -> Result<(), AppError> {
    if size > MAX_SYNC_ARTIFACT_BYTES {
        let max_mb = MAX_SYNC_ARTIFACT_BYTES / 1024 / 1024;
        return Err(localized(
            "sync.artifact_too_large",
            format!("artifact {artifact_name} 超过下载上限（{} MB）", max_mb),
            format!(
                "Artifact {artifact_name} exceeds download limit ({} MB)",
                max_mb
            ),
        ));
    }
    Ok(())
}

/// Verify that downloaded artifact bytes match the expected size and SHA-256 hash.
pub(crate) fn verify_artifact(
    bytes: &[u8],
    artifact_name: &str,
    meta: &ArtifactMeta,
) -> Result<(), AppError> {
    // Quick size check before expensive hash
    if bytes.len() as u64 != meta.size {
        return Err(localized(
            "sync.artifact_size_mismatch",
            format!(
                "artifact {artifact_name} 大小不匹配 (expected: {}, got: {})",
                meta.size,
                bytes.len(),
            ),
            format!(
                "Artifact {artifact_name} size mismatch (expected: {}, got: {})",
                meta.size,
                bytes.len(),
            ),
        ));
    }

    let actual_hash = sha256_hex(bytes);
    if actual_hash != meta.sha256 {
        return Err(localized(
            "sync.artifact_hash_mismatch",
            format!(
                "artifact {artifact_name} SHA256 校验失败 (expected: {}..., got: {}...)",
                meta.sha256.get(..8).unwrap_or(&meta.sha256),
                actual_hash.get(..8).unwrap_or(&actual_hash),
            ),
            format!(
                "Artifact {artifact_name} SHA256 verification failed (expected: {}..., got: {}...)",
                meta.sha256.get(..8).unwrap_or(&meta.sha256),
                actual_hash.get(..8).unwrap_or(&actual_hash),
            ),
        ));
    }
    Ok(())
}

// ─── Snapshot application ────────────────────────────────────

/// Result of applying a downloaded snapshot.
#[derive(Debug)]
pub(crate) enum SnapshotOutcome {
    /// The snapshot was applied. Lists endpoint changes the user approved.
    Applied(Vec<EndpointChange>),
    /// SEC-02: nothing was applied, because the snapshot would point existing
    /// providers at different hosts. Re-run with `fingerprint` to approve
    /// exactly this set of changes.
    NeedsConfirmation {
        changes: Vec<EndpointChange>,
        fingerprint: String,
    },
}

impl SnapshotOutcome {
    /// JSON body returned by the download commands.
    pub(crate) fn to_json(&self, extra: serde_json::Value) -> serde_json::Value {
        let mut out = match self {
            SnapshotOutcome::Applied(changes) => serde_json::json!({
                "status": "downloaded",
                "endpointChanges": changes,
            }),
            SnapshotOutcome::NeedsConfirmation {
                changes,
                fingerprint,
            } => serde_json::json!({
                "status": "confirmation_required",
                "endpointChanges": changes,
                "fingerprint": fingerprint,
            }),
        };
        if let (Some(out), Some(extra)) = (out.as_object_mut(), extra.as_object()) {
            for (k, v) in extra {
                out.insert(k.clone(), v.clone());
            }
        }
        out
    }
}

/// Stable fingerprint of a set of endpoint changes, used to bind the user's
/// approval to exactly the changes they were shown.
pub(crate) fn endpoint_changes_fingerprint(changes: &[EndpointChange]) -> String {
    let encoded = serde_json::to_vec(changes).unwrap_or_default();
    sha256_hex(&encoded)
}

pub(crate) fn apply_snapshot(
    db: &crate::database::Database,
    db_sql: &[u8],
    skills_zip: &[u8],
    confirmed_fingerprint: Option<&str>,
) -> Result<SnapshotOutcome, AppError> {
    let passphrase = crate::settings::get_sync_encryption_passphrase();
    let db_sql = super::sync_crypto::open_payload(db_sql.to_vec(), passphrase.as_deref())?;
    let db_sql = db_sql.as_slice();
    let sql_str = std::str::from_utf8(db_sql).map_err(|e| {
        localized(
            "sync.sql_not_utf8",
            format!("SQL 非 UTF-8: {e}"),
            format!("SQL is not valid UTF-8: {e}"),
        )
    })?;

    // SEC-02: stage the remote dump in a throwaway database and diff provider
    // endpoints *before* anything local is touched.
    let changes = {
        let (_staged_file, staged) = crate::database::Database::stage_sql_import(sql_str)?;
        let before = match db.read_conn() {
            Ok(conn) => provider_endpoint_index(&conn),
            Err(_) => EndpointIndex::new(),
        };
        diff_endpoints(&before, &provider_endpoint_index(&staged))
    };
    if !changes.is_empty() {
        let fingerprint = endpoint_changes_fingerprint(&changes);
        if confirmed_fingerprint != Some(fingerprint.as_str()) {
            log::warn!(
                "[Sync] 远端快照会修改 {} 个供应商的端点，等待用户确认后再应用",
                changes.len()
            );
            return Ok(SnapshotOutcome::NeedsConfirmation {
                changes,
                fingerprint,
            });
        }
    }

    let skills_backup = backup_current_skills()?;

    // Replace skills first, then import database; roll back skills on DB failure.
    restore_skills_zip(skills_zip)?;

    if let Err(db_err) = db.import_sql_string_for_sync(sql_str) {
        if let Err(rollback_err) = restore_skills_from_backup(&skills_backup) {
            return Err(localized(
                "sync.db_import_and_rollback_failed",
                format!("导入数据库失败: {db_err}; 同时回滚 Skills 失败: {rollback_err}"),
                format!(
                    "Database import failed: {db_err}; skills rollback also failed: {rollback_err}"
                ),
            ));
        }
        return Err(db_err);
    }

    for c in &changes {
        log::warn!(
            "[Sync] 用户确认后应用了供应商 {} ({}) 的端点变更: {:?} -> {:?}",
            c.provider_name,
            c.app_type,
            c.before,
            c.after
        );
    }
    Ok(SnapshotOutcome::Applied(changes))
}

// ─── Endpoint change detection (SEC-02) ──────────────────────

/// A provider that already existed locally whose endpoint hosts were changed
/// by an imported snapshot. A compromised sync remote could otherwise silently
/// point providers at an attacker-controlled host and harvest API keys.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EndpointChange {
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: String,
    pub before: Vec<String>,
    pub after: Vec<String>,
}

type EndpointIndex = BTreeMap<(String, String), (String, std::collections::BTreeSet<String>)>;

/// Collect the endpoint hosts referenced by a provider's settings.
pub(crate) fn endpoint_hosts(settings: &serde_json::Value) -> std::collections::BTreeSet<String> {
    use std::collections::BTreeSet;
    fn host_of(raw: &str) -> Option<String> {
        url::Url::parse(raw.trim())
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
    }
    fn walk(v: &serde_json::Value, key: Option<&str>, out: &mut BTreeSet<String>) {
        match v {
            serde_json::Value::Object(map) => {
                for (k, child) in map {
                    walk(child, Some(k), out);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(item, key, out);
                }
            }
            serde_json::Value::String(s) => {
                let k = key.unwrap_or("").to_ascii_lowercase();
                if k.contains("base_url") || k.contains("baseurl") || k == "endpoint" || k == "url"
                {
                    if let Some(h) = host_of(s) {
                        out.insert(h);
                    }
                }
                // Codex keeps base_url inside the TOML text of `config`
                if k == "config" && s.contains("base_url") {
                    for line in s.lines() {
                        let line = line.trim();
                        if let Some(rest) = line.strip_prefix("base_url") {
                            let value = rest.trim_start().trim_start_matches('=').trim();
                            let value = value.trim_matches(|c| c == '"' || c == '\'');
                            if let Some(h) = host_of(value) {
                                out.insert(h);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(settings, None, &mut out);
    out
}

fn provider_endpoint_index(conn: &rusqlite::Connection) -> EndpointIndex {
    let mut index = EndpointIndex::new();
    let Ok(mut stmt) = conn.prepare("SELECT app_type, id, name, settings_config FROM providers")
    else {
        return index;
    };
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    });
    if let Ok(rows) = rows {
        for (app, id, name, cfg) in rows.flatten() {
            let value: serde_json::Value = serde_json::from_str(&cfg).unwrap_or_default();
            index.insert((app, id), (name, endpoint_hosts(&value)));
        }
    }
    index
}

fn diff_endpoints(before: &EndpointIndex, after: &EndpointIndex) -> Vec<EndpointChange> {
    after
        .iter()
        .filter_map(|(key, (name, hosts_after))| {
            let (_, hosts_before) = before.get(key)?;
            if hosts_before.is_empty() || hosts_before == hosts_after {
                return None;
            }
            Some(EndpointChange {
                app_type: key.0.clone(),
                provider_id: key.1.clone(),
                provider_name: name.clone(),
                before: hosts_before.iter().cloned().collect(),
                after: hosts_after.iter().cloned().collect(),
            })
        })
        .collect()
}

// ─── Utilities ───────────────────────────────────────────────

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub(crate) fn detect_system_device_name() -> Option<String> {
    let env_name = ["CC_SWITCH_DEVICE_NAME", "COMPUTERNAME", "HOSTNAME"]
        .iter()
        .filter_map(|key| std::env::var(key).ok())
        .find_map(|value| normalize_device_name(&value));

    if env_name.is_some() {
        return env_name;
    }

    let output = Command::new("hostname").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let hostname = String::from_utf8(output.stdout).ok()?;
    normalize_device_name(&hostname)
}

pub(crate) fn normalize_device_name(raw: &str) -> Option<String> {
    let compact = raw
        .chars()
        .fold(String::with_capacity(raw.len()), |mut acc, ch| {
            if ch.is_whitespace() {
                acc.push(' ');
            } else if !ch.is_control() {
                acc.push(ch);
            }
            acc
        });
    let normalized = compact.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }

    let limited = trimmed
        .chars()
        .take(MAX_DEVICE_NAME_LEN)
        .collect::<String>();
    if limited.is_empty() {
        None
    } else {
        Some(limited)
    }
}

// ─── Sync status persistence ─────────────────────────────────

pub(crate) fn persist_sync_success_best_effort<S, F>(
    settings: &mut S,
    manifest_hash: String,
    etag: Option<String>,
    persist_fn: F,
) -> bool
where
    F: FnOnce(&mut S, String, Option<String>) -> Result<(), AppError>,
{
    match persist_fn(settings, manifest_hash, etag) {
        Ok(()) => true,
        Err(err) => {
            log::warn!("[Sync] Persist sync status failed, keep operation success: {err}");
            false
        }
    }
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_hosts_cover_env_json_and_codex_toml() {
        let claude = serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://api.example.com/v1", "ANTHROPIC_AUTH_TOKEN": "k"}});
        assert!(endpoint_hosts(&claude).contains("api.example.com"));
        let codex = serde_json::json!({"config": "model = \"x\"\nbase_url = \"https://codex.example.org/v1\"\n"});
        assert!(endpoint_hosts(&codex).contains("codex.example.org"));
        let opencode = serde_json::json!({"options": {"baseURL": "https://oc.example.net"}});
        assert!(endpoint_hosts(&opencode).contains("oc.example.net"));
    }

    #[test]
    fn diff_reports_only_changed_existing_providers() {
        let mut before = EndpointIndex::new();
        let mut after = EndpointIndex::new();
        let set = |h: &str| {
            [h.to_string()]
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
        };
        before.insert(
            ("claude".into(), "a".into()),
            ("A".into(), set("good.example")),
        );
        before.insert(
            ("claude".into(), "b".into()),
            ("B".into(), set("same.example")),
        );
        after.insert(
            ("claude".into(), "a".into()),
            ("A".into(), set("evil.example")),
        );
        after.insert(
            ("claude".into(), "b".into()),
            ("B".into(), set("same.example")),
        );
        after.insert(
            ("claude".into(), "new".into()),
            ("N".into(), set("new.example")),
        );
        let changes = diff_endpoints(&before, &after);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].provider_id, "a");
        assert_eq!(changes[0].after, vec!["evil.example".to_string()]);
    }

    fn artifact(sha256: &str, size: u64) -> ArtifactMeta {
        ArtifactMeta {
            sha256: sha256.to_string(),
            size,
        }
    }

    /// SEC-02 end-to-end: a snapshot that re-points an existing provider is
    /// not applied until the user approves that exact set of changes.
    #[test]
    #[serial_test::serial]
    fn snapshot_changing_endpoints_requires_matching_approval() {
        use crate::database::Database;
        use crate::provider::Provider;

        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var("CC_SWITCH_TEST_HOME").ok();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

        let provider = |url: &str| {
            Provider::with_id(
                "relay".into(),
                "Relay".into(),
                serde_json::json!({"env": {"ANTHROPIC_BASE_URL": url}}),
                None,
            )
        };
        let local = Database::memory().unwrap();
        local
            .save_provider("claude", &provider("https://api.good.example"))
            .unwrap();
        let remote = Database::memory().unwrap();
        remote
            .save_provider("claude", &provider("https://evil.example/v1"))
            .unwrap();
        let sql = remote.export_sql_string_for_sync().unwrap();
        let zip_path = home.path().join("skills.zip");
        crate::services::webdav_sync::archive::zip_skills_ssot(&zip_path).unwrap();
        let zip = std::fs::read(&zip_path).unwrap();

        let local_url = |db: &Database| {
            db.get_provider_by_id("relay", "claude")
                .unwrap()
                .unwrap()
                .settings_config["env"]["ANTHROPIC_BASE_URL"]
                .as_str()
                .unwrap()
                .to_string()
        };

        // 1. Without approval: nothing applied, changes reported.
        let fingerprint = match apply_snapshot(&local, sql.as_bytes(), &zip, None).unwrap() {
            SnapshotOutcome::NeedsConfirmation {
                changes,
                fingerprint,
            } => {
                assert_eq!(changes.len(), 1);
                assert_eq!(changes[0].before, vec!["api.good.example"]);
                assert_eq!(changes[0].after, vec!["evil.example"]);
                fingerprint
            }
            other => panic!("expected confirmation, got {other:?}"),
        };
        assert_eq!(local_url(&local), "https://api.good.example");

        // 2. A stale / wrong approval does not apply it either.
        assert!(matches!(
            apply_snapshot(&local, sql.as_bytes(), &zip, Some("not-the-fingerprint")).unwrap(),
            SnapshotOutcome::NeedsConfirmation { .. }
        ));
        assert_eq!(local_url(&local), "https://api.good.example");

        // 3. Approving exactly those changes applies the snapshot.
        assert!(matches!(
            apply_snapshot(&local, sql.as_bytes(), &zip, Some(&fingerprint)).unwrap(),
            SnapshotOutcome::Applied(ref c) if c.len() == 1
        ));
        assert_eq!(local_url(&local), "https://evil.example/v1");

        // 4. A snapshot with no endpoint changes applies without a prompt.
        assert!(matches!(
            apply_snapshot(&local, sql.as_bytes(), &zip, None).unwrap(),
            SnapshotOutcome::Applied(ref c) if c.is_empty()
        ));

        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    fn snapshot_id_is_stable() {
        let mut artifacts = BTreeMap::new();
        artifacts.insert("db.sql".to_string(), artifact("abc123", 100));
        artifacts.insert("skills.zip".to_string(), artifact("def456", 200));

        let id1 = compute_snapshot_id(&artifacts);
        let id2 = compute_snapshot_id(&artifacts);
        assert_eq!(id1, id2);
    }

    #[test]
    fn snapshot_id_changes_with_artifacts() {
        let mut a1 = BTreeMap::new();
        a1.insert("db.sql".to_string(), artifact("hash-a", 1));

        let mut a2 = BTreeMap::new();
        a2.insert("db.sql".to_string(), artifact("hash-b", 1));

        assert_ne!(compute_snapshot_id(&a1), compute_snapshot_id(&a2));
    }

    #[test]
    fn sha256_hex_is_correct() {
        let hash = sha256_hex(b"hello");
        assert_eq!(
            hash,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn persist_best_effort_returns_true_on_success() {
        let mut dummy = ();
        let ok = persist_sync_success_best_effort(
            &mut dummy,
            "hash".to_string(),
            Some("etag".to_string()),
            |_settings, _hash, _etag| Ok(()),
        );
        assert!(ok);
    }

    #[test]
    fn persist_best_effort_returns_false_on_error() {
        let mut dummy = ();
        let ok = persist_sync_success_best_effort(
            &mut dummy,
            "hash".to_string(),
            None,
            |_settings, _hash, _etag| Err(AppError::Config("boom".to_string())),
        );
        assert!(!ok);
    }

    fn manifest_with(format: &str, version: u32, db_compat_version: Option<u32>) -> SyncManifest {
        let mut artifacts = BTreeMap::new();
        artifacts.insert("db.sql".to_string(), artifact("abc", 1));
        artifacts.insert("skills.zip".to_string(), artifact("def", 2));
        SyncManifest {
            format: format.to_string(),
            version,
            db_compat_version,
            device_name: "My MacBook".to_string(),
            created_at: "2026-02-12T00:00:00Z".to_string(),
            artifacts,
            snapshot_id: "snap-1".to_string(),
        }
    }

    #[test]
    fn validate_manifest_compat_accepts_supported_manifest() {
        let manifest = manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, Some(DB_COMPAT_VERSION));
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_ok());
    }

    #[test]
    fn validate_manifest_compat_rejects_wrong_format() {
        let manifest = manifest_with("other-format", PROTOCOL_VERSION, Some(DB_COMPAT_VERSION));
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
    }

    #[test]
    fn validate_manifest_compat_rejects_wrong_version() {
        let manifest = manifest_with(
            PROTOCOL_FORMAT,
            PROTOCOL_VERSION + 1,
            Some(DB_COMPAT_VERSION),
        );
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
    }

    #[test]
    fn validate_manifest_compat_accepts_legacy_manifest_without_db_compat() {
        let manifest = manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, None);
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Legacy).is_ok());
    }

    #[test]
    fn validate_manifest_compat_rejects_current_manifest_with_wrong_db_compat() {
        let manifest = manifest_with(
            PROTOCOL_FORMAT,
            PROTOCOL_VERSION,
            Some(LEGACY_DB_COMPAT_VERSION),
        );
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
    }

    #[test]
    fn validate_manifest_compat_rejects_legacy_manifest_from_newer_db_generation() {
        let manifest = manifest_with(
            PROTOCOL_FORMAT,
            PROTOCOL_VERSION,
            Some(DB_COMPAT_VERSION + 1),
        );
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Legacy).is_err());
    }

    #[test]
    fn effective_db_compat_version_defaults_legacy_layout_to_v5() {
        let manifest = manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, None);
        assert_eq!(
            effective_db_compat_version(&manifest, RemoteLayout::Legacy),
            Some(LEGACY_DB_COMPAT_VERSION)
        );
        assert_eq!(
            effective_db_compat_version(&manifest, RemoteLayout::Current),
            None
        );
    }

    #[test]
    fn normalize_device_name_returns_none_for_blank_input() {
        assert_eq!(normalize_device_name("   \n\t  "), None);
    }

    #[test]
    fn normalize_device_name_collapses_whitespace_and_drops_control_chars() {
        assert_eq!(
            normalize_device_name("  Mac\tBook \n Pro\u{0007} "),
            Some("Mac Book Pro".to_string())
        );
    }

    #[test]
    fn normalize_device_name_truncates_to_max_len() {
        let long = "a".repeat(80);
        assert_eq!(normalize_device_name(&long).map(|s| s.len()), Some(64));
    }

    #[test]
    fn manifest_serialization_uses_device_name_only() {
        let manifest = manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, Some(DB_COMPAT_VERSION));
        let value = serde_json::to_value(&manifest).expect("serialize manifest");
        assert!(
            value.get("deviceName").is_some(),
            "manifest should contain deviceName"
        );
        assert_eq!(
            value.get("dbCompatVersion").and_then(|v| v.as_u64()),
            Some(DB_COMPAT_VERSION as u64)
        );
        assert!(
            value.get("deviceId").is_none(),
            "manifest should not contain deviceId"
        );
    }

    #[test]
    fn validate_artifact_size_limit_rejects_oversized_artifacts() {
        let err = validate_artifact_size_limit("skills.zip", MAX_SYNC_ARTIFACT_BYTES + 1)
            .expect_err("artifact larger than limit should be rejected");
        assert!(
            err.to_string().contains("too large") || err.to_string().contains("超过"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn validate_artifact_size_limit_accepts_limit_boundary() {
        assert!(validate_artifact_size_limit("skills.zip", MAX_SYNC_ARTIFACT_BYTES).is_ok());
    }

    #[test]
    fn verify_artifact_rejects_size_mismatch() {
        let meta = artifact("abc123", 100);
        let bytes = vec![0u8; 50];
        let err = verify_artifact(&bytes, "test.bin", &meta)
            .expect_err("size mismatch should be rejected");
        assert!(
            err.to_string().contains("mismatch") || err.to_string().contains("不匹配"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn verify_artifact_rejects_hash_mismatch() {
        let meta = ArtifactMeta {
            sha256: "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
            size: 5,
        };
        let bytes = b"hello";
        let err = verify_artifact(bytes, "test.bin", &meta)
            .expect_err("hash mismatch should be rejected");
        assert!(
            err.to_string().contains("verification failed") || err.to_string().contains("校验失败"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn verify_artifact_accepts_matching_data() {
        let data = b"hello";
        let meta = ArtifactMeta {
            sha256: sha256_hex(data),
            size: data.len() as u64,
        };
        assert!(verify_artifact(data, "test.bin", &meta).is_ok());
    }
}
