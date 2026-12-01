//! Request inspector (PX-03): live request rows and opt-in body capture.
//!
//! * Live rows come from `proxy_request_logs` (the UI refetches on the
//!   `usage-log-recorded` event) and carry the matched routing rule (PX-02),
//!   queue wait (PX-08) and tag (PX-09).
//! * Body capture is **off by default**. When on, request and response bodies
//!   are redacted with [`crate::proxy::redact`], capped at `maxBodyKb` and
//!   stored in `proxy_request_bodies`; rows older than 24 h are deleted on
//!   every insert, by the periodic housekeeping, and are never returned.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const CAPTURE_SETTINGS_KEY: &str = "proxy_body_capture";
/// Captured bodies are deleted after this many seconds (24 h).
pub const BODY_TTL_SECS: i64 = 24 * 60 * 60;
const DEFAULT_MAX_BODY_KB: u32 = 256;
const MAX_BODY_KB_LIMIT: u32 = 4096;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureSettings {
    pub enabled: bool,
    /// Per-body size cap in KiB (bodies beyond it are truncated).
    pub max_body_kb: u32,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            max_body_kb: DEFAULT_MAX_BODY_KB,
        }
    }
}

impl CaptureSettings {
    pub fn max_bytes(&self) -> usize {
        self.max_body_kb.clamp(1, MAX_BODY_KB_LIMIT) as usize * 1024
    }
}

pub fn load_capture_settings(db: &Database) -> CaptureSettings {
    crate::services::usage_controls::load_json(db, CAPTURE_SETTINGS_KEY)
}

pub fn save_capture_settings(
    db: &Database,
    settings: &CaptureSettings,
) -> Result<CaptureSettings, AppError> {
    let normalized = CaptureSettings {
        enabled: settings.enabled,
        max_body_kb: settings.max_body_kb.clamp(1, MAX_BODY_KB_LIMIT),
    };
    crate::services::usage_controls::save_json(db, CAPTURE_SETTINGS_KEY, &normalized)?;
    if !normalized.enabled {
        // Turning capture off also drops what was captured.
        let conn = lock_conn!(db.conn);
        conn.execute("DELETE FROM proxy_request_bodies", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
    }
    Ok(normalized)
}

/// Cut `bytes` to at most `cap` bytes on a UTF-8 boundary.
fn cap_utf8(bytes: &[u8], cap: usize) -> (String, bool) {
    if bytes.len() <= cap {
        return (String::from_utf8_lossy(bytes).into_owned(), false);
    }
    let mut end = cap;
    while end > 0 && (bytes[end] & 0b1100_0000) == 0b1000_0000 {
        end -= 1;
    }
    (String::from_utf8_lossy(&bytes[..end]).into_owned(), true)
}

/// Redact one complete body for storage: JSON field by field, SSE `data:`
/// lines one by one, anything else verbatim. Returns (text, truncated).
pub fn redact_body(bytes: &[u8], cap: usize) -> (String, bool) {
    if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
        let redacted = crate::proxy::redact::redact_json(&value);
        let text = serde_json::to_string_pretty(&redacted).unwrap_or_default();
        return cap_utf8(text.as_bytes(), cap);
    }
    let text = String::from_utf8_lossy(bytes);
    if !text.contains("data:") {
        return cap_utf8(bytes, cap);
    }
    let redacted = redact_sse(&text);
    cap_utf8(redacted.as_bytes(), cap)
}

