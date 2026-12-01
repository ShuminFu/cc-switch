//! 本地代理请求守卫（SEC-03）
//!
//! 本地代理会为请求注入用户真实的上游密钥，因此必须防止：
//! - 浏览器网页通过 CSRF「简单请求」（`text/plain` / 表单 POST，无需 CORS 预检）调用代理；
//! - DNS rebinding：攻击者域名解析到 127.0.0.1 后，浏览器携带攻击者 `Host` 访问代理；
//! - 跨站 fetch（携带 `Origin` / `Sec-Fetch-Site: cross-site`）。
//!
//! CLI / SDK 客户端不会发送 `Origin`，`Host` 也总是回环地址，因此不受影响。

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, Method, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};

use super::access_token;
use super::server::ProxyState;

/// 客户端 TCP 对端地址（由 accept loop 写入请求 extensions）
#[derive(Debug, Clone, Copy)]
pub struct PeerAddr(pub std::net::SocketAddr);

/// 对端是否为本机（含 IPv4-mapped IPv6 回环）
pub fn is_loopback_peer(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| v4.is_loopback())
                    .unwrap_or(false)
        }
    }
}

/// 守卫拒绝原因
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardRejection {
    /// Host 头不是回环地址（DNS rebinding 防护）
    ForeignHost,
    /// 来自浏览器网页的跨站请求
    CrossOrigin,
    /// CORS 简单请求的 Content-Type（CSRF 防护）
    SimpleContentType,
    /// FEAT-03: no valid proxy access token presented
    TokenRequired,
    /// FEAT-03: request from another device while LAN clients are disabled
    LanDisabled,
    /// SEC-09: another device presented too many bad tokens; it backs off
    Throttled,
    /// SEC-09: another device used plain HTTP while the HTTPS listener runs
    TlsRequired,
    /// SEC-09: body larger than the limit for other devices
    PayloadTooLarge,
}

impl GuardRejection {
    fn status(self) -> StatusCode {
        match self {
            GuardRejection::ForeignHost | GuardRejection::CrossOrigin => StatusCode::FORBIDDEN,
            GuardRejection::SimpleContentType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            GuardRejection::TokenRequired => StatusCode::UNAUTHORIZED,
            GuardRejection::LanDisabled => StatusCode::FORBIDDEN,
            GuardRejection::Throttled => StatusCode::TOO_MANY_REQUESTS,
            GuardRejection::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            GuardRejection::TlsRequired => StatusCode::FORBIDDEN,
        }
    }

    fn message(self) -> &'static str {
        match self {
            GuardRejection::ForeignHost => {
                "cc-switch proxy: request rejected, Host header is not a loopback address"
            }
            GuardRejection::CrossOrigin => {
                "cc-switch proxy: cross-origin browser requests are not allowed"
            }
            GuardRejection::SimpleContentType => {
                "cc-switch proxy: unsupported Content-Type, use application/json"
            }
            GuardRejection::TokenRequired => {
                "cc-switch proxy: missing or invalid access token. Send the token shown in CC Switch's proxy settings as the API key, an Authorization: Bearer header, or the x-cc-switch-token header"
            }
            GuardRejection::LanDisabled => {
                "cc-switch proxy: requests from other devices are disabled; enable \"Allow other devices\" in CC Switch's proxy settings"
            }
            GuardRejection::Throttled => {
                "cc-switch proxy: too many requests with an invalid access token from this device; retry later"
            }
            GuardRejection::PayloadTooLarge => {
                "cc-switch proxy: request body too large for a request from another device"
            }
            GuardRejection::TlsRequired => {
                "cc-switch proxy: requests from other devices must use the HTTPS port shown in CC Switch's proxy settings"
            }
        }
    }
}

