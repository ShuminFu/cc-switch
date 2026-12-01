//! Access control for the local proxy (SEC-05, MO-05).
//!
//! Every proxy route injects the user's real provider credentials. When the
//! proxy listens only on loopback, the OS already restricts who can connect.
//! When it listens on a LAN address (e.g. `0.0.0.0`), requests coming from
//! another machine must present a client key (or the legacy per-install
//! token) with the scope the route needs; otherwise anyone on the network
//! could spend the user's API credit.
//!
//! | route | needs |
//! |---|---|
//! | `/health` | nothing |
//! | `/claude-desktop/*` | its own gateway token (checked by the handler) |
//! | `/ui/login*`, static dashboard assets, `POST /ui/api/session` | nothing (they hold no data) |
//! | `/ui/api/actions/*` | `control` |
//! | `/ui/*`, `/status`, `/metrics` | `read` |
//! | everything else (model APIs) | `proxy` |
//!
//! Repeated failures from one address are answered with `429` for a while
//! ([`AuthFailureLimiter`]).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::client_keys::{self, AuthSource, ClientIdentity, Presented, Scope};
use crate::database::Database;
use crate::error::AppError;

/// Settings key that stores the per-install remote access token.
pub const REMOTE_ACCESS_TOKEN_SETTING_KEY: &str = "proxy_remote_access_token";
/// Cookie that carries the dashboard key (`HttpOnly`, `SameSite=Strict`).
pub const SESSION_COOKIE: &str = "ccs_key";

/// Return the remote access token, creating it on first use. Empty once
/// the user revoked it (MO-05).
pub fn get_or_create_remote_access_token(db: &Database) -> Result<String, AppError> {
    if client_keys::legacy_revoked(db) {
        return Ok(String::new());
    }
    if let Some(token) = db.get_setting(REMOTE_ACCESS_TOKEN_SETTING_KEY)? {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    let token = format!("ccs-remote-{}", uuid::Uuid::new_v4().simple());
    db.set_setting(REMOTE_ACCESS_TOKEN_SETTING_KEY, &token)?;
    Ok(token)
}

/// Replace the remote access token with a fresh one (re-enables it).
pub fn rotate_remote_access_token(db: &Database) -> Result<String, AppError> {
    let token = format!("ccs-remote-{}", uuid::Uuid::new_v4().simple());
    db.set_setting(REMOTE_ACCESS_TOKEN_SETTING_KEY, &token)?;
    db.set_setting(client_keys::LEGACY_REVOKED_SETTING, "false")?;
    Ok(token)
}

/// Whether a listen address is reachable only from this machine.
pub fn is_loopback_listen_address(address: &str) -> bool {
    let trimmed = address.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    trimmed
        .parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// Constant-time byte comparison (does not leak the matching prefix length).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Whether a peer is this machine (IPv4, IPv6 or IPv4-mapped loopback).
pub fn is_loopback_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// What a route requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteAccess {
    Public,
    /// The Claude Desktop gateway checks its own token.
    OwnCheck,
    Scoped(Scope),
}

/// Dashboard files that hold no data (the login page needs them).
const PUBLIC_UI_PATHS: &[&str] = &[
    "/ui/login",
    "/ui/login.js",
    "/ui/app.css",
    "/ui/icon.svg",
    "/ui/manifest.webmanifest",
];

pub fn route_access(method: &http::Method, path: &str) -> RouteAccess {
    if path == "/health" {
        return RouteAccess::Public;
    }
    if path.starts_with("/claude-desktop") {
        return RouteAccess::OwnCheck;
    }
    if path == "/ui" || path.starts_with("/ui/") {
        if PUBLIC_UI_PATHS.contains(&path)
            || (path == "/ui/api/session" && method == http::Method::POST)
        {
            return RouteAccess::Public;
        }
        if path.starts_with("/ui/api/actions/") {
            return RouteAccess::Scoped(Scope::Control);
        }
        return RouteAccess::Scoped(Scope::Read);
    }
    if path == "/status" || path == "/metrics" {
        return RouteAccess::Scoped(Scope::Read);
    }
    RouteAccess::Scoped(Scope::Proxy)
}

/// Collect every credential-like value a client may have sent: bearer token,
/// `x-api-key`, `x-goog-api-key`, `api-key`, the Gemini `key` query param,
/// and (dashboard routes only) the session cookie.
pub fn presented_credentials(
    path: &str,
    headers: &http::HeaderMap,
    query: Option<&str>,
) -> Vec<Presented> {
    let mut out = Vec::new();
    let mut push = |value: &str, source| {
        let value = value.trim();
        if !value.is_empty() {
            out.push(Presented {
                value: value.to_string(),
                source,
            });
        }
    };
    for v in headers
        .get_all(http::header::AUTHORIZATION)
        .iter()
        .filter_map(|v| v.to_str().ok())
    {
        let v = v.trim();
        let token = v
            .strip_prefix("Bearer ")
            .or_else(|| v.strip_prefix("bearer "))
            .unwrap_or(v);
        push(token, AuthSource::Header);
    }
    for name in ["x-api-key", "x-goog-api-key", "api-key"] {
        for v in headers.get_all(name).iter().filter_map(|v| v.to_str().ok()) {
            push(v, AuthSource::Header);
        }
    }
    if let Some(q) = query {
        for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
            if k == "key" {
                push(&v, AuthSource::Header);
            }
        }
    }
    if path.starts_with("/ui") {
        for cookie in headers.get_all(http::header::COOKIE) {
            let Ok(cookie) = cookie.to_str() else {
                continue;
            };
            for pair in cookie.split(';') {
                if let Some((k, v)) = pair.trim().split_once('=') {
                    if k.trim() == SESSION_COOKIE {
                        push(v, AuthSource::Cookie);
                    }
                }
            }
        }
    }
    out
}

