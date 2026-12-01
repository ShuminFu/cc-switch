//! OpenTelemetry trace export over OTLP/HTTP (JSON) (CCS-708).
//!
//! Opt-in (`proxyOtelEnabled` + `proxyOtelEndpoint`). Every proxied request
//! becomes one SERVER span, every upstream attempt one CLIENT child span, and
//! a provider switch a `failover` event on the request span. Attributes
//! follow the OpenTelemetry GenAI semantic conventions (`gen_ai.system`,
//! `gen_ai.operation.name`, `gen_ai.request.model`, `gen_ai.response.model`,
//! `gen_ai.usage.input_tokens` / `output_tokens`); CC Switch specifics live
//! under `cc_switch.*`. Prompt content is never exported unless
//! `proxyOtelCaptureContent` is on.
//!
//! The request is keyed by its CC Switch trace id ([`super::trace`]), so the
//! hooks — the trace middleware, the attempt loop, the usage recorder — need
//! no extra plumbing. A W3C `traceparent` sent by the client is honoured.
//!
//! The encoder is written by hand on `serde_json` + `reqwest` (already
//! dependencies) instead of the OpenTelemetry SDK crates: the proxy needs a
//! fixed span shape and the OTLP/JSON mapping is small.
//!
//! Export is bounded (CCS-913): finished requests go through a queue of
//! [`QUEUE_CAPACITY`] batches; when it is full (a slow or dead collector)
//! new spans are dropped and counted ([`dropped_spans`], exported on
//! `/metrics`). The HTTP client is cached per endpoint, bodies are gzipped,
//! a failed send is retried once, and `proxyOtelHeaders` adds collector
//! authentication headers.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Longest prompt text exported when content capture is on.
const MAX_CONTENT_CHARS: usize = 16 * 1024;
/// Spans sent per export request.
const MAX_BATCH: usize = 128;
/// How long the exporter waits for more spans before sending a batch.
const BATCH_WINDOW: Duration = Duration::from_millis(500);
const EXPORT_TIMEOUT: Duration = Duration::from_secs(5);
/// Requests tracked at once; older ones are dropped (a leak guard).
const MAX_PENDING: usize = 4096;
/// Finished requests waiting for export; beyond this they are dropped.
const QUEUE_CAPACITY: usize = 1024;
/// Pause before the one retry of a failed export.
const RETRY_DELAY: Duration = Duration::from_millis(500);

/// Export settings, read from the device settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtelConfig {
    /// Full OTLP/HTTP traces URL (`…/v1/traces`).
    pub traces_url: String,
    pub capture_content: bool,
    /// Extra request headers (collector authentication), CCS-913.
    pub headers: Vec<(String, String)>,
}

/// Parses `proxyOtelHeaders`: `name=value` pairs separated by commas or
/// newlines (the `OTEL_EXPORTER_OTLP_HEADERS` format; values may be
/// percent-encoded). Invalid pairs are skipped.
pub fn parse_headers(raw: &str) -> Vec<(String, String)> {
    raw.split([',', '\n'])
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            let name = name.trim();
            let value = url::form_urlencoded::parse(format!("v={}", value.trim()).as_bytes())
                .next()
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            let valid = http::HeaderName::from_bytes(name.as_bytes()).is_ok()
                && http::HeaderValue::from_str(&value).is_ok();
            (valid && !value.is_empty()).then(|| (name.to_string(), value))
        })
        .collect()
}

/// The OTLP traces URL for a configured endpoint: a base URL gets
/// `/v1/traces` appended, a URL that already names it is kept.
pub fn traces_url(endpoint: &str) -> Option<String> {
    let endpoint = endpoint.trim().trim_end_matches('/');
    if endpoint.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(endpoint).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if endpoint.ends_with("/v1/traces") {
        Some(endpoint.to_string())
    } else {
        Some(format!("{endpoint}/v1/traces"))
    }
}

/// The active export configuration, if export is enabled and configured.
/// Cached per settings generation (CCS-1107): the request path no longer
/// clones the whole settings on every request.
pub fn config() -> Option<OtelConfig> {
    type Cached = Option<(u64, Option<OtelConfig>)>;
    static CACHE: std::sync::RwLock<Cached> = std::sync::RwLock::new(None);
    let generation = crate::settings::settings_generation();
    if let Some((cached_at, config)) = CACHE.read().ok().as_deref().and_then(Option::as_ref) {
        if *cached_at == generation {
            return config.clone();
        }
    }
    let config = load_config();
    if let Ok(mut cache) = CACHE.write() {
        *cache = Some((generation, config.clone()));
    }
    config
}

