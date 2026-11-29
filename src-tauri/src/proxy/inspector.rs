//! Request inspector (CCS-309).
//!
//! Opt-in (disabled by default), memory-only ring buffer of the last
//! [`MAX_ENTRIES`] proxied requests, keyed by trace ID. Each entry records the
//! client request, the upstream request, the raw upstream stream (for SSE)
//! and the response sent to the client, with credentials redacted and every
//! body capped at [`MAX_BODY_BYTES`]. Used to debug protocol-bridge output
//! without asking users for debug logs.

use super::redact::{redact_header_value, redact_url};
use bytes::Bytes;
use futures::Stream;
use serde::Serialize;
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::task::{Context, Poll};

pub const MAX_ENTRIES: usize = 50;
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

static ENABLED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorEntry {
    pub trace_id: String,
    pub started_at: i64,
    pub client_request: Option<CapturedMessage>,
    pub upstream_request: Option<CapturedMessage>,
    pub upstream_stream: Option<CapturedMessage>,
    pub client_response: Option<CapturedMessage>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorSummary {
    pub trace_id: String,
    pub started_at: i64,
    pub method: Option<String>,
    pub path: Option<String>,
    pub upstream_url: Option<String>,
    pub status: Option<u16>,
}

fn store() -> &'static Mutex<VecDeque<InspectorEntry>> {
    static STORE: OnceLock<Mutex<VecDeque<InspectorEntry>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_ENTRIES)))
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    if !enabled {
        clear();
    }
}

pub fn clear() {
    if let Ok(mut entries) = store().lock() {
        entries.clear();
    }
}

fn with_entry(trace_id: &str, f: impl FnOnce(&mut InspectorEntry)) {
    let Ok(mut entries) = store().lock() else {
        return;
    };
    if let Some(entry) = entries.iter_mut().find(|e| e.trace_id == trace_id) {
        f(entry);
        return;
    }
    if entries.len() >= MAX_ENTRIES {
        entries.pop_front();
    }
    let mut entry = InspectorEntry {
        trace_id: trace_id.to_string(),
        started_at: chrono::Utc::now().timestamp_millis(),
        client_request: None,
        upstream_request: None,
        upstream_stream: None,
        client_response: None,
    };
    f(&mut entry);
    entries.push_back(entry);
}

fn capture_headers(headers: &http::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(k, v)| {
            let value = v.to_str().unwrap_or("<binary>");
            (k.to_string(), redact_header_value(k.as_str(), value))
        })
        .collect()
}

fn capture_body(bytes: &[u8]) -> (String, bool) {
    let truncated = bytes.len() > MAX_BODY_BYTES;
    let slice = &bytes[..bytes.len().min(MAX_BODY_BYTES)];
    (String::from_utf8_lossy(slice).into_owned(), truncated)
}

pub fn record_client_request(
    trace_id: &str,
    method: &str,
    uri: &str,
    headers: &http::HeaderMap,
    body: &[u8],
) {
    let (body, truncated) = capture_body(body);
    let message = CapturedMessage {
        method: Some(method.to_string()),
        url: Some(redact_url(uri)),
        status: None,
        headers: capture_headers(headers),
        body,
        truncated,
    };
    with_entry(trace_id, |e| e.client_request = Some(message));
}

/// Called by the forwarder for each upstream attempt (last attempt wins).
pub fn record_upstream_request(url: &str, headers: &http::HeaderMap, body: &[u8]) {
    if !is_enabled() {
        return;
    }
    let Some(trace_id) = super::trace::current() else {
        return;
    };
    let (body, truncated) = capture_body(body);
    let message = CapturedMessage {
        method: Some("POST".to_string()),
        url: Some(redact_url(url)),
        status: None,
        headers: capture_headers(headers),
        body,
        truncated,
    };
    with_entry(&trace_id, |e| e.upstream_request = Some(message));
}

fn append(
    target: &mut Option<CapturedMessage>,
    status: Option<u16>,
    headers: Option<&http::HeaderMap>,
    chunk: &[u8],
) {
    let message = target.get_or_insert_with(|| CapturedMessage {
        status,
        headers: headers.map(capture_headers).unwrap_or_default(),
        ..Default::default()
    });
    if message.truncated {
        return;
    }
    let room = MAX_BODY_BYTES.saturating_sub(message.body.len());
    if chunk.len() > room {
        message
            .body
            .push_str(&String::from_utf8_lossy(&chunk[..room]));
        message.truncated = true;
    } else {
        message.body.push_str(&String::from_utf8_lossy(chunk));
    }
}