fn redact_sse(text: &str) -> String {
    text.split('\n')
        .map(|line| match line.strip_prefix("data:") {
            Some(rest) => match serde_json::from_str::<Value>(rest.trim()) {
                Ok(v) => format!(
                    "data: {}",
                    serde_json::to_string(&crate::proxy::redact::redact_json(&v))
                        .unwrap_or_default()
                ),
                Err(_) => line.to_string(),
            },
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Redact a response body that may have been cut while collecting
/// (`incomplete`). A cut JSON body cannot be parsed, so it is not stored;
/// a cut SSE stream keeps its complete lines only.
pub fn redact_captured_response(bytes: &[u8], incomplete: bool, cap: usize) -> (String, bool) {
    if !incomplete {
        return redact_body(bytes, cap);
    }
    let text = String::from_utf8_lossy(bytes);
    if !text.contains("data:") {
        return (
            format!(
                "(response body larger than {} bytes, not captured)",
                bytes.len()
            ),
            true,
        );
    }
    let complete = match text.rfind('\n') {
        Some(i) => &text[..i],
        None => "",
    };
    let (out, _) = cap_utf8(redact_sse(complete).as_bytes(), cap);
    (out, true)
}

/// One captured exchange (already redacted and capped).
#[derive(Debug, Clone, Default)]
pub struct CaptureRecord {
    pub capture_id: String,
    pub app_type: String,
    pub endpoint: String,
    pub request: Option<(String, bool)>,
    pub response: Option<(String, bool)>,
}

/// Store a capture and purge expired ones.
pub fn store_capture(db: &Database, record: &CaptureRecord, now: i64) -> Result<(), AppError> {
    let conn = lock_conn!(db.conn);
    conn.execute(
        "INSERT OR REPLACE INTO proxy_request_bodies
            (capture_id, app_type, endpoint, request_body, response_body,
             request_truncated, response_truncated, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            record.capture_id,
            record.app_type,
            crate::proxy::redact::redact_url(&record.endpoint),
            record.request.as_ref().map(|(t, _)| t),
            record.response.as_ref().map(|(t, _)| t),
            record.request.as_ref().is_some_and(|(_, t)| *t) as i64,
            record.response.as_ref().is_some_and(|(_, t)| *t) as i64,
            now,
        ],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    conn.execute(
        "DELETE FROM proxy_request_bodies WHERE created_at < ?1",
        [now - BODY_TTL_SECS],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

/// Delete captures older than 24 h (also run periodically).
pub fn purge_expired(db: &Database, now: i64) -> Result<usize, AppError> {
    let conn = lock_conn!(db.conn);
    conn.execute(
        "DELETE FROM proxy_request_bodies WHERE created_at < ?1",
        [now - BODY_TTL_SECS],
    )
    .map_err(|e| AppError::Database(e.to_string()))
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedBodies {
    pub capture_id: String,
    pub app_type: String,
    pub endpoint: String,
    pub request_body: Option<String>,
    pub response_body: Option<String>,
    pub request_truncated: bool,
    pub response_truncated: bool,
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
}

/// A non-expired capture.
pub fn get_capture(
    db: &Database,
    capture_id: &str,
    now: i64,
) -> Result<Option<CapturedBodies>, AppError> {
    use rusqlite::OptionalExtension;
    let conn = lock_conn!(db.conn);
    conn.query_row(
        "SELECT capture_id, app_type, endpoint, request_body, response_body,
                request_truncated, response_truncated, created_at
         FROM proxy_request_bodies WHERE capture_id = ?1 AND created_at >= ?2",
        rusqlite::params![capture_id, now - BODY_TTL_SECS],
        |row| {
            Ok(CapturedBodies {
                capture_id: row.get(0)?,
                app_type: row.get(1)?,
                endpoint: row.get(2)?,
                request_body: row.get(3)?,
                response_body: row.get(4)?,
                request_truncated: row.get::<_, i64>(5)? != 0,
                response_truncated: row.get::<_, i64>(6)? != 0,
                created_at: row.get(7)?,
            })
        },
    )
    .optional()
    .map_err(|e| AppError::Database(e.to_string()))
}

/// One row of the live inspector.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveRequestLog {
    pub request_id: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: Option<String>,
    pub model: String,
    pub request_model: Option<String>,
    pub status_code: u16,
    pub latency_ms: u32,
    pub first_token_ms: Option<u32>,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cache_read_tokens: u32,
    pub cache_creation_tokens: u32,
    pub total_cost_usd: String,
    pub is_streaming: bool,
    pub routing_rule_name: Option<String>,
    pub queue_wait_ms: Option<u32>,
    pub request_tag: Option<String>,
    /// Set when non-expired captured bodies exist for this row.
    pub capture_id: Option<String>,
    pub error_message: Option<String>,
    /// RT-04: why providers were skipped or moved (context window, overflow
    /// fallback, routing rule target).
    pub routing_reason: Option<String>,
}

/// Most recent proxied requests, newest first (at most 200).
pub fn list_live_logs(
    db: &Database,
    app_type: Option<&str>,
    limit: u32,
    now: i64,
) -> Result<Vec<LiveRequestLog>, AppError> {
    query_live(db, app_type, None, limit, now)
}

fn query_live(
    db: &Database,
    app_type: Option<&str>,
    capture_id: Option<&str>,
    limit: u32,
    now: i64,
) -> Result<Vec<LiveRequestLog>, AppError> {
    let conn = lock_conn!(db.conn);
    let limit = limit.clamp(1, 200) as i64;
    let mut stmt = conn
        .prepare(
            "SELECT l.request_id, l.created_at, l.app_type, l.provider_id, p.name, l.model,
                    l.request_model, l.status_code, l.latency_ms, l.first_token_ms,
                    l.input_tokens, l.output_tokens, l.cache_read_tokens, l.cache_creation_tokens,
                    l.total_cost_usd, l.is_streaming, l.routing_rule_name, l.queue_wait_ms,
                    l.request_tag, b.capture_id, l.error_message, l.routing_reason
             FROM proxy_request_logs l
             LEFT JOIN providers p ON p.id = l.provider_id AND p.app_type = l.app_type
             LEFT JOIN proxy_request_bodies b
                    ON b.capture_id = l.capture_id AND b.created_at >= ?3
             WHERE COALESCE(l.data_source, 'proxy') = 'proxy'
               AND (?1 IS NULL OR l.app_type = ?1)
               AND (?4 IS NULL OR l.capture_id = ?4)
             ORDER BY l.created_at DESC, l.rowid DESC
             LIMIT ?2",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map(
            rusqlite::params![app_type, limit, now - BODY_TTL_SECS, capture_id],
            |row| {
                let u32_of = |v: i64| v.clamp(0, u32::MAX as i64) as u32;
                Ok(LiveRequestLog {
                    request_id: row.get(0)?,
                    created_at: row.get(1)?,
                    app_type: row.get(2)?,
                    provider_id: row.get(3)?,
                    provider_name: row.get(4)?,
                    model: row.get(5)?,
                    request_model: row.get(6)?,
                    status_code: row.get::<_, i64>(7)?.clamp(0, u16::MAX as i64) as u16,
                    latency_ms: u32_of(row.get(8)?),
                    first_token_ms: row.get::<_, Option<i64>>(9)?.map(u32_of),
                    input_tokens: u32_of(row.get(10)?),
                    output_tokens: u32_of(row.get(11)?),
                    cache_read_tokens: u32_of(row.get(12)?),
                    cache_creation_tokens: u32_of(row.get(13)?),
                    total_cost_usd: row.get(14)?,
                    is_streaming: row.get::<_, i64>(15)? != 0,
                    routing_rule_name: row.get(16)?,
                    queue_wait_ms: row.get::<_, Option<i64>>(17)?.map(u32_of),
                    request_tag: row.get(18)?,
                    capture_id: row.get(19)?,
                    error_message: row.get(20)?,
                    routing_reason: row.get(21)?,
                })
            },
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

/// The usage-log row of a capture (for the replay comparison).
pub fn log_for_capture(
    db: &Database,
    capture_id: &str,
) -> Result<Option<LiveRequestLog>, AppError> {
    let now = chrono::Utc::now().timestamp();
    Ok(query_live(db, None, Some(capture_id), 1, now)?
        .into_iter()
        .next())
}

/// Collects a streamed body up to a cap, then hands the bytes to `on_done`
/// when the stream ends or is dropped (client disconnect).
type TeeDone = Box<dyn FnOnce(Vec<u8>, bool) + Send>;

pub struct BodyTee {
    buf: Vec<u8>,
    cap: usize,
    truncated: bool,
    on_done: Option<TeeDone>,
}

impl BodyTee {
    pub fn new(cap: usize, on_done: impl FnOnce(Vec<u8>, bool) + Send + 'static) -> Self {
        Self {
            buf: Vec::new(),
            cap,
            truncated: false,
            on_done: Some(Box::new(on_done)),
        }
    }

    pub fn push(&mut self, chunk: &[u8]) {
        let room = self.cap.saturating_sub(self.buf.len());
        if chunk.len() > room {
            self.truncated = true;
        }
        self.buf.extend_from_slice(&chunk[..chunk.len().min(room)]);
    }
}

impl Drop for BodyTee {
    fn drop(&mut self) {
        if let Some(done) = self.on_done.take() {
            done(std::mem::take(&mut self.buf), self.truncated);
        }
    }
}

/// Wrap a response body so its bytes are teed into a [`BodyTee`].
pub fn tee_body(body: axum::body::Body, mut tee: BodyTee) -> axum::body::Body {
    use futures::StreamExt;
    let mut stream = body.into_data_stream();
    let teed = async_stream::stream! {
        while let Some(chunk) = stream.next().await {
            if let Ok(bytes) = &chunk {
                tee.push(bytes);
            }
            yield chunk;
        }
        drop(tee);
    };
    axum::body::Body::from_stream(teed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_is_off_by_default() {
        let db = Database::memory().unwrap();
        assert!(!load_capture_settings(&db).enabled);
    }

    #[test]
    fn bodies_are_redacted_and_capped() {
        let body = br#"{"model":"m","api_key":"sk-secret","max_tokens":5}"#;
        let (text, truncated) = redact_body(body, 1024);
        assert!(!truncated);
        assert!(!text.contains("sk-secret"));
        assert!(text.contains("\"max_tokens\": 5"));

        let sse = b"event: x\ndata: {\"token\":\"abc\",\"text\":\"hi\"}\n\n";
        let (text, _) = redact_body(sse, 1024);
        assert!(!text.contains("abc"), "{text}");
        assert!(text.contains("hi"));

        let (text, truncated) = redact_body("é".repeat(100).as_bytes(), 11);
        assert!(truncated);
        assert_eq!(text, "é".repeat(5));

        // A cut JSON body is never stored unredacted.
        let (text, truncated) =
            redact_captured_response(br#"{"api_key":"sk-secret","x":"#, true, 1024);
        assert!(truncated);
        assert!(!text.contains("sk-secret"));
        let (text, _) = redact_captured_response(
            b"data: {\"token\":\"abc\"}\ndata: {\"token\":\"de",
            true,
            1024,
        );
        assert!(!text.contains("abc") && !text.contains("de\""), "{text}");
    }

    #[test]
    fn captures_expire_after_24h() {
        let db = Database::memory().unwrap();
        let now = 2_000_000_000;
        let rec = |id: &str| CaptureRecord {
            capture_id: id.into(),
            app_type: "claude".into(),
            endpoint: "/v1/messages".into(),
            request: Some(("{}".into(), false)),
            response: None,
        };
        store_capture(&db, &rec("old"), now - BODY_TTL_SECS - 10).unwrap();
        assert!(
            get_capture(&db, "old", now).unwrap().is_none(),
            "hidden once expired"
        );
        store_capture(&db, &rec("new"), now).unwrap();
        // The insert purged the expired row.
        let count: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_bodies", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(count, 1);
        assert!(get_capture(&db, "new", now).unwrap().is_some());
        assert_eq!(purge_expired(&db, now + BODY_TTL_SECS + 1).unwrap(), 1);
    }

    #[test]
    fn turning_capture_off_deletes_captures() {
        let db = Database::memory().unwrap();
        save_capture_settings(
            &db,
            &CaptureSettings {
                enabled: true,
                max_body_kb: 0,
            },
        )
        .unwrap();
        assert_eq!(load_capture_settings(&db).max_body_kb, 1);
        store_capture(
            &db,
            &CaptureRecord {
                capture_id: "c".into(),
                app_type: "claude".into(),
                ..Default::default()
            },
            chrono::Utc::now().timestamp(),
        )
        .unwrap();
        save_capture_settings(&db, &CaptureSettings::default()).unwrap();
        assert!(get_capture(&db, "c", chrono::Utc::now().timestamp())
            .unwrap()
            .is_none());
    }
}
