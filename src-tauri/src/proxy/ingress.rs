//! Inbound request guards (CCS-401).
//!
//! The local proxy spends the user's upstream keys, so it must only be usable
//! by local, non-browser callers:
//!
//! * a request carrying an `Origin` header comes from a web page (CLIs never
//!   send one) and is rejected with 403;
//! * a `Host` that is not a loopback name on the listening port is rejected
//!   with 403 (DNS rebinding: `evil.example` resolving to 127.0.0.1);
//! * a POST body must be declared `application/json` (415 otherwise), so a
//!   CORS "simple" `text/plain` request can never reach a handler.
//!
//! Error bodies are shaped for the protocol of the route (Anthropic, OpenAI
//! or Gemini), see [`ClientProtocol`].

use axum::{
    extract::{Request, State},
    http::{header, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

/// Wire protocol a client speaks on a given route; decides the error shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientProtocol {
    /// Anthropic Messages (`/v1/messages`, Claude Desktop gateway).
    Anthropic,
    /// OpenAI Chat Completions / Responses (Codex, Grok Build).
    OpenAi,
    /// Google Gemini (`/v1beta/...`, `/gemini/...`).
    Gemini,
}

impl ClientProtocol {
    /// Infers the protocol from a request path.
    pub fn from_path(path: &str) -> Self {
        if path.contains("/messages") || path.starts_with("/claude-desktop/") {
            Self::Anthropic
        } else if path.starts_with("/v1beta/") || path.starts_with("/gemini/") {
            Self::Gemini
        } else {
            Self::OpenAi
        }
    }

    /// Builds an error response in this protocol's native error shape.
    ///
    /// `kind` is the Anthropic/OpenAI error type (e.g. `invalid_request_error`,
    /// `permission_error`); Gemini uses the canonical gRPC status instead.
    pub fn error_response(self, status: StatusCode, kind: &str, message: &str) -> Response {
        (status, Json(self.error_body(status, kind, message))).into_response()
    }

    pub fn error_body(self, status: StatusCode, kind: &str, message: &str) -> Value {
        match self {
            Self::Anthropic => json!({
                "type": "error",
                "error": { "type": kind, "message": message },
            }),
            Self::OpenAi => json!({
                "error": {
                    "message": message,
                    "type": kind,
                    "param": Value::Null,
                    "code": Value::Null,
                },
            }),
            Self::Gemini => json!({
                "error": {
                    "code": status.as_u16(),
                    "message": message,
                    "status": gemini_status(status),
                },
            }),
        }
    }
}

fn gemini_status(status: StatusCode) -> &'static str {
    match status.as_u16() {
        400 | 411 | 415 => "INVALID_ARGUMENT",
        401 => "UNAUTHENTICATED",
        403 => "PERMISSION_DENIED",
        404 => "NOT_FOUND",
        413 => "INVALID_ARGUMENT",
        429 => "RESOURCE_EXHAUSTED",
        500 => "INTERNAL",
        503 => "UNAVAILABLE",
        504 => "DEADLINE_EXCEEDED",
        _ => "UNKNOWN",
    }
}

/// Settings of the access guard, fixed for the lifetime of a listener.
#[derive(Debug, Clone)]
pub struct AccessPolicy {
    /// The port the proxy actually listens on.
    pub port: u16,
    /// Whether non-loopback `Host` values are accepted. Only true for a
    /// non-loopback bind with inbound keys enabled (CCS-711); until inbound
    /// keys exist a non-loopback bind is refused, so this is always false.
    pub allow_remote_hosts: bool,
}

impl AccessPolicy {
    pub fn loopback(port: u16) -> Self {
        Self {
            port,
            allow_remote_hosts: false,
        }
    }
}

/// Whether binding to `ip` is allowed without inbound keys.
pub fn is_loopback_bind(ip: std::net::IpAddr) -> bool {
    ip.is_loopback()
}

