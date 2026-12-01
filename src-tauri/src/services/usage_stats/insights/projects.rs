//! Per-project cost attribution (USE-F2).
//!
//! `proxy_request_logs.project` holds the working directory a request was
//! made from. It is filled by session id, which covers both session-log rows
//! and proxy rows of the same conversation:
//!
//! - Claude Code: the `cwd` field of the session JSONL, falling back to the
//!   `projects/<slug>/` folder name (the slug is a lossy encoding of the path).
//! - Codex: `session_meta.payload.cwd`; rows are keyed by the thread id.
//! - Gemini CLI: `tmp/<hash>/.project_root` when present, else `gemini:<hash>`
//!   (the folder name is a hash of the path and cannot be reversed).
//! - OpenCode: `session.directory` in its SQLite store.
//!
//! Limits: proxy rows without a session id (or whose client never writes a
//! session file CC Switch reads) stay unattributed, and rolled-up history has
//! no project dimension, so the "By project" table only covers the detailed
//! log retention window.

use super::{detail_clause, nanos_to_usd_string, param_refs, UsageScope};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::sql_helpers::fresh_input_sql;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// How many leading lines of a Claude session file are searched for `cwd`.
const CLAUDE_CWD_SCAN_LINES: usize = 64;
/// How many leading lines of a Codex rollout are searched for `session_meta`.
const CODEX_META_SCAN_LINES: usize = 16;

/// One row of the "By project" table.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStats {
    /// Full working directory; `None` groups requests without a project.
    pub project: Option<String>,
    /// Last path component (or the whole label when it is not a path).
    pub display_name: Option<String>,
    pub request_count: u64,
    pub session_count: u64,
    pub total_tokens: u64,
    pub total_cost: String,
    pub last_used_at: i64,
}

/// Set `project` on every unattributed row of `session_id`.
pub(crate) fn attribute_session(
    conn: &Connection,
    session_id: &str,
    project: &str,
) -> rusqlite::Result<usize> {
    let project = project.trim();
    if session_id.is_empty() || project.is_empty() {
        return Ok(0);
    }
    conn.execute(
        "UPDATE proxy_request_logs SET project = ?2
         WHERE session_id = ?1 AND project IS NULL",
        params![session_id, project],
    )
}

