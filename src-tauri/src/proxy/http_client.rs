//! 全局 HTTP 客户端模块
//!
//! 提供支持全局代理配置的 HTTP 客户端。
//! 所有需要发送 HTTP 请求的模块都应使用此模块提供的客户端。

use once_cell::sync::OnceCell;
use reqwest::Client;
use std::net::IpAddr;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use crate::url_redact::redact_url_for_log;

/// 全局 HTTP 客户端实例
static GLOBAL_CLIENT: OnceCell<RwLock<Client>> = OnceCell::new();

/// 当前代理 URL（用于日志和状态查询）
static CURRENT_PROXY_URL: OnceCell<RwLock<Option<String>>> = OnceCell::new();

/// CC Switch 代理服务器当前监听的端口
static CC_SWITCH_PROXY_PORT: OnceCell<RwLock<u16>> = OnceCell::new();

/// 设置 CC Switch 代理服务器的监听端口
///
/// 应在代理服务器启动时调用，以便系统代理检测能正确识别自己的端口
pub fn set_proxy_port(port: u16) {
    if let Some(lock) = CC_SWITCH_PROXY_PORT.get() {
        if let Ok(mut current_port) = lock.write() {
            *current_port = port;
            log::debug!("[GlobalProxy] Updated CC Switch proxy port to {port}");
        }
    } else {
        let _ = CC_SWITCH_PROXY_PORT.set(RwLock::new(port));
        log::debug!("[GlobalProxy] Initialized CC Switch proxy port to {port}");
    }
}

/// 获取 CC Switch 代理服务器的监听端口
fn get_proxy_port() -> u16 {
    listener_port().unwrap_or(15721) // 默认端口作为回退
}

/// The port CC Switch's proxy listener is (or was last) bound to; None if it
/// has not started in this process.
pub(crate) fn listener_port() -> Option<u16> {
    CC_SWITCH_PROXY_PORT
        .get()
        .and_then(|lock| lock.read().ok())
        .map(|port| *port)
}

/// 初始化全局 HTTP 客户端
///
/// 应在应用启动时调用一次。
///
/// # Arguments
/// * `proxy_url` - 代理 URL，如 `http://127.0.0.1:7890` 或 `socks5://127.0.0.1:1080`
///   传入 None 或空字符串表示直连
pub fn init(proxy_url: Option<&str>) -> Result<(), String> {
    let effective_url = proxy_url.filter(|s| !s.trim().is_empty());
    let client = build_client(effective_url)?;

    // 尝试初始化全局客户端，如果已存在则记录警告并使用 apply_proxy 更新
    if GLOBAL_CLIENT.set(RwLock::new(client.clone())).is_err() {
        log::warn!(
            "[GlobalProxy] [GP-003] Already initialized, updating instead: {}",
            effective_url
                .map(redact_url_for_log)
                .unwrap_or_else(|| "direct connection".to_string())
        );
        // 已初始化，改用 apply_proxy 更新
        return apply_proxy(proxy_url);
    }

    // 初始化代理 URL 记录
    let _ = CURRENT_PROXY_URL.set(RwLock::new(effective_url.map(|s| s.to_string())));

    log::info!(
        "[GlobalProxy] Initialized: {}",
        effective_url
            .map(redact_url_for_log)
            .unwrap_or_else(|| "direct connection".to_string())
    );

    Ok(())
}

/// 验证代理配置（不应用）
///
/// 只验证代理 URL 是否有效，不实际更新全局客户端。
/// 用于在持久化之前验证配置的有效性。
///
/// # Arguments
/// * `proxy_url` - 代理 URL，None 或空字符串表示直连
///
/// # Returns
/// 验证成功返回 Ok(())，失败返回错误信息
pub fn validate_proxy(proxy_url: Option<&str>) -> Result<(), String> {
    let effective_url = proxy_url.filter(|s| !s.trim().is_empty());
    // 只调用 build_client 来验证，但不应用
    build_client(effective_url)?;
    Ok(())
}

