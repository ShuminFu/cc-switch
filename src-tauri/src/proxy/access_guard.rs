//! 本地代理访问控制（SEC-02）
//!
//! 代理会用用户保存的 API Key 转发请求，因此必须防止两类滥用：
//!
//! 1. **局域网访问**：监听地址设为 `0.0.0.0` 等非回环地址时，同一网络的任何人都能
//!    借用户的额度调用模型。非回环来源的请求必须携带访问令牌。
//! 2. **浏览器跨站请求**：恶意网页可以向 `127.0.0.1:<port>` 发起简单请求。来自
//!    http(s) 网页源（非 localhost）的请求一律拒绝。CLI / SDK 不会发送 `Origin`。

use super::server::ProxyState;
use axum::{
    body::Body,
    extract::State,
    http::{HeaderMap, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::net::{IpAddr, SocketAddr};

/// 连接对端地址，由 accept loop 写入请求 extensions
#[derive(Clone, Copy, Debug)]
pub struct PeerAddr(pub SocketAddr);

/// settings 表中保存局域网访问令牌的键
pub const PROXY_ACCESS_TOKEN_KEY: &str = "proxy_lan_access_token";

/// 访问令牌请求头（也接受 `Authorization: Bearer` / `x-api-key` / `x-goog-api-key`）
pub const PROXY_ACCESS_TOKEN_HEADER: &str = "x-cc-switch-token";

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// `Origin` 是否为非本机的网页源（浏览器跨站请求）
pub(crate) fn is_foreign_web_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(axum::http::header::ORIGIN) else {
        return false;
    };
    let Ok(origin) = origin.to_str() else {
        return true;
    };
    let origin = origin.trim();
    if origin.eq_ignore_ascii_case("null") || origin.is_empty() {
        return false;
    }
    let Ok(parsed) = url::Url::parse(origin) else {
        return true;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        // tauri:// / app:// / file:// 等非网页源
        return false;
    }
    match parsed.host() {
        Some(url::Host::Domain(d)) => !d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(v4)) => !v4.is_loopback(),
        Some(url::Host::Ipv6(v6)) => !v6.is_loopback(),
        None => true,
    }
}

/// 常量时间比较，避免按字节提前返回泄露令牌
pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// 从请求头中提取客户端提供的令牌候选
fn presented_tokens(headers: &HeaderMap) -> Vec<String> {
    let mut out = Vec::new();
    for name in [PROXY_ACCESS_TOKEN_HEADER, "x-api-key", "x-goog-api-key"] {
        if let Some(v) = headers.get(name).and_then(|v| v.to_str().ok()) {
            out.push(v.trim().to_string());
        }
    }
    if let Some(v) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let v = v.trim();
        let token = v
            .strip_prefix("Bearer ")
            .or_else(|| v.strip_prefix("bearer "))
            .unwrap_or(v);
        out.push(token.trim().to_string());
    }
    out
}

/// 获取（必要时生成）局域网访问令牌
pub fn get_or_create_access_token(db: &crate::database::Database) -> Result<String, String> {
    if let Some(existing) = db
        .get_setting(PROXY_ACCESS_TOKEN_KEY)
        .map_err(|e| e.to_string())?
        .filter(|t| !t.trim().is_empty())
    {
        return Ok(existing);
    }
    rotate_access_token(db)
}

