pub mod providers;
/// Session resume launchers; they live with the other terminal launchers (REF-05).
pub use crate::services::terminal::session as terminal;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::app_config::AppType;
use crate::apps::SessionHooks;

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

/// REF-21: the session hooks of the app whose id is `provider_id`.
fn session_hooks(provider_id: &str) -> Result<SessionHooks, String> {
    AppType::all()
        .find(|app| app.as_str() == provider_id)
        .and_then(|app| app.entry().sessions)
        .ok_or_else(|| format!("Unsupported provider: {provider_id}"))
}

pub fn scan_sessions() -> Vec<SessionMeta> {
    // Every app with a session store is scanned in parallel (REF-21: the set
    // comes from the registry).
    let scanners: Vec<fn() -> Vec<SessionMeta>> = AppType::all()
        .filter_map(|app| app.entry().sessions.map(|hooks| hooks.scan))
        .collect();
    let mut sessions: Vec<SessionMeta> = std::thread::scope(|s| {
        let handles: Vec<_> = scanners.iter().map(|scan| s.spawn(*scan)).collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_default())
            .collect()
    });

    sessions.sort_by(|a, b| {
        let a_ts = a.last_active_at.or(a.created_at).unwrap_or(0);
        let b_ts = b.last_active_at.or(b.created_at).unwrap_or(0);
        b_ts.cmp(&a_ts)
    });

    sessions
}

pub fn load_messages(provider_id: &str, source_path: &str) -> Result<Vec<SessionMessage>, String> {
    let hooks = session_hooks(provider_id)?;
    // SQLite sessions use a "sqlite:" prefixed source_path
    if let Some(sqlite) = hooks.sqlite.filter(|_| source_path.starts_with("sqlite:")) {
        return (sqlite.load_messages)(source_path);
    }
    (hooks.load_messages)(Path::new(source_path))
}

pub fn delete_session(
    provider_id: &str,
    session_id: &str,
    source_path: &str,
) -> Result<bool, String> {
    let hooks = session_hooks(provider_id)?;
    // SQLite sessions bypass the file-based deletion path
    if let Some(sqlite) = hooks.sqlite.filter(|_| source_path.starts_with("sqlite:")) {
        return (sqlite.delete)(session_id, source_path);
    }

    let roots = (hooks.roots)();
    delete_session_with_roots(
        &hooks,
        provider_id,
        session_id,
        Path::new(source_path),
        &roots,
    )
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
    hooks: &SessionHooks,
    provider_id: &str,
    session_id: &str,
    source_path: &Path,
    roots: &[PathBuf],
) -> Result<bool, String> {
    let (root, source) = resolve_under_roots(provider_id, source_path, roots)?;
    (hooks.delete)(&root, &source, session_id)
}

