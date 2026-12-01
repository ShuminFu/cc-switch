use std::cell::Cell;
use std::time::{Duration, Instant};

/// UX-11 budget: 200 ms warm for 1,000 sessions in an optimised build;
/// unoptimised test builds only guard against gross regressions (see
/// `cargo bench --features bench --bench sessions`).
const SEARCH_BUDGET: Duration = if cfg!(debug_assertions) {
    Duration::from_millis(1000)
} else {
    Duration::from_millis(200)
};

use super::*;

fn meta(provider: &str, id: &str, path: &str, ts: i64) -> SessionMeta {
    SessionMeta {
        skipped_lines: None,
        provider_id: provider.into(),
        session_id: id.into(),
        title: None,
        summary: None,
        project_dir: None,
        created_at: None,
        last_active_at: Some(ts),
        source_path: Some(path.into()),
        resume_command: None,
    }
}

fn msg(role: &str, content: &str) -> SessionMessage {
    SessionMessage {
        role: role.into(),
        content: content.into(),
        ts: None,
        parts: Vec::new(),
    }
}

fn corpus(path: &str) -> Vec<SessionMessage> {
    match path {
        "sqlite:a" => vec![
            msg("user", "Please fix the flaky login test"),
            msg("assistant", "The login test races the token refresh."),
        ],
        "sqlite:b" => vec![
            msg("user", "部署脚本在生产环境失败了"),
            msg("user", "export OPENAI_API_KEY=sk-proj-abcdefghijklmnop"),
        ],
        _ => vec![msg("user", "nothing to see")],
    }
}

fn db() -> Database {
    Database::memory().expect("memory db")
}

#[test]
fn finds_substrings_and_cjk_with_marked_snippets() {
    let db = db();
    let sessions = vec![
        meta("claude", "s-a", "sqlite:a", 1),
        meta("codex", "s-b", "sqlite:b", 1),
    ];
    let report = sync(&db, &sessions, |_, p| Ok(corpus(p))).unwrap();
    assert_eq!(report.indexed, 2);

    let r = search(&db, "flaky", 10).unwrap();
    assert_eq!(r.hits.len(), 1);
    let hit = &r.hits[0];
    assert_eq!(hit.session_id, "s-a");
    assert_eq!(hit.provider_id, "claude");
    assert!(hit.snippet.contains("\u{1}flaky\u{2}"), "{}", hit.snippet);

    // Substring inside a word, case-insensitive, and several terms (AND).
    assert_eq!(search(&db, "LOGI", 10).unwrap().hits[0].match_count, 2);
    assert_eq!(search(&db, "login refresh", 10).unwrap().hits.len(), 1);
    assert!(search(&db, "login 部署", 10).unwrap().hits.is_empty());

    // CJK: trigram tokenizer, plus the LIKE path for two-character terms.
    assert_eq!(
        search(&db, "生产环境", 10).unwrap().hits[0].session_id,
        "s-b"
    );
    let short = search(&db, "部署", 10).unwrap();
    assert_eq!(short.hits.len(), 1);
    assert!(short.hits[0].snippet.contains("\u{1}部署\u{2}"));
}

#[test]
fn index_never_holds_secrets() {
    let db = db();
    sync(&db, &[meta("codex", "s-b", "sqlite:b", 1)], |_, p| {
        Ok(corpus(p))
    })
    .unwrap();
    assert!(search(&db, "abcdefghijklmnop", 10).unwrap().hits.is_empty());
    let hit = &search(&db, "OPENAI_API_KEY", 10).unwrap().hits[0];
    assert!(hit.snippet.contains("••••"), "{}", hit.snippet);
    assert!(!hit.snippet.contains("abcdefgh"));
}

#[test]
fn updates_are_incremental_and_prune_removed_sessions() {
    let db = db();
    let loads = Cell::new(0);
    let load = |_: &str, p: &str| {
        loads.set(loads.get() + 1);
        Ok(corpus(p))
    };
    let mut sessions = vec![
        meta("claude", "s-a", "sqlite:a", 1),
        meta("codex", "s-b", "sqlite:b", 1),
    ];
    sync(&db, &sessions, load).unwrap();
    assert_eq!(loads.get(), 2);

    // Nothing changed: nothing is re-read.
    assert_eq!(sync(&db, &sessions, load).unwrap(), SyncReport::default());
    assert_eq!(loads.get(), 2);

    // One session changed (new activity): only it is re-read.
    sessions[0].last_active_at = Some(2);
    assert_eq!(sync(&db, &sessions, load).unwrap().indexed, 1);
    assert_eq!(loads.get(), 3);

    // A session disappeared: its rows are dropped.
    sessions.remove(1);
    assert_eq!(sync(&db, &sessions, load).unwrap().removed, 1);
    assert!(search(&db, "生产环境", 10).unwrap().hits.is_empty());
    assert_eq!(status(&db).unwrap().indexed_sessions, 1);
}

