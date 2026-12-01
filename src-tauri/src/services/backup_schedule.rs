//! Scheduled and remote database backups (CCS-721).
//!
//! * **Schedule.** [`tick`] is called every [`TICK_INTERVAL`] while the app
//!   runs (and once at start-up). It creates a backup when the newest local
//!   backup is older than the configured interval (`backupIntervalHours`:
//!   6 h … daily … weekly; 0 disables). The decision is a pure function of
//!   the clock ([`is_due`]) so the scheduler is tested with a fake clock.
//! * **Retention.** Local copies are pruned by `backupRetainCount`
//!   (`Database::backup_database_file`); remote copies by the same count.
//! * **Remote.** With `backupRemoteUpload` on, each scheduled backup is also
//!   uploaded to the configured sync remote (WebDAV, else S3) under
//!   `<profile>/backups/`, always encrypted with the sync passphrase
//!   (XChaCha20-Poly1305, Argon2id key; see `sync_crypto`). Without a
//!   passphrase the upload is refused rather than sent in clear text. The
//!   upload is a full export (CCS-1318, `full_backup`): the database with
//!   keychain-held provider keys resolved, `settings.json` minus sync
//!   secrets, the switch history and the packs.
//! * **Status.** The outcome of the last run is kept in
//!   `<config>/backups/schedule-status.json` and shown in settings.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::database::Database;
use crate::error::AppError;
use crate::services::sync_crypto::{self, EncryptionInfo, SyncCrypto};
use crate::services::sync_engine::SyncTransport;
use crate::services::sync_protocol::ENCRYPTED_MANIFEST_VERSION;

/// How often the running app checks whether a backup is due.
pub const TICK_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// Directory of encrypted backups on the sync remote.
pub const REMOTE_DIR: &str = "backups";
/// Header of an encrypted backup file.
const MAGIC: &[u8] = b"CCSB1\n";
/// Snapshot id bound into the associated data of backup artifacts.
const AAD_SNAPSHOT: &str = "db-backup";
/// Upper bound of a backup downloaded for decryption.
pub const MAX_REMOTE_BACKUP_BYTES: usize = 512 * 1024 * 1024;

/// Outcome of the last scheduled run (persisted, shown in settings).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "BackupScheduleStatus"))]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    /// Last successful local backup (RFC 3339).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_backup_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_backup_file: Option<String>,
    /// Error of the last failed local backup (cleared on success).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_error: Option<String>,
    /// Last successful encrypted upload (RFC 3339).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_remote_at: Option<String>,
    /// `webdav` or `s3`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_remote_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_remote_error: Option<String>,
    /// When the next scheduled backup is due (RFC 3339; none when disabled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub next_due_at: Option<String>,
}

fn status_path() -> PathBuf {
    crate::config::get_app_config_dir()
        .join("backups")
        .join("schedule-status.json")
}

pub fn load_status() -> BackupStatus {
    std::fs::read(status_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_status(status: &BackupStatus) {
    let path = status_path();
    if let Some(dir) = path.parent() {
        let _ = crate::database::private_fs::create_private_dir_all(dir);
    }
    match serde_json::to_vec_pretty(status) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(&path, bytes) {
                log::warn!("Failed to write backup status {}: {e}", path.display());
            }
        }
        Err(e) => log::warn!("Failed to serialize backup status: {e}"),
    }
}

/// True when a backup is due at `now`, given the newest backup time.
pub fn is_due(last: Option<DateTime<Utc>>, interval_hours: u32, now: DateTime<Utc>) -> bool {
    if interval_hours == 0 {
        return false;
    }
    match last {
        None => true,
        Some(last) => now - last >= chrono::Duration::hours(i64::from(interval_hours)),
    }
}

/// When the next backup is due (`None` when disabled).
pub fn next_due(
    last: Option<DateTime<Utc>>,
    interval_hours: u32,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if interval_hours == 0 {
        return None;
    }
    Some(match last {
        None => now,
        Some(last) => last + chrono::Duration::hours(i64::from(interval_hours)),
    })
}

/// Schedule configuration read from settings on every tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduleConfig {
    pub interval_hours: u32,
    pub retain: usize,
    pub remote_upload: bool,
}

