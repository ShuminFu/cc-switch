//! Web dashboard served by the proxy (MO-03), its actions (MO-04) and the
//! browser session used by paired phones (MO-06).
//!
//! * Off by default (`settings.proxy_web_dashboard`); every `/ui` route
//!   answers 404 while it is off.
//! * Access follows [`super::access`]: loopback peers are trusted, LAN
//!   clients need a client key with `read` (pages, JSON) or `control`
//!   (actions). Browsers keep the key in an `HttpOnly`, `SameSite=Strict`
//!   cookie set by `POST /ui/api/session`; the login page reads a pairing key
//!   from the URL fragment, which is never sent to the server.
//! * A static bundle (no inline script or style) under a strict CSP. The
//!   JSON endpoints return aggregates and names only: never request bodies,
//!   headers, provider settings or keys.
//! * Actions need the CSRF token from `GET /ui/api/session` (cookie and
//!   loopback sessions) and a same-origin `Origin`.

mod actions;
mod api;
#[cfg(test)]
mod tests;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;

use super::client_keys::ClientIdentity;
use super::server::ProxyState;
use crate::database::Database;
use crate::error::AppError;

pub use actions::{clear_action_context, set_action_context};

/// `"true"` enables the dashboard.
pub const DASHBOARD_SETTING: &str = "proxy_web_dashboard";

/// The connecting peer (inserted by the accept loop).
#[derive(Debug, Clone, Copy)]
pub struct PeerAddr(pub SocketAddr);

/// Read without the settings cache so a toggle made by the desktop app
/// reaches a headless proxy at once.
pub fn dashboard_enabled(db: &Database) -> bool {
    db.get_setting_uncached(DASHBOARD_SETTING)
        .ok()
        .flatten()
        .as_deref()
        == Some("true")
}

pub fn set_dashboard_enabled(db: &Database, enabled: bool) -> Result<(), AppError> {
    db.set_setting(DASHBOARD_SETTING, if enabled { "true" } else { "false" })
}

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
                   img-src 'self' data:; connect-src 'self'; manifest-src 'self'; \
                   base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

fn asset(content_type: &'static str, body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

async fn index() -> Response {
    asset(
        "text/html; charset=utf-8",
        include_str!("assets/index.html"),
    )
}
async fn app_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("assets/app.js"),
    )
}
async fn login() -> Response {
    asset(
        "text/html; charset=utf-8",
        include_str!("assets/login.html"),
    )
}
async fn login_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("assets/login.js"),
    )
}
async fn app_css() -> Response {
    asset("text/css; charset=utf-8", include_str!("assets/app.css"))
}
async fn icon() -> Response {
    asset("image/svg+xml", include_str!("assets/icon.svg"))
}
async fn manifest() -> Response {
    asset(
        "application/manifest+json",
        include_str!("assets/manifest.webmanifest"),
    )
}
async fn to_index() -> Response {
    (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, "/ui/")]).into_response()
}

/// Whether the `Host` header names this machine by IP or as `localhost`.
/// A loopback client reaching us under any other name is a DNS-rebinding
/// attempt by a web page, not the user.
fn host_is_literal(headers: &http::HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let host = host.trim();
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host)
    };
    name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::IpAddr>().is_ok()
}

pub(crate) fn json_error(status: StatusCode, kind: &str, message: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        axum::Json(serde_json::json!({"error": {"type": kind, "message": message}})),
    )
        .into_response()
}

/// 404 while disabled, rebinding guard, security headers on everything.
async fn gate(State(state): State<ProxyState>, request: Request, next: Next) -> Response {
    if !dashboard_enabled(&state.db) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let local = request
        .extensions()
        .get::<Arc<ClientIdentity>>()
        .is_some_and(|id| id.is_local());
    if local && !host_is_literal(request.headers()) {
        return json_error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "open the dashboard by IP address or localhost",
        );
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-cache"));
    response
}

/// The dashboard routes (merged into the proxy router).
pub(crate) fn routes(state: ProxyState) -> Router<ProxyState> {
    Router::new()
        .route("/ui", get(to_index))
        .route("/ui/", get(index))
        .route("/ui/index.html", get(index))
        .route("/ui/app.js", get(app_js))
        .route("/ui/app.css", get(app_css))
        .route("/ui/login", get(login))
        .route("/ui/login.js", get(login_js))
        .route("/ui/icon.svg", get(icon))
        .route("/ui/manifest.webmanifest", get(manifest))
        .route(
            "/ui/api/session",
            get(actions::session_info)
                .post(actions::session_login)
                .delete(actions::session_logout),
        )
        .route("/ui/api/summary", get(api::summary))
        .route("/ui/api/budgets", get(api::budgets))
        .route("/ui/api/providers", get(api::providers))
        .route("/ui/api/requests", get(api::requests))
        .route("/ui/api/alerts", get(api::alerts))
        .route(
            "/ui/api/actions/switch-provider",
            post(actions::switch_provider),
        )
        .route("/ui/api/actions/pause", post(actions::pause))
        .route("/ui/api/actions/resume", post(actions::resume))
        .route("/ui/api/actions/ack-alerts", post(actions::ack_alerts))
        .route_layer(axum::middleware::from_fn_with_state(state, gate))
}

#[cfg(test)]
mod host_tests {
    use super::*;

    #[test]
    fn host_literal_check() {
        let mut h = http::HeaderMap::new();
        for ok in [
            "127.0.0.1:15721",
            "localhost:1",
            "[::1]:15721",
            "192.168.1.5",
            "localhost",
        ] {
            h.insert(header::HOST, ok.parse().unwrap());
            assert!(host_is_literal(&h), "{ok}");
        }
        for bad in ["evil.example:15721", "rebind.attacker.test"] {
            h.insert(header::HOST, bad.parse().unwrap());
            assert!(!host_is_literal(&h), "{bad}");
        }
    }
}
