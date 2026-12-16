//! In-memory flight recorder of recent proxy requests (PROXY-21, first increment).
//!
//! Keeps the last [`CAPACITY`] client requests with their attempt timeline:
//! which provider was tried, the outcome, the upstream status and a short,
//! redacted error excerpt. Nothing is written to disk and no request or
//! response bodies or headers are kept, so the recorder holds no credentials.
//! Error excerpts go through the same secret redaction as session search.
//!
//! Exposed through `list_recent_proxy_requests` and
//! `export_recent_proxy_requests` (JSONL). Replay and full-body capture are
//! not implemented yet.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;

/// Requests kept in memory.
pub const CAPACITY: usize = 200;
/// Longest error excerpt kept per attempt (characters).
pub const MAX_ERROR_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum AttemptResult {
    /// The provider answered and the response was returned to the client.
    Served,
    /// The attempt failed and the next provider was tried.
    Failover,
    /// The attempt failed with an error that is not retried.
    Aborted,
    /// Skipped before sending (budget or concurrency limit).
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AttemptRecord {
    pub provider_id: String,
    pub provider_name: String,
    pub result: AttemptResult,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub duration_ms: u64,
}

/// One decision or rewrite the proxy made for a request (PRODUCT-57).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TraceEntry {
    /// `routingRule`, `rectifier`, `mediaFallback` or `bridge`.
    pub kind: String,
    /// Short English detail (rule label, rectifier name, API format...).
    pub detail: String,
    /// Provider the entry applies to, when it is provider-specific.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
}

impl TraceEntry {
    pub fn new(kind: &str, detail: impl Into<String>, provider_id: Option<&str>) -> Self {
        Self {
            kind: kind.to_string(),
            detail: detail.into(),
            provider_id: provider_id.map(str::to_string),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RequestRecord {
    /// Monotonic per process.
    pub id: u64,
    pub app_type: String,
    pub method: String,
    /// Path only; the query string is dropped (it can carry API keys).
    pub endpoint: String,
    /// Unix milliseconds.
    pub started_at: i64,
    pub duration_ms: u64,
    pub success: bool,
    pub attempts: Vec<AttemptRecord>,
    /// Routing rules, rectifiers and format bridges applied (PRODUCT-57).
    pub trace: Vec<TraceEntry>,
}

/// Bounded ring buffer of [`RequestRecord`]s.
pub struct FlightRecorder {
    next_id: AtomicU64,
    records: Mutex<VecDeque<RequestRecord>>,
    capacity: usize,
}

impl FlightRecorder {
    pub fn new(capacity: usize) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            records: Mutex::new(VecDeque::with_capacity(capacity.min(CAPACITY))),
            capacity,
        }
    }

    /// Store a finished request (assigns its id, evicts the oldest when full).
    pub fn record(&self, mut record: RequestRecord) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        record.id = id;
        let mut records = self.records.lock().unwrap_or_else(|e| e.into_inner());
        while records.len() >= self.capacity {
            records.pop_front();
        }
        records.push_back(record);
        id
    }

    /// A request recorded as successful failed mid-stream (CCS-075): mark it
    /// failed, note the error on the served attempt and in the trace, and
    /// extend its duration to the failure. Unknown (evicted) ids are ignored.
    pub fn mark_stream_failed(&self, id: u64, provider_id: &str, error: &str, total_ms: u64) {
        let mut records = self.records.lock().unwrap_or_else(|e| e.into_inner());
        let Some(record) = records.iter_mut().find(|r| r.id == id) else {
            return;
        };
        record.success = false;
        record.duration_ms = record.duration_ms.max(total_ms);
        if let Some(attempt) = record
            .attempts
            .iter_mut()
            .rev()
            .find(|a| a.result == AttemptResult::Served)
        {
            attempt.error = Some(error.to_string());
        }
        record
            .trace
            .push(TraceEntry::new("streamFailure", error, Some(provider_id)));
    }

    /// Newest first.
    pub fn recent(&self) -> Vec<RequestRecord> {
        let records = self.records.lock().unwrap_or_else(|e| e.into_inner());
        records.iter().rev().cloned().collect()
    }

