//! UX-07: full-text search over session message content.
//!
//! The session list's own search only covers metadata (title, summary,
//! directory, id). This scans the messages of every session for the query
//! terms (all must occur, case-insensitive) and returns one hit per matching
//! session with a short snippet around the first match.

use serde::Serialize;

use crate::session_manager::{SessionMessage, SessionMeta};

/// Characters of context on each side of the first match.
const SNIPPET_CONTEXT: usize = 60;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionSearchHit {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    pub snippet: String,
}

fn terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

/// A term the raw-file prefilter can test safely: JSON would store it
/// unescaped, so "not in the file" really means "not in any message".
fn prefilter_safe(term: &str) -> bool {
    term.chars()
        .all(|c| c.is_ascii() && !c.is_ascii_control() && c != '"' && c != '\\')
}

/// Up to `SNIPPET_CONTEXT` chars either side of the byte offset `at`.
fn snippet_around(text: &str, at: usize, len: usize) -> String {
    let start = text[..at]
        .char_indices()
        .rev()
        .nth(SNIPPET_CONTEXT.saturating_sub(1))
        .map(|(i, _)| i)
        .unwrap_or(0);
    let end_from = (at + len).min(text.len());
    let end = text[end_from..]
        .char_indices()
        .nth(SNIPPET_CONTEXT)
        .map(|(i, _)| end_from + i)
        .unwrap_or(text.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.push_str(
        &text[start..end]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    );
    if end < text.len() {
        out.push('…');
    }
    out
}

/// Finds `needle` (already lowercase) in `haystack` case-insensitively and
/// returns the byte offset and byte length of the match in `haystack`.
fn find_ci(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    let lower = haystack.to_lowercase();
    // Lowercasing can change byte lengths for some scripts; only map back
    // when it didn't, otherwise fall back to the start of the message.
    let pos = lower.find(needle)?;
    if lower.len() == haystack.len() {
        Some((pos, needle.len()))
    } else {
        Some((0, 0))
    }
}

/// Returns the sessions whose messages contain every term of `query`.
///
/// `load` reads one session's messages (injected for tests); `read_raw`
/// optionally returns the raw source file so sessions that cannot match are
/// skipped without parsing.
pub fn search_sessions<L, R>(
    sessions: &[SessionMeta],
    query: &str,
    limit: usize,
    load: L,
    read_raw: R,
) -> Vec<SessionSearchHit>
where
    L: Fn(&str, &str) -> Result<Vec<SessionMessage>, String>,
    R: Fn(&str) -> Option<String>,
{
    let terms = terms(query);
    if terms.is_empty() || limit == 0 {
        return Vec::new();
    }
    let can_prefilter = terms.iter().all(|t| prefilter_safe(t));
    let mut hits = Vec::new();
    for session in sessions {
        let Some(source_path) = session.source_path.as_deref() else {
            continue;
        };
        if can_prefilter {
            if let Some(raw) = read_raw(source_path) {
                let raw = raw.to_lowercase();
                if !terms.iter().all(|t| raw.contains(t.as_str())) {
                    continue;
                }
            }
        }
        let Ok(messages) = load(&session.provider_id, source_path) else {
            continue;
        };
        let all_text: String = messages
            .iter()
            .map(|m| m.content.to_lowercase())
            .collect::<Vec<_>>()
            .join("\n");
        if !terms.iter().all(|t| all_text.contains(t.as_str())) {
            continue;
        }
        let snippet = messages
            .iter()
            .find_map(|m| {
                find_ci(&m.content, &terms[0]).map(|(at, len)| snippet_around(&m.content, at, len))
            })
            .unwrap_or_default();
        hits.push(SessionSearchHit {
            provider_id: session.provider_id.clone(),
            session_id: session.session_id.clone(),
            source_path: source_path.to_string(),
            snippet,
        });
        if hits.len() >= limit {
            break;
        }
    }
    hits
}

/// Reads a file-backed session source; `None` for database-backed ones.
pub fn read_raw_source(source_path: &str) -> Option<String> {
    if source_path.starts_with("sqlite:") {
        return None;
    }
    let bytes = std::fs::read(source_path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn meta(id: &str) -> SessionMeta {
        SessionMeta {
            provider_id: "claude".into(),
            session_id: id.into(),
            title: None,
            summary: None,
            project_dir: None,
            created_at: None,
            last_active_at: None,
            source_path: Some(format!("/s/{id}.jsonl")),
            resume_command: None,
        }
    }

    fn msg(content: &str) -> SessionMessage {
        SessionMessage {
            role: "user".into(),
            content: content.into(),
            ts: None,
        }
    }

    fn store() -> HashMap<String, Vec<SessionMessage>> {
        HashMap::from([
            (
                "/s/a.jsonl".to_string(),
                vec![
                    msg("hello there"),
                    msg("Please refactor the Proxy server to use tokio"),
                ],
            ),
            ("/s/b.jsonl".to_string(), vec![msg("unrelated chatter")]),
            (
                "/s/c.jsonl".to_string(),
                vec![msg("proxy notes"), msg("tokio runtime")],
            ),
        ])
    }

    fn run(query: &str, limit: usize) -> Vec<SessionSearchHit> {
        let data = store();
        search_sessions(
            &[meta("a"), meta("b"), meta("c")],
            query,
            limit,
            |_, path| Ok(data.get(path).cloned().unwrap_or_default()),
            |_| None,
        )
    }

    #[test]
    fn finds_message_content_case_insensitively() {
        let hits = run("PROXY", 10);
        let ids: Vec<_> = hits.iter().map(|h| h.session_id.as_str()).collect();
        assert_eq!(ids, ["a", "c"]);
        assert!(hits[0].snippet.contains("Proxy server"));
    }

    #[test]
    fn every_term_must_occur_somewhere_in_the_session() {
        let ids: Vec<_> = run("proxy tokio", 10)
            .into_iter()
            .map(|h| h.session_id)
            .collect();
        assert_eq!(ids, ["a", "c"]);
        assert!(run("proxy chatter", 10).is_empty());
    }

    #[test]
    fn empty_query_and_limit() {
        assert!(run("   ", 10).is_empty());
        assert_eq!(run("proxy", 1).len(), 1);
    }

    #[test]
    fn raw_prefilter_skips_sessions_without_loading_them() {
        let data = store();
        let loaded = std::cell::RefCell::new(Vec::new());
        let hits = search_sessions(
            &[meta("a"), meta("b")],
            "tokio",
            10,
            |_, path| {
                loaded.borrow_mut().push(path.to_string());
                Ok(data.get(path).cloned().unwrap_or_default())
            },
            |path| {
                Some(if path.ends_with("a.jsonl") {
                    "...tokio...".to_string()
                } else {
                    "nothing".to_string()
                })
            },
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(*loaded.borrow(), vec!["/s/a.jsonl".to_string()]);
    }

    #[test]
    fn snippet_is_bounded_and_marks_truncation() {
        let long = format!("{} needle {}", "x".repeat(300), "y".repeat(300));
        let (at, len) = find_ci(&long, "needle").expect("match");
        let s = snippet_around(&long, at, len);
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert!(s.contains("needle"));
        assert!(s.chars().count() <= 2 * SNIPPET_CONTEXT + "needle".len() + 4);
    }

    #[test]
    fn snippet_handles_multibyte_text() {
        let text = "日本語のテキストで検索語を探します。".repeat(10);
        let (at, len) = find_ci(&text, "検索語").expect("match");
        let s = snippet_around(&text, at, len);
        assert!(s.contains("検索語"));
    }
}
