//! Database maintenance in bounded batches (FIX-11 follow-up).
//!
//! Maintenance deletes stream-check logs older than 7 days, rolls usage
//! details older than 30 days up into `usage_daily_rollups` and prunes them,
//! then returns the freed pages to the file system. On a database with a long
//! backlog that used to be three statements under one writer lock, held for
//! tens of seconds while proxy usage logging and UI writes waited (and the
//! usage-log writer, which has its own connection and a 5 s busy timeout,
//! gave up).
//!
//! Every step now works in batches of about [`BATCH_ROWS`] rows, each in its
//! own short transaction, and both the connection mutex and SQLite's write
//! lock are released between batches (with a short pause so a waiting writer
//! gets in). The results are the same as before; see
//! [`Database::rollup_and_prune_before`] for how the rollup keeps them so.
//!
//! VACUUM: a full `VACUUM` rewrites the whole file under an exclusive lock,
//! which is the opposite of what this change is for, so it is not used.
//! Databases already use `auto_vacuum = INCREMENTAL` (set at creation, or
//! once by `ensure_incremental_auto_vacuum`). The former
//! `execute_batch("PRAGMA incremental_vacuum;")` was meant to free every
//! free page at once, but the pragma frees one page per step of the
//! statement and `execute_batch` steps it once, so it freed a single page
//! per run. It is now `PRAGMA incremental_vacuum(N)` stepped to completion,
//! in transactions of [`VACUUM_PAGES_PER_STEP`] pages. It is kept rather than
//! dropped because a pruned backlog is most of the file (about 80 % of the
//! benchmark database), and without it the file never shrinks.

use super::{lock_conn, Database};
use crate::error::AppError;
use std::time::{Duration, Instant};

/// Rows per batch (per transaction) for pruning, rollups and the backfill.
pub(crate) const BATCH_ROWS: usize = 2_000;
/// Free pages returned per `PRAGMA incremental_vacuum(N)` step.
pub(crate) const VACUUM_PAGES_PER_STEP: i64 = 2_048;
/// Pause between batches, so a writer waiting on the mutex or on SQLite's
/// write lock gets in before the next batch (std's mutex is not fair).
const BATCH_PAUSE: Duration = Duration::from_millis(1);

const STREAM_CHECK_RETAIN_DAYS: i64 = 7;
const USAGE_DETAIL_RETAIN_DAYS: i64 = 30;

/// How long the batches of a maintenance run held the writer.
#[derive(Debug, Default, Clone)]
pub(crate) struct BatchStats {
    pub(crate) batches: u64,
    pub(crate) longest_hold: Duration,
    /// The step the longest hold happened in.
    pub(crate) longest_step: &'static str,
    pub(crate) total_hold: Duration,
    /// Per step: batches, total hold, longest hold.
    pub(crate) per_step: std::collections::BTreeMap<&'static str, (u64, Duration, Duration)>,
}

impl BatchStats {
    pub(crate) fn record(&mut self, step: &'static str, held: Duration) {
        self.batches += 1;
        self.total_hold += held;
        let entry = self.per_step.entry(step).or_default();
        entry.0 += 1;
        entry.1 += held;
        entry.2 = entry.2.max(held);
        if held > self.longest_hold {
            self.longest_hold = held;
            self.longest_step = step;
        }
    }

    /// Between two batches, with the mutex released: pause so a writer
    /// waiting on the mutex or on SQLite's write lock gets in (std's mutex is
    /// not fair).
    pub(crate) fn pause(&mut self) {
        std::thread::sleep(BATCH_PAUSE);
    }
}

/// Run `PRAGMA incremental_vacuum(pages)` (all free pages for `None`) to
/// completion.
fn incremental_vacuum(conn: &rusqlite::Connection, pages: Option<i64>) -> Result<(), AppError> {
    let sql = match pages {
        Some(n) => format!("PRAGMA incremental_vacuum({n});"),
        None => "PRAGMA incremental_vacuum;".to_string(),
    };
    let run = || -> rusqlite::Result<()> {
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([])?;
        while rows.next()?.is_some() {}
        Ok(())
    };
    run().map_err(|e| AppError::Database(e.to_string()))
}

/// What one maintenance run did.
#[derive(Debug, Default)]
pub(crate) struct MaintenanceReport {
    pub(crate) stream_logs_deleted: u64,
    pub(crate) usage_rows_pruned: u64,
    pub(crate) vacuum_pages_freed: u64,
    pub(crate) stats: BatchStats,
}