fn load_config() -> Option<OtelConfig> {
    let settings = crate::settings::get_settings();
    if !settings.proxy_otel_enabled {
        return None;
    }
    let traces_url = traces_url(settings.proxy_otel_endpoint.as_deref()?)?;
    Some(OtelConfig {
        traces_url,
        capture_content: settings.proxy_otel_capture_content,
        headers: parse_headers(settings.proxy_otel_headers.as_deref().unwrap_or("")),
    })
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn random_hex(bytes: usize) -> String {
    let mut out = String::with_capacity(bytes * 2);
    while out.len() < bytes * 2 {
        out.push_str(&uuid::Uuid::new_v4().simple().to_string());
    }
    out.truncate(bytes * 2);
    out
}

/// Parses a W3C `traceparent` (`00-<trace>-<parent>-<flags>`).
pub fn parse_traceparent(value: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = value.trim().split('-').collect();
    if parts.len() < 4 || parts[0].len() != 2 || parts[0] == "ff" {
        return None;
    }
    let (trace, parent) = (parts[1], parts[2]);
    let hex = |s: &str, len: usize| {
        s.len() == len
            && s.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            && s.chars().any(|c| c != '0')
    };
    (hex(trace, 32) && hex(parent, 16)).then(|| (trace.to_string(), parent.to_string()))
}

#[derive(Debug, Clone)]
struct Attempt {
    span_id: String,
    provider_id: String,
    provider_name: String,
    start: u128,
    end: Option<u128>,
}

#[derive(Debug, Clone)]
struct Event {
    name: &'static str,
    time: u128,
    attributes: Vec<(String, Value)>,
}

#[derive(Debug)]
struct PendingRequest {
    config: OtelConfig,
    trace_id: String,
    span_id: String,
    parent_span_id: Option<String>,
    local_trace_id: String,
    start: u128,
    method: String,
    path: String,
    attributes: Vec<(String, Value)>,
    attempts: Vec<Attempt>,
    events: Vec<Event>,
    error: Option<String>,
    request_model: Option<String>,
}

fn registry() -> &'static Mutex<HashMap<String, PendingRequest>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, PendingRequest>>> = OnceLock::new();
    REGISTRY.get_or_init(Default::default)
}

fn with_current(f: impl FnOnce(&mut PendingRequest)) {
    let Some(id) = super::trace::current() else {
        return;
    };
    with_request(&id, f);
}

fn with_request(id: &str, f: impl FnOnce(&mut PendingRequest)) {
    let Ok(mut registry) = registry().lock() else {
        return;
    };
    if let Some(pending) = registry.get_mut(id) {
        f(pending);
    }
}

fn set_attr(attrs: &mut Vec<(String, Value)>, key: &str, value: Value) {
    if let Some(slot) = attrs.iter_mut().find(|(k, _)| k == key) {
        slot.1 = value;
    } else {
        attrs.push((key.to_string(), value));
    }
}

/// Ends the request span when dropped (after the response body finished).
pub struct RequestSpanGuard {
    id: String,
    status: u16,
}

impl RequestSpanGuard {
    pub fn set_status(&mut self, status: u16) {
        self.status = status;
    }
}

impl Drop for RequestSpanGuard {
    fn drop(&mut self) {
        end_request(&self.id, self.status);
    }
}

/// Starts the span of request `id` when export is enabled.
pub fn begin_request(
    id: &str,
    method: &str,
    path: &str,
    headers: &http::HeaderMap,
) -> Option<RequestSpanGuard> {
    // Only model traffic is traced, not health checks or scrapes.
    if matches!(path, "/health" | "/status" | "/metrics") {
        return None;
    }
    let config = config()?;
    let (trace_id, parent_span_id) = headers
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_traceparent)
        .map(|(trace, parent)| (trace, Some(parent)))
        .unwrap_or_else(|| (random_hex(16), None));
    let pending = PendingRequest {
        config,
        trace_id,
        span_id: random_hex(8),
        parent_span_id,
        local_trace_id: id.to_string(),
        start: now_nanos(),
        method: method.to_string(),
        path: path.to_string(),
        attributes: Vec::new(),
        attempts: Vec::new(),
        events: Vec::new(),
        error: None,
        request_model: None,
    };
    let mut registry = registry().lock().ok()?;
    if registry.len() >= MAX_PENDING {
        log::debug!("[OTel] too many open request spans; not tracing {id}");
        return None;
    }
    registry.insert(id.to_string(), pending);
    Some(RequestSpanGuard {
        id: id.to_string(),
        status: 0,
    })
}

