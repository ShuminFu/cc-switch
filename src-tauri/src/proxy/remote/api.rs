//! Read-only JSON for the dashboard (MO-03).
//!
//! Every value is built from an explicit list of fields: aggregates, names,
//! ids, status codes and timings. Request/response bodies, headers, provider
//! settings (which hold API keys), error texts and client keys are never
//! read into these responses.

// Handlers return `Result<_, Response>` so a refusal is the response itself.
#![allow(clippy::result_large_err)]

use std::str::FromStr;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use super::json_error;
use crate::app_config::AppType;
use crate::database::lock_conn;
use crate::error::AppError;
use crate::proxy::client_keys::ClientIdentity;
use crate::proxy::server::ProxyState;

pub(super) type Identity = Option<Extension<Arc<ClientIdentity>>>;

/// Requests that reached a `/ui` route without passing the access check
/// (e.g. an in-process router call) are refused.
pub(super) fn require(identity: Identity) -> Result<Arc<ClientIdentity>, Response> {
    identity.map(|Extension(id)| id).ok_or_else(|| {
        json_error(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "a client key is required",
        )
    })
}

fn no_store(value: Value) -> Response {
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(value),
    )
        .into_response()
}

fn internal(e: impl std::fmt::Display) -> Response {
    log::warn!("[dashboard] {e}");
    json_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "dashboard data unavailable",
    )
}

/// Apps whose traffic goes through the proxy.
fn proxy_apps() -> Vec<AppType> {
    crate::app_adapter::adapters()
        .filter(|a| a.capabilities().proxy_takeover)
        .filter_map(|a| AppType::from_str(a.id()).ok())
        .collect()
}

pub(super) async fn summary(State(state): State<ProxyState>, identity: Identity) -> Response {
    let identity = match require(identity) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let status = state.status.read().await.clone();
    let uptime = state
        .start_time
        .read()
        .await
        .map(|t| t.elapsed().as_secs())
        .unwrap_or(0);
    let since = crate::local_api::methods::local_midnight_ts();
    let today = match state
        .db
        .get_usage_summary(Some(since), None, None, None, None)
    {
        Ok(s) => s,
        Err(e) => return internal(e),
    };
    let unread = state.db.unread_activity_count().unwrap_or(0);
    no_store(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "proxy": {
            "running": status.running,
            "paused": state.remote.is_paused(),
            "port": status.port,
            "uptimeSeconds": uptime,
        },
        "today": {
            "since": since,
            "requests": today.total_requests,
            "costUsd": today.total_cost,
            "inputTokens": today.total_input_tokens,
            "outputTokens": today.total_output_tokens,
            "successRate": today.success_rate,
        },
        "unreadAlerts": unread,
        "client": {
            "name": identity.name,
            "scopes": identity.scope_names(),
            "local": identity.is_local(),
        },
    }))
}

pub(super) async fn budgets(State(state): State<ProxyState>, identity: Identity) -> Response {
    if let Err(r) = require(identity) {
        return r;
    }
    use crate::services::usage_controls::budget;
    let now = chrono::Local::now();
    let mut out = Vec::new();
    for b in budget::list_budgets(&state.db)
        .into_iter()
        .filter(|b| b.enabled)
    {
        match budget::status_of(&state.db, &b, &now) {
            Ok(s) => out.push(json!({
                "name": b.name,
                "scope": b.scope,
                "period": b.period,
                "app": b.app,
                "amountUsd": b.amount_usd,
                "spentUsd": s.spent_usd,
                "percent": s.percent,
                "exceeded": s.exceeded,
            })),
            Err(e) => return internal(e),
        }
    }
    no_store(Value::Array(out))
}

