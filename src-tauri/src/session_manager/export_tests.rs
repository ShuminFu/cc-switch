use std::time::{Duration, Instant};

/// UX-12 budget: 2 s for a 5 MB session in an optimised build. Unoptimised
/// test builds (and a busy test runner) are several times slower, so they
/// only guard against gross regressions; `cargo bench --features bench
/// --bench sessions` measures the real number.
const EXPORT_BUDGET: Duration = if cfg!(debug_assertions) {
    Duration::from_secs(10)
} else {
    Duration::from_secs(2)
};

use super::*;

fn header() -> ExportHeader {
    ExportHeader {
        title: "Fix <login> & tests".into(),
        provider_id: "claude".into(),
        session_id: "abc-123".into(),
        project_dir: Some("/work/app".into()),
        exported_at: "2026-11-30 10:00:00".into(),
    }
}

fn msg(role: &str, content: &str, ts: Option<i64>) -> SessionMessage {
    SessionMessage {
        role: role.into(),
        content: content.into(),
        ts,
    }
}

fn sample() -> Vec<SessionMessage> {
    vec![
        msg(
            "user",
            "Use OPENAI_API_KEY=sk-proj-abcdefghijkl please",
            Some(1_700_000_000_000),
        ),
        msg("assistant", "<script>alert(1)</script> done", None),
        msg("tool", "```\nnested fence\n```", None),
    ]
}

#[test]
fn markdown_has_header_roles_and_masks_secrets() {
    let md = render_markdown(&header(), &sample(), true);
    assert!(md.starts_with("# Fix <login> & tests\n"));
    assert!(md.contains("- Session: `abc-123`"));
    assert!(md.contains("- Secrets: masked"));
    assert!(md.contains("\n## User · "));
    assert!(md.contains("\n## Assistant\n"));
    assert!(!md.contains("abcdefghijkl"));
    assert!(md.contains("OPENAI_API_KEY=••••"));
    // Tool output is fenced with a fence longer than its own backticks.
    assert!(md.contains("````\n```\nnested fence\n```\n````"));
}

#[test]
fn unmasked_export_keeps_the_text() {
    let md = render_markdown(&header(), &sample(), false);
    assert!(md.contains("sk-proj-abcdefghijkl"));
    assert!(!md.contains("Secrets: masked"));
}

#[test]
fn html_is_self_contained_escaped_and_masked() {
    let html = render_html(&header(), &sample(), true);
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<title>Fix &lt;login&gt; &amp; tests</title>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script"));
    assert!(!html.contains("abcdefghijkl"));
    // No external resources.
    for needle in ["http://", "https://", "src=", "<link", "@import"] {
        assert!(!html.contains(needle), "{needle}");
    }
    assert!(html.contains("default-src 'none'"));
    assert_eq!(html.matches("<article").count(), 3);
    assert!(html.contains("<article class=\"user\">"));
    assert!(html.contains("<article class=\"other\">"));
}

#[test]
fn file_names_are_slugged() {
    assert_eq!(
        suggested_file_name(&header(), ExportFormat::Markdown),
        "claude-Fix-login-tests.md"
    );
    let mut h = header();
    h.title = "///".into();
    assert_eq!(
        suggested_file_name(&h, ExportFormat::Html),
        "claude-abc-123.html"
    );
}

/// UX-12 acceptance: exporting a 5 MB session completes in < 2 s.
#[test]
fn exporting_a_5mb_session_takes_under_two_seconds() {
    let chunk = "Here is the updated function with Bearer abcdefgh12345678 removed; \
                 it now validates <input> & returns early. ";
    let mut messages = Vec::new();
    let mut size = 0;
    let mut i = 0;
    while size < 5 * 1024 * 1024 {
        let content = chunk.repeat(40);
        size += content.len();
        messages.push(msg(
            if i % 2 == 0 { "user" } else { "assistant" },
            &content,
            Some(1_700_000_000_000 + i),
        ));
        i += 1;
    }
    for format in [ExportFormat::Markdown, ExportFormat::Html] {
        let started = Instant::now();
        let out = render(format, &header(), &messages, true);
        let elapsed = started.elapsed();
        eprintln!("{format:?}: {} bytes in {elapsed:?}", out.len());
        assert!(out.len() >= 4 * 1024 * 1024);
        assert!(!out.contains("abcdefgh12345678"));
        assert!(elapsed < EXPORT_BUDGET, "{format:?} took {elapsed:?}");
    }
}

/// End to end: a 5 MB Claude Code session file is read, masked, rendered and
/// written in < 2 s.
#[test]
#[serial_test::serial]
fn exporting_a_5mb_session_file_end_to_end() {
    let home = tempfile::tempdir().unwrap();
    let old = std::env::var_os("CC_SWITCH_TEST_HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    let dir = home.path().join(".claude/projects/-work-app");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("abc-123.jsonl");
    let mut body = String::new();
    let mut turn = 0;
    let text = "Please refactor the parser and keep OPENAI_API_KEY=sk-live-secret99 out of logs. "
        .repeat(20);
    let text = serde_json::to_string(&text).unwrap();
    while body.len() < 5 * 1024 * 1024 {
        body.push_str(&format!(
            "{{\"type\":\"user\",\"sessionId\":\"abc-123\",\"timestamp\":\"2026-03-06T10:00:00Z\",\"message\":{{\"role\":\"user\",\"content\":{text}}}}}\n"
        ));
        body.push_str(&format!(
            "{{\"type\":\"assistant\",\"timestamp\":\"2026-03-06T10:00:30Z\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"text\",\"text\":\"Done with step {turn}.\"}}]}}}}\n"
        ));
        turn += 1;
    }
    std::fs::write(&file, &body).unwrap();

    let out = home.path().join("export.html");
    let started = Instant::now();
    let written = export_to_file(
        file.to_str().unwrap(),
        &header(),
        ExportFormat::Html,
        true,
        &out,
    );
    let elapsed = started.elapsed();
    match old {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
    let written = written.expect("export");
    eprintln!("5 MB session exported ({written} bytes) in {elapsed:?}");
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.contains("Done with step 0."));
    assert!(!html.contains("sk-live-secret99"));
    assert!(elapsed < EXPORT_BUDGET, "took {elapsed:?}");
}
