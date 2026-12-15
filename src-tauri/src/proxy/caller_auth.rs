//! Caller authentication and browser / DNS-rebinding protection for the local proxy.
//!
//! Every route except `/health` passes through [`access_guard`]:
//!
//! 1. The `Host` header must name the listener: on a loopback bind only
//!    `localhost` / loopback IPs are accepted, on other binds IP literals,
//!    `localhost` and `host.docker.internal`. A DNS-rebinding page always sends
//!    its own hostname, so it gets 403 before any handler runs.
//! 2. Browser-originated requests are rejected with 403: an `Origin` header (CLI
//!    clients never send one) or a `Sec-Fetch-Site` other than `none`. The
//!    `/claude-desktop` gateway routes are exempt; they require their own secret
//!    gateway token, which a cross-site no-cors request cannot send.
//! 3. LLM routes require the per-install caller token (401 otherwise) unless the
//!    user enabled the "allow unauthenticated local callers" compatibility setting.
//!    Takeover writes the token into each CLI's live config in place of the old
//!    shared `PROXY_MANAGED` placeholder, so CLIs send it as their API key
//!    (`Authorization: Bearer`, `x-api-key`, `x-goog-api-key`) or, for the Codex
//!    official route whose `Authorization` carries the user's own ChatGPT login,
//!    in the [`PROXY_TOKEN_HEADER`] header. After validation the token is
//!    normalised back to the bare placeholder (or the custom header removed), so
//!    the forwarder keeps treating it as "no real caller credential" and the
//!    token never reaches an upstream.
//!
//! Migration: installs that already had takeover active keep live files with the
//! bare `PROXY_MANAGED` placeholder. Those are still detected as taken over and
//! restored, and takeover is rewritten with the token on the next launch (quit
//! restores, launch re-takes over) or the next `set_takeover_for_app(.., true)`,
//! which no longer treats a live file without the current token as up to date.

use super::server::ProxyState;
use super::ProxyError;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use std::net::IpAddr;

/// Legacy shared placeholder written by takeover before per-install tokens existed.
/// Still the prefix of every per-install token, so `contains("PROXY_MANAGED")`
/// checks elsewhere keep working.
pub(crate) const PROXY_TOKEN_PLACEHOLDER: &str = "PROXY_MANAGED";

/// Extra header carrying the caller token when `Authorization` belongs to the
/// client's own login (Codex official route).
pub(crate) const PROXY_TOKEN_HEADER: &str = "x-cc-switch-token";

const TOKEN_SETTING_KEY: &str = "proxy_caller_token";
const ALLOW_UNAUTHENTICATED_SETTING_KEY: &str = "proxy_allow_unauthenticated_callers";

/// Whether `value` is a takeover token: the legacy bare placeholder or a
/// per-install `PROXY_MANAGED_<hex>` token.
pub(crate) fn is_proxy_token(value: &str) -> bool {
    let value = value.trim();
    value == PROXY_TOKEN_PLACEHOLDER
        || value
            .strip_prefix(PROXY_TOKEN_PLACEHOLDER)
            .is_some_and(|rest| rest.starts_with('_') && rest.len() > 1)
}

fn new_token() -> String {
    format!(
        "{PROXY_TOKEN_PLACEHOLDER}_{}",
        uuid::Uuid::new_v4().simple()
    )
}

/// The per-install caller token, created on first use and stored in the settings table.
///
/// The read and the creation run under one lock of the main connection, so
/// concurrent first uses (takeover writing live configs while a request is
/// checked) all get the one token that ends up stored.
pub(crate) fn get_or_create_token(db: &Database) -> Result<String, AppError> {
    use rusqlite::OptionalExtension;

    let conn = lock_conn!(db.conn);
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [TOKEN_SETTING_KEY],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))?;
    if let Some(token) = stored.as_deref().map(str::trim) {
        if is_proxy_token(token) && token != PROXY_TOKEN_PLACEHOLDER {
            return Ok(token.to_string());
        }
    }
    let token = new_token();
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
        rusqlite::params![TOKEN_SETTING_KEY, token],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(token)
}

