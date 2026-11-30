//! Replay (PX-04) and shadow testing (PX-05).
//!
//! Both send a request through the normal proxy pipeline (same handlers,
//! transforms, hooks and usage parsing) as a *side request*: the request
//! carries a [`SideRequest`] in its extensions, which pins one provider and
//! makes the pipeline use a throwaway router (no breaker/health/sticky/active
//! target updates) and never switch live configs. Side requests are always
//! non-streaming and are logged to `proxy_tagged_logs` with the `replay` or
//! `shadow` tag, so they are excluded from usage limits, budgets and the
//! main usage totals; their costs are shown separately.
//!
//! Shadow requests are fire-and-forget: the middleware only `try_send`s a job
//! into a bounded queue drained by a separate worker task (at most
//! [`SHADOW_CONCURRENCY`] in flight); a full queue drops the duplicate. The
//! client response and its latency never depend on the shadow call.

use super::request_meta::{RequestMeta, SideLogSummary, SideRequest, SideTag};
use super::server::ProxyState;
use super::usage::calculator::CostCalculator;
use super::usage::parser::TokenUsage;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use bytes::Bytes;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Pending shadow jobs; more are dropped.
pub const SHADOW_QUEUE_CAPACITY: usize = 16;
/// Shadow requests in flight at once.
pub const SHADOW_CONCURRENCY: usize = 2;
/// Response bodies of side requests are read up to this size.
const SIDE_BODY_LIMIT: usize = 16 * 1024 * 1024;

