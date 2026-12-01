//! Dashboard session (cookie login) and remote actions (MO-04).
//!
//! Actions need a key with the `control` scope (checked by the access layer:
//! a `read` key gets 403) and pass [`check_csrf`]: a same-origin `Origin`
//! when the browser sends one, and the `x-ccs-csrf` token for cookie and
//! loopback sessions. Each action runs the same code as the UI (switching
//! goes through the local API's `providers.switch`), emits the same events
//! through the registered [`EventSink`](crate::local_api::EventSink) and
//! records a `remote_action` activity event.

// Handlers return `Result<_, Response>` so a refusal is the response itself.
#![allow(clippy::result_large_err)]

use std::sync::{Arc, RwLock};

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use super::api::{require, Identity};
use super::{json_error, PeerAddr};
use crate::local_api::ApiContext;
use crate::proxy::access::SESSION_COOKIE;
use crate::proxy::client_keys::{self, AuthSource, ClientIdentity, Presented, Scope};
use crate::proxy::server::ProxyState;
use crate::services::activity::{self, ActivityKind};

/// Header that carries the CSRF token.
pub const CSRF_HEADER: &str = "x-ccs-csrf";
/// Cookie lifetime (the key itself can be revoked at any time).
const COOKIE_MAX_AGE_SECS: u64 = 30 * 24 * 3600;

fn context_slot() -> &'static RwLock<Option<ApiContext>> {
    static SLOT: RwLock<Option<ApiContext>> = RwLock::new(None);
    &SLOT
}

/// Register the app state and event sink actions run against (the desktop
/// app at startup, the headless service, tests).
pub fn set_action_context(ctx: ApiContext) {
    *context_slot().write().unwrap_or_else(|e| e.into_inner()) = Some(ctx);
}

pub fn clear_action_context() {
    *context_slot().write().unwrap_or_else(|e| e.into_inner()) = None;
}

