//! Request inspector (CCS-309, CCS-509).
//!
//! Opt-in (disabled by default), memory-only ring buffer of the most recent
//! proxied requests, keyed by trace ID. Each entry records the client request,
//! the upstream request, the raw upstream stream (for SSE) and the response
//! sent to the client, with credentials redacted and every body capped at
//! [`MAX_BODY_BYTES`]. Used to debug protocol-bridge output without asking
//! users for debug logs.
//!
//! Memory is bounded by a global byte budget ([`DEFAULT_BUDGET_BYTES`]):
//! when the captured bytes exceed it the oldest entries are evicted, on top of
//! the [`MAX_ENTRIES`] cap. Bodies are stored as raw bytes and decoded once on
//! read, so multibyte characters split across chunks stay intact.

use super::redact::{redact_header_value, redact_url};
use bytes::Bytes;
use futures::Stream;
use serde::Serialize;
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::task::{Context, Poll};

pub const MAX_ENTRIES: usize = 50;
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Default total budget for captured bytes across all entries.
pub const DEFAULT_BUDGET_BYTES: usize = 32 * 1024 * 1024;

static ENABLED: AtomicBool = AtomicBool::new(false);
static BUDGET: AtomicUsize = AtomicUsize::new(DEFAULT_BUDGET_BYTES);

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CapturedMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub status: Option<u16>,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InspectorEntry {
    pub trace_id: String,
    pub started_at: i64,
    pub client_request: Option<CapturedMessage>,
    pub upstream_request: Option<CapturedMessage>,
    pub upstream_stream: Option<CapturedMessage>,
    pub client_response: Option<CapturedMessage>,
    /// Why the request was routed where it went (roadmap risk #4).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub routing: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InspectorSummary {
    pub trace_id: String,
    pub started_at: i64,
    pub method: Option<String>,
    pub path: Option<String>,
    pub upstream_url: Option<String>,
    pub status: Option<u16>,
}

/// A captured message as stored: the body stays raw bytes until read.
#[derive(Debug, Clone, Default)]
struct RawMessage {
    method: Option<String>,
    url: Option<String>,
    status: Option<u16>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    truncated: bool,
}

impl RawMessage {
    fn size(&self) -> usize {
        self.body.len()
            + self.url.as_ref().map_or(0, String::len)
            + self
                .headers
                .iter()
                .map(|(k, v)| k.len() + v.len())
                .sum::<usize>()
    }

    fn decode(&self) -> CapturedMessage {
        CapturedMessage {
            method: self.method.clone(),
            url: self.url.clone(),
            status: self.status,
            headers: self.headers.clone(),
            body: String::from_utf8_lossy(&self.body).into_owned(),
            truncated: self.truncated,
        }
    }

    fn append(&mut self, chunk: &[u8]) {
        if self.truncated {
            return;
        }
        let room = MAX_BODY_BYTES.saturating_sub(self.body.len());
        if chunk.len() > room {
            self.body.extend_from_slice(&chunk[..room]);
            self.truncated = true;
        } else {
            self.body.extend_from_slice(chunk);
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    trace_id: String,
    started_at: i64,
    client_request: Option<RawMessage>,
    upstream_request: Option<RawMessage>,
    upstream_stream: Option<RawMessage>,
    client_response: Option<RawMessage>,
    routing: Option<String>,
}

impl Entry {
    fn size(&self) -> usize {
        [
            &self.client_request,
            &self.upstream_request,
            &self.upstream_stream,
            &self.client_response,
        ]
        .iter()
        .map(|m| m.as_ref().map_or(0, RawMessage::size))
        .sum::<usize>()
            + self.trace_id.len()
            + self.routing.as_ref().map_or(0, String::len)
    }

    fn decode(&self) -> InspectorEntry {
        InspectorEntry {
            trace_id: self.trace_id.clone(),
            started_at: self.started_at,
            client_request: self.client_request.as_ref().map(RawMessage::decode),
            upstream_request: self.upstream_request.as_ref().map(RawMessage::decode),
            upstream_stream: self.upstream_stream.as_ref().map(RawMessage::decode),
            client_response: self.client_response.as_ref().map(RawMessage::decode),
            routing: self.routing.clone(),
        }
    }
}

#[derive(Default)]
struct Store {
    entries: VecDeque<Entry>,
    /// Sum of `Entry::size` over `entries`.
    bytes: usize,
}

impl Store {
    /// Evicts the oldest entries until both caps hold. The newest entry is
    /// never evicted (its own bodies are capped by `MAX_BODY_BYTES`).
    fn enforce_limits(&mut self) {
        let budget = BUDGET.load(Ordering::Relaxed);
        while self.entries.len() > 1 && (self.bytes > budget || self.entries.len() > MAX_ENTRIES) {
            if let Some(evicted) = self.entries.pop_front() {
                self.bytes = self.bytes.saturating_sub(evicted.size());
            }
        }
    }
}

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Store::default()))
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