/// 应用代理配置（假设已验证）
///
/// 直接应用代理配置到全局客户端，不做额外验证。
/// 应在 validate_proxy 成功后调用。
///
/// # Arguments
/// * `proxy_url` - 代理 URL，None 或空字符串表示直连
pub fn apply_proxy(proxy_url: Option<&str>) -> Result<(), String> {
    let effective_url = proxy_url.filter(|s| !s.trim().is_empty());
    let new_client = build_client(effective_url)?;

    // 更新客户端
    if let Some(lock) = GLOBAL_CLIENT.get() {
        let mut client = lock.write().map_err(|e| {
            log::error!("[GlobalProxy] [GP-001] Failed to acquire write lock: {e}");
            "Failed to update proxy: lock poisoned".to_string()
        })?;
        *client = new_client;
    } else {
        // 如果还没初始化，则初始化
        return init(proxy_url);
    }

    // 更新代理 URL 记录
    if let Some(lock) = CURRENT_PROXY_URL.get() {
        let mut url = lock.write().map_err(|e| {
            log::error!("[GlobalProxy] [GP-002] Failed to acquire URL write lock: {e}");
            "Failed to update proxy URL record: lock poisoned".to_string()
        })?;
        *url = effective_url.map(|s| s.to_string());
    }

    log::info!(
        "[GlobalProxy] Applied: {}",
        effective_url
            .map(redact_url_for_log)
            .unwrap_or_else(|| "direct connection".to_string())
    );

    Ok(())
}

/// 更新代理配置（热更新）
///
/// 可在运行时调用以更改代理设置，无需重启应用。
/// 注意：此函数同时验证和应用，如果需要先验证后持久化再应用，
/// 请使用 validate_proxy + apply_proxy 组合。
///
/// # Arguments
/// * `proxy_url` - 新的代理 URL，None 或空字符串表示直连
#[allow(dead_code)]
pub fn update_proxy(proxy_url: Option<&str>) -> Result<(), String> {
    let effective_url = proxy_url.filter(|s| !s.trim().is_empty());
    let new_client = build_client(effective_url)?;

    // 更新客户端
    if let Some(lock) = GLOBAL_CLIENT.get() {
        let mut client = lock.write().map_err(|e| {
            log::error!("[GlobalProxy] [GP-001] Failed to acquire write lock: {e}");
            "Failed to update proxy: lock poisoned".to_string()
        })?;
        *client = new_client;
    } else {
        // 如果还没初始化，则初始化
        return init(proxy_url);
    }

    // 更新代理 URL 记录
    if let Some(lock) = CURRENT_PROXY_URL.get() {
        let mut url = lock.write().map_err(|e| {
            log::error!("[GlobalProxy] [GP-002] Failed to acquire URL write lock: {e}");
            "Failed to update proxy URL record: lock poisoned".to_string()
        })?;
        *url = effective_url.map(|s| s.to_string());
    }

    log::info!(
        "[GlobalProxy] Updated: {}",
        effective_url
            .map(redact_url_for_log)
            .unwrap_or_else(|| "direct connection".to_string())
    );

    Ok(())
}

/// 获取全局 HTTP 客户端
///
/// 返回配置了代理的客户端（如果已配置代理），否则返回跟随系统代理的客户端。
pub fn get() -> Client {
    GLOBAL_CLIENT
        .get()
        .and_then(|lock| lock.read().ok())
        .map(|c| c.clone())
        .unwrap_or_else(|| {
            log::warn!("[GlobalProxy] [GP-004] Client not initialized, using fallback");
            build_client(None).unwrap_or_default()
        })
}

/// 获取当前代理 URL
///
/// 返回当前配置的代理 URL，None 表示直连。
pub fn get_current_proxy_url() -> Option<String> {
    CURRENT_PROXY_URL
        .get()
        .and_then(|lock| lock.read().ok())
        .and_then(|url| url.clone())
}

