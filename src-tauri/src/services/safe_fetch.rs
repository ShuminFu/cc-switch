//! SSRF-guarded fetch of untrusted, user-supplied URLs (FEAT-05).
//!
//! Used for the deep-link `config_url`: a link anyone can craft must not make the
//! app talk to the user's LAN, the loopback interface or cloud metadata
//! endpoints. Rules:
//!
//! - `https` only, no credentials in the URL;
//! - the host is resolved once, and **every** resolved address must be public
//!   (private, loopback, link-local, CGNAT, multicast, documentation, reserved
//!   and IPv4-mapped / NAT64 forms of those are rejected);
//! - the connection is pinned to the checked address (no second DNS lookup, so
//!   DNS rebinding cannot swap in a private address), bypasses any configured
//!   proxy (which would otherwise resolve the name itself), and does not follow
//!   redirects;
//! - the body is capped (`max_bytes`) while streaming, and the whole request has
//!   a timeout.
//!
//! SEC-06 (`open_external`) only validates URL schemes for the OS opener and has
//! no network guard, so this is a separate helper.

use crate::error::AppError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use url::{Host, Url};

/// Limits for [`fetch_public_https`].
#[derive(Debug, Clone, Copy)]
pub struct FetchLimits {
    pub max_bytes: usize,
    pub timeout: Duration,
}

/// Deep-link `config_url`: 256 KB, 10 s.
pub const CONFIG_URL_LIMITS: FetchLimits = FetchLimits {
    max_bytes: 256 * 1024,
    timeout: Duration::from_secs(10),
};

/// Addresses an untrusted URL may not reach.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_v4(v4),
        IpAddr::V6(v6) => is_forbidden_v6(v6),
    }
}

fn is_forbidden_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0 // 0.0.0.0/8 "this network"
        || (a == 100 && (64..=127).contains(&b)) // 100.64.0.0/10 CGNAT
        || (a == 192 && b == 0 && c == 0) // 192.0.0.0/24 IETF protocol assignments
        || (a == 198 && (b == 18 || b == 19)) // 198.18.0.0/15 benchmarking
        || a >= 240 // 240.0.0.0/4 reserved
}

fn is_forbidden_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_forbidden_v4(v4);
    }
    let seg = ip.segments();
    // 64:ff9b::/96 NAT64 — judge the embedded IPv4 address
    if seg[0] == 0x64 && seg[1] == 0xff9b && seg[2..6] == [0, 0, 0, 0] {
        let o = ip.octets();
        return is_forbidden_v4(Ipv4Addr::new(o[12], o[13], o[14], o[15]));
    }
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00 // fc00::/7 unique local
        || (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        || (seg[0] & 0xffc0) == 0xfec0 // fec0::/10 site-local (deprecated)
        || (seg[0] == 0x2001 && seg[1] == 0x0db8) // 2001:db8::/32 documentation
        || seg[..6] == [0, 0, 0, 0, 0, 0] // ::/96 IPv4-compatible (deprecated)
}

/// Static URL checks (scheme, credentials, literal IP hosts). Returns the parsed
/// URL and its host name.
pub fn validate_url(raw: &str) -> Result<(Url, String), AppError> {
    let url =
        Url::parse(raw.trim()).map_err(|e| AppError::InvalidInput(format!("Invalid URL: {e}")))?;
    if url.scheme() != "https" {
        return Err(AppError::InvalidInput(format!(
            "Only https URLs are allowed (got '{}')",
            url.scheme()
        )));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::InvalidInput(
            "URLs with credentials are not allowed".to_string(),
        ));
    }
    let host = match url.host() {
        Some(Host::Domain(d)) => {
            let lower = d.to_ascii_lowercase();
            if lower == "localhost" || lower.ends_with(".localhost") {
                return Err(forbidden(d));
            }
            d.to_string()
        }
        Some(Host::Ipv4(ip)) => {
            if is_forbidden_v4(ip) {
                return Err(forbidden(&ip.to_string()));
            }
            ip.to_string()
        }
        Some(Host::Ipv6(ip)) => {
            if is_forbidden_v6(ip) {
                return Err(forbidden(&ip.to_string()));
            }
            ip.to_string()
        }
        None => return Err(AppError::InvalidInput("URL has no host".to_string())),
    };
    Ok((url, host))
}

fn forbidden(host: &str) -> AppError {
    AppError::InvalidInput(format!(
        "Refusing to fetch from a private or local address ({host})"
    ))
}

/// Every resolved address must be public; returns the one to connect to.
pub fn pick_public_addr(host: &str, addrs: &[SocketAddr]) -> Result<SocketAddr, AppError> {
    if addrs.is_empty() {
        return Err(AppError::InvalidInput(format!(
            "Could not resolve host '{host}'"
        )));
    }
    if let Some(bad) = addrs.iter().find(|a| is_forbidden_ip(a.ip())) {
        return Err(forbidden(&format!("{host} → {}", bad.ip())));
    }
    Ok(addrs[0])
}

