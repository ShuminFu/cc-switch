//! Encrypted, scheduled backups to a user folder (TS-06).
//!
//! A backup is one file, `cc-switch-backup-<UTC time>.ccsbak`: a ZIP with
//! `db.sql` (full export, secrets included), `skills.zip` and `meta.json`,
//! encrypted with the FEAT-07 envelope (Argon2id + XChaCha20-Poly1305) under
//! a backup passphrase kept in the keychain. The folder can be any path —
//! an iCloud/Dropbox/NAS folder — and only the newest `retain` files are
//! kept. Restoring goes through the normal SQL import (which takes a local
//! safety backup first) and replaces the skills folder.

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;

use crate::database::Database;
use crate::error::AppError;

const PREFIX: &str = "cc-switch-backup-";
const EXT: &str = "ccsbak";
const FORMAT: &str = "cc-switch-backup";
const MAX_BACKUP_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ScheduledBackupSettings {
    pub enabled: bool,
    pub folder: String,
    pub interval_hours: u32,
    pub retain: u32,
    pub passphrase_set: bool,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub last_backup_at: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ScheduledBackupEntry {
    pub file_name: String,
    pub path: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub size_bytes: u64,
    /// Unix milliseconds (file modification time).
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
}

fn err_passphrase_required() -> AppError {
    AppError::localized(
        "backup.passphrase_required",
        "请先设置备份加密口令",
        "Set a backup passphrase first.",
    )
}

fn zip_err(e: impl std::fmt::Display) -> AppError {
    AppError::localized(
        "backup.archive_invalid",
        format!("备份文件无效: {e}"),
        format!("The backup file is not valid: {e}"),
    )
}

fn build_archive(db: &Database) -> Result<Vec<u8>, AppError> {
    let sql = db.export_sql_string()?;
    let tmp = tempfile::tempdir().map_err(|e| AppError::IoContext {
        context: "backup temp dir".into(),
        source: e,
    })?;
    let skills_path = tmp.path().join("skills.zip");
    super::sync_protocol::zip_skills_ssot(&skills_path)?;
    let skills = std::fs::read(&skills_path).map_err(|e| AppError::io(&skills_path, e))?;
    let meta = json!({
        "format": FORMAT,
        "version": 1,
        "appVersion": env!("CARGO_PKG_VERSION"),
        "createdAt": chrono::Utc::now().to_rfc3339(),
    });

    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in [
        ("meta.json", meta.to_string().into_bytes()),
        ("db.sql", sql.into_bytes()),
        ("skills.zip", skills),
    ] {
        writer.start_file(name, opts).map_err(zip_err)?;
        writer.write_all(&bytes).map_err(zip_err)?;
    }
    Ok(writer.finish().map_err(zip_err)?.into_inner())
}

fn read_entry(
    archive: &mut zip::ZipArchive<Cursor<Vec<u8>>>,
    name: &str,
) -> Result<Vec<u8>, AppError> {
    let entry = archive.by_name(name).map_err(zip_err)?;
    let mut out = Vec::new();
    entry
        .take(MAX_BACKUP_BYTES)
        .read_to_end(&mut out)
        .map_err(zip_err)?;
    Ok(out)
}

fn file_name_now() -> String {
    format!(
        "{PREFIX}{}.{EXT}",
        chrono::Utc::now().format("%Y%m%d-%H%M%S-%3f")
    )
}

/// Create an encrypted backup in `folder` and prune old ones.
pub fn create_backup(
    db: &Database,
    folder: &Path,
    passphrase: &str,
    retain: u32,
) -> Result<ScheduledBackupEntry, AppError> {
    if passphrase.is_empty() {
        return Err(err_passphrase_required());
    }
    if folder.as_os_str().is_empty() {
        return Err(AppError::localized(
            "backup.folder_required",
            "请先选择备份目录",
            "Choose a backup folder first.",
        ));
    }
    std::fs::create_dir_all(folder).map_err(|e| AppError::io(folder, e))?;
    let plain = build_archive(db)?;
    let encrypted = super::sync_crypto::encrypt(&plain, passphrase)?;
    let path = folder.join(file_name_now());
    crate::config::atomic_write(&path, &encrypted)?;
    prune(folder, retain.max(1))?;
    Ok(entry_for(&path).unwrap_or(ScheduledBackupEntry {
        file_name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: path.display().to_string(),
        size_bytes: encrypted.len() as u64,
        created_at: chrono::Utc::now().timestamp_millis(),
    }))
}

fn entry_for(path: &Path) -> Option<ScheduledBackupEntry> {
    let meta = std::fs::metadata(path).ok()?;
    let created_at = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default();
    Some(ScheduledBackupEntry {
        file_name: path.file_name()?.to_string_lossy().into_owned(),
        path: path.display().to_string(),
        size_bytes: meta.len(),
        created_at,
    })
}

/// Backups in `folder`, newest first (by name, which embeds the time).
pub fn list_backups(folder: &Path) -> Vec<ScheduledBackupEntry> {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(PREFIX) && n.ends_with(&format!(".{EXT}")))
        })
        .collect();
    paths.sort();
    paths.reverse();
    paths.iter().filter_map(|p| entry_for(p)).collect()
}