fn action_context() -> Option<ApiContext> {
    context_slot()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// `host[:port]` of an `Origin` / `Referer` URL.
fn origin_authority(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    let host = url.host_str()?;
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

/// The browser says the request comes from another site.
fn cross_origin(headers: &HeaderMap) -> bool {
    if headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("cross-site"))
    {
        return true;
    }
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    origin_authority(origin).is_none_or(|o| !o.eq_ignore_ascii_case(host.trim()))
}

fn forbidden(kind: &str, message: &str) -> Response {
    json_error(StatusCode::FORBIDDEN, kind, message)
}

/// Same-origin check for every action; token check for cookie and loopback
/// sessions (a key sent in a header cannot be attached by another site).
pub(super) fn check_csrf(identity: &ClientIdentity, headers: &HeaderMap) -> Result<(), Response> {
    if cross_origin(headers) {
        return Err(forbidden("csrf_error", "cross-origin request refused"));
    }
    if identity.source == AuthSource::Header {
        return Ok(());
    }
    let sent = headers
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if crate::proxy::access::constant_time_eq(sent.as_bytes(), identity.csrf_token().as_bytes()) {
        Ok(())
    } else {
        Err(forbidden("csrf_error", "missing or invalid CSRF token"))
    }
}

pub(super) async fn session_info(identity: Identity) -> Response {
    let identity = match require(identity) {
        Ok(id) => id,
        Err(r) => return r,
    };
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "name": identity.name,
            "scopes": identity.scope_names(),
            "local": identity.is_local(),
            "csrf": identity.csrf_token(),
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub(super) struct LoginBody {
    key: String,
}

fn session_cookie(value: &str, max_age: u64) -> String {
    format!("{SESSION_COOKIE}={value}; Path=/ui; HttpOnly; SameSite=Strict; Max-Age={max_age}")
}

/// `POST /ui/api/session {"key": …}`: check the key and keep it in an
/// `HttpOnly` cookie. Failures count toward the per-address limit.
pub(super) async fn session_login(
    State(state): State<ProxyState>,
    peer: Option<Extension<PeerAddr>>,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> Response {
    if cross_origin(&headers) {
        return forbidden("csrf_error", "cross-origin request refused");
    }
    let ip = peer.map(|Extension(PeerAddr(addr))| addr.ip());
    if let Some(secs) = ip.and_then(|ip| state.remote.limiter.blocked_for(ip)) {
        let mut resp = json_error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "too many failed attempts; try again later",
        );
        if let Ok(v) = header::HeaderValue::from_str(&secs.to_string()) {
            resp.headers_mut().insert(header::RETRY_AFTER, v);
        }
        return resp;
    }
    let key = body.key.trim().to_string();
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let presented = [Presented {
        value: key.clone(),
        source: AuthSource::Cookie,
    }];
    let Some(identity) = client_keys::authenticate(&state.db, &presented, user_agent) else {
        if let Some(ip) = ip {
            state.remote.limiter.record_failure(ip);
        }
        return json_error(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "invalid or revoked key",
        );
    };
    if !identity.has(Scope::Read) {
        return forbidden("permission_error", "this key cannot open the dashboard");
    }
    log::info!("[dashboard] session opened with key '{}'", identity.name);
    (
        [
            (
                header::SET_COOKIE,
                session_cookie(&key, COOKIE_MAX_AGE_SECS),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        Json(json!({ "name": identity.name, "scopes": identity.scope_names() })),
    )
        .into_response()
}

pub(super) async fn session_logout() -> Response {
    (
        [(header::SET_COOKIE, session_cookie("", 0))],
        StatusCode::NO_CONTENT,
    )
        .into_response()
}

/// Common prologue: identity, `control` scope, CSRF.
fn authorize(identity: Identity, headers: &HeaderMap) -> Result<Arc<ClientIdentity>, Response> {
    let identity = require(identity)?;
    if !identity.has(Scope::Control) {
        return Err(forbidden(
            "permission_error",
            "this key does not have the control scope",
        ));
    }
    check_csrf(&identity, headers)?;
    Ok(identity)
}

fn record(
    state: &ProxyState,
    identity: &ClientIdentity,
    action: &str,
    app: Option<&str>,
    detail: Value,
) {
    log::info!(
        "[dashboard] remote action '{action}' by '{}': {detail}",
        identity.name
    );
    activity::record(
        &state.db,
        ActivityKind::RemoteAction,
        app,
        json!({ "action": action, "client": identity.name, "detail": detail }),
    );
}

fn emit(event: &str, payload: Value) {
    match action_context() {
        Some(ctx) => ctx.events.emit(event, payload),
        None => log::info!("[dashboard] event {event}: {payload}"),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct SwitchBody {
    app: String,
    provider: String,
}

pub(super) async fn switch_provider(
    State(state): State<ProxyState>,
    identity: Identity,
    headers: HeaderMap,
    body: Option<Json<SwitchBody>>,
) -> Response {
    let identity = match authorize(identity, &headers) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let Some(Json(body)) = body else {
        return json_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "expected {\"app\", \"provider\"}",
        );
    };
    let Some(ctx) = action_context() else {
        return json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "remote actions are not available in this process",
        );
    };
    let params = json!({ "app": body.app, "provider": body.provider });
    match crate::local_api::dispatch(&ctx, "providers.switch", params).await {
        Ok(result) => {
            record(
                &state,
                &identity,
                "switch_provider",
                Some(&body.app),
                json!({ "providerName": result.get("providerName") }),
            );
            Json(result).into_response()
        }
        Err(crate::local_api::methods::MethodError::App(e)) => {
            json_error(StatusCode::BAD_REQUEST, e.code(), &e.to_string())
        }
        Err(crate::local_api::methods::MethodError::NotFound) => {
            json_error(StatusCode::NOT_IMPLEMENTED, "unavailable", "not supported")
        }
    }
}

async fn set_paused(
    state: ProxyState,
    identity: Identity,
    headers: HeaderMap,
    paused: bool,
) -> Response {
    let identity = match authorize(identity, &headers) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let was = state
        .remote
        .paused
        .swap(paused, std::sync::atomic::Ordering::SeqCst);
    if was != paused {
        record(
            &state,
            &identity,
            if paused { "pause" } else { "resume" },
            None,
            Value::Null,
        );
        // Same refresh the UI gets when the proxy starts or stops.
        emit(
            "proxy-state-changed",
            json!({ "paused": paused, "source": "remote" }),
        );
        crate::usage_events::notify_proxy_state_changed();
    }
    Json(json!({ "paused": paused })).into_response()
}

pub(super) async fn pause(
    State(state): State<ProxyState>,
    identity: Identity,
    headers: HeaderMap,
) -> Response {
    set_paused(state, identity, headers, true).await
}

pub(super) async fn resume(
    State(state): State<ProxyState>,
    identity: Identity,
    headers: HeaderMap,
) -> Response {
    set_paused(state, identity, headers, false).await
}

pub(super) async fn ack_alerts(
    State(state): State<ProxyState>,
    identity: Identity,
    headers: HeaderMap,
) -> Response {
    let identity = match authorize(identity, &headers) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let marked = match state.db.mark_all_activity_read() {
        Ok(n) => n,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.code(), &e.to_string()),
    };
    // The acknowledgement itself is recorded (and stays unread) so the
    // desktop user sees that someone acted remotely.
    record(
        &state,
        &identity,
        "ack_alerts",
        None,
        json!({ "count": marked }),
    );
    emit("activity-recorded", Value::Null);
    Json(json!({ "acknowledged": marked })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_checks() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "192.168.1.5:15721".parse().unwrap());
        assert!(
            !cross_origin(&h),
            "no Origin: not a browser cross-site request"
        );
        h.insert(header::ORIGIN, "http://192.168.1.5:15721".parse().unwrap());
        assert!(!cross_origin(&h));
        h.insert(header::ORIGIN, "http://evil.example".parse().unwrap());
        assert!(cross_origin(&h));
        h.insert(header::ORIGIN, "null".parse().unwrap());
        assert!(cross_origin(&h));
        let mut fetch = HeaderMap::new();
        fetch.insert("sec-fetch-site", "cross-site".parse().unwrap());
        assert!(cross_origin(&fetch));
    }
}