/// 检查是否正在使用代理
#[allow(dead_code)]
pub fn is_proxy_enabled() -> bool {
    get_current_proxy_url().is_some()
}

/// 按当前全局代理设置配置一个独立的 ClientBuilder（供需要自定义重定向等策略的调用方使用）。
pub fn apply_current_proxy(
    builder: reqwest::ClientBuilder,
) -> Result<reqwest::ClientBuilder, String> {
    match get_current_proxy_url() {
        Some(url) => {
            let proxy = reqwest::Proxy::all(&url)
                .map_err(|e| format!("Invalid proxy URL '{}': {}", redact_url_for_log(&url), e))?;
            Ok(builder.proxy(proxy))
        }
        // 与 build_client 相同：跟随系统代理（遵守 NO_PROXY），忽略指向 CC Switch 自身端口的代理
        None => Ok(builder.proxy(reqwest::Proxy::custom(|url: &reqwest::Url| {
            let target: http::Uri = url.as_str().parse().ok()?;
            resolve_system_proxy(system_proxy_matcher(), &target)
        }))),
    }
}

/// 构建 HTTP 客户端
fn build_client(proxy_url: Option<&str>) -> Result<Client, String> {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(600))
        .connect_timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(10)
        .tcp_keepalive(Duration::from_secs(60))
        // 禁用 reqwest 自动解压：防止 reqwest 覆盖客户端原始 accept-encoding header。
        // 响应解压由 response_processor 根据 content-encoding 手动处理。
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd();

    // 有代理地址则使用代理，否则跟随系统代理
    if let Some(url) = proxy_url {
        // 先验证 URL 格式和 scheme
        let parsed = url::Url::parse(url)
            .map_err(|e| format!("Invalid proxy URL '{}': {}", redact_url_for_log(url), e))?;

        let scheme = parsed.scheme();
        if !["http", "https", "socks5", "socks5h"].contains(&scheme) {
            return Err(format!(
                "Invalid proxy scheme '{}' in URL '{}'. Supported: http, https, socks5, socks5h",
                scheme,
                redact_url_for_log(url)
            ));
        }

        let proxy = reqwest::Proxy::all(url)
            .map_err(|e| format!("Invalid proxy URL '{}': {}", redact_url_for_log(url), e))?;
        builder = builder.proxy(proxy);
        log::debug!(
            "[GlobalProxy] Proxy configured: {}",
            redact_url_for_log(url)
        );
    } else {
        // 未设置全局代理时跟随系统代理（环境变量 + macOS/Windows 系统设置，遵守 NO_PROXY）。
        // 与 hyper raw 通道共用同一个解析函数，逐目标判断；指向 CC Switch 自身端口的
        // 系统代理会被忽略，避免自环。
        builder = builder.proxy(reqwest::Proxy::custom(|url: &reqwest::Url| {
            let target: http::Uri = url.as_str().parse().ok()?;
            resolve_system_proxy(system_proxy_matcher(), &target)
        }));
        log::debug!("[GlobalProxy] Following system proxy (no explicit proxy configured)");
    }

    builder
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

/// 系统代理规则（环境变量 HTTP(S)_PROXY / ALL_PROXY / NO_PROXY，以及 macOS/Windows 系统设置），
/// 进程内只读取一次，reqwest 与 hyper raw 两条通道共用。
fn system_proxy_matcher() -> &'static hyper_util::client::proxy::matcher::Matcher {
    static MATCHER: OnceLock<hyper_util::client::proxy::matcher::Matcher> = OnceLock::new();
    MATCHER.get_or_init(hyper_util::client::proxy::matcher::Matcher::from_system)
}

/// 为一次上游请求解析应使用的代理（两条传输通道共用）。
///
/// - 配置了显式全局代理：始终使用它；
/// - 否则按系统代理规则匹配目标（遵守 NO_PROXY），指向 CC Switch 自身端口的代理被忽略；
/// - 返回 None 表示直连。
pub(crate) fn resolve_upstream_proxy(target: &http::Uri) -> Option<String> {
    resolve_upstream_proxy_with(
        get_current_proxy_url().as_deref(),
        system_proxy_matcher(),
        target,
    )
}

