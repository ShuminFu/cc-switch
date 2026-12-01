//! FIX-11 cold-start and maintenance measurement on a large synthetic
//! database (ignored by default; it writes ~2 GB to a temp dir and takes
//! minutes).
//!
//! ```text
//! CARGO_INCREMENTAL=0 cargo test --lib \
//!   --config 'profile.dev.package.libsqlite3-sys.opt-level=3' \
//!   --config 'profile.dev.package.rusqlite.opt-level=3' \
//!   fix11_cold_start -- --ignored --nocapture
//! ```
//!
//! `CC_SWITCH_BENCH_DB_MB` sets the database size (default 500),
//! `CC_SWITCH_BENCH_BATCH_ROWS` the maintenance batch size (default
//! `maintenance::BATCH_ROWS`), and `CC_SWITCH_BENCH_ORDER=chronological`
//! writes timestamps in insertion order, as real usage logs are, instead of
//! scattering them over the table (the default, and the worst case for
//! batched pruning). The two
//! `--config` flags build SQLite optimised, as in a release build, so the
//! numbers are not dominated by an `-O0` SQLite.
//!
//! The schema is the real one (`Database::init_at`). The data is synthetic
//! usage logs (`proxy_request_logs`) spread over the last 180 days, plus
//! stream-check logs. Each scenario starts from a fresh copy of that
//! database, in a fresh home dir, after an attempt to drop the OS page cache:
//!
//! - **before (683bebf3)**: `Database::init()` followed by the synchronous
//!   `periodic_backup_if_needed()` that startup ran then. It is timed as its
//!   two halves: `backup_if_due` (nothing has been backed up yet, so a backup
//!   is due) and the one-shot maintenance of that time
//!   (`periodic_maintenance_one_shot`: stream-log cleanup,
//!   `rollup_and_prune(30)`, `incremental_vacuum`, one statement each).
//! - **batched maintenance (FIX-11 follow-up)**: the same backlog through
//!   `run_maintenance_batched`, the code `periodic_maintenance` runs now.
//! - **before, steady state**: an already maintained copy, as on every later
//!   start.
//! - **after (FIX-11)**: `Database::init()` followed by
//!   `spawn_startup_maintenance`, which only spawns the delayed thread.
//!
//! During both maintenance runs two writers run concurrently, every 10 ms,
//! and the longest time each waited is reported:
//!
//! - a UI-style write (`set_setting`) through the shared writer connection's
//!   mutex;
//! - a usage-log insert on its own connection with a 5 s busy timeout, like
//!   the background `UsageLogWriter`. Inserts that hit the timeout are
//!   counted as failed (the real writer would then drop the batch).
//!
//! The longest single hold of the writer is measured inside the maintenance
//! code (`BatchStats`) for the batched run and per statement for the
//! one-shot run.
use super::*;
use std::time::{Duration, Instant};

fn size_mb(path: &std::path::Path) -> f64 {
    let mut total = 0u64;
    for suffix in ["", "-wal"] {
        let p = std::path::PathBuf::from(format!("{}{suffix}", path.display()));
        total += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    }
    total as f64 / (1024.0 * 1024.0)
}

fn drop_page_cache() -> bool {
    // Needs root; otherwise the numbers are warm-cache numbers.
    let _ = std::process::Command::new("sync").status();
    std::fs::write("/proc/sys/vm/drop_caches", "3").is_ok()
}