/// Whether a `Host` header names this proxy over loopback.
fn host_is_local(host: &str, port: u16) -> bool {
    let (name, host_port) = split_host_port(host);
    let port_ok = match host_port {
        Some(p) => p == port,
        // A Host without a port means the default port of the scheme.
        None => port == 80,
    };
    if !port_ok {
        return false;
    }
    let name = name.to_ascii_lowercase();
    if name == "localhost" {
        return true;
    }
    let literal = name.trim_start_matches('[').trim_end_matches(']');
    literal
        .parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// Splits `host[:port]` / `[v6][:port]`.
fn split_host_port(host: &str) -> (&str, Option<u16>) {
    if host.starts_with('[') {
        if let Some(end) = host.find(']') {
            let name = &host[..=end];
            let rest = &host[end + 1..];
            let port = rest.strip_prefix(':').and_then(|p| p.parse().ok());
            if rest.is_empty() || port.is_some() {
                return (name, port);
            }
            // Garbage after the bracket: keep it in the name so it fails.
            return (host, None);
        }
        return (host, None);
    }
    match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') => match port.parse() {
            Ok(port) => (name, Some(port)),
            Err(_) => (host, None),
        },
        _ => (host, None),
    }
}

/// Whether a `Content-Type` value is JSON (`application/json`, optionally with
/// parameters, or an `application/*+json` subtype).
fn is_json_content_type(value: &str) -> bool {
    let essence = value
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    essence == "application/json"
        || (essence.starts_with("application/") && essence.ends_with("+json"))
}

/// Routes that authenticate every request themselves (Claude Desktop gateway
/// token). Its Electron client may attach an `Origin`; a web page cannot know
/// the token and cannot send `Authorization` cross-origin without a preflight
/// this server never approves.
fn is_token_authenticated_route(path: &str) -> bool {
    path.starts_with("/claude-desktop/")
}

/// Checks one request against the policy; `Err` is the rejection response.
// The rejection is returned straight to the client; boxing it buys nothing.
#[allow(clippy::result_large_err)]
pub fn check(policy: &AccessPolicy, request: &Request) -> Result<(), Response> {
    let path = request.uri().path();
    let protocol = ClientProtocol::from_path(path);
    let headers = request.headers();

    if headers.contains_key(header::ORIGIN) && !is_token_authenticated_route(path) {
        log::warn!("[Ingress] rejected browser request (Origin header) to {path}");
        return Err(protocol.error_response(
            StatusCode::FORBIDDEN,
            "permission_error",
            "CC Switch local proxy does not accept browser (cross-origin) requests",
        ));
    }

    if !policy.allow_remote_hosts {
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .or_else(|| request.uri().authority().map(|a| a.as_str()));
        let allowed = host.map(|h| host_is_local(h, policy.port)).unwrap_or(false);
        if !allowed {
            log::warn!(
                "[Ingress] rejected request with non-local Host {:?} to {path}",
                host.unwrap_or("<missing>")
            );
            return Err(protocol.error_response(
                StatusCode::FORBIDDEN,
                "permission_error",
                "CC Switch local proxy only accepts requests addressed to localhost",
            ));
        }
    }

    if request.method() == Method::POST {
        let has_body = headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(|len| len > 0)
            // No Content-Length: chunked or unknown — assume a body.
            .unwrap_or(true);
        let is_json = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(is_json_content_type)
            .unwrap_or(false);
        if has_body && !is_json {
            return Err(protocol.error_response(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "invalid_request_error",
                "Request body must be sent with Content-Type: application/json",
            ));
        }
    }

    Ok(())
}