/// Whether any row of `session_id` still lacks a project (uses the
/// `session_id` index, so it is cheap enough to ask per session file).
pub(crate) fn has_unattributed(conn: &Connection, session_id: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM proxy_request_logs
         WHERE session_id = ?1 AND project IS NULL LIMIT 1",
        [session_id],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

/// Last component of a path-like label (`/a/b/` → `b`, `C:\x\y` → `y`).
pub fn project_display_name(project: &str) -> String {
    let trimmed = project.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(project)
        .to_string()
}

/// Project of a Claude Code session file: the first `cwd` in its leading
/// lines, else the `projects/<slug>` folder it lives in.
pub(crate) fn claude_project_for_file(file: &Path, projects_dir: &Path) -> Option<String> {
    if let Ok(f) = std::fs::File::open(file) {
        for line in BufReader::new(f)
            .lines()
            .take(CLAUDE_CWD_SCAN_LINES)
            .map_while(Result::ok)
        {
            if !line.contains("\"cwd\"") {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                if let Some(cwd) = v.get("cwd").and_then(|c| c.as_str()) {
                    if !cwd.trim().is_empty() {
                        return Some(cwd.to_string());
                    }
                }
            }
        }
    }
    let rel = file.strip_prefix(projects_dir).ok()?;
    let slug = rel.components().next()?.as_os_str().to_string_lossy();
    // A file directly under projects/ has no project folder
    (rel.components().count() > 1 && !slug.is_empty()).then(|| slug.to_string())
}

/// Attribute Claude Code sessions. Session files are named `<sessionId>.jsonl`
/// (subagent files carry their parent's id inside and are covered by it); a
/// file is only opened when its session still has unattributed rows.
pub(crate) fn attribute_claude_projects(db: &Database, projects_dir: &Path, files: &[PathBuf]) {
    for file in files {
        let Some(session_id) = file.file_stem().map(|s| s.to_string_lossy().to_string()) else {
            continue;
        };
        {
            let conn = match db.conn.lock() {
                Ok(c) => c,
                Err(_) => return,
            };
            if !has_unattributed(&conn, &session_id) {
                continue;
            }
        }
        let Some(project) = claude_project_for_file(file, projects_dir) else {
            continue;
        };
        if let Ok(conn) = db.conn.lock() {
            if let Err(e) = attribute_session(&conn, &session_id, &project) {
                log::debug!("[USE-F2] attribute claude session {session_id} failed: {e}");
            }
        }
    }
}

/// `(thread_id, cwd)` from the leading `session_meta` line of a Codex rollout.
pub(crate) fn codex_session_meta(file: &Path) -> Option<(String, String)> {
    let f = std::fs::File::open(file).ok()?;
    for line in BufReader::new(f)
        .lines()
        .take(CODEX_META_SCAN_LINES)
        .map_while(Result::ok)
    {
        if !line.contains("\"session_meta\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let payload = v.get("payload")?;
        let id = payload
            .get("id")
            .or_else(|| payload.get("thread_id"))
            .or_else(|| payload.get("session_id"))
            .and_then(|x| x.as_str())?;
        let cwd = payload.get("cwd").and_then(|x| x.as_str())?;
        if cwd.trim().is_empty() {
            return None;
        }
        return Some((id.to_string(), cwd.to_string()));
    }
    None
}

/// Codex rollouts end in the thread id (`rollout-<time>-<uuid>.jsonl`).
fn codex_thread_id_from_name(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_string_lossy();
    let candidate = stem.get(stem.len().checked_sub(36)?..)?;
    (candidate.len() == 36 && candidate.chars().filter(|c| *c == '-').count() == 4)
        .then(|| candidate.to_string())
}

pub(crate) fn attribute_codex_projects(db: &Database, files: &[PathBuf]) {
    for file in files {
        if let Some(id) = codex_thread_id_from_name(file) {
            let Ok(conn) = db.conn.lock() else { return };
            if !has_unattributed(&conn, &id) {
                continue;
            }
        }
        let Some((thread_id, cwd)) = codex_session_meta(file) else {
            continue;
        };
        if let Ok(conn) = db.conn.lock() {
            if let Err(e) = attribute_session(&conn, &thread_id, &cwd) {
                log::debug!("[USE-F2] attribute codex thread {thread_id} failed: {e}");
            }
        }
    }
}

/// Project label for a Gemini CLI `tmp/<hash>/chats/<file>`: the
/// `.project_root` file newer CLIs write, else `gemini:<hash prefix>`.
pub(crate) fn gemini_project_for_file(file: &Path) -> Option<String> {
    let hash_dir = file.parent()?.parent()?;
    if let Ok(root) = std::fs::read_to_string(hash_dir.join(".project_root")) {
        let root = root.trim();
        if !root.is_empty() {
            return Some(root.to_string());
        }
    }
    let hash = hash_dir.file_name()?.to_string_lossy();
    let short: String = hash.chars().take(12).collect();
    (!short.is_empty()).then(|| format!("gemini:{short}"))
}

/// Attribute OpenCode sessions from `session.directory` (when the column
/// exists in the user's OpenCode version).
pub(crate) fn attribute_opencode_projects(
    db: &Database,
    opencode: &Connection,
    session_ids: Option<&[String]>,
) {
    let has_directory = opencode
        .prepare("SELECT directory FROM session LIMIT 0")
        .is_ok();
    if !has_directory {
        return;
    }
    let rows: Vec<(String, String)> = (|| -> rusqlite::Result<Vec<(String, String)>> {
        let mut stmt = opencode.prepare(
            "SELECT id, directory FROM session
             WHERE directory IS NOT NULL AND directory != ''",
        )?;
        let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        mapped.collect()
    })()
    .unwrap_or_default();
    let Ok(conn) = db.conn.lock() else { return };
    for (id, dir) in rows {
        if session_ids.is_some_and(|only| !only.contains(&id)) {
            continue;
        }
        if let Err(e) = attribute_session(&conn, &id, &dir) {
            log::debug!("[USE-F2] attribute opencode session {id} failed: {e}");
            return;
        }
    }
}

impl Database {
    /// Cost and usage grouped by project for the dashboard scope (USE-F2).
    pub fn get_project_stats(&self, scope: &UsageScope) -> Result<Vec<ProjectStats>, AppError> {
        let conn = lock_conn!(self.conn);
        let d = detail_clause(scope, false);
        let fresh = fresh_input_sql("l");
        let sql = format!(
            "SELECT l.project, COUNT(*), COUNT(DISTINCT l.session_id),
                    COALESCE(SUM({fresh} + l.output_tokens + l.cache_read_tokens + l.cache_creation_tokens), 0),
                    COALESCE(SUM(l.total_cost_nanos), 0), MAX(l.created_at)
             FROM proxy_request_logs l {join} {where_clause}
             GROUP BY l.project
             ORDER BY 5 DESC, 2 DESC",
            join = d.join,
            where_clause = d.where_clause,
        );
        let mut stmt = conn.prepare(&sql)?;
        let refs = param_refs(&d.params);
        let rows = stmt.query_map(refs.as_slice(), |r| {
            let project: Option<String> = r.get(0)?;
            Ok(ProjectStats {
                display_name: project.as_deref().map(project_display_name),
                project,
                request_count: r.get::<_, i64>(1)?.max(0) as u64,
                session_count: r.get::<_, i64>(2)?.max(0) as u64,
                total_tokens: r.get::<_, i64>(3)?.max(0) as u64,
                total_cost: nanos_to_usd_string(r.get::<_, i64>(4)?),
                last_used_at: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(conn: &Connection, id: &str, session: Option<&str>, source: &str, cost: &str) {
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, input_tokens, output_tokens,
                total_cost_usd, latency_ms, status_code, created_at, data_source, session_id
            ) VALUES (?1, 'p', 'claude', 'm', 10, 5, ?4, 1, 200, ?5, ?3, ?2)",
            params![id, session, source, cost, chrono::Utc::now().timestamp()],
        )
        .unwrap();
    }

    #[test]
    fn session_attribution_covers_proxy_and_session_rows_once() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        insert(&conn, "proxy-1", Some("s1"), "proxy", "0.5");
        insert(&conn, "sess-1", Some("s1"), "session_log", "0.25");
        insert(&conn, "other", Some("s2"), "proxy", "1");
        insert(&conn, "nosession", None, "proxy", "2");

        assert!(has_unattributed(&conn, "s1"));
        assert_eq!(attribute_session(&conn, "s1", "/work/app").unwrap(), 2);
        assert!(!has_unattributed(&conn, "s1"));
        // An existing attribution is never overwritten
        assert_eq!(attribute_session(&conn, "s1", "/elsewhere").unwrap(), 0);
        drop(conn);

        let stats = db.get_project_stats(&UsageScope::default()).unwrap();
        let app = stats
            .iter()
            .find(|s| s.project.as_deref() == Some("/work/app"))
            .unwrap();
        assert_eq!(app.display_name.as_deref(), Some("app"));
        assert_eq!(app.request_count, 2);
        assert_eq!(app.session_count, 1);
        assert_eq!(app.total_cost, "0.750000");
        let unattributed = stats.iter().find(|s| s.project.is_none()).unwrap();
        assert_eq!(unattributed.request_count, 2);
        assert_eq!(unattributed.total_cost, "3.000000");
        // Sorted by cost
        assert!(stats[0].project.is_none());
    }

    #[test]
    fn claude_project_prefers_cwd_and_falls_back_to_the_slug() {
        let dir = tempfile::tempdir().unwrap();
        let projects = dir.path().join("projects");
        let slug = projects.join("-home-u-proj");
        std::fs::create_dir_all(&slug).unwrap();
        let with_cwd = slug.join("abc.jsonl");
        std::fs::write(
            &with_cwd,
            "{\"type\":\"summary\"}\n{\"type\":\"user\",\"cwd\":\"/home/u/proj\",\"sessionId\":\"abc\"}\n",
        )
        .unwrap();
        assert_eq!(
            claude_project_for_file(&with_cwd, &projects).as_deref(),
            Some("/home/u/proj")
        );
        let without = slug.join("def.jsonl");
        std::fs::write(&without, "{\"type\":\"assistant\"}\n").unwrap();
        assert_eq!(
            claude_project_for_file(&without, &projects).as_deref(),
            Some("-home-u-proj")
        );
    }

    #[test]
    fn claude_files_are_attributed_by_their_session_id() {
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            insert(&conn, "r1", Some("abc"), "session_log", "0.1");
        }
        let dir = tempfile::tempdir().unwrap();
        let projects = dir.path().join("projects");
        let slug = projects.join("-p");
        std::fs::create_dir_all(&slug).unwrap();
        let file = slug.join("abc.jsonl");
        std::fs::write(&file, "{\"cwd\":\"/p\",\"sessionId\":\"abc\"}\n").unwrap();
        attribute_claude_projects(&db, &projects, std::slice::from_ref(&file));
        let conn = db.conn.lock().unwrap();
        let project: Option<String> = conn
            .query_row(
                "SELECT project FROM proxy_request_logs WHERE request_id = 'r1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(project.as_deref(), Some("/p"));
    }

    #[test]
    fn codex_meta_and_names_are_parsed() {
        let dir = tempfile::tempdir().unwrap();
        let id = "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
        let file = dir
            .path()
            .join(format!("rollout-2026-01-01T00-00-00-{id}.jsonl"));
        std::fs::write(
            &file,
            format!(
                "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"/repo\"}}}}\n"
            ),
        )
        .unwrap();
        assert_eq!(codex_thread_id_from_name(&file).as_deref(), Some(id));
        assert_eq!(
            codex_session_meta(&file),
            Some((id.to_string(), "/repo".to_string()))
        );
    }

    #[test]
    fn gemini_project_uses_project_root_or_hash() {
        let dir = tempfile::tempdir().unwrap();
        let chats = dir.path().join("0123456789abcdef0123").join("chats");
        std::fs::create_dir_all(&chats).unwrap();
        let file = chats.join("session-1.json");
        assert_eq!(
            gemini_project_for_file(&file).as_deref(),
            Some("gemini:0123456789ab")
        );
        std::fs::write(
            dir.path()
                .join("0123456789abcdef0123")
                .join(".project_root"),
            "/src/site\n",
        )
        .unwrap();
        assert_eq!(gemini_project_for_file(&file).as_deref(), Some("/src/site"));
    }

    #[test]
    fn opencode_sessions_are_attributed_from_their_directory() {
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            insert(&conn, "o1", Some("ses_1"), "opencode_session", "0.1");
        }
        let oc = Connection::open_in_memory().unwrap();
        oc.execute_batch(
            "CREATE TABLE session (id TEXT, directory TEXT, time_updated INTEGER);
             INSERT INTO session VALUES ('ses_1', '/oc/proj', 1);",
        )
        .unwrap();
        attribute_opencode_projects(&db, &oc, None);
        let conn = db.conn.lock().unwrap();
        let project: Option<String> = conn
            .query_row(
                "SELECT project FROM proxy_request_logs WHERE request_id = 'o1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(project.as_deref(), Some("/oc/proj"));
    }

    #[test]
    fn display_name_handles_unix_windows_and_labels() {
        assert_eq!(project_display_name("/a/b/"), "b");
        assert_eq!(project_display_name("C:\\work\\site"), "site");
        assert_eq!(project_display_name("gemini:abc"), "gemini:abc");
    }
}
