//! OB-03 / OB-04 performance budgets in an optimised build.
//! Run with `cargo bench --features bench --bench usage_queries`.
//!
//! * `statusline/100k_rows`: what `cc-switch-cli statusline` does with the
//!   app closed: open the database read-only and compute provider, session
//!   cost, today's spend and the nearest budget (budget: < 50 ms).
//! * `latency_percentiles/1m_rows`: p50 / p95 latency and time to first token
//!   per provider and model over 30 days of 1M requests (budget: < 200 ms).

use cc_switch_lib::bench_api::{
    open_read_only, open_usage_database, seed_usage_database, statusline_compute, StatusInput,
};
use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn bench(c: &mut Criterion) {
    let dir = tempfile::tempdir().expect("tempdir");

    let small = dir.path().join("statusline.db");
    seed_usage_database(&small, 100_000);
    let input = StatusInput {
        session_id: Some("session-42".into()),
        claude_cost_usd: None,
    };
    c.bench_function("statusline/100k_rows", |b| {
        b.iter(|| {
            let conn = open_read_only(&small).expect("open");
            let line = statusline_compute(&conn, &input, None, &chrono::Local::now());
            black_box(line.render())
        })
    });

    let big = dir.path().join("latency.db");
    seed_usage_database(&big, 1_000_000);
    let db = open_usage_database(&big);
    let now = chrono::Utc::now().timestamp();
    let mut group = c.benchmark_group("latency_percentiles");
    group.sample_size(10);
    group.bench_function("1m_rows", |b| {
        b.iter(|| {
            black_box(
                db.get_latency_report(Some(now - 31 * 86400), Some(now), Some("claude"))
                    .expect("report"),
            )
        })
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
