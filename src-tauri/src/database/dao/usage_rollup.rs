//! Usage rollup DAO
//!
//! Aggregates proxy_request_logs into daily rollups and prunes old detail rows.

use crate::database::maintenance::{self, BatchStats};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::sql_helpers::{fresh_input_sql, INPUT_TOKEN_SEMANTICS_FRESH};
use crate::services::usage_stats::{
    effective_usage_log_filter, SESSION_PROXY_DEDUP_WINDOW_SECONDS,
};
use chrono::{Duration, Local, TimeZone};
use rusqlite::{params, OptionalExtension};

/// The rollup/prune cutoff for `retain_days`, as of now.
pub(crate) fn usage_rollup_cutoff(retain_days: i64) -> Result<i64, AppError> {
    compute_local_midnight_cutoff(Local::now(), retain_days)
}

/// Compute the rollup/prune cutoff aligned to a local-day boundary.
///
/// Anything strictly older than the returned timestamp will be aggregated into
/// `usage_daily_rollups` and deleted from `proxy_request_logs`. Aligning to the
/// next local midnight after `(now - retain_days)` guarantees that the youngest
/// rollup row always represents a *complete* local day. Without this alignment
/// the cutoff falls mid-day, leaving the day half-rolled-up and half-pruned —
/// which would silently under-count any range query that touches that day
/// after `compute_rollup_date_bounds` trims partial-coverage rollup days.
fn compute_local_midnight_cutoff(
    now: chrono::DateTime<Local>,
    retain_days: i64,
) -> Result<i64, AppError> {
    let target_day = now
        .checked_sub_signed(Duration::days(retain_days))
        .ok_or_else(|| AppError::Database("rollup cutoff overflow".to_string()))?
        .date_naive();

    // Use the *next* day's midnight so anything before it has fully been bucketed.
    let next_day = target_day
        .succ_opt()
        .ok_or_else(|| AppError::Database("rollup cutoff next-day overflow".to_string()))?;
    let naive_midnight = next_day
        .and_hms_opt(0, 0, 0)
        .ok_or_else(|| AppError::Database("rollup cutoff midnight overflow".to_string()))?;

    let local_dt = match Local.from_local_datetime(&naive_midnight) {
        chrono::LocalResult::Single(dt) => dt,
        chrono::LocalResult::Ambiguous(earliest, _) => earliest,
        chrono::LocalResult::None => {
            // DST gap: fall back to one hour later, which always exists.
            let bumped = naive_midnight + Duration::hours(1);
            match Local.from_local_datetime(&bumped) {
                chrono::LocalResult::Single(dt) => dt,
                chrono::LocalResult::Ambiguous(earliest, _) => earliest,
                chrono::LocalResult::None => {
                    return Err(AppError::Database(
                        "rollup cutoff fell into DST gap".to_string(),
                    ))
                }
            }
        }
    };

    Ok(local_dt.timestamp())
}

impl Database {
    /// Aggregate proxy_request_logs older than `retain_days` into usage_daily_rollups,
    /// then delete the aggregated detail rows.
    /// Returns the number of deleted detail rows.
    ///
    /// FIX-11 follow-up: runs in bounded batches (see
    /// [`Database::rollup_and_prune_before`]) and releases the writer lock
    /// between them.
    pub fn rollup_and_prune(&self, retain_days: i64) -> Result<u64, AppError> {
        let cutoff = usage_rollup_cutoff(retain_days)?;
        let mut stats = BatchStats::default();
        self.rollup_and_prune_before(cutoff, maintenance::BATCH_ROWS, &mut stats)
    }