/// 判断监听地址是否为回环地址
pub fn is_loopback_listen_address(addr: &str) -> bool {
    let a = addr.trim().trim_start_matches('[').trim_end_matches(']');
    a.eq_ignore_ascii_case("localhost")
        || a == "::1"
        || a.parse::<std::net::Ipv4Addr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// 从 `Host` / URL authority 中取出主机名（去掉端口与 IPv6 方括号）
fn host_without_port(host: &str) -> &str {
    let host = host.trim();
    if let Some(rest) = host.strip_prefix('[') {
        // [::1]:15721
        return rest.split(']').next().unwrap_or(rest);
    }
    match host.rsplit_once(':') {
        // 仅当冒号后是端口时才截断（避免把裸 IPv6 截断）
        Some((h, port)) if !h.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host,
    }
}

fn is_loopback_host_name(host: &str) -> bool {
    let h = host_without_port(host);
    h.eq_ignore_ascii_case("localhost")
        || h.to_ascii_lowercase().ends_with(".localhost")
        || h == "::1"
        || h.parse::<std::net::Ipv4Addr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// Origin 是否为本机来源（本地开发工具 / 本地 Web UI）
fn is_loopback_origin(origin: &str) -> bool {
    match url::Url::parse(origin) {
        Ok(u) => u.host_str().map(is_loopback_host_name).unwrap_or(false),
        Err(_) => false,
    }
}

/// 纯函数形式的请求检查，便于单元测试
pub fn check_request(
    listen_address: &str,
    method: &Method,
    headers: &HeaderMap,
) -> Result<(), GuardRejection> {
    let loopback_bind = is_loopback_listen_address(listen_address);

    // 1. Host 校验（仅回环监听时；显式开放到局域网时由用户自行承担）
    if loopback_bind {
        if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
            if !is_loopback_host_name(host) {
                return Err(GuardRejection::ForeignHost);
            }
        }
    }

    // 2. 浏览器跨站请求
    if let Some(site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        if site.eq_ignore_ascii_case("cross-site") {
            return Err(GuardRejection::CrossOrigin);
        }
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let origin = origin.trim();
        let is_web_origin = origin.starts_with("http://") || origin.starts_with("https://");
        if (is_web_origin && !is_loopback_origin(origin)) || origin.eq_ignore_ascii_case("null") {
            return Err(GuardRejection::CrossOrigin);
        }
    }

    // 3. CSRF：拒绝 CORS 简单请求的 Content-Type（浏览器无需预检即可发送）
    if method != Method::GET && method != Method::HEAD && method != Method::OPTIONS {
        if let Some(ct) = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
        {
            let ct = ct.to_ascii_lowercase();
            let essence = ct.split(';').next().unwrap_or("").trim();
            if matches!(
                essence,
                "text/plain" | "application/x-www-form-urlencoded" | "multipart/form-data"
            ) {
                return Err(GuardRejection::SimpleContentType);
            }
        }
    }

    Ok(())
}

/// axum 中间件
pub async fn guard(
    State(state): State<ProxyState>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    // Claude Desktop gateway 路由自带 Bearer token 校验（浏览器无法在无预检的情况下附带
    // Authorization 头），且其客户端可能来自 Electron 渲染进程（会携带 Origin），因此跳过
    // 浏览器来源检查与 FEAT-03 token 检查。SEC-09 的远端规则（必须走 HTTPS、错误 token
    // 退避、请求体上限）对它们同样适用。
    let desktop_gateway = is_token_authenticated_path(req.uri().path());
    let peer = req.extensions().get::<PeerAddr>().map(|p| p.0);
    let remote_peer = peer.map(|p| p.ip()).filter(|ip| !is_loopback_peer(*ip));
    let peer_is_remote = remote_peer.is_some();
    let now = std::time::Instant::now();

    let mut verdict = if desktop_gateway {
        Ok(())
    } else {
        let listen_address = state.config.read().await.listen_address.clone();
        check_request(&listen_address, req.method(), req.headers())
    };
    // SEC-09: while the HTTPS listener runs, other devices must use it.
    if verdict.is_ok()
        && peer_is_remote
        && state
            .lan_tls_port
            .load(std::sync::atomic::Ordering::Acquire)
            != 0
        && req.extensions().get::<super::server::ViaTls>().is_none()
    {
        verdict = Err(GuardRejection::TlsRequired);
    }
    // SEC-09: a remote peer that keeps presenting bad tokens backs off.
    if verdict.is_ok() {
        if let Some(ip) = remote_peer {
            if state.guard.is_throttled(ip, now) {
                verdict = Err(GuardRejection::Throttled);
            }
        }
    }
    // SEC-09: smaller body limit for other devices.
    if verdict.is_ok()
        && peer_is_remote
        && declared_body_len(req.headers()) > REMOTE_BODY_LIMIT as u64
    {
        verdict = Err(GuardRejection::PayloadTooLarge);
    }
    // SEC-09: the Desktop gateway checks its own token in the handler; a
    // remote peer's bad gateway token counts towards its backoff here.
    if verdict.is_ok() && desktop_gateway {
        if let Some(ip) = remote_peer {
            // Other devices only while "Allow other devices" is on.
            let lan_enabled = state
                .guard
                .accepted_tokens(&state.db)
                .await
                .is_some_and(|accepted| accepted.lan_enabled);
            if !lan_enabled {
                verdict = Err(GuardRejection::LanDisabled);
            } else {
                match super::handlers::validate_claude_desktop_gateway_auth(&state, req.headers()) {
                    Ok(()) => state.guard.record_success(ip),
                    Err(_) => state.guard.record_failure(ip, now),
                }
            }
        }
    }
    // FEAT-03: every route except the liveness probe needs an access token.
    if verdict.is_ok() && !desktop_gateway && !is_public_path(req.method(), req.uri().path()) {
        let presented = access_token::presented_tokens(req.headers(), req.uri().query());
        verdict = match state.guard.accepted_tokens(&state.db).await {
            Some(accepted) => match access_token::check(&presented, peer_is_remote, &accepted) {
                Ok(()) => Ok(()),
                Err(access_token::TokenRejection::Missing) => Err(GuardRejection::TokenRequired),
                Err(access_token::TokenRejection::LanDisabled) => Err(GuardRejection::LanDisabled),
            },
            None => Err(GuardRejection::TokenRequired),
        };
        if let Some(ip) = remote_peer {
            match verdict {
                Ok(()) => {
                    state.guard.record_success(ip);
                    access_token::record_client_use(&presented, ip);
                }
                Err(GuardRejection::TokenRequired) => state.guard.record_failure(ip, now),
                Err(_) => {}
            }
        }
    }

    match verdict {
        Ok(()) => {
            if !desktop_gateway {
                strip_proxy_credentials(&mut req);
            }
            if peer_is_remote {
                let (parts, body) = req.into_parts();
                let body = Body::new(http_body_util::Limited::new(body, REMOTE_BODY_LIMIT));
                req = Request::from_parts(parts, body);
            }
            next.run(req).await
        }
        Err(rejection) => {
            // SEC-09: rejections are logged at most once per window.
            if state.guard.should_log(now) {
                log::warn!(
                    "[ProxyGuard] 拒绝请求 {} {} from {:?}: {:?} (further rejections within {}s are not logged)",
                    req.method(),
                    req.uri().path(),
                    peer.map(|p| p.ip()),
                    rejection,
                    FAILURE_WINDOW.as_secs()
                );
            }
            let body = serde_json::json!({
                "error": {
                    "type": match rejection.status() {
                        StatusCode::UNAUTHORIZED => "authentication_error",
                        StatusCode::TOO_MANY_REQUESTS => "rate_limit_error",
                        StatusCode::PAYLOAD_TOO_LARGE => "request_too_large",
                        _ => "forbidden",
                    },
                    "message": rejection.message(),
                }
            });
            (rejection.status(), axum::Json(body)).into_response()
        }
    }
}

fn declared_body_len(headers: &HeaderMap) -> u64 {
    headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0)
}