impl ScheduleConfig {
    pub fn from_settings() -> Self {
        Self {
            interval_hours: crate::settings::effective_backup_interval_hours(),
            retain: crate::settings::effective_backup_retain_count(),
            remote_upload: crate::settings::get_settings()
                .backup_remote_upload
                .unwrap_or(false),
        }
    }
}

/// What the scheduler needs from the outside world (fakeable in tests).
#[allow(async_fn_in_trait)]
pub trait BackupRunner {
    /// Time of the newest local backup.
    fn latest_backup_at(&self) -> Option<DateTime<Utc>>;
    /// Create a local backup; returns its path.
    fn create_backup(&self) -> Result<PathBuf, AppError>;
    /// Encrypt and upload `path`; returns the target name (`webdav`/`s3`).
    async fn upload(&self, path: &Path, retain: usize) -> Result<String, AppError>;
}

/// Result of one scheduler tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TickOutcome {
    Disabled,
    NotDue,
    BackedUp {
        remote: Option<Result<String, String>>,
    },
    Failed(String),
}

/// One scheduler step at `now`.
pub async fn tick<R: BackupRunner>(
    runner: &R,
    config: ScheduleConfig,
    now: DateTime<Utc>,
    status: &mut BackupStatus,
) -> TickOutcome {
    let last = runner.latest_backup_at();
    if config.interval_hours == 0 {
        status.next_due_at = None;
        return TickOutcome::Disabled;
    }
    if !is_due(last, config.interval_hours, now) {
        status.next_due_at = next_due(last, config.interval_hours, now).map(|t| t.to_rfc3339());
        return TickOutcome::NotDue;
    }
    perform(runner, config, now, status).await
}

/// Create a backup now (and upload it when enabled), whatever the schedule.
pub async fn perform<R: BackupRunner>(
    runner: &R,
    config: ScheduleConfig,
    now: DateTime<Utc>,
    status: &mut BackupStatus,
) -> TickOutcome {
    let path = match runner.create_backup() {
        Ok(path) => path,
        Err(e) => {
            status.last_error = Some(e.to_string());
            // Retry on the next tick rather than waiting a whole interval.
            status.next_due_at = Some(now.to_rfc3339());
            return TickOutcome::Failed(e.to_string());
        }
    };
    status.last_backup_at = Some(now.to_rfc3339());
    status.last_backup_file = path.file_name().map(|n| n.to_string_lossy().into_owned());
    status.last_error = None;
    status.next_due_at = next_due(Some(now), config.interval_hours, now).map(|t| t.to_rfc3339());

    let remote = if config.remote_upload {
        let result = runner.upload(&path, config.retain).await;
        match &result {
            Ok(target) => {
                status.last_remote_at = Some(now.to_rfc3339());
                status.last_remote_target = Some(target.clone());
                status.last_remote_error = None;
            }
            Err(e) => status.last_remote_error = Some(e.to_string()),
        }
        Some(result.map_err(|e| e.to_string()))
    } else {
        None
    };
    TickOutcome::BackedUp { remote }
}

// ─── Encrypted remote copies ─────────────────────────────────

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupHeader {
    name: String,
    encryption: EncryptionInfo,
}

/// `CCSB1\n` + JSON header (file name, key derivation parameters) + `\n` +
/// XChaCha20-Poly1305 ciphertext of the backup, bound to its file name.
pub(crate) fn seal_backup(
    crypto: &SyncCrypto,
    name: &str,
    bytes: &[u8],
) -> Result<Vec<u8>, AppError> {
    let header = serde_json::to_vec(&BackupHeader {
        name: name.to_string(),
        encryption: crypto.info.clone(),
    })
    .map_err(|e| AppError::Message(e.to_string()))?;
    let sealed = crypto.seal_artifact(ENCRYPTED_MANIFEST_VERSION, AAD_SNAPSHOT, name, bytes)?;
    let mut out = Vec::with_capacity(MAGIC.len() + header.len() + 1 + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&header);
    out.push(b'\n');
    out.extend_from_slice(&sealed);
    Ok(out)
}