/// 重新生成局域网访问令牌
pub fn rotate_access_token(db: &crate::database::Database) -> Result<String, String> {
    let token = format!(
        "ccs-{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    db.set_setting(PROXY_ACCESS_TOKEN_KEY, &token)
        .map_err(|e| e.to_string())?;
    Ok(token)
}

fn reject(status: StatusCode, message: &str) -> Response {
    (
        status,
        axum::Json(serde_json::json!({
            "error": { "type": "cc_switch_access_denied", "message": message }
        })),
    )
        .into_response()
}

/// 判定结果（便于单元测试）
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AccessDecision {
    Allow,
    ForbiddenOrigin,
    TokenRequired,
}

pub(crate) fn decide(
    peer: Option<SocketAddr>,
    headers: &HeaderMap,
    path: &str,
    expected_token: Option<&str>,
) -> AccessDecision {
    // Claude Desktop 网关路由有独立的网关令牌校验，且其客户端可能带网页 Origin
    let is_claude_desktop_gateway = path.starts_with("/claude-desktop/");
    if !is_claude_desktop_gateway && is_foreign_web_origin(headers) {
        return AccessDecision::ForbiddenOrigin;
    }
    let from_loopback = peer.map(|p| is_loopback(p.ip())).unwrap_or(true);
    if from_loopback || path == "/health" {
        return AccessDecision::Allow;
    }
    let Some(expected) = expected_token.filter(|t| !t.is_empty()) else {
        return AccessDecision::TokenRequired;
    };
    if presented_tokens(headers)
        .iter()
        .any(|t| constant_time_eq(t.as_bytes(), expected.as_bytes()))
    {
        AccessDecision::Allow
    } else {
        AccessDecision::TokenRequired
    }
}

/// axum 中间件
pub async fn access_guard(
    State(state): State<ProxyState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let peer = req.extensions().get::<PeerAddr>().map(|p| p.0);
    let from_loopback = peer.map(|p| is_loopback(p.ip())).unwrap_or(true);
    let expected = if from_loopback {
        None
    } else {
        state.db.get_setting(PROXY_ACCESS_TOKEN_KEY).ok().flatten()
    };
    match decide(peer, req.headers(), req.uri().path(), expected.as_deref()) {
        AccessDecision::Allow => next.run(req).await,
        AccessDecision::ForbiddenOrigin => {
            log::warn!(
                "[ProxyGuard] 拒绝来自网页源的跨站请求: {:?}",
                req.headers().get("origin")
            );
            reject(
                StatusCode::FORBIDDEN,
                "Cross-origin browser requests are not allowed",
            )
        }
        AccessDecision::TokenRequired => {
            log::warn!("[ProxyGuard] 拒绝未授权的非本机请求: peer={peer:?}");
            reject(
                StatusCode::UNAUTHORIZED,
                "CC Switch proxy: requests from other machines require the access token \
                 (header x-cc-switch-token, or Authorization: Bearer <token>)",
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn peer(s: &str) -> Option<SocketAddr> {
        Some(s.parse().unwrap())
    }

    #[test]
    fn loopback_without_origin_is_allowed() {
        let h = HeaderMap::new();
        assert_eq!(
            decide(peer("127.0.0.1:5000"), &h, "/v1/messages", None),
            AccessDecision::Allow
        );
        assert_eq!(
            decide(peer("[::1]:5000"), &h, "/v1/messages", None),
            AccessDecision::Allow
        );
    }

    #[test]
    fn foreign_web_origin_is_rejected_even_on_loopback() {
        let mut h = HeaderMap::new();
        h.insert("origin", HeaderValue::from_static("https://evil.example"));
        assert_eq!(
            decide(peer("127.0.0.1:5000"), &h, "/v1/messages", None),
            AccessDecision::ForbiddenOrigin
        );
        h.insert("origin", HeaderValue::from_static("http://localhost:1420"));
        assert_eq!(
            decide(peer("127.0.0.1:5000"), &h, "/v1/messages", None),
            AccessDecision::Allow
        );
        h.insert("origin", HeaderValue::from_static("https://claude.ai"));
        assert_eq!(
            decide(
                peer("127.0.0.1:5000"),
                &h,
                "/claude-desktop/v1/messages",
                None
            ),
            AccessDecision::Allow
        );
        h.insert("origin", HeaderValue::from_static("tauri://localhost"));
        assert_eq!(
            decide(peer("127.0.0.1:5000"), &h, "/v1/messages", None),
            AccessDecision::Allow
        );
    }

    #[test]
    fn lan_peer_requires_matching_token() {
        let mut h = HeaderMap::new();
        let lan = peer("192.168.1.20:5000");
        assert_eq!(
            decide(lan, &h, "/v1/messages", None),
            AccessDecision::TokenRequired
        );
        assert_eq!(
            decide(lan, &h, "/v1/messages", Some("tok")),
            AccessDecision::TokenRequired
        );
        assert_eq!(
            decide(lan, &h, "/health", Some("tok")),
            AccessDecision::Allow
        );
        h.insert("authorization", HeaderValue::from_static("Bearer wrong"));
        assert_eq!(
            decide(lan, &h, "/v1/messages", Some("tok")),
            AccessDecision::TokenRequired
        );
        h.insert("x-cc-switch-token", HeaderValue::from_static("tok"));
        assert_eq!(
            decide(lan, &h, "/v1/messages", Some("tok")),
            AccessDecision::Allow
        );
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