// ─── SEC-09: LAN mode hardening ─────────────────────────────────────

/// Largest request body accepted from another device (local clients keep the
/// server-wide limit).
pub const REMOTE_BODY_LIMIT: usize = 32 * 1024 * 1024;
/// Failed token attempts from one remote peer before it is throttled.
pub(crate) const FAILURES_BEFORE_BACKOFF: u32 = 5;
/// Window for counting failures and rate-limiting the warning log.
pub(crate) const FAILURE_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);
/// Longest backoff a peer can be given.
const MAX_BACKOFF: std::time::Duration = std::time::Duration::from_secs(300);
/// Most peers whose failures are tracked; beyond it expired entries, then the
/// oldest ones, are evicted (a flood of addresses cannot grow the map).
pub(crate) const MAX_TRACKED_PEERS: usize = 4096;

/// The key failures are counted under: the IPv4 address, or the /64 network
/// of an IPv6 address (one host can pick any address of its /64).
pub(crate) fn peer_key(ip: std::net::IpAddr) -> std::net::IpAddr {
    match ip {
        std::net::IpAddr::V4(_) => ip,
        std::net::IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => std::net::IpAddr::V4(v4),
            None => std::net::IpAddr::V6(std::net::Ipv6Addr::from(
                u128::from(v6) & !((1u128 << 64) - 1),
            )),
        },
    }
}