/// An upstream attempt to `provider` starts; the previous attempt (if any)
/// ended without success and a `failover` event is added.
pub fn attempt_started(provider: &crate::provider::Provider) {
    with_current(|p| {
        let now = now_nanos();
        if let Some(prev) = p.attempts.last_mut() {
            prev.end.get_or_insert(now);
            let from = prev.provider_id.clone();
            p.events.push(Event {
                name: if from == provider.id {
                    "retry"
                } else {
                    "failover"
                },
                time: now,
                attributes: vec![
                    ("cc_switch.failover.from".into(), json!(from)),
                    ("cc_switch.failover.to".into(), json!(provider.id)),
                ],
            });
        }
        p.attempts.push(Attempt {
            span_id: random_hex(8),
            provider_id: provider.id.clone(),
            provider_name: provider.name.clone(),
            start: now,
            end: None,
        });
    });
}

/// GenAI system of an app's client protocol.
fn gen_ai_system(app: &str) -> &'static str {
    match app {
        "claude" | "claude-desktop" => "anthropic",
        "gemini" => "gcp.gemini",
        _ => "openai",
    }
}

/// The request model and, when content capture is on, the prompt.
pub fn record_request(app: &str, request_model: &str, body: &Value) {
    with_current(|p| {
        p.request_model = Some(request_model.to_string());
        set_attr(&mut p.attributes, "gen_ai.operation.name", json!("chat"));
        set_attr(
            &mut p.attributes,
            "gen_ai.system",
            json!(gen_ai_system(app)),
        );
        set_attr(
            &mut p.attributes,
            "gen_ai.request.model",
            json!(request_model),
        );
        set_attr(&mut p.attributes, "cc_switch.app", json!(app));
        if let Some(max) = body.get("max_tokens").and_then(Value::as_u64) {
            set_attr(&mut p.attributes, "gen_ai.request.max_tokens", json!(max));
        }
        if p.config.capture_content {
            let prompt = ["messages", "input", "contents"]
                .iter()
                .find_map(|k| body.get(*k))
                .map(|v| v.to_string());
            if let Some(mut prompt) = prompt {
                if prompt.chars().count() > MAX_CONTENT_CHARS {
                    prompt = prompt.chars().take(MAX_CONTENT_CHARS).collect();
                }
                set_attr(&mut p.attributes, "gen_ai.prompt", json!(prompt));
            }
            if let Some(system) = body.get("system") {
                let system: String = system.to_string().chars().take(MAX_CONTENT_CHARS).collect();
                set_attr(
                    &mut p.attributes,
                    "gen_ai.system_instructions",
                    json!(system),
                );
            }
        }
    });
}

/// Usage and outcome of the request (from the usage recorder).
pub fn record_usage(record: &super::usage::recorder::UsageRecord) {
    with_current(|p| {
        let attrs = &mut p.attributes;
        set_attr(attrs, "gen_ai.response.model", json!(record.model));
        set_attr(
            attrs,
            "gen_ai.usage.input_tokens",
            json!(record.usage.input_tokens),
        );
        set_attr(
            attrs,
            "gen_ai.usage.output_tokens",
            json!(record.usage.output_tokens),
        );
        set_attr(
            attrs,
            "gen_ai.usage.cache_read.input_tokens",
            json!(record.usage.cache_read_tokens),
        );
        set_attr(
            attrs,
            "gen_ai.usage.cache_creation.input_tokens",
            json!(record.usage.cache_creation_tokens),
        );
        set_attr(attrs, "cc_switch.provider.id", json!(record.provider_id));
        set_attr(attrs, "cc_switch.streaming", json!(record.is_streaming));
        if let Some(key) = &record.inbound_key_id {
            set_attr(attrs, "cc_switch.inbound_key.id", json!(key));
        }
        if let Some(ms) = record.first_token_ms {
            set_attr(attrs, "cc_switch.time_to_first_token_ms", json!(ms));
        }
        if let Some(last) = p.attempts.last_mut() {
            last.end.get_or_insert(now_nanos());
        }
    });
}

