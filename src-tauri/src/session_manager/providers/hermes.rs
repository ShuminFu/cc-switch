use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Value;

use crate::hermes_config::get_hermes_dir;
use crate::session_manager::{SessionMessage, SessionMeta};

use super::utils::{
    extract_text, parse_timestamp_to_ms, read_head_tail_lines, read_jsonl_lines, truncate_summary,
    TITLE_MAX_CHARS,
};

const PROVIDER_ID: &str = "hermes";

fn get_hermes_db_path() -> PathBuf {
    get_hermes_dir().join("state.db")
}

fn get_hermes_sessions_dir() -> PathBuf {
    get_hermes_dir().join("sessions")
}

/// Scan sessions from both SQLite database and JSONL transcript files,
/// with SQLite taking precedence on ID conflicts.
pub fn scan_sessions() -> Vec<SessionMeta> {
    let sqlite_sessions = scan_sessions_sqlite();
    let jsonl_sessions = scan_sessions_jsonl();

    if sqlite_sessions.is_empty() {
        return jsonl_sessions;
    }
    if jsonl_sessions.is_empty() {
        return sqlite_sessions;
    }

    let sqlite_ids: std::collections::HashSet<String> = sqlite_sessions
        .iter()
        .map(|s| s.session_id.clone())
        .collect();

    let mut merged = sqlite_sessions;
    for s in jsonl_sessions {
        if !sqlite_ids.contains(&s.session_id) {
            merged.push(s);
        }
    }
    merged
}

// ── SQLite scanning ─────────────────────────────────────────────────

fn scan_sessions_sqlite() -> Vec<SessionMeta> {
    let db_path = get_hermes_db_path();
    if !db_path.exists() {
        return Vec::new();
    }

    let conn = match Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    // Check if sessions table exists
    let has_sessions: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='sessions'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);

    if !has_sessions {
        return Vec::new();
    }

    // Read only the columns the list needs (never system prompts or model
    // configs), so every session can be listed without a row cap (CCS-233).
    let available = get_table_columns(&conn, "sessions");
    let columns: Vec<String> = SESSION_LIST_COLUMNS
        .iter()
        .filter(|column| available.iter().any(|name| name == *column))
        .map(|column| column.to_string())
        .collect();
    if !columns.iter().any(|column| column == "id") {
        return Vec::new();
    }

    let mut select: Vec<String> = columns
        .iter()
        .map(|column| format!("\"{column}\""))
        .collect();
    let mut row_columns = columns.clone();
    if let Some(latest) = latest_message_select(&conn, &columns) {
        select.push(latest);
        row_columns.push(LAST_MESSAGE_AT.to_string());
    }
    let query = format!(
        "SELECT {} FROM sessions ORDER BY rowid DESC",
        select.join(", ")
    );
    let mut stmt = match conn.prepare(&query) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };

    let mut sessions = Vec::new();
    let rows = match stmt.query_map([], |row| Ok(row_to_json(row, &row_columns))) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };

    let db_source = format!("sqlite:{}", db_path.display());

    for row_result in rows.flatten() {
        if let Some(meta) = sqlite_row_to_session_meta(&row_result, &db_source) {
            sessions.push(meta);
        }
    }

    // Most recent activity first, whatever order the rows were inserted in.
    sessions.sort_by_key(|session| std::cmp::Reverse(session.last_active_at));
    sessions
}

/// Columns of Hermes' `sessions` table that the session list reads; the scan
/// selects the ones a given database has.
const SESSION_LIST_COLUMNS: &[&str] = &[
    "id",
    "title",
    "cwd",
    "directory",
    "started_at",
    "created_at",
    "ended_at",
    "updated_at",
];

/// Name the scan gives the latest message time of a session that has not
/// ended.
const LAST_MESSAGE_AT: &str = "last_message_at";

/// Columns of Hermes' `messages` table that may hold a message's time: Hermes
/// writes `timestamp`; `created_at` is the spelling this module also reads.
const MESSAGE_TIME_COLUMNS: &[&str] = &["timestamp", "created_at"];

