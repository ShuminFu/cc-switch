//! Remote `configUrl` fetching for deep links (FEAT-04).
//!
//! Deep links come from untrusted web pages, so fetching a remote config must
//! not let a link probe the user's local network (SSRF) or download huge
//! payloads. Rules:
//! - HTTPS only, no redirects
//! - every resolved address must be a public unicast IP; the connection is
//!   pinned to the checked address to defeat DNS-rebinding TOCTOU
//! - 10s timeout, 256 KiB size cap, text-like content types only

use crate::error::AppError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

pub const MAX_REMOTE_CONFIG_BYTES: usize = 256 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

fn err(zh: impl Into<String>, en: impl Into<String>) -> AppError {
    AppError::localized("deeplink.remote_config", zh.into(), en.into())
}

/// Is this a globally routable unicast address?
pub fn is_public_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ipv4(&v4);
            }
            let seg0 = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg0 & 0xfe00) == 0xfc00 // unique local fc00::/7
                || (seg0 & 0xffc0) == 0xfe80 // link local fe80::/10
                || (seg0 == 0x2001 && v6.segments()[1] == 0x0db8) // documentation
                || *v6 == Ipv6Addr::UNSPECIFIED)
        }
    }
}

fn is_public_ipv4(v4: &Ipv4Addr) -> bool {
    let o = v4.octets();
    !(v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT 100.64/10
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24
        || (o[0] == 198 && (18..=19).contains(&o[1])) // benchmarking
        || o[0] >= 240)
}

/// Validate the URL shape before any network access.
pub fn validate_remote_config_url(raw: &str) -> Result<url::Url, AppError> {
    let url = url::Url::parse(raw.trim()).map_err(|e| {
        err(
            format!("配置 URL 无效: {e}"),
            format!("Invalid config URL: {e}"),
        )
    })?;
    if url.scheme() != "https" {
        return Err(err(
            "远程配置 URL 必须使用 HTTPS",
            "Remote config URL must use HTTPS",
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(err(
            "远程配置 URL 不能包含账号密码",
            "Remote config URL must not contain credentials",
        ));
    }
    match url.host() {
        Some(url::Host::Domain(d))
            if d.eq_ignore_ascii_case("localhost") || d.ends_with(".localhost") =>
        {
            Err(err("不允许访问本机地址", "Local addresses are not allowed"))
        }
        Some(url::Host::Ipv4(ip)) if !is_public_ipv4(&ip) => Err(err(
            "不允许访问内网 / 本机地址",
            "Private or local addresses are not allowed",
        )),
        Some(url::Host::Ipv6(ip)) if !is_public_ip(&IpAddr::V6(ip)) => Err(err(
            "不允许访问内网 / 本机地址",
            "Private or local addresses are not allowed",
        )),
        None => Err(err("配置 URL 缺少主机名", "Config URL has no host")),
        _ => Ok(url),
    }
}

/// Fetch the remote config text.
pub async fn fetch_remote_config(raw_url: &str) -> Result<String, AppError> {
    let url = validate_remote_config_url(raw_url)?;
    let host = url.host_str().unwrap_or_default().to_string();
    let port = url.port_or_known_default().unwrap_or(443);

    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| {
            err(
                format!("解析主机失败: {e}"),
                format!("Failed to resolve host: {e}"),
            )
        })?
        .collect();
    if addrs.is_empty() {
        return Err(err("解析主机失败", "Failed to resolve host"));
    }
    if let Some(bad) = addrs.iter().find(|a| !is_public_ip(&a.ip())) {
        return Err(err(
            format!("主机解析到内网 / 本机地址 {}，已拒绝", bad.ip()),
            format!(
                "Host resolves to a private or local address ({}); refused",
                bad.ip()
            ),
        ));
    }

    // Pin the connection to the validated address (no second DNS lookup).
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(FETCH_TIMEOUT)
        .resolve(&host, addrs[0])
        .no_proxy()
        .build()
        .map_err(|e| {
            err(
                format!("创建 HTTP 客户端失败: {e}"),
                format!("Failed to build HTTP client: {e}"),
            )
        })?;

    let mut response = client
        .get(url.clone())
        .header(
            reqwest::header::ACCEPT,
            "application/json, application/toml, text/plain",
        )
        .send()
        .await
        .map_err(|e| {
            err(
                format!("下载远程配置失败: {e}"),
                format!("Failed to download remote config: {e}"),
            )
        })?;

    if response.status().is_redirection() {
        return Err(err(
            "远程配置 URL 不允许重定向",
            "Redirects are not allowed for remote config URLs",
        ));
    }
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err(err(
            format!("下载远程配置失败: HTTP {status}"),
            format!("Failed to download remote config: HTTP {status}"),
        ));
    }
    if let Some(ct) = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        let ct = ct.to_ascii_lowercase();
        let ok = ct.contains("json")
            || ct.contains("toml")
            || ct.starts_with("text/plain")
            || ct.starts_with("application/octet-stream");
        if !ok {
            return Err(err(
                format!("不支持的远程配置类型: {ct}"),
                format!("Unsupported remote config content type: {ct}"),
            ));
        }
    }
    if let Some(len) = response.content_length() {
        if len as usize > MAX_REMOTE_CONFIG_BYTES {
            return Err(too_large());
        }
    }

    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| {
        err(
            format!("读取远程配置失败: {e}"),
            format!("Failed to read remote config: {e}"),
        )
    })? {
        if buf.len() + chunk.len() > MAX_REMOTE_CONFIG_BYTES {
            return Err(too_large());
        }
        buf.extend_from_slice(&chunk);
    }
    String::from_utf8(buf).map_err(|_| {
        err(
            "远程配置不是有效的 UTF-8 文本",
            "Remote config is not valid UTF-8 text",
        )
    })
}

