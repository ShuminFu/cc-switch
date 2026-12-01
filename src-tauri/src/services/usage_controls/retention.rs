//! Usage database retention and size controls (CO-10).
//!
//! Raw request logs older than `raw_log_days` (aligned to local midnight) are
//! rolled up into `usage_daily_rollups` and deleted; rollups are kept
//! forever. The hourly provider uptime rollup (OB-07) is brought up to date
//! and frozen before each prune and kept 90 days. Retention runs in `Database::run_startup_maintenance` and once a
//! day from the periodic job. The storage panel shows per-table sizes and can
//! run `VACUUM`.

use super::{load_json, save_json};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

pub const RETENTION_KEY: &str = "usage_retention";
const LAST_RUN_KEY: &str = "usage_retention_last_run";
pub const DEFAULT_RAW_LOG_DAYS: u32 = 30;
/// Quota windows and anomaly baselines need a week of raw rows.
pub const MIN_RAW_LOG_DAYS: u32 = 7;
pub const MAX_RAW_LOG_DAYS: u32 = 3650;

fn default_days() -> u32 {
    DEFAULT_RAW_LOG_DAYS
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionSettings {
    #[serde(default = "default_days")]
    pub raw_log_days: u32,
}

impl Default for RetentionSettings {
    fn default() -> Self {
        Self {
            raw_log_days: DEFAULT_RAW_LOG_DAYS,
        }
    }
}

pub fn get_settings(db: &Database) -> RetentionSettings {
    load_json(db, RETENTION_KEY)
}

pub fn save_settings(db: &Database, s: &RetentionSettings) -> Result<(), AppError> {
    if !(MIN_RAW_LOG_DAYS..=MAX_RAW_LOG_DAYS).contains(&s.raw_log_days) {
        return Err(AppError::InvalidInput(format!(
            "raw log retention must be {MIN_RAW_LOG_DAYS}..{MAX_RAW_LOG_DAYS} days"
        )));
    }
    save_json(db, RETENTION_KEY, s)
}

/// Effective raw-log retention in days (clamped to the allowed range).
pub fn raw_log_days(db: &Database) -> i64 {
    i64::from(
        get_settings(db)
            .raw_log_days
            .clamp(MIN_RAW_LOG_DAYS, MAX_RAW_LOG_DAYS),
    )
}

/// Apply retention relative to `now`. Returns the number of pruned rows.
pub fn apply_at(db: &Database, now: DateTime<Local>) -> Result<u64, AppError> {
    db.rollup_and_prune_at(now, raw_log_days(db))
}

/// Run retention once per local day (periodic job).
pub fn run_daily_if_due(db: &Database, now: DateTime<Local>) -> Result<Option<u64>, AppError> {
    let today = now.date_naive().format("%Y-%m-%d").to_string();
    if db.get_setting(LAST_RUN_KEY)?.as_deref() == Some(today.as_str()) {
        return Ok(None);
    }
    let pruned = apply_at(db, now)?;
    db.set_setting(LAST_RUN_KEY, &today)?;
    Ok(Some(pruned))
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableSize {
    pub name: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub rows: u64,
    /// Bytes used by the table and its indexes (0 when unknown).
    #[cfg_attr(test, ts(type = "number"))]
    pub bytes: u64,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    #[cfg_attr(test, ts(type = "number"))]
    pub total_bytes: u64,
    /// Free pages that `VACUUM` would return to the OS.
    #[cfg_attr(test, ts(type = "number"))]
    pub free_bytes: u64,
    pub tables: Vec<TableSize>,
    pub raw_log_days: u32,
    /// Oldest retained raw log (unix seconds).
    #[cfg_attr(test, ts(type = "number | null"))]
    pub oldest_log_at: Option<i64>,
}

/// Tables shown in the storage panel (usage first).
const TABLES: [&str; 7] = [
    "proxy_request_logs",
    "usage_daily_rollups",
    "provider_uptime_hourly",
    "activity_events",
    "stream_check_logs",
    "session_log_sync",
    "session_index",
];

pub fn storage_info(db: &Database) -> Result<StorageInfo, AppError> {
    let raw_log_days = raw_log_days(db) as u32;
    let conn = lock_conn!(db.conn);
    let pragma = |name: &str| -> i64 {
        conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get(0))
            .unwrap_or(0)
    };
    let page_size = pragma("page_size").max(0) as u64;
    let total_bytes = pragma("page_count").max(0) as u64 * page_size;
    let free_bytes = pragma("freelist_count").max(0) as u64 * page_size;

    // dbstat is compiled into the bundled SQLite; fall back to 0 bytes if not.
    let mut bytes_by_table = std::collections::HashMap::<String, u64>::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT m.tbl_name, SUM(s.pgsize) FROM dbstat s
           JOIN sqlite_master m ON m.name = s.name GROUP BY m.tbl_name",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        {
            for (name, size) in rows.flatten() {
                bytes_by_table.insert(name, size.max(0) as u64);
            }
        }
    }
    let mut tables = Vec::new();
    for name in TABLES {
        let exists: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [name],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false);
        if !exists {
            continue;
        }
        let rows: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {name}"), [], |r| r.get(0))
            .unwrap_or(0);
        tables.push(TableSize {
            name: name.to_string(),
            rows: rows.max(0) as u64,
            bytes: bytes_by_table.get(name).copied().unwrap_or(0),
        });
    }
    let oldest_log_at = conn
        .query_row("SELECT MIN(created_at) FROM proxy_request_logs", [], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .unwrap_or(None);
    Ok(StorageInfo {
        total_bytes,
        free_bytes,
        tables,
        raw_log_days,
        oldest_log_at,
    })
}