/// Fill `db` with usage logs until the file reaches `target_mb`.
fn fill(db: &Database, path: &std::path::Path, target_mb: f64) -> u64 {
    let now = chrono::Utc::now().timestamp();
    let span = 180 * 24 * 3600i64;
    let models = [
        "claude-sonnet-4-5",
        "claude-opus-4-1",
        "gpt-5.5",
        "gemini-2.5-pro",
    ];
    let providers = ["p-relay", "p-official", "p-backup", "p-mirror", "p-cheap"];
    let apps = ["claude", "codex", "gemini"];
    // Default: timestamps scattered over the table (worst case for batched
    // pruning: every batch touches pages all over the file). Chronological:
    // timestamps grow with the rowid, as when the proxy appends logs.
    let chronological = std::env::var("CC_SWITCH_BENCH_ORDER").as_deref() == Ok("chronological");
    let step = (span as f64 / (target_mb * 2900.0)).max(1.0);
    let mut rows = 0u64;
    loop {
        {
            let conn = db.conn.lock().unwrap();
            conn.execute_batch("BEGIN").unwrap();
            {
                let mut stmt = conn
                    .prepare(
                        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                         request_model, input_tokens, output_tokens, cache_read_tokens,
                         cache_creation_tokens, input_cost_micros, output_cost_micros,
                         total_cost_micros, latency_ms, first_token_ms, duration_ms, status_code,
                         error_message, session_id, provider_type, is_streaming, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, 0, ?8, ?9, ?10, ?11, ?12, ?13,
                                 ?14, ?15, ?16, 'claude', 1, ?17)",
                    )
                    .unwrap();
                for _ in 0..50_000 {
                    let i = rows as i64;
                    let created = if chronological {
                        (now - span + (i as f64 * step) as i64).min(now - 1)
                    } else {
                        now - span + (i * 7919) % span
                    };
                    let failed = i % 23 == 0;
                    stmt.execute(rusqlite::params![
                        format!("req-{i:012}-{:08x}", (i * 2654435761) & 0xffff_ffff),
                        providers[(i % 5) as usize],
                        apps[(i % 3) as usize],
                        models[(i % 4) as usize],
                        1000 + i % 9000,
                        200 + i % 3000,
                        i % 50_000,
                        (i % 900) * 3,
                        (i % 1500) * 15,
                        (i % 900) * 3 + (i % 1500) * 15,
                        300 + i % 5000,
                        200 + i % 900,
                        400 + i % 20_000,
                        if failed { 529 } else { 200 },
                        if failed {
                            Some("upstream overloaded: please retry later (synthetic)")
                        } else {
                            None
                        },
                        format!("session-{:06}", i / 40),
                        created,
                    ])
                    .unwrap();
                    rows += 1;
                }
            }
            // Measure the main file, not a WAL that a checkpoint would fold in.
            conn.execute_batch("COMMIT; PRAGMA wal_checkpoint(TRUNCATE);")
                .unwrap();
        }
        if size_mb(path) >= target_mb {
            break;
        }
    }
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn
        .prepare(
            "INSERT INTO stream_check_logs (provider_id, provider_name, app_type, status,
             success, message, response_time_ms, http_status, model_used, tested_at)
             VALUES ('p-relay', 'Relay', 'claude', 'ok', 1, 'synthetic check', 420, 200,
                     'claude-sonnet-4-5', ?1)",
        )
        .unwrap();
    conn.execute_batch("BEGIN").unwrap();
    for i in 0..20_000i64 {
        stmt.execute([now - (i * 600)]).unwrap();
    }
    conn.execute_batch("COMMIT; PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    rows
}

struct Home {
    dir: tempfile::TempDir,
    saved: Option<std::ffi::OsString>,
}

impl Home {
    /// A fresh home whose `.cc-switch/cc-switch.db` is a copy of `template`.
    fn with_copy_of(template: &std::path::Path) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join(".cc-switch");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::copy(template, app_dir.join("cc-switch.db")).unwrap();
        let saved = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        Self { dir, saved }
    }

    fn db_path(&self) -> std::path::PathBuf {
        self.dir.path().join(".cc-switch").join("cc-switch.db")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        match self.saved.take() {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Longest wait seen by one concurrent writer.
#[derive(Default)]
struct WaitStats {
    writes: u64,
    failed: u64,
    longest: Duration,
}

impl std::fmt::Display for WaitStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "longest wait {:.0} ms over {} writes, {} failed",
            ms(self.longest),
            self.writes,
            self.failed
        )
    }
}

/// Writers that run while maintenance runs (see the module docs).
struct Probes {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    mutex_writer: std::thread::JoinHandle<WaitStats>,
    own_connection_writer: std::thread::JoinHandle<WaitStats>,
}

impl Probes {
    fn start(db: std::sync::Arc<Database>, path: std::path::PathBuf) -> Self {
        use std::sync::atomic::{AtomicBool, Ordering};
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let mutex_writer = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut stats = WaitStats::default();
                while !stop.load(Ordering::Relaxed) {
                    let t = Instant::now();
                    let ok = db.set_setting("bench_probe", &stats.writes.to_string());
                    stats.longest = stats.longest.max(t.elapsed());
                    stats.writes += 1;
                    stats.failed += u64::from(ok.is_err());
                    std::thread::sleep(Duration::from_millis(10));
                }
                stats
            })
        };
        let own_connection_writer = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let conn = rusqlite::Connection::open(&path).unwrap();
                conn.busy_timeout(Duration::from_secs(5)).unwrap();
                let mut stats = WaitStats::default();
                while !stop.load(Ordering::Relaxed) {
                    let t = Instant::now();
                    let ok = conn.execute(
                        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type,
                         model, latency_ms, status_code, created_at)
                         VALUES (?1, 'p-probe', 'claude', 'probe', 1, 200, ?2)",
                        rusqlite::params![
                            format!("probe-{}", stats.writes),
                            chrono::Utc::now().timestamp()
                        ],
                    );
                    stats.longest = stats.longest.max(t.elapsed());
                    stats.writes += 1;
                    stats.failed += u64::from(ok.is_err());
                    std::thread::sleep(Duration::from_millis(10));
                }
                stats
            })
        };
        // Let both writers start before the measured work.
        std::thread::sleep(Duration::from_millis(50));
        Self {
            stop,
            mutex_writer,
            own_connection_writer,
        }
    }

    fn finish(self) -> (WaitStats, WaitStats) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        (
            self.mutex_writer.join().unwrap(),
            self.own_connection_writer.join().unwrap(),
        )
    }
}

