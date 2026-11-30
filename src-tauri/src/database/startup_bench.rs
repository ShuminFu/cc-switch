//! FIX-11 cold-start measurement on a large synthetic database (ignored by
//! default; it writes ~1 GB to a temp dir and takes minutes).
//!
//! ```text
//! CARGO_INCREMENTAL=0 cargo test --lib \
//!   --config 'profile.dev.package.libsqlite3-sys.opt-level=3' \
//!   --config 'profile.dev.package.rusqlite.opt-level=3' \
//!   fix11_cold_start -- --ignored --nocapture
//! ```
//!
//! `CC_SWITCH_BENCH_DB_MB` sets the database size (default 500). The two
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
//!   is due) and `periodic_maintenance` (stream-log cleanup,
//!   `rollup_and_prune(30)`, `incremental_vacuum`).
//! - **before, steady state**: the same, on a copy that was already
//!   maintained and backed up, as on every later start before FIX-11.
//! - **after (FIX-11)**: `Database::init()` followed by
//!   `spawn_startup_maintenance`, which only spawns the delayed thread.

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
                    let created = now - span + (i * 7919) % span;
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

#[test]
#[ignore = "benchmark: writes ~1 GB and takes minutes; see module docs"]
#[serial_test::serial]
fn fix11_cold_start() {
    let target_mb: f64 = std::env::var("CC_SWITCH_BENCH_DB_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(500.0);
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

    // ── before (683bebf3): init + synchronous periodic_backup_if_needed ──
    let maintained = work.path().join("maintained.db");
    {
        let home = Home::with_copy_of(&template);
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
            "before (683bebf3), first start: init {:.0} ms + backup_if_due {:.0} ms + \
             periodic_maintenance {:.0} ms = {:.0} ms (page cache dropped: {cold}); \
             db after: {:.0} MB",
            ms(init),
            ms(backup),
            ms(maintenance),
            ms(init + backup + maintenance),
            size_mb(&home.db_path()),
        );
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        drop(db);
        std::fs::copy(home.db_path(), &maintained).unwrap();
    }

    // ── before, steady state: already maintained, backup not due ──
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
            "before (683bebf3), later start: init {:.0} ms + backup_if_due {:.0} ms + \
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
