//! 全局 HTTP 客户端模块
//!
//! 提供支持全局代理配置的 HTTP 客户端。
//! 所有需要发送 HTTP 请求的模块都应使用此模块提供的客户端。

use reqwest::Client;
use std::env;
use std::net::IpAddr;
use std::sync::OnceLock;
use std::sync::RwLock;
use std::time::Duration;

/// 全局 HTTP 客户端实例
static GLOBAL_CLIENT: OnceLock<RwLock<Client>> = OnceLock::new();

/// 与 `GLOBAL_CLIENT` 代理配置相同、但不跟随重定向的客户端。
///
/// 用于会携带用户自定义请求头（API Key 等）的请求（如用量查询脚本）：
/// reqwest 跟随跨域重定向时只剥离 Authorization/Cookie 等少数头，
/// 自定义头会被原样发往重定向目标，因此由调用方自行校验后再决定是否跟随。
static GLOBAL_NO_REDIRECT_CLIENT: OnceLock<RwLock<Client>> = OnceLock::new();

/// 当前代理 URL（用于日志和状态查询）
static CURRENT_PROXY_URL: OnceLock<RwLock<Option<String>>> = OnceLock::new();

/// CC Switch 代理服务器当前监听的端口
static CC_SWITCH_PROXY_PORT: OnceLock<RwLock<u16>> = OnceLock::new();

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
    CC_SWITCH_PROXY_PORT
        .get()
        .and_then(|lock| lock.read().ok())
        .map(|port| *port)
        .unwrap_or(15721) // 默认端口作为回退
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
    let no_redirect = build_no_redirect_client(effective_url)?;

    // 尝试初始化全局客户端，如果已存在则记录警告并使用 apply_proxy 更新
    if GLOBAL_CLIENT.set(RwLock::new(client.clone())).is_err() {
        log::warn!(
            "[GlobalProxy] [GP-003] Already initialized, updating instead: {}",
            effective_url
                .map(mask_url)
                .unwrap_or_else(|| "direct connection".to_string())
        );
        // 已初始化，改用 apply_proxy 更新
        return apply_proxy(proxy_url);
    }
    store_no_redirect_client(no_redirect)?;
    reset_system_proxy_matcher();

    // 初始化代理 URL 记录
    let _ = CURRENT_PROXY_URL.set(RwLock::new(effective_url.map(|s| s.to_string())));

    log::info!(
        "[GlobalProxy] Initialized: {}",
        effective_url
            .map(mask_url)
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
    let new_no_redirect = build_no_redirect_client(effective_url)?;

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
    store_no_redirect_client(new_no_redirect)?;
    reset_system_proxy_matcher();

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
            .map(mask_url)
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
    let new_no_redirect = build_no_redirect_client(effective_url)?;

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
    store_no_redirect_client(new_no_redirect)?;
    reset_system_proxy_matcher();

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
            .map(mask_url)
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

/// 获取不跟随重定向的全局 HTTP 客户端（代理配置与 [`get`] 相同）
///
/// 3xx 响应原样返回给调用方，调用方需自行校验 `Location` 后再决定是否跟随。
pub fn get_no_redirect() -> Client {
    GLOBAL_NO_REDIRECT_CLIENT
        .get()
        .and_then(|lock| lock.read().ok())
        .map(|c| c.clone())
        .unwrap_or_else(|| {
            log::warn!("[GlobalProxy] [GP-004] No-redirect client not initialized, using fallback");
            build_no_redirect_client(None).unwrap_or_else(|_| {
                Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .unwrap_or_default()
            })
        })
}

fn store_no_redirect_client(client: Client) -> Result<(), String> {
    if let Some(lock) = GLOBAL_NO_REDIRECT_CLIENT.get() {
        let mut current = lock.write().map_err(|e| {
            log::error!("[GlobalProxy] [GP-001] Failed to acquire write lock: {e}");
            "Failed to update proxy: lock poisoned".to_string()
        })?;
        *current = client;
    } else {
        let _ = GLOBAL_NO_REDIRECT_CLIENT.set(RwLock::new(client));
    }
    Ok(())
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

/// The upstream proxy a request to `target_url` goes through (CCS-054): the
/// explicit proxy configured in CC Switch, or else the one the pooled
/// reqwest client follows (`HTTPS_PROXY`/`HTTP_PROXY`/`ALL_PROXY` honoring
/// `NO_PROXY`, then the macOS/Windows system proxy). `None` means direct.
///
/// The raw Anthropic transport uses this, so it never goes direct while the
/// pooled client would use a proxy. Like the pooled client, an environment
/// proxy that points back at CC Switch's own port is ignored.
pub fn effective_upstream_proxy(target_url: &str) -> Option<String> {
    if let Some(url) = get_current_proxy_url() {
        return Some(url);
    }
    if system_proxy_points_to_loopback() {
        return None;
    }
    let uri: http::Uri = target_url.parse().ok()?;
    let intercept = system_proxy_matcher().intercept(&uri)?;
    Some(intercept_to_url(&intercept))
}

type CachedMatcher = Option<(
    String,
    std::sync::Arc<hyper_util::client::proxy::matcher::Matcher>,
)>;
/// Env/system proxy matcher of [`effective_upstream_proxy`], keyed by the
/// proxy environment variables.
static SYSTEM_PROXY_MATCHER: RwLock<CachedMatcher> = RwLock::new(None);

/// Drop the cached matcher so the OS proxy settings are read again; called
/// whenever the pooled clients are rebuilt (they re-read them too).
fn reset_system_proxy_matcher() {
    *SYSTEM_PROXY_MATCHER
        .write()
        .unwrap_or_else(|e| e.into_inner()) = None;
}

/// The env/system proxy matcher, rebuilt when the proxy environment
/// variables change (reading the OS settings on every request would hit the
/// registry / SCDynamicStore each time).
fn system_proxy_matcher() -> std::sync::Arc<hyper_util::client::proxy::matcher::Matcher> {
    const KEYS: [&str; 9] = [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "NO_PROXY",
        "no_proxy",
        "REQUEST_METHOD",
    ];
    let key: String = KEYS
        .iter()
        .map(|k| env::var(k).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\u{0}");
    if let Some((cached_key, matcher)) = SYSTEM_PROXY_MATCHER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        if *cached_key == key {
            return matcher.clone();
        }
    }
    let matcher = std::sync::Arc::new(new_system_proxy_matcher());
    *SYSTEM_PROXY_MATCHER
        .write()
        .unwrap_or_else(|e| e.into_inner()) = Some((key, matcher.clone()));
    matcher
}

/// Builds the env + OS proxy matcher. Unit tests read the environment only,
/// so a macOS/Windows system proxy on the developer machine (the usual
/// Clash setup) cannot leak into env-driven assertions.
#[cfg(not(test))]
fn new_system_proxy_matcher() -> hyper_util::client::proxy::matcher::Matcher {
    hyper_util::client::proxy::matcher::Matcher::from_system()
}

#[cfg(test)]
fn new_system_proxy_matcher() -> hyper_util::client::proxy::matcher::Matcher {
    hyper_util::client::proxy::matcher::Matcher::from_env()
}

/// `scheme://user:pass@host:port` for a matched env/system proxy, with the
/// credentials percent-encoded again (the matcher decodes them).
fn intercept_to_url(intercept: &hyper_util::client::proxy::matcher::Intercept) -> String {
    use base64::Engine;
    let uri = intercept.uri();
    let scheme = uri.scheme_str().unwrap_or("http");
    let authority = uri.authority().map(|a| a.as_str()).unwrap_or_default();
    let credentials = if let Some((user, pass)) = intercept.raw_auth() {
        Some((user.to_string(), pass.to_string()))
    } else {
        intercept
            .basic_auth()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Basic "))
            .and_then(|b64| base64::engine::general_purpose::STANDARD.decode(b64).ok())
            .and_then(|raw| String::from_utf8(raw).ok())
            .map(|plain| match plain.split_once(':') {
                Some((user, pass)) => (user.to_string(), pass.to_string()),
                None => (plain, String::new()),
            })
    };
    match credentials {
        Some((user, pass)) => format!(
            "{scheme}://{}:{}@{authority}",
            percent_encode(&user),
            percent_encode(&pass)
        ),
        None => format!("{scheme}://{authority}"),
    }
}

/// Percent-decode URL userinfo (`p%40ss%231` -> `p@ss#1`). Invalid escapes
/// are kept as they are; invalid UTF-8 is replaced.
pub(crate) fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(byte) = hex {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encode everything but RFC 3986 unreserved characters.
fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// 检查是否正在使用代理
#[allow(dead_code)]
pub fn is_proxy_enabled() -> bool {
    get_current_proxy_url().is_some()
}

/// 构建 HTTP 客户端
fn build_client(proxy_url: Option<&str>) -> Result<Client, String> {
    build_client_with(proxy_url, same_origin_redirect_policy())
}

/// Follow redirects only within the same origin (scheme, host, port).
///
/// reqwest strips `Authorization`/`Cookie` on a cross-host redirect but keeps
/// every other header, so vendor credentials such as `x-api-key`,
/// `x-goog-api-key` or a signed S3 request would be sent to whatever host a
/// redirect names. A cross-origin redirect is returned to the caller as-is
/// instead.
fn same_origin_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("too many redirects");
        }
        let allowed = attempt
            .previous()
            .last()
            .is_some_and(|prev| redirect_allowed(prev, attempt.url()));
        if allowed {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

/// Same origin, or GitHub's own unauthenticated download hand-off
/// (`github.com/.../archive/...` -> `codeload.github.com`, release assets ->
/// `*.githubusercontent.com`) over https. cc-switch sends no credentials to
/// github.com, and skill/catalog downloads depend on these redirects.
fn redirect_allowed(prev: &reqwest::Url, next: &reqwest::Url) -> bool {
    if is_same_origin(prev, next) {
        return true;
    }
    let from_github = matches!(prev.host_str(), Some("github.com" | "api.github.com"));
    let to_github_cdn = next.host_str().is_some_and(|host| {
        host == "codeload.github.com" || host.ends_with(".githubusercontent.com")
    });
    prev.scheme() == "https" && next.scheme() == "https" && from_github && to_github_cdn
}

fn is_same_origin(a: &reqwest::Url, b: &reqwest::Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

/// 构建不跟随重定向的 HTTP 客户端
fn build_no_redirect_client(proxy_url: Option<&str>) -> Result<Client, String> {
    build_client_with(proxy_url, reqwest::redirect::Policy::none())
}

fn build_client_with(
    proxy_url: Option<&str>,
    redirect: reqwest::redirect::Policy,
) -> Result<Client, String> {
    let mut builder = Client::builder()
        .redirect(redirect)
        .timeout(Duration::from_secs(600))
        .connect_timeout(crate::proxy::pipeline::timeout::CONNECT_TIMEOUT)
        .pool_max_idle_per_host(10)
        .tcp_keepalive(Duration::from_secs(60))
        // 禁用 reqwest 自动解压：防止 reqwest 覆盖客户端原始 accept-encoding header。
        // 响应解压由 response_processor 根据 content-encoding 手动处理。
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd();
    // Same trust recipe as the hyper paths: webpki + native (reqwest features)
    // plus the optional extra CA bundle (PROXY-40).
    builder = super::tls_roots::apply_to_reqwest(builder);

    // 有代理地址则使用代理，否则跟随系统代理
    if let Some(url) = proxy_url {
        // 先验证 URL 格式和 scheme
        let parsed = url::Url::parse(url)
            .map_err(|e| format!("Invalid proxy URL '{}': {}", mask_url(url), e))?;

        let scheme = parsed.scheme();
        if !["http", "https", "socks5", "socks5h"].contains(&scheme) {
            return Err(format!(
                "Invalid proxy scheme '{}' in URL '{}'. Supported: http, https, socks5, socks5h",
                scheme,
                mask_url(url)
            ));
        }

        let proxy = reqwest::Proxy::all(url)
            .map_err(|e| format!("Invalid proxy URL '{}': {}", mask_url(url), e))?;
        builder = builder.proxy(proxy);
        log::debug!("[GlobalProxy] Proxy configured: {}", mask_url(url));
    } else {
        // 未设置全局代理时，让 reqwest 自动检测系统代理（环境变量）
        // 若系统代理指向本机，禁用系统代理避免自环
        if system_proxy_points_to_loopback() {
            builder = builder.no_proxy();
            log::warn!(
                "[GlobalProxy] System proxy points to localhost, bypassing to avoid recursion"
            );
        } else {
            log::debug!("[GlobalProxy] Following system proxy (no explicit proxy configured)");
        }
    }

    builder
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

fn system_proxy_points_to_loopback() -> bool {
    const KEYS: [&str; 6] = [
        "HTTP_PROXY",
        "http_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
    ];

    KEYS.iter()
        .filter_map(|key| env::var(key).ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .any(|value| proxy_points_to_loopback(&value))
}

fn proxy_points_to_loopback(value: &str) -> bool {
    fn host_is_loopback(host: &str) -> bool {
        if host.eq_ignore_ascii_case("localhost") {
            return true;
        }
        host.parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
    }

    // 检查是否指向 CC Switch 自己的代理端口
    // 只有指向自己的代理才需要跳过，避免递归
    fn is_cc_switch_proxy_port(port: Option<u16>) -> bool {
        let cc_switch_port = get_proxy_port();
        port == Some(cc_switch_port)
    }

    if let Ok(parsed) = url::Url::parse(value) {
        if let Some(host) = parsed.host_str() {
            // 只有当主机是 loopback 且端口是 CC Switch 的端口时才返回 true
            return host_is_loopback(host) && is_cc_switch_proxy_port(parsed.port());
        }
        return false;
    }

    let with_scheme = format!("http://{value}");
    if let Ok(parsed) = url::Url::parse(&with_scheme) {
        if let Some(host) = parsed.host_str() {
            return host_is_loopback(host) && is_cc_switch_proxy_port(parsed.port());
        }
    }

    false
}

/// 隐藏 URL 中的敏感信息（用于日志）
pub fn mask_url(url: &str) -> String {
    if let Ok(parsed) = url::Url::parse(url) {
        // 隐藏用户名和密码，保留 scheme、host 和端口
        let host = parsed.host_str().unwrap_or("?");
        match parsed.port() {
            Some(port) => format!("{}://{}:{}", parsed.scheme(), host, port),
            None => format!("{}://{}", parsed.scheme(), host),
        }
    } else {
        // URL 解析失败：先去掉可能的 `user:pass@` 凭据，再返回部分内容
        let without_credentials = match url.rfind('@') {
            Some(at) => {
                let scheme_end = url.find("://").map(|i| i + 3).unwrap_or(0);
                if at >= scheme_end {
                    format!("{}***@{}", &url[..scheme_end], &url[at + 1..])
                } else {
                    url.to_string()
                }
            }
            None => url.to_string(),
        };
        // 截断点回退到最近的字符边界，避免在多字节 UTF-8 字符中间切割导致 panic。
        if without_credentials.len() > 20 {
            let cut = (0..=20)
                .rev()
                .find(|&i| without_credentials.is_char_boundary(i))
                .unwrap_or(0);
            format!("{}...", &without_credentials[..cut])
        } else {
            without_credentials
        }
    }
}

/// Content-free description of a JSON request body for debug logs: size,
/// sorted top-level keys and the length of the conversation arrays. Never
/// contains message text (SEC-13).
pub(crate) fn describe_body_shape(body: &serde_json::Value, size: usize) -> String {
    let Some(obj) = body.as_object() else {
        return format!("{size} bytes (non-object)");
    };
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut out = format!("{size} bytes, keys=[{}]", keys.join(","));
    for field in ["messages", "input", "contents", "tools"] {
        if let Some(arr) = obj.get(field).and_then(|v| v.as_array()) {
            out.push_str(&format!(", {field}={}", arr.len()));
        }
    }
    out
}

/// Upper bound for an upstream error body stored in `proxy_request_logs`
/// (SEC-13): a hostile or verbose upstream must not bloat the database.
pub(crate) const MAX_STORED_ERROR_BYTES: usize = 2048;

/// Truncate `text` to at most [`MAX_STORED_ERROR_BYTES`] bytes on a char
/// boundary, appending a marker when something was cut.
pub(crate) fn truncate_error_text(text: &str) -> String {
    const MARKER: &str = "…(truncated)";
    if text.len() <= MAX_STORED_ERROR_BYTES {
        return text.to_string();
    }
    let mut end = MAX_STORED_ERROR_BYTES - MARKER.len();
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{MARKER}", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_are_followed_only_within_the_same_origin() {
        let base = reqwest::Url::parse("https://api.example.com/v1/models").unwrap();
        assert!(is_same_origin(
            &base,
            &reqwest::Url::parse("https://api.example.com:443/v2/models").unwrap()
        ));
        assert!(!is_same_origin(
            &base,
            &reqwest::Url::parse("https://evil.example.net/v1/models").unwrap()
        ));
        assert!(!is_same_origin(
            &base,
            &reqwest::Url::parse("http://api.example.com/v1/models").unwrap()
        ));
        assert!(!is_same_origin(
            &base,
            &reqwest::Url::parse("https://api.example.com:8443/v1").unwrap()
        ));
    }

    #[test]
    fn github_download_redirects_to_its_cdn_are_followed() {
        let url = |s: &str| reqwest::Url::parse(s).unwrap();
        let archive = url("https://github.com/o/r/archive/refs/heads/main.zip");
        assert!(redirect_allowed(
            &archive,
            &url("https://codeload.github.com/o/r/zip/refs/heads/main")
        ));
        assert!(redirect_allowed(
            &url("https://github.com/o/r/releases/download/v1/a.zip"),
            &url("https://objects.githubusercontent.com/x")
        ));
        assert!(!redirect_allowed(
            &archive,
            &url("http://codeload.github.com/o/r/zip/refs/heads/main")
        ));
        assert!(!redirect_allowed(
            &url("https://api.vendor.example/v1"),
            &url("https://codeload.github.com/x")
        ));
        assert!(!redirect_allowed(&archive, &url("https://evil.example/x")));
    }
    use std::sync::{Mutex, OnceLock};

    /// SEC-26: every log statement in the global-proxy code paths that mentions
    /// a proxy URL goes through `mask_url` (credentials may be embedded as
    /// `user:pass@`). Scans the sources so a future raw `{url}` log fails here.
    #[test]
    fn proxy_url_log_statements_are_masked() {
        let sources = [
            ("http_client.rs", include_str!("http_client.rs")),
            (
                "commands/global_proxy.rs",
                include_str!("../commands/global_proxy.rs"),
            ),
        ];
        for (name, source) in sources {
            let source = source.split("#[cfg(test)]").next().unwrap_or(source);
            let mut rest = source;
            while let Some(start) = rest.find("log::") {
                let tail = &rest[start..];
                let end = tail.find(");").map(|i| i + 2).unwrap_or(tail.len());
                let stmt = &tail[..end];
                rest = &tail[end..];
                let mentions_proxy_url =
                    stmt.replace("test_url", "").contains("url") && !stmt.contains("url.len()");
                assert!(
                    !mentions_proxy_url || stmt.contains("mask_url"),
                    "{name}: unmasked proxy URL in log statement: {stmt}"
                );
            }
        }
    }

    #[test]
    fn body_shape_has_no_message_content() {
        let body = serde_json::json!({
            "model": "claude",
            "messages": [{"role": "user", "content": "TOP SECRET PROMPT"}],
            "system": "SYSTEM SECRET"
        });
        let out = describe_body_shape(&body, 99);
        assert!(!out.contains("SECRET"), "{out}");
        assert!(out.contains("messages=1"), "{out}");
        assert!(out.contains("keys=[messages,model,system]"), "{out}");
    }

    #[test]
    fn stored_error_text_is_bounded() {
        let long = "错".repeat(5000);
        let out = truncate_error_text(&long);
        assert!(out.len() <= MAX_STORED_ERROR_BYTES, "{}", out.len());
        assert!(out.ends_with("(truncated)"));
        assert_eq!(truncate_error_text("short"), "short");
    }

    #[test]
    fn mask_url_does_not_panic_on_multibyte_input() {
        let masked = mask_url("代理服务器：http://127.0.0.1:7890");
        assert!(masked.ends_with("..."), "{masked}");
        let err = validate_proxy(Some("代理服务器：http://127.0.0.1:7890")).unwrap_err();
        assert!(err.contains("Invalid proxy URL"), "{err}");
    }

    fn env_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    const PROXY_ENV_KEYS: [&str; 8] = [
        "HTTP_PROXY",
        "http_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "NO_PROXY",
        "no_proxy",
    ];

    /// CCS-054: without an explicit proxy the raw transport gets the env
    /// proxy the pooled client follows, with NO_PROXY honored and the
    /// credentials kept (percent-encoded) in the URL.
    #[test]
    fn effective_upstream_proxy_follows_the_environment() {
        let _guard = env_lock().lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(get_current_proxy_url(), None, "no explicit proxy in tests");
        set_proxy_port(15721);
        let saved: Vec<_> = PROXY_ENV_KEYS
            .iter()
            .map(|k| (*k, env::var(k).ok()))
            .collect();
        for key in PROXY_ENV_KEYS {
            env::remove_var(key);
        }

        let target = "https://api.anthropic.com/v1/messages";
        assert_eq!(effective_upstream_proxy(target), None);

        env::set_var("HTTPS_PROXY", "http://user:p%40ss%231@127.0.0.1:7890");
        let proxy = effective_upstream_proxy(target).expect("env proxy");
        let parsed = url::Url::parse(&proxy).unwrap();
        assert_eq!(parsed.host_str(), Some("127.0.0.1"));
        assert_eq!(parsed.port(), Some(7890));
        assert_eq!(percent_decode(parsed.username()), "user");
        assert_eq!(percent_decode(parsed.password().unwrap()), "p@ss#1");
        // HTTPS_PROXY does not apply to plain-http targets.
        assert_eq!(effective_upstream_proxy("http://plain.example/v1"), None);

        env::set_var("NO_PROXY", "anthropic.com");
        assert_eq!(effective_upstream_proxy(target), None);
        env::remove_var("NO_PROXY");

        // A proxy pointing back at CC Switch itself is ignored, as by reqwest.
        env::set_var("HTTPS_PROXY", "http://127.0.0.1:15721");
        assert_eq!(effective_upstream_proxy(target), None);

        env::set_var("ALL_PROXY", "socks5://127.0.0.1:1080");
        env::remove_var("HTTPS_PROXY");
        assert_eq!(
            effective_upstream_proxy(target).as_deref(),
            Some("socks5://127.0.0.1:1080")
        );

        for (key, value) in saved {
            match value {
                Some(v) => env::set_var(key, v),
                None => env::remove_var(key),
            }
        }
    }

    #[test]
    fn percent_decode_handles_escapes() {
        assert_eq!(percent_decode("p%40ss%231"), "p@ss#1");
        assert_eq!(percent_decode("user%40corp"), "user@corp");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode(&percent_encode("a@b:c/d%")), "a@b:c/d%");
    }

    #[test]
    fn test_mask_url() {
        assert_eq!(mask_url("http://127.0.0.1:7890"), "http://127.0.0.1:7890");
        assert_eq!(
            mask_url("http://user:pass@127.0.0.1:7890"),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            mask_url("socks5://admin:secret@proxy.example.com:1080"),
            "socks5://proxy.example.com:1080"
        );
        // 无端口的 URL 不应显示 ":?"
        assert_eq!(
            mask_url("http://proxy.example.com"),
            "http://proxy.example.com"
        );
        assert_eq!(
            mask_url("https://user:pass@proxy.example.com"),
            "https://proxy.example.com"
        );
    }

    #[test]
    fn test_mask_url_does_not_panic_on_multibyte_boundary() {
        // 一个无法被 Url::parse 解析、且在字节 20 处正好切在多字节字符中间的字符串。
        // 回归 https://github.com/farion1231/cc-switch 的 mask_url 越界 panic。
        let bad = "这是一个无效的代理地址不能解析";
        assert!(bad.len() > 20 && !bad.is_char_boundary(20));
        let masked = mask_url(bad);
        assert!(masked.ends_with("..."));
    }

    #[test]
    fn mask_url_fallback_strips_credentials() {
        let masked = mask_url("::not a url user:hunter2@host");
        assert!(!masked.contains("hunter2"), "{masked}");
    }

    #[tokio::test]
    async fn no_redirect_client_returns_3xx_without_following() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/next\r\n\
                     Content-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let client = build_no_redirect_client(None).unwrap();
        let resp = client
            .get(format!("http://127.0.0.1:{port}/start"))
            .header("x-api-key", "secret")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::FOUND);
        assert!(resp.url().path().ends_with("/start"));
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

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

        // 其他 loopback 端口不应该被跳过（允许使用其他本地代理工具）
        assert!(!proxy_points_to_loopback("http://127.0.0.1:7890"));
        assert!(!proxy_points_to_loopback("socks5://localhost:1080"));

        // 非 loopback 地址不应该被跳过
        assert!(!proxy_points_to_loopback("http://192.168.1.10:7890"));
        assert!(!proxy_points_to_loopback("http://192.168.1.10:15721"));
    }

    #[test]
    fn test_system_proxy_points_to_loopback() {
        let _guard = env_lock().lock().unwrap_or_else(|e| e.into_inner());

        // 设置 CC Switch 代理端口
        set_proxy_port(15721);

        let keys = [
            "HTTP_PROXY",
            "http_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
        ];

        for key in &keys {
            std::env::remove_var(key);
        }

        // 指向 CC Switch 端口的代理应该被跳过
        std::env::set_var("HTTP_PROXY", "http://127.0.0.1:15721");
        assert!(system_proxy_points_to_loopback());

        // 指向其他端口的本地代理不应该被跳过
        std::env::set_var("HTTP_PROXY", "http://127.0.0.1:7890");
        assert!(!system_proxy_points_to_loopback());

        // 非 loopback 地址不应该被跳过
        std::env::set_var("HTTP_PROXY", "http://10.0.0.2:7890");
        assert!(!system_proxy_points_to_loopback());

        for key in &keys {
            std::env::remove_var(key);
        }
    }
}