#[derive(Debug)]
struct PeerFailures {
    window_start: std::time::Instant,
    count: u32,
    blocked_until: Option<std::time::Instant>,
}

impl PeerFailures {
    /// Neither backing off nor inside its counting window any more.
    fn expired(&self, now: std::time::Instant) -> bool {
        now.duration_since(self.window_start) > FAILURE_WINDOW
            && self.blocked_until.is_none_or(|until| now >= until)
    }
}

/// Most LAN TLS handshakes in progress at once (SEC-09).
pub(crate) const MAX_TLS_HANDSHAKES: usize = 32;

/// SEC-09: slots for TLS handshakes in progress on the LAN listener.
pub(crate) struct HandshakeSlots(std::sync::Arc<tokio::sync::Semaphore>);

impl Default for HandshakeSlots {
    fn default() -> Self {
        Self(std::sync::Arc::new(tokio::sync::Semaphore::new(
            MAX_TLS_HANDSHAKES,
        )))
    }
}

/// Per-server guard state: the accepted-token cache and per-peer failures.
#[derive(Default)]
pub struct GuardState {
    /// SEC-09: caps concurrent TLS handshakes on the LAN listener.
    tls_handshakes: HandshakeSlots,
    /// Accepted tokens and the database routing generation they were read
    /// at (settings writes bump it, so changes apply without a restart).
    tokens: std::sync::Mutex<Option<(u64, std::sync::Arc<access_token::AcceptedTokens>)>>,
    failures: std::sync::Mutex<std::collections::HashMap<std::net::IpAddr, PeerFailures>>,
    /// Start of the current warning window and whether it already logged.
    log_window: std::sync::Mutex<Option<std::time::Instant>>,
    /// Rejections logged (test hook).
    logged: std::sync::atomic::AtomicU64,
    /// Accepted-token loads from the database (test hook).
    token_loads: std::sync::atomic::AtomicU64,
}