fn invalid_backup() -> AppError {
    AppError::localized(
        "backup.remote_invalid",
        "远端备份文件无效或已损坏".to_string(),
        "The remote backup file is invalid or corrupted.".to_string(),
    )
}

/// Decrypt a file produced by [`seal_backup`] with `passphrase`.
pub(crate) fn open_backup(passphrase: &str, data: &[u8]) -> Result<(String, Vec<u8>), AppError> {
    let rest = data.strip_prefix(MAGIC).ok_or_else(invalid_backup)?;
    let nl = rest
        .iter()
        .position(|b| *b == b'\n')
        .ok_or_else(invalid_backup)?;
    let header: BackupHeader = serde_json::from_slice(&rest[..nl]).map_err(|_| invalid_backup())?;
    let crypto = SyncCrypto::unlock(passphrase, &header.encryption)?;
    let plain = crypto.open_artifact(
        ENCRYPTED_MANIFEST_VERSION,
        AAD_SNAPSHOT,
        &header.name,
        &rest[nl + 1..],
    )?;
    Ok((header.name, plain))
}

fn passphrase_needed() -> AppError {
    AppError::localized(
        "backup.remote_needs_passphrase",
        "远程备份需要先设置同步加密口令（备份只会加密上传）".to_string(),
        "Remote backups need a sync encryption passphrase (backups are only uploaded encrypted)."
            .to_string(),
    )
}

/// Encrypt `bytes` and store them as `backups/<name>.ccsb`, then prune the
/// remote directory to the newest `retain` backups.
pub(crate) async fn upload_encrypted<T: SyncTransport>(
    transport: &T,
    passphrase: &str,
    name: &str,
    bytes: &[u8],
    retain: usize,
) -> Result<(), AppError> {
    let crypto = SyncCrypto::create(passphrase)?;
    let sealed = seal_backup(&crypto, name, bytes)?;
    transport.ensure_dir(REMOTE_DIR).await?;
    transport
        .put(
            &format!("{REMOTE_DIR}/{name}.ccsb"),
            sealed,
            "application/octet-stream",
        )
        .await?;
    // Backup names embed a sortable timestamp (db_backup_YYYYMMDD_HHMMSS).
    let mut names: Vec<String> = transport
        .list_dir(REMOTE_DIR)
        .await?
        .into_iter()
        .filter(|n| n.ends_with(".ccsb"))
        .collect();
    names.sort();
    let excess = names.len().saturating_sub(retain.max(1));
    for old in names.into_iter().take(excess) {
        if let Err(e) = transport.delete(&format!("{REMOTE_DIR}/{old}")).await {
            log::warn!("Failed to prune remote backup {old}: {e}");
        }
    }
    Ok(())
}

/// Decrypt a downloaded `.ccsb` remote backup into the local backup
/// directory so it can be restored from the backup list. Returns the local
/// file name.
pub fn import_encrypted_file(path: &Path) -> Result<String, AppError> {
    let meta = std::fs::metadata(path).map_err(|e| AppError::io(path, e))?;
    if meta.len() > MAX_REMOTE_BACKUP_BYTES as u64 {
        return Err(invalid_backup());
    }
    let data = std::fs::read(path).map_err(|e| AppError::io(path, e))?;
    let passphrase = sync_crypto::load_passphrase()?.ok_or_else(passphrase_needed)?;
    let (name, plain) = open_backup(&passphrase, &data)?;
    // A full export (CCS-1318) lists its database in the backup list; the
    // complete restore goes through `full_backup::restore_archive`.
    let plain = if super::full_backup::is_full_archive(&plain) {
        super::full_backup::database_of(&plain)?
    } else {
        plain
    };
    // The name comes from the (authenticated) header; still keep it a plain
    // `*.db` file name inside the backup directory.
    let stem = Path::new(&name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty() && !s.contains(['/', '\\', '.']))
        .ok_or_else(invalid_backup)?
        .to_string();
    let dir = crate::config::get_app_config_dir().join("backups");
    crate::database::private_fs::create_private_dir_all(&dir)?;
    let mut file_name = format!("{stem}.db");
    let mut counter = 1;
    while dir.join(&file_name).exists() {
        file_name = format!("{stem}_imported_{counter}.db");
        counter += 1;
    }
    let target = dir.join(&file_name);
    crate::database::private_fs::ensure_private_file(&target)?;
    std::fs::write(&target, plain).map_err(|e| AppError::io(&target, e))?;
    Ok(file_name)
}