    /// Batched rollup + prune of every detail row with `created_at < cutoff`.
    ///
    /// The outcome (rows kept, rollup rows and every value in them) is the
    /// same as the former one-shot statement pair; the
    /// `batched_rollup_matches_one_shot` test checks that. How:
    ///
    /// - The cost backfill runs first, over the whole table as before, in
    ///   rowid batches.
    /// - Detail rows are then processed in `created_at` order, in ranges
    ///   `[lo, hi)` of about `batch_rows` rows. Each range is one
    ///   `BEGIN IMMEDIATE` transaction that merges the range into
    ///   `usage_daily_rollups` and deletes it, so stopping between batches
    ///   (crash, error) never double-counts or loses rows.
    /// - Counts, tokens and costs are sums, so merging range by range gives
    ///   the same integers. `avg_latency_ms` is a weighted mean: each batch
    ///   recomputes it from the rollup row as it was before this run (kept in
    ///   a TEMP table) and the run's running latency sum, with the one-shot
    ///   statement's arithmetic, so the final value is the same double.
    /// - Session-log rows are excluded when a proxy row within
    ///   ±`SESSION_PROXY_DEDUP_WINDOW_SECONDS` matches. Deleting a range would
    ///   hide its proxy rows from the next range's session rows, so each batch
    ///   also decides on (and deletes) the duplicate session rows in
    ///   `[hi, hi + window)` while their whole window is still present; every
    ///   range spans at least one window for that reason.
    pub(crate) fn rollup_and_prune_before(
        &self,
        cutoff: i64,
        batch_rows: usize,
        stats: &mut BatchStats,
    ) -> Result<u64, AppError> {
        let first: Option<i64> = {
            let held = std::time::Instant::now();
            let conn = lock_conn!(self.conn);
            let first = conn
                .query_row(
                    "SELECT MIN(created_at) FROM proxy_request_logs WHERE created_at < ?1",
                    [cutoff],
                    |row| row.get(0),
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            drop(conn);
            stats.record("rollup", held.elapsed());
            first
        };
        let Some(mut lo) = first else {
            return Ok(0);
        };

        // 剪枝是不可逆的：明细一旦汇总删除，0 成本行就永远失去按 pricing_model
        // 补价重算的机会（启动序列里 seed 定价先于 rollup、但启动回填在 rollup
        // 之后；周期任务同理）。所以剪枝前先尽力回填一次。失败仅告警不阻断——
        // 否则一行损坏的定价数据会永久卡死日志清理。
        stats.pause();
        if let Err(e) = self.backfill_missing_usage_costs_batched(batch_rows, stats) {
            log::warn!("Pre-prune cost backfill failed, pruning anyway: {e}");
        }

        let sql = RollupSql::new();
        {
            let conn = lock_conn!(self.conn);
            conn.execute_batch(ROLLUP_TEMP_TABLES_SQL)
                .map_err(|e| AppError::Database(format!("Rollup setup failed: {e}")))?;
        }

        let batch_rows = batch_rows.max(1) as i64;
        let mut deleted = 0u64;
        let mut result = Ok(());
        while lo < cutoff {
            stats.pause();
            let held = std::time::Instant::now();
            let conn = lock_conn!(self.conn);
            let batch = (|| -> Result<(i64, u64), AppError> {
                let tx = rusqlite::Transaction::new_unchecked(
                    &conn,
                    rusqlite::TransactionBehavior::Immediate,
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
                let next: Option<i64> = tx
                    .query_row(
                        "SELECT created_at FROM proxy_request_logs
                         WHERE created_at >= ?1 AND created_at < ?2
                         ORDER BY created_at LIMIT 1 OFFSET ?3",
                        params![lo, cutoff, batch_rows],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let hi = next.map_or(cutoff, |t| {
                    t.max(lo + SESSION_PROXY_DEDUP_WINDOW_SECONDS).min(cutoff)
                });
                let n = sql.run_batch(&tx, lo, hi, cutoff)?;
                tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
                Ok((hi, n))
            })();
            drop(conn);
            stats.record("rollup", held.elapsed());
            match batch {
                Ok((hi, n)) => {
                    deleted += n;
                    lo = hi;
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }

        if let Ok(conn) = self.conn.lock() {
            if let Err(e) = conn.execute_batch(ROLLUP_TEMP_TABLES_DROP_SQL) {
                log::warn!("Rollup cleanup failed: {e}");
            }
        }
        if deleted > 0 {
            log::info!("Rolled up and pruned {deleted} proxy_request_logs (cutoff={cutoff})");
            // 归档触发了表结构变化，前端 30 天前的统计可能跟着变，
            // 通知一次让 UsageDashboard 重拉数据
            crate::usage_events::notify_log_recorded();
        }
        result.map(|()| deleted)
    }

    /// The implementation before the FIX-11 follow-up: one backfill, one
    /// aggregate statement and one DELETE under a single lock. Kept for the
    /// test that proves the batched path produces the same database, and for
    /// the benchmark.
    #[cfg(test)]
    pub(crate) fn rollup_and_prune_one_shot_before(&self, cutoff: i64) -> Result<u64, AppError> {
        let conn = lock_conn!(self.conn);

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE created_at < ?1",
                [cutoff],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if count == 0 {
            return Ok(0);
        }

        if let Err(e) = Self::backfill_missing_usage_costs_on_conn(&conn, None) {
            log::warn!("Pre-prune cost backfill failed, pruning anyway: {e}");
        }

        conn.execute("SAVEPOINT rollup_prune;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        match Self::do_rollup_and_prune_one_shot(&conn, cutoff) {
            Ok(deleted) => {
                conn.execute("RELEASE rollup_prune;", [])
                    .map_err(|e| AppError::Database(e.to_string()))?;
                Ok(deleted)
            }
            Err(e) => {
                conn.execute("ROLLBACK TO rollup_prune;", []).ok();
                conn.execute("RELEASE rollup_prune;", []).ok();
                Err(e)
            }
        }
    }

    #[cfg(test)]
    fn do_rollup_and_prune_one_shot(
        conn: &rusqlite::Connection,
        cutoff: i64,
    ) -> Result<u64, AppError> {
        let effective_filter = effective_usage_log_filter("l");
        let fresh_detail_input = fresh_input_sql("l");
        let fresh_old_input = fresh_input_sql("old");
        let aggregation_sql = format!(
            "INSERT OR REPLACE INTO usage_daily_rollups
                (date, app_type, provider_id, model, request_model, pricing_model,
                 request_count, success_count,
                 input_tokens, output_tokens,
                 cache_read_tokens, cache_creation_tokens,
                 input_token_semantics, total_cost_micros, avg_latency_ms)
            SELECT
                d, a, p, m, rm, pm,
                COALESCE(old.request_count, 0) + new_req,
                COALESCE(old.success_count, 0) + new_succ,
                COALESCE({fresh_old_input}, 0) + new_in,
                COALESCE(old.output_tokens, 0) + new_out,
                COALESCE(old.cache_read_tokens, 0) + new_cr,
                COALESCE(old.cache_creation_tokens, 0) + new_cc,
                {INPUT_TOKEN_SEMANTICS_FRESH},
                COALESCE(old.total_cost_micros, 0) + new_cost,
                CASE WHEN COALESCE(old.request_count, 0) + new_req > 0
                    THEN (COALESCE(old.avg_latency_ms, 0) * COALESCE(old.request_count, 0)
                          + new_lat * new_req)
                         / (COALESCE(old.request_count, 0) + new_req)
                    ELSE 0 END
            FROM (
                SELECT
                    date(l.created_at, 'unixepoch', 'localtime') as d,
                    l.app_type as a, l.provider_id as p, l.model as m,
                    COALESCE(l.request_model, '') as rm,
                    COALESCE(l.pricing_model, '') as pm,
                    COUNT(*) as new_req,
                    SUM(CASE WHEN l.status_code >= 200 AND l.status_code < 300 THEN 1 ELSE 0 END) as new_succ,
                    COALESCE(SUM({fresh_detail_input}), 0) as new_in,
                    COALESCE(SUM(l.output_tokens), 0) as new_out,
                    COALESCE(SUM(l.cache_read_tokens), 0) as new_cr,
                    COALESCE(SUM(l.cache_creation_tokens), 0) as new_cc,
                    COALESCE(SUM(l.total_cost_micros), 0) as new_cost,
                    COALESCE(AVG(l.latency_ms), 0) as new_lat
                FROM proxy_request_logs l
                WHERE l.created_at < ?1 AND {effective_filter}
                GROUP BY d, a, p, m, rm, pm
            ) agg
            LEFT JOIN usage_daily_rollups old
                ON old.date = agg.d AND old.app_type = agg.a
                AND old.provider_id = agg.p AND old.model = agg.m
                AND old.request_model = agg.rm AND old.pricing_model = agg.pm"
        );

        conn.execute(&aggregation_sql, [cutoff])
            .map_err(|e| AppError::Database(format!("Rollup aggregation failed: {e}")))?;

        let deleted = conn
            .execute(
                "DELETE FROM proxy_request_logs WHERE created_at < ?1",
                [cutoff],
            )
            .map_err(|e| AppError::Database(format!("Pruning old logs failed: {e}")))?;

        Ok(deleted as u64)
    }
}

/// Per-run scratch tables of the batched rollup (connection-local TEMP).
///
/// - `rollup_batch`: the current range's per-group aggregates.
/// - `rollup_base`: per group touched in this run, the rollup row's
///   `avg_latency_ms` / `request_count` from before the run, plus the run's
///   running request count and latency sum / count.
///
/// Columns have no declared type, so values keep their storage class.
const ROLLUP_TEMP_TABLES_SQL: &str = "
    DROP TABLE IF EXISTS temp.rollup_batch;
    DROP TABLE IF EXISTS temp.rollup_base;
    CREATE TEMP TABLE rollup_batch (
        d, a, p, m, rm, pm,
        new_req, new_succ, new_in, new_out, new_cr, new_cc, new_cost, lat_sum, lat_n,
        PRIMARY KEY (d, a, p, m, rm, pm)
    );
    CREATE TEMP TABLE rollup_base (
        d, a, p, m, rm, pm,
        base_avg, base_count, run_req, run_lat_sum, run_lat_n,
        PRIMARY KEY (d, a, p, m, rm, pm)
    );";

const ROLLUP_TEMP_TABLES_DROP_SQL: &str = "
    DROP TABLE IF EXISTS temp.rollup_batch;
    DROP TABLE IF EXISTS temp.rollup_base;";

/// First sight of a group in this run: remember its rollup row as it was.
const ROLLUP_CAPTURE_BASE_SQL: &str = "
    INSERT OR IGNORE INTO temp.rollup_base
    SELECT b.d, b.a, b.p, b.m, b.rm, b.pm,
           COALESCE(old.avg_latency_ms, 0), COALESCE(old.request_count, 0), 0, 0, 0
    FROM temp.rollup_batch b
    LEFT JOIN usage_daily_rollups old
       ON old.date = b.d AND old.app_type = b.a
       AND old.provider_id = b.p AND old.model = b.m
       AND old.request_model = b.rm AND old.pricing_model = b.pm";

const ROLLUP_ACCUMULATE_SQL: &str = "
    UPDATE temp.rollup_base AS x
    SET run_req = x.run_req + y.new_req,
        run_lat_sum = x.run_lat_sum + COALESCE(y.lat_sum, 0),
        run_lat_n = x.run_lat_n + y.lat_n
    FROM temp.rollup_batch AS y
    WHERE x.d = y.d AND x.a = y.a AND x.p = y.p AND x.m = y.m
      AND x.rm = y.rm AND x.pm = y.pm";

/// Statements for one batch of [`Database::rollup_and_prune_before`].
struct RollupSql {
    aggregate: String,
    merge: String,
    drop_session_duplicates: String,
}

impl RollupSql {
    fn new() -> Self {
        // request_model 维度保留路由接管的「客户端别名 → 真实模型」映射，
        // pricing_model 维度保留写入时的计价基准（request 计价模式下与 model 分叉）；
        // 明细行的这两列可能为 NULL（历史/手工数据），归一为 ''。
        let effective_filter = effective_usage_log_filter("l");
        let fresh_detail_input = fresh_input_sql("l");
        let fresh_old_input = fresh_input_sql("old");
        let aggregate = format!(
            "INSERT INTO temp.rollup_batch
             SELECT
                date(l.created_at, 'unixepoch', 'localtime'),
                l.app_type, l.provider_id, l.model,
                COALESCE(l.request_model, ''),
                COALESCE(l.pricing_model, ''),
                COUNT(*),
                SUM(CASE WHEN l.status_code >= 200 AND l.status_code < 300 THEN 1 ELSE 0 END),
                COALESCE(SUM({fresh_detail_input}), 0),
                COALESCE(SUM(l.output_tokens), 0),
                COALESCE(SUM(l.cache_read_tokens), 0),
                COALESCE(SUM(l.cache_creation_tokens), 0),
                COALESCE(SUM(l.total_cost_micros), 0),
                SUM(l.latency_ms),
                COUNT(l.latency_ms)
             FROM proxy_request_logs l
             WHERE l.created_at >= ?1 AND l.created_at < ?2 AND {effective_filter}
             GROUP BY 1, 2, 3, 4, 5, 6"
        );
        // The one-shot statement's latency term with the run's cumulative
        // values in place of `AVG(latency_ms)` and `COUNT(*)`. SQLite's AVG
        // over integers is the exact integer sum divided by the count, so
        // `CAST(sum AS REAL) / n` is the same double.
        let merge = format!(
            "INSERT OR REPLACE INTO usage_daily_rollups
                (date, app_type, provider_id, model, request_model, pricing_model,
                 request_count, success_count,
                 input_tokens, output_tokens,
                 cache_read_tokens, cache_creation_tokens,
                 input_token_semantics, total_cost_micros, avg_latency_ms)
             SELECT
                b.d, b.a, b.p, b.m, b.rm, b.pm,
                COALESCE(old.request_count, 0) + b.new_req,
                COALESCE(old.success_count, 0) + b.new_succ,
                COALESCE({fresh_old_input}, 0) + b.new_in,
                COALESCE(old.output_tokens, 0) + b.new_out,
                COALESCE(old.cache_read_tokens, 0) + b.new_cr,
                COALESCE(old.cache_creation_tokens, 0) + b.new_cc,
                {INPUT_TOKEN_SEMANTICS_FRESH},
                COALESCE(old.total_cost_micros, 0) + b.new_cost,
                CASE WHEN base.base_count + base.run_req > 0
                    THEN (base.base_avg * base.base_count
                          + (CASE WHEN base.run_lat_n > 0
                                  THEN CAST(base.run_lat_sum AS REAL) / base.run_lat_n
                                  ELSE 0 END) * base.run_req)
                         / (base.base_count + base.run_req)
                    ELSE 0 END
             FROM temp.rollup_batch b
             JOIN temp.rollup_base base
                ON base.d = b.d AND base.a = b.a AND base.p = b.p AND base.m = b.m
                AND base.rm = b.rm AND base.pm = b.pm
             LEFT JOIN usage_daily_rollups old
                ON old.date = b.d AND old.app_type = b.a
                AND old.provider_id = b.p AND old.model = b.m
                AND old.request_model = b.rm AND old.pricing_model = b.pm"
        );
        // Rows the effective-log filter rejects: session rows that duplicate a
        // proxy row. They are never aggregated, and pruning deletes them anyway.
        let drop_session_duplicates = format!(
            "DELETE FROM proxy_request_logs WHERE rowid IN (
                SELECT l.rowid FROM proxy_request_logs l
                WHERE l.created_at >= ?1 AND l.created_at < ?2
                  AND NOT ({effective_filter}))"
        );
        Self {
            aggregate,
            merge,
            drop_session_duplicates,
        }
    }

    /// Roll up and delete the detail rows in `[lo, hi)`, and delete the
    /// duplicate session rows in `[hi, min(hi + window, cutoff))`. Returns the
    /// number of deleted rows.
    fn run_batch(
        &self,
        conn: &rusqlite::Connection,
        lo: i64,
        hi: i64,
        cutoff: i64,
    ) -> Result<u64, AppError> {
        let fail = |what: &str, e: rusqlite::Error| AppError::Database(format!("{what}: {e}"));
        conn.execute("DELETE FROM temp.rollup_batch", [])
            .map_err(|e| fail("Rollup batch reset failed", e))?;
        conn.execute(&self.aggregate, params![lo, hi])
            .map_err(|e| fail("Rollup aggregation failed", e))?;
        conn.execute(ROLLUP_CAPTURE_BASE_SQL, [])
            .map_err(|e| fail("Rollup aggregation failed", e))?;
        conn.execute(ROLLUP_ACCUMULATE_SQL, [])
            .map_err(|e| fail("Rollup aggregation failed", e))?;
        conn.execute(&self.merge, [])
            .map_err(|e| fail("Rollup aggregation failed", e))?;

        let look_ahead_end = hi
            .saturating_add(SESSION_PROXY_DEDUP_WINDOW_SECONDS)
            .min(cutoff);
        let mut deleted = 0usize;
        if hi < look_ahead_end {
            deleted += conn
                .execute(&self.drop_session_duplicates, params![hi, look_ahead_end])
                .map_err(|e| fail("Pruning duplicate session logs failed", e))?;
        }
        // The aggregate uses the effective-log filter to exclude duplicate
        // session rows; the DELETE prunes every detail row in the range.
        deleted += conn
            .execute(
                "DELETE FROM proxy_request_logs WHERE created_at >= ?1 AND created_at < ?2",
                params![lo, hi],
            )
            .map_err(|e| fail("Pruning old logs failed", e))?;
        Ok(deleted as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::compute_local_midnight_cutoff;
    use crate::database::Database;
    use crate::error::AppError;
    use chrono::{Local, TimeZone};

    fn local_dt(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> chrono::DateTime<Local> {
        match Local.with_ymd_and_hms(year, month, day, hour, minute, second) {
            chrono::LocalResult::Single(dt) => dt,
            chrono::LocalResult::Ambiguous(earliest, _) => earliest,
            chrono::LocalResult::None => panic!("invalid local datetime in test fixture"),
        }
    }

    #[test]
    fn cutoff_is_aligned_to_local_midnight_after_target_day() -> Result<(), AppError> {
        // now = 2026-04-16 14:32:17 local; retain_days = 30
        // target day = 2026-03-17; cutoff should be 2026-03-18 00:00 local.
        let now = local_dt(2026, 4, 16, 14, 32, 17);
        let cutoff_ts = compute_local_midnight_cutoff(now, 30)?;
        let cutoff_dt = Local.timestamp_opt(cutoff_ts, 0).single().unwrap();
        let expected = local_dt(2026, 3, 18, 0, 0, 0);
        assert_eq!(cutoff_dt, expected);
        Ok(())
    }

    #[test]
    fn cutoff_at_local_midnight_now_still_lands_on_midnight() -> Result<(), AppError> {
        // If `now` is itself local midnight, the math should not introduce drift.
        let now = local_dt(2026, 4, 16, 0, 0, 0);
        let cutoff_ts = compute_local_midnight_cutoff(now, 7)?;
        let cutoff_dt = Local.timestamp_opt(cutoff_ts, 0).single().unwrap();
        // (2026-04-16 - 7d) = 2026-04-09; cutoff = 2026-04-10 00:00 local.
        let expected = local_dt(2026, 4, 10, 0, 0, 0);
        assert_eq!(cutoff_dt, expected);
        Ok(())
    }

    #[test]
    fn test_rollup_and_prune() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp();
        let old_ts = now - 40 * 86400; // 40 days ago
        let recent_ts = now - 5 * 86400; // 5 days ago

        {
            let conn = crate::database::lock_conn!(db.conn);
            for i in 0..5 {
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_micros,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, 10000, 100, 200, ?2)",
                    rusqlite::params![format!("old-{i}"), old_ts + i as i64],
                )?;
            }
            for i in 0..3 {
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_micros,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 200, 100, 20000, 150, 200, ?2)",
                    rusqlite::params![format!("recent-{i}"), recent_ts + i as i64],
                )?;
            }
        }

        let deleted = db.rollup_and_prune(30)?;
        assert_eq!(deleted, 5);

        // Verify rollup data
        let conn = crate::database::lock_conn!(db.conn);
        let count: i64 = conn.query_row(
            "SELECT request_count FROM usage_daily_rollups WHERE app_type = 'claude'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(count, 5);

        // Verify recent logs untouched
        let remaining: i64 =
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                row.get(0)
            })?;
        assert_eq!(remaining, 3);
        Ok(())
    }

    #[test]
    fn test_rollup_uses_effective_usage_logs() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp();
        let old_ts = now - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_micros, latency_ms, status_code, created_at, data_source
                ) VALUES (?1, 'openai', 'codex', 'gpt-5.4', 'gpt-5.4', 100, 20, 10, 0, 100000, 100, 200, ?2, 'proxy')",
                rusqlite::params!["codex-proxy-old", old_ts],
            )?;
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_micros, latency_ms, status_code, created_at, data_source
                ) VALUES (?1, '_codex_session', 'codex', 'gpt-5.4', 'gpt-5.4', 100, 20, 10, 0, 100000, 0, 200, ?2, 'codex_session')",
                rusqlite::params!["codex-session-old-dup", old_ts + 60],
            )?;
        }

        let deleted = db.rollup_and_prune(30)?;
        assert_eq!(deleted, 2);

        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn.prepare(
            "SELECT provider_id, request_count, input_tokens, output_tokens, cache_read_tokens
             FROM usage_daily_rollups WHERE app_type = 'codex'",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        assert_eq!(rows.len(), 1);
        let (provider_id, request_count, input_tokens, output_tokens, cache_read_tokens) = &rows[0];
        assert_eq!(provider_id, "openai");
        assert_eq!(*request_count, 1);
        assert_eq!(*input_tokens, 90, "rollup stores normalized fresh input");
        assert_eq!(*output_tokens, 20);
        assert_eq!(*cache_read_tokens, 10);

        let remaining: i64 =
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                row.get(0)
            })?;
        assert_eq!(remaining, 0);

        Ok(())
    }

    #[test]
    fn test_rollup_normalizes_total_cache_semantics_to_fresh() -> Result<(), AppError> {
        let db = Database::memory()?;
        let old_ts = chrono::Utc::now().timestamp() - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    input_token_semantics, total_cost_micros,
                    latency_ms, status_code, created_at
                ) VALUES ('total-semantics-rollup', 'p1', 'codex', 'gpt-5.5',
                          100, 5, 10, 20, 1, 100000, 100, 200, ?1)",
                [old_ts],
            )?;
        }

        assert_eq!(db.rollup_and_prune(30)?, 1);

        let conn = crate::database::lock_conn!(db.conn);
        let row: (i64, i64, i64, i64) = conn.query_row(
            "SELECT input_tokens, cache_read_tokens, cache_creation_tokens,
                    input_token_semantics
             FROM usage_daily_rollups WHERE model = 'gpt-5.5'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        assert_eq!(row, (70, 10, 20, 2));

        Ok(())
    }

    #[test]
    fn test_rollup_preserves_request_model_dimension() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp();
        let old_ts = now - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            // 路由接管行：model 是真实上游模型，request_model 是客户端别名。
            // 同 model 下两个不同别名必须各自成行，prune 后映射关系仍可审计。
            for (i, request_model) in [
                ("a", "claude-sonnet-4-6"),
                ("b", "claude-sonnet-4-6"),
                ("c", "claude-haiku-4-5"),
            ] {
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model, request_model,
                        input_tokens, output_tokens, total_cost_micros,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'kimi-k2', ?2, 100, 50, 10000, 100, 200, ?3)",
                    rusqlite::params![format!("takeover-{i}"), request_model, old_ts],
                )?;
            }
        }

        let deleted = db.rollup_and_prune(30)?;
        assert_eq!(deleted, 3);

        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn.prepare(
            "SELECT request_model, request_count FROM usage_daily_rollups
             WHERE model = 'kimi-k2' ORDER BY request_model",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        assert_eq!(
            rows,
            vec![
                ("claude-haiku-4-5".to_string(), 1),
                ("claude-sonnet-4-6".to_string(), 2),
            ]
        );
        Ok(())
    }

    #[test]
    fn test_rollup_preserves_pricing_model_dimension() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp();
        let old_ts = now - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            // request 计价模式下 pricing_model 与 model 分叉，必须各自成行
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, total_cost_micros,
                    latency_ms, status_code, created_at
                ) VALUES ('pm-a', 'p1', 'claude', 'kimi-k2', 'claude-sonnet-4-6', 'kimi-k2',
                          100, 50, 10000, 100, 200, ?1)",
                rusqlite::params![old_ts],
            )?;
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, total_cost_micros,
                    latency_ms, status_code, created_at
                ) VALUES ('pm-b', 'p1', 'claude', 'kimi-k2', 'claude-sonnet-4-6', 'claude-sonnet-4-6',
                          100, 50, 300000, 100, 200, ?1)",
                rusqlite::params![old_ts],
            )?;
        }

        let deleted = db.rollup_and_prune(30)?;
        assert_eq!(deleted, 2);

        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn.prepare(
            "SELECT pricing_model, total_cost_micros FROM usage_daily_rollups
             WHERE model = 'kimi-k2' ORDER BY pricing_model",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "claude-sonnet-4-6");
        assert_eq!(rows[1].0, "kimi-k2");
        // REF-07: the rolled-up micro-USD sums stay exact per pricing basis.
        assert_eq!(rows[0].1, 300_000);
        assert_eq!(rows[1].1, 10_000);
        Ok(())
    }

    #[test]
    fn test_rollup_backfills_costs_before_pruning() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp();
        let old_ts = now - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            // >30 天的 0 成本行：pricing_model（gpt-5.5）在 seed 定价表中有价。
            // 剪枝是不可逆的，rollup 必须先回填再汇总，否则按 0 永久入账。
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, total_cost_micros,
                    latency_ms, status_code, created_at
                ) VALUES ('prune-backfill', 'p1', 'codex', 'gpt-5.5', 'gpt-5.5', 'gpt-5.5',
                          1000000, 0, 0, 100, 200, ?1)",
                rusqlite::params![old_ts],
            )?;
        }

        let deleted = db.rollup_and_prune(30)?;
        assert_eq!(deleted, 1);

        let conn = crate::database::lock_conn!(db.conn);
        let total_cost: f64 = conn.query_row(
            "SELECT (total_cost_micros / 1000000.0) FROM usage_daily_rollups
             WHERE model = 'gpt-5.5'",
            [],
            |row| row.get(0),
        )?;
        // gpt-5.5 input $5/M × 1M tokens，回填后再汇总
        assert!(
            (total_cost - 5.0).abs() < 1e-6,
            "expected backfilled cost 5.0, got {total_cost}"
        );
        Ok(())
    }

    #[test]
    fn test_rollup_noop_when_no_old_data() -> Result<(), AppError> {
        let db = Database::memory()?;
        assert_eq!(db.rollup_and_prune(30)?, 0);
        Ok(())
    }

    #[test]
    fn test_rollup_merges_with_existing() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp();
        let old_ts = now - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            let date_str = Local
                .timestamp_opt(old_ts, 0)
                .single()
                .expect("old timestamp should be a valid local datetime")
                .format("%Y-%m-%d")
                .to_string();
            conn.execute(
                "INSERT INTO usage_daily_rollups
                    (date, app_type, provider_id, model, request_count, success_count,
                     input_tokens, output_tokens, total_cost_micros, avg_latency_ms)
                 VALUES (?1, 'claude', 'p1', 'claude-3', 10, 10, 1000, 500, 100000, 100)",
                [&date_str],
            )?;
            for i in 0..3 {
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_micros,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, 10000, 200, 200, ?2)",
                    rusqlite::params![format!("merge-{i}"), old_ts + i as i64],
                )?;
            }
        }

        let deleted = db.rollup_and_prune(30)?;
        assert_eq!(deleted, 3);

        let conn = crate::database::lock_conn!(db.conn);
        let (count, input): (i64, i64) = conn.query_row(
            "SELECT request_count, input_tokens FROM usage_daily_rollups
             WHERE app_type = 'claude' AND provider_id = 'p1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(count, 13, "10 existing + 3 new");
        assert_eq!(input, 1300, "1000 existing + 300 new");
        Ok(())
    }
}