/// SQL selecting the latest message time of each session that has no end
/// time yet, so a session started long ago but still in use sorts by its
/// latest activity rather than its start (CCS-233). Hermes indexes messages
/// by `(session_id, timestamp)`, so each lookup is an index seek. `None` when
/// the database has no messages table with a session id and a time column.
fn latest_message_select(conn: &Connection, session_columns: &[String]) -> Option<String> {
    let message_columns = get_table_columns(conn, "messages");
    let has = |columns: &[String], name: &str| columns.iter().any(|column| column == name);
    if !has(&message_columns, "session_id") {
        return None;
    }
    let time_column = MESSAGE_TIME_COLUMNS
        .iter()
        .find(|column| has(&message_columns, column))?;
    let latest = format!(
        "(SELECT MAX(m.\"{time_column}\") FROM messages m WHERE m.session_id = sessions.id)"
    );
    // The same end-time column `sqlite_row_to_session_meta` reads.
    let end_column = ["ended_at", "updated_at"]
        .into_iter()
        .find(|column| has(session_columns, column));
    Some(match end_column {
        Some(end) => {
            format!("CASE WHEN \"{end}\" IS NULL THEN {latest} END AS \"{LAST_MESSAGE_AT}\"")
        }
        None => format!("{latest} AS \"{LAST_MESSAGE_AT}\""),
    })
}

fn sqlite_row_to_session_meta(row: &Value, db_source: &str) -> Option<SessionMeta> {
    let obj = row.as_object()?;

    let session_id = obj.get("id").and_then(Value::as_str)?.to_string();

    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_summary(s, TITLE_MAX_CHARS).to_string());

    let cwd = obj
        .get("cwd")
        .or_else(|| obj.get("directory"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let started_at = obj
        .get("started_at")
        .or_else(|| obj.get("created_at"))
        .and_then(parse_timestamp_to_ms);

    let ended_at = obj
        .get("ended_at")
        .or_else(|| obj.get("updated_at"))
        .and_then(parse_timestamp_to_ms);

    // Set only while the session has not ended (see `latest_message_select`).
    let last_message_at = obj.get(LAST_MESSAGE_AT).and_then(parse_timestamp_to_ms);

    let source_path = format!("{}#{}", db_source, session_id);

    Some(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        session_id,
        title,
        summary: None,
        project_dir: cwd,
        created_at: started_at,
        last_active_at: ended_at.or(last_message_at.max(started_at)),
        source_path: Some(source_path),
        resume_command: None,
    })
}

/// A message time as stored in SQLite (epoch seconds or milliseconds, or an
/// RFC 3339 string) in milliseconds. Hermes writes `time.time()`, so REAL
/// seconds keep their fraction.
fn sqlite_time_to_ms(value: rusqlite::types::Value) -> Option<i64> {
    use rusqlite::types::Value as SqlValue;
    let value = match value {
        SqlValue::Integer(n) => Value::from(n),
        SqlValue::Real(n) if !n.is_finite() => return None,
        SqlValue::Real(n) if n > 1_000_000_000_000.0 => return Some(n.round() as i64),
        SqlValue::Real(n) => return Some((n * 1000.0).round() as i64),
        SqlValue::Text(text) => Value::String(text),
        SqlValue::Null | SqlValue::Blob(_) => return None,
    };
    parse_timestamp_to_ms(&value)
}

/// Get column names for a table.
fn get_table_columns(conn: &Connection, table: &str) -> Vec<String> {
    let query = format!("PRAGMA table_info({table})");
    let mut stmt = match conn.prepare(&query) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let rows = match stmt.query_map([], |row| {
        let name: String = row.get(1)?;
        Ok(name)
    }) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    rows.flatten().collect()
}