/// Sets the total byte budget for captured data (evicting as needed).
#[cfg(test)]
pub fn set_budget(bytes: usize) {
    BUDGET.store(bytes.max(1), Ordering::Relaxed);
    if let Ok(mut store) = store().lock() {
        store.enforce_limits();
    }
}

/// Bytes currently held by the inspector.
#[cfg(test)]
pub fn stored_bytes() -> usize {
    store().lock().map(|s| s.bytes).unwrap_or(0)
}

pub fn clear() {
    if let Ok(mut store) = store().lock() {
        store.entries.clear();
        store.bytes = 0;
    }
}

fn with_entry(trace_id: &str, f: impl FnOnce(&mut Entry)) {
    let Ok(mut store) = store().lock() else {
        return;
    };
    let store = &mut *store;
    if let Some(entry) = store.entries.iter_mut().find(|e| e.trace_id == trace_id) {
        let before = entry.size();
        f(entry);
        let after = entry.size();
        store.bytes = store.bytes.saturating_sub(before) + after;
    } else {
        let mut entry = Entry {
            trace_id: trace_id.to_string(),
            started_at: chrono::Utc::now().timestamp_millis(),
            client_request: None,
            upstream_request: None,
            upstream_stream: None,
            client_response: None,
            routing: None,
        };
        f(&mut entry);
        store.bytes += entry.size();
        store.entries.push_back(entry);
    }
    store.enforce_limits();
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

fn capture_body(bytes: &[u8]) -> (Vec<u8>, bool) {
    let truncated = bytes.len() > MAX_BODY_BYTES;
    (bytes[..bytes.len().min(MAX_BODY_BYTES)].to_vec(), truncated)
}

/// Records the head of a client request; its body is captured as it is read,
/// through a [`TeeStream`] with [`Side::ClientRequest`].
pub fn record_client_request_head(
    trace_id: &str,
    method: &str,
    uri: &str,
    headers: &http::HeaderMap,
) {
    let message = RawMessage {
        method: Some(method.to_string()),
        url: Some(redact_url(uri)),
        headers: capture_headers(headers),
        ..Default::default()
    };
    with_entry(trace_id, |e| e.client_request = Some(message));
}

/// Records a whole client request (head and body).
#[cfg(test)]
pub fn record_client_request(
    trace_id: &str,
    method: &str,
    uri: &str,
    headers: &http::HeaderMap,
    body: &[u8],
) {
    record_client_request_head(trace_id, method, uri, headers);
    with_entry(trace_id, |e| {
        if let Some(message) = e.client_request.as_mut() {
            let (body, truncated) = capture_body(body);
            message.body = body;
            message.truncated = truncated;
        }
    });
}

/// Called by the forwarder for each upstream attempt (last attempt wins).
pub fn record_upstream_request(
    method: &http::Method,
    url: &str,
    headers: &http::HeaderMap,
    body: &[u8],
) {
    if !is_enabled() {
        return;
    }
    let Some(trace_id) = super::trace::current() else {
        return;
    };
    let (body, truncated) = capture_body(body);
    let message = RawMessage {
        method: Some(method.as_str().to_string()),
        url: Some(redact_url(url)),
        status: None,
        headers: capture_headers(headers),
        body,
        truncated,
    };
    with_entry(&trace_id, |e| e.upstream_request = Some(message));
}

/// Records the routing explanation of the current request.
pub fn record_routing(explanation: &str) {
    if !is_enabled() {
        return;
    }
    let Some(trace_id) = super::trace::current() else {
        return;
    };
    let explanation = explanation.to_string();
    with_entry(&trace_id, |e| e.routing = Some(explanation));
}

/// Which side of the proxy a teed stream belongs to.
#[derive(Clone, Copy)]
pub enum Side {
    ClientRequest,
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
            with_entry(&self.trace_id, |e| {
                let target = match side {
                    Side::ClientRequest => &mut e.client_request,
                    Side::UpstreamStream => &mut e.upstream_stream,
                    Side::ClientResponse => &mut e.client_response,
                };
                target.get_or_insert_with(RawMessage::default).append(bytes);
            });
        }
        polled
    }
}

