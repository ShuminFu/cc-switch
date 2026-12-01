//! Request inspector and replay (PRX-F3).
//!
//! Keeps a ring buffer of the last [`MAX_ENTRIES`] upstream attempts as they
//! leave the proxy: after header rewrite, model mapping, rectifiers and cache
//! injection. Credentials are always redacted. Request/response bodies are
//! only kept when the user has turned on "log proxy request content"
//! (`logProxyBodies`); without it an entry holds metadata only and cannot be
//! replayed.
//!
//! Replay sends the stored client request back through the local proxy (the
//! normal handler → forwarder path) with a per-server secret header that pins
//! the provider. The header is stripped before anything goes upstream.

use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Number of attempts kept in memory.
pub const MAX_ENTRIES: usize = 50;
/// Outbound body excerpt shown in the UI.
const MAX_SHOWN_BODY_BYTES: usize = 16 * 1024;
/// Largest client body kept for replay.
const MAX_REPLAY_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Error response excerpt.
const MAX_RESPONSE_BODY_BYTES: usize = 8 * 1024;

/// Internal header that pins a replayed request to one provider:
/// `<server secret>:<provider id>`. Never forwarded upstream.
pub const REPLAY_HEADER: &str = "x-cc-switch-replay";

const REDACTED: &str = "[REDACTED]";

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct InspectorHeader {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct InspectorEntry {
    pub id: u64,
    /// Unix milliseconds when the attempt was sent.
    pub started_at: i64,
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: String,
    pub method: String,
    /// Client-side endpoint (path + query, secrets removed).
    pub endpoint: String,
    /// Upstream URL with query secrets removed.
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub request_headers: Vec<InspectorHeader>,
    /// Redacted outbound body; only with content logging enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    pub response_headers: Vec<InspectorHeader>,
    /// Error-response excerpt; only with content logging enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// True when the stored client request can be replayed.
    pub replayable: bool,
    /// True when this attempt was itself a replay.
    pub is_replay: bool,
    /// Whether bodies were captured for this entry.
    pub content_captured: bool,
    #[serde(skip)]
    pub(crate) replay: Option<ReplayPayload>,
}

/// Client request kept for replay (never serialized to the UI).
#[derive(Debug, Clone)]
pub(crate) struct ReplayPayload {
    pub local_path: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

/// Everything needed to open an entry, gathered by the forwarder.
pub struct InspectStart<'a> {
    pub app_type: &'a crate::app_config::AppType,
    pub provider_id: &'a str,
    pub provider_name: &'a str,
    pub method: &'a http::Method,
    pub endpoint: &'a str,
    pub url: &'a str,
    pub outbound_headers: &'a http::HeaderMap,
    pub outbound_body: &'a serde_json::Value,
    pub client_headers: &'a http::HeaderMap,
    pub client_body: &'a serde_json::Value,
}

pub struct RequestInspector {
    entries: Mutex<VecDeque<InspectorEntry>>,
    next_id: AtomicU64,
    replay_secret: String,
}

impl Default for RequestInspector {
    fn default() -> Self {
        Self::new()
    }
}

/// Headers whose values are never shown, whatever their name looks like.
fn is_secret_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(
        n.as_str(),
        "authorization"
            | "proxy-authorization"
            | "x-api-key"
            | "x-goog-api-key"
            | "api-key"
            | "cookie"
            | "set-cookie"
            | "chatgpt-account-id"
            | REPLAY_HEADER
            | super::access_guard::PROXY_ACCESS_TOKEN_HEADER
    ) || n.contains("token")
        || n.contains("secret")
        || n.contains("password")
        || n.ends_with("-key")
        || n.contains("api-key")
        || n.contains("session")
}

pub fn redact_headers(headers: &http::HeaderMap) -> Vec<InspectorHeader> {
    headers
        .iter()
        .map(|(name, value)| InspectorHeader {
            name: name.as_str().to_string(),
            value: if is_secret_header(name.as_str()) || value.is_sensitive() {
                REDACTED.to_string()
            } else {
                value.to_str().unwrap_or("<binary>").to_string()
            },
        })
        .collect()
}

/// Removes credential-looking query parameters (`key`, `api_key`, `token`, …).
pub fn redact_query(url_or_path: &str) -> String {
    let Some((base, query)) = url_or_path.split_once('?') else {
        return url_or_path.to_string();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
            !(key == "key"
                || key.contains("token")
                || key.contains("secret")
                || key.contains("api_key")
                || key.contains("apikey")
                || key == "sig"
                || key == "signature")
        })
        .collect();
    if kept.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", kept.join("&"))
    }
}

