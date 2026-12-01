//! OpenTelemetry export of proxy traces (OB-08, ADR-0019).
//!
//! Opt-in (`proxy_otel` setting, off by default). Every proxied request
//! becomes one trace: a root span for the client request and one child span
//! per upstream attempt (failover, same-provider retries and rectifier
//! retries each count). Spans carry the provider, model, HTTP status, token
//! counts and estimated cost; **never request or response bodies, headers or
//! error texts** (upstream errors are reduced to a status and an
//! `error.type`).
//!
//! * Recording: the forwarder appends an [`AttemptSpan`] to the request's
//!   [`crate::proxy::request_meta::RequestMeta`] (only while export is on);
//!   the usage logger hands the finished request to [`observe_request_log`].
//! * Export: a bounded queue ([`QUEUE_CAPACITY`] traces, full = dropped) is
//!   drained by one background task that batches spans and POSTs OTLP/HTTP
//!   JSON to `<endpoint>/v1/traces`, off the request path. The task exists
//!   only while export is enabled ([`exporter_running`]).

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::database::Database;
use crate::error::AppError;
use crate::proxy::usage::logger::RequestLog;

pub const OTEL_SETTINGS_KEY: &str = "proxy_otel";
/// Keychain account of the collector token.
pub const TOKEN_ACCOUNT: &str = "settings/proxy_otel_token";
/// Traces waiting for export; more are dropped.
pub const QUEUE_CAPACITY: usize = 1024;
/// Spans per OTLP request.
const MAX_BATCH_SPANS: usize = 512;
const EXPORT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_SERVICE_NAME: &str = "cc-switch";

fn default_service_name() -> String {
    DEFAULT_SERVICE_NAME.to_string()
}

/// Stored configuration (`token` is a keychain reference when available).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredOtel {
    enabled: bool,
    endpoint: String,
    service_name: String,
    token: Option<String>,
}

/// What the UI sees (never the token).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtelSettings {
    pub enabled: bool,
    /// Collector base URL (`http://localhost:4318`) or full traces URL.
    pub endpoint: String,
    pub service_name: String,
    pub has_token: bool,
}

/// Update from the UI. `token`: `None` keeps, `""` removes, else replaces.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtelUpdate {
    pub enabled: bool,
    pub endpoint: String,
    #[serde(default = "default_service_name")]
    pub service_name: String,
    #[cfg_attr(test, ts(optional))]
    pub token: Option<String>,
}

fn load_stored(db: &Database) -> StoredOtel {
    crate::services::usage_controls::load_json(db, OTEL_SETTINGS_KEY)
}

pub fn load_settings(db: &Database) -> OtelSettings {
    let s = load_stored(db);
    OtelSettings {
        enabled: s.enabled,
        endpoint: s.endpoint,
        service_name: if s.service_name.is_empty() {
            default_service_name()
        } else {
            s.service_name
        },
        has_token: s.token.as_deref().is_some_and(|t| !t.is_empty()),
    }
}

/// `<endpoint>/v1/traces` unless the endpoint already names a path.
pub fn traces_url(endpoint: &str) -> Result<String, AppError> {
    let mut url = url::Url::parse(endpoint.trim())
        .map_err(|e| AppError::InvalidInput(format!("invalid OTLP endpoint: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(AppError::InvalidInput(
            "OTLP endpoint must be http(s)".into(),
        ));
    }
    if url.path().is_empty() || url.path() == "/" {
        url.set_path("/v1/traces");
    }
    Ok(url.to_string())
}

/// Save and apply (starts or stops the exporter).
pub fn save_settings(db: &Database, update: &OtelUpdate) -> Result<OtelSettings, AppError> {
    let endpoint = update.endpoint.trim().to_string();
    if update.enabled || !endpoint.is_empty() {
        traces_url(&endpoint)?;
    }
    let mut stored = load_stored(db);
    match update.token.as_deref().map(str::trim) {
        None => {}
        Some("") => {
            if let Some(old) = stored.token.take() {
                crate::secrets::forget(&old);
            }
        }
        Some(token) => stored.token = Some(crate::secrets::protect_str(TOKEN_ACCOUNT, token)),
    }
    stored.enabled = update.enabled;
    stored.endpoint = endpoint;
    stored.service_name = match update.service_name.trim() {
        "" => default_service_name(),
        name => name.to_string(),
    };
    crate::services::usage_controls::save_json(db, OTEL_SETTINGS_KEY, &stored)?;
    apply_settings(db);
    Ok(load_settings(db))
}