impl GuardState {
    /// Accepted tokens, re-read only when the database changed.
    async fn accepted_tokens(
        &self,
        db: &std::sync::Arc<crate::database::Database>,
    ) -> Option<std::sync::Arc<access_token::AcceptedTokens>> {
        let generation = db.routing_generation();
        if let Some((cached_at, tokens)) = self
            .tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            if *cached_at == generation {
                return Some(tokens.clone());
            }
        }
        let loaded = db
            .run_blocking(|db| Ok(access_token::AcceptedTokens::load(db)))
            .await
            .ok()?;
        self.token_loads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let loaded = std::sync::Arc::new(loaded);
        // `load` may itself have written (first install token): key the cache
        // by the generation after the load so it is not re-read next time.
        *self.tokens.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((db.routing_generation(), loaded.clone()));
        Some(loaded)
    }

    /// Whether `peer` is currently backing off.
    fn is_throttled(&self, peer: std::net::IpAddr, now: std::time::Instant) -> bool {
        self.failures
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&peer_key(peer))
            .and_then(|f| f.blocked_until)
            .is_some_and(|until| now < until)
    }

    /// Count a failed token attempt; after [`FAILURES_BEFORE_BACKOFF`] in one
    /// window the peer backs off for 1 s, 2 s, 4 s … (at most 5 min).
    fn record_failure(&self, peer: std::net::IpAddr, now: std::time::Instant) {
        let mut failures = self.failures.lock().unwrap_or_else(|p| p.into_inner());
        let peer = peer_key(peer);
        if !failures.contains_key(&peer) && failures.len() >= MAX_TRACKED_PEERS {
            failures.retain(|_, f| !f.expired(now));
            if failures.len() >= MAX_TRACKED_PEERS {
                // Still full of live entries: drop the oldest one that is
                // not backing off (a flood of new addresses must not lift
                // a throttled peer's backoff), else the oldest.
                if let Some(oldest) = failures
                    .iter()
                    .min_by_key(|(_, f)| (f.blocked_until.is_some_and(|u| now < u), f.window_start))
                    .map(|(ip, _)| *ip)
                {
                    failures.remove(&oldest);
                }
            }
        }
        let entry = failures.entry(peer).or_insert(PeerFailures {
            window_start: now,
            count: 0,
            blocked_until: None,
        });
        if entry.expired(now) {
            entry.window_start = now;
            entry.count = 0;
        }
        entry.count = entry.count.saturating_add(1);
        if entry.count >= FAILURES_BEFORE_BACKOFF {
            let exponent = (entry.count - FAILURES_BEFORE_BACKOFF).min(16);
            let backoff = std::time::Duration::from_secs(1u64 << exponent).min(MAX_BACKOFF);
            entry.blocked_until = Some(now + backoff);
        }
    }

    fn record_success(&self, peer: std::net::IpAddr) {
        self.failures
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&peer_key(peer));
    }

    #[cfg(test)]
    pub(crate) fn tracked_peers(&self) -> usize {
        self.failures
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .len()
    }

    /// A slot for one TLS handshake, or `None` when [`MAX_TLS_HANDSHAKES`]
    /// are already in progress; the slot is freed when dropped.
    pub(crate) fn try_tls_handshake_slot(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        self.tls_handshakes.0.clone().try_acquire_owned().ok()
    }

    /// Whether a rejection may be logged now (at most once per window).
    fn should_log(&self, now: std::time::Instant) -> bool {
        let mut window = self.log_window.lock().unwrap_or_else(|p| p.into_inner());
        match *window {
            Some(start) if now.duration_since(start) < FAILURE_WINDOW => false,
            _ => {
                *window = Some(now);
                self.logged
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                true
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn logged_rejections(&self) -> u64 {
        self.logged.load(std::sync::atomic::Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn token_loads(&self) -> u64 {
        self.token_loads.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Routes reachable without a token: the liveness probe only.
pub fn is_public_path(method: &Method, path: &str) -> bool {
    method == Method::GET && path == "/health"
}

/// Remove CC Switch's own token from places the forwarder would otherwise pass
/// upstream verbatim (the dedicated header and a Gemini `key=` query value).
/// Credential headers are replaced by the forwarder with the provider's key.
fn strip_proxy_credentials(req: &mut Request<Body>) {
    req.headers_mut().remove(access_token::TOKEN_HEADER);
    let Some(query) = req.uri().query() else {
        return;
    };
    if !query.contains("key=") {
        return;
    }
    let kept: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
        .filter(|(k, v)| !(k == "key" && access_token::is_proxy_token(v)))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let new_query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(kept)
        .finish();
    let path = req.uri().path().to_string();
    let path_and_query = if new_query.is_empty() {
        path
    } else {
        format!("{path}?{new_query}")
    };
    let mut parts = req.uri().clone().into_parts();
    if let Ok(pq) = path_and_query.parse() {
        parts.path_and_query = Some(pq);
        if let Ok(uri) = axum::http::Uri::from_parts(parts) {
            *req.uri_mut() = uri;
        }
    }
}

/// 已有独立 token 鉴权的路由
pub fn is_token_authenticated_path(path: &str) -> bool {
    path.starts_with("/claude-desktop/")
}

/// 常量时间字节比较（用于 token 校验，避免计时侧信道）
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests;
