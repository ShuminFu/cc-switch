//! Session list / search performance checks (CCS-305).
//!
//! * `warm_list_perf_guard` (always on, debug build): 500 synthetic
//!   sessions, warm `scan_sessions` must stay well under the target.
//! * `bench_10k_sessions` (`#[ignore]`): the acceptance benchmark —
//!   10 000 sessions, warm list < 200 ms and content search < 500 ms.
//!   Run with
//!   `cargo test --release --lib bench_10k_sessions -- --ignored --nocapture`.

use std::path::Path;
use std::time::{Duration, Instant};

use super::index::{FileStamp, SessionIndex};
use super::SessionMeta;

fn write_claude_session(dir: &Path, i: usize) -> std::path::PathBuf {
    let id = format!("00000000-0000-4000-8000-{i:012}");
    let path = dir.join(format!("{id}.jsonl"));
    let lines = [
        format!(
            r#"{{"type":"user","sessionId":"{id}","cwd":"/work/project-{p}","timestamp":"2026-01-01T00:00:00Z","message":{{"role":"user","content":"Refactor module {i} and add tests"}}}}"#,
            p = i % 200
        ),
        format!(
            r#"{{"type":"assistant","sessionId":"{id}","timestamp":"2026-01-01T00:00:05Z","message":{{"role":"assistant","content":[{{"type":"text","text":"Working on module {i}"}}]}}}}"#
        ),
        format!(
            r#"{{"type":"user","sessionId":"{id}","timestamp":"2026-01-01T00:01:00Z","message":{{"role":"user","content":"thanks"}}}}"#
        ),
    ];
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    path
}

fn generate(home: &Path, n: usize) {
    let projects = home.join(".claude").join("projects");
    for i in 0..n {
        let dir = projects.join(format!("-work-project-{}", i % 200));
        if i < 200 {
            std::fs::create_dir_all(&dir).unwrap();
        }
        write_claude_session(&dir, i);
    }
}

/// Fastest of `runs` warm scans, plus the number of sessions returned.
fn warm_list(runs: usize) -> (Duration, usize) {
    let mut best = Duration::MAX;
    let mut count = 0;
    for _ in 0..runs {
        let started = Instant::now();
        let sessions = super::scan_sessions();
        best = best.min(started.elapsed());
        count = sessions.len();
    }
    (best, count)
}

fn with_home<T>(f: impl FnOnce(&Path) -> T) -> T {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    let result = f(home.path());
    std::env::remove_var("CC_SWITCH_TEST_HOME");
    result
}

fn meta(i: usize, path: &Path) -> SessionMeta {
    SessionMeta {
        provider_id: "claude".into(),
        session_id: format!("s{i}"),
        title: Some(format!("Refactor module {i}")),
        summary: None,
        project_dir: Some(format!("/work/project-{}", i % 200)),
        created_at: Some(i as i64),
        last_active_at: Some(i as i64),
        source_path: Some(path.to_string_lossy().into_owned()),
        resume_command: None,
    }
}

/// Index `n` sessions with ~2 KB of transcript text each and time searches.
fn search_bench(n: usize) -> (Duration, Duration, usize) {
    let dir = tempfile::tempdir().unwrap();
    let index = SessionIndex::open(&dir.path().join("index.db")).unwrap();
    let file = dir.path().join("f.jsonl");
    std::fs::write(&file, "x").unwrap();
    let stamp = FileStamp::of(&file).unwrap();
    // All sessions point at distinct (virtual) paths with the same stamp.
    let metas: Vec<SessionMeta> = (0..n)
        .map(|i| meta(i, &dir.path().join(format!("s{i}.jsonl"))))
        .collect();
    for m in &metas {
        std::fs::write(m.source_path.as_ref().unwrap(), "x").unwrap();
    }
    index.record_scan("claude", &metas).unwrap();
    let filler = "lorem ipsum dolor sit amet consectetur adipiscing elit ".repeat(36);
    let rows: Vec<(String, FileStamp, String)> = metas
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let needle = if i % 1000 == 7 {
                " borrow checker regression "
            } else {
                ""
            };
            let path = m.source_path.clone().unwrap();
            let stamp = FileStamp::of(Path::new(&path)).unwrap_or(stamp);
            (path, stamp, format!("{filler}{needle}module {i}"))
        })
        .collect();
    let started = Instant::now();
    index.store_contents_for_bench(rows).unwrap();
    eprintln!("indexed {n} transcripts in {:?}", started.elapsed());

    let started = Instant::now();
    let hits = index.search("borrow checker", None, 200).unwrap();
    let phrase = started.elapsed();
    let started = Instant::now();
    let _ = index.search("zz", None, 200).unwrap();
    let short = started.elapsed();
    (phrase, short, hits.len())
}

#[test]
#[serial_test::serial]
fn warm_list_perf_guard() {
    with_home(|home| {
        generate(home, 500);
        let _cold = super::scan_sessions();
        let (warm, count) = warm_list(3);
        assert!(count >= 500, "found {count} sessions");
        // Generous bound for unoptimised debug builds on shared CI runners.
        assert!(warm < Duration::from_millis(200), "warm list took {warm:?}");
    });
    let (phrase, short, hits) = search_bench(500);
    assert_eq!(hits, 1);
    assert!(
        phrase < Duration::from_millis(500),
        "search took {phrase:?}"
    );
    assert!(
        short < Duration::from_millis(500),
        "short search took {short:?}"
    );
}

#[test]
#[ignore = "benchmark: cargo test --release --lib bench_10k_sessions -- --ignored --nocapture"]
#[serial_test::serial]
fn bench_10k_sessions() {
    let (cold, warm, count) = with_home(|home| {
        let started = Instant::now();
        generate(home, 10_000);
        eprintln!("generated 10k sessions in {:?}", started.elapsed());
        let started = Instant::now();
        let cold_count = super::scan_sessions().len();
        let cold = started.elapsed();
        let (warm, count) = warm_list(5);
        assert_eq!(cold_count, count);
        (cold, warm, count)
    });
    let (phrase, short, hits) = search_bench(10_000);
    eprintln!(
        "sessions={count} cold_list={cold:?} warm_list={warm:?} search_phrase={phrase:?} (hits={hits}) search_2char={short:?}"
    );
    assert_eq!(count, 10_000);
    assert!(warm < Duration::from_millis(200), "warm list {warm:?}");
    assert!(phrase < Duration::from_millis(500), "search {phrase:?}");
    assert!(short < Duration::from_millis(500), "short search {short:?}");
}