/// Convert a SQLite row to a JSON Value using known column names.
fn row_to_json(row: &rusqlite::Row, columns: &[String]) -> Value {
    let mut map = serde_json::Map::new();
    for (i, col) in columns.iter().enumerate() {
        // Try string first, then integer, then float, then null
        if let Ok(val) = row.get::<_, String>(i) {
            map.insert(col.clone(), Value::String(val));
        } else if let Ok(val) = row.get::<_, i64>(i) {
            map.insert(col.clone(), Value::Number(val.into()));
        } else if let Ok(val) = row.get::<_, f64>(i) {
            if let Some(n) = serde_json::Number::from_f64(val) {
                map.insert(col.clone(), Value::Number(n));
            }
        } else {
            map.insert(col.clone(), Value::Null);
        }
    }
    Value::Object(map)
}

/// Load one session's messages from the Hermes database at `db_path`, the
/// path [`resolve_sqlite_source`] checked (CCS-235).
pub fn load_messages_sqlite(
    db_path: &Path,
    session_id: &str,
) -> Result<Vec<SessionMessage>, String> {
    let conn = Connection::open_with_flags(
        db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed to open Hermes database: {e}"))?;

    // Hermes stores the time as `timestamp REAL` (epoch seconds); read
    // whichever time column this database has, as the session scan does.
    let message_columns = get_table_columns(&conn, "messages");
    let query = match MESSAGE_TIME_COLUMNS
        .iter()
        .find(|column| message_columns.iter().any(|name| name == *column))
    {
        Some(time) => format!(
            "SELECT role, content, \"{time}\" FROM messages WHERE session_id = ?1 \
             ORDER BY \"{time}\" ASC, rowid ASC"
        ),
        None => "SELECT role, content, NULL FROM messages WHERE session_id = ?1 \
                 ORDER BY rowid ASC"
            .to_string(),
    };

    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("Failed to prepare messages query: {e}"))?;

    let rows = stmt
        .query_map([session_id], |row| {
            let role: String = row.get(0)?;
            // NULL for a turn that only calls tools.
            let content: Option<String> = row.get(1)?;
            let ts: rusqlite::types::Value = row.get(2)?;
            Ok((role, content, ts))
        })
        .map_err(|e| format!("Failed to query messages: {e}"))?;

    let mut messages = Vec::new();
    for row in rows.flatten() {
        let (role, content, ts) = row;
        let Some(content) = content.filter(|content| !content.trim().is_empty()) else {
            continue;
        };
        messages.push(SessionMessage {
            role,
            content,
            ts: sqlite_time_to_ms(ts),
            truncated: false,
            omitted: None,
        });
    }

    Ok(messages)
}

/// Delete a session from the Hermes SQLite database.
/// Parse a `sqlite:` source reference and require it to name Hermes' own
/// state database, as both load and delete do (CCS-235). Returns the
/// canonical database path and the session ID.
pub(crate) fn resolve_sqlite_source(source: &str) -> Result<(PathBuf, String), String> {
    let (db_path, session_id) = parse_sqlite_source(source)
        .ok_or_else(|| format!("Invalid SQLite source reference: {source}"))?;
    let db_path = db_path
        .canonicalize()
        .map_err(|e| format!("Failed to canonicalize Hermes database path: {e}"))?;
    let expected_db_path = get_hermes_db_path()
        .canonicalize()
        .map_err(|e| format!("Failed to canonicalize expected Hermes database path: {e}"))?;
    if db_path != expected_db_path {
        return Err("SQLite path does not match expected Hermes database".to_string());
    }
    Ok((db_path, session_id))
}