/// Replace the per-install caller token with a fresh one. The old token stops
/// working on the next request (the guard's cached copy is invalidated); callers
/// must re-run takeover so live configs carry the new value.
pub(crate) fn rotate_token(db: &Database) -> Result<String, AppError> {
    let token = new_token();
    db.set_setting(TOKEN_SETTING_KEY, &token)?;
    crate::proxy::config_snapshot::invalidate();
    Ok(token)
}

/// Compatibility switch: accept requests without the caller token. Default off.
pub(crate) fn allow_unauthenticated(db: &Database) -> bool {
    matches!(
        db.get_setting(ALLOW_UNAUTHENTICATED_SETTING_KEY)
            .ok()
            .flatten()
            .as_deref(),
        Some("true")
    )
}

pub(crate) fn set_allow_unauthenticated(db: &Database, allow: bool) -> Result<(), AppError> {
    db.set_setting(
        ALLOW_UNAUTHENTICATED_SETTING_KEY,
        if allow { "true" } else { "false" },
    )?;
    crate::proxy::config_snapshot::invalidate();
    Ok(())
}

/// What the access guard checks callers against: the per-install token and the
/// allow-unauthenticated compatibility flag. Kept in memory by the config
/// snapshot cache ([`crate::proxy::config_snapshot::ConfigSnapshotCache::caller_auth`])
/// so a request reads neither from SQLite (CCS-208).
#[derive(Debug, Clone)]
pub(crate) struct CallerAuthSettings {
    pub token: String,
    pub allow_unauthenticated: bool,
}

impl CallerAuthSettings {
    pub(crate) fn load(db: &Database) -> Result<Self, AppError> {
        Ok(Self {
            token: get_or_create_token(db)?,
            allow_unauthenticated: allow_unauthenticated(db),
        })
    }
}

/// Replace the bare takeover placeholder with `token` everywhere in a live config
/// value: JSON string values equal to the placeholder (Claude/Gemini env, Codex
/// auth.json) and quoted TOML string values inside embedded config text (Codex /
/// Grok Build `config.toml`).
pub(crate) fn stamp_token(value: &mut Value, token: &str) {
    const QUOTED: &str = "\"PROXY_MANAGED\"";
    match value {
        Value::String(text) => {
            if text == PROXY_TOKEN_PLACEHOLDER {
                *text = token.to_string();
            } else if text.contains(QUOTED) {
                *text = text.replace(QUOTED, &format!("\"{token}\""));
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| stamp_token(item, token)),
        Value::Object(map) => map.values_mut().for_each(|item| stamp_token(item, token)),
        _ => {}
    }
}

/// Whether the configured listen address only accepts loopback connections.
pub(crate) fn is_loopback_bind(listen_address: &str) -> bool {
    let address = listen_address
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    address.eq_ignore_ascii_case("localhost")
        || address.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Split a Host header into (host, port). Handles `[::1]:15721` and bare hosts.
fn split_host(value: &str) -> Option<(String, Option<u16>)> {
    let value = value.trim();
    if let Some(rest) = value.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(port) => Some(port.parse().ok()?),
            None if after.is_empty() => None,
            None => return None,
        };
        return Some((host.to_ascii_lowercase(), port));
    }
    match value.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => {
            Some((host.to_ascii_lowercase(), Some(port.parse().ok()?)))
        }
        Some(_) => None, // unbracketed IPv6 is not a valid Host header
        None => Some((value.to_ascii_lowercase(), None)),
    }
}

pub(crate) fn host_allowed(host_header: Option<&str>, loopback_bind: bool, port: u16) -> bool {
    let Some((host, host_port)) = host_header.and_then(split_host) else {
        return false;
    };
    if port != 0 && host_port.is_some_and(|p| p != port) {
        return false;
    }
    if host == "localhost" {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => !loopback_bind || ip.is_loopback(),
        // Docker Desktop's name for the host; only reachable on non-loopback binds.
        Err(_) => !loopback_bind && host == "host.docker.internal",
    }
}