/// Axum middleware applying [`check`].
pub async fn middleware(
    State(policy): State<std::sync::Arc<AccessPolicy>>,
    request: Request,
    next: Next,
) -> Response {
    match check(&policy, &request) {
        Ok(()) => next.run(request).await,
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(method: Method, path: &str, headers: &[(&str, &str)]) -> Request {
        let mut builder = http::Request::builder().method(method).uri(path);
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        builder.body(axum::body::Body::empty()).unwrap()
    }

    fn status(result: Result<(), Response>) -> StatusCode {
        match result {
            Ok(()) => StatusCode::OK,
            Err(r) => r.status(),
        }
    }

    const JSON: (&str, &str) = ("content-type", "application/json");

    #[test]
    fn local_hosts_are_accepted() {
        let policy = AccessPolicy::loopback(15721);
        for host in [
            "127.0.0.1:15721",
            "localhost:15721",
            "LOCALHOST:15721",
            "[::1]:15721",
            "127.0.0.2:15721",
        ] {
            let r = req(Method::POST, "/v1/messages", &[("host", host), JSON]);
            assert_eq!(status(check(&policy, &r)), StatusCode::OK, "{host}");
        }
    }

    #[test]
    fn foreign_hosts_and_ports_are_rejected() {
        let policy = AccessPolicy::loopback(15721);
        for host in [
            "evil.example:15721",
            "127.0.0.1:8080",
            "127.0.0.1",
            "192.168.1.2:15721",
            "localhost.evil.example:15721",
            "[::1]x:15721",
        ] {
            let r = req(Method::POST, "/v1/messages", &[("host", host), JSON]);
            assert_eq!(status(check(&policy, &r)), StatusCode::FORBIDDEN, "{host}");
        }
        let r = req(Method::GET, "/health", &[]);
        assert_eq!(status(check(&policy, &r)), StatusCode::FORBIDDEN);
    }

    #[test]
    fn origin_is_rejected_except_on_token_routes() {
        let policy = AccessPolicy::loopback(80);
        let r = req(
            Method::POST,
            "/v1/messages",
            &[
                ("host", "localhost"),
                ("origin", "https://evil.example"),
                JSON,
            ],
        );
        assert_eq!(status(check(&policy, &r)), StatusCode::FORBIDDEN);
        let r = req(
            Method::POST,
            "/claude-desktop/v1/messages",
            &[("host", "localhost"), ("origin", "app://claude"), JSON],
        );
        assert_eq!(status(check(&policy, &r)), StatusCode::OK);
    }

    #[test]
    fn post_requires_json_content_type() {
        let policy = AccessPolicy::loopback(80);
        for ct in [
            "text/plain",
            "application/x-www-form-urlencoded",
            "multipart/form-data",
        ] {
            let r = req(
                Method::POST,
                "/v1/chat/completions",
                &[("host", "localhost"), ("content-type", ct)],
            );
            assert_eq!(
                status(check(&policy, &r)),
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "{ct}"
            );
        }
        // Missing content type with a body (chunked / unknown length).
        let r = req(Method::POST, "/v1/responses", &[("host", "localhost")]);
        assert_eq!(
            status(check(&policy, &r)),
            StatusCode::UNSUPPORTED_MEDIA_TYPE
        );
        // Empty body without content type is fine.
        let r = req(
            Method::POST,
            "/v1/responses",
            &[("host", "localhost"), ("content-length", "0")],
        );
        assert_eq!(status(check(&policy, &r)), StatusCode::OK);
        for ct in [
            "application/json; charset=utf-8",
            "application/vnd.api+json",
        ] {
            let r = req(
                Method::POST,
                "/v1/responses",
                &[("host", "localhost"), ("content-type", ct)],
            );
            assert_eq!(status(check(&policy, &r)), StatusCode::OK, "{ct}");
        }
        // GET needs no content type.
        let r = req(Method::GET, "/v1beta/models", &[("host", "localhost")]);
        assert_eq!(status(check(&policy, &r)), StatusCode::OK);
    }

    #[test]
    fn protocol_is_inferred_from_path() {
        assert_eq!(
            ClientProtocol::from_path("/v1/messages"),
            ClientProtocol::Anthropic
        );
        assert_eq!(
            ClientProtocol::from_path("/claude-desktop/v1/messages"),
            ClientProtocol::Anthropic
        );
        assert_eq!(
            ClientProtocol::from_path("/v1beta/models/x:generateContent"),
            ClientProtocol::Gemini
        );
        assert_eq!(
            ClientProtocol::from_path("/gemini/v1/models/x"),
            ClientProtocol::Gemini
        );
        assert_eq!(
            ClientProtocol::from_path("/v1/responses"),
            ClientProtocol::OpenAi
        );
    }

    #[test]
    fn non_loopback_binds_are_refused() {
        assert!(is_loopback_bind("127.0.0.1".parse().unwrap()));
        assert!(is_loopback_bind("::1".parse().unwrap()));
        assert!(!is_loopback_bind("0.0.0.0".parse().unwrap()));
        assert!(!is_loopback_bind("192.168.1.10".parse().unwrap()));
    }
}