fn too_large() -> AppError {
    err(
        format!("远程配置超过 {} KB 上限", MAX_REMOTE_CONFIG_BYTES / 1024),
        format!(
            "Remote config exceeds the {} KB limit",
            MAX_REMOTE_CONFIG_BYTES / 1024
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_https_and_local_targets() {
        assert!(validate_remote_config_url("http://example.com/c.json").is_err());
        assert!(validate_remote_config_url("https://localhost/c.json").is_err());
        assert!(validate_remote_config_url("https://127.0.0.1/c.json").is_err());
        assert!(validate_remote_config_url("https://10.0.0.5/c.json").is_err());
        assert!(validate_remote_config_url("https://192.168.1.1/c.json").is_err());
        assert!(validate_remote_config_url("https://169.254.169.254/latest").is_err());
        assert!(validate_remote_config_url("https://[::1]/c.json").is_err());
        assert!(validate_remote_config_url("https://[fd00::1]/c.json").is_err());
        assert!(validate_remote_config_url("https://user:pw@example.com/c.json").is_err());
        assert!(validate_remote_config_url("file:///etc/passwd").is_err());
        assert!(validate_remote_config_url("https://example.com/c.json").is_ok());
    }

    #[test]
    fn public_ip_classification() {
        assert!(is_public_ip(&"8.8.8.8".parse().unwrap()));
        assert!(!is_public_ip(&"100.64.0.1".parse().unwrap()));
        assert!(!is_public_ip(&"::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip(&"fe80::1".parse().unwrap()));
        assert!(is_public_ip(&"2606:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn fetch_refuses_hosts_resolving_to_loopback() {
        // localhost.<anything> handled by validate; use an IP literal path instead
        let e = fetch_remote_config("https://127.0.0.1:1/x")
            .await
            .unwrap_err();
        assert!(
            e.to_string().to_lowercase().contains("not allowed")
                || e.to_string().contains("不允许")
        );
    }
}