fn is_browser_request(headers: &HeaderMap) -> bool {
    if headers.contains_key(header::ORIGIN) {
        return true;
    }
    headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|site| !site.trim().eq_ignore_ascii_case("none"))
}

/// Where a valid caller token was found.
enum TokenLocation {
    Authorization,
    Header(&'static str),
    CustomHeader,
}

fn find_token(headers: &HeaderMap, expected: &str) -> Option<TokenLocation> {
    let matches = |value: &str| constant_time_eq(value.trim().as_bytes(), expected.as_bytes());

    if let Some(value) = headers
        .get(PROXY_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        if matches(value) {
            return Some(TokenLocation::CustomHeader);
        }
    }
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let value = value.trim();
        let bearer = value
            .get(..7)
            .filter(|prefix| prefix.eq_ignore_ascii_case("bearer "))
            .map(|_| &value[7..]);
        if bearer.is_some_and(matches) {
            return Some(TokenLocation::Authorization);
        }
    }
    for name in ["x-api-key", "x-goog-api-key"] {
        if headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .is_some_and(matches)
        {
            return Some(TokenLocation::Header(name));
        }
    }
    None
}

/// Put the bare placeholder back where the token was (downstream code treats it
/// as "no caller credential") and drop the custom header.
fn normalize_token(headers: &mut HeaderMap, location: TokenLocation) {
    headers.remove(PROXY_TOKEN_HEADER);
    match location {
        TokenLocation::Authorization => {
            headers.insert(
                header::AUTHORIZATION,
                HeaderValue::from_static("Bearer PROXY_MANAGED"),
            );
        }
        TokenLocation::Header(name) => {
            headers.insert(name, HeaderValue::from_static(PROXY_TOKEN_PLACEHOLDER));
        }
        TokenLocation::CustomHeader => {}
    }
}

fn reject(status: u16, path: &str, reason: &str) -> Response {
    log::warn!("[ProxyAuth] rejected {path}: {reason}");
    let error = if status == 401 {
        ProxyError::AuthError(format!("local proxy: {reason}"))
    } else {
        ProxyError::Forbidden(format!("local proxy: {reason}"))
    };
    error.into_response()
}

#[derive(Clone)]
pub(crate) struct AccessGuard {
    pub state: ProxyState,
    pub loopback_bind: bool,
}