#[test]
fn file_sessions_are_stamped_by_size_and_mtime() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("s.jsonl");
    std::fs::write(&file, "x").unwrap();
    let m = meta("claude", "s", file.to_str().unwrap(), 1);
    let first = stamp_for(&m).unwrap();
    std::fs::write(&file, "xyz").unwrap();
    assert_ne!(stamp_for(&m).unwrap(), first);
    assert!(stamp_for(&meta("claude", "s", "/does/not/exist", 1)).is_none());
}

#[test]
fn disabling_clears_the_index_and_stops_indexing() {
    let db = db();
    let sessions = vec![meta("claude", "s-a", "sqlite:a", 1)];
    sync(&db, &sessions, |_, p| Ok(corpus(p))).unwrap();
    assert!(status(&db).unwrap().enabled);

    let st = set_enabled(&db, false).unwrap();
    assert!(!st.enabled);
    assert_eq!(st.indexed_sessions, 0);
    assert!(search(&db, "flaky", 10).unwrap().hits.is_empty());
    // Sync is a no-op while disabled.
    assert_eq!(
        sync(&db, &sessions, |_, p| Ok(corpus(p))).unwrap(),
        SyncReport::default()
    );
    assert_eq!(status(&db).unwrap().indexed_sessions, 0);

    set_enabled(&db, true).unwrap();
    sync(&db, &sessions, |_, p| Ok(corpus(p))).unwrap();
    assert_eq!(search(&db, "flaky", 10).unwrap().hits.len(), 1);
}

#[test]
fn query_building_escapes_quotes_and_like_wildcards() {
    let (expr, like) = build_query(r#"say "hi" 1% a_"#);
    assert_eq!(expr.as_deref(), Some(r#""say" AND """hi""""#));
    assert_eq!(like, vec![r"%1\%%".to_string(), r"%a\_%".to_string()]);
    assert_eq!(build_query("   "), (None, Vec::new()));
}

/// UX-11 acceptance: searching 1,000 indexed sessions returns in < 200 ms
/// warm (index built, nothing changed). The warm time includes the
/// incremental sync check over all 1,000 sessions.
#[test]
fn search_over_1000_sessions_is_fast_when_warm() {
    let db = db();
    let words = [
        "refactor",
        "database",
        "migration",
        "frontend",
        "parser",
        "network",
        "timeout",
        "release",
        "pipeline",
        "benchmark",
        "provider",
        "session",
        "tokenizer",
        "cache",
    ];
    let sessions: Vec<SessionMeta> = (0..1000)
        .map(|i| meta("claude", &format!("s{i}"), &format!("sqlite:s{i}"), 1))
        .collect();
    let load = |_: &str, p: &str| {
        let n: usize = p.trim_start_matches("sqlite:s").parse().unwrap();
        Ok((0..20)
            .map(|m| {
                let w1 = words[(n + m) % words.len()];
                let w2 = words[(n * 7 + m * 3) % words.len()];
                msg(
                    if m % 2 == 0 { "user" } else { "assistant" },
                    &format!(
                        "Message {m} of session {n}: please look at the {w1} code and the {w2} \
                         tests, then explain what changed in module_{n}_{m} and why it matters."
                    ),
                )
            })
            .collect())
    };
    sync(&db, &sessions, load).unwrap();
    assert_eq!(status(&db).unwrap().indexed_sessions, 1000);
    // Warm-up query.
    search(&db, "tokenizer", 50).unwrap();

    for query in ["tokenizer", "module_999_19", "database code", "explain"] {
        // Best of three, so a busy test machine does not make this flaky.
        let elapsed = (0..3)
            .map(|_| {
                let started = Instant::now();
                sync(&db, &sessions, load).unwrap();
                let result = search(&db, query, 50).unwrap();
                assert!(!result.hits.is_empty(), "{query}");
                started.elapsed()
            })
            .min()
            .unwrap();
        eprintln!("warm search {query:?}: {elapsed:?}");
        assert!(
            elapsed < SEARCH_BUDGET,
            "warm search for {query:?} took {elapsed:?}"
        );
    }
}

#[test]
fn sql_dump_skips_the_index_and_restore_recreates_it() {
    let db = db();
    sync(&db, &[meta("claude", "s-a", "sqlite:a", 1)], |_, p| {
        Ok(corpus(p))
    })
    .unwrap();
    // An import must carry at least one provider.
    let provider = crate::provider::Provider::with_id(
        "p".into(),
        "P".into(),
        serde_json::json!({"env": {}}),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    let dump = db.export_sql_string().unwrap();
    assert!(!dump.contains("session_fts"), "index leaked into the dump");

    let other = Database::memory().unwrap();
    other.import_sql_string(&dump).unwrap();
    // The tables exist (empty) and indexing works after the restore.
    assert_eq!(status(&other).unwrap().indexed_sessions, 0);
    sync(&other, &[meta("claude", "s-a", "sqlite:a", 1)], |_, p| {
        Ok(corpus(p))
    })
    .unwrap();
    assert_eq!(search(&other, "flaky", 10).unwrap().hits.len(), 1);
}