// ---------------------------------------------------------------------------
// Recording
// ---------------------------------------------------------------------------

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Whether attempts should be recorded (export is on).
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn now_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// One upstream attempt (no bodies, headers or error texts).
#[derive(Debug, Clone, PartialEq)]
pub struct AttemptSpan {
    pub provider_id: String,
    pub provider_name: String,
    pub model: Option<String>,
    pub start_ns: u64,
    pub end_ns: u64,
    /// HTTP status from the upstream, when one answered.
    pub status: Option<u16>,
    /// Error class when the attempt failed (`upstream_error`, `timeout`, ...).
    pub error_type: Option<&'static str>,
}

/// The attempts of one request, copied into the usage log row's extras.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TraceRecord {
    pub start_ns: u64,
    pub attempts: Vec<AttemptSpan>,
}

/// Error class of a failed attempt (the variant, never its message).
pub fn error_type(err: &crate::proxy::ProxyError) -> &'static str {
    use crate::proxy::ProxyError as E;
    match err {
        E::UpstreamError { .. } => "upstream_error",
        E::Timeout(_) => "timeout",
        E::ForwardFailed(_) => "forward_failed",
        E::AuthError(_) => "auth_error",
        E::TransformError(_) => "transform_error",
        E::ProviderLimitExceeded(_) => "limit_exceeded",
        _ => "proxy_error",
    }
}

// ---------------------------------------------------------------------------
// OTLP JSON
// ---------------------------------------------------------------------------

fn random_hex(bytes: usize) -> String {
    let mut out = String::with_capacity(bytes * 2);
    while out.len() < bytes * 2 {
        out.push_str(&uuid::Uuid::new_v4().simple().to_string());
    }
    out.truncate(bytes * 2);
    out
}

fn attr_str(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": { "stringValue": value } })
}
fn attr_int(key: &str, value: i64) -> Value {
    // proto3 JSON encodes int64 as a string.
    json!({ "key": key, "value": { "intValue": value.to_string() } })
}
fn attr_f64(key: &str, value: f64) -> Value {
    json!({ "key": key, "value": { "doubleValue": value } })
}
fn attr_bool(key: &str, value: bool) -> Value {
    json!({ "key": key, "value": { "boolValue": value } })
}

/// OTLP span kinds / status codes.
const KIND_SERVER: u8 = 2;
const KIND_CLIENT: u8 = 3;
const STATUS_OK: u8 = 1;
const STATUS_ERROR: u8 = 2;

fn usage_attrs(log: &RequestLog, attrs: &mut Vec<Value>) {
    attrs.push(attr_int(
        "gen_ai.usage.input_tokens",
        i64::from(log.usage.input_tokens),
    ));
    attrs.push(attr_int(
        "gen_ai.usage.output_tokens",
        i64::from(log.usage.output_tokens),
    ));
    attrs.push(attr_int(
        "cc_switch.usage.cache_read_tokens",
        i64::from(log.usage.cache_read_tokens),
    ));
    attrs.push(attr_int(
        "cc_switch.usage.cache_creation_tokens",
        i64::from(log.usage.cache_creation_tokens),
    ));
    if let Some(cost) = log
        .cost
        .as_ref()
        .and_then(|c| c.total_cost.to_string().parse::<f64>().ok())
    {
        attrs.push(attr_f64("cc_switch.cost_usd", cost));
    }
}

