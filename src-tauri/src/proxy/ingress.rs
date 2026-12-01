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

use super::ProxyError;
use axum::{
    extract::{Request, State},
    http::{header, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use http_body_util::BodyExt;
use serde_json::{json, Value};

/// Default request body limit (200 MB), see [`max_request_body_bytes`].
pub const DEFAULT_MAX_REQUEST_BODY_BYTES: usize = 200 * 1024 * 1024;

/// The configured request body limit (`proxyMaxRequestBodyMb`, default 200 MB).
pub fn max_request_body_bytes(settings: &crate::settings::AppSettings) -> usize {
    settings
        .proxy_max_request_body_mb
        .filter(|mb| *mb > 0)
        .map(|mb| (mb as usize).saturating_mul(1024 * 1024))
        .unwrap_or(DEFAULT_MAX_REQUEST_BODY_BYTES)
}

/// Reads a request body, failing with [`ProxyError::PayloadTooLarge`] as soon
/// as more than `limit` bytes arrive (CCS-402). Never buffers more than
/// `limit` bytes, whether or not the client declared a `Content-Length`.
pub async fn read_limited_body(body: axum::body::Body, limit: usize) -> Result<Bytes, ProxyError> {
    match http_body_util::Limited::new(body, limit).collect().await {
        Ok(collected) => Ok(collected.to_bytes()),
        Err(e)
            if e.downcast_ref::<http_body_util::LengthLimitError>()
                .is_some() =>
        {
            Err(ProxyError::PayloadTooLarge(limit))
        }
        Err(e) => Err(ProxyError::BadRequest(format!(
            "Failed to read request body: {e}"
        ))),
    }
}

/// Converts an error raised while reading or decoding the client request
/// into a response in the client's own protocol.
pub fn client_error_response(protocol: ClientProtocol, error: ProxyError) -> Response {
    match &error {
        ProxyError::PayloadTooLarge(limit) => {
            let kind = match protocol {
                ClientProtocol::Anthropic => "request_too_large",
                _ => "invalid_request_error",
            };
            protocol.error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                kind,
                &format!("Request body exceeds the CC Switch local proxy limit of {limit} bytes"),
            )
        }
        ProxyError::BadRequest(message) | ProxyError::InvalidRequest(message) => {
            protocol.error_response(StatusCode::BAD_REQUEST, "invalid_request_error", message)
        }
        _ => error.into_response(),
    }
}

/// Parses a client request body as JSON; a malformed body is the client's
/// fault and must be a 400, never a retryable 500 (CCS-508).
pub fn parse_json_body(bytes: &[u8]) -> Result<Value, ProxyError> {
    serde_json::from_slice(bytes)
        .map_err(|e| ProxyError::BadRequest(format!("Request body is not valid JSON: {e}")))
}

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

    /// The protocol the CLI of an app (`claude`, `codex`, ...) speaks.
    pub fn for_app(app_type: &str) -> Self {
        match app_type {
            "claude" | "claude-desktop" => Self::Anthropic,
            "gemini" => Self::Gemini,
            _ => Self::OpenAi,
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

/// Address of the TCP peer of a request, inserted by the accept loop.
#[derive(Debug, Clone, Copy)]
pub struct PeerAddr(pub std::net::SocketAddr);

/// Whether the request came over a loopback connection. Requests without a
/// recorded peer (built in tests, not accepted from a socket) are not.
pub fn peer_is_loopback(request: &Request) -> bool {
    request
        .extensions()
        .get::<PeerAddr>()
        .is_some_and(|peer| peer.0.ip().is_loopback())
}

/// Settings of the access guard, fixed for the lifetime of a listener.
#[derive(Debug, Clone)]
pub struct AccessPolicy {
    /// The port the proxy actually listens on.
    pub port: u16,
    /// Whether non-loopback `Host` values are accepted. Only true for a
    /// non-loopback bind, which needs inbound keys (CCS-711).
    pub allow_remote_hosts: bool,
    /// Whether callers that are not local (a non-loopback peer, or a Host
    /// that is not a loopback name on our port) must present an inbound key.
    /// True exactly when `allow_remote_hosts` is.
    pub require_keys: bool,
    /// Largest accepted request body (CCS-402); a larger declared
    /// `Content-Length` is rejected before any byte is read.
    pub max_body_bytes: usize,
}

impl AccessPolicy {
    #[cfg(test)]
    pub fn loopback(port: u16, max_body_bytes: usize) -> Self {
        Self {
            port,
            allow_remote_hosts: false,
            require_keys: false,
            max_body_bytes,
        }
    }

    /// Policy for a listener bound to `ip`: a network bind accepts any Host
    /// but requires an inbound key from every non-local caller (CCS-711).
    pub fn for_bind(ip: std::net::IpAddr, port: u16, max_body_bytes: usize) -> Self {
        let remote = !is_loopback_bind(ip);
        Self {
            port,
            allow_remote_hosts: remote,
            require_keys: remote,
            max_body_bytes,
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

    let declared_len = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    if declared_len.is_some_and(|len| len > policy.max_body_bytes as u64) {
        return Err(client_error_response(
            protocol,
            ProxyError::PayloadTooLarge(policy.max_body_bytes),
        ));
    }

    if request.method() == Method::POST {
        let has_body = declared_len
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

/// Routes that never need an inbound key: the health check, and `/metrics`,
/// which answers loopback peers only.
fn is_key_exempt_route(path: &str) -> bool {
    matches!(path, "/health" | "/metrics")
}

/// Whether the caller is on this machine and addresses the proxy by a
/// loopback name (what local CLIs do, and what a LAN peer cannot fake).
fn is_local_caller(policy: &AccessPolicy, request: &Request) -> bool {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .or_else(|| request.uri().authority().map(|a| a.as_str()));
    peer_is_loopback(request) && host.is_some_and(|h| host_is_local(h, policy.port))
}

/// Inbound-key step (CCS-711): a presented `ccsk-` key must be valid and
/// within budget, and becomes the request's [`InboundIdentity`]; without a
/// key, non-local callers are rejected when the policy requires keys.
///
/// [`InboundIdentity`]: super::inbound_keys::InboundIdentity
pub async fn authenticate(policy: &AccessPolicy, request: &mut Request) -> Result<(), Response> {
    use super::inbound_keys::{self, Lookup};
    let path = request.uri().path().to_string();
    let protocol = ClientProtocol::from_path(&path);
    let unauthorized = |message: &str| {
        protocol.error_response(StatusCode::UNAUTHORIZED, "authentication_error", message)
    };

    match inbound_keys::presented_key(request.headers(), request.uri()) {
        Some(secret) => match inbound_keys::lookup(&secret) {
            Lookup::Valid(identity) => {
                if let Err(exceeded) = inbound_keys::check_budget(&identity).await {
                    log::info!(
                        "[Ingress] inbound key {} is over its {} budget",
                        identity.name,
                        exceeded.period
                    );
                    return Err(key_budget_response(protocol, &exceeded));
                }
                // The key was for us; it never travels upstream.
                request.headers_mut().remove(inbound_keys::KEY_HEADER);
                if let Some(uri) = inbound_keys::strip_key_from_query(request.uri()) {
                    *request.uri_mut() = uri;
                }
                request.extensions_mut().insert(identity);
                Ok(())
            }
            Lookup::Disabled => {
                log::warn!("[Ingress] rejected a disabled inbound key on {path}");
                Err(unauthorized("This CC Switch key is disabled"))
            }
            Lookup::Unknown => {
                log::warn!("[Ingress] rejected an unknown inbound key on {path}");
                Err(unauthorized("Invalid CC Switch key"))
            }
        },
        None if policy.require_keys
            && !is_key_exempt_route(&path)
            && !is_token_authenticated_route(&path)
            && !is_local_caller(policy, request) =>
        {
            log::warn!("[Ingress] rejected a request without an inbound key to {path}");
            Err(unauthorized(
                "CC Switch requires an API key for network callers; send it as the API key or in x-cc-switch-key",
            ))
        }
        None => Ok(()),
    }
}

/// CCS-1011: an exhausted key budget answers like an exhausted router
/// budget: 429 with `retry-after` (seconds until the period resets) and
/// `x-cc-switch-budget: key`.
pub fn key_budget_response(
    protocol: ClientProtocol,
    exceeded: &super::inbound_keys::BudgetExceeded,
) -> Response {
    let mut response = protocol.error_response(
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limit_error",
        &format!(
            "The {} budget of ${:.2} for this CC Switch key is used up",
            exceeded.period, exceeded.limit_usd
        ),
    );
    let headers = response.headers_mut();
    headers.insert(
        header::RETRY_AFTER,
        http::HeaderValue::from(exceeded.retry_after_secs),
    );
    headers.insert(
        super::routing::budget::BUDGET_HEADER,
        http::HeaderValue::from_static("key"),
    );
    response
}

/// Axum middleware applying [`check`] and [`authenticate`].
pub async fn middleware(
    State(policy): State<std::sync::Arc<AccessPolicy>>,
    mut request: Request,
    next: Next,
) -> Response {
    if let Err(response) = check(&policy, &request) {
        return response;
    }
    match authenticate(&policy, &mut request).await {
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
        let policy = AccessPolicy::loopback(15721, DEFAULT_MAX_REQUEST_BODY_BYTES);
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
        let policy = AccessPolicy::loopback(15721, DEFAULT_MAX_REQUEST_BODY_BYTES);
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
        let policy = AccessPolicy::loopback(80, DEFAULT_MAX_REQUEST_BODY_BYTES);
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
        let policy = AccessPolicy::loopback(80, DEFAULT_MAX_REQUEST_BODY_BYTES);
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
    fn oversized_content_length_is_rejected_up_front() {
        let policy = AccessPolicy::loopback(80, 1024);
        let r = req(
            Method::POST,
            "/v1/messages",
            &[("host", "localhost"), ("content-length", "1025"), JSON],
        );
        assert_eq!(status(check(&policy, &r)), StatusCode::PAYLOAD_TOO_LARGE);
        let r = req(
            Method::POST,
            "/v1/messages",
            &[("host", "localhost"), ("content-length", "1024"), JSON],
        );
        assert_eq!(status(check(&policy, &r)), StatusCode::OK);
    }

    #[tokio::test]
    async fn limited_read_stops_at_the_limit_without_buffering_the_rest() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        const CHUNK: usize = 64 * 1024;
        const LIMIT: usize = 1024 * 1024;
        let produced = Arc::new(AtomicUsize::new(0));
        let counter = produced.clone();
        // An endless chunked body: only the limit (plus one chunk) may be pulled.
        let stream = futures::stream::repeat_with(move || {
            counter.fetch_add(CHUNK, Ordering::SeqCst);
            Ok::<_, std::io::Error>(Bytes::from(vec![b'a'; CHUNK]))
        });
        let body = axum::body::Body::from_stream(stream);
        let err = read_limited_body(body, LIMIT).await.unwrap_err();
        assert!(matches!(err, ProxyError::PayloadTooLarge(LIMIT)), "{err}");
        assert!(produced.load(Ordering::SeqCst) <= LIMIT + CHUNK);

        let ok = read_limited_body(axum::body::Body::from("{}"), LIMIT)
            .await
            .unwrap();
        assert_eq!(&ok[..], b"{}");
    }

    #[test]
    fn body_limit_comes_from_settings() {
        let mut settings = crate::settings::AppSettings::default();
        assert_eq!(
            max_request_body_bytes(&settings),
            DEFAULT_MAX_REQUEST_BODY_BYTES
        );
        settings.proxy_max_request_body_mb = Some(8);
        assert_eq!(max_request_body_bytes(&settings), 8 * 1024 * 1024);
        settings.proxy_max_request_body_mb = Some(0);
        assert_eq!(
            max_request_body_bytes(&settings),
            DEFAULT_MAX_REQUEST_BODY_BYTES
        );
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
    fn peer_loopback_detection() {
        let mut r = req(Method::GET, "/metrics", &[("host", "localhost")]);
        assert!(!peer_is_loopback(&r), "no recorded peer");
        r.extensions_mut()
            .insert(PeerAddr("192.168.1.5:5000".parse().unwrap()));
        assert!(!peer_is_loopback(&r));
        r.extensions_mut()
            .insert(PeerAddr("127.0.0.1:5000".parse().unwrap()));
        assert!(peer_is_loopback(&r));
        r.extensions_mut()
            .insert(PeerAddr("[::1]:5000".parse().unwrap()));
        assert!(peer_is_loopback(&r));
    }

    fn with_peer(mut r: Request, peer: &str) -> Request {
        r.extensions_mut().insert(PeerAddr(peer.parse().unwrap()));
        r
    }

    async fn auth_status(policy: &AccessPolicy, mut r: Request) -> StatusCode {
        match authenticate(policy, &mut r).await {
            Ok(()) => StatusCode::OK,
            Err(resp) => resp.status(),
        }
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn network_binds_require_keys_from_non_local_callers() {
        let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
        super::super::inbound_keys::reload(&db);
        let policy = AccessPolicy::for_bind("0.0.0.0".parse().unwrap(), 15721, 1024);
        assert!(policy.allow_remote_hosts && policy.require_keys);
        let lan = |path: &str, host: &str| {
            with_peer(
                req(Method::POST, path, &[("host", host), JSON]),
                "192.168.1.20:40000",
            )
        };
        // A LAN caller without a key.
        assert_eq!(
            auth_status(&policy, lan("/v1/messages", "192.168.1.10:15721")).await,
            StatusCode::UNAUTHORIZED
        );
        // Even when it claims to be localhost.
        assert_eq!(
            auth_status(&policy, lan("/v1/messages", "localhost:15721")).await,
            StatusCode::UNAUTHORIZED
        );
        // A local CLI addressing the proxy by a loopback name needs none.
        let local = with_peer(
            req(
                Method::POST,
                "/v1/messages",
                &[("host", "127.0.0.1:15721"), JSON],
            ),
            "127.0.0.1:40000",
        );
        assert_eq!(auth_status(&policy, local).await, StatusCode::OK);
        // A local peer with a foreign Host (DNS rebinding) does.
        let rebound = with_peer(
            req(
                Method::POST,
                "/v1/messages",
                &[("host", "evil.example:15721"), JSON],
            ),
            "127.0.0.1:40000",
        );
        assert_eq!(
            auth_status(&policy, rebound).await,
            StatusCode::UNAUTHORIZED
        );
        // Health checks and the self-authenticating gateway are exempt.
        assert_eq!(
            auth_status(&policy, lan("/health", "192.168.1.10:15721")).await,
            StatusCode::OK
        );
        assert_eq!(
            auth_status(
                &policy,
                lan("/claude-desktop/v1/messages", "192.168.1.10:15721")
            )
            .await,
            StatusCode::OK
        );
        // An unknown `ccsk-` key is refused under any policy.
        let loopback = AccessPolicy::loopback(15721, 1024);
        let forged = req(
            Method::POST,
            "/v1/messages",
            &[
                ("host", "localhost:15721"),
                ("x-api-key", "ccsk-forged"),
                JSON,
            ],
        );
        assert_eq!(
            auth_status(&loopback, forged).await,
            StatusCode::UNAUTHORIZED
        );
        // A loopback bind never requires keys.
        let plain = req(
            Method::POST,
            "/v1/messages",
            &[("host", "localhost:15721"), JSON],
        );
        assert_eq!(auth_status(&loopback, plain).await, StatusCode::OK);
    }

    #[test]
    fn non_loopback_binds_are_refused() {
        assert!(is_loopback_bind("127.0.0.1".parse().unwrap()));
        assert!(is_loopback_bind("::1".parse().unwrap()));
        assert!(!is_loopback_bind("0.0.0.0".parse().unwrap()));
        assert!(!is_loopback_bind("192.168.1.10".parse().unwrap()));
    }
}
