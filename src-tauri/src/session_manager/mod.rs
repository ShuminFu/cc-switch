pub mod providers;
pub mod terminal;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use providers::{claude, codex, gemini, grokbuild, hermes, openclaw, opencode};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub provider_id: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_active_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_command: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ts: Option<i64>,
    /// The content was cut to keep the payload bounded (CCS-234).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    /// Set on the row that stands in for the messages left out of a session
    /// too large to send in full: how many were left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omitted: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionRequest {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionOutcome {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn scan_sessions() -> Vec<SessionMeta> {
    let (r1, r2, r3, r4, r5, r6, r7) = std::thread::scope(|s| {
        let h1 = s.spawn(codex::scan_sessions);
        let h2 = s.spawn(claude::scan_sessions);
        let h3 = s.spawn(opencode::scan_sessions);
        let h4 = s.spawn(openclaw::scan_sessions);
        let h5 = s.spawn(gemini::scan_sessions);
        let h6 = s.spawn(hermes::scan_sessions);
        let h7 = s.spawn(grokbuild::scan_sessions);
        (
            h1.join().unwrap_or_default(),
            h2.join().unwrap_or_default(),
            h3.join().unwrap_or_default(),
            h4.join().unwrap_or_default(),
            h5.join().unwrap_or_default(),
            h6.join().unwrap_or_default(),
            h7.join().unwrap_or_default(),
        )
    });

    let mut sessions = Vec::new();
    sessions.extend(r1);
    sessions.extend(r2);
    sessions.extend(r3);
    sessions.extend(r4);
    sessions.extend(r5);
    sessions.extend(r6);
    sessions.extend(r7);

    sessions.sort_by(|a, b| {
        let a_ts = a.last_active_at.or(a.created_at).unwrap_or(0);
        let b_ts = b.last_active_at.or(b.created_at).unwrap_or(0);
        b_ts.cmp(&a_ts)
    });

    sessions
}

pub fn load_messages(provider_id: &str, source_path: &str) -> Result<Vec<SessionMessage>, String> {
    load_all_messages(provider_id, source_path).map(providers::utils::cap_session_messages)
}

fn load_all_messages(provider_id: &str, source_path: &str) -> Result<Vec<SessionMessage>, String> {
    // SQLite sessions use a "sqlite:" prefixed source_path. Like delete, load
    // only reads the provider's own database (CCS-235).
    if provider_id == "opencode" && source_path.starts_with("sqlite:") {
        opencode::resolve_sqlite_source(source_path)?;
        return opencode::load_messages_sqlite(source_path);
    }
    if provider_id == "hermes" && source_path.starts_with("sqlite:") {
        hermes::resolve_sqlite_source(source_path)?;
        return hermes::load_messages_sqlite(source_path);
    }

    // Any other source must lie under the provider's session roots; it is
    // checked before anything is opened (CCS-235).
    let roots = provider_roots(provider_id)?;
    let (_, path) = validate_source(provider_id, Path::new(source_path), &roots)?;
    match provider_id {
        "codex" => codex::load_messages(&path),
        "claude" => claude::load_messages(&path),
        "opencode" => opencode::load_messages(&path),
        "openclaw" => openclaw::load_messages(&path),
        "gemini" => gemini::load_messages(&path),
        "grokbuild" => grokbuild::load_messages(&path),
        "hermes" => hermes::load_messages(&path),
        _ => Err(format!("Unsupported provider: {provider_id}")),
    }
}

pub fn delete_session(
    provider_id: &str,
    session_id: &str,
    source_path: &str,
) -> Result<bool, String> {
    // SQLite sessions bypass the file-based deletion path
    if provider_id == "opencode" && source_path.starts_with("sqlite:") {
        return opencode::delete_session_sqlite(session_id, source_path);
    }
    if provider_id == "hermes" && source_path.starts_with("sqlite:") {
        return hermes::delete_session_sqlite(session_id, source_path);
    }

    let roots = provider_roots(provider_id)?;
    delete_session_with_roots(provider_id, session_id, Path::new(source_path), &roots)
}