static SHADOW_DROPPED: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// Tagged log
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn insert_tagged(
    db: &Database,
    meta: &RequestMeta,
    side: &SideRequest,
    app_type: &str,
    model: &str,
    usage: &TokenUsage,
    cost: &str,
    latency_ms: u64,
    status_code: u16,
    error: Option<&str>,
) -> Result<(), AppError> {
    let conn = lock_conn!(db.conn);
    conn.execute(
        "INSERT OR REPLACE INTO proxy_tagged_logs
            (id, tag, app_type, provider_id, primary_provider_id, source_capture_id, model,
             input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
             total_cost_usd, latency_ms, status_code, error_message, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        rusqlite::params![
            meta.capture_id,
            side.tag.as_str(),
            app_type,
            side.provider_id,
            side.primary_provider_id,
            side.source_capture_id,
            model,
            usage.input_tokens,
            usage.output_tokens,
            usage.cache_read_tokens,
            usage.cache_creation_tokens,
            cost,
            latency_ms as i64,
            status_code as i64,
            error,
            chrono::Utc::now().timestamp(),
        ],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

/// Log a completed side request with its own cost (never `proxy_request_logs`).
#[allow(clippy::too_many_arguments)]
pub fn record_side_usage(
    db: &Database,
    meta: &RequestMeta,
    app_type: &str,
    model: &str,
    pricing_model: &str,
    usage: &TokenUsage,
    multiplier: Decimal,
    latency_ms: u64,
    status_code: u16,
) {
    let Some(side) = meta.side.as_ref() else {
        return;
    };
    let pricing = super::usage::logger::UsageLogger::new(db)
        .get_model_pricing(pricing_model)
        .ok()
        .flatten();
    let cost = CostCalculator::try_calculate_for_app(app_type, usage, pricing.as_ref(), multiplier)
        .map(|c| c.total_cost.to_string())
        .unwrap_or_else(|| "0".to_string());
    if let Err(e) = insert_tagged(
        db,
        meta,
        side,
        app_type,
        model,
        usage,
        &cost,
        latency_ms,
        status_code,
        None,
    ) {
        log::warn!(
            "[{}] failed to record {} log: {e}",
            app_type,
            side.tag.as_str()
        );
    }
    meta.set_side_summary(SideLogSummary {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        total_cost_usd: cost,
    });
}

/// Log a failed side request.
#[allow(clippy::too_many_arguments)]
pub fn record_side_error(
    db: &Database,
    meta: &RequestMeta,
    side: &SideRequest,
    app_type: &str,
    model: &str,
    status_code: u16,
    error: &str,
    latency_ms: u64,
) {
    let usage = TokenUsage::default();
    if let Err(e) = insert_tagged(
        db,
        meta,
        side,
        app_type,
        model,
        &usage,
        "0",
        latency_ms,
        status_code,
        Some(error),
    ) {
        log::warn!(
            "[{app_type}] failed to record {} error: {e}",
            side.tag.as_str()
        );
    }
    meta.set_side_summary(SideLogSummary {
        total_cost_usd: "0".to_string(),
        ..Default::default()
    });
}

// ---------------------------------------------------------------------------
// Running a side request
// ---------------------------------------------------------------------------

/// Turn a captured request into its non-streaming form: `stream: false`
/// (and no `stream_options`), Gemini `:streamGenerateContent` →
/// `:generateContent` without `alt=sse`. Returns the new path and query.
pub(crate) fn make_non_streaming(path_and_query: &str, body: &mut Value) -> String {
    if let Some(obj) = body.as_object_mut() {
        if obj.contains_key("stream") {
            obj.insert("stream".to_string(), Value::Bool(false));
        }
        obj.remove("stream_options");
    }
    let (path, query) = match path_and_query.split_once('?') {
        Some((p, q)) => (p.to_string(), Some(q)),
        None => (path_and_query.to_string(), None),
    };
    let path = path.replace(":streamGenerateContent", ":generateContent");
    let query: Vec<&str> = query
        .map(|q| {
            q.split('&')
                .filter(|kv| *kv != "alt=sse" && !kv.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if query.is_empty() {
        path
    } else {
        format!("{path}?{}", query.join("&"))
    }
}

/// Result of a side request as the client would have seen it.
pub(crate) struct SideResponse {
    pub status: u16,
    pub body: Bytes,
    pub latency_ms: u64,
}

/// Send one side request through the proxy router (in-process).
pub(crate) async fn run_side_request(
    state: &ProxyState,
    path_and_query: &str,
    headers: &http::HeaderMap,
    body: Bytes,
    meta: Arc<RequestMeta>,
) -> Result<SideResponse, AppError> {
    let mut builder = http::Request::builder()
        .method(http::Method::POST)
        .uri(path_and_query);
    for (k, v) in headers {
        if matches!(
            k.as_str(),
            "host" | "content-length" | "transfer-encoding" | "connection" | "content-encoding"
        ) {
            continue;
        }
        builder = builder.header(k, v);
    }
    let mut request = builder
        .body(axum::body::Body::from(body))
        .map_err(|e| AppError::Message(format!("build side request: {e}")))?;
    request.extensions_mut().insert(meta);
    let started = std::time::Instant::now();
    let mut router = super::server::build_router(state.clone());
    // Router is always ready; call it like the accept loop does.
    let response = <axum::Router as tower::Service<http::Request<axum::body::Body>>>::call(
        &mut router,
        request,
    )
    .await
    .map_err(|e| AppError::Message(format!("side request failed: {e}")))?;
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), SIDE_BODY_LIMIT)
        .await
        .unwrap_or_default();
    Ok(SideResponse {
        status,
        body,
        latency_ms: started.elapsed().as_millis() as u64,
    })
}

// ---------------------------------------------------------------------------
// Shadow testing (PX-05)
// ---------------------------------------------------------------------------

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShadowSettings {
    pub enabled: bool,
    pub provider_id: Option<String>,
    /// Share of requests duplicated to the shadow provider (0–100).
    pub sample_percent: u32,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider_id: None,
            sample_percent: 10,
        }
    }
}

pub fn shadow_key(app_type: &str) -> String {
    format!("proxy_shadow.{app_type}")
}

pub fn load_shadow_settings(db: &Database, app_type: &str) -> ShadowSettings {
    crate::services::usage_controls::load_json(db, &shadow_key(app_type))
}

pub fn save_shadow_settings(
    db: &Database,
    app_type: &str,
    settings: &ShadowSettings,
) -> Result<ShadowSettings, AppError> {
    let mut s = settings.clone();
    s.sample_percent = s.sample_percent.min(100);
    s.provider_id = s.provider_id.filter(|p| !p.trim().is_empty());
    if s.enabled && s.provider_id.is_none() {
        return Err(AppError::localized(
            "shadow.provider_required",
            "启用影子测试需要选择影子供应商",
            "Choose a shadow provider to enable shadow testing",
        ));
    }
    crate::services::usage_controls::save_json(db, &shadow_key(app_type), &s)?;
    Ok(s)
}

/// Roll the dice for one request (`roll` in 0..10_000).
pub(crate) fn sampled(settings: &ShadowSettings, roll: u32) -> bool {
    settings.enabled && settings.provider_id.is_some() && roll < settings.sample_percent * 100
}

pub(crate) fn random_roll() -> u32 {
    (uuid::Uuid::new_v4().as_u128() % 10_000) as u32
}

pub(crate) struct ShadowJob {
    pub state: ProxyState,
    pub app_type: &'static str,
    pub path_and_query: String,
    pub headers: http::HeaderMap,
    pub body: Bytes,
    pub provider_id: String,
}

type ShadowSender = tokio::sync::mpsc::Sender<ShadowJob>;
static SHADOW_TX: Mutex<Option<ShadowSender>> = Mutex::new(None);

async fn shadow_worker(mut rx: tokio::sync::mpsc::Receiver<ShadowJob>) {
    let slots = Arc::new(tokio::sync::Semaphore::new(SHADOW_CONCURRENCY));
    while let Some(job) = rx.recv().await {
        let Ok(permit) = slots.clone().acquire_owned().await else {
            break;
        };
        tokio::spawn(async move {
            run_shadow(job).await;
            drop(permit);
        });
    }
}

/// Queue a shadow duplicate without waiting. Returns false when the queue is
/// full (the duplicate is dropped).
pub(crate) fn enqueue_shadow(job: ShadowJob) -> bool {
    let mut guard = SHADOW_TX.lock().unwrap_or_else(|e| e.into_inner());
    let mut job = job;
    for _ in 0..2 {
        if guard.is_none() {
            let (tx, rx) = tokio::sync::mpsc::channel(SHADOW_QUEUE_CAPACITY);
            tokio::spawn(shadow_worker(rx));
            *guard = Some(tx);
        }
        let Some(tx) = guard.as_ref() else {
            return false;
        };
        match tx.try_send(job) {
            Ok(()) => return true,
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                SHADOW_DROPPED.fetch_add(1, Ordering::Relaxed);
                return false;
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(j)) => {
                // The worker's runtime is gone (e.g. restarted); start anew.
                *guard = None;
                job = j;
            }
        }
    }
    false
}

/// Shadow duplicates dropped because the queue was full.
pub fn shadow_dropped_count() -> u64 {
    SHADOW_DROPPED.load(Ordering::Relaxed)
}

async fn run_shadow(job: ShadowJob) {
    let Ok(mut body) = serde_json::from_slice::<Value>(&job.body) else {
        return;
    };
    let path = make_non_streaming(&job.path_and_query, &mut body);
    let Ok(bytes) = serde_json::to_vec(&body) else {
        return;
    };
    let meta = RequestMeta::shared(Some(SideRequest {
        tag: SideTag::Shadow,
        provider_id: job.provider_id.clone(),
        primary_provider_id: None,
        source_capture_id: None,
    }));
    if let Err(e) =
        run_side_request(&job.state, &path, &job.headers, Bytes::from(bytes), meta).await
    {
        log::debug!("[{}] [PX-05] shadow request failed: {e}", job.app_type);
    }
}

/// One side of the primary-vs-shadow comparison.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShadowComparisonRow {
    /// `primary` (normal traffic) or `shadow`.
    pub role: String,
    pub provider_id: String,
    pub provider_name: Option<String>,
    pub requests: u32,
    pub errors: u32,
    pub avg_latency_ms: u32,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub total_cost_usd: String,
}