/// The spans of one finished request: root first, then one child per attempt.
pub fn build_spans(log: &RequestLog, trace: &TraceRecord, end_ns: u64) -> Vec<Value> {
    let trace_id = random_hex(16);
    let root_id = random_hex(8);
    let end_ns = trace
        .attempts
        .iter()
        .map(|a| a.end_ns)
        .max()
        .unwrap_or(0)
        .max(end_ns)
        .max(trace.start_ns);
    let failed = log.status_code >= 400 || log.error_message.is_some();
    let mut root_attrs = vec![
        attr_str("cc_switch.app", &log.app_type),
        attr_str("cc_switch.provider.id", &log.provider_id),
        attr_str("gen_ai.request.model", &log.request_model),
        attr_str("gen_ai.response.model", &log.model),
        attr_int("http.response.status_code", i64::from(log.status_code)),
        attr_bool("cc_switch.streaming", log.is_streaming),
        attr_int("cc_switch.attempts", trace.attempts.len() as i64),
    ];
    if let Some(tag) = log.extras.request_tag.as_deref() {
        root_attrs.push(attr_str("cc_switch.request_tag", tag));
    }
    usage_attrs(log, &mut root_attrs);
    let mut spans = vec![json!({
        "traceId": trace_id,
        "spanId": root_id,
        "name": format!("cc-switch {}", log.app_type),
        "kind": KIND_SERVER,
        "startTimeUnixNano": trace.start_ns.to_string(),
        "endTimeUnixNano": end_ns.to_string(),
        "attributes": root_attrs,
        "status": { "code": if failed { STATUS_ERROR } else { STATUS_OK } },
    })];
    let last_ok = trace
        .attempts
        .iter()
        .rposition(|a| a.error_type.is_none() && a.provider_id == log.provider_id);
    for (i, a) in trace.attempts.iter().enumerate() {
        let mut attrs = vec![
            attr_str("cc_switch.provider.id", &a.provider_id),
            attr_str("cc_switch.provider.name", &a.provider_name),
            attr_int("cc_switch.attempt", i as i64 + 1),
        ];
        if let Some(model) = a.model.as_deref() {
            attrs.push(attr_str("gen_ai.request.model", model));
        }
        if let Some(status) = a.status {
            attrs.push(attr_int("http.response.status_code", i64::from(status)));
        }
        if let Some(kind) = a.error_type {
            attrs.push(attr_str("error.type", kind));
        }
        if Some(i) == last_ok {
            usage_attrs(log, &mut attrs);
        }
        spans.push(json!({
            "traceId": trace_id,
            "spanId": random_hex(8),
            "parentSpanId": root_id,
            "name": format!("attempt {}", a.provider_name),
            "kind": KIND_CLIENT,
            "startTimeUnixNano": a.start_ns.to_string(),
            "endTimeUnixNano": a.end_ns.max(a.start_ns).to_string(),
            "attributes": attrs,
            "status": { "code": if a.error_type.is_some() { STATUS_ERROR } else { STATUS_OK } },
        }));
    }
    spans
}

/// One OTLP/HTTP JSON `ExportTraceServiceRequest`.
pub fn export_request(service_name: &str, spans: Vec<Value>) -> Value {
    json!({
        "resourceSpans": [{
            "resource": { "attributes": [
                attr_str("service.name", service_name),
                attr_str("service.version", env!("CARGO_PKG_VERSION")),
            ]},
            "scopeSpans": [{
                "scope": { "name": "cc-switch.proxy", "version": env!("CARGO_PKG_VERSION") },
                "spans": spans,
            }],
        }],
    })
}

// ---------------------------------------------------------------------------
// Exporter task
// ---------------------------------------------------------------------------

struct Exporter {
    tx: tokio::sync::mpsc::Sender<Vec<Value>>,
    config: ExportConfig,
}

#[derive(Debug, Clone, PartialEq)]
struct ExportConfig {
    url: String,
    service_name: String,
    token: Option<String>,
}

static EXPORTER: Mutex<Option<Exporter>> = Mutex::new(None);
static RUNNING_TASKS: AtomicUsize = AtomicUsize::new(0);
static FLUSH_INTERVAL_MS: AtomicU64 = AtomicU64::new(2_000);
static EXPORTED_SPANS: AtomicU64 = AtomicU64::new(0);

/// Whether an exporter task is alive (OB-08: none while export is off).
#[cfg(test)]
pub fn exporter_running() -> bool {
    RUNNING_TASKS.load(Ordering::SeqCst) > 0
}

#[cfg(test)]
pub(crate) fn set_flush_interval_for_tests(ms: u64) {
    FLUSH_INTERVAL_MS.store(ms, Ordering::SeqCst);
}

#[cfg(test)]
pub(crate) fn exported_spans() -> u64 {
    EXPORTED_SPANS.load(Ordering::SeqCst)
}

struct TaskGuard;
impl Drop for TaskGuard {
    fn drop(&mut self) {
        RUNNING_TASKS.fetch_sub(1, Ordering::SeqCst);
    }
}