impl Database {
    /// One maintenance run: stream-log cleanup, usage rollup + prune, then
    /// incremental vacuum, all in batches. Errors are logged, not returned,
    /// so one failing step does not stop the others.
    pub(crate) fn run_maintenance_batched(
        &self,
        batch_rows: usize,
        vacuum_pages_per_step: i64,
    ) -> MaintenanceReport {
        let mut report = MaintenanceReport::default();
        let stream_cutoff = chrono::Utc::now().timestamp() - STREAM_CHECK_RETAIN_DAYS * 86400;
        match self.delete_stream_check_logs_before(stream_cutoff, batch_rows, &mut report.stats) {
            Ok(n) => report.stream_logs_deleted = n,
            Err(e) => log::warn!("stream_check_logs cleanup failed: {e}"),
        }
        let rollup = super::dao::usage_rollup_cutoff(USAGE_DETAIL_RETAIN_DAYS)
            .and_then(|cutoff| self.rollup_and_prune_before(cutoff, batch_rows, &mut report.stats));
        match rollup {
            Ok(n) => report.usage_rows_pruned = n,
            Err(e) => log::warn!("rollup_and_prune failed: {e}"),
        }
        match self.incremental_vacuum_in_steps(vacuum_pages_per_step, &mut report.stats) {
            Ok(n) => report.vacuum_pages_freed = n,
            Err(e) => log::warn!("incremental vacuum failed: {e}"),
        }
        report
    }