/// Primary traffic (from the usage log) and shadow traffic (from the tagged
/// log, costed separately) for one app since `since` (unix seconds).
pub fn shadow_comparison(
    db: &Database,
    app_type: &str,
    since: i64,
) -> Result<Vec<ShadowComparisonRow>, AppError> {
    let conn = lock_conn!(db.conn);
    let mut out = Vec::new();
    for (role, sql) in [
        (
            "primary",
            "SELECT l.provider_id, p.name, COUNT(*),
                    SUM(CASE WHEN l.status_code >= 400 THEN 1 ELSE 0 END),
                    COALESCE(AVG(l.latency_ms), 0), COALESCE(SUM(l.input_tokens), 0),
                    COALESCE(SUM(l.output_tokens), 0),
                    COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0)
             FROM proxy_request_logs l
             LEFT JOIN providers p ON p.id = l.provider_id AND p.app_type = l.app_type
             WHERE l.app_type = ?1 AND l.created_at >= ?2
               AND COALESCE(l.data_source, 'proxy') = 'proxy'
               AND COALESCE(l.request_tag, '') <> 'cache_hit'
             GROUP BY l.provider_id ORDER BY COUNT(*) DESC",
        ),
        (
            "shadow",
            "SELECT l.provider_id, p.name, COUNT(*),
                    SUM(CASE WHEN l.status_code >= 400 OR l.status_code = 0 THEN 1 ELSE 0 END),
                    COALESCE(AVG(l.latency_ms), 0), COALESCE(SUM(l.input_tokens), 0),
                    COALESCE(SUM(l.output_tokens), 0),
                    COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0)
             FROM proxy_tagged_logs l
             LEFT JOIN providers p ON p.id = l.provider_id AND p.app_type = l.app_type
             WHERE l.tag = 'shadow' AND l.app_type = ?1 AND l.created_at >= ?2
             GROUP BY l.provider_id ORDER BY COUNT(*) DESC",
        ),
    ] {
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map(rusqlite::params![app_type, since], |row| {
                let n = |v: i64| v.clamp(0, u32::MAX as i64) as u32;
                Ok(ShadowComparisonRow {
                    role: role.to_string(),
                    provider_id: row.get(0)?,
                    provider_name: row.get(1)?,
                    requests: n(row.get(2)?),
                    errors: n(row.get::<_, Option<i64>>(3)?.unwrap_or(0)),
                    avg_latency_ms: row.get::<_, f64>(4)?.round().max(0.0) as u32,
                    input_tokens: n(row.get(5)?),
                    output_tokens: n(row.get(6)?),
                    total_cost_usd: format!("{:.6}", row.get::<_, f64>(7)?),
                })
            })
            .map_err(|e| AppError::Database(e.to_string()))?;
        for r in rows {
            out.push(r.map_err(|e| AppError::Database(e.to_string()))?);
        }
    }
    Ok(out)
}