pub fn record_client_response_head(trace_id: &str, status: u16, headers: &http::HeaderMap) {
    with_entry(trace_id, |e| {
        let message = e.client_response.get_or_insert_with(RawMessage::default);
        message.status = Some(status);
        message.headers = capture_headers(headers);
    });
}

pub fn summaries() -> Vec<InspectorSummary> {
    let Ok(store) = store().lock() else {
        return Vec::new();
    };
    store
        .entries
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
        .entries
        .iter()
        .find(|e| e.trace_id == trace_id)
        .map(Entry::decode)
}

/// A redacted bundle of all captured entries, suitable for bug reports.
pub fn export_bundle() -> serde_json::Value {
    let entries: Vec<InspectorEntry> = store()
        .lock()
        .map(|s| s.entries.iter().map(Entry::decode).collect())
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
        with_entry("t1", |e| {
            e.upstream_stream
                .get_or_insert_with(RawMessage::default)
                .append(&big)
        });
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
        assert_eq!(stored_bytes(), 0);
    }

    /// CCS-509: CJK text split across chunk boundaries is captured intact.
    #[tokio::test]
    #[serial_test::serial]
    async fn multibyte_text_split_across_chunks_is_intact() {
        use futures::StreamExt;
        set_enabled(true);
        clear();
        let text = "data: 你好，世界 — こんにちは\n\n";
        let bytes = text.as_bytes();
        // Split inside the first multibyte character and again inside another.
        let chunks: Vec<Result<Bytes, std::io::Error>> = vec![
            Ok(Bytes::copy_from_slice(&bytes[..7])),
            Ok(Bytes::copy_from_slice(&bytes[7..14])),
            Ok(Bytes::copy_from_slice(&bytes[14..])),
        ];
        for side in [
            Side::UpstreamStream,
            Side::ClientResponse,
            Side::ClientRequest,
        ] {
            let tee = TeeStream::new(
                futures::stream::iter(chunks.iter().map(|c| match c {
                    Ok(b) => Ok::<_, std::io::Error>(b.clone()),
                    Err(_) => unreachable!(),
                })),
                "cjk".to_string(),
                side,
            );
            let relayed: Vec<_> = tee.collect().await;
            assert_eq!(relayed.len(), 3, "the stream itself is unchanged");
        }
        let entry = get("cjk").unwrap();
        assert_eq!(entry.upstream_stream.unwrap().body, text);
        assert_eq!(entry.client_response.unwrap().body, text);
        assert_eq!(entry.client_request.unwrap().body, text);
        set_enabled(false);
    }

    /// CCS-509: the global byte budget holds under a flood of large requests.
    #[test]
    #[serial_test::serial]
    fn byte_budget_is_enforced_under_a_flood() {
        set_enabled(true);
        clear();
        let budget = 1024 * 1024;
        set_budget(budget);
        let body = vec![b'z'; 100 * 1024];
        for i in 0..200 {
            let id = format!("flood{i}");
            record_client_request(&id, "POST", "/v1/messages", &http::HeaderMap::new(), &body);
            with_entry(&id, |e| {
                e.client_response
                    .get_or_insert_with(RawMessage::default)
                    .append(&body)
            });
            assert!(stored_bytes() <= budget, "budget exceeded at {i}");
        }
        let kept = summaries();
        assert!(!kept.is_empty());
        assert!(kept.len() < 10, "kept {} entries", kept.len());
        assert_eq!(kept[0].trace_id, "flood199", "newest entries survive");
        // The accounting matches what is actually stored.
        let actual: usize = store()
            .lock()
            .unwrap()
            .entries
            .iter()
            .map(Entry::size)
            .sum();
        assert_eq!(actual, stored_bytes());
        set_budget(DEFAULT_BUDGET_BYTES);
        set_enabled(false);
    }

    #[test]
    #[serial_test::serial]
    fn upstream_request_records_the_real_method() {
        set_enabled(true);
        clear();
        super::super::trace::sync_scope(Some("m1".to_string()), || {
            record_upstream_request(
                &http::Method::GET,
                "https://example.invalid/v1beta/models",
                &http::HeaderMap::new(),
                b"",
            );
        });
        let entry = get("m1").unwrap();
        assert_eq!(
            entry.upstream_request.unwrap().method.as_deref(),
            Some("GET")
        );
        set_enabled(false);
    }
}