pub(crate) async fn access_guard(
    State(guard): State<AccessGuard>,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    if path == "/health" {
        return next.run(request).await;
    }

    let port = guard.state.status.read().await.port;
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| request.uri().authority().map(|a| a.to_string()));
    if !host_allowed(host.as_deref(), guard.loopback_bind, port) {
        return reject(403, &path, "Host header does not match the local listener");
    }

    // Claude Desktop routes validate their own secret gateway token (sent in
    // Authorization, which a no-cors browser request cannot set) in the handler,
    // and the Electron client may attach browser-style fetch metadata.
    if path.starts_with("/claude-desktop/") {
        return next.run(request).await;
    }

    if is_browser_request(request.headers()) {
        return reject(403, &path, "browser-originated requests are not allowed");
    }

    let auth = match guard.state.provider_router.caller_auth() {
        Ok(auth) => auth,
        Err(e) => {
            log::error!("[ProxyAuth] failed to load caller token: {e}");
            return ProxyError::Internal("caller token unavailable".to_string()).into_response();
        }
    };
    match find_token(request.headers(), &auth.token) {
        Some(location) => normalize_token(request.headers_mut(), location),
        None if auth.allow_unauthenticated => {
            request.headers_mut().remove(PROXY_TOKEN_HEADER);
        }
        None => return reject(401, &path, "missing or invalid caller token"),
    }

    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn proxy_token_detection_covers_legacy_and_per_install() {
        assert!(is_proxy_token("PROXY_MANAGED"));
        assert!(is_proxy_token("PROXY_MANAGED_0123abcd"));
        assert!(!is_proxy_token("PROXY_MANAGED_"));
        assert!(!is_proxy_token("PROXY_MANAGEDX"));
        assert!(!is_proxy_token("sk-real"));
    }

    #[test]
    fn rotate_replaces_the_token() {
        let db = Database::memory().unwrap();
        let first = get_or_create_token(&db).unwrap();
        let rotated = rotate_token(&db).unwrap();
        assert!(is_proxy_token(&rotated));
        assert_ne!(rotated, first);
        assert_eq!(get_or_create_token(&db).unwrap(), rotated);
    }

    /// CCS-208: first uses racing on an empty database all get the stored token.
    #[test]
    fn concurrent_first_use_returns_one_token() {
        let db = std::sync::Arc::new(Database::memory().unwrap());
        let start = std::sync::Arc::new(std::sync::Barrier::new(8));
        let tokens: Vec<String> = (0..8)
            .map(|_| {
                let db = db.clone();
                let start = start.clone();
                std::thread::spawn(move || {
                    start.wait();
                    get_or_create_token(&db).unwrap()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        let stored = db.get_setting(TOKEN_SETTING_KEY).unwrap().unwrap();
        assert!(tokens.iter().all(|token| *token == stored), "{tokens:?}");
    }

    #[test]
    fn token_is_stable_per_install() {
        let db = Database::memory().unwrap();
        let first = get_or_create_token(&db).unwrap();
        assert!(is_proxy_token(&first));
        assert_ne!(first, PROXY_TOKEN_PLACEHOLDER);
        assert_eq!(get_or_create_token(&db).unwrap(), first);
    }

    #[test]
    fn stamp_token_replaces_json_and_toml_placeholders_only() {
        let mut value = json!({
            "env": { "ANTHROPIC_AUTH_TOKEN": "PROXY_MANAGED", "OTHER": "keep PROXY_MANAGED text" },
            "config": "experimental_bearer_token = \"PROXY_MANAGED\"\nname = \"x\"\n"
        });
        stamp_token(&mut value, "PROXY_MANAGED_abc");
        assert_eq!(value["env"]["ANTHROPIC_AUTH_TOKEN"], "PROXY_MANAGED_abc");
        assert_eq!(value["env"]["OTHER"], "keep PROXY_MANAGED text");
        assert_eq!(
            value["config"],
            "experimental_bearer_token = \"PROXY_MANAGED_abc\"\nname = \"x\"\n"
        );
    }

    #[test]
    fn loopback_bind_detection() {
        assert!(is_loopback_bind("127.0.0.1"));
        assert!(is_loopback_bind("127.0.0.2"));
        assert!(is_loopback_bind("::1"));
        assert!(is_loopback_bind("localhost"));
        assert!(!is_loopback_bind("0.0.0.0"));
        assert!(!is_loopback_bind("::"));
        assert!(!is_loopback_bind("192.168.1.5"));
    }

    #[test]
    fn host_check_on_loopback_bind() {
        for ok in [
            "127.0.0.1:15721",
            "localhost:15721",
            "[::1]:15721",
            "localhost",
        ] {
            assert!(host_allowed(Some(ok), true, 15721), "{ok} should pass");
        }
        for bad in [
            "attacker.example:15721",
            "evil.example",
            "192.168.1.5:15721",
            "127.0.0.1:9999",
            "host.docker.internal:15721",
            "",
        ] {
            assert!(!host_allowed(Some(bad), true, 15721), "{bad} should fail");
        }
        assert!(!host_allowed(None, true, 15721));
    }

    #[test]
    fn host_check_on_lan_bind() {
        assert!(host_allowed(Some("192.168.1.5:15721"), false, 15721));
        assert!(host_allowed(
            Some("host.docker.internal:15721"),
            false,
            15721
        ));
        assert!(!host_allowed(Some("evil.example:15721"), false, 15721));
    }

    #[test]
    fn constant_time_eq_basics() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }
}
