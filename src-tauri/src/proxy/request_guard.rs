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
}

impl GuardRejection {
    fn status(self) -> StatusCode {
        match self {
            GuardRejection::ForeignHost | GuardRejection::CrossOrigin => StatusCode::FORBIDDEN,
            GuardRejection::SimpleContentType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            GuardRejection::TokenRequired => StatusCode::UNAUTHORIZED,
            GuardRejection::LanDisabled => StatusCode::FORBIDDEN,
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
    // Authorization 头），且其客户端可能来自 Electron 渲染进程（会携带 Origin），因此放行。
    if is_token_authenticated_path(req.uri().path()) {
        return next.run(req).await;
    }
    let listen_address = state.config.read().await.listen_address.clone();
    let peer = req.extensions().get::<PeerAddr>().map(|p| p.0);
    let peer_is_remote = peer.map(|p| !is_loopback_peer(p.ip())).unwrap_or(false);

    let mut verdict = check_request(&listen_address, req.method(), req.headers());
    // FEAT-03: every route except the liveness probe needs an access token.
    if verdict.is_ok() && !is_public_path(req.method(), req.uri().path()) {
        let presented = access_token::presented_tokens(req.headers(), req.uri().query());
        let db = state.db.clone();
        let accepted = tokio::task::spawn_blocking(move || access_token::AcceptedTokens::load(&db))
            .await
            .ok();
        verdict = match accepted {
            Some(accepted) => {
                access_token::check(&presented, peer_is_remote, &accepted).map_err(|r| match r {
                    access_token::TokenRejection::Missing => GuardRejection::TokenRequired,
                    access_token::TokenRejection::LanDisabled => GuardRejection::LanDisabled,
                })
            }
            None => Err(GuardRejection::TokenRequired),
        };
    }

    match verdict {
        Ok(()) => {
            strip_proxy_credentials(&mut req);
            next.run(req).await
        }
        Err(rejection) => {
            log::warn!(
                "[ProxyGuard] 拒绝请求 {} {}: {:?}",
                req.method(),
                req.uri().path(),
                rejection
            );
            let body = serde_json::json!({
                "error": {
                    "type": if rejection.status() == StatusCode::UNAUTHORIZED {
                        "authentication_error"
                    } else {
                        "forbidden"
                    },
                    "message": rejection.message(),
                }
            });
            (rejection.status(), axum::Json(body)).into_response()
        }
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
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    }

    #[test]
    fn cli_style_request_passes() {
        let h = headers(&[
            ("host", "127.0.0.1:15721"),
            ("content-type", "application/json"),
        ]);
        assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
        let h = headers(&[("host", "localhost:15721")]);
        assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
        let h = headers(&[("host", "[::1]:15721")]);
        assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
    }

    #[test]
    fn dns_rebinding_host_is_rejected() {
        let h = headers(&[("host", "evil.example:15721")]);
        assert_eq!(
            check_request("127.0.0.1", &Method::POST, &h),
            Err(GuardRejection::ForeignHost)
        );
    }

    #[test]
    fn lan_bind_skips_host_check() {
        let h = headers(&[("host", "192.168.1.10:15721")]);
        assert_eq!(check_request("0.0.0.0", &Method::POST, &h), Ok(()));
    }

    #[test]
    fn browser_origin_is_rejected() {
        let h = headers(&[
            ("host", "127.0.0.1:15721"),
            ("origin", "https://evil.example"),
        ]);
        assert_eq!(
            check_request("127.0.0.1", &Method::POST, &h),
            Err(GuardRejection::CrossOrigin)
        );
        let h = headers(&[("host", "127.0.0.1:15721"), ("origin", "null")]);
        assert_eq!(
            check_request("127.0.0.1", &Method::POST, &h),
            Err(GuardRejection::CrossOrigin)
        );
        let h = headers(&[
            ("host", "127.0.0.1:15721"),
            ("sec-fetch-site", "cross-site"),
        ]);
        assert_eq!(
            check_request("127.0.0.1", &Method::GET, &h),
            Err(GuardRejection::CrossOrigin)
        );
    }

    #[test]
    fn loopback_and_non_web_origins_pass() {
        let h = headers(&[
            ("host", "127.0.0.1:15721"),
            ("origin", "http://localhost:5173"),
        ]);
        assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
        let h = headers(&[
            ("host", "127.0.0.1:15721"),
            ("origin", "vscode-webview://abc"),
        ]);
        assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
    }

    #[test]
    fn simple_content_types_are_rejected_on_post() {
        for ct in [
            "text/plain",
            "text/plain;charset=UTF-8",
            "application/x-www-form-urlencoded",
            "multipart/form-data; boundary=x",
        ] {
            let h = headers(&[("host", "127.0.0.1:15721"), ("content-type", ct)]);
            assert_eq!(
                check_request("127.0.0.1", &Method::POST, &h),
                Err(GuardRejection::SimpleContentType),
                "{ct}"
            );
        }
        // GET 不受影响
        let h = headers(&[("host", "127.0.0.1:15721"), ("content-type", "text/plain")]);
        assert_eq!(check_request("127.0.0.1", &Method::GET, &h), Ok(()));
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }

    #[test]
    fn loopback_listen_detection() {
        assert!(is_loopback_listen_address("127.0.0.1"));
        assert!(is_loopback_listen_address("localhost"));
        assert!(is_loopback_listen_address("::1"));
        assert!(!is_loopback_listen_address("0.0.0.0"));
        assert!(!is_loopback_listen_address("192.168.1.2"));
    }
}