pub fn delete_sessions(requests: &[DeleteSessionRequest]) -> Vec<DeleteSessionOutcome> {
    collect_delete_session_outcomes(requests, |request| {
        delete_session(
            &request.provider_id,
            &request.session_id,
            &request.source_path,
        )
    })
}

fn delete_session_with_roots(
    provider_id: &str,
    session_id: &str,
    source_path: &Path,
    roots: &[PathBuf],
) -> Result<bool, String> {
    let (root, source) = validate_source(provider_id, source_path, roots)?;
    match provider_id {
        "codex" => codex::delete_session(&root, &source, session_id),
        "claude" => claude::delete_session(&root, &source, session_id),
        "opencode" => opencode::delete_session(&root, &source, session_id),
        "openclaw" => openclaw::delete_session(&root, &source, session_id),
        "gemini" => gemini::delete_session(&root, &source, session_id),
        "grokbuild" => grokbuild::delete_session(&root, &source, session_id),
        "hermes" => hermes::delete_session(&root, &source, session_id),
        _ => Err(format!("Unsupported provider: {provider_id}")),
    }
}

/// Resolve `source_path` (symlinks included) and require it to lie under one
/// of the provider's session roots. Returns the canonical root and source.
fn validate_source(
    provider_id: &str,
    source_path: &Path,
    roots: &[PathBuf],
) -> Result<(PathBuf, PathBuf), String> {
    let validated_source = canonicalize_existing_path(source_path, "session source")?;

    let mut saw_existing_root = false;
    for root in roots {
        if !root.exists() {
            continue;
        }

        saw_existing_root = true;
        let validated_root = canonicalize_existing_path(root, "session root")?;
        if validated_source.starts_with(&validated_root) {
            return Ok((validated_root, validated_source));
        }
    }

    if !saw_existing_root {
        return Err(format!(
            "Session root not found for provider {provider_id}: {}",
            roots
                .first()
                .map(|root| root.display().to_string())
                .unwrap_or_else(|| "<none>".to_string())
        ));
    }

    Err(format!(
        "Session source path is outside provider roots: {}",
        source_path.display()
    ))
}

fn provider_roots(provider_id: &str) -> Result<Vec<PathBuf>, String> {
    let roots = match provider_id {
        "codex" => codex::session_roots(),
        "claude" => vec![crate::config::get_claude_config_dir().join("projects")],
        "opencode" => vec![opencode::get_opencode_data_dir()],
        "openclaw" => vec![crate::openclaw_config::get_openclaw_dir().join("agents")],
        "gemini" => vec![crate::gemini_config::get_gemini_dir().join("tmp")],
        "grokbuild" => grokbuild::session_roots(),
        "hermes" => vec![crate::hermes_config::get_hermes_dir().join("sessions")],
        _ => return Err(format!("Unsupported provider: {provider_id}")),
    };

    Ok(roots)
}

fn canonicalize_existing_path(path: &Path, label: &str) -> Result<PathBuf, String> {
    if !path.exists() {
        return Err(format!("{label} not found: {}", path.display()));
    }

    path.canonicalize()
        .map_err(|e| format!("Failed to resolve {label} {}: {e}", path.display()))
}