/// Masks JSON string values whose key looks like a credential, then applies
/// the shared log redaction (base64 blobs, truncation).
pub fn redact_body(body: &serde_json::Value, max: usize) -> String {
    fn walk(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(map) => {
                for (k, child) in map.iter_mut() {
                    let key = k.to_ascii_lowercase();
                    let secret = key.contains("api_key")
                        || key.contains("apikey")
                        || key.contains("token") && !key.contains("tokens")
                        || key.contains("secret")
                        || key.contains("password")
                        || key == "authorization";
                    if secret && child.is_string() {
                        *child = serde_json::Value::String(REDACTED.to_string());
                    } else {
                        walk(child);
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(walk),
            _ => {}
        }
    }
    let mut copy = body.clone();
    walk(&mut copy);
    let text = serde_json::to_string_pretty(&copy).unwrap_or_default();
    let redacted = super::body_log::redact_for_log(&text);
    truncate(&redacted, max)
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…(truncated)", &s[..end])
}

/// Local route for replaying a client request, or `None` when the app cannot
/// be replayed through a plain local request (Claude Desktop needs its gateway
/// secret; additive apps are pinned by path already).
fn local_replay_path(app_type: &crate::app_config::AppType, endpoint: &str) -> Option<String> {
    use crate::app_config::AppType;
    let endpoint = redact_query(endpoint);
    match app_type {
        AppType::Claude | AppType::Codex | AppType::Gemini => Some(endpoint),
        AppType::GrokBuild => Some(format!("/grokbuild/v1{endpoint}")),
        _ => None,
    }
}

/// Client headers worth replaying (protocol headers only, no credentials or
/// hop-by-hop headers).
fn replay_headers(headers: &http::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| {
            let n = name.as_str();
            !is_secret_header(n)
                && !super::forwarder::is_request_hop_by_hop_or_private(n)
                && !matches!(
                    n,
                    "host" | "content-length" | "content-encoding" | "transfer-encoding"
                )
        })
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|v| (name.as_str().to_string(), v.to_string()))
        })
        .collect()
}

impl RequestInspector {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(VecDeque::with_capacity(MAX_ENTRIES)),
            next_id: AtomicU64::new(1),
            replay_secret: uuid::Uuid::new_v4().simple().to_string(),
        }
    }

    pub fn replay_secret(&self) -> &str {
        &self.replay_secret
    }

    /// Provider id pinned by a valid replay header.
    pub fn replay_target(&self, headers: &http::HeaderMap) -> Option<String> {
        let raw = headers.get(REPLAY_HEADER)?.to_str().ok()?;
        let (secret, provider) = raw.split_once(':')?;
        (super::access_guard::constant_time_eq(secret.as_bytes(), self.replay_secret.as_bytes())
            && !provider.is_empty())
        .then(|| provider.to_string())
    }

    /// Records an attempt that is about to be sent; returns a guard that
    /// fills in the outcome.
    pub fn begin(self: &Arc<Self>, start: InspectStart<'_>) -> InspectGuard {
        let capture = crate::settings::log_proxy_bodies_enabled();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let local_path = local_replay_path(start.app_type, start.endpoint);
        let replay = match (&local_path, capture) {
            (Some(path), true) => {
                let body = if start.client_body.is_null() {
                    None
                } else {
                    serde_json::to_vec(start.client_body).ok()
                };
                let fits = body
                    .as_ref()
                    .is_none_or(|b| b.len() <= MAX_REPLAY_BODY_BYTES);
                fits.then(|| ReplayPayload {
                    local_path: path.clone(),
                    method: start.method.as_str().to_string(),
                    headers: replay_headers(start.client_headers),
                    body,
                })
            }
            _ => None,
        };
        let entry = InspectorEntry {
            id,
            started_at: chrono::Utc::now().timestamp_millis(),
            app_type: start.app_type.as_str().to_string(),
            provider_id: start.provider_id.to_string(),
            provider_name: start.provider_name.to_string(),
            method: start.method.as_str().to_string(),
            endpoint: redact_query(start.endpoint),
            url: redact_query(start.url),
            model: start
                .outbound_body
                .get("model")
                .and_then(|m| m.as_str())
                .map(str::to_string),
            request_headers: redact_headers(start.outbound_headers),
            request_body: (capture && !start.outbound_body.is_null())
                .then(|| redact_body(start.outbound_body, MAX_SHOWN_BODY_BYTES)),
            status: None,
            response_headers: Vec::new(),
            response_body: None,
            error: None,
            duration_ms: None,
            replayable: replay.is_some(),
            is_replay: start.client_headers.contains_key(REPLAY_HEADER),
            content_captured: capture,
            replay,
        };
        if let Ok(mut entries) = self.entries.lock() {
            if entries.len() >= MAX_ENTRIES {
                entries.pop_front();
            }
            entries.push_back(entry);
        }
        InspectGuard {
            inspector: Arc::clone(self),
            id,
            started: std::time::Instant::now(),
            finished: false,
        }
    }

    fn update(&self, id: u64, f: impl FnOnce(&mut InspectorEntry)) {
        if let Ok(mut entries) = self.entries.lock() {
            if let Some(entry) = entries.iter_mut().rev().find(|e| e.id == id) {
                f(entry);
            }
        }
    }

    /// Newest first.
    pub fn list(&self) -> Vec<InspectorEntry> {
        self.entries
            .lock()
            .map(|e| e.iter().rev().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut e) = self.entries.lock() {
            e.clear();
        }
    }

    pub(crate) fn replay_payload(&self, id: u64) -> Option<(String, ReplayPayload)> {
        let entries = self.entries.lock().ok()?;
        let entry = entries.iter().find(|e| e.id == id)?;
        Some((entry.app_type.clone(), entry.replay.clone()?))
    }
}