/// The production runner: the app database plus the configured remote.
pub struct DbRunner {
    pub db: Arc<Database>,
}

fn latest_local_backup(dir: &Path) -> Option<DateTime<Utc>> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "db"))
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()
        .map(DateTime::<Utc>::from)
}

impl BackupRunner for DbRunner {
    fn latest_backup_at(&self) -> Option<DateTime<Utc>> {
        latest_local_backup(&crate::config::get_app_config_dir().join("backups"))
    }

    fn create_backup(&self) -> Result<PathBuf, AppError> {
        self.db.backup_database_file()?.ok_or_else(|| {
            AppError::Message("Database file not found; nothing to back up".to_string())
        })
    }

    async fn upload(&self, path: &Path, retain: usize) -> Result<String, AppError> {
        let passphrase = sync_crypto::load_passphrase()?.ok_or_else(passphrase_needed)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(invalid_backup)?;
        // CCS-1318: the remote copy is a full export with resolved keys, so
        // it restores into an empty profile with an empty keychain.
        let (bytes, _) = super::full_backup::build_archive(&self.db)?;
        if let Some(settings) = crate::settings::get_webdav_sync_settings()
            .filter(|s| s.enabled && !s.base_url.trim().is_empty())
        {
            settings.validate()?;
            let transport = crate::services::webdav_sync::WebDavTransport::new(
                &settings,
                crate::services::sync_protocol::RemoteLayout::Current,
            );
            upload_encrypted(&transport, &passphrase, &name, &bytes, retain).await?;
            return Ok("webdav".to_string());
        }
        if let Some(settings) = crate::settings::get_s3_sync_settings()
            .filter(|s| s.enabled && !s.bucket.trim().is_empty())
        {
            settings.validate()?;
            let transport = crate::services::s3_sync::S3Transport::new(&settings);
            upload_encrypted(&transport, &passphrase, &name, &bytes, retain).await?;
            return Ok("s3".to_string());
        }
        Err(AppError::localized(
            "backup.remote_not_configured",
            "未配置 WebDAV 或 S3 同步，无法上传远程备份".to_string(),
            "No WebDAV or S3 sync remote is configured for remote backups.".to_string(),
        ))
    }
}

/// Run one tick against the real database and persist the status.
pub async fn run_once(db: Arc<Database>) -> BackupStatus {
    let runner = DbRunner { db };
    let mut status = load_status();
    let outcome = tick(
        &runner,
        ScheduleConfig::from_settings(),
        Utc::now(),
        &mut status,
    )
    .await;
    match &outcome {
        TickOutcome::Failed(e) => log::warn!("Scheduled backup failed: {e}"),
        TickOutcome::BackedUp {
            remote: Some(Err(e)),
        } => log::warn!("Scheduled backup upload failed: {e}"),
        TickOutcome::BackedUp { .. } => log::info!("Scheduled backup created"),
        _ => {}
    }
    save_status(&status);
    status
}

/// "Back up now" from settings: a backup (plus upload when enabled)
/// regardless of the schedule.
pub async fn run_now(db: Arc<Database>) -> Result<BackupStatus, AppError> {
    let runner = DbRunner { db };
    let mut status = load_status();
    let outcome = perform(
        &runner,
        ScheduleConfig::from_settings(),
        Utc::now(),
        &mut status,
    )
    .await;
    save_status(&status);
    match outcome {
        TickOutcome::Failed(e) => Err(AppError::Message(e)),
        _ => Ok(status),
    }
}