pub fn delete_session_sqlite(session_id: &str, source: &str) -> Result<bool, String> {
    let (db_path, ref_session_id) = resolve_sqlite_source(source)?;
    if ref_session_id != session_id {
        return Err(format!(
            "Hermes SQLite session ID mismatch: expected {session_id}, found {ref_session_id}"
        ));
    }

    let conn =
        Connection::open(&db_path).map_err(|e| format!("Failed to open Hermes database: {e}"))?;

    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("Failed to begin transaction: {e}"))?;

    // Delete messages first (child records). Only a database without a
    // messages table may skip this; any other failure rolls the delete back
    // instead of orphaning the messages (CCS-233).
    if let Err(e) = tx.execute("DELETE FROM messages WHERE session_id = ?1", [session_id]) {
        if !e.to_string().contains("no such table") {
            return Err(format!("Failed to delete Hermes session messages: {e}"));
        }
    }

    let deleted = tx
        .execute("DELETE FROM sessions WHERE id = ?1", [session_id])
        .map_err(|e| format!("Failed to delete Hermes session: {e}"))?;

    tx.commit()
        .map_err(|e| format!("Failed to commit session deletion: {e}"))?;

    Ok(deleted > 0)
}

fn parse_sqlite_source(source: &str) -> Option<(PathBuf, String)> {
    let rest = source.strip_prefix("sqlite:")?;
    let hash_pos = rest.rfind('#')?;
    let db_path = PathBuf::from(&rest[..hash_pos]);
    let session_id = rest[hash_pos + 1..].to_string();
    if session_id.is_empty() {
        return None;
    }
    Some((db_path, session_id))
}

// ── JSONL scanning ──────────────────────────────────────────────────

fn scan_sessions_jsonl() -> Vec<SessionMeta> {
    let sessions_dir = get_hermes_sessions_dir();
    if !sessions_dir.exists() {
        return Vec::new();
    }

    let entries = match std::fs::read_dir(&sessions_dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };

    let mut sessions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str());
        if ext != Some("jsonl") && ext != Some("json") {
            continue;
        }
        if let Some(meta) = parse_jsonl_session(&path) {
            sessions.push(meta);
        }
    }
    sessions
}

fn parse_jsonl_session(path: &Path) -> Option<SessionMeta> {
    // Read head (metadata + first user message) and tail (last timestamp)
    let (head, tail) = read_head_tail_lines(path, 30, 10).ok()?;

    let mut first_user_msg: Option<String> = None;
    let mut first_ts: Option<i64> = None;
    let mut last_ts: Option<i64> = None;
    let mut session_id: Option<String> = None;
    let mut title: Option<String> = None;
    let mut cwd: Option<String> = None;

    // Process head lines for metadata and first user message
    for line in &head {
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let ts = value
            .get("timestamp")
            .or_else(|| value.get("ts"))
            .and_then(parse_timestamp_to_ms);

        if first_ts.is_none() {
            first_ts = ts;
        }
        last_ts = ts.or(last_ts);

        let line_type = value.get("type").and_then(Value::as_str).unwrap_or("");

        // Extract session metadata from session-type lines
        if line_type == "session" || line_type == "init" {
            if session_id.is_none() {
                session_id = value
                    .get("id")
                    .or_else(|| value.get("sessionId"))
                    .and_then(Value::as_str)
                    .map(|s| s.to_string());
            }
            if title.is_none() {
                title = value
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
            }
            if cwd.is_none() {
                cwd = value
                    .get("cwd")
                    .or_else(|| value.get("directory"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
            }
        }

        if first_user_msg.is_none() {
            let role = value
                .get("role")
                .or_else(|| value.get("message").and_then(|m| m.get("role")))
                .and_then(Value::as_str);

            if role == Some("user") {
                let content = value
                    .get("content")
                    .or_else(|| value.get("message").and_then(|m| m.get("content")));
                if let Some(c) = content {
                    let text = extract_text(c);
                    if !text.trim().is_empty() {
                        first_user_msg = Some(truncate_summary(&text, TITLE_MAX_CHARS).to_string());
                    }
                }
            }
        }
    }

    // Process tail lines for the most recent timestamp
    for line in tail.iter().rev() {
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let ts = value
            .get("timestamp")
            .or_else(|| value.get("ts"))
            .and_then(parse_timestamp_to_ms);
        if let Some(t) = ts {
            last_ts = Some(t);
            break;
        }
    }

    // Fall back to filename as session ID
    let session_id = session_id.unwrap_or_else(|| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string()
    });

    let source_path = path.to_string_lossy().to_string();

    Some(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        session_id,
        title: title.or_else(|| first_user_msg.clone()),
        summary: first_user_msg,
        project_dir: cwd,
        created_at: first_ts,
        last_active_at: last_ts.or(first_ts),
        source_path: Some(source_path),
        resume_command: None,
    })
}