pub(super) async fn providers(State(state): State<ProxyState>, identity: Identity) -> Response {
    if let Err(r) = require(identity) {
        return r;
    }
    let mut apps = Vec::new();
    for app in proxy_apps() {
        let current = crate::settings::get_effective_current_provider(&state.db, &app)
            .ok()
            .flatten();
        let providers = match state.db.get_all_providers(app.as_str()) {
            Ok(p) => p,
            Err(e) => return internal(e),
        };
        let mut list = Vec::new();
        for p in providers.values() {
            let health = state
                .db
                .get_provider_health_record(&p.id, app.as_str())
                .ok()
                .flatten();
            let breaker = state
                .provider_router
                .get_circuit_breaker_stats(&p.id, app.as_str())
                .await;
            list.push(json!({
                "id": p.id,
                "name": p.name,
                "current": current.as_deref() == Some(p.id.as_str()),
                "healthy": health.as_ref().map(|h| h.is_healthy),
                "consecutiveFailures": health.as_ref().map(|h| h.consecutive_failures),
                "lastSuccessAt": health.as_ref().and_then(|h| h.last_success_at.clone()),
                "lastFailureAt": health.as_ref().and_then(|h| h.last_failure_at.clone()),
                "breaker": breaker.as_ref().map(|b| format!("{:?}", b.state).to_lowercase()),
                "errorRate": breaker.as_ref().map(|b| b.error_rate),
            }));
        }
        apps.push(json!({
            "app": app.as_str(),
            "currentProviderId": current,
            "providers": list,
        }));
    }
    no_store(Value::Array(apps))
}

#[derive(Debug, Deserialize)]
pub(super) struct RequestsQuery {
    limit: Option<u32>,
}

pub(super) async fn requests(
    State(state): State<ProxyState>,
    identity: Identity,
    Query(q): Query<RequestsQuery>,
) -> Response {
    if let Err(r) = require(identity) {
        return r;
    }
    let limit = q.limit.unwrap_or(50).clamp(1, 200) as i64;
    let rows: Result<Vec<Value>, AppError> =
        (|| {
            let conn = lock_conn!(state.db.conn);
            let db_err = |e: rusqlite::Error| AppError::Database(e.to_string());
            let mut stmt = conn.prepare(
            "SELECT l.created_at, l.app_type, l.provider_id, p.name, l.model, l.status_code,
                    l.latency_ms, l.input_tokens, l.output_tokens, l.total_cost_usd,
                    l.is_streaming, l.client_key_name
             FROM proxy_request_logs l
             LEFT JOIN providers p ON p.id = l.provider_id AND p.app_type = l.app_type
             WHERE l.data_source = 'proxy'
             ORDER BY l.created_at DESC, l.rowid DESC LIMIT ?1",
        ).map_err(db_err)?;
            let rows = stmt
                .query_map([limit], |r| {
                    Ok(json!({
                        "createdAt": r.get::<_, i64>(0)?,
                        "app": r.get::<_, String>(1)?,
                        "providerId": r.get::<_, String>(2)?,
                        "providerName": r.get::<_, Option<String>>(3)?,
                        "model": r.get::<_, String>(4)?,
                        "status": r.get::<_, i64>(5)?,
                        "latencyMs": r.get::<_, i64>(6)?,
                        "inputTokens": r.get::<_, i64>(7)?,
                        "outputTokens": r.get::<_, i64>(8)?,
                        "costUsd": r.get::<_, String>(9)?,
                        "streaming": r.get::<_, i64>(10)? != 0,
                        "client": r.get::<_, Option<String>>(11)?,
                    }))
                })
                .map_err(db_err)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
        })();
    match rows {
        Ok(rows) => no_store(Value::Array(rows)),
        Err(e) => internal(e),
    }
}

/// Activity payload fields that are safe to show (names only).
const ALERT_FIELDS: &[&str] = &["providerName", "budgetName", "name"];

pub(super) async fn alerts(State(state): State<ProxyState>, identity: Identity) -> Response {
    if let Err(r) = require(identity) {
        return r;
    }
    let events = match state.db.list_activity(30) {
        Ok(e) => e,
        Err(e) => return internal(e),
    };
    let unread = state.db.unread_activity_count().unwrap_or(0);
    let items: Vec<Value> = events
        .into_iter()
        .map(|e| {
            let mut details = serde_json::Map::new();
            for field in ALERT_FIELDS {
                if let Some(Value::String(s)) = e.payload.get(*field) {
                    details.insert(
                        (*field).to_string(),
                        Value::String(s.chars().take(80).collect()),
                    );
                }
            }
            json!({
                "id": e.id,
                "kind": e.kind,
                "app": e.app,
                "createdAt": e.created_at,
                "read": e.read,
                "details": details,
            })
        })
        .collect();
    no_store(json!({ "unread": unread, "items": items }))
}
