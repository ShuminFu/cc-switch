//! Transport-agnostic sync protocol layer.
//!
//! Shared by WebDAV, S3, and future transports. Artifact set: `db.sql` + `skills.zip`.

use std::collections::BTreeMap;
use std::process::Command;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;

// Re-export archive functions for use by transport layers.
pub(crate) use super::webdav_sync::archive::{
    backup_current_skills, restore_skills_from_backup, restore_skills_zip_file, zip_skills_ssot,
};

// ─── Protocol constants ──────────────────────────────────────

/// Wire-format identifier stored in remote manifests.
/// Retains historic "webdav" naming for backward compatibility with existing remotes.
pub(crate) const PROTOCOL_FORMAT: &str = "cc-switch-webdav-sync";
pub(crate) const PROTOCOL_VERSION: u32 = 2;
/// 密钥已剥离的快照声明的协议版本（FEAT-12）。旧版客户端只接受 `PROTOCOL_VERSION`，
/// 会拒绝这类快照，而不是把占位符当作 API Key 写进 live 配置；本版本两者都接受。
pub(crate) const PROTOCOL_VERSION_SECRETS_STRIPPED: u32 = PROTOCOL_VERSION + 1;
/// manifest.secrets 的取值：密钥已剥离
pub(crate) const SECRETS_STRIPPED: &str = "stripped";
/// 选择性同步（SYNC-F2）的部分快照声明的协议版本。不认识 `categories` 的旧版客户端
/// 只接受 v2 / v3，会拒绝部分快照，而不是把缺失的类别当作“已删除”清空本机数据。
pub(crate) const PROTOCOL_VERSION_PARTIAL: u32 = PROTOCOL_VERSION + 2;
/// 分块流式加密（SYNC-10，v2）快照至少声明的协议版本：只接受 v2 的旧版客户端
/// （早于 FEAT-12，不认识加密字段）据此拒绝，而不是把密文当 SQL；认识 v3 的客户端
/// 都会检查 `encryption`，遇到不认识的方案明确报 `sync.encryption_unsupported`。
pub(crate) const PROTOCOL_VERSION_STREAM_ENCRYPTED: u32 = PROTOCOL_VERSION_SECRETS_STRIPPED;
/// 本客户端写入 manifest 的能力标记（SYNC-10）：能读取分块流式加密（v2）。
pub(crate) const CAP_STREAM_ENCRYPTION: &str = "stream-encryption-v2";
/// 本客户端的全部能力
pub(crate) const CLIENT_CAPABILITIES: &[&str] = &[CAP_STREAM_ENCRYPTION];
/// 设备列表中超过这么多天没有上传的设备不再影响格式选择（SYNC-10）
const PEER_STALE_DAYS: i64 = 180;
/// 设备列表上限（来自远端，不可信）
const MAX_SYNC_DEVICES: usize = 64;
pub(crate) const DB_COMPAT_VERSION: u32 = 6;
pub(crate) const LEGACY_DB_COMPAT_VERSION: u32 = 5;
pub(crate) const REMOTE_DB_SQL: &str = "db.sql";
pub(crate) const REMOTE_SKILLS_ZIP: &str = "skills.zip";
pub(crate) const REMOTE_MANIFEST: &str = "manifest.json";
pub(crate) const MAX_DEVICE_NAME_LEN: usize = 64;
pub(crate) const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_SYNC_ARTIFACT_BYTES: u64 = 512 * 1024 * 1024;
/// 远端保留的历史快照数量（不含当前快照，SYNC-F3）
pub(crate) const SNAPSHOT_HISTORY_KEEP: usize = 5;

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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
    /// 生成快照的数据库 schema 版本（SYNC-06）；旧版本客户端生成的快照没有该字段
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<i32>,
    /// 生成快照的 CC Switch 版本，仅用于提示
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    /// 上一份快照引用的内容寻址文件（SYNC-04）。保留一代，正在下载上一份快照的
    /// 设备不会因为文件被清理而失败；再早的文件在下次上传时清理。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained_paths: Vec<String>,
    /// artifact 加密方案（FEAT-12）；None = 明文。`snapshot_id` 始终基于明文计算。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encryption: Option<String>,
    /// 密钥处理方式（FEAT-12）：`stripped` = 未加密上传，密钥已替换为占位符
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secrets: Option<String>,
    /// 部分快照包含的类别（SYNC-F2）；None = 完整快照
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<String>>,
    /// 上传设备上的供应商 / MCP 等数量（SYNC-F1 冲突对比用）；旧快照没有
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<crate::database::content_summary::ContentSummary>,
    /// 之前的快照（新在前，SYNC-F3）。每份快照的 manifest 归档为内容寻址的
    /// `manifest-<sha>.json`，其引用的文件在它被移出历史之前不会被清理。旧版客户端忽略该字段。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<SnapshotRef>,
    /// 写这份 manifest 的客户端的能力（SYNC-10）。旧版客户端没有该字段，
    /// 据此可知远端最近一次是旧版客户端写的。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    /// 最近向该远端上传过的设备及其能力（SYNC-10）。每次上传时合并：旧版客户端
    /// 上传会丢掉该字段，此时把它作为无能力的设备补记回来。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<SyncDevice>,
}

/// 设备列表中的一项（SYNC-10）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncDevice {
    pub device_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// 该设备最近一次上传的时间（RFC 3339）
    #[serde(default)]
    pub last_seen: String,
}

impl SyncDevice {
    fn can_read_stream_encryption(&self) -> bool {
        self.capabilities.iter().any(|c| c == CAP_STREAM_ENCRYPTION)
    }
}

/// 本次上传要写入的设备列表：远端列表去掉过期项，补记远端 manifest 的写入者
/// （旧版客户端写的 manifest 没有能力字段，记为无能力），再更新本机。
pub(crate) fn merge_sync_devices(
    previous: Option<&SyncManifest>,
    me: &str,
    now: chrono::DateTime<Utc>,
) -> Vec<SyncDevice> {
    let mut devices: Vec<SyncDevice> = Vec::new();
    let upsert = |devices: &mut Vec<SyncDevice>, d: SyncDevice| {
        devices.retain(|x| x.device_name != d.device_name);
        devices.push(d);
    };
    if let Some(prev) = previous {
        for d in prev.devices.iter().take(MAX_SYNC_DEVICES) {
            if let Some(name) = normalize_device_name(&d.device_name) {
                upsert(
                    &mut devices,
                    SyncDevice {
                        device_name: name,
                        ..d.clone()
                    },
                );
            }
        }
        if let Some(name) = normalize_device_name(&prev.device_name) {
            upsert(
                &mut devices,
                SyncDevice {
                    device_name: name,
                    app_version: prev.app_version.clone(),
                    capabilities: prev.capabilities.clone(),
                    last_seen: prev.created_at.clone(),
                },
            );
        }
    }
    let cutoff = now - chrono::Duration::days(PEER_STALE_DAYS);
    devices.retain(|d| {
        chrono::DateTime::parse_from_rfc3339(&d.last_seen)
            .map(|t| t.with_timezone(&Utc) >= cutoff)
            // 时间无法解析：保守起见保留
            .unwrap_or(true)
    });
    upsert(
        &mut devices,
        SyncDevice {
            device_name: me.to_string(),
            app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            capabilities: CLIENT_CAPABILITIES.iter().map(|c| c.to_string()).collect(),
            last_seen: now.to_rfc3339(),
        },
    );
    devices.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
    devices.truncate(MAX_SYNC_DEVICES);
    devices.sort_by(|a, b| a.device_name.cmp(&b.device_name));
    devices
}

/// 加密格式选择（SYNC-10）：只有设备列表中除本机外的每台设备都能读取 v2 时才写
/// v2，否则继续写 v1。远端 manifest 存在但读不出来时保守地写 v1。
pub(crate) fn choose_encryption_scheme(
    devices: &[SyncDevice],
    me: &str,
    remote_unreadable: bool,
) -> crate::services::sync_crypto::Scheme {
    use crate::services::sync_crypto::Scheme;
    let all_capable = devices
        .iter()
        .filter(|d| d.device_name != me)
        .all(SyncDevice::can_read_stream_encryption);
    if all_capable && !remote_unreadable {
        Scheme::V2
    } else {
        Scheme::V1
    }
}

/// 历史快照条目（SYNC-F3）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotRef {
    /// 远端归档的 manifest 文件名（`manifest-<sha16>.json`）
    pub manifest_path: String,
    pub snapshot_id: String,
    pub device_name: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<crate::database::content_summary::ContentSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encryption: Option<String>,
    /// 该快照引用的内容寻址文件，清理时据此保留
    #[serde(default)]
    pub artifact_paths: Vec<String>,
}