/// Fills in an entry's outcome. Dropping it unfinished marks the attempt as
/// failed before an upstream response arrived.
pub struct InspectGuard {
    inspector: Arc<RequestInspector>,
    id: u64,
    started: std::time::Instant,
    finished: bool,
}

impl InspectGuard {
    pub fn finish(mut self, status: u16, headers: &http::HeaderMap, error_body: Option<&str>) {
        self.finished = true;
        let duration = self.started.elapsed().as_millis() as u64;
        let capture = crate::settings::log_proxy_bodies_enabled();
        self.inspector.update(self.id, |e| {
            e.status = Some(status);
            e.duration_ms = Some(duration);
            e.response_headers = redact_headers(headers);
            if capture {
                e.response_body = error_body.map(|b| {
                    truncate(&super::body_log::redact_for_log(b), MAX_RESPONSE_BODY_BYTES)
                });
            }
        });
    }
}

impl Drop for InspectGuard {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let duration = self.started.elapsed().as_millis() as u64;
        self.inspector.update(self.id, |e| {
            e.duration_ms = Some(duration);
            e.error = Some("no upstream response (connection error, timeout or cancelled)".into());
        });
    }
}

/// Result of a replay, shown in the inspector.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplayResult {
    pub status: u16,
    pub duration_ms: u64,
    pub headers: Vec<InspectorHeader>,
    /// Response body excerpt (redacted, truncated).
    pub body: String,
}

/// Maximum response bytes read back from a replay.
const MAX_REPLAY_RESPONSE_BYTES: usize = 64 * 1024;

