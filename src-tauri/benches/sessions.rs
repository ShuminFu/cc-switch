//! UX-11 / UX-12 performance budgets in an optimised build.
//! Run with `cargo bench --features bench --bench sessions`.
//!
//! * `search/warm_1000_sessions`: incremental index check + full-text query
//!   over 1,000 indexed sessions (budget: < 200 ms).
//! * `export/5mb_{markdown,html}`: masked render of a 5 MB transcript
//!   (budget: < 2 s).

use cc_switch_lib::bench_api::{
    render_export, search_sessions, sync_search_index, Database, ExportFormat, ExportHeader,
    SessionMessage, SessionMeta,
};
use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn meta(i: usize) -> SessionMeta {
    SessionMeta {
        provider_id: "claude".into(),
        session_id: format!("s{i}"),
        title: None,
        summary: None,
        project_dir: None,
        created_at: None,
        last_active_at: Some(1),
        source_path: Some(format!("sqlite:s{i}")),
        resume_command: None,
    }
}

fn msg(role: &str, content: String) -> SessionMessage {
    SessionMessage {
        role: role.into(),
        content,
        ts: None,
    }
}

fn corpus(source: &str) -> Vec<SessionMessage> {
    let n: usize = source.trim_start_matches("sqlite:s").parse().unwrap_or(0);
    let words = [
        "refactor",
        "database",
        "migration",
        "frontend",
        "parser",
        "network",
        "timeout",
    ];
    (0..20)
        .map(|m| {
            msg(
                if m % 2 == 0 { "user" } else { "assistant" },
                format!(
                    "Message {m} of session {n}: look at the {} code and the {} tests",
                    words[(n + m) % words.len()],
                    words[(n * 3 + m) % words.len()]
                ),
            )
        })
        .collect()
}

fn search(c: &mut Criterion) {
    let db = Database::memory().expect("memory db");
    let sessions: Vec<SessionMeta> = (0..1000).map(meta).collect();
    sync_search_index(&db, &sessions, |_, p| Ok(corpus(p))).expect("index");
    let mut group = c.benchmark_group("search");
    group.sample_size(20);
    group.bench_function("warm_1000_sessions", |b| {
        b.iter(|| {
            sync_search_index(&db, &sessions, |_, p| Ok(corpus(p))).unwrap();
            black_box(search_sessions(&db, "database migration", 50).unwrap())
        })
    });
    group.finish();
}

fn export(c: &mut Criterion) {
    let chunk = "The updated function with Bearer abcdefgh12345678 removed validates <input> & returns early. ";
    let mut messages = Vec::new();
    let mut size = 0;
    while size < 5 * 1024 * 1024 {
        let content = chunk.repeat(40);
        size += content.len();
        messages.push(msg("assistant", content));
    }
    let header = ExportHeader {
        title: "Bench".into(),
        provider_id: "claude".into(),
        session_id: "bench".into(),
        project_dir: None,
        exported_at: "2026-01-01 00:00:00".into(),
    };
    let mut group = c.benchmark_group("export");
    group.sample_size(10);
    for (name, format) in [
        ("5mb_markdown", ExportFormat::Markdown),
        ("5mb_html", ExportFormat::Html),
    ] {
        group.bench_function(name, |b| {
            b.iter(|| black_box(render_export(format, &header, &messages, true)))
        });
    }
    group.finish();
}

criterion_group!(benches, search, export);
criterion_main!(benches);