impl SnapshotRef {
    fn of(manifest: &SyncManifest, manifest_path: String, artifact_paths: Vec<String>) -> Self {
        Self {
            manifest_path,
            snapshot_id: manifest.snapshot_id.clone(),
            device_name: manifest.device_name.clone(),
            created_at: manifest.created_at.clone(),
            schema_version: manifest.schema_version,
            app_version: manifest.app_version.clone(),
            summary: manifest.summary.clone(),
            encryption: manifest.encryption.clone(),
            artifact_paths,
        }
    }
}

/// 归档 manifest 的文件名必须形如 `manifest-<hex>.json`（来自远端，不可信）
pub(crate) fn validate_archived_manifest_name(name: &str) -> Result<(), AppError> {
    let ok = name
        .strip_prefix("manifest-")
        .and_then(|rest| rest.strip_suffix(".json"))
        .is_some_and(|hex| {
            !hex.is_empty() && hex.len() <= 64 && hex.chars().all(|c| c.is_ascii_hexdigit())
        });
    if ok {
        Ok(())
    } else {
        Err(localized(
            "sync.snapshot_path_invalid",
            format!("历史快照路径无效: {name}"),
            format!("Invalid snapshot path: {name}"),
        ))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct ArtifactMeta {
    pub sha256: String,
    pub size: u64,
    /// 远端文件名（SYNC-04 起为内容寻址名，如 `db-<sha>.sql`）。旧快照没有该字段，
    /// 此时文件名就是 artifact 名本身。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

pub(crate) struct LocalSnapshot {
    pub manifest: SyncManifest,
    /// 数据库导出在临时文件中，上传时流式读取（SYNC-10）
    pub db_sql: tempfile::TempPath,
    /// skills.zip 保存在临时文件中，上传时流式读取（SYNC-10）
    pub skills_zip: tempfile::TempPath,
    pub manifest_bytes: Vec<u8>,
    pub manifest_hash: String,
    /// 仅由 artifact 内容决定的快照 ID
    pub snapshot_id: String,
    /// 跨设备用量汇总（SYNC-F4）；None = 本次不上传新的 usage.json
    pub usage_json: Option<Vec<u8>>,
    /// 待加密的同步口令（FEAT-12）。加密格式要看远端设备列表才能决定（SYNC-10），
    /// 由 [`LocalSnapshot::seal_for_upload`] 取走；未取走时拒绝规划上传。
    pub passphrase: Option<String>,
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
    strip_secrets: bool,
) -> Result<LocalSnapshot, AppError> {
    let categories = crate::settings::effective_sync_categories();
    build_local_snapshot_with(db, strip_secrets, &categories)
}

pub(crate) fn build_local_snapshot_with(
    db: &crate::database::Database,
    strip_secrets: bool,
    categories: &crate::services::sync_categories::SyncCategories,
) -> Result<LocalSnapshot, AppError> {
    // 关闭的类别不导出（SYNC-F2）
    let extra_skip = categories.export_skip_tables();
    // 数据库导出直接写入临时文件（SYNC-10），不在内存中拼出整个 SQL
    let db_sql = tempfile::NamedTempFile::new()
        .map_err(|e| {
            io_context_localized(
                "sync.snapshot_tmpdir_failed",
                "创建快照临时文件失败",
                "Failed to create temporary file for snapshot",
                e,
            )
        })?
        .into_temp_path();
    {
        let file = std::fs::File::create(&db_sql).map_err(|e| AppError::io(&db_sql, e))?;
        let mut out =
            std::io::BufWriter::with_capacity(crate::services::sync_stream::CHUNK_SIZE, file);
        db.export_sql_for_sync_to(&mut out, &extra_skip, strip_secrets)?;
        std::io::Write::flush(&mut out).map_err(|e| AppError::io(&db_sql, e))?;
    }
    let (db_sha, db_size) = crate::services::sync_stream::sha256_file(&db_sql)?;

    // Pack skills into deterministic ZIP（留在临时文件里，不读入内存，SYNC-10）
    let skills_zip = tempfile::NamedTempFile::new()
        .map_err(|e| {
            io_context_localized(
                "sync.snapshot_tmpdir_failed",
                "创建快照临时文件失败",
                "Failed to create temporary file for snapshot",
                e,
            )
        })?
        .into_temp_path();
    if categories.skills {
        zip_skills_ssot(&skills_zip)?;
    } else {
        // 不同步技能：上传空压缩包（manifest 结构不变），接收方按 categories 忽略它
        super::webdav_sync::archive::write_empty_zip(&skills_zip)?;
    }
    let (skills_sha, skills_size) = crate::services::sync_stream::sha256_file(&skills_zip)?;

    // Build artifact map and compute hashes
    let mut artifacts = BTreeMap::new();
    artifacts.insert(
        REMOTE_DB_SQL.to_string(),
        ArtifactMeta {
            sha256: db_sha,
            size: db_size,
            path: None,
        },
    );
    artifacts.insert(
        REMOTE_SKILLS_ZIP.to_string(),
        ArtifactMeta {
            sha256: skills_sha,
            size: skills_size,
            path: None,
        },
    );

    let snapshot_id = compute_snapshot_id(&artifacts);
    let local_snapshot_id = snapshot_id.clone();
    let manifest_categories = categories.manifest_value();
    let manifest = SyncManifest {
        format: PROTOCOL_FORMAT.to_string(),
        version: if manifest_categories.is_some() {
            PROTOCOL_VERSION_PARTIAL
        } else if strip_secrets {
            PROTOCOL_VERSION_SECRETS_STRIPPED
        } else {
            PROTOCOL_VERSION
        },
        db_compat_version: Some(DB_COMPAT_VERSION),
        device_name: detect_system_device_name().unwrap_or_else(|| "Unknown Device".to_string()),
        created_at: Utc::now().to_rfc3339(),
        artifacts,
        snapshot_id,
        schema_version: Some(crate::database::SCHEMA_VERSION),
        app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        retained_paths: Vec::new(),
        encryption: None,
        secrets: strip_secrets.then(|| SECRETS_STRIPPED.to_string()),
        categories: manifest_categories,
        summary: db.content_summary().ok(),
        history: Vec::new(),
        capabilities: CLIENT_CAPABILITIES.iter().map(|c| c.to_string()).collect(),
        devices: Vec::new(),
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| AppError::JsonSerialize { source: e })?;
    let manifest_hash = sha256_hex(&manifest_bytes);

    Ok(LocalSnapshot {
        manifest,
        db_sql,
        skills_zip,
        manifest_bytes,
        manifest_hash,
        snapshot_id: local_snapshot_id,
        usage_json: None,
        passphrase: None,
    })
}

/// 解密单个下载的 artifact（SYNC-F4 用量汇总）；未加密时原样返回
pub(crate) fn decrypt_artifact(
    manifest: &SyncManifest,
    bytes: Vec<u8>,
    passphrase: Option<&str>,
) -> Result<Vec<u8>, AppError> {
    if manifest.encryption.is_none() {
        return Ok(bytes);
    }
    let Some(passphrase) = passphrase else {
        return Err(localized(
            "sync.passphrase_required",
            "远端数据已加密，请先在同步设置中填写同步口令",
            "The remote data is encrypted; set the sync passphrase in sync settings first",
        ));
    };
    crate::services::sync_crypto::decrypt(&bytes, passphrase)
}

/// 下载导入后本机数据的快照 ID（SYNC-F1）。导入会保留设备本地状态，结果与远端
/// 快照 ID 不同；记录本机重算的 ID，冲突检查与自动同步才能判断“导入后是否又有修改”。
/// 失败时返回 None，调用方退回远端 ID。
pub(crate) fn local_snapshot_id_after_import(db: &crate::database::Database) -> Option<String> {
    let strip = configured_sync_passphrase().is_none();
    match build_local_snapshot(db, strip) {
        Ok(snapshot) => Some(snapshot.snapshot_id),
        Err(e) => {
            log::debug!("[Sync] recompute local snapshot id after import failed: {e}");
            None
        }
    }
}

// ─── Passphrase encryption (FEAT-12) ─────────────────────────

/// 设置中的同步加密口令（空白视为未设置）
pub(crate) fn configured_sync_passphrase() -> Option<String> {
    crate::settings::get_settings()
        .sync_encryption_passphrase
        .filter(|p| !p.trim().is_empty())
}

impl LocalSnapshot {
    /// 用口令加密全部 artifact（FEAT-12）。`snapshot_id` 不变（基于明文），
    /// 内容未变时自动同步仍可跳过上传；manifest 记录密文的 sha256 / 大小。
    /// v2（SYNC-10）逐块流式加密两个临时文件；v1 需要整个文件在内存中。
    pub(crate) fn encrypt_with(
        &mut self,
        passphrase: &str,
        scheme: crate::services::sync_crypto::Scheme,
    ) -> Result<(), AppError> {
        use crate::services::sync_crypto;
        use crate::services::sync_stream::sha256_file;
        sync_crypto::encrypt_file(&self.db_sql, passphrase, scheme)?;
        sync_crypto::encrypt_file(&self.skills_zip, passphrase, scheme)?;
        for (name, path) in [
            (REMOTE_DB_SQL, &self.db_sql),
            (REMOTE_SKILLS_ZIP, &self.skills_zip),
        ] {
            let (sha256, size) = sha256_file(path)?;
            if let Some(meta) = self.manifest.artifacts.get_mut(name) {
                meta.sha256 = sha256;
                meta.size = size;
            }
        }
        self.manifest.encryption = Some(scheme.manifest_value().to_string());
        if scheme == sync_crypto::Scheme::V2 {
            self.manifest.version = self.manifest.version.max(PROTOCOL_VERSION_STREAM_ENCRYPTED);
        }
        self.refresh_manifest_bytes()
    }

    /// 上传前的最后一步（SYNC-10）：按远端 manifest 合并设备列表，并在设置了口令时
    /// 选择加密格式后加密。`previous` 为远端当前 manifest；`remote_unreadable` 表示
    /// 远端有 manifest 但读取或解析失败（此时只写 v1）。
    pub(crate) fn seal_for_upload(
        &mut self,
        previous: Option<&SyncManifest>,
        remote_unreadable: bool,
    ) -> Result<(), AppError> {
        let me = self.manifest.device_name.clone();
        self.manifest.devices = merge_sync_devices(previous, &me, Utc::now());
        match self.passphrase.take() {
            Some(passphrase) => {
                let scheme =
                    choose_encryption_scheme(&self.manifest.devices, &me, remote_unreadable);
                log::debug!("[Sync] encrypting snapshot as {}", scheme.manifest_value());
                self.encrypt_with(&passphrase, scheme)
            }
            None => self.refresh_manifest_bytes(),
        }
    }
}

/// 构建本地快照（FEAT-12）：有口令时导出完整数据，由 [`LocalSnapshot::seal_for_upload`]
/// 在看过远端设备列表后加密；无口令时明文上传但剥离密钥。
pub(crate) fn build_upload_snapshot(
    db: &crate::database::Database,
) -> Result<LocalSnapshot, AppError> {
    match configured_sync_passphrase() {
        Some(passphrase) => {
            let mut snapshot = build_local_snapshot(db, false)?;
            snapshot.passphrase = Some(passphrase);
            Ok(snapshot)
        }
        None => build_local_snapshot(db, true),
    }
}

/// 下载并校验后的 artifact 文件按 manifest 原地解密（FEAT-12；v1 与 v2 都接受，
/// SYNC-10）。未加密时不做任何事。在改动任何本地数据之前失败。
pub(crate) fn decrypt_downloaded(
    manifest: &SyncManifest,
    db_sql: &std::path::Path,
    skills_zip: &std::path::Path,
    passphrase: Option<&str>,
) -> Result<(), AppError> {
    use crate::services::sync_crypto;
    let Some(scheme) = manifest.encryption.as_deref() else {
        return Ok(());
    };
    if sync_crypto::Scheme::from_manifest(scheme).is_none() {
        return Err(localized(
            "sync.encryption_unsupported",
            format!("不支持的同步加密方案: {scheme}，请升级应用"),
            format!("Unsupported sync encryption scheme: {scheme}; please update the app"),
        ));
    }
    let Some(passphrase) = passphrase else {
        return Err(localized(
            "sync.passphrase_required",
            "远端数据已加密，请先在同步设置中填写同步口令",
            "The remote data is encrypted; set the sync passphrase in sync settings first",
        ));
    };
    sync_crypto::decrypt_file(db_sql, passphrase)?;
    sync_crypto::decrypt_file(skills_zip, passphrase)?;
    Ok(())
}

// ─── Atomic upload plan (SYNC-04) ────────────────────────────

/// artifact 数据的位置（SYNC-10）
pub(crate) enum ArtifactSource<'a> {
    Bytes(&'a [u8]),
    File(&'a std::path::Path),
}

/// 一次上传要做的事：先传内容寻址文件，再写 manifest，最后写旧版客户端读取的
/// 固定文件名副本并清理不再被引用的文件。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct UploadPlan {
    /// (远端文件名, artifact 名)；远端已有同名内容寻址文件时省略
    pub uploads: Vec<(String, String)>,
    /// manifest 写入后再覆盖的固定文件名（`db.sql`、`skills.zip`），供旧版客户端读取
    pub legacy_copies: Vec<String>,
    /// manifest 写入后可删除的旧内容寻址文件
    pub garbage: Vec<String>,
    /// 写 manifest 之前要上传的上一份 manifest 归档（文件名, 内容），SYNC-F3
    pub archive: Option<(String, Vec<u8>)>,
}

/// `db.sql` + sha → `db-<sha前16位>.sql`
pub(crate) fn content_addressed_name(artifact_name: &str, sha256: &str) -> String {
    let short = &sha256[..sha256.len().min(16)];
    match artifact_name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}-{short}.{ext}"),
        None => format!("{artifact_name}-{short}"),
    }
}

/// manifest 中记录的远端文件名；拒绝带路径分隔符或 `..` 的值（来自远端，不可信）。
pub(crate) fn artifact_remote_name(
    artifact_name: &str,
    meta: &ArtifactMeta,
) -> Result<String, AppError> {
    let name = meta.path.as_deref().unwrap_or(artifact_name);
    let safe = !name.is_empty()
        && !name.contains(['/', '\\'])
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if !safe {
        return Err(localized(
            "sync.artifact_path_invalid",
            format!("manifest 中的 artifact 路径无效: {name}"),
            format!("Invalid artifact path in manifest: {name}"),
        ));
    }
    Ok(name.to_string())
}

impl LocalSnapshot {
    /// artifact 的上传来源：数据库导出在内存中，skills.zip 在临时文件中（SYNC-10）
    pub(crate) fn artifact_source(&self, artifact_name: &str) -> Option<ArtifactSource<'_>> {
        match artifact_name {
            REMOTE_DB_SQL => Some(ArtifactSource::File(&self.db_sql)),
            REMOTE_SKILLS_ZIP => Some(ArtifactSource::File(&self.skills_zip)),
            crate::services::usage_sync::REMOTE_USAGE_JSON => {
                self.usage_json.as_deref().map(ArtifactSource::Bytes)
            }
            _ => None,
        }
    }

    /// 附加新的 usage.json（SYNC-F4）。快照已加密时用同一口令加密。
    /// 不影响 `snapshot_id`：用量变化不算配置变化。
    pub(crate) fn attach_usage(
        &mut self,
        plain: Vec<u8>,
        passphrase: Option<&str>,
    ) -> Result<(), AppError> {
        let bytes = match (&self.manifest.encryption, passphrase) {
            (Some(scheme), Some(p)) => {
                use crate::services::sync_crypto::{encrypt_with, Scheme};
                encrypt_with(
                    &plain,
                    p,
                    Scheme::from_manifest(scheme).unwrap_or(Scheme::V1),
                )?
            }
            (Some(_), None) => return Ok(()),
            (None, _) => plain,
        };
        self.manifest.artifacts.insert(
            crate::services::usage_sync::REMOTE_USAGE_JSON.to_string(),
            ArtifactMeta {
                sha256: sha256_hex(&bytes),
                size: bytes.len() as u64,
                path: None,
            },
        );
        self.usage_json = Some(bytes);
        self.refresh_manifest_bytes()
    }

    /// 沿用远端已有的 usage.json（本机不共享用量时保留其他设备的数据，SYNC-F4）
    pub(crate) fn carry_usage(&mut self, meta: ArtifactMeta) -> Result<(), AppError> {
        self.manifest.artifacts.insert(
            crate::services::usage_sync::REMOTE_USAGE_JSON.to_string(),
            meta,
        );
        self.usage_json = None;
        self.refresh_manifest_bytes()
    }

    fn refresh_manifest_bytes(&mut self) -> Result<(), AppError> {
        self.manifest_bytes = serde_json::to_vec_pretty(&self.manifest)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        self.manifest_hash = sha256_hex(&self.manifest_bytes);
        Ok(())
    }

    /// 给 artifact 分配内容寻址文件名、记录上一份快照的文件以便保留一代，
    /// 并重新生成 manifest 字节。`previous` 是远端当前的 manifest（若可读）。
    pub(crate) fn plan_atomic_upload(
        &mut self,
        previous: Option<&SyncManifest>,
    ) -> Result<UploadPlan, AppError> {
        // 有口令却未加密：绝不上传明文（SYNC-10 起加密在 seal_for_upload 中进行）
        if self.passphrase.is_some() {
            return Err(AppError::Message(
                "sync snapshot was not sealed before upload".to_string(),
            ));
        }
        let previous_paths: Vec<String> = previous
            .map(|m| {
                m.artifacts
                    .iter()
                    .filter_map(|(name, meta)| {
                        meta.path.as_ref()?;
                        artifact_remote_name(name, meta).ok()
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut plan = UploadPlan::default();
        for (name, meta) in self.manifest.artifacts.iter_mut() {
            let remote = content_addressed_name(name, &meta.sha256);
            // 已被一份完整 manifest 引用的内容寻址文件必然已完整上传，内容也相同
            if !previous_paths.contains(&remote) {
                plan.uploads.push((remote.clone(), name.clone()));
            }
            meta.path = Some(remote);
            // 旧版客户端只读取 db.sql / skills.zip 的固定文件名
            if name == REMOTE_DB_SQL || name == REMOTE_SKILLS_ZIP {
                plan.legacy_copies.push(name.clone());
            }
        }

        let current: Vec<String> = self
            .manifest
            .artifacts
            .values()
            .filter_map(|m| m.path.clone())
            .collect();
        if let Some(prev) = previous {
            for path in &prev.retained_paths {
                let still_used = current.contains(path) || previous_paths.contains(path);
                if !still_used && !plan.garbage.contains(path) {
                    plan.garbage.push(path.clone());
                }
            }
        }
        self.manifest.retained_paths = previous_paths
            .into_iter()
            .filter(|p| !current.contains(p))
            .collect();

        self.manifest_bytes = serde_json::to_vec_pretty(&self.manifest)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        self.manifest_hash = sha256_hex(&self.manifest_bytes);
        Ok(plan)
    }

    /// 在 [`Self::plan_atomic_upload`] 的基础上保留最近 `keep` 份历史快照（SYNC-F3）：
    /// 上一份 manifest（原始字节）归档为 `manifest-<sha16>.json` 并记入
    /// `manifest.history`；只有被移出历史的快照引用的文件才会进入清理列表。
    pub(crate) fn plan_upload_with_history(
        &mut self,
        previous: Option<&SyncManifest>,
        previous_bytes: Option<&[u8]>,
        keep: usize,
    ) -> Result<UploadPlan, AppError> {
        let mut plan = self.plan_atomic_upload(previous)?;
        if keep == 0 {
            return Ok(plan);
        }
        let mut history: Vec<SnapshotRef> = Vec::new();
        if let Some(prev) = previous {
            let prev_paths: Option<Vec<String>> = prev
                .artifacts
                .iter()
                .map(|(name, meta)| {
                    meta.path.as_ref()?;
                    artifact_remote_name(name, meta).ok()
                })
                .collect();
            // 旧版布局（固定文件名）会被本次上传覆盖，无法作为还原点
            if let (Some(bytes), Some(paths)) = (previous_bytes, prev_paths) {
                if prev.snapshot_id != self.manifest.snapshot_id {
                    let name = format!("manifest-{}.json", &sha256_hex(bytes)[..16]);
                    history.push(SnapshotRef::of(prev, name.clone(), paths));
                    plan.archive = Some((name, bytes.to_vec()));
                }
            }
            for entry in &prev.history {
                if validate_archived_manifest_name(&entry.manifest_path).is_ok()
                    && !history
                        .iter()
                        .any(|h| h.manifest_path == entry.manifest_path)
                {
                    history.push(entry.clone());
                }
            }
        }
        history.truncate(keep);

        // 已由还原点保留的文件不再写进 `retained_paths`（SYNC-F3）：不认识 `history`
        // 的旧版客户端上传时会删除 `retained_paths` 中自己不用的文件，那正是最新还原点
        // 的内容。还原点自己的文件旧版客户端不知道，也就不会删除。
        let in_history = |p: &String| history.iter().any(|h| h.artifact_paths.contains(p));
        self.manifest.retained_paths.retain(|p| !in_history(p));

        // 重新计算清理列表：上一份 manifest 知道的文件中，新 manifest 不再引用的
        let mut kept: Vec<String> = self
            .manifest
            .artifacts
            .values()
            .filter_map(|m| m.path.clone())
            .collect();
        kept.extend(self.manifest.retained_paths.iter().cloned());
        for entry in &history {
            kept.push(entry.manifest_path.clone());
            kept.extend(entry.artifact_paths.iter().cloned());
        }
        let mut known: Vec<String> = Vec::new();
        if let Some(prev) = previous {
            known.extend(
                prev.artifacts
                    .iter()
                    .filter(|(_, meta)| meta.path.is_some())
                    .filter_map(|(name, meta)| artifact_remote_name(name, meta).ok()),
            );
            known.extend(prev.retained_paths.iter().cloned());
            for entry in &prev.history {
                known.push(entry.manifest_path.clone());
                known.extend(entry.artifact_paths.iter().cloned());
            }
        }
        plan.garbage = Vec::new();
        for path in known {
            if !kept.contains(&path)
                && !plan.garbage.contains(&path)
                && artifact_remote_name(&path, &ArtifactMeta::default()).is_ok()
            {
                plan.garbage.push(path);
            }
        }

        self.manifest.history = history;
        self.manifest_bytes = serde_json::to_vec_pretty(&self.manifest)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        self.manifest_hash = sha256_hex(&self.manifest_bytes);
        Ok(plan)
    }
}

/// 远端快照列表中的一项（SYNC-F3）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSnapshotEntry {
    /// 归档 manifest 的文件名；None = 当前快照
    pub manifest_path: Option<String>,
    pub snapshot_id: String,
    pub device_name: String,
    pub created_at: String,
    pub schema_version: Option<i32>,
    pub app_version: Option<String>,
    pub summary: Option<crate::database::content_summary::ContentSummary>,
    pub encrypted: bool,
    /// 本机能否导入（schema 不高于本机）
    pub compatible: bool,
}

/// 当前快照 + 历史快照（新在前）
pub(crate) fn list_remote_snapshots(current: &SyncManifest) -> Vec<RemoteSnapshotEntry> {
    let compatible =
        |schema: Option<i32>| schema.is_none_or(|v| v <= crate::database::SCHEMA_VERSION);
    let mut out = vec![RemoteSnapshotEntry {
        manifest_path: None,
        snapshot_id: current.snapshot_id.clone(),
        device_name: current.device_name.clone(),
        created_at: current.created_at.clone(),
        schema_version: current.schema_version,
        app_version: current.app_version.clone(),
        summary: current.summary.clone(),
        encrypted: current.encryption.is_some(),
        compatible: compatible(current.schema_version),
    }];
    out.extend(current.history.iter().map(|h| RemoteSnapshotEntry {
        manifest_path: Some(h.manifest_path.clone()),
        snapshot_id: h.snapshot_id.clone(),
        device_name: h.device_name.clone(),
        created_at: h.created_at.clone(),
        schema_version: h.schema_version,
        app_version: h.app_version.clone(),
        summary: h.summary.clone(),
        encrypted: h.encryption.is_some(),
        compatible: compatible(h.schema_version),
    }));
    out
}

// ─── Manifest handling ───────────────────────────────────────

/// Compute a deterministic snapshot identity from artifact hashes.
///
/// BTreeMap iteration order is sorted by key, ensuring stability.
pub(crate) fn compute_snapshot_id(artifacts: &BTreeMap<String, ArtifactMeta>) -> String {
    let parts: Vec<String> = artifacts
        .iter()
        // 用量汇总不属于配置内容（SYNC-F4）
        .filter(|(name, _)| name.as_str() != crate::services::usage_sync::REMOTE_USAGE_JSON)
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
    if manifest.version != PROTOCOL_VERSION
        && manifest.version != PROTOCOL_VERSION_SECRETS_STRIPPED
        && manifest.version != PROTOCOL_VERSION_PARTIAL
    {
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
    // 远端快照来自更新版本（数据库 schema 更高）：导入会在迁移阶段失败或丢失新字段，
    // 在下载任何 artifact 之前就给出明确的“请升级”提示（SYNC-06）
    if let Some(remote_schema) = manifest.schema_version {
        if remote_schema > crate::database::SCHEMA_VERSION {
            let app = manifest.app_version.as_deref().unwrap_or("?");
            return Err(localized(
                "sync.manifest_schema_too_new",
                format!(
                    "远端数据来自更新版本的 CC Switch（v{app}，数据库版本 {remote_schema}），请先升级本机应用"
                ),
                format!(
                    "The remote snapshot was created by a newer CC Switch (v{app}, schema {remote_schema}); please upgrade this app first"
                ),
            ));
        }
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
/// 校验已下载到文件的 artifact（SYNC-10）：大小与流式计算的 sha256 都要匹配
pub(crate) fn verify_artifact_digest(
    sha256: &str,
    size: u64,
    artifact_name: &str,
    meta: &ArtifactMeta,
) -> Result<(), AppError> {
    if size != meta.size {
        return Err(localized(
            "sync.artifact_size_mismatch",
            format!(
                "artifact {artifact_name} 大小不匹配 (expected: {}, got: {size})",
                meta.size
            ),
            format!(
                "Artifact {artifact_name} size mismatch (expected: {}, got: {size})",
                meta.size
            ),
        ));
    }
    if !sha256.eq_ignore_ascii_case(&meta.sha256) {
        return Err(localized(
            "sync.artifact_hash_mismatch",
            format!("artifact {artifact_name} SHA256 校验失败"),
            format!("Artifact {artifact_name} SHA256 verification failed"),
        ));
    }
    Ok(())
}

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

/// 应用下载的快照，返回导入前创建的安全备份 ID（SYNC-F1 展示给用户）。
///
/// `remote_categories` 是快照的 `manifest.categories`（SYNC-F2）：只有本机开启且
/// 快照包含的类别会被覆盖，其余类别保留本机数据，技能目录也只在技能类别生效时替换。
pub(crate) fn apply_snapshot(
    db: &crate::database::Database,
    db_sql: &std::path::Path,
    skills_zip: &std::path::Path,
    remote_categories: Option<&[String]>,
) -> Result<String, AppError> {
    use crate::services::sync_categories::{
        applied_categories, import_preserve_tables, CATEGORY_SKILLS,
    };
    // SQL 从文件逐条语句流式导入（SYNC-10）；先确认是 CC Switch 导出再动技能目录
    crate::database::Database::check_sql_export_file(db_sql)?;
    let local = crate::settings::effective_sync_categories();
    let applied = applied_categories(&local, remote_categories);
    let preserve = import_preserve_tables(&applied);
    let replace_skills = applied.contains(&CATEGORY_SKILLS);
    if !replace_skills {
        return db.import_sql_file_for_sync_with(db_sql, &preserve);
    }
    let skills_backup = backup_current_skills()?;

    // Replace skills first, then import database; roll back skills on DB failure.
    restore_skills_zip_file(skills_zip)?;

    let imported = db.import_sql_file_for_sync_with(db_sql, &preserve);
    if let Err(db_err) = imported {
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

    imported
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

/// 自动同步失败时事件里的 status（SYNC-F1）：远端被其他设备更新导致的拒绝上传是
/// `conflict`，前端据此提供“解决冲突”入口；其余失败为 `error`。
pub(crate) fn auto_sync_error_status(err: &AppError) -> &'static str {
    match err {
        AppError::Localized { key, .. } if *key == "sync.conflict" => "conflict",
        _ => "error",
    }
}

/// 远端在本设备上次同步之后是否被修改过（SYNC-01）。
///
/// - 远端不存在（无 ETag）：未冲突
/// - 远端存在但本设备从未同步过：视为冲突（避免新设备首次自动上传覆盖已有数据）
/// - 两者都存在：不同即冲突（ETag 比较忽略弱校验前缀与引号）
pub(crate) fn remote_changed_since_last_sync(
    last_synced_etag: Option<&str>,
    current_remote_etag: Option<&str>,
) -> bool {
    fn norm(e: &str) -> &str {
        e.trim().trim_start_matches("W/").trim_matches('"')
    }
    match (last_synced_etag, current_remote_etag) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(prev), Some(cur)) => norm(prev) != norm(cur),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact(sha256: &str, size: u64) -> ArtifactMeta {
        ArtifactMeta {
            path: None,
            sha256: sha256.to_string(),
            size,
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
    fn auto_sync_conflict_errors_are_reported_as_conflict() {
        let conflict = AppError::localized("sync.conflict", "冲突", "conflict");
        assert_eq!(auto_sync_error_status(&conflict), "conflict");
        let other = AppError::localized("sync.artifact_too_large", "x", "y");
        assert_eq!(auto_sync_error_status(&other), "error");
        assert_eq!(
            auto_sync_error_status(&AppError::Config("boom".into())),
            "error"
        );
    }

    #[test]
    fn manifest_summary_is_optional_for_old_snapshots() {
        let old = r#"{"format":"cc-switch-webdav-sync","version":2,"deviceName":"A","createdAt":"2026-01-01T00:00:00Z","artifacts":{},"snapshotId":"s"}"#;
        let parsed: SyncManifest = serde_json::from_str(old).unwrap();
        assert!(parsed.summary.is_none());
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
            schema_version: None,
            app_version: None,
            retained_paths: Vec::new(),
            encryption: None,
            secrets: None,
            ..SyncManifest::default()
        }
    }

    #[test]
    fn validate_manifest_compat_rejects_newer_schema() {
        let mut manifest =
            manifest_with(PROTOCOL_FORMAT, PROTOCOL_VERSION, Some(DB_COMPAT_VERSION));
        manifest.schema_version = Some(crate::database::SCHEMA_VERSION + 1);
        manifest.app_version = Some("9.9.9".into());
        let err = validate_manifest_compat(&manifest, RemoteLayout::Current).unwrap_err();
        assert!(err.to_string().contains("9.9.9"), "{err}");
        manifest.schema_version = Some(crate::database::SCHEMA_VERSION);
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_ok());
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
            PROTOCOL_VERSION_PARTIAL + 1,
            Some(DB_COMPAT_VERSION),
        );
        assert!(validate_manifest_compat(&manifest, RemoteLayout::Current).is_err());
        // SYNC-F2: partial snapshots use PROTOCOL_VERSION + 2 (accepted here,
        // refused by clients that only know v2/v3)
        let partial = manifest_with(
            PROTOCOL_FORMAT,
            PROTOCOL_VERSION_PARTIAL,
            Some(DB_COMPAT_VERSION),
        );
        assert!(validate_manifest_compat(&partial, RemoteLayout::Current).is_ok());
        // FEAT-12: secrets-stripped snapshots use PROTOCOL_VERSION + 1, which this
        // version accepts (and older clients refuse)
        let stripped = manifest_with(
            PROTOCOL_FORMAT,
            PROTOCOL_VERSION_SECRETS_STRIPPED,
            Some(DB_COMPAT_VERSION),
        );
        assert!(validate_manifest_compat(&stripped, RemoteLayout::Current).is_ok());
    }

    /// SYNC-F2: a snapshot that leaves categories out is marked partial (v4) and
    /// lists the categories it contains; a full one keeps the old format.
    #[test]
    fn partial_snapshot_declares_categories_and_version() {
        use crate::services::sync_categories::SyncCategories;
        let db = crate::database::Database::memory().unwrap();
        let partial = SyncCategories {
            skills: false,
            proxy: false,
            ..SyncCategories::default()
        };
        let snap = build_local_snapshot_with(&db, true, &partial).unwrap();
        assert_eq!(snap.manifest.version, PROTOCOL_VERSION_PARTIAL);
        assert_eq!(
            snap.manifest.categories.as_deref(),
            Some(
                &[
                    "providers".to_string(),
                    "mcp".into(),
                    "prompts".into(),
                    "profiles".into()
                ][..]
            )
        );
        let parsed: SyncManifest = serde_json::from_slice(&snap.manifest_bytes).unwrap();
        assert!(parsed.categories.is_some());
        assert!(validate_manifest_compat(&parsed, RemoteLayout::Current).is_ok());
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
            path: None,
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
            path: None,
        };
        assert!(verify_artifact(data, "test.bin", &meta).is_ok());
    }
}

#[cfg(test)]
mod conflict_tests {
    use super::remote_changed_since_last_sync as changed;

    #[test]
    fn remote_change_detection() {
        assert!(!changed(None, None));
        assert!(!changed(Some("\"a\""), None));
        assert!(changed(None, Some("\"a\"")));
        assert!(!changed(Some("\"a\""), Some("W/\"a\"")));
        assert!(changed(Some("\"a\""), Some("\"b\"")));
    }
}

/// 自动同步的"待上传"标记文件（SYNC-08）：上传失败时写入，成功后删除，
/// 下次启动时据此重试，避免改动在重启后被遗忘。不写数据库——settings 表
/// 本身会触发自动同步，写在库里会自我循环。
fn auto_sync_pending_path(backend: &str) -> std::path::PathBuf {
    crate::config::get_app_config_dir().join(format!(".{backend}-auto-sync-pending"))
}

pub(crate) fn auto_sync_pending(backend: &str) -> bool {
    auto_sync_pending_path(backend).exists()
}

pub(crate) fn set_auto_sync_pending(backend: &str, pending: bool) {
    let path = auto_sync_pending_path(backend);
    let result = if pending {
        std::fs::write(&path, b"1")
    } else if path.exists() {
        std::fs::remove_file(&path)
    } else {
        Ok(())
    };
    if let Err(e) = result {
        log::debug!(
            "[AutoSync] failed to update pending marker {}: {e}",
            path.display()
        );
    }
}

#[cfg(test)]
mod pending_marker_tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn pending_marker_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        std::fs::create_dir_all(crate::config::get_app_config_dir()).unwrap();

        assert!(!auto_sync_pending("webdav"));
        set_auto_sync_pending("webdav", true);
        assert!(auto_sync_pending("webdav"));
        assert!(!auto_sync_pending("s3"), "markers are per backend");
        set_auto_sync_pending("webdav", false);
        assert!(!auto_sync_pending("webdav"));

        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

#[cfg(test)]
mod atomic_upload_tests {
    use super::*;
    use std::collections::HashMap;

    fn snap(db: &[u8], skills: &[u8]) -> LocalSnapshot {
        let mut artifacts = BTreeMap::new();
        for (name, bytes) in [(REMOTE_DB_SQL, db), (REMOTE_SKILLS_ZIP, skills)] {
            artifacts.insert(
                name.to_string(),
                ArtifactMeta {
                    sha256: sha256_hex(bytes),
                    size: bytes.len() as u64,
                    path: None,
                },
            );
        }
        let snapshot_id = compute_snapshot_id(&artifacts);
        let manifest = SyncManifest {
            format: PROTOCOL_FORMAT.to_string(),
            version: PROTOCOL_VERSION,
            db_compat_version: Some(DB_COMPAT_VERSION),
            device_name: "test".into(),
            created_at: "now".into(),
            artifacts,
            snapshot_id: snapshot_id.clone(),
            schema_version: None,
            app_version: None,
            retained_paths: Vec::new(),
            encryption: None,
            secrets: None,
            ..SyncManifest::default()
        };
        LocalSnapshot {
            manifest_bytes: serde_json::to_vec(&manifest).unwrap(),
            manifest,
            db_sql: {
                let f = tempfile::NamedTempFile::new().unwrap();
                std::fs::write(f.path(), db).unwrap();
                f.into_temp_path()
            },
            skills_zip: {
                let f = tempfile::NamedTempFile::new().unwrap();
                std::fs::write(f.path(), skills).unwrap();
                f.into_temp_path()
            },
            manifest_hash: String::new(),
            snapshot_id,
            usage_json: None,
            passphrase: None,
        }
    }

    fn artifact_vec(s: &LocalSnapshot, name: &str) -> Vec<u8> {
        match s.artifact_source(name).unwrap() {
            ArtifactSource::Bytes(b) => b.to_vec(),
            ArtifactSource::File(p) => std::fs::read(p).unwrap(),
        }
    }

    /// In-memory remote; `fail_after` aborts the upload after N writes.
    #[derive(Default)]
    struct Remote {
        files: HashMap<String, Vec<u8>>,
        /// history depth (SYNC-F3); 0 = the pre-history behaviour
        keep: usize,
    }

    impl Remote {
        fn manifest(&self) -> Option<SyncManifest> {
            self.files
                .get(REMOTE_MANIFEST)
                .map(|b| serde_json::from_slice(b).unwrap())
        }

        /// Mirrors the upload order in webdav_sync/s3_sync. Returns false if aborted.
        fn upload(&mut self, mut s: LocalSnapshot, fail_after: Option<usize>) -> bool {
            let previous = self.manifest();
            let previous_bytes = self.files.get(REMOTE_MANIFEST).cloned();
            let plan = s
                .plan_upload_with_history(previous.as_ref(), previous_bytes.as_deref(), self.keep)
                .unwrap();
            let mut writes = 0;
            let mut write = |files: &mut HashMap<String, Vec<u8>>, k: &str, v: Vec<u8>| {
                if fail_after == Some(writes) {
                    return false;
                }
                writes += 1;
                files.insert(k.to_string(), v);
                true
            };
            for (remote, name) in &plan.uploads {
                if !write(&mut self.files, remote, artifact_vec(&s, name)) {
                    return false;
                }
            }
            if let Some((name, bytes)) = &plan.archive {
                if !write(&mut self.files, name, bytes.clone()) {
                    return false;
                }
            }
            if !write(&mut self.files, REMOTE_MANIFEST, s.manifest_bytes.clone()) {
                return false;
            }
            for name in &plan.legacy_copies {
                if !write(&mut self.files, name, artifact_vec(&s, name)) {
                    return false;
                }
            }
            for g in &plan.garbage {
                self.files.remove(g);
            }
            true
        }

        /// Mirrors download_and_verify: returns (db, skills) or an error.
        fn download(&self) -> Result<(Vec<u8>, Vec<u8>), AppError> {
            self.download_from(REMOTE_MANIFEST)
        }

        /// Download the snapshot described by a (possibly archived) manifest file.
        fn download_from(&self, manifest_file: &str) -> Result<(Vec<u8>, Vec<u8>), AppError> {
            let m: SyncManifest = serde_json::from_slice(
                self.files
                    .get(manifest_file)
                    .ok_or_else(|| AppError::Message(format!("missing {manifest_file}")))?,
            )
            .unwrap();
            let get = |name: &str| -> Result<Vec<u8>, AppError> {
                let meta = &m.artifacts[name];
                let bytes = self
                    .files
                    .get(&artifact_remote_name(name, meta)?)
                    .cloned()
                    .ok_or_else(|| AppError::Message(format!("missing {name}")))?;
                verify_artifact(&bytes, name, meta)?;
                Ok(bytes)
            };
            Ok((get(REMOTE_DB_SQL)?, get(REMOTE_SKILLS_ZIP)?))
        }
    }

    #[test]
    fn interrupted_upload_leaves_previous_snapshot_downloadable() {
        let mut remote = Remote::default();
        assert!(remote.upload(snap(b"db-1", b"skills-1"), None));
        // Abort after the first content-addressed artifact of snapshot 2.
        assert!(!remote.upload(snap(b"db-2", b"skills-2"), Some(1)));
        let (db, skills) = remote.download().expect("previous snapshot intact");
        assert_eq!(
            (db.as_slice(), skills.as_slice()),
            (&b"db-1"[..], &b"skills-1"[..])
        );
        // Abort right before the manifest write: still the old snapshot.
        assert!(!remote.upload(snap(b"db-2", b"skills-2"), Some(0)));
        assert_eq!(remote.download().unwrap().0, b"db-1");
        // A completed upload then wins.
        assert!(remote.upload(snap(b"db-2", b"skills-2"), None));
        assert_eq!(remote.download().unwrap().0, b"db-2");
    }

    #[test]
    fn unchanged_artifacts_are_not_reuploaded_and_old_generations_are_collected() {
        let mut remote = Remote::default();
        assert!(remote.upload(snap(b"db-1", b"skills"), None));

        let mut s2 = snap(b"db-2", b"skills");
        let plan = s2.plan_atomic_upload(remote.manifest().as_ref()).unwrap();
        let uploaded: Vec<_> = plan.uploads.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(
            uploaded,
            vec![REMOTE_DB_SQL],
            "skills.zip unchanged, reused"
        );
        assert!(remote.upload(snap(b"db-2", b"skills"), None));

        let db1 = content_addressed_name(REMOTE_DB_SQL, &sha256_hex(b"db-1"));
        assert!(
            remote.files.contains_key(&db1),
            "one previous generation is retained"
        );
        assert!(remote.manifest().unwrap().retained_paths.contains(&db1));

        assert!(remote.upload(snap(b"db-3", b"skills"), None));
        assert!(
            !remote.files.contains_key(&db1),
            "two generations back is collected"
        );
        let skills = content_addressed_name(REMOTE_SKILLS_ZIP, &sha256_hex(b"skills"));
        assert!(
            remote.files.contains_key(&skills),
            "still-referenced file is kept"
        );
        assert_eq!(remote.download().unwrap().0, b"db-3");
        // Old clients read the fixed names, which match the latest manifest.
        assert_eq!(remote.files[REMOTE_DB_SQL], b"db-3");
    }

    /// SYNC-F3: the last N manifests stay restorable; files referenced only by
    /// snapshots that fell out of the history are collected.
    #[test]
    fn snapshot_history_keeps_restore_points_and_collects_the_rest() {
        let mut remote = Remote {
            keep: 2,
            ..Remote::default()
        };
        for i in 1..=4 {
            let db = format!("db-{i}");
            assert!(remote.upload(snap(db.as_bytes(), b"skills"), None));
        }
        let head = remote.manifest().unwrap();
        assert_eq!(head.history.len(), 2, "keeps at most N earlier snapshots");
        let listed = list_remote_snapshots(&head);
        assert_eq!(listed.len(), 3);
        assert!(listed[0].manifest_path.is_none(), "current first");
        assert!(listed.iter().all(|e| e.compatible));

        // The newest history entry is snapshot 3, the oldest kept one snapshot 2
        let newest = &head.history[0].manifest_path;
        let oldest = &head.history[1].manifest_path;
        validate_archived_manifest_name(newest).unwrap();
        assert_eq!(remote.download_from(newest).unwrap().0, b"db-3");
        assert_eq!(remote.download_from(oldest).unwrap().0, b"db-2");

        // Snapshot 1 fell out: its db file and archived manifest are gone
        let db1 = content_addressed_name(REMOTE_DB_SQL, &sha256_hex(b"db-1"));
        assert!(!remote.files.contains_key(&db1));
        let archived = remote
            .files
            .keys()
            .filter(|k| k.starts_with("manifest-"))
            .count();
        assert_eq!(archived, 2, "only kept manifests remain archived");
        // The shared skills file is still referenced
        let skills = content_addressed_name(REMOTE_SKILLS_ZIP, &sha256_hex(b"skills"));
        assert!(remote.files.contains_key(&skills));
        assert_eq!(remote.download().unwrap().0, b"db-4");
    }

    /// SYNC-F3: an older client (no `history`) uploading on top of a history-aware
    /// manifest must not delete the files of the newest restore point.
    #[test]
    fn older_client_upload_keeps_restore_point_files() {
        let mut remote = Remote {
            keep: 2,
            ..Remote::default()
        };
        for i in 1..=3 {
            let db = format!("db-{i}");
            assert!(remote.upload(snap(db.as_bytes(), b"skills"), None));
        }
        let head = remote.manifest().unwrap();
        assert!(
            head.retained_paths.is_empty(),
            "files kept by restore points are not listed as retained"
        );
        let restore_points: Vec<String> = head
            .history
            .iter()
            .map(|h| h.manifest_path.clone())
            .collect();

        // Pre-history client: keep = 0 → plain one-generation GC, no history.
        remote.keep = 0;
        assert!(remote.upload(snap(b"db-4", b"skills"), None));
        for manifest in &restore_points {
            remote
                .download_from(manifest)
                .unwrap_or_else(|e| panic!("{manifest} broken by an old client: {e}"));
        }
    }

    /// SYNC-F4: usage.json rides along as its own artifact, is not part of the
    /// config snapshot id, has no legacy fixed-name copy, and can be carried
    /// forward by a device that does not share usage.
    #[test]
    fn usage_artifact_is_separate_from_config_snapshot() {
        use crate::services::usage_sync::REMOTE_USAGE_JSON;
        let mut remote = Remote::default();
        let mut s = snap(b"db-1", b"s");
        let id_before = s.snapshot_id.clone();
        s.attach_usage(b"{\"version\":1,\"devices\":{}}".to_vec(), None)
            .unwrap();
        assert_eq!(compute_snapshot_id(&s.manifest.artifacts), id_before);
        let plan = s.plan_atomic_upload(None).unwrap();
        assert!(!plan.legacy_copies.contains(&REMOTE_USAGE_JSON.to_string()));
        assert!(plan.uploads.iter().any(|(_, n)| n == REMOTE_USAGE_JSON));

        let mut s = snap(b"db-1", b"s");
        s.attach_usage(b"{\"version\":1,\"devices\":{}}".to_vec(), None)
            .unwrap();
        assert!(remote.upload(s, None));
        let head = remote.manifest().unwrap();
        let usage_meta = head.artifacts[REMOTE_USAGE_JSON].clone();
        let usage_file = usage_meta.path.clone().unwrap();
        assert!(remote.files.contains_key(&usage_file));

        // A device that does not share usage keeps the existing file referenced
        let mut s2 = snap(b"db-2", b"s");
        s2.carry_usage(usage_meta).unwrap();
        let plan = s2.plan_atomic_upload(Some(&head)).unwrap();
        assert!(!plan.uploads.iter().any(|(_, n)| n == REMOTE_USAGE_JSON));
        assert!(!plan.garbage.contains(&usage_file));

        // Encrypted snapshots encrypt usage too, and skip it without a passphrase
        let mut enc = snap(b"db-3", b"s");
        enc.encrypt_with("pw", crate::services::sync_crypto::Scheme::V2)
            .unwrap();
        enc.attach_usage(b"{}".to_vec(), None).unwrap();
        assert!(!enc.manifest.artifacts.contains_key(REMOTE_USAGE_JSON));
        enc.attach_usage(b"{}".to_vec(), Some("pw")).unwrap();
        let sealed = enc.usage_json.clone().unwrap();
        assert_ne!(sealed, b"{}");
        assert_eq!(
            decrypt_artifact(&enc.manifest, sealed, Some("pw")).unwrap(),
            b"{}"
        );
    }

    #[test]
    fn reuploading_identical_content_does_not_add_a_restore_point() {
        let mut remote = Remote {
            keep: 3,
            ..Remote::default()
        };
        assert!(remote.upload(snap(b"db-1", b"s"), None));
        assert!(remote.upload(snap(b"db-1", b"s"), None));
        assert!(remote.manifest().unwrap().history.is_empty());
        assert!(remote.upload(snap(b"db-2", b"s"), None));
        assert_eq!(remote.manifest().unwrap().history.len(), 1);
    }

    #[test]
    fn archived_manifest_names_are_validated() {
        assert!(validate_archived_manifest_name("manifest-0123abcd.json").is_ok());
        for bad in [
            "manifest.json",
            "manifest-.json",
            "manifest-../x.json",
            "../manifest-00.json",
            "manifest-zz.json",
            "db-0123.sql",
        ] {
            assert!(validate_archived_manifest_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn legacy_manifests_without_paths_still_download() {
        let mut remote = Remote::default();
        let s = snap(b"db-old", b"sk-old");
        remote.files.insert(
            REMOTE_MANIFEST.into(),
            serde_json::to_vec(&s.manifest).unwrap(),
        );
        remote
            .files
            .insert(REMOTE_DB_SQL.into(), b"db-old".to_vec());
        remote
            .files
            .insert(REMOTE_SKILLS_ZIP.into(), b"sk-old".to_vec());
        assert_eq!(remote.download().unwrap().0, b"db-old");
        // First new-style upload on top of a legacy remote works and collects nothing.
        assert!(remote.upload(snap(b"db-new", b"sk-new"), None));
        assert_eq!(remote.download().unwrap().0, b"db-new");
    }

    fn file_bytes(path: &std::path::Path) -> Vec<u8> {
        std::fs::read(path).unwrap()
    }

    /// Download side: copy the remote bytes into temp files and decrypt them.
    fn decrypt_copies(
        manifest: &SyncManifest,
        db: &[u8],
        skills: &[u8],
        passphrase: Option<&str>,
    ) -> Result<(Vec<u8>, Vec<u8>), AppError> {
        let dir = tempfile::tempdir().unwrap();
        let (db_path, skills_path) = (dir.path().join("db.sql"), dir.path().join("skills.zip"));
        std::fs::write(&db_path, db).unwrap();
        std::fs::write(&skills_path, skills).unwrap();
        decrypt_downloaded(manifest, &db_path, &skills_path, passphrase)?;
        Ok((file_bytes(&db_path), file_bytes(&skills_path)))
    }

    #[test]
    fn encrypted_snapshots_round_trip_and_fail_cleanly_without_the_passphrase() {
        use crate::services::sync_crypto::Scheme;
        for scheme in [Scheme::V1, Scheme::V2] {
            let mut s = snap(
                b"INSERT INTO providers VALUES ('sk-live-123');",
                b"skills-zip",
            );
            let plain_id = s.snapshot_id.clone();
            s.encrypt_with("pass phrase", scheme).unwrap();

            // Uploaded bytes are ciphertext; the manifest describes them, and the
            // snapshot id still reflects the plaintext (so "unchanged" detection works).
            let sealed_db = file_bytes(&s.db_sql);
            assert!(!sealed_db.windows(7).any(|w| w == b"sk-live"));
            assert_eq!(
                s.manifest.encryption.as_deref(),
                Some(scheme.manifest_value())
            );
            verify_artifact(
                &sealed_db,
                REMOTE_DB_SQL,
                &s.manifest.artifacts[REMOTE_DB_SQL],
            )
            .unwrap();
            assert_eq!(s.snapshot_id, plain_id);
            // v2 snapshots declare at least v3, which pre-FEAT-12 clients refuse.
            let expected_version = match scheme {
                Scheme::V1 => PROTOCOL_VERSION,
                Scheme::V2 => PROTOCOL_VERSION_STREAM_ENCRYPTED,
            };
            assert_eq!(s.manifest.version, expected_version);
            validate_manifest_compat(&s.manifest, RemoteLayout::Current).unwrap();

            let sealed_skills = file_bytes(&s.skills_zip);
            // No passphrase / wrong passphrase: clean errors.
            let err = decrypt_copies(&s.manifest, &sealed_db, &sealed_skills, None).unwrap_err();
            assert!(err.to_string().contains("passphrase") || err.to_string().contains("口令"));
            assert!(decrypt_copies(&s.manifest, &sealed_db, &sealed_skills, Some("nope")).is_err());

            // Right passphrase: plaintext back.
            let (db, skills) =
                decrypt_copies(&s.manifest, &sealed_db, &sealed_skills, Some("pass phrase"))
                    .unwrap();
            assert_eq!(db, b"INSERT INTO providers VALUES ('sk-live-123');");
            assert_eq!(skills, b"skills-zip");
        }

        // Plain manifests pass through untouched.
        let plain = snap(b"db", b"sk");
        assert_eq!(
            decrypt_copies(&plain.manifest, b"db", b"sk", None).unwrap(),
            (b"db".to_vec(), b"sk".to_vec())
        );
        // Unknown schemes fail with a clear "update the app" error.
        let mut future = snap(b"db", b"sk").manifest;
        future.encryption = Some("some-future-scheme".into());
        let err = decrypt_copies(&future, b"db", b"sk", Some("pw")).unwrap_err();
        assert!(err.to_string().contains("update") || err.to_string().contains("升级"));
    }

    /// What a client from before SYNC-10 does with a downloaded manifest:
    /// it accepts protocol v2-v4 and only the v1 encryption scheme.
    fn pre_stream_client_reads(m: &SyncManifest) -> Result<(), String> {
        if ![2, 3, 4].contains(&m.version) {
            return Err(format!("protocol version incompatible: v{}", m.version));
        }
        match m.encryption.as_deref() {
            None | Some(crate::services::sync_crypto::ENCRYPTION_SCHEME) => Ok(()),
            Some(other) => Err(format!(
                "unsupported encryption scheme {other}; update the app"
            )),
        }
    }

    /// What a client from before FEAT-12 does: protocol v2 only, ignores `encryption`.
    fn pre_encryption_client_reads(m: &SyncManifest) -> Result<(), String> {
        if m.version != PROTOCOL_VERSION {
            return Err(format!("protocol version incompatible: v{}", m.version));
        }
        Ok(())
    }

    /// An older client re-uploads: it drops the fields it does not know.
    fn as_written_by_old_client(mut m: SyncManifest, name: &str, created_at: &str) -> SyncManifest {
        m.capabilities.clear();
        m.devices.clear();
        m.device_name = name.into();
        m.created_at = created_at.into();
        m
    }

    fn sealed(previous: Option<&SyncManifest>, unreadable: bool, name: &str) -> SyncManifest {
        let mut s = snap(b"INSERT INTO t VALUES (1);", b"zip");
        s.manifest.device_name = name.into();
        s.manifest.capabilities = CLIENT_CAPABILITIES.iter().map(|c| c.to_string()).collect();
        s.passphrase = Some("pw".into());
        s.seal_for_upload(previous, unreadable).unwrap();
        assert!(s.passphrase.is_none());
        s.plan_atomic_upload(previous).unwrap();
        s.manifest
    }

    #[test]
    fn writers_pick_v2_only_when_every_known_peer_can_read_it() {
        use crate::services::sync_crypto::{ENCRYPTION_SCHEME, ENCRYPTION_SCHEME_V2};
        let now = Utc::now().to_rfc3339();

        // Empty remote: no peers, v2.
        let a1 = sealed(None, false, "A");
        assert_eq!(a1.encryption.as_deref(), Some(ENCRYPTION_SCHEME_V2));
        assert_eq!(a1.devices.len(), 1);
        // A peer that knows v1 only fails clearly instead of misreading.
        assert!(pre_stream_client_reads(&a1)
            .unwrap_err()
            .contains("update the app"));
        assert!(pre_encryption_client_reads(&a1).is_err());

        // Unreadable remote manifest: stay on v1.
        assert_eq!(
            sealed(None, true, "A").encryption.as_deref(),
            Some(ENCRYPTION_SCHEME)
        );

        // Another new device keeps v2, and both are listed.
        let b1 = sealed(Some(&a1), false, "B");
        assert_eq!(b1.encryption.as_deref(), Some(ENCRYPTION_SCHEME_V2));
        assert_eq!(
            b1.devices
                .iter()
                .map(|d| d.device_name.as_str())
                .collect::<Vec<_>>(),
            vec!["A", "B"]
        );

        // An old client (C) uploads on top: it drops `devices`/`capabilities`.
        let c = as_written_by_old_client(b1.clone(), "C", &now);
        // The next new writer sees C as a peer without v2 and writes v1, which C reads.
        let a2 = sealed(Some(&c), false, "A");
        assert_eq!(a2.encryption.as_deref(), Some(ENCRYPTION_SCHEME));
        assert!(pre_stream_client_reads(&a2).is_ok());
        let c_entry = a2.devices.iter().find(|d| d.device_name == "C").unwrap();
        assert!(c_entry.capabilities.is_empty());
        // C stays remembered after further new uploads, so v1 sticks...
        let b2 = sealed(Some(&a2), false, "B");
        assert_eq!(b2.encryption.as_deref(), Some(ENCRYPTION_SCHEME));
        // ...until C upgrades and uploads itself.
        let c2 = sealed(Some(&b2), false, "C");
        assert_eq!(c2.encryption.as_deref(), Some(ENCRYPTION_SCHEME_V2));
        let a3 = sealed(Some(&c2), false, "A");
        assert_eq!(a3.encryption.as_deref(), Some(ENCRYPTION_SCHEME_V2));

        // A peer that has not uploaded for half a year no longer holds v2 back.
        let mut stale = b2.clone();
        for d in &mut stale.devices {
            if d.device_name == "C" {
                d.last_seen =
                    (Utc::now() - chrono::Duration::days(PEER_STALE_DAYS + 1)).to_rfc3339();
            }
        }
        let a4 = sealed(Some(&stale), false, "A");
        assert_eq!(a4.encryption.as_deref(), Some(ENCRYPTION_SCHEME_V2));
        assert!(!a4.devices.iter().any(|d| d.device_name == "C"));

        // The manifest fields round-trip through JSON; old manifests parse without them.
        let json = serde_json::to_vec(&a2).unwrap();
        let back: SyncManifest = serde_json::from_slice(&json).unwrap();
        assert_eq!(back.devices, a2.devices);
        assert_eq!(back.capabilities, a2.capabilities);
    }

    #[test]
    fn an_unsealed_passphrase_snapshot_is_never_planned_for_upload() {
        let mut s = snap(b"db", b"sk");
        s.passphrase = Some("pw".into());
        assert!(s.plan_atomic_upload(None).is_err());
    }

    #[test]
    fn manifest_paths_from_the_remote_are_validated() {
        let meta = |p: &str| ArtifactMeta {
            sha256: "x".into(),
            size: 1,
            path: Some(p.into()),
        };
        for bad in ["../db.sql", "a/b.sql", "..", "", "a\\b", "db .sql"] {
            assert!(
                artifact_remote_name(REMOTE_DB_SQL, &meta(bad)).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            artifact_remote_name(REMOTE_DB_SQL, &meta("db-0123abcd.sql")).unwrap(),
            "db-0123abcd.sql"
        );
        assert_eq!(
            content_addressed_name("db.sql", "0123456789abcdef99"),
            "db-0123456789abcdef.sql"
        );
    }
}