/// Too many failed attempts from one address: answer 429 for a while.
#[derive(Debug, Default)]
pub struct AuthFailureLimiter {
    by_ip: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

pub const MAX_AUTH_FAILURES: u32 = 10;
pub const AUTH_FAILURE_WINDOW: Duration = Duration::from_secs(60);
const LIMITER_MAX_ENTRIES: usize = 4096;

impl AuthFailureLimiter {
    /// Seconds until `ip` may try again, when it is blocked.
    pub fn blocked_for(&self, ip: IpAddr) -> Option<u64> {
        let map = self.by_ip.lock().unwrap_or_else(|e| e.into_inner());
        let (count, start) = map.get(&ip)?;
        let elapsed = start.elapsed();
        (*count >= MAX_AUTH_FAILURES && elapsed < AUTH_FAILURE_WINDOW)
            .then(|| (AUTH_FAILURE_WINDOW - elapsed).as_secs().max(1))
    }

    pub fn record_failure(&self, ip: IpAddr) {
        let mut map = self.by_ip.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= LIMITER_MAX_ENTRIES {
            map.retain(|_, (_, start)| start.elapsed() < AUTH_FAILURE_WINDOW);
        }
        let entry = map.entry(ip).or_insert((0, Instant::now()));
        if entry.1.elapsed() >= AUTH_FAILURE_WINDOW {
            *entry = (0, Instant::now());
        }
        entry.0 = entry.0.saturating_add(1);
    }
}

/// Remote-access state shared by every server instance (survives restarts).
#[derive(Debug, Default)]
pub struct RemoteAccessState {
    pub limiter: AuthFailureLimiter,
    /// Require a key from loopback peers too (headless `--require-key`,
    /// e.g. behind a reverse proxy on the same host).
    pub require_key_on_loopback: AtomicBool,
    /// MO-04: model API routes answer 503 while paused.
    pub paused: AtomicBool,
}

impl RemoteAccessState {
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
}

/// Outcome of the access check for one request.
#[derive(Debug)]
pub enum AccessDecision {
    Allow(Option<ClientIdentity>),
    Unauthorized,
    Forbidden,
    TooManyFailures(u64),
}

/// Decide whether a request may proceed and who it comes from.
/// `db` is `None` when nothing but loopback can connect.
pub fn decide(
    remote_state: &RemoteAccessState,
    db: Option<&Database>,
    remote: SocketAddr,
    method: &http::Method,
    path: &str,
    headers: &http::HeaderMap,
    query: Option<&str>,
) -> AccessDecision {
    let required = match route_access(method, path) {
        RouteAccess::Public | RouteAccess::OwnCheck => return AccessDecision::Allow(None),
        RouteAccess::Scoped(scope) => scope,
    };
    let loopback = is_loopback_peer(remote.ip());
    if loopback && !remote_state.require_key_on_loopback.load(Ordering::SeqCst) {
        return AccessDecision::Allow(Some(ClientIdentity::local()));
    }
    let Some(db) = db else {
        return AccessDecision::Unauthorized;
    };
    if let Some(secs) = remote_state.limiter.blocked_for(remote.ip()) {
        return AccessDecision::TooManyFailures(secs);
    }
    let presented = presented_credentials(path, headers, query);
    let user_agent = headers
        .get(http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    match client_keys::authenticate(db, &presented, user_agent) {
        Some(identity) if identity.has(required) => AccessDecision::Allow(Some(identity)),
        Some(_) => AccessDecision::Forbidden,
        None => {
            remote_state.limiter.record_failure(remote.ip());
            AccessDecision::Unauthorized
        }
    }
}

fn json_error(status: http::StatusCode, kind: &str, message: &str) -> axum::response::Response {
    let body = serde_json::json!({"error": {"type": kind, "message": message}});
    axum::response::Response::builder()
        .status(status)
        .header(http::header::CONTENT_TYPE, "application/json")
        .header(http::header::CACHE_CONTROL, "no-store")
        .body(axum::body::Body::from(body.to_string()))
        .expect("static error response")
}

/// The response for a refused request (`None` for `Allow`).
pub fn rejection(decision: &AccessDecision) -> Option<axum::response::Response> {
    match decision {
        AccessDecision::Allow(_) => None,
        AccessDecision::Unauthorized => Some(json_error(
            http::StatusCode::UNAUTHORIZED,
            "authentication_error",
            "CC Switch proxy: a valid client key is required for remote clients",
        )),
        AccessDecision::Forbidden => Some(json_error(
            http::StatusCode::FORBIDDEN,
            "permission_error",
            "CC Switch proxy: this client key does not have the scope this route needs",
        )),
        AccessDecision::TooManyFailures(secs) => {
            let mut resp = json_error(
                http::StatusCode::TOO_MANY_REQUESTS,
                "rate_limit_error",
                "CC Switch proxy: too many failed authentication attempts; try again later",
            );
            if let Ok(v) = http::HeaderValue::from_str(&secs.to_string()) {
                resp.headers_mut().insert(http::header::RETRY_AFTER, v);
            }
            Some(resp)
        }
    }
}

/// `503` for model API calls while the proxy is paused (MO-04).
pub fn paused_response() -> axum::response::Response {
    json_error(
        http::StatusCode::SERVICE_UNAVAILABLE,
        "overloaded_error",
        "CC Switch proxy is paused",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    fn check(
        state: &RemoteAccessState,
        db: &Database,
        peer: &str,
        method: http::Method,
        path: &str,
        headers: &http::HeaderMap,
        query: Option<&str>,
    ) -> AccessDecision {
        decide(state, Some(db), addr(peer), &method, path, headers, query)
    }

    #[test]
    fn loopback_detection() {
        assert!(is_loopback_listen_address("127.0.0.1"));
        assert!(is_loopback_listen_address("::1"));
        assert!(is_loopback_listen_address("[::1]"));
        assert!(is_loopback_listen_address("localhost"));
        assert!(!is_loopback_listen_address("0.0.0.0"));
        assert!(!is_loopback_listen_address("192.168.1.10"));
    }

    #[test]
    fn loopback_peer_needs_no_key_unless_required() {
        let db = Database::memory().unwrap();
        let state = RemoteAccessState::default();
        let h = http::HeaderMap::new();
        for peer in ["127.0.0.1:5000", "[::ffff:127.0.0.1]:5000", "[::1]:5000"] {
            let d = check(
                &state,
                &db,
                peer,
                http::Method::POST,
                "/v1/messages",
                &h,
                None,
            );
            assert!(matches!(d, AccessDecision::Allow(Some(ref i)) if i.is_local()));
        }
        state.require_key_on_loopback.store(true, Ordering::SeqCst);
        let d = check(
            &state,
            &db,
            "127.0.0.1:5000",
            http::Method::POST,
            "/v1/messages",
            &h,
            None,
        );
        assert!(matches!(d, AccessDecision::Unauthorized));
    }

    #[test]
    fn remote_peer_requires_a_key_with_the_route_scope() {
        let db = Database::memory().unwrap();
        let state = RemoteAccessState::default();
        let token = get_or_create_remote_access_token(&db).unwrap();
        let read_key = client_keys::create_key(&db, "phone", &["read".into()])
            .unwrap()
            .key;
        let remote = "192.168.1.20:5000";
        let none = http::HeaderMap::new();
        assert!(matches!(
            check(
                &state,
                &db,
                remote,
                http::Method::POST,
                "/v1/messages",
                &none,
                None
            ),
            AccessDecision::Unauthorized
        ));
        let mut wrong = http::HeaderMap::new();
        wrong.insert("x-api-key", "wrong".parse().unwrap());
        assert!(matches!(
            check(
                &state,
                &db,
                remote,
                http::Method::POST,
                "/v1/messages",
                &wrong,
                None
            ),
            AccessDecision::Unauthorized
        ));

        // The legacy token is a `proxy` + `read` key.
        let mut legacy = http::HeaderMap::new();
        legacy.insert(
            http::header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        assert!(matches!(
            check(&state, &db, remote, http::Method::POST, "/responses", &legacy, None),
            AccessDecision::Allow(Some(ref i)) if i.name == "legacy"
        ));
        assert!(matches!(
            check(
                &state,
                &db,
                remote,
                http::Method::POST,
                "/v1beta/models/x",
                &none,
                Some(&format!("alt=sse&key={token}"))
            ),
            AccessDecision::Allow(_)
        ));
        assert!(matches!(
            check(
                &state,
                &db,
                remote,
                http::Method::POST,
                "/ui/api/actions/pause",
                &legacy,
                None
            ),
            AccessDecision::Forbidden
        ));

        // A read key opens the dashboard but not the model APIs.
        let mut read = http::HeaderMap::new();
        read.insert("x-api-key", read_key.parse().unwrap());
        assert!(matches!(
            check(
                &state,
                &db,
                remote,
                http::Method::GET,
                "/ui/api/summary",
                &read,
                None
            ),
            AccessDecision::Allow(_)
        ));
        assert!(matches!(
            check(
                &state,
                &db,
                remote,
                http::Method::POST,
                "/v1/messages",
                &read,
                None
            ),
            AccessDecision::Forbidden
        ));

        // Cookies count on dashboard routes only.
        let mut cookie = http::HeaderMap::new();
        cookie.insert(
            http::header::COOKIE,
            format!("theme=dark; {SESSION_COOKIE}={read_key}")
                .parse()
                .unwrap(),
        );
        assert!(matches!(
            check(&state, &db, remote, http::Method::GET, "/ui/", &cookie, None),
            AccessDecision::Allow(Some(ref i)) if i.source == AuthSource::Cookie
        ));
        assert!(matches!(
            check(
                &state,
                &db,
                remote,
                http::Method::GET,
                "/status",
                &cookie,
                None
            ),
            AccessDecision::Unauthorized
        ));

        // Public routes and the gateway's own check.
        for (method, path) in [
            (http::Method::GET, "/health"),
            (http::Method::GET, "/ui/login"),
            (http::Method::POST, "/ui/api/session"),
            (http::Method::POST, "/claude-desktop/v1/messages"),
        ] {
            assert!(matches!(
                check(&state, &db, remote, method, path, &none, None),
                AccessDecision::Allow(None)
            ));
        }
    }

    #[test]
    fn repeated_failures_are_rate_limited_per_address() {
        let db = Database::memory().unwrap();
        let state = RemoteAccessState::default();
        let key = client_keys::create_key(&db, "k", &["proxy".into()])
            .unwrap()
            .key;
        let mut good = http::HeaderMap::new();
        good.insert("x-api-key", key.parse().unwrap());
        let bad = http::HeaderMap::new();
        for _ in 0..MAX_AUTH_FAILURES {
            assert!(matches!(
                check(
                    &state,
                    &db,
                    "10.0.0.9:1",
                    http::Method::POST,
                    "/v1/messages",
                    &bad,
                    None
                ),
                AccessDecision::Unauthorized
            ));
        }
        // Blocked now, even with a valid key.
        let d = check(
            &state,
            &db,
            "10.0.0.9:1",
            http::Method::POST,
            "/v1/messages",
            &good,
            None,
        );
        assert!(matches!(d, AccessDecision::TooManyFailures(s) if (1..=60).contains(&s)));
        let resp = rejection(&d).unwrap();
        assert_eq!(resp.status(), 429);
        assert!(resp.headers().contains_key(http::header::RETRY_AFTER));
        // Other addresses are unaffected.
        assert!(matches!(
            check(
                &state,
                &db,
                "10.0.0.10:1",
                http::Method::POST,
                "/v1/messages",
                &good,
                None
            ),
            AccessDecision::Allow(_)
        ));
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