/// The canonical `(root, source)` when `source_path` lives under one of the
/// app's session `roots`; an error otherwise.
fn resolve_under_roots(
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

/// FEAT-16: the messages of a session that is about to be exported. Like
/// delete, the source must be one of the app's own sessions: a file under
/// its session roots, or a reference into its own session database.
pub fn load_messages_for_export(
    provider_id: &str,
    source_path: &str,
) -> Result<Vec<SessionMessage>, String> {
    let hooks = session_hooks(provider_id)?;
    let roots = (hooks.roots)();
    load_messages_for_export_with_roots(&hooks, provider_id, source_path, &roots)
}

fn load_messages_for_export_with_roots(
    hooks: &SessionHooks,
    provider_id: &str,
    source_path: &str,
    roots: &[PathBuf],
) -> Result<Vec<SessionMessage>, String> {
    if let Some(rest) = source_path.strip_prefix("sqlite:") {
        let sqlite = hooks
            .sqlite
            .ok_or_else(|| format!("Provider {provider_id} has no session database"))?;
        let db = (sqlite.db_path)();
        let db = db.to_string_lossy();
        let in_own_db = rest
            .strip_prefix(db.as_ref())
            .is_some_and(|tail| tail.starts_with(':') || tail.starts_with('#'));
        if !in_own_db {
            return Err(format!(
                "Session source is not in the {provider_id} session database"
            ));
        }
        return (sqlite.load_messages)(source_path);
    }
    let (_, source) = resolve_under_roots(provider_id, Path::new(source_path), roots)?;
    (hooks.load_messages)(&source)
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

    fn codex_hooks() -> SessionHooks {
        session_hooks("codex").expect("codex has sessions")
    }

    /// REF-21: the session browser covers the same apps it did when it
    /// dispatched on id strings, through the registry.
    #[test]
    fn session_hooks_come_from_the_registry() {
        let with_sessions: Vec<&str> = AppType::all()
            .filter(|app| session_hooks(app.as_str()).is_ok())
            .map(|app| app.entry().id)
            .collect();
        assert_eq!(
            with_sessions,
            [
                "claude",
                "codex",
                "gemini",
                "grokbuild",
                "opencode",
                "openclaw",
                "hermes"
            ]
        );
        let sqlite: Vec<&str> = AppType::all()
            .filter(|app| app.entry().sessions.is_some_and(|h| h.sqlite.is_some()))
            .map(|app| app.entry().id)
            .collect();
        assert_eq!(sqlite, ["opencode", "hermes"]);
        assert!(session_hooks("claude-desktop").is_err());
        assert!(load_messages("nope", "/tmp/x").is_err());
    }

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
            &codex_hooks(),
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

    /// FEAT-16: export reads only sessions under the app's roots.
    #[test]
    fn export_rejects_source_outside_provider_roots() {
        let base = tempdir().expect("base");
        let root = base.path().join("sessions");
        let outside = base.path().join("elsewhere");
        std::fs::create_dir_all(&root).expect("root");
        std::fs::create_dir_all(&outside).expect("outside");
        let inside = root.join("session.jsonl");
        write_codex_session(&inside, "inside");
        let foreign = outside.join("secrets.jsonl");
        write_codex_session(&foreign, "foreign");
        let roots = [root.clone()];
        let load = |source: &Path| {
            load_messages_for_export_with_roots(
                &codex_hooks(),
                "codex",
                &source.to_string_lossy(),
                &roots,
            )
        };

        assert!(!load(&inside).expect("inside root").is_empty());
        let err = load(&foreign).expect_err("outside root");
        assert!(err.contains("outside provider roots"), "{err}");
        // `..` cannot climb out of the root either.
        let climbing = root.join("..").join("elsewhere").join("secrets.jsonl");
        assert!(load(&climbing).is_err());
    }

    /// FEAT-16: a `sqlite:` source must point into the app's own database.
    #[test]
    fn export_rejects_foreign_sqlite_database() {
        let hooks = session_hooks("opencode").expect("opencode");
        let err = load_messages_for_export_with_roots(
            &hooks,
            "opencode",
            "sqlite:/tmp/elsewhere/other.db:ses_1",
            &[],
        )
        .expect_err("foreign db");
        assert!(err.contains("session database"), "{err}");
        let err = load_messages_for_export_with_roots(
            &codex_hooks(),
            "codex",
            "sqlite:/tmp/x.db:ses_1",
            &[],
        )
        .expect_err("codex has no db");
        assert!(err.contains("no session database"), "{err}");
    }

    #[test]
    fn rejects_source_path_outside_provider_root() {
        let root = tempdir().expect("tempdir");
        let outside = tempdir().expect("tempdir");
        let source = outside.path().join("session.jsonl");
        std::fs::write(&source, "{}").expect("write source");

        let err = delete_session_with_roots(
            &codex_hooks(),
            "codex",
            "session-1",
            &source,
            &[root.path().to_path_buf()],
        )
        .expect_err("expected outside-root path to be rejected");

        assert!(err.contains("outside provider roots"));
    }

    #[test]
    fn rejects_missing_source_path() {
        let root = tempdir().expect("tempdir");
        let missing = root.path().join("missing.jsonl");

        let err = delete_session_with_roots(
            &codex_hooks(),
            "codex",
            "session-1",
            &missing,
            &[root.path().to_path_buf()],
        )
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
}