/// Sends the stored request through the local proxy with the provider pinned.
pub async fn replay(
    inspector: &RequestInspector,
    entry_id: u64,
    provider_id: &str,
    listen_address: &str,
    port: u16,
) -> Result<ReplayResult, String> {
    let (_, payload) = inspector
        .replay_payload(entry_id)
        .ok_or_else(|| "This entry cannot be replayed (no stored request content)".to_string())?;
    let host = match listen_address {
        "0.0.0.0" | "" => "127.0.0.1".to_string(),
        "::" | "[::]" => "[::1]".to_string(),
        other if other.contains(':') && !other.starts_with('[') => format!("[{other}]"),
        other => other.to_string(),
    };
    let url = format!("http://{host}:{port}{}", payload.local_path);
    let method = http::Method::from_bytes(payload.method.as_bytes())
        .map_err(|e| format!("invalid method: {e}"))?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.request(method, &url);
    for (name, value) in &payload.headers {
        request = request.header(name, value);
    }
    request = request.header(
        REPLAY_HEADER,
        format!("{}:{provider_id}", inspector.replay_secret()),
    );
    if let Some(body) = payload.body {
        request = request
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(body);
    }
    let started = std::time::Instant::now();
    let mut response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let headers = redact_headers(response.headers());
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        buf.extend_from_slice(&chunk);
        if buf.len() >= MAX_REPLAY_RESPONSE_BYTES {
            buf.truncate(MAX_REPLAY_RESPONSE_BYTES);
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    Ok(ReplayResult {
        status,
        duration_ms: started.elapsed().as_millis() as u64,
        headers,
        body: super::body_log::redact_for_log_with_limit(&text, MAX_REPLAY_RESPONSE_BYTES),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secret_headers_are_redacted() {
        let mut h = http::HeaderMap::new();
        h.insert("authorization", "Bearer sk-live".parse().unwrap());
        h.insert("x-api-key", "sk-ant".parse().unwrap());
        h.insert("x-goog-api-key", "g".parse().unwrap());
        h.insert("x-custom-token", "t".parse().unwrap());
        h.insert("anthropic-version", "2023-06-01".parse().unwrap());
        let mut sensitive = http::HeaderValue::from_static("hidden");
        sensitive.set_sensitive(true);
        h.insert("x-other", sensitive);
        let out = redact_headers(&h);
        let get = |n: &str| out.iter().find(|x| x.name == n).unwrap().value.clone();
        assert_eq!(get("authorization"), REDACTED);
        assert_eq!(get("x-api-key"), REDACTED);
        assert_eq!(get("x-goog-api-key"), REDACTED);
        assert_eq!(get("x-custom-token"), REDACTED);
        assert_eq!(get("x-other"), REDACTED);
        assert_eq!(get("anthropic-version"), "2023-06-01");
    }

    #[test]
    fn query_and_body_secrets_are_removed() {
        assert_eq!(
            redact_query("https://x/v1beta/models/m:gen?key=AIza&alt=sse"),
            "https://x/v1beta/models/m:gen?alt=sse"
        );
        assert_eq!(redact_query("/v1/messages?access_token=1"), "/v1/messages");
        let body = json!({"model": "m", "api_key": "sk", "nested": {"refresh_token": "r"}, "max_tokens": 5});
        let out = redact_body(&body, 10_000);
        assert!(!out.contains("\"sk\""));
        assert!(!out.contains("\"r\""));
        assert!(out.contains("max_tokens"));
    }

    fn start<'a>(
        app: &'a crate::app_config::AppType,
        headers: &'a http::HeaderMap,
        body: &'a serde_json::Value,
    ) -> InspectStart<'a> {
        InspectStart {
            app_type: app,
            provider_id: "p1",
            provider_name: "P1",
            method: &http::Method::POST,
            endpoint: "/v1/messages",
            url: "https://up/v1/messages",
            outbound_headers: headers,
            outbound_body: body,
            client_headers: headers,
            client_body: body,
        }
    }

    #[test]
    fn ring_buffer_keeps_newest_and_records_outcome() {
        let inspector = Arc::new(RequestInspector::new());
        let app = crate::app_config::AppType::Claude;
        let headers = http::HeaderMap::new();
        let body = json!({"model": "m"});
        for _ in 0..(MAX_ENTRIES + 5) {
            inspector
                .begin(start(&app, &headers, &body))
                .finish(200, &headers, None);
        }
        let list = inspector.list();
        assert_eq!(list.len(), MAX_ENTRIES);
        assert_eq!(list[0].id, (MAX_ENTRIES + 5) as u64);
        assert_eq!(list[0].status, Some(200));

        // A dropped guard marks the attempt failed.
        drop(inspector.begin(start(&app, &headers, &body)));
        let newest = &inspector.list()[0];
        assert!(newest.status.is_none());
        assert!(newest.error.is_some());
    }

    #[test]
    fn replay_header_requires_the_server_secret() {
        let inspector = RequestInspector::new();
        let mut h = http::HeaderMap::new();
        h.insert(REPLAY_HEADER, "wrong:p1".parse().unwrap());
        assert!(inspector.replay_target(&h).is_none());
        h.insert(
            REPLAY_HEADER,
            format!("{}:p1", inspector.replay_secret()).parse().unwrap(),
        );
        assert_eq!(inspector.replay_target(&h).as_deref(), Some("p1"));
    }

    #[test]
    fn replay_paths_by_app() {
        use crate::app_config::AppType;
        assert_eq!(
            local_replay_path(&AppType::GrokBuild, "/responses").as_deref(),
            Some("/grokbuild/v1/responses")
        );
        assert_eq!(
            local_replay_path(&AppType::Gemini, "/v1beta/models/m:gen?key=x&alt=sse").as_deref(),
            Some("/v1beta/models/m:gen?alt=sse")
        );
        assert!(local_replay_path(&AppType::ClaudeDesktop, "/v1/messages").is_none());
    }
}
