//! Access control for the local proxy (SEC-05).
//!
//! Every proxy route injects the user's real provider credentials. When the
//! proxy listens only on loopback, the OS already restricts who can connect.
//! When it listens on a LAN address (e.g. `0.0.0.0`), requests coming from
//! another machine must present a per-install access token, otherwise anyone on
//! the network could spend the user's API credit.

use std::net::SocketAddr;

use crate::database::Database;
use crate::error::AppError;

/// Settings key that stores the per-install remote access token.
pub const REMOTE_ACCESS_TOKEN_SETTING_KEY: &str = "proxy_remote_access_token";

/// Return the remote access token, creating it on first use.
pub fn get_or_create_remote_access_token(db: &Database) -> Result<String, AppError> {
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

/// Replace the remote access token with a fresh one.
pub fn rotate_remote_access_token(db: &Database) -> Result<String, AppError> {
    let token = format!("ccs-remote-{}", uuid::Uuid::new_v4().simple());
    db.set_setting(REMOTE_ACCESS_TOKEN_SETTING_KEY, &token)?;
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

/// Collect every credential-like value a client may have sent: bearer token,
/// `x-api-key`, `x-goog-api-key`, `api-key`, or the Gemini `key` query param.
fn presented_tokens(headers: &http::HeaderMap, query: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(v) = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let v = v.trim();
        let token = v
            .strip_prefix("Bearer ")
            .or_else(|| v.strip_prefix("bearer "))
            .unwrap_or(v);
        out.push(token.trim().to_string());
    }
    for name in ["x-api-key", "x-goog-api-key", "api-key"] {
        if let Some(v) = headers.get(name).and_then(|v| v.to_str().ok()) {
            out.push(v.trim().to_string());
        }
    }
    if let Some(q) = query {
        for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
            if k == "key" {
                out.push(v.trim().to_string());
            }
        }
    }
    out
}

/// Decide whether a request may use the proxy.
///
/// - Loopback peers are always allowed (local CLIs use the takeover placeholder
///   key and are unaffected).
/// - Claude Desktop gateway routes run their own token check.
/// - Any other peer must present `expected_token`.
pub fn is_request_allowed(
    remote: SocketAddr,
    path: &str,
    headers: &http::HeaderMap,
    query: Option<&str>,
    expected_token: &str,
) -> bool {
    if remote.ip().is_loopback() {
        return true;
    }
    if let std::net::IpAddr::V6(v6) = remote.ip() {
        if v6
            .to_ipv4_mapped()
            .map(|v4| v4.is_loopback())
            .unwrap_or(false)
        {
            return true;
        }
    }
    if path.starts_with("/claude-desktop") {
        return true;
    }
    if expected_token.is_empty() {
        return false;
    }
    presented_tokens(headers, query)
        .iter()
        .any(|t| constant_time_eq(t.as_bytes(), expected_token.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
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
    fn loopback_peer_needs_no_token() {
        let h = http::HeaderMap::new();
        assert!(is_request_allowed(
            addr("127.0.0.1:5000"),
            "/v1/messages",
            &h,
            None,
            "t"
        ));
        assert!(is_request_allowed(
            addr("[::ffff:127.0.0.1]:5000"),
            "/v1/messages",
            &h,
            None,
            "t"
        ));
    }

    #[test]
    fn remote_peer_requires_token() {
        let remote = addr("192.168.1.20:5000");
        let mut h = http::HeaderMap::new();
        assert!(!is_request_allowed(
            remote,
            "/v1/messages",
            &h,
            None,
            "secret"
        ));
        h.insert("x-api-key", "wrong".parse().unwrap());
        assert!(!is_request_allowed(
            remote,
            "/v1/messages",
            &h,
            None,
            "secret"
        ));
        h.insert("x-api-key", "secret".parse().unwrap());
        assert!(is_request_allowed(
            remote,
            "/v1/messages",
            &h,
            None,
            "secret"
        ));

        let mut bearer = http::HeaderMap::new();
        bearer.insert(
            http::header::AUTHORIZATION,
            "Bearer secret".parse().unwrap(),
        );
        assert!(is_request_allowed(
            remote,
            "/responses",
            &bearer,
            None,
            "secret"
        ));

        let none = http::HeaderMap::new();
        assert!(is_request_allowed(
            remote,
            "/v1beta/models/x",
            &none,
            Some("alt=sse&key=secret"),
            "secret"
        ));
        assert!(!is_request_allowed(remote, "/v1/messages", &none, None, ""));
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