/// Fetch an untrusted https URL with the guards described in the module docs.
pub async fn fetch_public_https(raw_url: &str, limits: FetchLimits) -> Result<Vec<u8>, AppError> {
    let (url, host) = validate_url(raw_url)?;
    let port = url.port_or_known_default().unwrap_or(443);

    let fut = async {
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|e| AppError::Message(format!("DNS lookup failed for {host}: {e}")))?
            .collect();
        let addr = pick_public_addr(&host, &addrs)?;

        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(limits.timeout)
            .user_agent(concat!("cc-switch/", env!("CARGO_PKG_VERSION")));
        if url.domain().is_some() {
            builder = builder.resolve(&host, addr);
        }
        let client = builder
            .build()
            .map_err(|e| AppError::Message(format!("HTTP client error: {e}")))?;

        let mut resp = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| AppError::Message(format!("Request failed: {e}")))?;
        let status = resp.status();
        if status.is_redirection() {
            return Err(AppError::InvalidInput(format!(
                "Redirects are not followed (HTTP {status})"
            )));
        }
        if !status.is_success() {
            return Err(AppError::Message(format!("HTTP {status}")));
        }
        if resp
            .content_length()
            .is_some_and(|len| len > limits.max_bytes as u64)
        {
            return Err(too_large(limits.max_bytes));
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::Message(format!("Failed to read response: {e}")))?
        {
            if body.len() + chunk.len() > limits.max_bytes {
                return Err(too_large(limits.max_bytes));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    };

    tokio::time::timeout(limits.timeout, fut)
        .await
        .map_err(|_| AppError::Message(format!("Timed out after {:?}", limits.timeout)))?
}

fn too_large(max: usize) -> AppError {
    AppError::InvalidInput(format!("Response is larger than {} KB", max / 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_ip_table() {
        let cases: &[(&str, bool)] = &[
            ("127.0.0.1", true),
            ("127.255.255.254", true),
            ("10.0.0.1", true),
            ("172.16.0.1", true),
            ("172.31.255.255", true),
            ("172.32.0.1", false),
            ("192.168.1.1", true),
            ("169.254.169.254", true), // cloud metadata
            ("100.64.0.1", true),
            ("100.128.0.1", false),
            ("0.0.0.0", true),
            ("0.1.2.3", true),
            ("255.255.255.255", true),
            ("224.0.0.1", true),
            ("240.0.0.1", true),
            ("192.0.0.8", true),
            ("192.0.2.1", true),
            ("198.18.0.1", true),
            ("203.0.113.9", true),
            ("8.8.8.8", false),
            ("1.1.1.1", false),
            ("::1", true),
            ("::", true),
            ("fe80::1", true),
            ("fc00::1", true),
            ("fd12:3456::1", true),
            ("fec0::1", true),
            ("ff02::1", true),
            ("2001:db8::1", true),
            ("::ffff:127.0.0.1", true),
            ("::ffff:10.0.0.1", true),
            ("::ffff:8.8.8.8", false),
            ("::127.0.0.1", true),
            ("64:ff9b::a9fe:a9fe", true), // NAT64 of 169.254.169.254
            ("64:ff9b::808:808", false),  // NAT64 of 8.8.8.8
            ("2606:4700:4700::1111", false),
        ];
        for (ip, expected) in cases {
            let parsed: IpAddr = ip.parse().unwrap();
            assert_eq!(is_forbidden_ip(parsed), *expected, "{ip}");
        }
    }

    #[test]
    fn url_validation_table() {
        let cases: &[(&str, bool)] = &[
            ("https://example.com/config.json", true),
            ("https://example.com:8443/c.json", true),
            ("https://8.8.8.8/c.json", true),
            ("http://example.com/config.json", false),
            ("file:///etc/passwd", false),
            ("ftp://example.com/x", false),
            ("https://user:pass@example.com/x", false),
            ("https://localhost/x", false),
            ("https://api.localhost/x", false),
            ("https://127.0.0.1/x", false),
            ("https://[::1]/x", false),
            ("https://169.254.169.254/latest/meta-data", false),
            ("https://10.1.2.3/x", false),
            ("https://[::ffff:192.168.0.1]/x", false),
            ("https://0x7f000001/x", false), // parsed as 127.0.0.1
            ("https://2130706433/x", false), // decimal 127.0.0.1
            ("not a url", false),
        ];
        for (url, ok) in cases {
            assert_eq!(validate_url(url).is_ok(), *ok, "{url}");
        }
    }

    #[test]
    fn resolved_addresses_must_all_be_public() {
        let public: SocketAddr = "93.184.216.34:443".parse().unwrap();
        let private: SocketAddr = "10.0.0.5:443".parse().unwrap();
        assert_eq!(pick_public_addr("a", &[public]).unwrap(), public);
        // A host that resolves to both is rejected (no "pick the public one").
        assert!(pick_public_addr("a", &[public, private]).is_err());
        assert!(pick_public_addr("a", &[private]).is_err());
        assert!(pick_public_addr("a", &[]).is_err());
    }

    #[tokio::test]
    async fn fetch_rejects_guarded_urls_before_any_network_io() {
        for url in [
            "http://example.com/x",
            "https://127.0.0.1/x",
            "https://localhost/x",
        ] {
            assert!(fetch_public_https(url, CONFIG_URL_LIMITS).await.is_err());
        }
    }
}
