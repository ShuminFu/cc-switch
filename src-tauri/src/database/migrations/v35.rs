//! v34 -> v35 (QA-07): per-day cache of the latency percentile input.
//!
//! `latency_day_cache` keeps, for every closed UTC day, the rows the latency
//! report reads (`services::usage_stats::latency_cache`), packed per
//! provider / app / model. Triggers on `proxy_request_logs` drop a day's
//! entries whenever a row of that day is inserted, deleted or has a column
//! the report reads changed, so the cache never serves stale values; it is
//! refilled on the next report. Design: docs/adr/0025-latency-day-cache.md.

use crate::database::Database;
use crate::error::AppError;
use rusqlite::Connection;

/// Columns of `proxy_request_logs` the latency report reads.
const WATCHED_COLUMNS: [&str; 10] = [
    "created_at",
    "provider_id",
    "app_type",
    "model",
    "pricing_model",
    "latency_ms",
    "first_token_ms",
    "status_code",
    "request_tag",
    "data_source",
];

impl Database {
    /// Table plus invalidation triggers. Idempotent. Skipped while the log
    /// table lacks a watched column (an old database before its migrations;
    /// the v35 step runs after them).
    pub(crate) fn create_latency_day_cache(conn: &Connection) -> Result<(), AppError> {
        if !Self::table_exists(conn, "proxy_request_logs")? {
            return Ok(());
        }
        for column in WATCHED_COLUMNS {
            if !Self::has_column(conn, "proxy_request_logs", column)? {
                return Ok(());
            }
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS latency_day_cache (
                day INTEGER NOT NULL,
                provider_id TEXT NOT NULL,
                app_type TEXT NOT NULL,
                model TEXT NOT NULL,
                row_count INTEGER NOT NULL,
                data BLOB NOT NULL,
                PRIMARY KEY (day, provider_id, app_type, model)
            ) WITHOUT ROWID;
            CREATE TRIGGER IF NOT EXISTS trg_latency_day_cache_insert
            AFTER INSERT ON proxy_request_logs
            BEGIN
                DELETE FROM latency_day_cache WHERE day = NEW.created_at / 86400;
            END;
            CREATE TRIGGER IF NOT EXISTS trg_latency_day_cache_delete
            AFTER DELETE ON proxy_request_logs
            BEGIN
                DELETE FROM latency_day_cache WHERE day = OLD.created_at / 86400;
            END;
            CREATE TRIGGER IF NOT EXISTS trg_latency_day_cache_update
            AFTER UPDATE OF created_at, provider_id, app_type, model, pricing_model,
                latency_ms, first_token_ms, status_code, request_tag, data_source
            ON proxy_request_logs
            BEGIN
                DELETE FROM latency_day_cache
                 WHERE day IN (OLD.created_at / 86400, NEW.created_at / 86400);
            END;",
        )
        .map_err(|e| AppError::Database(format!("create latency_day_cache: {e}")))
    }

    pub(crate) fn migrate_v34_to_v35(conn: &Connection) -> Result<(), AppError> {
        log::info!("Migrating database -> v35 (latency day cache, QA-07)");
        Self::create_latency_day_cache(conn)
    }
}