/// The request failed after all attempts. Upstream error text can echo the
/// request, so it is exported only with content capture on; otherwise the
/// span carries the status code alone.
pub fn record_error(provider_id: &str, status: u16, message: &str) {
    with_current(|p| {
        set_attr(
            &mut p.attributes,
            "cc_switch.provider.id",
            json!(provider_id),
        );
        p.error = Some(if p.config.capture_content {
            message.chars().take(1024).collect()
        } else {
            format!("HTTP {status}")
        });
    });
}

fn attr_value(value: &Value) -> Value {
    match value {
        Value::Bool(b) => json!({ "boolValue": b }),
        Value::Number(n) if n.is_i64() || n.is_u64() => json!({ "intValue": n.to_string() }),
        Value::Number(n) => json!({ "doubleValue": n.as_f64() }),
        Value::String(s) => json!({ "stringValue": s }),
        other => json!({ "stringValue": other.to_string() }),
    }
}

fn attributes(attrs: &[(String, Value)]) -> Value {
    Value::Array(
        attrs
            .iter()
            .map(|(k, v)| json!({ "key": k, "value": attr_value(v) }))
            .collect(),
    )
}

/// Builds the OTLP spans of a finished request.
fn build_spans(p: PendingRequest, status: u16) -> Vec<Value> {
    let end = now_nanos();
    let failed = status >= 500 || status == 0 || p.error.is_some();
    let model = p.request_model.clone().unwrap_or_default();
    let mut attrs = p.attributes.clone();
    set_attr(&mut attrs, "http.request.method", json!(p.method));
    set_attr(&mut attrs, "url.path", json!(p.path));
    if status != 0 {
        set_attr(&mut attrs, "http.response.status_code", json!(status));
    }
    set_attr(&mut attrs, "cc_switch.trace_id", json!(p.local_trace_id));
    set_attr(&mut attrs, "cc_switch.attempts", json!(p.attempts.len()));
    if let Some(error) = &p.error {
        set_attr(&mut attrs, "error.type", json!(error));
    }
    let name = if model.is_empty() {
        format!("{} {}", p.method, p.path)
    } else {
        format!("chat {model}")
    };
    let mut request_span = json!({
        "traceId": p.trace_id,
        "spanId": p.span_id,
        "name": name,
        "kind": 2,
        "startTimeUnixNano": p.start.to_string(),
        "endTimeUnixNano": end.to_string(),
        "attributes": attributes(&attrs),
        "events": p.events.iter().map(|e| json!({
            "timeUnixNano": e.time.to_string(),
            "name": e.name,
            "attributes": attributes(&e.attributes),
        })).collect::<Vec<_>>(),
        "status": if failed {
            json!({ "code": 2, "message": p.error.clone().unwrap_or_else(|| format!("HTTP {status}")) })
        } else {
            json!({ "code": 1 })
        },
    });
    if let Some(parent) = &p.parent_span_id {
        request_span["parentSpanId"] = json!(parent);
    }

    let last = p.attempts.len().saturating_sub(1);
    let mut spans = vec![request_span];
    for (i, a) in p.attempts.iter().enumerate() {
        let ok = i == last && !failed;
        spans.push(json!({
            "traceId": p.trace_id,
            "spanId": a.span_id,
            "parentSpanId": p.span_id,
            "name": format!("attempt {}", a.provider_name),
            "kind": 3,
            "startTimeUnixNano": a.start.to_string(),
            "endTimeUnixNano": a.end.unwrap_or(end).to_string(),
            "attributes": attributes(&[
                ("cc_switch.provider.id".into(), json!(a.provider_id)),
                ("cc_switch.provider.name".into(), json!(a.provider_name)),
                ("cc_switch.attempt.index".into(), json!(i)),
                ("gen_ai.request.model".into(), json!(model)),
            ]),
            "status": if ok { json!({ "code": 1 }) } else { json!({ "code": 2 }) },
        }));
    }
    spans
}

