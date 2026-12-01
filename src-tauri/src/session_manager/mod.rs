pub mod export;
pub mod index;
pub mod mask;
pub mod paths;
#[cfg(test)]
mod perf_tests;
pub mod provider;
pub mod providers;
pub mod resume;
pub mod sqlite_rows;
pub mod terminal;
pub mod trash;
pub mod watch_index;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub use provider::{ProviderScanResult, SessionProvider};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub provider_id: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub project_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub created_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_active_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub resume_command: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SessionMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub ts: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "DeleteSessionOptions"))]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionRequest {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    /// Skip the trash (CCS-722).
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub permanent: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "DeleteSessionResult"))]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionOutcome {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub error: Option<String>,
}

/// Status of the most recent scan, per provider (for the UI's error banner).
static LAST_SCAN_STATUS: Mutex<Vec<ProviderScanResult>> = Mutex::new(Vec::new());

/// Scan every registered provider, returning per-provider results.
pub fn scan_sessions_detailed() -> Vec<ProviderScanResult> {
    let results = provider::scan_providers(provider::registry());
    index::record_scan_results(&results);
    if let Ok(mut last) = LAST_SCAN_STATUS.lock() {
        *last = results
            .iter()
            .map(|r| ProviderScanResult {
                sessions: Vec::new(),
                ..r.clone()
            })
            .collect();
    }
    results
}

/// Per-provider status of the most recent scan (sessions omitted).
pub fn last_scan_status() -> Vec<ProviderScanResult> {
    LAST_SCAN_STATUS
        .lock()
        .map(|status| status.clone())
        .unwrap_or_default()
}

pub fn scan_sessions() -> Vec<SessionMeta> {
    let mut sessions: Vec<SessionMeta> = scan_sessions_detailed()
        .into_iter()
        .flat_map(|result| result.sessions)
        .collect();

    // Resume commands are (re)built centrally so user templates and `{cwd}`
    // apply uniformly to every provider.
    for session in &mut sessions {
        session.resume_command = provider::provider(&session.provider_id)
            .ok()
            .and_then(|p| p.resume_spec(&session.session_id, session.project_dir.as_deref()))
            .map(|spec| spec.command);
    }

    sessions.sort_by(|a, b| {
        let a_ts = a.last_active_at.or(a.created_at).unwrap_or(0);
        let b_ts = b.last_active_at.or(b.created_at).unwrap_or(0);
        b_ts.cmp(&a_ts)
    });

    sessions
}

pub fn load_messages(provider_id: &str, source_path: &str) -> Result<Vec<SessionMessage>, String> {
    let mut messages = provider::provider(provider_id)?.load_messages(source_path)?;
    if crate::settings::get_session_manager_settings().mask_secrets {
        for message in &mut messages {
            if let std::borrow::Cow::Owned(masked) = mask::mask_secrets(&message.content) {
                message.content = masked;
            }
        }
    }
    Ok(messages)
}

/// One page of a session transcript.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SessionMessagePage"))]
#[serde(rename_all = "camelCase")]
pub struct MessagePage {
    pub messages: Vec<SessionMessage>,
    pub total: usize,
    pub offset: usize,
    pub has_more: bool,
}

/// Paginated transcript loading: only `limit` messages starting at
/// `offset` are sent to the frontend.
pub fn load_messages_page(
    provider_id: &str,
    source_path: &str,
    offset: usize,
    limit: usize,
) -> Result<MessagePage, String> {
    let all = load_messages(provider_id, source_path)?;
    Ok(paginate(all, offset, limit))
}

fn paginate(all: Vec<SessionMessage>, offset: usize, limit: usize) -> MessagePage {
    let total = all.len();
    let offset = offset.min(total);
    let limit = limit.clamp(1, 1000);
    let messages: Vec<SessionMessage> = all.into_iter().skip(offset).take(limit).collect();
    let has_more = offset + messages.len() < total;
    MessagePage {
        messages,
        total,
        offset,
        has_more,
    }
}

/// Delete a session by moving it to the app trash (CCS-722); it can be
/// restored for `trash::RETENTION_DAYS` days. `permanent` skips the trash.
pub fn delete_session_with(
    provider_id: &str,
    session_id: &str,
    source_path: &str,
    permanent: bool,
) -> Result<bool, String> {
    let provider = provider::provider(provider_id)?;
    if !permanent {
        return trash::trash_session(
            provider,
            session_id,
            source_path,
            &trash::TrashMeta::default(),
        )
        .map(|_| true);
    }
    // SQLite-backed sessions bypass the file-based deletion path
    if let Some(result) = provider.delete_virtual_session(session_id, source_path) {
        return result;
    }

    let roots = provider.roots();
    delete_session_with_roots(provider_id, session_id, Path::new(source_path), &roots)
}

pub fn delete_sessions(requests: &[DeleteSessionRequest]) -> Vec<DeleteSessionOutcome> {
    collect_delete_session_outcomes(requests, |request| {
        delete_session_with(
            &request.provider_id,
            &request.session_id,
            &request.source_path,
            request.permanent,
        )
    })
}

fn delete_session_with_roots(
    provider_id: &str,
    session_id: &str,
    source_path: &Path,
    roots: &[PathBuf],
) -> Result<bool, String> {
    let (root, source) = validate_with_roots(provider_id, source_path, roots)?;
    provider::provider(provider_id)?.delete_session(&root, &source, session_id)
}

/// Canonical provider root containing `source_path`, and the canonical
/// source — the validation every delete performs.
pub(crate) fn validated_root_and_source(
    provider: &dyn SessionProvider,
    source_path: &Path,
) -> Result<(PathBuf, PathBuf), String> {
    validate_with_roots(provider.id(), source_path, &provider.roots())
}

fn validate_with_roots(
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
    fn paginate_slices_messages() {
        let all: Vec<SessionMessage> = (0..5)
            .map(|i| SessionMessage {
                role: "user".into(),
                content: format!("m{i}"),
                ts: None,
            })
            .collect();
        let page = paginate(all.clone(), 1, 2);
        assert_eq!(page.total, 5);
        assert_eq!(page.messages.len(), 2);
        assert_eq!(page.messages[0].content, "m1");
        assert!(page.has_more);
        let last = paginate(all.clone(), 4, 10);
        assert_eq!(last.messages.len(), 1);
        assert!(!last.has_more);
        let beyond = paginate(all, 99, 10);
        assert!(beyond.messages.is_empty());
        assert_eq!(beyond.offset, 5);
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
                permanent: false,
            },
            DeleteSessionRequest {
                provider_id: "claude".to_string(),
                session_id: "s2".to_string(),
                source_path: "/tmp/s2".to_string(),
                permanent: false,
            },
            DeleteSessionRequest {
                provider_id: "gemini".to_string(),
                session_id: "s3".to_string(),
                source_path: "/tmp/s3".to_string(),
                permanent: false,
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