/// Which side of the proxy a teed stream belongs to.
#[derive(Clone, Copy)]
pub enum Side {
    UpstreamStream,
    ClientResponse,
}

/// Stream adapter that copies chunks into the inspector entry.
pub struct TeeStream<S> {
    inner: Pin<Box<S>>,
    trace_id: String,
    side: Side,
}

impl<S> TeeStream<S> {
    pub fn new(inner: S, trace_id: String, side: Side) -> Self {
        Self {
            inner: Box::pin(inner),
            trace_id,
            side,
        }
    }
}

impl<S, E> Stream for TeeStream<S>
where
    S: Stream<Item = Result<Bytes, E>>,
{
    type Item = Result<Bytes, E>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let polled = self.inner.as_mut().poll_next(cx);
        if let Poll::Ready(Some(Ok(bytes))) = &polled {
            let side = self.side;
            let bytes = bytes.clone();
            with_entry(&self.trace_id, |e| match side {
                Side::UpstreamStream => append(&mut e.upstream_stream, None, None, &bytes),
                Side::ClientResponse => append(&mut e.client_response, None, None, &bytes),
            });
        }
        polled
    }
}

pub fn record_client_response_head(trace_id: &str, status: u16, headers: &http::HeaderMap) {
    with_entry(trace_id, |e| {
        let message = e
            .client_response
            .get_or_insert_with(CapturedMessage::default);
        message.status = Some(status);
        message.headers = capture_headers(headers);
    });
}

pub fn summaries() -> Vec<InspectorSummary> {
    let Ok(entries) = store().lock() else {
        return Vec::new();
    };
    entries
        .iter()
        .rev()
        .map(|e| InspectorSummary {
            trace_id: e.trace_id.clone(),
            started_at: e.started_at,
            method: e.client_request.as_ref().and_then(|m| m.method.clone()),
            path: e.client_request.as_ref().and_then(|m| m.url.clone()),
            upstream_url: e.upstream_request.as_ref().and_then(|m| m.url.clone()),
            status: e.client_response.as_ref().and_then(|m| m.status),
        })
        .collect()
}

pub fn get(trace_id: &str) -> Option<InspectorEntry> {
    store()
        .lock()
        .ok()?
        .iter()
        .find(|e| e.trace_id == trace_id)
        .cloned()
}

/// A redacted bundle of all captured entries, suitable for bug reports.
pub fn export_bundle() -> serde_json::Value {
    let entries: Vec<InspectorEntry> = store()
        .lock()
        .map(|e| e.iter().cloned().collect())
        .unwrap_or_default();
    serde_json::json!({
        "format": "cc-switch-inspector",
        "version": 1,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "entries": entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn captures_are_redacted_capped_and_ring_buffered() {
        set_enabled(true);
        clear();
        let mut headers = http::HeaderMap::new();
        headers.insert("authorization", "Bearer sk-secret".parse().unwrap());
        headers.insert("content-type", "application/json".parse().unwrap());
        record_client_request("t1", "POST", "/v1/models?key=AIzaSECRET", &headers, b"{}");
        let entry = get("t1").unwrap();
        let req = entry.client_request.unwrap();
        assert!(!format!("{:?}", req.headers).contains("sk-secret"));
        assert!(!req.url.unwrap().contains("AIzaSECRET"));

        let big = vec![b'a'; MAX_BODY_BYTES + 10];
        with_entry("t1", |e| append(&mut e.upstream_stream, None, None, &big));
        let stream = get("t1").unwrap().upstream_stream.unwrap();
        assert!(stream.truncated);
        assert_eq!(stream.body.len(), MAX_BODY_BYTES);

        for i in 0..(MAX_ENTRIES + 5) {
            record_client_request(&format!("x{i}"), "GET", "/", &http::HeaderMap::new(), b"");
        }
        assert_eq!(summaries().len(), MAX_ENTRIES);
        assert!(get("t1").is_none(), "oldest entries are evicted");
        set_enabled(false);
        assert!(summaries().is_empty(), "disabling clears captured data");
    }
}
