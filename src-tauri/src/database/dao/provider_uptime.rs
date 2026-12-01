//! Provider uptime history (OB-07).
//!
//! `provider_uptime_hourly(app_type, provider_id, hour, success_count,
//! error_count, rate_limited_count)` counts proxied requests per provider and
//! UTC hour. It is derived from `proxy_request_logs` (proxy rows only; cache
//! hits never reached a provider) and rebuilt idempotently: every hour that
//! raw logs still cover completely is recomputed from them
//! ([`Database::rebuild_uptime_on_conn`]).
//!
//! Retention (CO-10) prunes raw logs at a local-midnight cutoff. Right before
//! the prune the rollup is rebuilt, and hours before the cutoff are *frozen*
//! (`provider_uptime_frozen_before`): their rows stay as computed while the
//! logs were complete and are never recomputed from the partial remainder.
//! Rollup rows themselves are kept [`UPTIME_KEEP_DAYS`] days.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::database::{lock_conn, Database};
use crate::error::AppError;

/// Hourly rows older than this are deleted by retention.
pub const UPTIME_KEEP_DAYS: i64 = 90;
/// `settings` key: first hour that may still be rebuilt from raw logs.
pub(crate) const FROZEN_BEFORE_KEY: &str = "provider_uptime_frozen_before";
const HOUR: i64 = 3600;

/// Request counts of one provider on one local day.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UptimeDay {
    /// Local date, `YYYY-MM-DD`.
    pub date: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub success: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub errors: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub rate_limited: u64,
}

impl UptimeDay {
    pub fn total(&self) -> u64 {
        self.success + self.errors + self.rate_limited
    }
}

/// Daily history of one provider (days without traffic are omitted).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUptime {
    pub provider_id: String,
    pub days: Vec<UptimeDay>,
    /// Successful share of all requests in the window, in percent.
    pub uptime_pct: Option<f64>,
}

/// Successful share of `success + errors + rate_limited`, in percent.
pub fn uptime_pct(success: u64, errors: u64, rate_limited: u64) -> Option<f64> {
    let total = success + errors + rate_limited;
    (total > 0).then(|| success as f64 * 100.0 / total as f64)
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(e.to_string())
}

fn floor_hour(ts: i64) -> i64 {
    ts.div_euclid(HOUR) * HOUR
}

fn ceil_hour(ts: i64) -> i64 {
    floor_hour(ts + HOUR - 1)
}

fn frozen_before(conn: &Connection) -> Result<i64, AppError> {
    match conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        [FROZEN_BEFORE_KEY],
        |r| r.get::<_, String>(0),
    ) {
        Ok(v) => Ok(v.parse().unwrap_or(0)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(0),
        Err(e) => Err(db_err(e)),
    }
}