fn resolve_upstream_proxy_with(
    explicit: Option<&str>,
    system: &hyper_util::client::proxy::matcher::Matcher,
    target: &http::Uri,
) -> Option<String> {
    if let Some(url) = explicit.map(str::trim).filter(|url| !url.is_empty()) {
        log::debug!(
            "[GlobalProxy] {target}: using configured proxy {}",
            redact_url_for_log(url)
        );
        return Some(url.to_string());
    }
    resolve_system_proxy(system, target)
}

fn resolve_system_proxy(
    system: &hyper_util::client::proxy::matcher::Matcher,
    target: &http::Uri,
) -> Option<String> {
    let Some(intercept) = system.intercept(target) else {
        log::debug!("[GlobalProxy] {target}: no system proxy matched, connecting directly");
        return None;
    };
    let url = intercept_to_url(&intercept)?;
    if proxy_points_to_loopback(&url) {
        log::debug!(
            "[GlobalProxy] {target}: system proxy {} is CC Switch itself, ignoring",
            redact_url_for_log(&url)
        );
        return None;
    }
    log::debug!(
        "[GlobalProxy] {target}: using system proxy {}",
        redact_url_for_log(&url)
    );
    Some(url)
}

/// 把 hyper-util 的匹配结果还原成带凭据的代理 URL（`scheme://user:pass@host:port`）。
fn intercept_to_url(intercept: &hyper_util::client::proxy::matcher::Intercept) -> Option<String> {
    use base64::Engine;

    let mut url = url::Url::parse(&intercept.uri().to_string()).ok()?;
    let credentials = if let Some((user, pass)) = intercept.raw_auth() {
        Some((user.to_string(), pass.to_string()))
    } else {
        intercept
            .basic_auth()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Basic "))
            .and_then(|encoded| {
                base64::engine::general_purpose::STANDARD
                    .decode(encoded.trim())
                    .ok()
            })
            .and_then(|decoded| String::from_utf8(decoded).ok())
            .and_then(|decoded| {
                decoded
                    .split_once(':')
                    .map(|(user, pass)| (user.to_string(), pass.to_string()))
            })
    };
    if let Some((user, pass)) = credentials {
        let _ = url.set_username(&user);
        let _ = url.set_password((!pass.is_empty()).then_some(pass.as_str()));
    }
    let mut url = url.to_string();
    // url::Url 会给无路径的地址补 "/"；代理 URL 不需要它
    if url.ends_with('/') {
        url.pop();
    }
    Some(url)
}

fn proxy_points_to_loopback(value: &str) -> bool {
    // 只有指向 CC Switch 自己代理端口的 loopback 地址才需要跳过，避免递归
    loopback_proxy_port(value) == Some(get_proxy_port())
}

