//! QA-07: start-up budget in an optimised build.
//! Run with `cargo bench --features bench --bench startup`.
//!
//! * `startup/first_paint_100k_rows`: the backend work the first paint
//!   waits for — open the database in the config dir (schema check and the
//!   idempotent table setup `Database::init` runs every start), read the
//!   settings and every app's providers and current provider — on a
//!   database with 100k logged requests (budget: < 150 ms).

use cc_switch_lib::bench_api::{seed_usage_database, startup_first_paint};
use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn bench(c: &mut Criterion) {
    let home = tempfile::tempdir().expect("tempdir");
    // Everything the app reads resolves under this home (config.rs).
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    let config_dir = home.path().join(".cc-switch");
    std::fs::create_dir_all(&config_dir).expect("config dir");
    seed_usage_database(&config_dir.join("cc-switch.db"), 100_000);
    // The first start stamps the schema version; measure later starts.
    assert!(startup_first_paint() >= 1);

    let mut group = c.benchmark_group("startup");
    group.sample_size(20);
    group.bench_function("first_paint_100k_rows", |b| {
        b.iter(|| black_box(startup_first_paint()))
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