/// Background schedule while the app runs.
pub fn start_worker(db: Arc<Database>) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(TICK_INTERVAL);
        loop {
            interval.tick().await;
            run_once(db.clone()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Fake clock + in-memory backup store.
    struct FakeRunner {
        backups: RefCell<Vec<DateTime<Utc>>>,
        uploads: RefCell<Vec<PathBuf>>,
        now: RefCell<DateTime<Utc>>,
        fail_backup: bool,
        fail_upload: bool,
    }

    impl FakeRunner {
        fn new(start: DateTime<Utc>) -> Self {
            Self {
                backups: RefCell::new(Vec::new()),
                uploads: RefCell::new(Vec::new()),
                now: RefCell::new(start),
                fail_backup: false,
                fail_upload: false,
            }
        }
    }

    impl BackupRunner for FakeRunner {
        fn latest_backup_at(&self) -> Option<DateTime<Utc>> {
            self.backups.borrow().iter().max().copied()
        }
        fn create_backup(&self) -> Result<PathBuf, AppError> {
            if self.fail_backup {
                return Err(AppError::Message("disk full".into()));
            }
            let now = *self.now.borrow();
            self.backups.borrow_mut().push(now);
            Ok(PathBuf::from(format!(
                "db_backup_{}.db",
                now.format("%Y%m%d_%H%M%S")
            )))
        }
        async fn upload(&self, path: &Path, _retain: usize) -> Result<String, AppError> {
            if self.fail_upload {
                return Err(AppError::Message("remote down".into()));
            }
            self.uploads.borrow_mut().push(path.to_path_buf());
            Ok("webdav".into())
        }
    }

    fn start() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-05T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    /// Advance a fake clock in `TICK_INTERVAL` steps for `days`.
    async fn simulate(runner: &FakeRunner, config: ScheduleConfig, days: i64) -> BackupStatus {
        let mut status = BackupStatus::default();
        let end = start() + chrono::Duration::days(days);
        let step = chrono::Duration::from_std(TICK_INTERVAL).unwrap();
        loop {
            let now = *runner.now.borrow();
            if now >= end {
                break;
            }
            tick(runner, config, now, &mut status).await;
            *runner.now.borrow_mut() = now + step;
        }
        status
    }

    fn cfg(interval_hours: u32, remote_upload: bool) -> ScheduleConfig {
        ScheduleConfig {
            interval_hours,
            retain: 10,
            remote_upload,
        }
    }

    #[tokio::test]
    async fn daily_schedule_with_fake_clock() {
        let runner = FakeRunner::new(start());
        let status = simulate(&runner, cfg(24, false), 10).await;
        let backups = runner.backups.borrow();
        assert_eq!(backups.len(), 10, "one backup per day");
        for pair in backups.windows(2) {
            assert_eq!(pair[1] - pair[0], chrono::Duration::hours(24));
        }
        assert!(runner.uploads.borrow().is_empty());
        assert_eq!(
            status.last_backup_at.as_deref(),
            Some(backups.last().unwrap().to_rfc3339().as_str())
        );
        assert_eq!(
            status.next_due_at,
            Some((*backups.last().unwrap() + chrono::Duration::hours(24)).to_rfc3339())
        );
    }

    #[tokio::test]
    async fn weekly_schedule_and_disabled() {
        let runner = FakeRunner::new(start());
        simulate(&runner, cfg(168, false), 15).await;
        assert_eq!(runner.backups.borrow().len(), 3, "day 0, 7 and 14");

        let runner = FakeRunner::new(start());
        let status = simulate(&runner, cfg(0, true), 15).await;
        assert!(runner.backups.borrow().is_empty());
        assert!(status.next_due_at.is_none());
    }

    #[tokio::test]
    async fn existing_recent_backup_defers_the_first_run() {
        let runner = FakeRunner::new(start());
        runner
            .backups
            .borrow_mut()
            .push(start() - chrono::Duration::hours(20));
        simulate(&runner, cfg(24, false), 1).await;
        let backups = runner.backups.borrow();
        assert_eq!(backups.len(), 2);
        assert_eq!(backups[1], start() + chrono::Duration::hours(4));
    }

    #[tokio::test]
    async fn remote_upload_follows_each_backup_and_records_errors() {
        let runner = FakeRunner::new(start());
        let status = simulate(&runner, cfg(24, true), 3).await;
        assert_eq!(runner.uploads.borrow().len(), 3);
        assert_eq!(status.last_remote_target.as_deref(), Some("webdav"));
        assert!(status.last_remote_error.is_none());

        let mut runner = FakeRunner::new(start());
        runner.fail_upload = true;
        let status = simulate(&runner, cfg(24, true), 1).await;
        assert_eq!(runner.backups.borrow().len(), 1, "local backup still made");
        assert_eq!(status.last_remote_error.as_deref(), Some("remote down"));
        assert!(status.last_remote_at.is_none());
    }

    #[tokio::test]
    async fn failed_backup_is_retried_next_tick() {
        let mut runner = FakeRunner::new(start());
        runner.fail_backup = true;
        let mut status = BackupStatus::default();
        let outcome = tick(&runner, cfg(24, false), start(), &mut status).await;
        assert_eq!(outcome, TickOutcome::Failed("disk full".into()));
        assert_eq!(status.last_error.as_deref(), Some("disk full"));
        runner.fail_backup = false;
        let outcome = tick(&runner, cfg(24, false), start(), &mut status).await;
        assert_eq!(outcome, TickOutcome::BackedUp { remote: None });
        assert!(status.last_error.is_none());
    }

    #[test]
    fn sealed_backup_round_trips_and_hides_plaintext() {
        let crypto = SyncCrypto::create_with_cost("correct horse battery", 64, 1, 1).unwrap();
        let plain = b"SQLite format 3\0 sk-secret-provider-key-1234567890";
        let sealed = seal_backup(&crypto, "db_backup_x.db", plain).unwrap();
        assert!(!sealed
            .windows(b"sk-secret".len())
            .any(|w| w == b"sk-secret"));
        let (name, opened) = open_backup("correct horse battery", &sealed).unwrap();
        assert_eq!(name, "db_backup_x.db");
        assert_eq!(opened, plain);
        assert!(open_backup("wrong passphrase!", &sealed).is_err());
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(open_backup("correct horse battery", &tampered).is_err());
    }

    #[test]
    #[serial_test::serial]
    fn downloaded_remote_backup_imports_into_local_list() {
        let home = tempfile::tempdir().unwrap();
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        sync_crypto::set_test_passphrase(Some("correct horse battery"));
        let crypto = SyncCrypto::create_with_cost("correct horse battery", 64, 1, 1).unwrap();
        let file = home.path().join("download.ccsb");
        std::fs::write(
            &file,
            seal_backup(&crypto, "db_backup_20260101_000000.db", b"db-bytes").unwrap(),
        )
        .unwrap();
        let name = import_encrypted_file(&file).unwrap();
        assert_eq!(name, "db_backup_20260101_000000.db");
        let again = import_encrypted_file(&file).unwrap();
        assert_eq!(again, "db_backup_20260101_000000_imported_1.db");
        let dir = crate::config::get_app_config_dir().join("backups");
        assert_eq!(std::fs::read(dir.join(&name)).unwrap(), b"db-bytes");

        // A header naming a path outside the backup dir is refused.
        let evil = home.path().join("evil.ccsb");
        std::fs::write(&evil, seal_backup(&crypto, "../../x.db", b"x").unwrap()).unwrap();
        // `file_stem` keeps only `x`, so it still lands inside the backup dir.
        assert_eq!(import_encrypted_file(&evil).unwrap(), "x.db");

        sync_crypto::set_test_passphrase(None);
        assert!(import_encrypted_file(&file).is_err(), "needs a passphrase");
        match old_home {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[tokio::test]
    async fn remote_upload_is_encrypted_and_pruned() {
        use crate::services::sync_engine::tests::MemoryTransport;
        let transport = MemoryTransport::default();
        for i in 0..4 {
            upload_encrypted(
                &transport,
                "correct horse battery",
                &format!("db_backup_2026010{i}_000000.db"),
                b"plaintext-db sk-abc",
                2,
            )
            .await
            .unwrap();
        }
        let names = transport.list_dir(REMOTE_DIR).await.unwrap();
        assert_eq!(
            names,
            vec![
                "db_backup_20260102_000000.db.ccsb",
                "db_backup_20260103_000000.db.ccsb"
            ]
        );
        let all = transport.all_bytes();
        assert!(!all.windows(6).any(|w| w == b"sk-abc"));
    }
}