/// Wraps spans in an OTLP `ExportTraceServiceRequest`.
pub fn export_request(spans: Vec<Value>) -> Value {
    json!({
        "resourceSpans": [{
            "resource": {
                "attributes": attributes(&[
                    ("service.name".into(), json!("cc-switch")),
                    ("service.version".into(), json!(env!("CARGO_PKG_VERSION"))),
                ]),
            },
            "scopeSpans": [{
                "scope": { "name": "cc-switch.proxy", "version": env!("CARGO_PKG_VERSION") },
                "spans": spans,
            }],
        }],
    })
}

fn end_request(id: &str, status: u16) {
    let pending = match registry().lock() {
        Ok(mut registry) => registry.remove(id),
        Err(_) => None,
    };
    let Some(pending) = pending else {
        return;
    };
    let target = Target {
        url: pending.config.traces_url.clone(),
        headers: pending.config.headers.clone(),
    };
    let spans = build_spans(pending, status);
    enqueue(target, spans);
}

/// Where a batch goes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    url: String,
    headers: Vec<(String, String)>,
}

type Batch = (Target, Vec<Value>);

static DROPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Spans dropped because the export queue was full (CCS-913).
pub fn dropped_spans() -> u64 {
    DROPPED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Queues a batch without waiting; a full queue drops it and counts its
/// spans.
fn push(tx: &tokio::sync::mpsc::Sender<Batch>, batch: Batch) -> bool {
    let spans = batch.1.len() as u64;
    match tx.try_send(batch) {
        Ok(()) => true,
        Err(_) => {
            DROPPED.fetch_add(spans, std::sync::atomic::Ordering::Relaxed);
            false
        }
    }
}

fn enqueue(target: Target, spans: Vec<Value>) {
    static SENDER: OnceLock<tokio::sync::mpsc::Sender<Batch>> = OnceLock::new();
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = tokio::sync::mpsc::channel(QUEUE_CAPACITY);
        tokio::spawn(export_loop(rx));
        tx
    });
    push(sender, (target, spans));
}

fn is_loopback_url(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .is_some_and(|h| {
            h == "localhost"
                || h.trim_start_matches('[')
                    .trim_end_matches(']')
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        })
}

/// The HTTP client for `url` (CCS-913): built once and reused, rebuilt only
/// when the endpoint moves between a loopback and a remote host.
fn export_client(url: &str) -> reqwest::Client {
    static CLIENT: OnceLock<Mutex<Option<(bool, reqwest::Client)>>> = OnceLock::new();
    let loopback = is_loopback_url(url);
    let cache = CLIENT.get_or_init(Default::default);
    if let Ok(guard) = cache.lock() {
        if let Some((cached_loopback, client)) = guard.as_ref() {
            if *cached_loopback == loopback {
                return client.clone();
            }
        }
    }
    let builder = reqwest::Client::builder().timeout(EXPORT_TIMEOUT);
    let builder = if loopback {
        builder.no_proxy()
    } else {
        builder
    };
    let client = builder.build().unwrap_or_default();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((loopback, client.clone()));
    }
    client
}

async fn export_loop(mut rx: tokio::sync::mpsc::Receiver<Batch>) {
    while let Some((target, mut spans)) = rx.recv().await {
        // Gather what arrives within the batch window for the same target.
        let deadline = tokio::time::Instant::now() + BATCH_WINDOW;
        let mut later = Vec::new();
        while spans.len() < MAX_BATCH {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some((t, s))) if t == target => spans.extend(s),
                Ok(Some(other)) => later.push(other),
                _ => break,
            }
        }
        send(&target, spans).await;
        for (t, s) in later {
            send(&t, s).await;
        }
    }
}

fn gzip(bytes: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).ok()?;
    encoder.finish().ok()
}

/// One export attempt; `Ok(false)` is a failure worth one retry.
async fn send_once(target: &Target, body: &[u8], gzipped: bool) -> Result<bool, String> {
    let mut request = export_client(&target.url)
        .post(&target.url)
        .header(http::header::CONTENT_TYPE, "application/json");
    if gzipped {
        request = request.header(http::header::CONTENT_ENCODING, "gzip");
    }
    for (name, value) in &target.headers {
        request = request.header(name.as_str(), value.as_str());
    }
    match request.body(body.to_vec()).send().await {
        Ok(resp) if resp.status().is_success() => Ok(true),
        Ok(resp) => {
            let status = resp.status();
            if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                Ok(false)
            } else {
                Err(format!("HTTP {status}"))
            }
        }
        Err(e) => {
            log::debug!("[OTel] export to {} failed: {e}", target.url);
            Ok(false)
        }
    }
}

