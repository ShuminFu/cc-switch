//! Request-log retention and privacy controls (PRODUCT-31).
//!
//! Per-request rows in `proxy_request_logs` are rolled up into
//! `usage_daily_rollups` and deleted by the periodic maintenance job once they
//! are older than the retention window (`Database::rollup_and_prune`). The
//! window used to be a hard-coded 30 days; it is now read from
//! `~/.cc-switch/request-log-retention.json`. "Delete logs now" rolls every
//! detail row up immediately, so usage totals are unchanged while the
//! per-request metadata (models, status codes, session ids, error messages) is
//! gone. Request and response bodies are never stored.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::commands::{timed_blocking, timed_blocking_with_state};
use crate::error::AppError;

pub const DEFAULT_RETENTION_DAYS: u32 = 30;
pub const MIN_RETENTION_DAYS: u32 = 1;
pub const MAX_RETENTION_DAYS: u32 = 3650;
const FILE_NAME: &str = "request-log-retention.json";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct RetentionFile {
    detail_retention_days: u32,
}

fn config_path() -> PathBuf {
    crate::config::get_app_config_dir().join(FILE_NAME)
}

fn clamp(days: u32) -> u32 {
    days.clamp(MIN_RETENTION_DAYS, MAX_RETENTION_DAYS)
}

/// Detail-row retention in days (default 30; an unreadable file falls back).
pub fn effective_retention_days() -> i64 {
    let days = std::fs::read(config_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<RetentionFile>(&bytes).ok())
        .map(|f| clamp(f.detail_retention_days))
        .unwrap_or(DEFAULT_RETENTION_DAYS);
    i64::from(days)
}

