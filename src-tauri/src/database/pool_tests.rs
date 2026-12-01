//! FIX-04 / PERF-03 tests and the proxy-path latency benchmark.

use super::*;
use crate::proxy::usage::logger::{RequestLog, UsageLogger};
use crate::proxy::usage::parser::TokenUsage;
use tempfile::TempDir;

fn file_db() -> (TempDir, Database) {
    let dir = TempDir::new().expect("tempdir");
    let db = Database::init_at(&dir.path().join("cc-switch.db")).expect("init db");
    (dir, db)
}

fn sample_log(i: usize) -> RequestLog {
    RequestLog {
        request_id: format!("req-{i}"),
        provider_id: "p1".into(),
        app_type: "claude".into(),
        model: "claude-sonnet".into(),
        request_model: "claude-sonnet".into(),
        pricing_model: "claude-sonnet".into(),
        usage: TokenUsage {
            input_tokens: 10,
            output_tokens: 20,
            ..Default::default()
        },
        cost: None,
        latency_ms: 5,
        first_token_ms: None,
        status_code: 200,
        error_message: None,
        session_id: None,
        provider_type: None,
        is_streaming: false,
        cost_multiplier: "1.0".into(),
    }
}

fn log_count(db: &Database) -> i64 {
    db.read_conn()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn file_database_gets_reader_pool_and_background_writer() {
    let (_dir, db) = file_db();
    assert!(db.has_reader_pool());
    assert!(db.usage_writer.is_some());
    assert!(matches!(db.read_conn().unwrap(), ReadConn::Pooled(_)));
}

/// PERF-08: a local directory gets WAL (and with it the reader pool) even
/// when it is a custom config directory; only network / file-sync
/// directories keep the rollback journal.
#[test]
#[serial_test::serial]
fn local_custom_config_dir_keeps_wal() {
    let dir = TempDir::new().expect("tempdir");
    let custom = dir.path().join("my-custom-cc-switch");
    let db = Database::init_at(&custom.join("cc-switch.db")).expect("init db");
    let mode: String = db
        .conn
        .lock()
        .unwrap()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    assert!(db.has_reader_pool());
    let limit: i64 = db
        .conn
        .lock()
        .unwrap()
        .query_row("PRAGMA journal_size_limit", [], |r| r.get(0))
        .unwrap();
    assert_eq!(limit, crate::database::WAL_SIZE_LIMIT_BYTES);
}

/// PERF-08: maintenance ends with a TRUNCATE checkpoint, so the WAL does not
/// stay at its high-water mark.
#[test]
fn maintenance_truncates_the_wal() {
    let (dir, db) = file_db();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute_batch("PRAGMA wal_autocheckpoint = 0;")
            .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        for i in 0..2000 {
            tx.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                rusqlite::params![format!("k{i}"), "x".repeat(2048)],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    let wal = dir.path().join("cc-switch.db-wal");
    assert!(std::fs::metadata(&wal).unwrap().len() > 1024 * 1024);
    db.periodic_maintenance();
    assert_eq!(std::fs::metadata(&wal).unwrap().len(), 0);
}

#[test]
fn memory_database_keeps_single_connection_and_sync_inserts() {
    let db = Database::memory().unwrap();
    assert!(!db.has_reader_pool());
    assert!(db.usage_writer.is_none());
    UsageLogger::new(&db).log_request(&sample_log(1)).unwrap();
    assert_eq!(log_count(&db), 1);
}

#[test]
fn queued_rows_are_committed_by_flush() {
    let (_dir, db) = file_db();
    let logger = UsageLogger::new(&db);
    for i in 0..250 {
        logger.log_request(&sample_log(i)).unwrap();
    }
    db.flush_usage_logs();
    assert_eq!(log_count(&db), 250);
}

#[test]
fn queued_rows_are_committed_within_flush_interval() {
    let (_dir, db) = file_db();
    UsageLogger::new(&db).log_request(&sample_log(1)).unwrap();
    let deadline = Instant::now() + USAGE_FLUSH_INTERVAL * 8;
    while log_count(&db) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(log_count(&db), 1);
}

#[test]
fn reads_do_not_wait_for_the_writer_mutex() {
    let (_dir, db) = file_db();
    let _writer = db.conn.lock().unwrap();
    // With the writer mutex held, a pooled read must still succeed immediately.
    let n: i64 = db
        .read_conn()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM providers", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn reader_connections_are_read_only() {
    let (_dir, db) = file_db();
    let conn = db.read_conn().unwrap();
    assert!(conn.execute("DELETE FROM providers", []).is_err());
}

#[test]
fn shutdown_flushes_pending_rows() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("cc-switch.db");
    {
        let db = Database::init_at(&path).unwrap();
        let logger = UsageLogger::new(&db);
        for i in 0..42 {
            logger.log_request(&sample_log(i)).unwrap();
        }
        // dropped here: writer thread drains the queue before exiting
    }
    let db = Database::init_at(&path).unwrap();
    assert_eq!(log_count(&db), 42);
}

// ---------------------------------------------------------------------------
// Benchmark (FIX-04 AC): 200 concurrent proxied requests while a 90-day usage
// query runs in a loop. Measures the proxy-added DB latency per request:
// routing reads + usage-log write + health update.
//
// Run with:
//   cargo test --release --lib -- --ignored --nocapture proxy_path_latency_benchmark
// ---------------------------------------------------------------------------

fn seed_usage(db: &Database, rows: usize) {
    let now = chrono::Utc::now().timestamp();
    let conn = db.conn.lock().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    request_model, pricing_model, input_tokens, output_tokens, cache_read_tokens,
                    cache_creation_tokens, input_token_semantics, input_cost_micros, output_cost_micros,
                    cache_read_cost_micros, cache_creation_cost_micros, total_cost_micros, latency_ms,
                    status_code, is_streaming, cost_multiplier, created_at)
                 VALUES (?1, 'p1', 'claude', 'm', 'm', 'm', 100, 200, 0, 0, 0,
                    1000, 2000, 0, 0, 3000, 50, 200, 0, '1.0', ?2)",
            )
            .unwrap();
        let span = 90 * 24 * 3600;
        for i in 0..rows {
            let ts = now - (i as i64 * span / rows as i64);
            stmt.execute(rusqlite::params![format!("seed-{i}"), ts])
                .unwrap();
        }
    }
    tx.commit().unwrap();
}