fn prune(folder: &Path, retain: u32) -> Result<(), AppError> {
    for old in list_backups(folder).into_iter().skip(retain as usize) {
        crate::config::delete_file(Path::new(&old.path))?;
    }
    Ok(())
}

/// Restore `path` (decrypting with `passphrase`). Returns the id of the
/// safety backup taken before the import.
pub fn restore_backup(db: &Database, path: &Path, passphrase: &str) -> Result<String, AppError> {
    let size = std::fs::metadata(path)
        .map_err(|e| AppError::io(path, e))?
        .len();
    if size > MAX_BACKUP_BYTES {
        return Err(zip_err("file too large"));
    }
    let data = std::fs::read(path).map_err(|e| AppError::io(path, e))?;
    if !super::sync_crypto::is_encrypted(&data) {
        return Err(zip_err("not an encrypted CC Switch backup"));
    }
    let plain = super::sync_crypto::decrypt(data, Some(passphrase)).map_err(|e| {
        if e.code() == "sync.passphrase_wrong" {
            AppError::localized(
                "backup.passphrase_wrong",
                "备份口令错误，或备份文件已损坏",
                "Wrong backup passphrase, or the backup file is corrupted.",
            )
        } else {
            e
        }
    })?;
    let mut archive = zip::ZipArchive::new(Cursor::new(plain)).map_err(zip_err)?;
    let meta: serde_json::Value =
        serde_json::from_slice(&read_entry(&mut archive, "meta.json")?).map_err(zip_err)?;
    if meta["format"] != FORMAT {
        return Err(zip_err("unknown format"));
    }
    let sql = String::from_utf8(read_entry(&mut archive, "db.sql")?).map_err(zip_err)?;
    let skills = read_entry(&mut archive, "skills.zip")?;
    let _w = super::webdav_auto_sync::AutoSyncSuppressionGuard::new();
    let _s = super::s3_auto_sync::AutoSyncSuppressionGuard::new();
    let backup_id = db.import_sql_string(&sql)?;
    super::sync_protocol::restore_skills_zip(&skills)?;
    Ok(backup_id)
}

// ─── Settings & schedule ─────────────────────────────────────

pub fn settings() -> ScheduledBackupSettings {
    let cfg = super::sync_local::load().scheduled_backup;
    ScheduledBackupSettings {
        enabled: cfg.enabled,
        folder: cfg.folder,
        interval_hours: cfg.interval_hours,
        retain: cfg.retain,
        passphrase_set: cfg.passphrase.is_some(),
        last_backup_at: cfg.last_backup_at,
        last_error: cfg.last_error,
    }
}

pub fn set_settings(
    enabled: bool,
    folder: String,
    interval_hours: u32,
    retain: u32,
    passphrase: Option<String>,
) -> Result<ScheduledBackupSettings, AppError> {
    if let Some(p) = passphrase.as_deref() {
        if p.chars().count() < 8 {
            return Err(AppError::localized(
                "backup.passphrase_too_short",
                "备份口令至少需要 8 个字符",
                "The backup passphrase needs at least 8 characters.",
            ));
        }
        super::sync_local::set_backup_passphrase(Some(p))?;
    }
    if enabled && super::sync_local::backup_passphrase().is_none() {
        return Err(err_passphrase_required());
    }
    super::sync_local::update(|c| {
        c.scheduled_backup.enabled = enabled;
        c.scheduled_backup.folder = folder.trim().to_string();
        c.scheduled_backup.interval_hours = interval_hours.clamp(1, 24 * 30);
        c.scheduled_backup.retain = retain.clamp(1, 365);
    })?;
    Ok(settings())
}

/// Back up to the configured folder now and record the outcome.
pub fn backup_now(db: &Database) -> Result<ScheduledBackupEntry, AppError> {
    let cfg = super::sync_local::load().scheduled_backup;
    let passphrase = super::sync_local::backup_passphrase().ok_or_else(err_passphrase_required)?;
    let result = create_backup(db, Path::new(&cfg.folder), &passphrase, cfg.retain);
    let (at, err) = match &result {
        Ok(_) => (Some(chrono::Utc::now().timestamp_millis()), None),
        Err(e) => (cfg.last_backup_at, Some(e.to_string())),
    };
    let _ = super::sync_local::update(|c| {
        c.scheduled_backup.last_backup_at = at;
        c.scheduled_backup.last_error = err;
    });
    result
}