impl Database {
    pub(crate) fn create_provider_uptime_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS provider_uptime_hourly (
                app_type TEXT NOT NULL,
                provider_id TEXT NOT NULL,
                hour INTEGER NOT NULL,
                success_count INTEGER NOT NULL DEFAULT 0,
                error_count INTEGER NOT NULL DEFAULT 0,
                rate_limited_count INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (app_type, provider_id, hour)
            );
            CREATE INDEX IF NOT EXISTS idx_provider_uptime_hour
                ON provider_uptime_hourly(hour);",
        )
        .map_err(|e| AppError::Database(format!("create provider_uptime_hourly: {e}")))
    }

    /// Recompute every hour from `since` (default: the oldest raw log) that
    /// raw logs cover and that is not frozen. Idempotent. Returns the number
    /// of hourly rows written.
    pub(crate) fn rebuild_uptime_on_conn(
        conn: &Connection,
        since: Option<i64>,
    ) -> Result<usize, AppError> {
        let oldest: Option<i64> = conn
            .query_row("SELECT MIN(created_at) FROM proxy_request_logs", [], |r| {
                r.get(0)
            })
            .map_err(db_err)?;
        let Some(oldest) = oldest else {
            return Ok(0);
        };
        let from = floor_hour(oldest)
            .max(frozen_before(conn)?)
            .max(since.map(floor_hour).unwrap_or(i64::MIN));
        conn.execute(
            "DELETE FROM provider_uptime_hourly WHERE hour >= ?1",
            [from],
        )
        .map_err(db_err)?;
        conn.execute(
            "INSERT INTO provider_uptime_hourly
                (app_type, provider_id, hour, success_count, error_count, rate_limited_count)
             SELECT app_type, provider_id, (created_at / 3600) * 3600,
                    SUM(CASE WHEN status_code BETWEEN 200 AND 399 THEN 1 ELSE 0 END),
                    SUM(CASE WHEN status_code = 429 OR status_code BETWEEN 200 AND 399
                             THEN 0 ELSE 1 END),
                    SUM(CASE WHEN status_code = 429 THEN 1 ELSE 0 END)
               FROM proxy_request_logs
              WHERE created_at >= ?1
                AND COALESCE(data_source, 'proxy') = 'proxy'
                AND COALESCE(request_tag, '') <> 'cache_hit'
              GROUP BY app_type, provider_id, (created_at / 3600) * 3600",
            [from],
        )
        .map_err(db_err)
    }

    /// Called by retention right before raw logs older than `cutoff` are
    /// deleted: bring the rollup up to date, freeze the hours before the
    /// cutoff and drop rollup rows older than [`UPTIME_KEEP_DAYS`].
    pub(crate) fn freeze_uptime_before_prune(
        conn: &Connection,
        cutoff: i64,
        now: i64,
    ) -> Result<(), AppError> {
        Self::rebuild_uptime_on_conn(conn, None)?;
        let frozen = ceil_hour(cutoff).max(frozen_before(conn)?);
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![FROZEN_BEFORE_KEY, frozen.to_string()],
        )
        .map_err(db_err)?;
        conn.execute(
            "DELETE FROM provider_uptime_hourly WHERE hour < ?1",
            [now - UPTIME_KEEP_DAYS * 86_400],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Rebuild the rollup (all hours raw logs cover, or from `since`).
    pub fn rebuild_provider_uptime(&self, since: Option<i64>) -> Result<usize, AppError> {
        let conn = lock_conn!(self.conn);
        Self::rebuild_uptime_on_conn(&conn, since)
    }

    /// Daily history per provider of `app_type` from `since` (unix seconds),
    /// grouped by local date.
    pub fn provider_uptime(
        &self,
        app_type: &str,
        since: i64,
    ) -> Result<Vec<ProviderUptime>, AppError> {
        Ok(self
            .provider_uptime_range(Some(app_type), since, i64::MAX)?
            .into_iter()
            .map(|(_, p)| p)
            .collect())
    }

    /// Daily history per `(app, provider)` for hours in `[since, until)`,
    /// all apps when `app_type` is `None`.
    pub fn provider_uptime_range(
        &self,
        app_type: Option<&str>,
        since: i64,
        until: i64,
    ) -> Result<Vec<(String, ProviderUptime)>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT app_type, provider_id, date(hour, 'unixepoch', 'localtime') AS d,
                        SUM(success_count), SUM(error_count), SUM(rate_limited_count)
                   FROM provider_uptime_hourly
                  WHERE (?1 IS NULL OR app_type = ?1) AND hour >= ?2 AND hour < ?3
                  GROUP BY app_type, provider_id, d
                  ORDER BY app_type, provider_id, d",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![app_type, floor_hour(since), until], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    UptimeDay {
                        date: r.get(2)?,
                        success: r.get::<_, i64>(3)?.max(0) as u64,
                        errors: r.get::<_, i64>(4)?.max(0) as u64,
                        rate_limited: r.get::<_, i64>(5)?.max(0) as u64,
                    },
                ))
            })
            .map_err(db_err)?;
        let mut out: Vec<(String, ProviderUptime)> = Vec::new();
        for row in rows {
            let (app, provider_id, day) = row.map_err(db_err)?;
            match out.last_mut() {
                Some((a, last)) if *a == app && last.provider_id == provider_id => {
                    last.days.push(day)
                }
                _ => out.push((
                    app,
                    ProviderUptime {
                        provider_id,
                        days: vec![day],
                        uptime_pct: None,
                    },
                )),
            }
        }
        for (_, p) in &mut out {
            let (s, e, r) = p.days.iter().fold((0, 0, 0), |(s, e, r), d| {
                (s + d.success, e + d.errors, r + d.rate_limited)
            });
            p.uptime_pct = uptime_pct(s, e, r);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};

    fn insert_log(
        db: &Database,
        id: &str,
        provider: &str,
        ts: i64,
        status: u16,
        tag: Option<&str>,
    ) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                latency_ms, status_code, created_at, request_tag)
             VALUES (?1, ?2, 'claude', 'm', 10, ?3, ?4, ?5)",
            params![id, provider, status, ts, tag],
        )
        .unwrap();
    }

    fn hourly(db: &Database) -> Vec<(String, i64, i64, i64, i64)> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT provider_id, hour, success_count, error_count, rate_limited_count
                   FROM provider_uptime_hourly ORDER BY provider_id, hour",
            )
            .unwrap();
        stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
    }

    #[test]
    fn rollup_counts_success_errors_and_rate_limits_per_hour() {
        let db = Database::memory().unwrap();
        let h: i64 = 1_800_000_000; // an hour boundary
        insert_log(&db, "a", "p1", h + 10, 200, None);
        insert_log(&db, "b", "p1", h + 20, 502, None);
        insert_log(&db, "c", "p1", h + 30, 429, None);
        insert_log(&db, "d", "p1", h + 3600 + 5, 200, None);
        insert_log(&db, "e", "p1", h + 40, 200, Some("cache_hit"));
        insert_log(&db, "f", "p2", h + 50, 200, None);
        assert_eq!(db.rebuild_provider_uptime(None).unwrap(), 3);
        let rows = hourly(&db);
        assert_eq!(
            rows,
            vec![
                ("p1".into(), h, 1, 1, 1),
                ("p1".into(), h + 3600, 1, 0, 0),
                ("p2".into(), h, 1, 0, 0),
            ]
        );
        // Idempotent.
        db.rebuild_provider_uptime(None).unwrap();
        db.rebuild_provider_uptime(Some(h + 3600)).unwrap();
        assert_eq!(hourly(&db), rows);
        // New logs show up on the next incremental rebuild.
        insert_log(&db, "g", "p1", h + 3600 + 9, 500, None);
        db.rebuild_provider_uptime(Some(h + 3600)).unwrap();
        assert_eq!(hourly(&db)[1], ("p1".into(), h + 3600, 1, 1, 0));
    }

    #[test]
    fn retention_freezes_hours_before_pruning_and_rebuild_keeps_them() {
        let db = Database::memory().unwrap();
        let now = Local.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap();
        let old = Local
            .with_ymd_and_hms(2026, 10, 1, 9, 30, 0)
            .unwrap()
            .timestamp();
        let recent = now.timestamp() - 3600;
        insert_log(&db, "old1", "p1", old, 200, None);
        insert_log(&db, "old2", "p1", old + 60, 503, None);
        insert_log(&db, "new1", "p1", recent, 200, None);
        // Retention: raw logs older than 30 days are rolled up and deleted.
        let pruned = db.rollup_and_prune_at(now, 30).unwrap();
        assert_eq!(pruned, 2);
        let rows = hourly(&db);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!((rows[0].2, rows[0].3), (1, 1), "old hour kept");
        // A rebuild after the prune does not wipe the frozen hour.
        db.rebuild_provider_uptime(None).unwrap();
        assert_eq!(hourly(&db), rows);
        let days = db.provider_uptime("claude", old - 86_400).unwrap();
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].days.len(), 2);
        assert_eq!(days[0].days[0].date, "2026-10-01");
        assert!((days[0].uptime_pct.unwrap() - 66.666).abs() < 0.01);
    }

    #[test]
    fn rollup_rows_expire_after_the_keep_window() {
        let db = Database::memory().unwrap();
        let now = Local.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap();
        let very_old = now.timestamp() - (UPTIME_KEEP_DAYS + 5) * 86_400;
        insert_log(&db, "x", "p1", very_old, 200, None);
        db.rollup_and_prune_at(now, 30).unwrap();
        assert!(hourly(&db).is_empty());
    }

    #[test]
    fn uptime_percentage() {
        assert_eq!(uptime_pct(0, 0, 0), None);
        assert_eq!(uptime_pct(9, 1, 0), Some(90.0));
        assert_eq!(uptime_pct(1, 0, 1), Some(50.0));
    }
}