fn http_client(url: &str) -> reqwest::Client {
    let loopback = url::Url::parse(url).ok().is_some_and(|u| {
        matches!(
            u.host_str(),
            Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
        )
    });
    if loopback {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(EXPORT_TIMEOUT)
            .build()
            .unwrap_or_default()
    } else {
        crate::proxy::http_client::get()
    }
}

async fn post_batch(client: &reqwest::Client, config: &ExportConfig, spans: Vec<Value>) {
    let count = spans.len() as u64;
    let body = export_request(&config.service_name, spans);
    let mut req = client
        .post(&config.url)
        .timeout(EXPORT_TIMEOUT)
        .header("Content-Type", "application/json")
        .json(&body);
    if let Some(token) = config.token.as_deref() {
        req = req.bearer_auth(token);
    }
    match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            EXPORTED_SPANS.fetch_add(count, Ordering::SeqCst);
        }
        Ok(resp) => log::debug!("[otel] collector answered HTTP {}", resp.status().as_u16()),
        Err(e) => log::debug!("[otel] export failed: {}", e.without_url()),
    }
}

async fn run_exporter(mut rx: tokio::sync::mpsc::Receiver<Vec<Value>>, config: ExportConfig) {
    let _guard = TaskGuard;
    let client = http_client(&config.url);
    while let Some(first) = rx.recv().await {
        let mut batch = first;
        let deadline = tokio::time::Instant::now()
            + Duration::from_millis(FLUSH_INTERVAL_MS.load(Ordering::SeqCst));
        let mut closed = false;
        while batch.len() < MAX_BATCH_SPANS {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(more)) => batch.extend(more),
                Ok(None) => {
                    closed = true;
                    break;
                }
                Err(_) => break,
            }
        }
        post_batch(&client, &config, batch).await;
        if closed {
            break;
        }
    }
}

fn spawn(fut: impl std::future::Future<Output = ()> + Send + 'static) {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            handle.spawn(fut);
        }
        Err(_) => {
            tauri::async_runtime::spawn(fut);
        }
    }
}

/// Start, restart or stop the exporter to match the stored settings.
pub fn apply_settings(db: &Database) {
    let stored = load_stored(db);
    let config = if stored.enabled {
        traces_url(&stored.endpoint).ok().map(|url| ExportConfig {
            url,
            service_name: if stored.service_name.is_empty() {
                default_service_name()
            } else {
                stored.service_name.clone()
            },
            token: stored
                .token
                .as_deref()
                .map(crate::secrets::reveal_str)
                .filter(|t| !t.is_empty() && !crate::secrets::is_ref(t)),
        })
    } else {
        None
    };
    let mut guard = EXPORTER.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().map(|e| &e.config) == config.as_ref() {
        ENABLED.store(config.is_some(), Ordering::SeqCst);
        return;
    }
    // Dropping the sender lets the old task flush and end.
    *guard = None;
    ENABLED.store(false, Ordering::SeqCst);
    let Some(config) = config else {
        return;
    };
    let (tx, rx) = tokio::sync::mpsc::channel(QUEUE_CAPACITY);
    RUNNING_TASKS.fetch_add(1, Ordering::SeqCst);
    spawn(run_exporter(rx, config.clone()));
    *guard = Some(Exporter { tx, config });
    ENABLED.store(true, Ordering::SeqCst);
}