async fn setup_router(
    db: &std::sync::Arc<Database>,
) -> crate::proxy::provider_router::ProviderRouter {
    use crate::provider::Provider;
    for id in ["p1", "p2"] {
        let p = Provider::with_id(
            id.into(),
            id.into(),
            serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://example.invalid"}}),
            None,
        );
        db.save_provider("claude", &p).unwrap();
        db.add_to_failover_queue("claude", id).unwrap();
    }
    let mut cfg = db.get_proxy_config_for_app("claude").await.unwrap();
    cfg.auto_failover_enabled = true;
    db.update_proxy_config_for_app(cfg).await.unwrap();
    crate::proxy::provider_router::ProviderRouter::new(db.clone())
}

async fn measure(db: std::sync::Arc<Database>, label: &'static str) -> (Duration, Duration) {
    let router = std::sync::Arc::new(setup_router(&db).await);

    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reporter = {
        let (db, stop) = (db.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut runs = 0u32;
            let now = chrono::Utc::now().timestamp();
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                db.get_daily_trends(Some(now - 90 * 86400), Some(now), None, None, None)
                    .unwrap();
                db.get_usage_summary(Some(now - 90 * 86400), Some(now), None, None, None)
                    .unwrap();
                runs += 1;
                // A dashboard refresh, not a tight loop: lets the baseline's
                // single (unfair) mutex hand over between report runs.
                std::thread::sleep(Duration::from_millis(2));
            }
            runs
        })
    };
    // Steady state: one warm-up burst so tokio's blocking-thread pool is
    // populated, as it is in a running proxy, then let the report get going.
    let mut warm = Vec::new();
    for _ in 0..200 {
        let router = router.clone();
        warm.push(tokio::spawn(async move {
            let _ = router.select_providers("claude").await;
        }));
    }
    for w in warm {
        let _ = w.await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;

    let mut tasks = Vec::new();
    for i in 0..200usize {
        let (db, router) = (db.clone(), router.clone());
        tasks.push(tokio::spawn(async move {
            let t0 = Instant::now();
            let providers = router.select_providers("claude").await.unwrap();
            let pid = providers[0].id.clone();
            let mut log = sample_log(i);
            log.request_id = format!("{label}-{i}");
            UsageLogger::new(&db).log_request(&log).unwrap();
            router
                .record_result(&pid, "claude", false, true, None)
                .await
                .unwrap();
            t0.elapsed()
        }));
    }
    let mut lat: Vec<Duration> = Vec::new();
    for t in tasks {
        lat.push(t.await.unwrap());
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let runs = reporter.join().unwrap();
    lat.sort();
    let p50 = lat[lat.len() / 2];
    let p99 = lat[(lat.len() * 99) / 100 - 1];
    println!(
        "[{label}] 200 concurrent requests: p50={p50:?} p99={p99:?} max={:?} (usage report ran {runs}x)",
        lat.last().unwrap()
    );
    (p50, p99)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "benchmark; run in release with --ignored --nocapture"]
async fn proxy_path_latency_benchmark() {
    const ROWS: usize = 200_000;

    // Baseline: same on-disk WAL database, but single shared connection and
    // synchronous inserts (the pre-FIX-04 topology).
    let base_dir = TempDir::new().unwrap();
    let mut base = Database::init_at(&base_dir.path().join("cc-switch.db")).unwrap();
    base.readers = None;
    if let Some(w) = base.usage_writer.take() {
        w.shutdown();
    }
    seed_usage(&base, ROWS);
    let (_b50, b99) = measure(std::sync::Arc::new(base), "baseline").await;

    let dir = TempDir::new().unwrap();
    let db = Database::init_at(&dir.path().join("cc-switch.db")).unwrap();
    seed_usage(&db, ROWS);
    let (_p50, p99) = measure(std::sync::Arc::new(db), "pooled").await;

    println!("baseline p99={b99:?}  pooled p99={p99:?}");
    assert!(
        p99 < Duration::from_millis(20),
        "proxy-added p99 {p99:?} exceeds 20 ms"
    );
}
