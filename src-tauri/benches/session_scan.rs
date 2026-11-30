//! DX-05: session manager scan over a synthetic Claude Code history.
//! Run with `cargo bench --features bench --bench session_scan`.
//!
//! `CC_SWITCH_TEST_HOME` points the scanner at a temp home, so the real
//! user's sessions are never read. "cold" scans a fresh home every
//! iteration (every file parsed); "warm" rescans an unchanged home, which
//! the persistent session index (FEAT-05) should answer from cache.

use cc_switch_lib::bench_api::scan_sessions;
use criterion::{black_box, criterion_group, criterion_main, BatchSize, Criterion};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

const PROJECTS: usize = 10;
const SESSIONS_PER_PROJECT: usize = 20;

fn write_history(home: &Path) {
    for p in 0..PROJECTS {
        let dir = home
            .join(".claude/projects")
            .join(format!("-home-dev-project-{p}"));
        fs::create_dir_all(&dir).expect("create project dir");
        for s in 0..SESSIONS_PER_PROJECT {
            let id = format!("session-{p}-{s}");
            let mut body = format!(
                "{{\"sessionId\":\"{id}\",\"cwd\":\"/home/dev/project-{p}\",\"timestamp\":\"2026-03-06T10:00:00Z\"}}\n"
            );
            for turn in 0..40 {
                body.push_str(&format!(
                    "{{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"Turn {turn}: please fix the failing test in module {p}\"}},\"sessionId\":\"{id}\",\"timestamp\":\"2026-03-06T10:{:02}:00Z\"}}\n",
                    turn % 60
                ));
                body.push_str(&format!(
                    "{{\"type\":\"assistant\",\"message\":{{\"role\":\"assistant\",\"content\":\"{}\"}},\"timestamp\":\"2026-03-06T10:{:02}:30Z\"}}\n",
                    "Working on it. ".repeat(20),
                    turn % 60
                ));
            }
            fs::write(dir.join(format!("{id}.jsonl")), body).expect("write session");
        }
    }
}

fn fresh_home() -> TempDir {
    let home = tempfile::tempdir().expect("temp home");
    write_history(home.path());
    home
}

fn scan(c: &mut Criterion) {
    let mut group = c.benchmark_group("session_scan");
    group.sample_size(20);

    group.bench_function("cold/200_sessions", |b| {
        b.iter_batched(
            || {
                let home = fresh_home();
                std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
                home
            },
            |home| {
                let sessions = scan_sessions();
                assert!(sessions.len() >= PROJECTS * SESSIONS_PER_PROJECT);
                black_box(sessions);
                home
            },
            BatchSize::PerIteration,
        )
    });

    let home = fresh_home();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    scan_sessions(); // populate the index
    group.bench_function("warm/200_sessions", |b| {
        b.iter(|| black_box(scan_sessions()))
    });
    group.finish();
}

criterion_group!(benches, scan);
criterion_main!(benches);
