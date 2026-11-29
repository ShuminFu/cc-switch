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

use super::server::ProxyState;

/// 守卫拒绝原因
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardRejection {
    /// Host 头不是回环地址（DNS rebinding 防护）
    ForeignHost,
    /// 来自浏览器网页的跨站请求
    CrossOrigin,
    /// CORS 简单请求的 Content-Type（CSRF 防护）
    SimpleContentType,
}

impl GuardRejection {
    fn status(self) -> StatusCode {
        match self {
            GuardRejection::ForeignHost | GuardRejection::CrossOrigin => StatusCode::FORBIDDEN,
            GuardRejection::SimpleContentType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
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
pub async fn guard(State(state): State<ProxyState>, req: Request<Body>, next: Next) -> Response {
    // Claude Desktop gateway 路由自带 Bearer token 校验（浏览器无法在无预检的情况下附带
    // Authorization 头），且其客户端可能来自 Electron 渲染进程（会携带 Origin），因此放行。
    if is_token_authenticated_path(req.uri().path()) {
        return next.run(req).await;
    }
    let listen_address = state.config.read().await.listen_address.clone();
    match check_request(&listen_address, req.method(), req.headers()) {
        Ok(()) => next.run(req).await,
        Err(rejection) => {
            log::warn!(
                "[ProxyGuard] 拒绝请求 {} {}: {:?}",
                req.method(),
                req.uri().path(),
                rejection
            );
            let body = serde_json::json!({
                "error": {
                    "type": "forbidden",
                    "message": rejection.message(),
                }
            });
            (rejection.status(), axum::Json(body)).into_response()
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