fn save_retention_days(days: u32) -> Result<u32, AppError> {
    let days = clamp(days);
    let body = serde_json::to_string_pretty(&RetentionFile {
        detail_retention_days: days,
    })
    .map_err(|source| AppError::JsonSerialize { source })?;
    #[allow(clippy::disallowed_methods)] // CCS-037: cc-switch's own retention setting
    crate::config::write_text_file(&config_path(), &body)?;
    Ok(days)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLogRetention {
    pub retention_days: i64,
    pub min_days: u32,
    pub max_days: u32,
    /// Size of the SQLite database file (bytes), when it exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database_bytes: Option<u64>,
}

fn status() -> RequestLogRetention {
    let db = crate::config::get_app_config_dir().join("cc-switch.db");
    RequestLogRetention {
        retention_days: effective_retention_days(),
        min_days: MIN_RETENTION_DAYS,
        max_days: MAX_RETENTION_DAYS,
        database_bytes: std::fs::metadata(db).ok().map(|m| m.len()),
    }
}

#[tauri::command]
pub async fn get_request_log_retention() -> Result<RequestLogRetention, String> {
    timed_blocking("get_request_log_retention", || Ok(status())).await
}

#[tauri::command]
pub async fn set_request_log_retention(days: u32) -> Result<RequestLogRetention, String> {
    timed_blocking("set_request_log_retention", move || {
        save_retention_days(days).map_err(|e| e.to_string())?;
        Ok(status())
    })
    .await
}

/// Stream-check (connectivity probe) log retention in days; `0` keeps them
/// forever. Stored in the device-local settings table (DB-25).
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StreamCheckRetention {
    pub retention_days: i64,
}

fn get_stream_check(db: &crate::database::Database) -> StreamCheckRetention {
    StreamCheckRetention {
        retention_days: db.usage_retention().stream_check_days,
    }
}

fn set_stream_check(
    db: &crate::database::Database,
    days: i64,
) -> Result<StreamCheckRetention, AppError> {
    let mut retention = db.usage_retention();
    retention.stream_check_days = days;
    db.set_usage_retention(retention)?;
    Ok(get_stream_check(db))
}

#[tauri::command]
pub async fn get_stream_check_retention(
    handle: tauri::AppHandle,
) -> Result<StreamCheckRetention, String> {
    timed_blocking_with_state("get_stream_check_retention", handle, |state| {
        Ok(get_stream_check(&state.db))
    })
    .await
}

#[tauri::command]
pub async fn set_stream_check_retention(
    handle: tauri::AppHandle,
    days: i64,
) -> Result<StreamCheckRetention, String> {
    timed_blocking_with_state("set_stream_check_retention", handle, move |state| {
        set_stream_check(&state.db, days).map_err(|e| e.to_string())
    })
    .await
}

/// Roll up and delete every per-request row now. Returns the rows deleted.
///
/// On a large log table this takes seconds, so it runs on the blocking pool
/// rather than the UI thread (CCS-071).
#[tauri::command]
pub async fn prune_request_logs_now(handle: tauri::AppHandle) -> Result<u64, String> {
    timed_blocking_with_state("prune_request_logs_now", handle, |state| {
        prune_now(&state.db).map_err(|e| e.to_string())
    })
    .await
}

fn prune_now(db: &crate::database::Database) -> Result<u64, AppError> {
    // A zero-day window moves the cutoff to the next local midnight, so every
    // existing detail row is aggregated into the daily rollups first.
    db.rollup_and_prune(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    struct HomeGuard {
        old: Option<std::ffi::OsString>,
        _dir: tempfile::TempDir,
    }
    impl HomeGuard {
        fn new() -> Self {
            let dir = tempfile::TempDir::new().unwrap();
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { old, _dir: dir }
        }
    }
    impl Drop for HomeGuard {
        fn drop(&mut self) {
            match self.old.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    #[test]
    #[serial]
    fn defaults_to_thirty_days_and_persists_clamped_values() {
        let _home = HomeGuard::new();
        assert_eq!(effective_retention_days(), 30);
        assert_eq!(save_retention_days(7).unwrap(), 7);
        assert_eq!(effective_retention_days(), 7);
        assert_eq!(save_retention_days(0).unwrap(), MIN_RETENTION_DAYS);
        assert_eq!(save_retention_days(99_999).unwrap(), MAX_RETENTION_DAYS);
    }

    #[test]
    #[serial]
    fn corrupt_file_falls_back_to_default() {
        let _home = HomeGuard::new();
        let path = config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "nope").unwrap();
        assert_eq!(effective_retention_days(), 30);
    }

    fn insert_log(
        db: &crate::database::Database,
        id: &str,
        created_at: i64,
    ) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd,
                latency_ms, status_code, created_at
            ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, '0.01', 100, 200, ?2)",
            rusqlite::params![id, created_at],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    fn counts(db: &crate::database::Database) -> Result<(i64, i64), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let logs = conn
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap();
        let rolled: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(request_count), 0) FROM usage_daily_rollups",
                [],
                |r| r.get(0),
            )
            .unwrap();
        Ok((logs, rolled))
    }

    #[test]
    #[serial]
    fn maintenance_honours_a_seven_day_window_and_keeps_totals() {
        let _home = HomeGuard::new();
        crate::settings::update_settings(crate::settings::AppSettings {
            backup_interval_hours: Some(0),
            ..crate::settings::AppSettings::default()
        })
        .unwrap();
        save_retention_days(7).unwrap();

        let db = crate::database::Database::memory().unwrap();
        let now = chrono::Utc::now().timestamp();
        insert_log(&db, "old", now - 10 * 86400).unwrap();
        insert_log(&db, "recent", now - 2 * 86400).unwrap();

        db.periodic_backup_if_needed().unwrap();
        // The 10-day-old row is rolled up; the 2-day-old row stays in detail.
        assert_eq!(counts(&db).unwrap(), (1, 1));

        // "Delete logs now" removes the rest while keeping the totals.
        assert_eq!(prune_now(&db).unwrap(), 1);
        assert_eq!(counts(&db).unwrap(), (0, 2));
        crate::settings::update_settings(crate::settings::AppSettings::default()).unwrap();
    }

    #[test]
    fn stream_check_retention_round_trips_and_rejects_out_of_range() {
        let db = crate::database::Database::memory().unwrap();
        assert_eq!(get_stream_check(&db).retention_days, 7);
        assert_eq!(set_stream_check(&db, 30).unwrap().retention_days, 30);
        assert_eq!(set_stream_check(&db, 0).unwrap().retention_days, 0);
        assert!(set_stream_check(&db, -1).is_err());
        assert!(set_stream_check(&db, 99_999).is_err());
        assert_eq!(get_stream_check(&db).retention_days, 0);
        // The request-log window stored alongside is left untouched.
        assert_eq!(db.usage_retention().request_log_days, 30);
    }

    #[test]
    fn prune_now_on_empty_db_deletes_nothing() {
        let db = crate::database::Database::memory().unwrap();
        assert_eq!(prune_now(&db).unwrap(), 0);
    }
}