/// Hook from the usage logger: queue the trace of a finished request.
/// Never blocks; a full queue drops the trace.
pub fn observe_request_log(log: &RequestLog) {
    if !is_enabled() {
        return;
    }
    let Some(trace) = log.extras.trace.as_ref() else {
        return;
    };
    let spans = build_spans(log, trace, now_ns());
    let guard = EXPORTER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(exporter) = guard.as_ref() {
        if exporter.tx.try_send(spans).is_err() {
            log::debug!("[otel] export queue full, trace dropped");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::usage::parser::TokenUsage;

    fn log(provider: &str, status: u16) -> RequestLog {
        RequestLog {
            request_id: "r".into(),
            provider_id: provider.into(),
            app_type: "claude".into(),
            model: "claude-x".into(),
            request_model: "claude-x".into(),
            pricing_model: "claude-x".into(),
            usage: TokenUsage {
                input_tokens: 12,
                output_tokens: 3,
                ..Default::default()
            },
            cost: None,
            latency_ms: 10,
            first_token_ms: None,
            status_code: status,
            error_message: None,
            session_id: Some("secret-session".into()),
            provider_type: None,
            is_streaming: false,
            cost_multiplier: "1".into(),
            extras: Default::default(),
        }
    }

    fn attempt(provider: &str, status: u16, error: Option<&'static str>) -> AttemptSpan {
        AttemptSpan {
            provider_id: provider.into(),
            provider_name: provider.to_uppercase(),
            model: Some("claude-x".into()),
            start_ns: 1_000,
            end_ns: 2_000,
            status: Some(status),
            error_type: error,
        }
    }

    fn attr<'a>(span: &'a Value, key: &str) -> Option<&'a Value> {
        span["attributes"]
            .as_array()?
            .iter()
            .find(|a| a["key"] == key)
            .map(|a| &a["value"])
    }

    #[test]
    fn a_failover_is_one_trace_with_a_child_per_attempt() {
        let trace = TraceRecord {
            start_ns: 500,
            attempts: vec![
                attempt("p1", 500, Some("upstream_error")),
                attempt("p2", 503, Some("upstream_error")),
                attempt("p3", 200, None),
            ],
        };
        let spans = build_spans(&log("p3", 200), &trace, 3_000);
        assert_eq!(spans.len(), 4);
        let root = &spans[0];
        assert!(root.get("parentSpanId").is_none());
        assert_eq!(root["traceId"].as_str().unwrap().len(), 32);
        for child in &spans[1..] {
            assert_eq!(child["traceId"], root["traceId"]);
            assert_eq!(child["parentSpanId"], root["spanId"]);
            assert_eq!(child["spanId"].as_str().unwrap().len(), 16);
        }
        assert_eq!(attr(root, "cc_switch.attempts").unwrap()["intValue"], "3");
        assert_eq!(
            attr(&spans[1], "error.type").unwrap()["stringValue"],
            "upstream_error"
        );
        assert_eq!(spans[1]["status"]["code"], STATUS_ERROR);
        // Tokens on the root and on the attempt that answered.
        assert_eq!(
            attr(&spans[3], "gen_ai.usage.input_tokens").unwrap()["intValue"],
            "12"
        );
        assert!(attr(&spans[1], "gen_ai.usage.input_tokens").is_none());
        assert_eq!(root["endTimeUnixNano"], "3000");
        // No session ids, bodies or headers.
        let text = serde_json::to_string(&spans).unwrap();
        assert!(!text.contains("secret-session"));
    }

    #[test]
    fn endpoint_gets_the_traces_path() {
        assert_eq!(
            traces_url("http://localhost:4318").unwrap(),
            "http://localhost:4318/v1/traces"
        );
        assert_eq!(
            traces_url("https://otel.example/custom/traces").unwrap(),
            "https://otel.example/custom/traces"
        );
        assert!(traces_url("ftp://x").is_err());
        assert!(traces_url("nope").is_err());
    }

    #[test]
    fn export_request_has_service_resource() {
        let body = export_request("svc", vec![json!({"name": "s"})]);
        let resource = &body["resourceSpans"][0]["resource"]["attributes"][0];
        assert_eq!(resource["key"], "service.name");
        assert_eq!(resource["value"]["stringValue"], "svc");
        assert_eq!(
            body["resourceSpans"][0]["scopeSpans"][0]["spans"][0]["name"],
            "s"
        );
    }

    #[test]
    #[serial_test::serial]
    fn token_is_kept_in_the_keychain_and_export_is_off_by_default() {
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        assert!(!load_settings(&db).enabled);
        let saved = save_settings(
            &db,
            &OtelUpdate {
                enabled: false,
                endpoint: "http://localhost:4318".into(),
                service_name: String::new(),
                token: Some("otlp-secret-token".into()),
            },
        )
        .unwrap();
        assert!(saved.has_token);
        assert_eq!(saved.service_name, "cc-switch");
        let raw = db.get_setting(OTEL_SETTINGS_KEY).unwrap().unwrap();
        assert!(!raw.contains("otlp-secret-token"), "{raw}");
        assert!(!is_enabled());
        assert!(!exporter_running());
        assert!(save_settings(
            &db,
            &OtelUpdate {
                enabled: true,
                endpoint: "not a url".into(),
                ..Default::default()
            }
        )
        .is_err());
    }
}