pub fn restore_configured(db: &Database, file_name: &str) -> Result<String, AppError> {
    let cfg = super::sync_local::load().scheduled_backup;
    let name = Path::new(file_name)
        .file_name()
        .ok_or_else(|| AppError::InvalidInput("invalid backup file".into()))?;
    let passphrase = super::sync_local::backup_passphrase().ok_or_else(err_passphrase_required)?;
    restore_backup(db, &Path::new(&cfg.folder).join(name), &passphrase)
}

/// Whether a scheduled backup is due at `now_ms`.
pub(crate) fn is_due(
    cfg: &crate::services::sync_local::ScheduledBackupConfig,
    now_ms: i64,
) -> bool {
    if !cfg.enabled || cfg.folder.is_empty() || cfg.passphrase.is_none() {
        return false;
    }
    let interval = i64::from(cfg.interval_hours.max(1)) * 3_600_000;
    cfg.last_backup_at
        .is_none_or(|last| now_ms - last >= interval)
}

pub fn start_worker(db: Arc<Database>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        loop {
            let cfg = super::sync_local::load().scheduled_backup;
            if is_due(&cfg, chrono::Utc::now().timestamp_millis()) {
                let db = db.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    if let Err(e) = backup_now(&db) {
                        log::warn!("[backup] scheduled backup failed: {e}");
                    }
                })
                .await;
            }
            tokio::time::sleep(Duration::from_secs(15 * 60)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::sync_records::{local_records, tests::add_provider};
    use serial_test::serial;

    #[test]
    #[serial]
    fn backup_and_restore_end_to_end() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let skills = crate::services::skill::SkillService::get_ssot_dir().unwrap();
        std::fs::create_dir_all(skills.join("my-skill")).unwrap();
        std::fs::write(skills.join("my-skill/SKILL.md"), "# hello").unwrap();

        let db = Database::memory().unwrap();
        add_provider(&db, "claude", "p1", "One", "sk-backup-secret");
        let before = local_records(&db).unwrap();

        let folder = home.path().join("Dropbox/cc-switch");
        let entry = create_backup(&db, &folder, "backup-pass-1", 5).unwrap();
        let raw = std::fs::read(&entry.path).unwrap();
        assert!(super::super::sync_crypto::is_encrypted(&raw));
        assert!(!raw.windows(16).any(|w| w == b"sk-backup-secret"));

        // Damage local state, then restore.
        db.delete_provider("claude", "p1").unwrap();
        add_provider(&db, "claude", "p2", "Two", "sk-2");
        std::fs::remove_dir_all(skills.join("my-skill")).unwrap();

        let err = restore_backup(&db, Path::new(&entry.path), "wrong-pass").unwrap_err();
        assert_eq!(err.code(), "backup.passphrase_wrong");
        restore_backup(&db, Path::new(&entry.path), "backup-pass-1").unwrap();

        let after = local_records(&db).unwrap();
        assert_eq!(after, before);
        assert_eq!(
            std::fs::read_to_string(skills.join("my-skill/SKILL.md")).unwrap(),
            "# hello"
        );
    }

    #[test]
    #[serial]
    fn retention_keeps_the_newest_files() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let db = Database::memory().unwrap();
        let folder = home.path().join("backups-out");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("unrelated.txt"), "keep me").unwrap();
        let mut names = Vec::new();
        for _ in 0..3 {
            names.push(
                create_backup(&db, &folder, "pass-phrase", 2)
                    .unwrap()
                    .file_name,
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let listed: Vec<String> = list_backups(&folder)
            .into_iter()
            .map(|e| e.file_name)
            .collect();
        assert_eq!(listed, vec![names[2].clone(), names[1].clone()]);
        assert!(folder.join("unrelated.txt").exists());
    }

    #[test]
    fn schedule_is_due_after_the_interval() {
        let mut cfg = crate::services::sync_local::ScheduledBackupConfig {
            enabled: true,
            folder: "/tmp/x".into(),
            passphrase: Some("ref".into()),
            ..Default::default()
        };
        assert!(is_due(&cfg, 1_000));
        cfg.last_backup_at = Some(0);
        assert!(!is_due(&cfg, 3_600_000));
        assert!(is_due(&cfg, 24 * 3_600_000));
        cfg.enabled = false;
        assert!(!is_due(&cfg, 48 * 3_600_000));
    }
}
