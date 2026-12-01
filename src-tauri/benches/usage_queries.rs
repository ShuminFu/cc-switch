//! OB-03 / OB-04 / QA-07 performance budgets in an optimised build.
//! Run with `cargo bench --features bench --bench usage_queries`; budgets
//! and measurements are in docs/dev/performance.md.
//!
//! * `statusline/100k_rows`: what `cc-switch-cli statusline` does with the
//!   app closed: open the database read-only and compute provider, session
//!   cost, today's spend and the nearest budget (budget: < 50 ms).
//! * `latency_percentiles/1m_rows`: p50 / p95 latency and time to first token
//!   per provider and model over 30 days of 1M requests, with the day cache
//!   filled as it is after the first report (budget: < 200 ms).
//! * `latency_percentiles/1m_rows_cold`: the same with an empty day cache
//!   (the first report after an upgrade; filled once, not budgeted).
//! * `dashboard/today_1m_rows`: the usage dashboard's default view (today):
//!   summary, trend, provider and model queries together (budget: < 200 ms).
//! * `dashboard/*_1m_rows`: the same queries one by one over all 30 days
//!   (tracked for regressions; no absolute budget yet, see performance.md).

use cc_switch_lib::bench_api::{
    clear_latency_day_cache, open_read_only, open_usage_database, seed_usage_database,
    statusline_compute, StatusInput,
};
use criterion::{black_box, criterion_group, criterion_main, BatchSize, Criterion};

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
    let start = Some(now - 31 * 86400);
    let mut group = c.benchmark_group("latency_percentiles");
    group.sample_size(10);
    group.bench_function("1m_rows", |b| {
        b.iter(|| {
            black_box(
                db.get_latency_report(start, Some(now), Some("claude"))
                    .expect("report"),
            )
        })
    });
    group.bench_function("1m_rows_cold", |b| {
        b.iter_batched(
            || clear_latency_day_cache(&db),
            |()| {
                black_box(
                    db.get_latency_report(start, Some(now), Some("claude"))
                        .expect("report"),
                )
            },
            BatchSize::PerIteration,
        )
    });
    group.finish();

    let mut group = c.benchmark_group("dashboard");
    group.sample_size(10);
    // The dashboard opens on "today" (local midnight to now).
    let midnight = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
        .map(|t| t.timestamp());
    group.bench_function("today_1m_rows", |b| {
        b.iter(|| {
            black_box(db.get_usage_summary(midnight, Some(now), None, None, None));
            black_box(db.get_daily_trends(midnight, Some(now), None, None, None));
            black_box(db.get_provider_stats(midnight, Some(now), None, None, None));
            black_box(db.get_model_stats(midnight, Some(now), None, None, None))
        })
    });
    group.bench_function("summary_1m_rows", |b| {
        b.iter(|| black_box(db.get_usage_summary(start, Some(now), None, None, None)))
    });
    group.bench_function("trends_1m_rows", |b| {
        b.iter(|| black_box(db.get_daily_trends(start, Some(now), None, None, None)))
    });
    group.bench_function("providers_1m_rows", |b| {
        b.iter(|| black_box(db.get_provider_stats(start, Some(now), None, None, None)))
    });
    group.bench_function("models_1m_rows", |b| {
        b.iter(|| black_box(db.get_model_stats(start, Some(now), None, None, None)))
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