/// Load messages from a Hermes JSONL transcript file.
pub fn load_messages(path: &Path) -> Result<Vec<SessionMessage>, String> {
    let lines = read_jsonl_lines(path).map_err(|e| format!("Failed to open session file: {e}"))?;
    let mut messages = Vec::new();

    for line in lines {
        let line = line.map_err(|e| format!("Failed to read session file: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        // Support both flat messages and nested {type:"message", message:{...}} format
        let (role_val, content_val, ts_val) =
            if value.get("type").and_then(Value::as_str) == Some("message") {
                let msg = match value.get("message") {
                    Some(m) => m,
                    None => continue,
                };
                (
                    msg.get("role"),
                    msg.get("content"),
                    value.get("timestamp").or_else(|| msg.get("ts")),
                )
            } else {
                (
                    value.get("role"),
                    value.get("content"),
                    value.get("timestamp").or_else(|| value.get("ts")),
                )
            };

        let role = match role_val.and_then(Value::as_str) {
            Some(r) => r.to_string(),
            None => continue,
        };

        let content = content_val.map(extract_text).unwrap_or_default();
        if content.trim().is_empty() {
            continue;
        }

        let ts = ts_val.and_then(parse_timestamp_to_ms);
        messages.push(SessionMessage {
            role,
            content,
            ts,
            truncated: false,
            omitted: None,
        });
    }

    Ok(messages)
}

/// Delete a Hermes JSONL session file, after checking that it still holds the
/// requested session (CCS-233).
pub fn delete_session(_root: &Path, path: &Path, session_id: &str) -> Result<bool, String> {
    let meta = parse_jsonl_session(path).ok_or_else(|| {
        format!(
            "Failed to parse Hermes session metadata: {}",
            path.display()
        )
    })?;
    if meta.session_id != session_id {
        return Err(format!(
            "Hermes session ID mismatch: expected {session_id}, found {}",
            meta.session_id
        ));
    }

    std::fs::remove_file(path).map_err(|e| {
        format!(
            "Failed to delete Hermes session file {}: {e}",
            path.display()
        )
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn parse_sqlite_source_valid() {
        let (path, id) = parse_sqlite_source("sqlite:/home/user/.hermes/state.db#session-123")
            .expect("should parse");
        assert_eq!(path, PathBuf::from("/home/user/.hermes/state.db"));
        assert_eq!(id, "session-123");
    }

    #[test]
    fn parse_sqlite_source_invalid() {
        assert!(parse_sqlite_source("not-sqlite").is_none());
        assert!(parse_sqlite_source("sqlite:").is_none());
        assert!(parse_sqlite_source("sqlite:/path#").is_none());
    }

    #[test]
    fn parse_jsonl_session_extracts_metadata() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("test-session.jsonl");
        let mut f = File::create(&path).expect("create");
        writeln!(
            f,
            r#"{{"type":"session","id":"s1","title":"My Session","cwd":"/home/user/project"}}"#
        )
        .unwrap();
        writeln!(f, r#"{{"type":"message","message":{{"role":"user","content":"Hello world"}},"timestamp":"2026-01-01T00:00:00Z"}}"#).unwrap();
        writeln!(f, r#"{{"type":"message","message":{{"role":"assistant","content":"Hi there"}},"timestamp":"2026-01-01T00:01:00Z"}}"#).unwrap();
        f.flush().unwrap();

        let meta = parse_jsonl_session(&path).expect("should parse");
        assert_eq!(meta.session_id, "s1");
        assert_eq!(meta.title.as_deref(), Some("My Session"));
        assert_eq!(meta.project_dir.as_deref(), Some("/home/user/project"));
        assert!(meta.created_at.is_some());
        assert!(meta.last_active_at.is_some());
    }

    #[test]
    fn parse_jsonl_session_fallback_to_filename() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("my-session.jsonl");
        let mut f = File::create(&path).expect("create");
        writeln!(f, r#"{{"role":"user","content":"Hello","ts":1700000000}}"#).unwrap();
        f.flush().unwrap();

        let meta = parse_jsonl_session(&path).expect("should parse");
        assert_eq!(meta.session_id, "my-session");
        assert!(meta.title.is_some()); // Falls back to first user message
    }

    #[test]
    fn load_messages_flat_format() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("session.jsonl");
        let mut f = File::create(&path).expect("create");
        writeln!(
            f,
            r#"{{"role":"user","content":"What is Rust?","ts":1700000000}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"role":"assistant","content":"A systems programming language.","ts":1700000001}}"#
        )
        .unwrap();
        f.flush().unwrap();

        let msgs = load_messages(&path).expect("should load");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[1].role, "assistant");
    }

    #[test]
    fn load_messages_nested_format() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("session.jsonl");
        let mut f = File::create(&path).expect("create");
        writeln!(f, r#"{{"type":"session","id":"s1"}}"#).unwrap();
        writeln!(f, r#"{{"type":"message","message":{{"role":"user","content":"Hello"}},"timestamp":"2026-01-01T00:00:00Z"}}"#).unwrap();
        writeln!(f, r#"{{"type":"message","message":{{"role":"assistant","content":"Hi"}},"timestamp":"2026-01-01T00:01:00Z"}}"#).unwrap();
        f.flush().unwrap();

        let msgs = load_messages(&path).expect("should load");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert!(msgs[0].ts.is_some());
    }

    #[test]
    fn delete_session_removes_file() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("session.jsonl");
        File::create(&path).expect("create");
        assert!(path.exists());

        delete_session(dir.path(), &path, "session").expect("should delete");
        assert!(!path.exists());
    }

    #[test]
    fn delete_session_refuses_a_file_that_holds_another_session() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("s1.jsonl");
        std::fs::write(&path, "{\"type\":\"session\",\"id\":\"replaced\"}\n").unwrap();

        let err = delete_session(dir.path(), &path, "s1").expect_err("id mismatch");
        assert!(err.contains("mismatch"), "{err}");
        assert!(path.exists());

        delete_session(dir.path(), &path, "replaced").expect("matching id deletes");
        assert!(!path.exists());
    }

    /// An isolated Hermes home with an empty `state.db` holding a `sessions`
    /// table and, when asked, a `messages` table.
    fn hermes_state_db(with_messages: bool) -> (crate::test_support::TestHome, String, Connection) {
        let mut home = crate::test_support::TestHome::new();
        let dir = home.path().join("hermes-home");
        home.env().set("HERMES_HOME", &dir);
        crate::settings::reload_settings().expect("reload settings");
        std::fs::create_dir_all(&dir).unwrap();
        let conn = Connection::open(dir.join("state.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT, system_prompt TEXT,
                                    started_at REAL, ended_at REAL);",
        )
        .unwrap();
        if with_messages {
            conn.execute_batch(
                "CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT, role TEXT,
                                        content TEXT, created_at REAL);",
            )
            .unwrap();
        }
        let source = format!("sqlite:{}#s1", dir.join("state.db").display());
        (home, source, conn)
    }

    fn count(conn: &Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    #[test]
    #[serial_test::serial]
    fn load_messages_reads_only_the_hermes_state_database() {
        let (home, source, conn) = hermes_state_db(true);
        conn.execute_batch(
            "INSERT INTO sessions (id, started_at) VALUES ('s1', 1700000000);
             INSERT INTO messages (session_id, role, content) VALUES ('s1', 'user', 'hi');",
        )
        .unwrap();
        drop(conn);
        let other = home.path().join("other.db");
        std::fs::copy(home.path().join("hermes-home").join("state.db"), &other).unwrap();

        let messages = crate::session_manager::load_messages("hermes", &source)
            .expect("load from the Hermes state database");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content, "hi");

        let other_source = format!("sqlite:{}#s1", other.display());
        let err = crate::session_manager::load_messages("hermes", &other_source)
            .expect_err("another database is rejected");
        assert!(err.contains("expected Hermes database"), "{err}");
    }

    /// Messages load from the time column the database has, oldest first;
    /// turns without text (tool calls) are left out (CCS-233 follow-up).
    fn assert_messages_load_in_time_order(time_column: &str) {
        let (_home, source, conn) = hermes_state_db(false);
        // Hermes' own messages table (hermes_state.py), with the given time
        // column.
        conn.execute_batch(&format!(
            "CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT,
                                    session_id TEXT NOT NULL REFERENCES sessions(id),
                                    role TEXT NOT NULL, content TEXT, tool_call_id TEXT,
                                    tool_calls TEXT, tool_name TEXT,
                                    {time_column} REAL NOT NULL, token_count INTEGER,
                                    finish_reason TEXT, reasoning TEXT);
             CREATE INDEX idx_messages_session ON messages(session_id, {time_column});
             INSERT INTO sessions (id, started_at) VALUES ('s1', 1700000000.5),
                                                          ('s2', 1700000000);
             INSERT INTO messages (session_id, role, content, tool_calls, {time_column}) VALUES
                 ('s1', 'assistant', 'second', NULL, 1700000002.75),
                 ('s1', 'user', 'first', NULL, 1700000001.25),
                 ('s1', 'assistant', NULL, '[{{\"id\":\"call_1\"}}]', 1700000002.5),
                 ('s2', 'user', 'another session', NULL, 1700000000);"
        ))
        .unwrap();

        let messages = crate::session_manager::load_messages("hermes", &source)
            .expect("load from the Hermes state database");
        let loaded: Vec<(&str, &str, Option<i64>)> = messages
            .iter()
            .map(|m| (m.role.as_str(), m.content.as_str(), m.ts))
            .collect();
        assert_eq!(
            loaded,
            [
                ("user", "first", Some(1_700_000_001_250)),
                ("assistant", "second", Some(1_700_000_002_750)),
            ]
        );
    }

    /// CCS-233 follow-up: REAL epoch seconds keep their fraction.
    #[test]
    fn sqlite_message_times_keep_fractional_seconds() {
        use rusqlite::types::Value as SqlValue;
        for (value, want) in [
            (SqlValue::Real(1_700_000_001.25), Some(1_700_000_001_250)),
            (SqlValue::Real(1_700_000_001.001), Some(1_700_000_001_001)),
            (SqlValue::Real(1_700_000_001_250.0), Some(1_700_000_001_250)),
            (SqlValue::Integer(1_700_000_001), Some(1_700_000_001_000)),
            (
                SqlValue::Integer(1_700_000_001_250),
                Some(1_700_000_001_250),
            ),
            (
                SqlValue::Text("2023-11-14T22:13:21.25Z".into()),
                Some(1_700_000_001_250),
            ),
            (SqlValue::Real(f64::NAN), None),
            (SqlValue::Null, None),
        ] {
            assert_eq!(sqlite_time_to_ms(value.clone()), want, "{value:?}");
        }
    }

    #[test]
    #[serial_test::serial]
    fn messages_load_from_the_hermes_timestamp_column() {
        // The column Hermes itself writes.
        assert_messages_load_in_time_order("timestamp");
    }

    #[test]
    #[serial_test::serial]
    fn messages_load_from_a_created_at_column() {
        assert_messages_load_in_time_order("created_at");
    }

    #[test]
    #[serial_test::serial]
    fn a_failing_messages_delete_keeps_the_session_and_its_messages() {
        let (_home, source, conn) = hermes_state_db(true);
        conn.execute_batch(
            "INSERT INTO sessions (id, started_at) VALUES ('s1', 1700000000);
             INSERT INTO messages (session_id, role, content) VALUES ('s1', 'user', 'hi');
             CREATE TRIGGER keep_messages BEFORE DELETE ON messages
             BEGIN SELECT RAISE(ABORT, 'database is locked'); END;",
        )
        .unwrap();

        let err = delete_session_sqlite("s1", &source).expect_err("the messages delete fails");
        assert!(err.contains("messages"), "{err}");
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM sessions"), 1);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM messages"), 1);
    }

    #[test]
    #[serial_test::serial]
    fn a_database_without_a_messages_table_still_deletes_the_session() {
        let (_home, source, conn) = hermes_state_db(false);
        conn.execute(
            "INSERT INTO sessions (id, started_at) VALUES ('s1', 1700000000)",
            [],
        )
        .unwrap();

        assert!(delete_session_sqlite("s1", &source).unwrap());
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM sessions"), 0);
    }

    #[test]
    #[serial_test::serial]
    fn the_sqlite_scan_lists_every_session_by_last_activity() {
        let (_home, _source, conn) = hermes_state_db(true);
        let tx = conn.unchecked_transaction().unwrap();
        // Inserted oldest first; the first one is still the most recently active.
        for i in 0..600_i64 {
            let started = 1_700_000_000 + i * 60;
            let ended = if i == 0 { 1_800_000_000 } else { started + 30 };
            tx.execute(
                "INSERT INTO sessions (id, title, system_prompt, started_at, ended_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    format!("s{i}"),
                    format!("Session {i}"),
                    "x".repeat(1000),
                    started as f64,
                    ended as f64
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();

        let sessions = scan_sessions_sqlite();
        assert_eq!(sessions.len(), 600);
        assert_eq!(sessions[0].session_id, "s0");
        assert_eq!(sessions[1].session_id, "s599");
        assert_eq!(sessions[599].session_id, "s1");
        assert!(sessions
            .windows(2)
            .all(|pair| pair[0].last_active_at >= pair[1].last_active_at));
        assert_eq!(sessions[0].title.as_deref(), Some("Session 0"));
    }

    /// A session that has not ended sorts by its latest message, read from
    /// the time column the database has (CCS-233).
    fn assert_open_sessions_sort_by_latest_message(time_column: &str) {
        let (_home, _source, conn) = hermes_state_db(false);
        conn.execute_batch(&format!(
            "CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT,
                                    session_id TEXT NOT NULL, role TEXT NOT NULL,
                                    content TEXT, {time_column} REAL NOT NULL);
             CREATE INDEX idx_messages_session ON messages(session_id, {time_column});
             INSERT INTO sessions (id, started_at, ended_at) VALUES
                 ('open-old', 1700000000, NULL),
                 ('ended', 1800000000, 1800000100),
                 ('open-quiet', 1750000000, NULL);
             INSERT INTO messages (session_id, role, content, {time_column}) VALUES
                 ('open-old', 'user', 'hi', 1700000001),
                 ('open-old', 'assistant', 'still here', 1900000000.25),
                 ('ended', 'user', 'bye', 1800000050);"
        ))
        .unwrap();

        let sessions = scan_sessions_sqlite();
        let ids: Vec<&str> = sessions.iter().map(|s| s.session_id.as_str()).collect();
        assert_eq!(ids, ["open-old", "ended", "open-quiet"]);
        assert_eq!(sessions[0].created_at, Some(1_700_000_000_000));
        assert_eq!(sessions[0].last_active_at, Some(1_900_000_000_000));
        assert_eq!(sessions[1].last_active_at, Some(1_800_000_100_000));
        assert_eq!(sessions[2].last_active_at, Some(1_750_000_000_000));
    }

    #[test]
    #[serial_test::serial]
    fn an_open_session_sorts_by_its_latest_message() {
        // The column Hermes itself writes.
        assert_open_sessions_sort_by_latest_message("timestamp");
    }

    #[test]
    #[serial_test::serial]
    fn an_open_session_sorts_by_its_latest_created_at_message() {
        assert_open_sessions_sort_by_latest_message("created_at");
    }
}