    /// Delete `stream_check_logs` rows with `tested_at < cutoff`, at most
    /// `batch_rows` per transaction.
    pub(crate) fn delete_stream_check_logs_before(
        &self,
        cutoff: i64,
        batch_rows: usize,
        stats: &mut BatchStats,
    ) -> Result<u64, AppError> {
        let mut deleted = 0u64;
        loop {
            let held = Instant::now();
            let n = {
                let conn = lock_conn!(self.conn);
                conn.execute(
                    "DELETE FROM stream_check_logs WHERE rowid IN (
                        SELECT rowid FROM stream_check_logs WHERE tested_at < ?1 LIMIT ?2)",
                    rusqlite::params![cutoff, batch_rows.max(1) as i64],
                )
                .map_err(|e| AppError::Database(e.to_string()))?
            };
            stats.record("stream cleanup", held.elapsed());
            deleted += n as u64;
            if n == 0 {
                return Ok(deleted);
            }
            stats.pause();
        }
    }

    /// Return free pages to the file system, `pages_per_step` pages per
    /// transaction, until the free list is empty. A no-op unless the database
    /// uses `auto_vacuum = INCREMENTAL`. Returns the number of pages freed.
    pub(crate) fn incremental_vacuum_in_steps(
        &self,
        pages_per_step: i64,
        stats: &mut BatchStats,
    ) -> Result<u64, AppError> {
        let freelist = |conn: &rusqlite::Connection| -> Result<i64, AppError> {
            conn.query_row("PRAGMA freelist_count;", [], |row| row.get(0))
                .map_err(|e| AppError::Database(e.to_string()))
        };
        let mut freed = 0u64;
        loop {
            let held = Instant::now();
            let progressed = {
                let conn = lock_conn!(self.conn);
                if Self::get_auto_vacuum_mode(&conn)? != 2 {
                    return Ok(freed);
                }
                let before = freelist(&conn)?;
                if before == 0 {
                    stats.record("vacuum", held.elapsed());
                    return Ok(freed);
                }
                // The pragma frees one page per step of the statement, so it
                // must be stepped to completion (`execute_batch` steps once).
                incremental_vacuum(&conn, Some(pages_per_step.max(1)))?;
                let after = freelist(&conn)?;
                freed += before.saturating_sub(after).max(0) as u64;
                after < before
            };
            stats.record("vacuum", held.elapsed());
            if !progressed {
                return Ok(freed);
            }
            stats.pause();
        }
    }

    /// The maintenance as it ran before this change (one statement per step,
    /// each under one lock), for the benchmark. Returns how long each of the
    /// three steps held the writer.
    #[cfg(test)]
    pub(crate) fn periodic_maintenance_one_shot(&self) -> [Duration; 3] {
        let t = Instant::now();
        let stream_cutoff = chrono::Utc::now().timestamp() - STREAM_CHECK_RETAIN_DAYS * 86400;
        let mut reclaimed = {
            let conn = self.conn.lock().expect("lock");
            conn.execute(
                "DELETE FROM stream_check_logs WHERE tested_at < ?1",
                [stream_cutoff],
            )
            .expect("stream cleanup") as u64
        };
        let stream = t.elapsed();
        let t = Instant::now();
        let cutoff = super::dao::usage_rollup_cutoff(USAGE_DETAIL_RETAIN_DAYS).expect("cutoff");
        reclaimed += self
            .rollup_and_prune_one_shot_before(cutoff)
            .expect("one-shot rollup");
        let rollup = t.elapsed();
        let t = Instant::now();
        if reclaimed > 0 {
            let conn = self.conn.lock().expect("lock");
            conn.execute_batch("PRAGMA incremental_vacuum;")
                .expect("incremental vacuum");
        }
        [stream, rollup, t.elapsed()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    /// Deterministic pseudo-random numbers (no external RNG in tests).
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self, bound: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % bound.max(1)
        }
    }

    fn cutoff() -> i64 {
        crate::database::dao::usage_rollup_cutoff(USAGE_DETAIL_RETAIN_DAYS).unwrap()
    }

    /// "Now" for seeded stream-check logs.
    fn stream_now(cutoff: i64) -> i64 {
        cutoff + USAGE_DETAIL_RETAIN_DAYS * 86400
    }

    /// A database with a backlog that exercises everything the rollup cares
    /// about: session rows duplicating proxy rows within the dedup window
    /// (also across batch and day boundaries), many rows on one second,
    /// NULL request / pricing models, every input-token semantics, zero-cost
    /// rows for the backfill, pre-existing rollup rows (integral and
    /// fractional averages), rows after the cutoff and stream-check logs.
    fn seeded(cutoff: i64) -> Database {
        let db = Database::memory().expect("memory db");
        let conn = db.conn.lock().unwrap();
        let mut rng = Lcg(0x5eed);
        let apps = ["claude", "codex", "gemini"];
        let providers = ["p1", "p2", "_codex_session"];
        let models = ["claude-sonnet-4-5", "gpt-5.5", "unknown", "kimi-k2"];
        let start = cutoff - 12 * 86400;
        let span = 15 * 86400; // three days past the cutoff
        let mut insert = conn
            .prepare(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                 request_model, pricing_model, input_tokens, output_tokens, cache_read_tokens,
                 cache_creation_tokens, input_token_semantics, total_cost_micros, latency_ms,
                 status_code, created_at, data_source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            )
            .unwrap();
        let mut n = 0u64;
        let mut add = |rng: &mut Lcg, ts: i64, source: &str, proto: Option<[i64; 4]>| {
            n += 1;
            let tokens = proto.unwrap_or([
                rng.next(5000) as i64,
                rng.next(800) as i64,
                rng.next(3000) as i64,
                if rng.next(3) == 0 {
                    0
                } else {
                    rng.next(500) as i64
                },
            ]);
            let model = models[(tokens[1] % 4) as usize];
            let request_model = match rng.next(3) {
                0 => None,
                1 => Some(model),
                _ => Some("alias-model"),
            };
            let pricing_model = match rng.next(3) {
                0 => None,
                1 => Some(""),
                _ => Some(model),
            };
            let cost = if rng.next(4) == 0 {
                0
            } else {
                rng.next(90_000) as i64
            };
            insert
                .execute(params![
                    format!("r{n:06}"),
                    providers[rng.next(3) as usize],
                    // Session copies keep the app type, or they never match.
                    apps[(tokens[0] % 3) as usize],
                    model,
                    request_model,
                    pricing_model,
                    tokens[0],
                    tokens[1],
                    tokens[2],
                    tokens[3],
                    rng.next(3) as i64,
                    cost,
                    rng.next(9000) as i64,
                    if rng.next(7) == 0 { 529 } else { 200 },
                    ts,
                    source,
                ])
                .unwrap();
            tokens
        };
        for _ in 0..1500 {
            let ts = start + rng.next(span) as i64;
            let tokens = add(&mut rng, ts, "proxy", None);
            if rng.next(2) == 0 {
                // A session-log copy of the same request, sometimes outside
                // the ±600 s window.
                let offset = rng.next(1400) as i64 - 700;
                let source =
                    ["session_log", "codex_session", "gemini_session"][rng.next(3) as usize];
                add(&mut rng, ts + offset, source, Some(tokens));
            }
        }
        // Many rows on a single second, and rows hugging local midnights
        // (the cutoff is one).
        for _ in 0..60 {
            add(&mut rng, cutoff - 5 * 86400 + 17, "proxy", None);
        }
        for day in 0..12 {
            let midnight = cutoff - day * 86400;
            for d in [-601, -600, -1, 0, 1, 599, 600] {
                let tokens = add(&mut rng, midnight + d, "proxy", None);
                add(&mut rng, midnight - d, "session_log", Some(tokens));
            }
        }
        drop(insert);

        // One busy group (one day, one dimension tuple) that every small
        // batch size splits, on top of a rollup row with a fractional mean:
        // a naive per-batch weighted mean drifts from the one-shot double.
        let busy_day = cutoff - 4 * 86400 + 3600;
        for i in 0..400i64 {
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                 input_tokens, output_tokens, total_cost_micros, latency_ms, status_code,
                 created_at) VALUES (?1, 'p1', 'claude', 'busy', 10, 5, 7, ?2, 200, ?3)",
                params![
                    format!("busy{i:04}"),
                    rng.next(10_000) as i64,
                    busy_day + i * 37
                ],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model,
             request_count, success_count, avg_latency_ms)
             VALUES (date(?1, 'unixepoch', 'localtime'), 'claude', 'p1', 'busy', 7, 7, ?2)",
            params![busy_day, 1_234.567_891_f64],
        )
        .unwrap();

        // Rollup rows that already exist for days in the backlog.
        let mut stmt = conn
            .prepare(
                "INSERT OR REPLACE INTO usage_daily_rollups (date, app_type, provider_id,
                 model, request_model, pricing_model, request_count, success_count,
                 input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                 input_token_semantics, total_cost_micros, avg_latency_ms)
                 SELECT date(?1, 'unixepoch', 'localtime'), ?2, ?3, ?4, ?5, ?6, ?7, ?7,
                        1000, 500, 300, 20, ?8, 12345, ?9",
            )
            .unwrap();
        for i in 0..40i64 {
            let avg = if i % 2 == 0 {
                rusqlite::types::Value::Real(1234.5678 + i as f64 / 3.0)
            } else {
                rusqlite::types::Value::Integer(800 + i)
            };
            let model = models[(i % 4) as usize];
            stmt.execute(params![
                start + i * 7000,
                apps[(i % 3) as usize],
                providers[(i % 2) as usize],
                model,
                ["", "alias-model", model][(i % 3) as usize],
                ["", model][(i % 2) as usize],
                3 + i,
                i % 3,
                avg,
            ])
            .unwrap();
        }
        drop(stmt);

        // Fixed relative to the cutoff, so two seeded copies are identical.
        let now = stream_now(cutoff);
        for i in 0..300i64 {
            conn.execute(
                "INSERT INTO stream_check_logs (provider_id, provider_name, app_type, status,
                 success, message, tested_at) VALUES ('p1', 'P', 'claude', 'ok', 1, 'm', ?1)",
                [now - i * 3600],
            )
            .unwrap();
        }
        drop(conn);
        db
    }

    fn dump(db: &Database, sql: &str) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare(sql).unwrap();
        let cols = stmt.column_count();
        let rows = stmt
            .query_map([], |row| {
                let mut out = Vec::with_capacity(cols);
                for i in 0..cols {
                    // Debug of the owned value keeps the storage class and
                    // the exact double.
                    out.push(format!("{:?}", row.get::<_, rusqlite::types::Value>(i)?));
                }
                Ok(out.join("|"))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        rows
    }

    fn snapshot(db: &Database) -> (Vec<String>, Vec<String>, Vec<String>) {
        (
            dump(db, "SELECT * FROM proxy_request_logs ORDER BY request_id"),
            dump(
                db,
                "SELECT * FROM usage_daily_rollups ORDER BY date, app_type, provider_id,
                 model, request_model, pricing_model",
            ),
            dump(db, "SELECT * FROM stream_check_logs ORDER BY id"),
        )
    }

    fn query_i64(db: &Database, sql: &str) -> i64 {
        db.conn
            .lock()
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn batched_rollup_matches_one_shot() {
        let cutoff = cutoff();
        let reference = seeded(cutoff);
        let old_rows = query_i64(
            &reference,
            &format!("SELECT COUNT(*) FROM proxy_request_logs WHERE created_at < {cutoff}"),
        );
        let expected_deleted = reference.rollup_and_prune_one_shot_before(cutoff).unwrap();
        let expected = snapshot(&reference);

        // The seed must exercise what the batching has to get right.
        assert_eq!(expected_deleted as i64, old_rows);
        assert!(expected_deleted > 1000, "{expected_deleted}");
        assert!(!expected.0.is_empty(), "rows after the cutoff are kept");
        let counted = query_i64(
            &reference,
            "SELECT SUM(request_count) FROM usage_daily_rollups",
        );
        let preexisting: i64 = (0..40).map(|i| 3 + i).sum::<i64>() + 7;
        assert!(
            counted - preexisting < old_rows,
            "some session copies were excluded as duplicates"
        );
        assert!(
            expected.1.iter().any(|r| r.contains("Real(")),
            "fractional averages present"
        );

        for batch_rows in [1usize, 7, 64, 500, 1_000_000] {
            let db = seeded(cutoff);
            let mut stats = BatchStats::default();
            let deleted = db
                .rollup_and_prune_before(cutoff, batch_rows, &mut stats)
                .unwrap();
            assert_eq!(deleted, expected_deleted, "batch_rows={batch_rows}");
            let got = snapshot(&db);
            assert_eq!(got.0, expected.0, "kept rows, batch_rows={batch_rows}");
            assert_eq!(got.1, expected.1, "rollups, batch_rows={batch_rows}");
            if batch_rows <= 64 {
                assert!(stats.batches > 20, "batched: {stats:?}");
            }
            // A second run finds nothing left to do, as before.
            let again = db
                .rollup_and_prune_before(cutoff, batch_rows, &mut stats)
                .unwrap();
            assert_eq!(again, 0);
        }
    }

    #[test]
    fn duplicate_session_is_excluded_across_a_batch_boundary() {
        // A proxy row just before a range boundary and its session copy just
        // after: the copy must stay excluded although the proxy row's batch
        // is deleted first.
        let cutoff = cutoff();
        let make = || {
            let db = Database::memory().unwrap();
            {
                let conn = db.conn.lock().unwrap();
                let t0 = cutoff - 3 * 86400;
                // Batches span at least the 600 s window, so the first one
                // is [t0, t0 + 600) and the copy at t0 + 600 is the next's.
                let rows = [
                    (t0, "proxy"),
                    (t0 + 600, "session_log"),
                    (t0 + 1300, "proxy"),
                ];
                for (i, (ts, source)) in rows.iter().enumerate() {
                    conn.execute(
                        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type,
                         model, input_tokens, output_tokens, total_cost_micros, latency_ms,
                         status_code, created_at, data_source)
                         VALUES (?1, 'p1', 'claude', 'm', 10, 5, 7, 100, 200, ?2, ?3)",
                        params![format!("b{i}"), ts, source],
                    )
                    .unwrap();
                }
            }
            db
        };
        let reference = make();
        reference.rollup_and_prune_one_shot_before(cutoff).unwrap();
        let db = make();
        let mut stats = BatchStats::default();
        db.rollup_and_prune_before(cutoff, 1, &mut stats).unwrap();
        assert_eq!(snapshot(&db).1, snapshot(&reference).1);
        assert_eq!(
            query_i64(&db, "SELECT SUM(request_count) FROM usage_daily_rollups"),
            2,
            "the session copy is not counted"
        );
    }

    #[test]
    fn batched_stream_cleanup_matches_one_shot() {
        let cutoff = cutoff();
        let stream_cutoff = stream_now(cutoff) - STREAM_CHECK_RETAIN_DAYS * 86400;
        let reference = seeded(cutoff);
        let expected_deleted = reference
            .conn
            .lock()
            .unwrap()
            .execute(
                "DELETE FROM stream_check_logs WHERE tested_at < ?1",
                [stream_cutoff],
            )
            .unwrap() as u64;
        assert!(expected_deleted > 100);
        let db = seeded(cutoff);
        let mut stats = BatchStats::default();
        let deleted = db
            .delete_stream_check_logs_before(stream_cutoff, 7, &mut stats)
            .unwrap();
        assert_eq!(deleted, expected_deleted);
        assert_eq!(snapshot(&db).2, snapshot(&reference).2);
        assert!(stats.batches > 10);
    }

    #[test]
    fn incremental_vacuum_runs_in_steps_until_the_free_list_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::init_at(&dir.path().join("v.db")).unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TABLE filler (b BLOB);
                 WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 400)
                 INSERT INTO filler SELECT zeroblob(8000) FROM c;
                 DELETE FROM filler;",
            )
            .unwrap();
        assert!(query_i64(&db, "PRAGMA freelist_count;") > 100);
        let mut stats = BatchStats::default();
        let freed = db.incremental_vacuum_in_steps(64, &mut stats).unwrap();
        assert!(freed > 100, "{freed}");
        assert!(stats.batches > 2, "{stats:?}");
        assert_eq!(query_i64(&db, "PRAGMA freelist_count;"), 0);
    }
}