/// Rebuild the database file to reclaim free space. Returns bytes freed.
pub fn vacuum(db: &Database) -> Result<u64, AppError> {
    let before = storage_info(db)?.total_bytes;
    {
        let conn = lock_conn!(db.conn);
        conn.execute_batch("VACUUM;")
            .map_err(|e| AppError::Database(format!("VACUUM failed: {e}")))?;
    }
    let after = storage_info(db)?.total_bytes;
    Ok(before.saturating_sub(after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn insert(db: &Database, id: &str, ts: i64) {
        db.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    total_cost_usd, latency_ms, status_code, created_at)
                 VALUES (?1, 'p', 'claude', 'm', '1', 1, 200, ?2)",
                rusqlite::params![id, ts],
            )
            .unwrap();
    }

    fn remaining(db: &Database) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT request_id FROM proxy_request_logs ORDER BY request_id")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn midnight(y: i32, m: u32, d: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, 0, 0, 0).earliest().unwrap()
    }

    #[test]
    fn retention_boundary_is_local_midnight_after_the_cutoff_day() {
        let db = Database::memory().unwrap();
        save_settings(&db, &RetentionSettings { raw_log_days: 7 }).unwrap();
        let now = Local
            .with_ymd_and_hms(2026, 11, 20, 15, 0, 0)
            .earliest()
            .unwrap();
        // now - 7 days = Nov 13 -> everything before Nov 14 00:00 is rolled up.
        let boundary = midnight(2026, 11, 14);
        insert(
            &db,
            "a-before-boundary",
            (boundary - Duration::seconds(1)).timestamp(),
        );
        insert(&db, "b-at-boundary", boundary.timestamp());
        insert(&db, "c-recent", now.timestamp());

        assert_eq!(apply_at(&db, now).unwrap(), 1);
        assert_eq!(remaining(&db), vec!["b-at-boundary", "c-recent"]);
        // The pruned day is kept as a rollup (rollups are kept forever).
        let (date, n): (String, i64) = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT date, request_count FROM usage_daily_rollups",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((date.as_str(), n), ("2026-11-13", 1));
    }

    #[test]
    fn longer_retention_keeps_more_days() {
        let db = Database::memory().unwrap();
        let now = Local
            .with_ymd_and_hms(2026, 11, 20, 15, 0, 0)
            .earliest()
            .unwrap();
        insert(
            &db,
            "old",
            (midnight(2026, 11, 1) + Duration::hours(12)).timestamp(),
        );
        // Default 30 days keeps Nov 1.
        assert_eq!(apply_at(&db, now).unwrap(), 0);
        save_settings(&db, &RetentionSettings { raw_log_days: 10 }).unwrap();
        assert_eq!(apply_at(&db, now).unwrap(), 1);
    }

    #[test]
    fn daily_run_happens_once_per_day() {
        let db = Database::memory().unwrap();
        let now = Local
            .with_ymd_and_hms(2026, 11, 20, 15, 0, 0)
            .earliest()
            .unwrap();
        assert_eq!(run_daily_if_due(&db, now).unwrap(), Some(0));
        assert_eq!(
            run_daily_if_due(&db, now + Duration::hours(3)).unwrap(),
            None
        );
        assert_eq!(
            run_daily_if_due(&db, now + Duration::days(1)).unwrap(),
            Some(0)
        );
    }

    #[test]
    fn settings_are_validated() {
        let db = Database::memory().unwrap();
        assert!(save_settings(&db, &RetentionSettings { raw_log_days: 3 }).is_err());
        assert!(save_settings(&db, &RetentionSettings { raw_log_days: 90 }).is_ok());
        assert_eq!(raw_log_days(&db), 90);
    }

    #[test]
    fn storage_info_reports_tables_and_vacuum_runs() {
        let db = Database::memory().unwrap();
        insert(&db, "x", 1_700_000_000);
        let info = storage_info(&db).unwrap();
        assert!(info.total_bytes > 0);
        let logs = info
            .tables
            .iter()
            .find(|t| t.name == "proxy_request_logs")
            .unwrap();
        assert_eq!(logs.rows, 1);
        assert!(logs.bytes > 0);
        assert_eq!(info.oldest_log_at, Some(1_700_000_000));
        assert!(vacuum(&db).is_ok());
    }
}
