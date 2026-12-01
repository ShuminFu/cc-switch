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
        parts: Vec::new(),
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

/// AG-10 fixture: Edit, Write and Bash calls with their results, as Claude
/// Code writes them.
fn tool_session_jsonl(turns: usize) -> String {
    let mut body = String::new();
    for i in 0..turns {
        body.push_str(&format!(
            "{{\"type\":\"user\",\"sessionId\":\"abc-123\",\"timestamp\":\"2026-03-06T10:00:00Z\",\"message\":{{\"role\":\"user\",\"content\":\"step {i}: fix the parser\"}}}}\n"
        ));
        body.push_str(&format!(
            "{{\"type\":\"assistant\",\"timestamp\":\"2026-03-06T10:00:10Z\",\"message\":{{\"role\":\"assistant\",\"content\":[\
             {{\"type\":\"text\",\"text\":\"Editing step {i}\"}},\
             {{\"type\":\"tool_use\",\"id\":\"e{i}\",\"name\":\"Edit\",\"input\":{{\"file_path\":\"src/parser.rs\",\"old_string\":\"let a = {i};\",\"new_string\":\"let a = {i} + 1;\"}}}},\
             {{\"type\":\"tool_use\",\"id\":\"w{i}\",\"name\":\"Write\",\"input\":{{\"file_path\":\"notes/{i}.md\",\"content\":\"line one\\nline two\"}}}},\
             {{\"type\":\"tool_use\",\"id\":\"b{i}\",\"name\":\"Bash\",\"input\":{{\"command\":\"OPENAI_API_KEY=sk-proj-secret{i:08} cargo test\"}}}}]}}}}\n"
        ));
        body.push_str(&format!(
            "{{\"type\":\"user\",\"timestamp\":\"2026-03-06T10:00:20Z\",\"message\":{{\"role\":\"user\",\"content\":[\
             {{\"type\":\"tool_result\",\"tool_use_id\":\"b{i}\",\"content\":\"test result: ok. {i} passed\"}}]}}}}\n"
        ));
    }
    body
}

fn with_claude_session<T>(
    body: &str,
    f: impl FnOnce(&std::path::Path, &std::path::Path) -> T,
) -> T {
    let home = tempfile::tempdir().unwrap();
    let old = std::env::var_os("CC_SWITCH_TEST_HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    let dir = home.path().join(".claude/projects/-work-app");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("abc-123.jsonl");
    std::fs::write(&file, body).unwrap();
    let out = f(&file, home.path());
    match old {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
    out
}

#[test]
#[serial_test::serial]
fn export_includes_tool_calls_as_diffs_and_commands() {
    with_claude_session(&tool_session_jsonl(1), |file, home| {
        let messages =
            crate::session_manager::load_messages("claude", file.to_str().unwrap()).expect("load");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1].parts.len(), 4, "text + 3 tool calls");
        assert_eq!(messages[2].role, "tool");

        let md = render_markdown(&header(), &messages, true);
        assert!(md.contains("**Tool: Edit**"), "{md}");
        assert!(
            md.contains("```diff\n--- a/src/parser.rs\n+++ b/src/parser.rs\n@@ -1,1 +1,1 @@\n-let a = 0;\n+let a = 0 + 1;\n```"),
            "{md}"
        );
        assert!(md.contains("+++ b/notes/0.md\n@@ -0,0 +1,2 @@\n+line one\n+line two"));
        assert!(
            md.contains("```sh\n$ OPENAI_API_KEY=•••• cargo test\n```"),
            "{md}"
        );
        assert!(md.contains("**Tool result**\n\n```\ntest result: ok. 0 passed\n```"));
        assert!(!md.contains("sk-proj-secret"));

        let out = home.join("export.html");
        export_to_file(
            file.to_str().unwrap(),
            &header(),
            ExportFormat::Html,
            true,
            &out,
        )
        .unwrap();
        let html = std::fs::read_to_string(&out).unwrap();
        assert!(html.contains("<span class=\"del\">-let a = 0;</span>"));
        assert!(html.contains("<span class=\"add\">+let a = 0 + 1;</span>"));
        assert!(html.contains("<pre>$ OPENAI_API_KEY=•••• cargo test</pre>"));
        assert!(!html.contains("sk-proj-secret"));
    });
}

/// AG-10: the 5 MB export budget holds for sessions full of tool calls.
#[test]
#[serial_test::serial]
fn exporting_a_5mb_session_with_tool_calls_stays_in_budget() {
    let mut turns = 1000;
    let mut body = tool_session_jsonl(turns);
    while body.len() < 5 * 1024 * 1024 {
        turns *= 2;
        body = tool_session_jsonl(turns);
    }
    with_claude_session(&body, |file, home| {
        for format in [ExportFormat::Markdown, ExportFormat::Html] {
            let out = home.join(format!("export.{}", format.extension()));
            let started = Instant::now();
            let written =
                export_to_file(file.to_str().unwrap(), &header(), format, true, &out).unwrap();
            let elapsed = started.elapsed();
            eprintln!("{format:?} with tool calls: {written} bytes in {elapsed:?}");
            assert!(elapsed < EXPORT_BUDGET, "{format:?} took {elapsed:?}");
            let text = std::fs::read_to_string(&out).unwrap();
            assert!(text.contains("Tool: Bash"));
            assert!(!text.contains("sk-proj-secret"));
        }
    });
}