/// Sends spans to `target`, gzipped, with one retry. Returns whether the
/// collector accepted them.
async fn send(target: &Target, spans: Vec<Value>) -> bool {
    let Ok(json) = serde_json::to_vec(&export_request(spans)) else {
        return false;
    };
    let (body, gzipped) = match gzip(&json) {
        Some(compressed) => (compressed, true),
        None => (json, false),
    };
    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(RETRY_DELAY).await;
        }
        match send_once(target, &body, gzipped).await {
            Ok(true) => return true,
            Ok(false) => continue,
            Err(e) => {
                log::debug!("[OTel] export to {} failed: {e}", target.url);
                return false;
            }
        }
    }
    false
}

/// Exposition lines of the exporter's own counters, appended to `/metrics`.
pub fn render_prometheus() -> String {
    format!(
        "# HELP ccswitch_otel_spans_dropped_total Spans dropped because the OTLP export queue was full.\n\
         # TYPE ccswitch_otel_spans_dropped_total counter\n\
         ccswitch_otel_spans_dropped_total {}\n",
        dropped_spans()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_url_normalisation() {
        assert_eq!(
            traces_url("http://localhost:4318").as_deref(),
            Some("http://localhost:4318/v1/traces")
        );
        assert_eq!(
            traces_url("http://collector:4318/v1/traces/").as_deref(),
            Some("http://collector:4318/v1/traces")
        );
        assert_eq!(traces_url(""), None);
        assert_eq!(traces_url("ftp://x"), None);
        assert_eq!(traces_url("not a url"), None);
    }

    #[test]
    fn traceparent_parsing() {
        let tp = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        assert_eq!(
            parse_traceparent(tp),
            Some((
                "4bf92f3577b34da6a3ce929d0e0e4736".into(),
                "00f067aa0ba902b7".into()
            ))
        );
        for bad in [
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
            "00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01",
            "ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            "garbage",
        ] {
            assert_eq!(parse_traceparent(bad), None, "{bad}");
        }
    }

    fn pending(capture: bool) -> PendingRequest {
        PendingRequest {
            config: OtelConfig {
                traces_url: "http://localhost:4318/v1/traces".into(),
                capture_content: capture,
                headers: Vec::new(),
            },
            trace_id: random_hex(16),
            span_id: random_hex(8),
            parent_span_id: None,
            local_trace_id: "abc".into(),
            start: now_nanos(),
            method: "POST".into(),
            path: "/v1/messages".into(),
            attributes: Vec::new(),
            attempts: Vec::new(),
            events: Vec::new(),
            error: None,
            request_model: Some("test-model".into()),
        }
    }

    #[test]
    fn spans_have_otlp_shape_and_ids() {
        let mut p = pending(false);
        p.attempts.push(Attempt {
            span_id: random_hex(8),
            provider_id: "a".into(),
            provider_name: "A".into(),
            start: now_nanos(),
            end: Some(now_nanos()),
        });
        p.attempts.push(Attempt {
            span_id: random_hex(8),
            provider_id: "b".into(),
            provider_name: "B".into(),
            start: now_nanos(),
            end: None,
        });
        let trace_id = p.trace_id.clone();
        let spans = build_spans(p, 200);
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0]["kind"], 2);
        assert_eq!(spans[0]["name"], "chat test-model");
        assert_eq!(spans[0]["status"]["code"], 1);
        assert_eq!(spans[1]["status"]["code"], 2, "first attempt failed");
        assert_eq!(spans[2]["status"]["code"], 1, "last attempt succeeded");
        for span in &spans {
            assert_eq!(span["traceId"], json!(trace_id));
            assert_eq!(span["spanId"].as_str().unwrap().len(), 16);
        }
        assert_eq!(spans[1]["parentSpanId"], spans[0]["spanId"]);
        let request = export_request(spans);
        assert_eq!(
            request["resourceSpans"][0]["resource"]["attributes"][0]["value"]["stringValue"],
            "cc-switch"
        );
    }

    #[test]
    fn header_parsing() {
        assert_eq!(
            parse_headers("Authorization=Bearer%20abc, x-team = ops\nbad header=x,empty="),
            vec![
                ("Authorization".to_string(), "Bearer abc".to_string()),
                ("x-team".to_string(), "ops".to_string()),
            ]
        );
        assert!(parse_headers("").is_empty());
    }

    /// CCS-913: with nothing draining the queue (a collector that never
    /// answers), memory stays bounded by the queue and every dropped span is
    /// counted.
    #[tokio::test]
    async fn full_queue_drops_and_counts() {
        let (tx, rx) = tokio::sync::mpsc::channel::<Batch>(8);
        let target = Target {
            url: "http://127.0.0.1:9/v1/traces".into(),
            headers: Vec::new(),
        };
        let before = dropped_spans();
        let mut accepted = 0;
        for _ in 0..100_000 {
            if push(&tx, (target.clone(), vec![json!({})])) {
                accepted += 1;
            }
        }
        assert_eq!(accepted, 8);
        assert_eq!(rx.len(), 8);
        assert!(dropped_spans() - before >= 100_000 - 8);
        assert!(render_prometheus().contains("ccswitch_otel_spans_dropped_total"));
    }

    /// CCS-913: export carries the configured auth header, gzipped, and is
    /// retried once after a server error.
    #[tokio::test]
    async fn export_sends_auth_headers_gzipped_with_one_retry() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let calls = Arc::new(AtomicUsize::new(0));
        let received: Arc<Mutex<Vec<Value>>> = Default::default();
        let (seen_calls, sink) = (calls.clone(), received.clone());
        let app = axum::Router::new().route(
            "/v1/traces",
            axum::routing::post(move |headers: http::HeaderMap, body: bytes::Bytes| {
                let (calls, sink) = (seen_calls.clone(), sink.clone());
                async move {
                    if headers.get("authorization").and_then(|v| v.to_str().ok())
                        != Some("Bearer collector-token")
                    {
                        return http::StatusCode::UNAUTHORIZED;
                    }
                    // The first authorised call fails, to exercise the retry.
                    if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        return http::StatusCode::SERVICE_UNAVAILABLE;
                    }
                    assert_eq!(
                        headers
                            .get("content-encoding")
                            .and_then(|v| v.to_str().ok()),
                        Some("gzip")
                    );
                    let mut json = Vec::new();
                    std::io::Read::read_to_end(
                        &mut flate2::read::GzDecoder::new(&body[..]),
                        &mut json,
                    )
                    .unwrap();
                    sink.lock()
                        .unwrap()
                        .push(serde_json::from_slice(&json).unwrap());
                    http::StatusCode::OK
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let url = format!("http://{addr}/v1/traces");

        let without = Target {
            url: url.clone(),
            headers: Vec::new(),
        };
        assert!(!send(&without, vec![json!({"name": "s"})]).await);

        let with = Target {
            url,
            headers: parse_headers("Authorization=Bearer collector-token"),
        };
        assert!(send(&with, vec![json!({"name": "s"})]).await);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let got = received.lock().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0]["resourceSpans"][0]["scopeSpans"][0]["spans"][0]["name"],
            "s"
        );
    }

    #[test]
    fn attribute_encoding() {
        assert_eq!(attr_value(&json!(5)), json!({"intValue": "5"}));
        assert_eq!(attr_value(&json!(true)), json!({"boolValue": true}));
        assert_eq!(attr_value(&json!(0.5)), json!({"doubleValue": 0.5}));
        assert_eq!(attr_value(&json!("x")), json!({"stringValue": "x"}));
    }

    /// CCS-1107: the export config is cached until the settings change.
    #[test]
    #[serial_test::serial]
    fn config_is_cached_per_settings_generation() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        crate::settings::reload_settings().unwrap();
        assert_eq!(config(), None);
        let generation = crate::settings::settings_generation();
        assert_eq!(config(), None);
        assert_eq!(crate::settings::settings_generation(), generation);

        crate::settings::update_settings(crate::settings::AppSettings {
            proxy_otel_enabled: true,
            proxy_otel_endpoint: Some("http://127.0.0.1:4318".into()),
            ..Default::default()
        })
        .unwrap();
        assert!(crate::settings::settings_generation() > generation);
        assert_eq!(
            config().map(|c| c.traces_url),
            Some("http://127.0.0.1:4318/v1/traces".to_string())
        );

        crate::settings::update_settings(crate::settings::AppSettings::default()).unwrap();
        assert_eq!(config(), None);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}