fn collect_delete_session_outcomes<F>(
    requests: &[DeleteSessionRequest],
    mut deleter: F,
) -> Vec<DeleteSessionOutcome>
where
    F: FnMut(&DeleteSessionRequest) -> Result<bool, String>,
{
    requests
        .iter()
        .map(|request| match deleter(request) {
            Ok(true) => DeleteSessionOutcome {
                provider_id: request.provider_id.clone(),
                session_id: request.session_id.clone(),
                source_path: request.source_path.clone(),
                success: true,
                error: None,
            },
            Ok(false) => DeleteSessionOutcome {
                provider_id: request.provider_id.clone(),
                session_id: request.session_id.clone(),
                source_path: request.source_path.clone(),
                success: false,
                error: Some("Session was not deleted".to_string()),
            },
            Err(error) => DeleteSessionOutcome {
                provider_id: request.provider_id.clone(),
                session_id: request.session_id.clone(),
                source_path: request.source_path.clone(),
                success: false,
                error: Some(error),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_codex_session(path: &Path, session_id: &str) {
        std::fs::write(
            path,
            format!(
                "{{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{session_id}\",\"cwd\":\"/tmp/project\"}}}}\n\
                 {{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":\"hello\"}}}}\n",
            ),
        )
        .expect("write source");
    }

    #[test]
    fn accepts_source_path_under_any_allowed_provider_root() {
        let active_root = tempdir().expect("active root");
        let archived_root = tempdir().expect("archived root");
        let source = archived_root.path().join("session.jsonl");
        write_codex_session(&source, "archived-session");

        let deleted = delete_session_with_roots(
            "codex",
            "archived-session",
            &source,
            &[
                active_root.path().to_path_buf(),
                archived_root.path().to_path_buf(),
            ],
        )
        .expect("delete archived session");

        assert!(deleted);
        assert!(!source.exists());
    }

    #[test]
    fn rejects_source_path_outside_provider_root() {
        let root = tempdir().expect("tempdir");
        let outside = tempdir().expect("tempdir");
        let source = outside.path().join("session.jsonl");
        std::fs::write(&source, "{}").expect("write source");

        let err =
            delete_session_with_roots("codex", "session-1", &source, &[root.path().to_path_buf()])
                .expect_err("expected outside-root path to be rejected");

        assert!(err.contains("outside provider roots"));
    }

    #[test]
    fn rejects_missing_source_path() {
        let root = tempdir().expect("tempdir");
        let missing = root.path().join("missing.jsonl");

        let err =
            delete_session_with_roots("codex", "session-1", &missing, &[root.path().to_path_buf()])
                .expect_err("expected missing source path to fail");

        assert!(err.contains("session source not found"));
    }

    #[test]
    fn batch_delete_collects_successes_and_failures_in_order() {
        let requests = vec![
            DeleteSessionRequest {
                provider_id: "codex".to_string(),
                session_id: "s1".to_string(),
                source_path: "/tmp/s1".to_string(),
            },
            DeleteSessionRequest {
                provider_id: "claude".to_string(),
                session_id: "s2".to_string(),
                source_path: "/tmp/s2".to_string(),
            },
            DeleteSessionRequest {
                provider_id: "gemini".to_string(),
                session_id: "s3".to_string(),
                source_path: "/tmp/s3".to_string(),
            },
        ];

        let outcomes = collect_delete_session_outcomes(&requests, |request| {
            match request.session_id.as_str() {
                "s1" => Ok(true),
                "s2" => Err("boom".to_string()),
                _ => Ok(false),
            }
        });

        assert_eq!(outcomes.len(), 3);
        assert!(outcomes[0].success);
        assert_eq!(outcomes[0].error, None);
        assert!(!outcomes[1].success);
        assert_eq!(outcomes[1].error.as_deref(), Some("boom"));
        assert!(!outcomes[2].success);
        assert_eq!(
            outcomes[2].error.as_deref(),
            Some("Session was not deleted")
        );
    }

    type FileLoader = fn(&Path) -> Result<Vec<SessionMessage>, String>;
    type SqliteLoader = fn(&str) -> Result<Vec<SessionMessage>, String>;

    /// Run a loader on its own thread so that one that never returns fails the
    /// test instead of hanging it (CCS-234).
    fn load_promptly(
        load: impl FnOnce() -> Result<Vec<SessionMessage>, String> + Send + 'static,
    ) -> Result<Vec<SessionMessage>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(load());
        });
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .expect("the loader did not return within 10 seconds")
    }

    #[test]
    fn every_message_loader_fails_promptly_on_a_directory() {
        let temp = tempdir().expect("tempdir");
        let dir = temp.path().join("session.jsonl");
        std::fs::create_dir(&dir).expect("create directory source");
        // Grok Build's source is summary.json; it reads the chat next to it.
        let grok = temp.path().join("grok");
        std::fs::create_dir_all(grok.join("summary.json")).expect("create grok summary dir");
        std::fs::create_dir_all(grok.join("chat_history.jsonl")).expect("create grok chat dir");

        let file_loaders: [(&str, FileLoader, PathBuf); 6] = [
            ("claude", claude::load_messages, dir.clone()),
            ("codex", codex::load_messages, dir.clone()),
            ("hermes", hermes::load_messages, dir.clone()),
            ("openclaw", openclaw::load_messages, dir.clone()),
            ("gemini", gemini::load_messages, dir.clone()),
            (
                "grokbuild",
                grokbuild::load_messages,
                grok.join("summary.json"),
            ),
        ];
        for (provider, load, path) in file_loaders {
            let result = load_promptly(move || load(&path));
            assert!(result.is_err(), "{provider} loaded a directory: {result:?}");
        }

        // OpenCode's file source is a message directory by design; its SQLite
        // reference, like Hermes', must not take a directory either.
        let sqlite_loaders: [(&str, SqliteLoader, String); 2] = [
            (
                "opencode",
                opencode::load_messages_sqlite,
                format!("sqlite:{}:ses_1", dir.display()),
            ),
            (
                "hermes",
                hermes::load_messages_sqlite,
                format!("sqlite:{}#ses_1", dir.display()),
            ),
        ];
        for (provider, load, source) in sqlite_loaders {
            let result = load_promptly(move || load(&source));
            assert!(result.is_err(), "{provider} loaded a directory: {result:?}");
        }
    }

    #[test]
    fn jsonl_loaders_keep_the_lines_around_an_invalid_utf8_line() {
        let temp = tempdir().expect("tempdir");
        let cases: [(&str, FileLoader, &str); 5] = [
            (
                "claude",
                claude::load_messages,
                r#"{"message":{"role":"user","content":"TEXT"}}"#,
            ),
            (
                "codex",
                codex::load_messages,
                r#"{"type":"response_item","payload":{"type":"message","role":"user","content":"TEXT"}}"#,
            ),
            (
                "hermes",
                hermes::load_messages,
                r#"{"role":"user","content":"TEXT"}"#,
            ),
            (
                "openclaw",
                openclaw::load_messages,
                r#"{"type":"message","message":{"role":"user","content":"TEXT"}}"#,
            ),
            (
                "grokbuild",
                grokbuild::load_messages,
                r#"{"type":"user","content":"TEXT"}"#,
            ),
        ];

        for (provider, load, line) in cases {
            let dir = temp.path().join(provider);
            std::fs::create_dir(&dir).expect("create session dir");
            let mut bytes = Vec::new();
            bytes.extend_from_slice(line.replace("TEXT", "before").as_bytes());
            bytes.extend_from_slice(b"\n{\"role\":\"user\",\"content\":\"\xff\xfe\"}\n");
            bytes.extend_from_slice(line.replace("TEXT", "after").as_bytes());
            bytes.push(b'\n');
            // Grok Build's source is summary.json next to chat_history.jsonl.
            let (file, source) = if provider == "grokbuild" {
                (dir.join("chat_history.jsonl"), dir.join("summary.json"))
            } else {
                (dir.join("session.jsonl"), dir.join("session.jsonl"))
            };
            std::fs::write(&file, bytes).expect("write session");

            let contents = load(&source)
                .unwrap_or_else(|e| panic!("{provider}: {e}"))
                .into_iter()
                .map(|message| message.content)
                .collect::<Vec<_>>();
            assert_eq!(contents, ["before", "after"], "{provider}");
        }
    }

    #[test]
    #[serial_test::serial]
    fn a_10_mb_tool_result_comes_back_bounded_and_marked() {
        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let project = home.path().join(".claude").join("projects").join("big");
        std::fs::create_dir_all(&project).expect("create project dir");
        let source = project.join("session.jsonl");
        let huge = "x".repeat(10 * 1024 * 1024);
        let lines = [
            serde_json::json!({"message": {"role": "user", "content": "read the log"}}),
            serde_json::json!({"message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": huge}
            ]}}),
            serde_json::json!({"message": {"role": "assistant", "content": "done"}}),
        ];
        let body = lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>();
        std::fs::write(&source, body).expect("write session");

        let messages =
            load_messages("claude", &source.to_string_lossy()).expect("load big session");

        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].content, "read the log");
        assert!(!messages[0].truncated);
        assert_eq!(messages[1].role, "tool");
        assert!(messages[1].truncated);
        assert!(messages[1].content.ends_with('…'));
        assert!(messages[1].content.len() <= providers::utils::MESSAGE_MAX_BYTES + '…'.len_utf8());
        assert_eq!(messages[2].content, "done");
        let payload = serde_json::to_string(&messages).expect("serialize");
        assert!(
            payload.len() < 100 * 1024,
            "payload is {} bytes",
            payload.len()
        );
        assert_eq!(payload.matches("\"truncated\":true").count(), 1);
    }

    fn claude_line(text: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({"message": {"role": "user", "content": text}})
        )
    }

    #[test]
    #[serial_test::serial]
    fn load_messages_reads_only_sources_under_the_provider_roots() {
        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let project = home.path().join(".claude").join("projects").join("p");
        std::fs::create_dir_all(&project).expect("create project dir");
        let inside = project.join("inside.jsonl");
        std::fs::write(&inside, claude_line("inside")).expect("write inside");
        let outside_dir = home.path().join("outside");
        std::fs::create_dir_all(&outside_dir).expect("create outside dir");
        let outside = outside_dir.join("session.jsonl");
        std::fs::write(&outside, claude_line("secret")).expect("write outside");

        let loaded = load_messages("claude", &inside.to_string_lossy()).expect("load inside");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].content, "inside");

        let err = load_messages("claude", &outside.to_string_lossy())
            .expect_err("a file outside ~/.claude/projects is rejected");
        assert!(err.contains("outside provider roots"), "{err}");
        // `..` is resolved before the check, so this cannot climb out.
        let climbing = project
            .join("..")
            .join("..")
            .join("..")
            .join("outside")
            .join("session.jsonl");
        let err = load_messages("claude", &climbing.to_string_lossy())
            .expect_err("a path climbing out of the root is rejected");
        assert!(err.contains("outside provider roots"), "{err}");
        let err = load_messages("unknown", &inside.to_string_lossy())
            .expect_err("an unknown provider is rejected");
        assert!(err.contains("Unsupported provider"), "{err}");

        #[cfg(unix)]
        {
            let link = project.join("link.jsonl");
            std::os::unix::fs::symlink(&outside, &link).expect("symlink");
            let err = load_messages("claude", &link.to_string_lossy())
                .expect_err("a symlink out of the root is rejected");
            assert!(err.contains("outside provider roots"), "{err}");

            // Opening a FIFO for reading blocks until a writer shows up, so
            // this returns promptly only if the path is rejected unopened.
            let fifo = outside_dir.join("pipe.jsonl");
            let status = std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .expect("run mkfifo");
            assert!(status.success(), "mkfifo failed");
            let source = fifo.to_string_lossy().to_string();
            let err = load_promptly(move || load_messages("claude", &source))
                .expect_err("the FIFO is rejected");
            assert!(err.contains("outside provider roots"), "{err}");
        }
    }
}