/// Totals that must not depend on how maintenance ran.
fn outcome(db: &Database) -> (i64, i64, i64, i64) {
    db.conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT (SELECT COUNT(*) FROM proxy_request_logs WHERE provider_id <> 'p-probe'),
                    (SELECT COUNT(*) FROM usage_daily_rollups),
                    (SELECT SUM(request_count) FROM usage_daily_rollups),
                    (SELECT SUM(total_cost_micros) FROM usage_daily_rollups)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
}

#[test]
#[ignore = "benchmark: writes ~2 GB and takes minutes; see module docs"]
#[serial_test::serial]
fn fix11_cold_start() {
    let target_mb: f64 = std::env::var("CC_SWITCH_BENCH_DB_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(500.0);
    let batch_rows: usize = std::env::var("CC_SWITCH_BENCH_BATCH_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(maintenance::BATCH_ROWS);
    let work = tempfile::tempdir().unwrap();
    let template = work.path().join("template.db");

    let t = Instant::now();
    let rows = {
        let db = Database::init_at(&template).expect("init template");
        fill(&db, &template, target_mb)
    };
    println!(
        "template: {rows} usage rows, {:.0} MB, generated in {:.1} s",
        size_mb(&template),
        t.elapsed().as_secs_f64()
    );

    // ── before (683bebf3): init + synchronous backup + one-shot maintenance ──
    let one_shot_outcome;
    {
        let home = Home::with_copy_of(&template);
        let cold = drop_page_cache();
        let t0 = Instant::now();
        let db = std::sync::Arc::new(Database::init().expect("init"));
        let init = t0.elapsed();
        let t1 = Instant::now();
        db.backup_if_due().expect("backup");
        let backup = t1.elapsed();
        let probes = Probes::start(db.clone(), home.db_path());
        let t2 = Instant::now();
        let steps = db.periodic_maintenance_one_shot();
        let maintenance = t2.elapsed();
        let (mutex_writer, own_writer) = probes.finish();
        println!(
            "before (683bebf3), first start: init {:.0} ms + backup_if_due {:.0} ms + \
             one-shot maintenance {:.0} ms = {:.0} ms (page cache dropped: {cold}); \
             db after: {:.0} MB",
            ms(init),
            ms(backup),
            ms(maintenance),
            ms(init + backup + maintenance),
            size_mb(&home.db_path()),
        );
        println!(
            "  one-shot maintenance: stream cleanup {:.0} ms, rollup_and_prune {:.0} ms, \
             incremental_vacuum {:.0} ms; longest writer hold {:.0} ms",
            ms(steps[0]),
            ms(steps[1]),
            ms(steps[2]),
            ms(steps.iter().copied().max().unwrap()),
        );
        println!("  concurrent set_setting (writer mutex): {mutex_writer}");
        println!("  concurrent usage insert (own connection, 5 s busy timeout): {own_writer}");
        one_shot_outcome = outcome(&db);
    }

    // ── FIX-11 follow-up: the same backlog through the batched maintenance ──
    let maintained = work.path().join("maintained.db");
    {
        let home = Home::with_copy_of(&template);
        let cold = drop_page_cache();
        let db = std::sync::Arc::new(Database::init().expect("init"));
        let probes = Probes::start(db.clone(), home.db_path());
        let t0 = Instant::now();
        let report = db.run_maintenance_batched(batch_rows, maintenance::VACUUM_PAGES_PER_STEP);
        let total = t0.elapsed();
        let (mutex_writer, own_writer) = probes.finish();
        println!(
            "batched maintenance (FIX-11 follow-up): {:.0} ms total (page cache dropped: {cold}); \
             {} batches of <= {} rows / {} pages, writer held {:.0} ms in total, \
             longest single hold {:.1} ms ({}); {} usage rows pruned, {} stream logs, \
             {} pages freed; db after: {:.0} MB",
            ms(total),
            report.stats.batches,
            batch_rows,
            maintenance::VACUUM_PAGES_PER_STEP,
            ms(report.stats.total_hold),
            ms(report.stats.longest_hold),
            report.stats.longest_step,
            report.usage_rows_pruned,
            report.stream_logs_deleted,
            report.vacuum_pages_freed,
            size_mb(&home.db_path()),
        );
        for (step, (batches, total, longest)) in &report.stats.per_step {
            println!(
                "  {step}: {batches} batches, held {:.0} ms in total, longest {:.1} ms",
                ms(*total),
                ms(*longest)
            );
        }
        println!("  concurrent set_setting (writer mutex): {mutex_writer}");
        println!("  concurrent usage insert (own connection, 5 s busy timeout): {own_writer}");
        let batched_outcome = outcome(&db);
        println!(
            "  outcome (detail rows, rollup rows, rolled-up requests, rolled-up cost): \
             one-shot {one_shot_outcome:?}, batched {batched_outcome:?}"
        );
        assert_eq!(batched_outcome, one_shot_outcome);
        // PERF-08: what `periodic_maintenance` now ends with.
        let wal_path = home.db_path().with_extension("db-wal");
        let wal_mb = |p: &std::path::Path| {
            std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) as f64 / (1024.0 * 1024.0)
        };
        let wal_before = wal_mb(&wal_path);
        let truncated = db.checkpoint_wal_when_idle();
        let wal_after = wal_mb(&wal_path);
        println!(
            "  PERF-08 WAL: {wal_before:.0} MB after maintenance, {wal_after:.1} MB after the \
             idle checkpoint (truncated: {truncated})"
        );
        assert!(wal_after <= 64.0, "WAL is {wal_after:.0} MB");
        drop(db);
        std::fs::copy(home.db_path(), &maintained).unwrap();
    }

    // ── PERF-09: writer wait during a backup and an integrity check ──
    {
        let home = Home::with_copy_of(&template);
        let db = std::sync::Arc::new(Database::init().expect("init"));
        let probes = Probes::start(db.clone(), home.db_path());
        let t0 = Instant::now();
        db.backup_database_file().expect("backup");
        let backup = t0.elapsed();
        let t1 = Instant::now();
        let integrity: String = db
            .read_conn()
            .unwrap()
            .query_row("PRAGMA integrity_check(20)", [], |r| r.get(0))
            .unwrap();
        let integrity_time = t1.elapsed();
        let (mutex_writer, own_writer) = probes.finish();
        println!(
            "PERF-09: backup {:.0} ms, integrity_check {:.0} ms ({integrity}) on a reader",
            ms(backup),
            ms(integrity_time)
        );
        println!("  concurrent set_setting (writer mutex): {mutex_writer}");
        println!("  concurrent usage insert (own connection, 5 s busy timeout): {own_writer}");
        assert!(mutex_writer.longest < Duration::from_secs(1));
        assert!(own_writer.longest < Duration::from_secs(1));
    }

    // ── steady state: already maintained, backup not due ──
    {
        let home = Home::with_copy_of(&maintained);
        // A recent backup exists, as after any earlier start.
        let backups = home.dir.path().join(".cc-switch").join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        // Only its mtime matters to `backup_if_due`.
        std::fs::write(backups.join("db_backup_recent.db"), b"").unwrap();
        let cold = drop_page_cache();
        let t0 = Instant::now();
        let db = Database::init().expect("init");
        let init = t0.elapsed();
        let t1 = Instant::now();
        db.backup_if_due().expect("backup");
        let backup = t1.elapsed();
        let t2 = Instant::now();
        db.periodic_maintenance();
        let maintenance = t2.elapsed();
        println!(
            "steady state, later start: init {:.0} ms + backup_if_due {:.0} ms + \
             periodic_maintenance {:.0} ms = {:.0} ms (page cache dropped: {cold})",
            ms(init),
            ms(backup),
            ms(maintenance),
            ms(init + backup + maintenance),
        );
    }

    // ── after (FIX-11): init + spawn the delayed maintenance thread ──
    {
        let _home = Home::with_copy_of(&template);
        let cold = drop_page_cache();
        let t0 = Instant::now();
        let db = std::sync::Arc::new(Database::init().expect("init"));
        let init = t0.elapsed();
        let t1 = Instant::now();
        Database::spawn_startup_maintenance(db.clone());
        let spawn = t1.elapsed();
        println!(
            "after (FIX-11): init {:.0} ms + spawn_startup_maintenance {:.2} ms = {:.0} ms \
             (page cache dropped: {cold}); backup + maintenance run 30 s later off the startup path",
            ms(init),
            ms(spawn),
            ms(init + spawn),
        );
        // The delayed thread sleeps for 30 s; the test process exits first.
    }
}