/// The port of a proxy address whose host reaches this machine: loopback
/// (127.0.0.0/8, ::1 or localhost) or unspecified (0.0.0.0 or ::, which reach
/// the local host on Linux and macOS); None for any other host. The scheme is
/// optional.
pub(crate) fn loopback_proxy_port(value: &str) -> Option<u16> {
    let parsed = url::Url::parse(value)
        .ok()
        .filter(|parsed| parsed.host().is_some())
        .or_else(|| url::Url::parse(&format!("http://{value}")).ok())?;
    let is_local_v4 = |ip: std::net::Ipv4Addr| ip.is_loopback() || ip.is_unspecified();
    let is_loopback_ip = |ip: IpAddr| match ip {
        IpAddr::V4(ip) => is_local_v4(ip),
        IpAddr::V6(ip) => {
            ip.is_loopback() || ip.is_unspecified() || ip.to_ipv4_mapped().is_some_and(is_local_v4)
        }
    };
    let host = match parsed.host()? {
        // Non-special schemes (socks5) keep IPv4 literals as opaque domains,
        // short forms such as 127.1 or 0 included: read them as an http host,
        // the way the system resolver does (CCS-216 follow-up).
        url::Host::Domain(domain) => url::Host::parse(domain).ok()?,
        host => host.to_owned(),
    };
    let loopback = match host {
        url::Host::Domain(domain) => domain.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip) => is_loopback_ip(IpAddr::V4(ip)),
        url::Host::Ipv6(ip) => is_loopback_ip(IpAddr::V6(ip)),
    };
    loopback.then(|| parsed.port_or_known_default()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_client_direct() {
        let result = build_client(None);
        assert!(result.is_ok());
    }

    #[test]
    fn test_build_client_with_http_proxy() {
        let result = build_client(Some("http://127.0.0.1:7890"));
        assert!(result.is_ok());
    }

    #[test]
    fn test_build_client_with_socks5_proxy() {
        let result = build_client(Some("socks5://127.0.0.1:1080"));
        assert!(result.is_ok());
    }

    #[test]
    fn test_build_client_invalid_url() {
        // reqwest::Proxy::all 对某些无效 URL 不会立即报错
        // 使用明确无效的 scheme 来触发错误
        let result = build_client(Some("invalid-scheme://127.0.0.1:7890"));
        assert!(result.is_err(), "Should reject invalid proxy scheme");
    }

    #[test]
    fn test_proxy_points_to_loopback() {
        // 设置 CC Switch 代理端口为 15721（默认值）
        set_proxy_port(15721);

        // 只有指向 CC Switch 自己端口的 loopback 地址才返回 true
        assert!(proxy_points_to_loopback("http://127.0.0.1:15721"));
        assert!(proxy_points_to_loopback("socks5://localhost:15721"));
        assert!(proxy_points_to_loopback("127.0.0.1:15721"));
        assert!(proxy_points_to_loopback("http://0.0.0.0:15721"));
        assert!(proxy_points_to_loopback("http://[::]:15721"));

        // 其他 loopback 端口不应该被跳过（允许使用其他本地代理工具）
        assert!(!proxy_points_to_loopback("http://127.0.0.1:7890"));
        assert!(!proxy_points_to_loopback("socks5://localhost:1080"));

        // 非 loopback 地址不应该被跳过
        assert!(!proxy_points_to_loopback("http://192.168.1.10:7890"));
        assert!(!proxy_points_to_loopback("http://192.168.1.10:15721"));
    }

    #[test]
    fn loopback_proxy_port_covers_every_loopback_form() {
        for (url, port) in [
            ("http://127.0.0.1:15721", Some(15721)),
            ("http://127.8.9.10:8080", Some(8080)),
            ("socks5://127.0.0.1:1080", Some(1080)),
            ("socks5h://LOCALHOST:1080", Some(1080)),
            ("http://[::1]:15721", Some(15721)),
            ("http://[::ffff:127.0.0.1]:15721", Some(15721)),
            ("http://user:pass@localhost:7890", Some(7890)),
            ("localhost:15721", Some(15721)),
            ("127.0.0.1:15721", Some(15721)),
            ("http://localhost", Some(80)),
            // Unspecified addresses reach the local listener too (CCS-216 follow-up).
            ("http://0.0.0.0:15721", Some(15721)),
            ("0.0.0.0:15721", Some(15721)),
            ("socks5://0.0.0.0:1080", Some(1080)),
            ("http://[::]:15721", Some(15721)),
            ("http://[::ffff:0.0.0.0]:15721", Some(15721)),
            // Short IPv4 forms behind a socks scheme (CCS-216 follow-up).
            ("socks5://127.1:15721", Some(15721)),
            ("socks5://0:15721", Some(15721)),
            ("socks5h://0x7f.1:1080", Some(1080)),
            ("http://127.1:15721", Some(15721)),
            ("socks5://10.1:1080", None),
            ("http://192.168.1.10:15721", None),
            ("http://example.com:15721", None),
        ] {
            assert_eq!(loopback_proxy_port(url), port, "{url}");
        }
    }

    fn matcher(https: &str, no: &str) -> hyper_util::client::proxy::matcher::Matcher {
        hyper_util::client::proxy::matcher::Matcher::builder()
            .https(https.to_string())
            .http(https.to_string())
            .no(no.to_string())
            .build()
    }

    #[test]
    fn system_proxy_is_used_when_no_explicit_proxy_is_configured() {
        let target: http::Uri = "https://api.anthropic.com/v1/messages".parse().unwrap();
        let system = matcher("http://user:p%40ss@10.0.0.2:7890", "");
        assert_eq!(
            resolve_upstream_proxy_with(None, &system, &target).as_deref(),
            Some("http://user:p%40ss@10.0.0.2:7890")
        );
        // Explicit configuration always wins.
        assert_eq!(
            resolve_upstream_proxy_with(Some("socks5://127.0.0.1:1080"), &system, &target)
                .as_deref(),
            Some("socks5://127.0.0.1:1080")
        );
    }

    #[test]
    fn no_proxy_covering_target_connects_directly() {
        let target: http::Uri = "https://relay.internal.example/v1/messages"
            .parse()
            .unwrap();
        let system = matcher("http://10.0.0.2:7890", "internal.example");
        assert_eq!(resolve_upstream_proxy_with(None, &system, &target), None);
    }

    #[test]
    fn system_proxy_pointing_at_cc_switch_itself_is_ignored() {
        set_proxy_port(15721);
        let target: http::Uri = "https://api.anthropic.com/v1/messages".parse().unwrap();
        let own = matcher("http://127.0.0.1:15721", "");
        assert_eq!(resolve_upstream_proxy_with(None, &own, &target), None);
        let other_local = matcher("http://127.0.0.1:7890", "");
        assert_eq!(
            resolve_upstream_proxy_with(None, &other_local, &target).as_deref(),
            Some("http://127.0.0.1:7890")
        );
    }

    #[tokio::test]
    async fn raw_path_tunnels_through_system_proxy_without_direct_fallback() {
        use crate::proxy::test_harness::{ConnectReply, MockConnectProxy};
        let connect_proxy = MockConnectProxy::start(ConnectReply::Reject("502 Bad Gateway")).await;
        // Upstream that counts direct connections; it must never be dialled.
        let upstream = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_addr = upstream.local_addr().unwrap();
        let direct_hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = direct_hits.clone();
        tokio::spawn(async move {
            while let Ok((_socket, _)) = upstream.accept().await {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        });

        let target: http::Uri =
            format!("http://upstream.test:{}/v1/messages", upstream_addr.port())
                .parse()
                .unwrap();
        let system = matcher(&connect_proxy.url(), "");
        let proxy = resolve_upstream_proxy_with(None, &system, &target)
            .expect("system proxy should match the target");

        let mut extensions = http::Extensions::new();
        extensions.insert(crate::proxy::hyper_client::OriginalHeaderCases {
            cases: vec![("host".to_string(), b"Host".to_vec())],
        });
        let result = crate::proxy::hyper_client::send_request(
            target,
            http::Method::POST,
            http::HeaderMap::new(),
            extensions,
            b"{}".to_vec(),
            Duration::from_secs(10),
            Some(&proxy),
        )
        .await;

        assert!(result.is_err(), "the proxy rejected the tunnel");
        let request_lines: Vec<String> = connect_proxy
            .connect_heads()
            .iter()
            .map(|head| head.lines().next().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            request_lines,
            [format!(
                "CONNECT upstream.test:{} HTTP/1.1",
                upstream_addr.port()
            )],
            "raw path must issue CONNECT to the system proxy"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            direct_hits.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "no direct-connection fallback when a proxy matched"
        );
    }
}
