//! Usage rollup DAO
//!
//! Aggregates proxy_request_logs into daily rollups and prunes old detail rows.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::sql_helpers::{fresh_input_sql, INPUT_TOKEN_SEMANTICS_FRESH};
use crate::services::usage_stats::{
    effective_usage_log_filter, session_duplicate_of_proxy_filter,
    SESSION_PROXY_DEDUP_WINDOW_SECONDS,
};
use chrono::{Duration, Local};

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
    let local_dt = crate::services::usage_stats::local_day_start(&now.timezone(), next_day)
        .ok_or_else(|| AppError::Database("rollup cutoff fell into DST gap".to_string()))?;

    Ok(local_dt.timestamp())
}

impl Database {
    /// Aggregate proxy_request_logs older than `retain_days` into usage_daily_rollups,
    /// then delete the aggregated detail rows.
    /// Returns the number of deleted detail rows.
    pub fn rollup_and_prune(&self, retain_days: i64) -> Result<u64, AppError> {
        self.rollup_and_prune_at(Local::now(), retain_days)
    }

    /// [`Self::rollup_and_prune`] with an injectable clock (tests).
    pub(crate) fn rollup_and_prune_at(
        &self,
        now: chrono::DateTime<Local>,
        retain_days: i64,
    ) -> Result<u64, AppError> {
        let cutoff = compute_local_midnight_cutoff(now, retain_days)?;
        let conn = lock_conn!(self.conn);

        // Check if there are any rows to process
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

        // 剪枝是不可逆的：明细一旦汇总删除，0 成本行就永远失去按 pricing_model
        // 补价重算的机会（启动序列里 seed 定价先于 rollup、但启动回填在 rollup
        // 之后；周期任务同理）。所以剪枝前先尽力回填一次。失败仅告警不阻断——
        // 否则一行损坏的定价数据会永久卡死日志清理。
        // 注意必须在 SAVEPOINT 之外调用：回填内部自己开顶层事务。
        if let Err(e) = Self::backfill_missing_usage_costs_on_conn(&conn, None) {
            log::warn!("Pre-prune cost backfill failed, pruning anyway: {e}");
        }

        // Use a savepoint for atomicity
        conn.execute("SAVEPOINT rollup_prune;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;

        let result = Self::do_rollup_and_prune(&conn, cutoff);

        match result {
            Ok(deleted) => {
                conn.execute("RELEASE rollup_prune;", [])
                    .map_err(|e| AppError::Database(e.to_string()))?;
                if deleted > 0 {
                    log::info!(
                        "Rolled up and pruned {deleted} proxy_request_logs (retain={retain_days}d)"
                    );
                    // 归档触发了表结构变化，前端 30 天前的统计可能跟着变，
                    // 通知一次让 UsageDashboard 重拉数据
                    crate::usage_events::notify_log_recorded();
                }
                Ok(deleted)
            }
            Err(e) => {
                conn.execute("ROLLBACK TO rollup_prune;", []).ok();
                conn.execute("RELEASE rollup_prune;", []).ok();
                Err(e)
            }
        }
    }

    fn do_rollup_and_prune(conn: &rusqlite::Connection, cutoff: i64) -> Result<u64, AppError> {
        // Aggregate old logs, merging with any pre-existing rollup rows via LEFT JOIN.
        let effective_filter = effective_usage_log_filter("l");
        let fresh_detail_input = fresh_input_sql("l");
        let fresh_old_input = fresh_input_sql("old");
        // request_model 维度保留路由接管的「客户端别名 → 真实模型」映射，
        // pricing_model 维度保留写入时的计价基准（request 计价模式下与 model 分叉）；
        // 明细行的这两列可能为 NULL（历史/手工数据），归一为 ''。
        let aggregation_sql = format!(
            "INSERT OR REPLACE INTO usage_daily_rollups
                (date, app_type, provider_id, model, request_model, pricing_model,
                 request_count, success_count,
                 input_tokens, output_tokens,
                 cache_read_tokens, cache_creation_tokens,
                 input_token_semantics, total_cost_usd, avg_latency_ms)
            SELECT
                d, a, p, m, rm, pm,
                COALESCE(old.request_count, 0) + new_req,
                COALESCE(old.success_count, 0) + new_succ,
                COALESCE({fresh_old_input}, 0) + new_in,
                COALESCE(old.output_tokens, 0) + new_out,
                COALESCE(old.cache_read_tokens, 0) + new_cr,
                COALESCE(old.cache_creation_tokens, 0) + new_cc,
                {INPUT_TOKEN_SEMANTICS_FRESH},
                CAST(COALESCE(CAST(old.total_cost_usd AS REAL), 0) + new_cost AS TEXT),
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
                    COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) as new_cost,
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

        // A retained session row whose proxy twin is about to be pruned would
        // become "effective" once the twin is gone and be counted a second time
        // (it straddles the cutoff, CCS-193). It is a duplicate now, so drop it
        // together with its twin.
        let straddling_duplicate =
            session_duplicate_of_proxy_filter("l", Some("proxy_dedup.created_at < ?1"));
        conn.execute(
            &format!(
                "DELETE FROM proxy_request_logs WHERE rowid IN (
                    SELECT l.rowid FROM proxy_request_logs l
                    WHERE l.created_at >= ?1
                      AND l.created_at <= ?1 + {SESSION_PROXY_DEDUP_WINDOW_SECONDS}
                      AND {straddling_duplicate}
                )"
            ),
            [cutoff],
        )
        .map_err(|e| AppError::Database(format!("Pruning straddling duplicates failed: {e}")))?;

        // INSERT uses the effective-log filter to exclude duplicate session rows.
        // DELETE intentionally prunes all old details so those duplicates are discarded.
        let deleted = conn
            .execute(
                "DELETE FROM proxy_request_logs WHERE created_at < ?1",
                [cutoff],
            )
            .map_err(|e| AppError::Database(format!("Pruning old logs failed: {e}")))?;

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

    /// Fixed clock for rollup tests: mid-July avoids DST transitions in every
    /// zone, so the tests behave the same whatever the host timezone is.
    fn fixed_now() -> chrono::DateTime<Local> {
        local_dt(2026, 7, 15, 12, 0, 0)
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
        let now = fixed_now().timestamp();
        let old_ts = now - 40 * 86400; // 40 days ago
        let recent_ts = now - 5 * 86400; // 5 days ago

        {
            let conn = crate::database::lock_conn!(db.conn);
            for i in 0..5 {
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, '0.01', 100, 200, ?2)",
                    rusqlite::params![format!("old-{i}"), old_ts + i as i64],
                )?;
            }
            for i in 0..3 {
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 200, 100, '0.02', 150, 200, ?2)",
                    rusqlite::params![format!("recent-{i}"), recent_ts + i as i64],
                )?;
            }
        }

        let deleted = db.rollup_and_prune_at(fixed_now(), 30)?;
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
        let now = fixed_now().timestamp();
        let old_ts = now - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (?1, 'openai', 'codex', 'gpt-5.4', 'gpt-5.4', 100, 20, 10, 0, '0.10', 100, 200, ?2, 'proxy')",
                rusqlite::params!["codex-proxy-old", old_ts],
            )?;
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (?1, '_codex_session', 'codex', 'gpt-5.4', 'gpt-5.4', 100, 20, 10, 0, '0.10', 0, 200, ?2, 'codex_session')",
                rusqlite::params!["codex-session-old-dup", old_ts + 60],
            )?;
        }

        let deleted = db.rollup_and_prune_at(fixed_now(), 30)?;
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
        let old_ts = fixed_now().timestamp() - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    input_token_semantics, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES ('total-semantics-rollup', 'p1', 'codex', 'gpt-5.5',
                          100, 5, 10, 20, 1, '0.10', 100, 200, ?1)",
                [old_ts],
            )?;
        }

        assert_eq!(db.rollup_and_prune_at(fixed_now(), 30)?, 1);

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
        let now = fixed_now().timestamp();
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
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'kimi-k2', ?2, 100, 50, '0.01', 100, 200, ?3)",
                    rusqlite::params![format!("takeover-{i}"), request_model, old_ts],
                )?;
            }
        }

        let deleted = db.rollup_and_prune_at(fixed_now(), 30)?;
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
        let now = fixed_now().timestamp();
        let old_ts = now - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            // request 计价模式下 pricing_model 与 model 分叉，必须各自成行
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES ('pm-a', 'p1', 'claude', 'kimi-k2', 'claude-sonnet-4-6', 'kimi-k2',
                          100, 50, '0.01', 100, 200, ?1)",
                rusqlite::params![old_ts],
            )?;
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES ('pm-b', 'p1', 'claude', 'kimi-k2', 'claude-sonnet-4-6', 'claude-sonnet-4-6',
                          100, 50, '0.30', 100, 200, ?1)",
                rusqlite::params![old_ts],
            )?;
        }

        let deleted = db.rollup_and_prune_at(fixed_now(), 30)?;
        assert_eq!(deleted, 2);

        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn.prepare(
            "SELECT pricing_model, total_cost_usd FROM usage_daily_rollups
             WHERE model = 'kimi-k2' ORDER BY pricing_model",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "claude-sonnet-4-6");
        assert_eq!(rows[1].0, "kimi-k2");
        Ok(())
    }

    #[test]
    fn test_rollup_backfills_costs_before_pruning() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = fixed_now().timestamp();
        let old_ts = now - 40 * 86400;

        {
            let conn = crate::database::lock_conn!(db.conn);
            // >30 天的 0 成本行：pricing_model（gpt-5.5）在 seed 定价表中有价。
            // 剪枝是不可逆的，rollup 必须先回填再汇总，否则按 0 永久入账。
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES ('prune-backfill', 'p1', 'codex', 'gpt-5.5', 'gpt-5.5', 'gpt-5.5',
                          1000000, 0, '0', 100, 200, ?1)",
                rusqlite::params![old_ts],
            )?;
        }

        let deleted = db.rollup_and_prune_at(fixed_now(), 30)?;
        assert_eq!(deleted, 1);

        let conn = crate::database::lock_conn!(db.conn);
        let total_cost: f64 = conn.query_row(
            "SELECT CAST(total_cost_usd AS REAL) FROM usage_daily_rollups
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
        assert_eq!(db.rollup_and_prune_at(fixed_now(), 30)?, 0);
        Ok(())
    }

    #[test]
    fn test_rollup_merges_with_existing() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = fixed_now().timestamp();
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
                     input_tokens, output_tokens, total_cost_usd, avg_latency_ms)
                 VALUES (?1, 'claude', 'p1', 'claude-3', 10, 10, 1000, 500, '0.10', 100)",
                [&date_str],
            )?;
            for i in 0..3 {
                conn.execute(
                    "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at
                    ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, '0.01', 200, 200, ?2)",
                    rusqlite::params![format!("merge-{i}"), old_ts + i as i64],
                )?;
            }
        }

        let deleted = db.rollup_and_prune_at(fixed_now(), 30)?;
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

    // ---- CCS-193: dashboard aggregates are invariant under rollup_and_prune ----

    struct Row<'a> {
        id: String,
        app: &'a str,
        provider: &'a str,
        model: &'a str,
        request_model: Option<&'a str>,
        pricing_model: Option<&'a str>,
        tokens: (i64, i64, i64, i64),
        semantics: i64,
        cost: &'a str,
        latency: i64,
        status: i64,
        at: i64,
        source: Option<&'a str>,
    }

    fn row<'a>(id: &str, app: &'a str, at: i64) -> Row<'a> {
        Row {
            id: id.to_string(),
            app,
            provider: "p1",
            model: "m1",
            request_model: None,
            pricing_model: None,
            tokens: (1000, 200, 300, 50),
            semantics: crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_FRESH,
            cost: "0.0125",
            latency: 120,
            status: 200,
            at,
            source: Some("proxy"),
        }
    }

    fn insert(db: &Database, rows: &[Row]) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        for r in rows {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    input_token_semantics, total_cost_usd, latency_ms, status_code,
                    created_at, data_source
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                rusqlite::params![
                    r.id,
                    r.provider,
                    r.app,
                    r.model,
                    r.request_model,
                    r.pricing_model,
                    r.tokens.0,
                    r.tokens.1,
                    r.tokens.2,
                    r.tokens.3,
                    r.semantics,
                    r.cost,
                    r.latency,
                    r.status,
                    r.at,
                    r.source,
                ],
            )?;
        }
        Ok(())
    }

    fn cutoff() -> i64 {
        compute_local_midnight_cutoff(fixed_now(), 30).expect("cutoff")
    }

    /// The five dashboard queries over `[start, end]`, as JSON.
    fn dashboard(db: &Database, start: i64, end: i64) -> Result<serde_json::Value, AppError> {
        let (s, e) = (Some(start), Some(end));
        Ok(serde_json::json!({
            "summary": db.get_usage_summary(s, e, None, None, None)?,
            "summaryByApp": db.get_usage_summary_by_app(s, e, None, None)?,
            "dailyTrends": db.get_daily_trends(s, e, None, None, None)?,
            "providerStats": db.get_provider_stats(s, e, None, None, None)?,
            "modelStats": db.get_model_stats(s, e, None, None, None)?,
            "claudeSummary": db.get_usage_summary(s, e, Some("claude"), None, None)?,
        }))
    }

    /// Equal JSON, except that numbers (and numeric strings such as costs)
    /// may differ by 1e-6; integers that are token counts compare exactly
    /// because they are equal as f64 well below 2^53.
    fn assert_close(before: &serde_json::Value, after: &serde_json::Value, path: &str) {
        use serde_json::Value;
        let as_f64 = |v: &Value| match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.parse::<f64>().ok(),
            _ => None,
        };
        match (before, after) {
            (Value::Object(a), Value::Object(b)) => {
                let keys_a: Vec<_> = a.keys().collect();
                let keys_b: Vec<_> = b.keys().collect();
                assert_eq!(keys_a, keys_b, "{path}");
                for (k, v) in a {
                    assert_close(v, &b[k], &format!("{path}.{k}"));
                }
            }
            (Value::Array(a), Value::Array(b)) => {
                assert_eq!(a.len(), b.len(), "{path}: {before} vs {after}");
                for (i, (x, y)) in a.iter().zip(b).enumerate() {
                    assert_close(x, y, &format!("{path}[{i}]"));
                }
            }
            (x, y) => match (as_f64(x), as_f64(y)) {
                (Some(p), Some(q)) => assert!((p - q).abs() <= 1e-6, "{path}: {x} vs {y}"),
                _ => assert_eq!(x, y, "{path}"),
            },
        }
    }

    fn local_midnight_days_from(ts: i64, days: i64) -> i64 {
        let date = Local.timestamp_opt(ts, 0).single().unwrap().date_naive()
            + chrono::Duration::days(days);
        crate::services::usage_stats::local_day_start(&Local, date)
            .unwrap()
            .timestamp()
    }

    #[test]
    fn rollup_keeps_every_dashboard_aggregate_for_mixed_fixture() -> Result<(), AppError> {
        use crate::services::sql_helpers::{
            INPUT_TOKEN_SEMANTICS_FRESH, INPUT_TOKEN_SEMANTICS_LEGACY, INPUT_TOKEN_SEMANTICS_TOTAL,
        };
        let db = Database::memory()?;
        let c = cutoff();
        let day = 86_400;
        let mut rows = Vec::new();
        // Days cutoff-1 (rolled up) and cutoff, cutoff+1 (kept), plus an older day.
        for (offset, tag) in [
            (-day - 3600, "old2"),
            (-3600, "old"),
            (3600, "new"),
            (day + 3600, "new2"),
        ] {
            let at = c + offset;
            let id = |s: &str| format!("{tag}-{s}");
            let ids: Vec<String> = [
                "claude",
                "desktop",
                "codex-total",
                "codex-legacy",
                "gemini",
                "grok",
                "err",
                "alias",
                "pricing",
            ]
            .iter()
            .map(|s| id(s))
            .collect();
            rows.push(row(&ids[0], "claude", at));
            rows.push(Row {
                model: "claude-sonnet",
                ..row(&ids[1], "claude-desktop", at + 10)
            });
            rows.push(Row {
                semantics: INPUT_TOKEN_SEMANTICS_TOTAL,
                model: "gpt-5",
                tokens: (5000, 400, 1200, 0),
                cost: "0.0333",
                ..row(&ids[2], "codex", at + 20)
            });
            rows.push(Row {
                semantics: INPUT_TOKEN_SEMANTICS_LEGACY,
                model: "gpt-5",
                tokens: (4000, 100, 900, 0),
                cost: "0.021",
                ..row(&ids[3], "codex", at + 30)
            });
            rows.push(Row {
                provider: "g1",
                model: "gemini-2.5-pro",
                semantics: INPUT_TOKEN_SEMANTICS_FRESH,
                ..row(&ids[4], "gemini", at + 40)
            });
            rows.push(Row {
                provider: "x1",
                model: "grok-4",
                ..row(&ids[5], "grokbuild", at + 50)
            });
            rows.push(Row {
                status: 500,
                tokens: (0, 0, 0, 0),
                cost: "0",
                latency: 900,
                ..row(&ids[6], "claude", at + 60)
            });
            rows.push(Row {
                model: "claude-opus",
                request_model: Some("my-alias"),
                ..row(&ids[7], "claude", at + 70)
            });
            rows.push(Row {
                model: "claude-opus",
                pricing_model: Some("claude-sonnet"),
                cost: "0.0042",
                ..row(&ids[8], "claude", at + 80)
            });
        }
        // Session duplicates on both sides of the cutoff, inside one day each.
        let dup = |id: &str, of: &str, at: i64, source| {
            let base = rows.iter().find(|r| r.id == of).unwrap();
            Row {
                provider: "_session",
                at,
                source: Some(source),
                latency: 0,
                ..row(id, base.app, base.at)
            }
        };
        let dups = [
            Row {
                model: "m1",
                ..dup("old-dup-claude", "old-claude", c - 3600 + 30, "session_log")
            },
            Row {
                model: "gpt-5",
                semantics: INPUT_TOKEN_SEMANTICS_TOTAL,
                tokens: (5000, 400, 1200, 0),
                cost: "0.0333",
                ..dup(
                    "new-dup-codex",
                    "new-codex-total",
                    c + 3600 + 40,
                    "codex_session",
                )
            },
        ];
        // An unduplicated session row on each side is effective and counted.
        let lone = [
            Row {
                source: Some("gemini_session"),
                provider: "_gemini",
                tokens: (77, 7, 0, 0),
                ..row("old-lone", "gemini", c - 7200)
            },
            Row {
                source: Some("session_log"),
                provider: "_session",
                tokens: (88, 8, 0, 0),
                ..row("new-lone", "claude", c + 7200)
            },
        ];
        insert(&db, &rows)?;
        insert(&db, &dups)?;
        insert(&db, &lone)?;

        let start = local_midnight_days_from(c, -3);
        let end = local_midnight_days_from(c, 3) - 1;
        let before = dashboard(&db, start, end)?;
        let deleted = db.rollup_and_prune_at(fixed_now(), 30)?;
        assert_eq!(
            deleted,
            2 * 9 + 1 + 1,
            "old detail rows and their duplicate pruned"
        );
        let after = dashboard(&db, start, end)?;
        assert_close(&before, &after, "dashboard");

        // Sanity: the fixture really spans rolled-up and detail days.
        assert!(
            before["dailyTrends"].as_array().unwrap().len() >= 4,
            "{}",
            before["dailyTrends"]
        );
        Ok(())
    }

    #[test]
    fn duplicate_pair_straddling_the_cutoff_is_counted_once() -> Result<(), AppError> {
        let db = Database::memory()?;
        let c = cutoff();
        insert(
            &db,
            &[
                row("proxy", "claude", c - 10),
                Row {
                    provider: "_session",
                    source: Some("session_log"),
                    latency: 0,
                    ..row("session-dup", "claude", c + 5)
                },
                // A kept row far from the cutoff keeps later ranges non-empty.
                row("later", "claude", c + 3 * 86_400),
            ],
        )?;
        let start = local_midnight_days_from(c, -3);
        let end = local_midnight_days_from(c, 5) - 1;
        let totals = |db: &Database| -> Result<(u64, u64), AppError> {
            let s = db.get_usage_summary(Some(start), Some(end), None, None, None)?;
            Ok((s.total_requests, s.total_input_tokens))
        };

        let before = totals(&db)?;
        assert_eq!(before, (2, 2000));
        db.rollup_and_prune_at(fixed_now(), 30)?;
        assert_eq!(totals(&db)?, before, "after the first rollup");
        let a_day_later = fixed_now() + chrono::Duration::days(1);
        db.rollup_and_prune_at(a_day_later, 30)?;
        assert_eq!(totals(&db)?, before, "after a second rollup a day later");
        let session_rows: i64 = {
            let conn = crate::database::lock_conn!(db.conn);
            conn.query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = 'session-dup'",
                [],
                |r| r.get(0),
            )?
        };
        assert_eq!(
            session_rows, 0,
            "the straddling duplicate is pruned with its twin"
        );
        Ok(())
    }
}