    /// One JSON object per line, oldest first.
    pub fn export_jsonl(&self) -> String {
        let records = self.records.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = String::new();
        for record in records.iter() {
            if let Ok(line) = serde_json::to_string(record) {
                out.push_str(&line);
                out.push('\n');
            }
        }
        out
    }
}

/// The process-wide recorder used by the forwarder.
pub fn global() -> &'static FlightRecorder {
    static RECORDER: OnceLock<FlightRecorder> = OnceLock::new();
    RECORDER.get_or_init(|| FlightRecorder::new(CAPACITY))
}

/// Path of `endpoint` without its query string.
pub fn endpoint_path(endpoint: &str) -> String {
    endpoint.split('?').next().unwrap_or_default().to_string()
}

/// Truncated, secret-redacted error excerpt.
pub fn error_excerpt(message: &str) -> String {
    // Redact before truncating so a key cut in half cannot slip through.
    crate::session_manager::index::redact_secrets(message)
        .chars()
        .take(MAX_ERROR_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(app: &str) -> RequestRecord {
        RequestRecord {
            id: 0,
            app_type: app.to_string(),
            method: "POST".to_string(),
            endpoint: "/v1/messages".to_string(),
            started_at: 0,
            duration_ms: 5,
            success: false,
            attempts: vec![AttemptRecord {
                provider_id: "p1".to_string(),
                provider_name: "P1".to_string(),
                result: AttemptResult::Failover,
                status: Some(500),
                error: Some("boom".to_string()),
                duration_ms: 5,
            }],
            trace: vec![TraceEntry::new(
                "rectifier",
                "thinking signature",
                Some("p1"),
            )],
        }
    }

    /// CCS-075: a mid-stream failure turns the record into a failure.
    #[test]
    fn mark_stream_failed_updates_the_record() {
        let recorder = FlightRecorder::new(10);
        let mut served = request("claude");
        served.success = true;
        served.attempts[0].result = AttemptResult::Served;
        served.attempts[0].error = None;
        let id = recorder.record(served);
        recorder.mark_stream_failed(id, "p1", "upstream stream interrupted: reset", 900);
        recorder.mark_stream_failed(id + 100, "p1", "unknown id", 1);
        let record = &recorder.recent()[0];
        assert!(!record.success);
        assert_eq!(record.duration_ms, 900);
        assert_eq!(
            record.attempts[0].error.as_deref(),
            Some("upstream stream interrupted: reset")
        );
        let last = record.trace.last().unwrap();
        assert_eq!(last.kind, "streamFailure");
        assert_eq!(last.provider_id.as_deref(), Some("p1"));
    }

    #[test]
    fn keeps_the_newest_records_up_to_capacity() {
        let recorder = FlightRecorder::new(3);
        for i in 0..5 {
            recorder.record(request(&format!("app{i}")));
        }
        let recent = recorder.recent();
        let apps: Vec<&str> = recent.iter().map(|r| r.app_type.as_str()).collect();
        assert_eq!(apps, ["app4", "app3", "app2"]);
        assert_eq!(recent[0].id, 5);
    }

    #[test]
    fn export_is_jsonl_in_camel_case() {
        let recorder = FlightRecorder::new(10);
        recorder.record(request("claude"));
        recorder.record(request("codex"));
        let jsonl = recorder.export_jsonl();
        let lines: Vec<serde_json::Value> = jsonl
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["appType"], "claude");
        assert_eq!(lines[0]["attempts"][0]["result"], "failover");
        assert_eq!(lines[0]["attempts"][0]["status"], 500);
        assert_eq!(lines[0]["trace"][0]["kind"], "rectifier");
        assert_eq!(lines[0]["trace"][0]["providerId"], "p1");
    }

    #[test]
    fn endpoint_and_errors_drop_credentials() {
        assert_eq!(
            endpoint_path("/v1beta/models/x:generateContent?key=AIzaSECRET"),
            "/v1beta/models/x:generateContent"
        );
        let excerpt =
            error_excerpt("invalid key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789");
        assert!(!excerpt.contains("abcdefghijklmnopqrstuvwxyz"), "{excerpt}");
        assert_eq!(
            error_excerpt(&"x".repeat(2000)).chars().count(),
            MAX_ERROR_CHARS
        );
    }
}