/// Delete replay / shadow rows older than `days`.
pub fn prune_tagged_logs(db: &Database, now: i64, days: i64) -> Result<usize, AppError> {
    let conn = lock_conn!(db.conn);
    conn.execute(
        "DELETE FROM proxy_tagged_logs WHERE created_at < ?1",
        [now - days * 86_400],
    )
    .map_err(|e| AppError::Database(e.to_string()))
}

// ---------------------------------------------------------------------------
// Replay (PX-04)
// ---------------------------------------------------------------------------

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayOutcome {
    pub provider_id: String,
    pub provider_name: Option<String>,
    pub status_code: u16,
    pub latency_ms: u32,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub total_cost_usd: Option<String>,
    /// Redacted response body (capped like captured bodies).
    pub body: Option<String>,
    pub body_truncated: bool,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayResult {
    pub original: ReplayOutcome,
    pub replay: ReplayOutcome,
}

fn not_replayable(zh: &str, en: &str) -> AppError {
    AppError::localized("replay.unavailable", zh.to_string(), en.to_string())
}

/// Re-send a captured request to `provider_id` (non-streaming) and return
/// both responses. Never writes live configs; logged with the `replay` tag.
pub async fn replay(
    state: &ProxyState,
    capture_id: &str,
    provider_id: &str,
) -> Result<ReplayResult, AppError> {
    let db = state.db.clone();
    let now = chrono::Utc::now().timestamp();
    let capture = super::inspector::get_capture(&db, capture_id, now)?.ok_or_else(|| {
        not_replayable(
            "未找到捕获的请求（可能已过期）",
            "The captured request was not found (it may have expired)",
        )
    })?;
    if capture.request_truncated {
        return Err(not_replayable(
            "捕获的请求体被截断，无法重放；请调大捕获大小上限",
            "The captured request was truncated; raise the capture size cap to replay it",
        ));
    }
    let mut body: Value = capture
        .request_body
        .as_deref()
        .and_then(|b| serde_json::from_str(b).ok())
        .ok_or_else(|| {
            not_replayable(
                "捕获的请求体不是 JSON，无法重放",
                "The captured request body is not JSON and cannot be replayed",
            )
        })?;
    let app_type = capture.app_type.clone();
    let target = db
        .get_provider_by_id(provider_id, &app_type)?
        .ok_or_else(|| AppError::InvalidInput(format!("provider not found: {provider_id}")))?;
    let original_log = super::inspector::log_for_capture(&db, capture_id)?;

    let path = make_non_streaming(&capture.endpoint, &mut body);
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/json"),
    );
    if matches!(app_type.as_str(), "claude" | "claude-desktop") {
        headers.insert(
            "anthropic-version",
            http::HeaderValue::from_static("2023-06-01"),
        );
    }
    if app_type == "claude-desktop" {
        let token = crate::claude_desktop_config::get_or_create_gateway_token(db.as_ref())?;
        if let Ok(v) = http::HeaderValue::from_str(&format!("Bearer {token}")) {
            headers.insert(http::header::AUTHORIZATION, v);
        }
    }
    let meta = RequestMeta::shared(Some(SideRequest {
        tag: SideTag::Replay,
        provider_id: target.id.clone(),
        primary_provider_id: original_log.as_ref().map(|l| l.provider_id.clone()),
        source_capture_id: Some(capture_id.to_string()),
    }));
    let bytes = serde_json::to_vec(&body).map_err(|e| AppError::Message(e.to_string()))?;
    let response =
        run_side_request(state, &path, &headers, Bytes::from(bytes), meta.clone()).await?;

    // Usage is logged asynchronously; give it a moment for the cost.
    if meta.side_summary().is_none() && super::response_processor::usage_logging_enabled(state) {
        let _ =
            tokio::time::timeout(std::time::Duration::from_secs(3), meta.logged.notified()).await;
    }
    let summary = meta.side_summary();
    let cap = super::inspector::load_capture_settings(&db).max_bytes();
    let (replay_body, replay_truncated) = super::inspector::redact_body(&response.body, cap);

    let original = ReplayOutcome {
        provider_id: original_log
            .as_ref()
            .map(|l| l.provider_id.clone())
            .unwrap_or_default(),
        provider_name: original_log.as_ref().and_then(|l| l.provider_name.clone()),
        status_code: original_log.as_ref().map(|l| l.status_code).unwrap_or(0),
        latency_ms: original_log.as_ref().map(|l| l.latency_ms).unwrap_or(0),
        input_tokens: original_log.as_ref().map(|l| l.input_tokens).unwrap_or(0),
        output_tokens: original_log.as_ref().map(|l| l.output_tokens).unwrap_or(0),
        total_cost_usd: original_log.as_ref().map(|l| l.total_cost_usd.clone()),
        body: capture.response_body.clone(),
        body_truncated: capture.response_truncated,
    };
    let replay = ReplayOutcome {
        provider_id: target.id.clone(),
        provider_name: Some(target.name.clone()),
        status_code: response.status,
        latency_ms: response.latency_ms.min(u32::MAX as u64) as u32,
        input_tokens: summary.as_ref().map(|s| s.input_tokens).unwrap_or(0),
        output_tokens: summary.as_ref().map(|s| s.output_tokens).unwrap_or(0),
        total_cost_usd: summary.map(|s| s.total_cost_usd),
        body: Some(replay_body),
        body_truncated: replay_truncated,
    };
    Ok(ReplayResult { original, replay })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn non_streaming_form_of_requests() {
        let mut body =
            json!({"model": "m", "stream": true, "stream_options": {"include_usage": true}});
        assert_eq!(
            make_non_streaming("/v1/chat/completions", &mut body),
            "/v1/chat/completions"
        );
        assert_eq!(body, json!({"model": "m", "stream": false}));

        let mut gemini = json!({"contents": []});
        assert_eq!(
            make_non_streaming(
                "/v1beta/models/g:streamGenerateContent?alt=sse&x=1",
                &mut gemini
            ),
            "/v1beta/models/g:generateContent?x=1"
        );
        let mut plain = json!({"model": "m"});
        make_non_streaming("/v1/messages", &mut plain);
        assert!(plain.get("stream").is_none());
    }

    #[test]
    fn sampling_respects_percent_and_provider() {
        let mut s = ShadowSettings {
            enabled: true,
            provider_id: Some("p".into()),
            sample_percent: 25,
        };
        assert!(sampled(&s, 0));
        assert!(sampled(&s, 2_499));
        assert!(!sampled(&s, 2_500));
        s.provider_id = None;
        assert!(!sampled(&s, 0));
        assert!(!sampled(&ShadowSettings::default(), 0), "off by default");
    }

    #[test]
    fn enabling_shadow_requires_a_provider() {
        let db = Database::memory().unwrap();
        let err = save_shadow_settings(
            &db,
            "claude",
            &ShadowSettings {
                enabled: true,
                provider_id: Some(" ".into()),
                sample_percent: 500,
            },
        );
        assert!(err.is_err());
        let saved = save_shadow_settings(
            &db,
            "claude",
            &ShadowSettings {
                enabled: true,
                provider_id: Some("p2".into()),
                sample_percent: 500,
            },
        )
        .unwrap();
        assert_eq!(saved.sample_percent, 100);
        assert_eq!(load_shadow_settings(&db, "claude"), saved);
        assert_eq!(
            load_shadow_settings(&db, "codex"),
            ShadowSettings::default()
        );
    }

    #[test]
    fn shadow_costs_are_reported_separately_from_primary() {
        let db = Database::memory().unwrap();
        let now = chrono::Utc::now().timestamp();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    latency_ms, status_code, created_at, total_cost_usd)
                 VALUES ('a', 'p1', 'claude', 'm', 100, 200, ?1, '0.5')",
                [now],
            )
            .unwrap();
        }
        let meta = RequestMeta::new(Some(SideRequest {
            tag: SideTag::Shadow,
            provider_id: "p2".into(),
            primary_provider_id: None,
            source_capture_id: None,
        }));
        record_side_error(
            &db,
            &meta,
            meta.side.as_ref().unwrap(),
            "claude",
            "m",
            502,
            "bad gateway",
            40,
        );
        let rows = shadow_comparison(&db, "claude", now - 60).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].role, "primary");
        assert_eq!(rows[0].total_cost_usd, "0.500000");
        assert_eq!(rows[1].role, "shadow");
        assert_eq!((rows[1].requests, rows[1].errors), (1, 1));
        assert!(meta.side_summary().is_some());
        // Shadow traffic never lands in the usage log.
        let n: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }
}
