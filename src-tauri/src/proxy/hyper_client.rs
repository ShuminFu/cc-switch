//! Hyper-based HTTP client for proxy forwarding
//!
//! Uses raw TCP/TLS writes to preserve exact original header name casing.
//! Supports HTTP CONNECT tunneling through upstream proxies.
//! Falls back to hyper-util Client (title-case headers) when raw write is not feasible.

use super::ProxyError;
use bytes::Bytes;
use futures::{stream::Stream, StreamExt};
use http_body_util::BodyExt;
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::{client::legacy::Client, rt::TokioExecutor};
use std::sync::OnceLock;

/// Our own header case map: maps lowercase header name → original wire-casing bytes.
///
/// This is a backup mechanism independent of hyper's internal `HeaderCaseMap` (which is
/// `pub(crate)` and cannot be directly inspected or constructed from outside hyper).
///
/// Populated in `server.rs` by peeking at raw TCP bytes before hyper parses them.
/// Used in `send_request` to manually write headers with original casing when hyper's
/// own mechanism fails.
#[derive(Clone, Debug, Default)]
pub(crate) struct OriginalHeaderCases {
    /// Ordered list of (lowercase_name, original_wire_bytes) pairs.
    /// Multiple entries with the same name are allowed (for repeated headers).
    pub cases: Vec<(String, Vec<u8>)>,
}

impl OriginalHeaderCases {
    /// Parse raw HTTP request bytes (from TcpStream::peek) to extract original header casings.
    pub fn from_raw_bytes(buf: &[u8]) -> Self {
        let mut headers_buf = [httparse::EMPTY_HEADER; 128];
        let mut req = httparse::Request::new(&mut headers_buf);
        // We don't care if parsing is partial — we just want the header names we can get
        let _ = req.parse(buf);

        let mut cases = Vec::new();
        for header in req.headers.iter() {
            if header.name.is_empty() {
                break;
            }
            cases.push((
                header.name.to_ascii_lowercase(),
                header.name.as_bytes().to_vec(),
            ));
        }

        Self { cases }
    }
}

type HyperClient = Client<
    hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>,
    http_body_util::Full<Bytes>,
>;

/// Lazily-initialized hyper client with header-case preservation enabled.
fn global_hyper_client() -> &'static HyperClient {
    static CLIENT: OnceLock<HyperClient> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let mut http = hyper_util::client::legacy::connect::HttpConnector::new();
        http.enforce_http(false);
        http.set_connect_timeout(Some(RAW_CONNECT_TIMEOUT));
        let connector = HttpsConnectorBuilder::new()
            .with_tls_config(shared_tls_config().clone())
            .https_or_http()
            .enable_http1()
            .wrap_connector(http);

        Client::builder(TokioExecutor::new())
            .http1_preserve_header_case(true)
            .http1_title_case_headers(true)
            .build(connector)
    })
}

/// Unified response wrapper that can hold either a hyper or reqwest response.
///
/// The hyper variant is used for the main (direct) path with header-case preservation.
/// The reqwest variant is the fallback when an upstream HTTP/SOCKS5 proxy is configured.
pub enum ProxyResponse {
    Hyper(hyper::Response<hyper::body::Incoming>),
    Reqwest(reqwest::Response),
    Buffered {
        status: http::StatusCode,
        headers: http::HeaderMap,
        body: Bytes,
    },
    Streamed {
        status: http::StatusCode,
        headers: http::HeaderMap,
        stream: std::pin::Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>,
    },
}

impl ProxyResponse {
    pub fn buffered(status: http::StatusCode, headers: http::HeaderMap, body: Bytes) -> Self {
        Self::Buffered {
            status,
            headers,
            body,
        }
    }

    pub fn streamed(
        status: http::StatusCode,
        headers: http::HeaderMap,
        stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static,
    ) -> Self {
        Self::Streamed {
            status,
            headers,
            stream: Box::pin(stream),
        }
    }

    pub fn status(&self) -> http::StatusCode {
        match self {
            Self::Hyper(r) => r.status(),
            Self::Reqwest(r) => r.status(),
            Self::Buffered { status, .. } | Self::Streamed { status, .. } => *status,
        }
    }

    pub fn headers(&self) -> &http::HeaderMap {
        match self {
            Self::Hyper(r) => r.headers(),
            Self::Reqwest(r) => r.headers(),
            Self::Buffered { headers, .. } | Self::Streamed { headers, .. } => headers,
        }
    }

    /// Shortcut: extract `content-type` header value as `&str`.
    pub fn content_type(&self) -> Option<&str> {
        self.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
    }

    /// Check if the response is an SSE stream.
    pub fn is_sse(&self) -> bool {
        self.content_type()
            .map(|ct| ct.contains("text/event-stream"))
            .unwrap_or(false)
    }

    /// Check whether the response explicitly declares a JSON media type.
    pub fn is_json(&self) -> bool {
        self.content_type()
            .map(|content_type| {
                let media_type = content_type
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                media_type == "application/json" || media_type.ends_with("+json")
            })
            .unwrap_or(false)
    }

    /// Consume the response and collect the full body into `Bytes`.
    pub async fn bytes(self) -> Result<Bytes, ProxyError> {
        match self {
            Self::Hyper(r) => {
                let collected = r.into_body().collect().await.map_err(|e| {
                    ProxyError::ForwardFailed(format!("Failed to read response body: {e}"))
                })?;
                Ok(collected.to_bytes())
            }
            Self::Reqwest(r) => r.bytes().await.map_err(|e| {
                ProxyError::ForwardFailed(format!("Failed to read response body: {e}"))
            }),
            Self::Buffered { body, .. } => Ok(body),
            Self::Streamed { mut stream, .. } => {
                let mut body = bytes::BytesMut::new();
                while let Some(chunk) = stream.next().await {
                    let chunk = chunk.map_err(|e| {
                        ProxyError::ForwardFailed(format!("Failed to read response body: {e}"))
                    })?;
                    body.extend_from_slice(&chunk);
                }
                Ok(body.freeze())
            }
        }
    }

    /// Consume the response and return a byte-chunk stream (for SSE pass-through).
    pub fn bytes_stream(self) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
        use futures::StreamExt;

        match self {
            Self::Hyper(r) => {
                let body = r.into_body();
                let stream = futures::stream::unfold(body, |mut body| async {
                    match body.frame().await {
                        Some(Ok(frame)) => {
                            if let Ok(data) = frame.into_data() {
                                if data.is_empty() {
                                    Some((Ok(Bytes::new()), body))
                                } else {
                                    Some((Ok(data), body))
                                }
                            } else {
                                Some((Ok(Bytes::new()), body))
                            }
                        }
                        Some(Err(e)) => Some((Err(std::io::Error::other(e.to_string())), body)),
                        None => None,
                    }
                })
                .filter(|result| {
                    futures::future::ready(!matches!(result, Ok(ref b) if b.is_empty()))
                });
                Box::pin(stream)
                    as std::pin::Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>
            }
            Self::Reqwest(r) => {
                let stream = r
                    .bytes_stream()
                    .map(|r| r.map_err(|e| std::io::Error::other(e.to_string())));
                Box::pin(stream)
            }
            Self::Buffered { body, .. } => Box::pin(futures::stream::once(async move { Ok(body) }))
                as std::pin::Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>,
            Self::Streamed { stream, .. } => stream,
        }
    }
}

/// Send an HTTP request with header-case preservation.
///
/// Uses a two-tier strategy:
/// 1. Primary: raw HTTP/1.1 write via TLS stream with exact original header casing
///    (from `OriginalHeaderCases` captured by peek in server.rs), then hand off to
///    hyper for response parsing.
/// 2. Fallback: hyper-util Client with `title_case_headers(true)` when raw write
///    isn't feasible (e.g., missing original cases).
///
/// The caller is expected to include `Host` in the supplied `headers` at the
/// correct position.
///
/// `proxy_url`: optional upstream HTTP proxy URL (e.g. `http://127.0.0.1:7890`).
/// When set, the raw write path uses HTTP CONNECT tunneling through the proxy,
/// so header-case preservation works even when an upstream proxy is configured.
pub async fn send_request(
    uri: http::Uri,
    method: http::Method,
    headers: http::HeaderMap,
    original_extensions: http::Extensions,
    body: Vec<u8>,
    timeout: std::time::Duration,
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, ProxyError> {
    // Extract our own OriginalHeaderCases if available
    let original_cases = original_extensions.get::<OriginalHeaderCases>().cloned();
    let has_cases = original_cases
        .as_ref()
        .map(|c| !c.cases.is_empty())
        .unwrap_or(false);

    log::debug!(
        "[HyperClient] Sending request: uri={uri}, header_count={}, \
         has_host={}, has_original_cases={has_cases}, proxy={:?}",
        headers.len(),
        headers.contains_key(http::header::HOST),
        proxy_url,
    );

    if let Some(original_cases) = original_cases
        .as_ref()
        .filter(|cases| !cases.cases.is_empty())
    {
        // Primary path: use raw write + hyper handshake for exact header casing
        let result = tokio::time::timeout(
            timeout,
            send_raw_request(&uri, &method, &headers, original_cases, &body, proxy_url),
        )
        .await
        .map_err(|_| ProxyError::Timeout(format!("请求超时: {}s", timeout.as_secs())))?;

        match result {
            Ok(resp) => return Ok(resp),
            Err(e) => {
                if proxy_url.is_some() {
                    // Don't bypass configured proxy with direct connect fallback
                    return Err(e);
                }
                // 只有在请求字节尚未发出（连接/TLS 阶段失败）时才能安全重发；
                // 写入之后的失败（含响应解析失败）重发会导致非幂等 POST 被执行两次（重复计费）。
                if !is_pre_send_failure(&e) {
                    return Err(e);
                }
                log::warn!("[HyperClient] Raw write failed before sending, falling back to hyper-util: {e}");
                // Fall through to hyper-util Client
            }
        }
    }

    // Fallback: hyper-util Client (title-case headers, no proxy support)
    let mut req = http::Request::builder()
        .method(method)
        .uri(&uri)
        .body(http_body_util::Full::new(Bytes::from(body)))
        .map_err(|e| ProxyError::ForwardFailed(format!("Failed to build request: {e}")))?;

    *req.headers_mut() = headers;
    *req.extensions_mut() = original_extensions;

    let client = global_hyper_client();
    let resp = tokio::time::timeout(timeout, client.request(req))
        .await
        .map_err(|_| ProxyError::Timeout(format!("请求超时: {}s", timeout.as_secs())))?
        .map_err(|e| ProxyError::ForwardFailed(format!("上游请求失败: {e}")))?;

    Ok(ProxyResponse::Hyper(resp))
}

/// TCP or TLS stream returned by `connect_via_proxy`.
///
/// When the proxy URL uses `https://`, the connection to the proxy itself is
/// TLS-wrapped before sending the CONNECT request.  The enum lets
/// `send_raw_request` work with either variant generically.
enum ProxyStream {
    Tcp(tokio::net::TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<tokio::net::TcpStream>>),
}

impl tokio::io::AsyncRead for ProxyStream {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            ProxyStream::Tcp(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            ProxyStream::Tls(s) => std::pin::Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl tokio::io::AsyncWrite for ProxyStream {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.get_mut() {
            ProxyStream::Tcp(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            ProxyStream::Tls(s) => std::pin::Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            ProxyStream::Tcp(s) => std::pin::Pin::new(s).poll_flush(cx),
            ProxyStream::Tls(s) => std::pin::Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            ProxyStream::Tcp(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            ProxyStream::Tls(s) => std::pin::Pin::new(s).poll_shutdown(cx),
        }
    }
}

/// 解析 HTTP 状态行中的状态码
fn parse_status_code(status_line: &str) -> Option<u16> {
    status_line.split_whitespace().nth(1)?.parse().ok()
}

/// raw 路径的失败是否发生在请求字节写出之前（可安全回退重发）
/// 原始路径的连接与 TLS 握手超时（PRX-13）。
const RAW_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

fn is_pre_send_failure(e: &ProxyError) -> bool {
    match e {
        ProxyError::ForwardFailed(msg) => {
            msg.starts_with("TCP connect failed")
                || msg.starts_with("Invalid server name")
                || msg.starts_with("TLS handshake failed")
        }
        _ => false,
    }
}

/// Send request via raw TCP/TLS with exact original header casing.
///
/// When `proxy_url` is provided, establishes an HTTP CONNECT tunnel through
/// the proxy first, then performs TLS + raw write through the tunnel.
/// This preserves header casing even when an upstream proxy is configured.
async fn send_raw_request(
    uri: &http::Uri,
    method: &http::Method,
    headers: &http::HeaderMap,
    original_cases: &OriginalHeaderCases,
    body: &[u8],
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, ProxyError> {
    let scheme = uri.scheme_str().unwrap_or("https");
    let host = uri
        .host()
        .ok_or_else(|| ProxyError::ForwardFailed("URI has no host".into()))?;
    let port = uri
        .port_u16()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    let path_and_query = uri.path_and_query().map(|pq| pq.as_str()).unwrap_or("/");

    // Build raw HTTP request bytes
    let raw = Bytes::from(build_raw_request(
        method,
        path_and_query,
        headers,
        original_cases,
        body,
    ));

    // 先复用连接池中的空闲连接（PRX-13）。只有请求字节确实没有写出
    // （`try_send_request` 把请求交还）时才换下一条连接，避免重复发送非幂等 POST。
    let key = raw_pool_key(scheme, host, port, proxy_url);
    while let Some(mut conn) = raw_pool_checkout(&key) {
        set_pending(&conn.pending, raw.clone());
        match conn.sender.try_send_request(dummy_request(method)?).await {
            Ok(resp) => {
                raw_pool_checkin(&key, conn);
                return Ok(ProxyResponse::Hyper(resp));
            }
            Err(mut err) => {
                if err.take_message().is_some() {
                    log::debug!(
                        "[HyperClient] pooled connection unusable, trying another: {}",
                        err.error()
                    );
                    take_pending(&conn.pending);
                    continue;
                }
                return Err(ProxyError::ForwardFailed(format!(
                    "Response parse failed: {}",
                    err.error()
                )));
            }
        }
    }

    // Establish TCP connection — either direct or through HTTP CONNECT proxy
    // 连接（含 CONNECT 隧道）与随后的 TLS 握手各自受 RAW_CONNECT_TIMEOUT 约束，
    // 避免黑洞 IP 让请求挂在系统默认的 TCP 超时（可达数分钟，PRX-13）。
    let stream = if let Some(proxy) = proxy_url {
        tokio::time::timeout(RAW_CONNECT_TIMEOUT, connect_via_proxy(proxy, host, port))
            .await
            .map_err(|_| {
                ProxyError::ForwardFailed(format!(
                    "TCP connect failed: proxy tunnel timed out after {}s",
                    RAW_CONNECT_TIMEOUT.as_secs()
                ))
            })??
    } else {
        ProxyStream::Tcp(
            tokio::time::timeout(
                RAW_CONNECT_TIMEOUT,
                tokio::net::TcpStream::connect((host, port)),
            )
            .await
            .map_err(|_| {
                ProxyError::ForwardFailed(format!(
                    "TCP connect failed: timed out after {}s",
                    RAW_CONNECT_TIMEOUT.as_secs()
                ))
            })?
            .map_err(|e| ProxyError::ForwardFailed(format!("TCP connect failed: {e}")))?,
        )
    };

    if scheme == "https" {
        let tls_connector = global_tls_connector();
        let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
            .map_err(|e| ProxyError::ForwardFailed(format!("Invalid server name: {e}")))?;
        let tls_stream = tokio::time::timeout(
            RAW_CONNECT_TIMEOUT,
            tls_connector.connect(server_name, stream),
        )
        .await
        .map_err(|_| {
            ProxyError::ForwardFailed(format!(
                "TLS handshake failed: timed out after {}s",
                RAW_CONNECT_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|e| ProxyError::ForwardFailed(format!("TLS handshake failed: {e}")))?;
        send_on_new_connection(tls_stream, &key, method, raw).await
    } else {
        send_on_new_connection(stream, &key, method, raw).await
    }
}

/// Establish a connection through an HTTP CONNECT proxy tunnel.
///
/// 1. Connect TCP to the proxy server (TLS-wrapped when `https://` proxy)
/// 2. Send `CONNECT host:port HTTP/1.1` with optional `Proxy-Authorization`
/// 3. Read the proxy's 200 response (407 → `AuthError`)
/// 4. Return the tunneled stream (ready for target TLS handshake + raw write)
async fn connect_via_proxy(
    proxy_url: &str,
    target_host: &str,
    target_port: u16,
) -> Result<ProxyStream, ProxyError> {
    use base64::Engine;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let parsed = url::Url::parse(proxy_url)
        .map_err(|e| ProxyError::ForwardFailed(format!("Invalid proxy URL: {e}")))?;

    let proxy_host = parsed
        .host_str()
        .ok_or_else(|| ProxyError::ForwardFailed("Proxy URL has no host".into()))?;
    let proxy_port = parsed
        .port()
        .unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 });

    // Build Proxy-Authorization header if credentials are present
    let proxy_auth = if !parsed.username().is_empty() {
        let password = parsed.password().unwrap_or("");
        let credentials = format!("{}:{}", parsed.username(), password);
        let encoded = base64::engine::general_purpose::STANDARD.encode(credentials);
        Some(format!("Proxy-Authorization: Basic {encoded}\r\n"))
    } else {
        None
    };

    // Connect to the proxy
    let tcp = tokio::net::TcpStream::connect((proxy_host, proxy_port))
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("Proxy TCP connect failed: {e}")))?;

    // Wrap with TLS if the proxy URL uses https://
    let mut stream: ProxyStream = if parsed.scheme() == "https" {
        let tls_connector = global_tls_connector();
        let server_name = rustls::pki_types::ServerName::try_from(proxy_host.to_string())
            .map_err(|e| ProxyError::ForwardFailed(format!("Invalid proxy server name: {e}")))?;
        let tls_stream = tls_connector
            .connect(server_name, tcp)
            .await
            .map_err(|e| ProxyError::ForwardFailed(format!("Proxy TLS handshake failed: {e}")))?;
        ProxyStream::Tls(Box::new(tls_stream))
    } else {
        ProxyStream::Tcp(tcp)
    };

    // Send CONNECT request
    let mut connect_req = format!(
        "CONNECT {target_host}:{target_port} HTTP/1.1\r\n\
         Host: {target_host}:{target_port}\r\n"
    );
    if let Some(auth) = &proxy_auth {
        connect_req.push_str(auth);
    }
    connect_req.push_str("\r\n");

    stream
        .write_all(connect_req.as_bytes())
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("CONNECT write failed: {e}")))?;
    stream
        .flush()
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("CONNECT flush failed: {e}")))?;

    // Read the proxy's response status line
    let mut reader = BufReader::new(&mut stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("CONNECT read failed: {e}")))?;

    // Expect "HTTP/1.1 200 ..." or "HTTP/1.0 200 ..."；状态码按数字解析，
    // 兼容没有 reason phrase 的 "HTTP/1.1 200\r\n"（PRX-14）
    let connect_status = parse_status_code(&status_line);
    if !connect_status.is_some_and(|c| (200..300).contains(&c)) {
        if connect_status == Some(407) {
            return Err(ProxyError::AuthError(format!(
                "Proxy authentication required (407): {}",
                status_line.trim()
            )));
        }
        return Err(ProxyError::ForwardFailed(format!(
            "Proxy CONNECT rejected: {}",
            status_line.trim()
        )));
    }

    // Drain remaining response headers (until empty line)
    loop {
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .await
            .map_err(|e| ProxyError::ForwardFailed(format!("CONNECT header read: {e}")))?;
        if line.trim().is_empty() {
            break;
        }
    }
    // BufReader might have buffered data; drop it to get raw stream back.
    // Since CONNECT response is headers-only (no body), and we read until \r\n\r\n,
    // the BufReader buffer should be empty at this point.
    drop(reader);

    log::debug!(
        "[HyperClient] CONNECT tunnel established via {proxy_host}:{proxy_port} -> {target_host}:{target_port}"
    );

    Ok(stream)
}

/// 所有上游路径（reqwest、hyper 客户端、原始 CONNECT 隧道）共用的 TLS 配置（PRX-12）。
///
/// 同时加载 webpki 根证书与系统原生证书，使安装在系统钥匙串中的企业 / 代理
/// MITM CA（如 Clash、mitmproxy）在三条路径上都被信任。
pub(crate) fn shared_tls_config() -> &'static rustls::ClientConfig {
    static CONFIG: OnceLock<rustls::ClientConfig> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let mut root_store = rustls::RootCertStore::empty();
        // Baseline: Mozilla/webpki roots
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        // Native system certs (includes user-installed proxy CAs)
        let native = rustls_native_certs::load_native_certs();
        let (added, _errors) = root_store.add_parsable_certificates(native.certs);
        log::debug!("[TLS] shared root store: webpki + {added} native certs");
        // 显式指定 ring：依赖树同时启用了 ring 与 aws-lc-rs 时，
        // `ClientConfig::builder()` 依赖进程级默认 provider，测试等未安装时会 panic。
        rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(root_store)
        .with_no_client_auth()
    })
}

/// Lazily-initialized TLS connector for raw connections.
fn global_tls_connector() -> &'static tokio_rustls::TlsConnector {
    static CONNECTOR: OnceLock<tokio_rustls::TlsConnector> = OnceLock::new();
    CONNECTOR.get_or_init(|| {
        tokio_rustls::TlsConnector::from(std::sync::Arc::new(shared_tls_config().clone()))
    })
}

/// Build raw HTTP/1.1 request bytes with original header casing.
fn build_raw_request(
    method: &http::Method,
    path_and_query: &str,
    headers: &http::HeaderMap,
    original_cases: &OriginalHeaderCases,
    body: &[u8],
) -> Vec<u8> {
    let mut raw = Vec::with_capacity(4096 + body.len());

    // Request line
    raw.extend_from_slice(method.as_str().as_bytes());
    raw.extend_from_slice(b" ");
    raw.extend_from_slice(path_and_query.as_bytes());
    raw.extend_from_slice(b" HTTP/1.1\r\n");

    // Headers with original casing, emitted in original wire order.
    //
    // Strategy:
    // 1. Walk `original_cases.cases` in order — this preserves the exact
    //    header sequence the client sent.  For each entry, emit the stored
    //    original-casing name plus the current value from `headers` (the
    //    proxy may have rewritten the value, e.g. Authorization).
    //    Repeated headers with the same name are handled by tracking a
    //    per-name value cursor so we step through `get_all()` in order.
    // 2. After the original headers, append any headers that exist in
    //    `headers` but were not present in the original request (i.e. added
    //    by the proxy).  These are emitted in lowercase.
    //
    // This replaces the old `for name in headers.keys()` loop which iterated
    // in hash-map order, destroying the original header sequence.
    let mut emitted: std::collections::HashSet<String> =
        std::collections::HashSet::with_capacity(original_cases.cases.len());
    // Per-name cursor: how many values we have already emitted for each name.
    let mut value_cursor: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(original_cases.cases.len());

    for (lower_name, orig_name_bytes) in &original_cases.cases {
        if let Ok(header_name) = http::header::HeaderName::from_bytes(lower_name.as_bytes()) {
            let all_values: Vec<_> = headers.get_all(&header_name).iter().collect();
            let cursor = value_cursor.entry(lower_name.clone()).or_insert(0);
            if let Some(value) = all_values.get(*cursor) {
                raw.extend_from_slice(orig_name_bytes);
                raw.extend_from_slice(b": ");
                raw.extend_from_slice(value.as_bytes());
                raw.extend_from_slice(b"\r\n");
                *cursor += 1;
                emitted.insert(lower_name.clone());
            }
        }
    }

    // Append proxy-added headers (not present in the original request).
    for name in headers.keys() {
        let lower = name.as_str().to_ascii_lowercase();
        if !emitted.contains(&lower) {
            for value in headers.get_all(name) {
                raw.extend_from_slice(name.as_str().as_bytes());
                raw.extend_from_slice(b": ");
                raw.extend_from_slice(value.as_bytes());
                raw.extend_from_slice(b"\r\n");
            }
            emitted.insert(lower);
        }
    }

    // Add Content-Length if not already present
    if !headers.contains_key(http::header::CONTENT_LENGTH) {
        raw.extend_from_slice(b"Content-Length: ");
        raw.extend_from_slice(body.len().to_string().as_bytes());
        raw.extend_from_slice(b"\r\n");
    }

    // End of headers + body
    raw.extend_from_slice(b"\r\n");
    raw.extend_from_slice(body);

    raw
}

type RawSender = hyper::client::conn::http1::SendRequest<http_body_util::Full<Bytes>>;
type PendingSlot = std::sync::Arc<std::sync::Mutex<Option<Bytes>>>;

/// 连接池中的一条 raw 连接：hyper 的发送端 + 下一次要写出的原始请求字节槽。
struct PooledRawConn {
    sender: RawSender,
    pending: PendingSlot,
    idle_since: std::time::Instant,
}

/// 空闲连接最长保留时间（PRX-13）
const RAW_POOL_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
/// 每个 (scheme, host, port, proxy) 最多保留的空闲连接数
const RAW_POOL_MAX_PER_KEY: usize = 4;

fn raw_pool() -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<PooledRawConn>>> {
    static POOL: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Vec<PooledRawConn>>>,
    > = std::sync::OnceLock::new();
    POOL.get_or_init(Default::default)
}

fn raw_pool_key(scheme: &str, host: &str, port: u16, proxy_url: Option<&str>) -> String {
    format!("{scheme}://{host}:{port}|{}", proxy_url.unwrap_or(""))
}

/// 取出一条空闲且可用的连接；顺带清理已关闭或闲置过久的连接。
/// 响应体尚未读完的连接（`is_ready() == false`）留在池中，读完后即可复用。
fn raw_pool_checkout(key: &str) -> Option<PooledRawConn> {
    let mut pool = raw_pool().lock().unwrap_or_else(|e| e.into_inner());
    let entries = pool.get_mut(key)?;
    entries.retain(|c| !c.sender.is_closed() && c.idle_since.elapsed() < RAW_POOL_IDLE_TIMEOUT);
    let idx = entries.iter().position(|c| c.sender.is_ready())?;
    Some(entries.swap_remove(idx))
}

fn raw_pool_checkin(key: &str, mut conn: PooledRawConn) {
    if conn.sender.is_closed() {
        return;
    }
    conn.idle_since = std::time::Instant::now();
    let mut pool = raw_pool().lock().unwrap_or_else(|e| e.into_inner());
    let entries = pool.entry(key.to_string()).or_default();
    if entries.len() < RAW_POOL_MAX_PER_KEY {
        entries.push(conn);
    }
}

fn set_pending(slot: &PendingSlot, raw: Bytes) {
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(raw);
}

fn take_pending(slot: &PendingSlot) -> Option<Bytes> {
    slot.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// hyper 编码的占位请求：其字节被 [`RawWriter`] 丢弃，换成我们的原始请求字节。
/// 方法必须与真实请求一致，hyper 据此判断响应是否带 body（如 HEAD）。
fn dummy_request(
    method: &http::Method,
) -> Result<http::Request<http_body_util::Full<Bytes>>, ProxyError> {
    http::Request::builder()
        .method(method.clone())
        .uri("/")
        .body(http_body_util::Full::new(Bytes::new()))
        .map_err(|e| ProxyError::ForwardFailed(format!("Build dummy request: {e}")))
}

/// 在新建的连接上发送请求；成功后把连接放回池中以便复用。
async fn send_on_new_connection<S>(
    stream: S,
    key: &str,
    method: &http::Method,
    raw: Bytes,
) -> Result<ProxyResponse, ProxyError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let pending: PendingSlot = Default::default();
    let io = hyper_util::rt::TokioIo::new(RawWriter::new(stream, pending.clone()));

    let (mut sender, conn) = hyper::client::conn::http1::Builder::new()
        .preserve_header_case(true)
        .handshake::<_, http_body_util::Full<Bytes>>(io)
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("Handshake failed: {e}")))?;

    // Spawn the connection driver (reads responses from the stream)
    tokio::spawn(async move {
        if let Err(e) = conn.await {
            log::debug!("[HyperClient] raw conn driver error: {e}");
        }
    });

    set_pending(&pending, raw);
    let resp = sender
        .send_request(dummy_request(method)?)
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("Response parse failed: {e}")))?;

    raw_pool_checkin(
        key,
        PooledRawConn {
            sender,
            pending,
            idle_since: std::time::Instant::now(),
        },
    );
    Ok(ProxyResponse::Hyper(resp))
}

/// hyper 写出占位请求时，改为写出 `pending` 中的原始请求字节（保留原始头部大小写与顺序），
/// 并丢弃 hyper 自己编码的字节；读取原样透传，hyper 负责解析响应与 keep-alive。
///
/// 每次请求只有一次 `pending`，因此同一条连接可以按顺序承载多次请求（PRX-13）。
struct RawWriter<S> {
    inner: S,
    pending: PendingSlot,
    in_flight: Option<(Bytes, usize)>,
}

impl<S> RawWriter<S> {
    fn new(inner: S, pending: PendingSlot) -> Self {
        Self {
            inner,
            pending,
            in_flight: None,
        }
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> RawWriter<S> {
    /// 把待发送的原始字节写完；未写完时返回 Pending/错误。
    fn poll_drain(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        use std::task::Poll;
        if self.in_flight.is_none() {
            if let Some(bytes) = take_pending(&self.pending) {
                self.in_flight = Some((bytes, 0));
            }
        }
        while let Some((bytes, offset)) = self.in_flight.as_mut() {
            if *offset >= bytes.len() {
                self.in_flight = None;
                break;
            }
            match std::pin::Pin::new(&mut self.inner).poll_write(cx, &bytes[*offset..]) {
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(std::io::ErrorKind::WriteZero.into()));
                }
                Poll::Ready(Ok(n)) => *offset += n,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => return Poll::Pending,
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for RawWriter<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for RawWriter<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        // 先写出原始请求字节，再假装 hyper 的占位字节已写出
        match self.get_mut().poll_drain(cx) {
            std::task::Poll::Ready(Ok(())) => std::task::Poll::Ready(Ok(buf.len())),
            std::task::Poll::Ready(Err(e)) => std::task::Poll::Ready(Err(e)),
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let this = self.get_mut();
        match this.poll_drain(cx) {
            std::task::Poll::Ready(Ok(())) => std::pin::Pin::new(&mut this.inner).poll_flush(cx),
            other => other,
        }
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal HTTP/1.1 keep-alive server: answers every request with `ok:<n>` and
    /// records the received header lines so the test can check header casing.
    async fn spawn_keepalive_server() -> (
        std::net::SocketAddr,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let accepts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (accepts2, seen2) = (accepts.clone(), seen.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let n = accepts2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let seen = seen2.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let mut served = 0usize;
                    loop {
                        while let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..end]).to_string();
                            let len = head
                                .lines()
                                .find_map(|l| {
                                    l.to_ascii_lowercase()
                                        .strip_prefix("content-length:")
                                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                                })
                                .unwrap_or(0);
                            if buf.len() < end + 4 + len {
                                break;
                            }
                            buf.drain(..end + 4 + len);
                            seen.lock().unwrap().push(head);
                            served += 1;
                            let body = format!("ok:{n}:{served}");
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                                body.len()
                            );
                            if sock.write_all(resp.as_bytes()).await.is_err() {
                                return;
                            }
                        }
                        match sock.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(k) => buf.extend_from_slice(&chunk[..k]),
                        }
                    }
                });
            }
        });
        (addr, accepts, seen)
    }

    fn cased_headers(addr: std::net::SocketAddr) -> (http::HeaderMap, http::Extensions) {
        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::HOST, addr.to_string().parse().unwrap());
        headers.insert("x-api-key", "k".parse().unwrap());
        let mut ext = http::Extensions::new();
        ext.insert(OriginalHeaderCases {
            cases: vec![
                ("host".into(), b"Host".to_vec()),
                ("x-api-key".into(), b"X-Api-KEY".to_vec()),
            ],
        });
        (headers, ext)
    }

    #[tokio::test]
    async fn raw_path_reuses_keepalive_connections() {
        let (addr, accepts, seen) = spawn_keepalive_server().await;
        let uri: http::Uri = format!("http://{addr}/v1/messages").parse().unwrap();
        for i in 0..50 {
            let (headers, ext) = cased_headers(addr);
            let resp = send_request(
                uri.clone(),
                http::Method::POST,
                headers,
                ext,
                format!("{{\"i\":{i}}}").into_bytes(),
                std::time::Duration::from_secs(5),
                None,
            )
            .await
            .expect("request");
            assert_eq!(resp.status(), http::StatusCode::OK);
            let body = resp.bytes().await.expect("body");
            assert!(String::from_utf8_lossy(&body).starts_with("ok:"));
        }
        let connections = accepts.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            connections < 5,
            "expected reuse, got {connections} connections"
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 50, "every request reached the server once");
        assert!(
            seen.iter().all(|h| h.contains("X-Api-KEY: k")),
            "original header casing kept on reused connections"
        );
    }

    #[tokio::test]
    async fn server_closing_after_each_response_never_fails_a_request() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        match sock.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(k) => buf.extend_from_slice(&chunk[..k]),
                        }
                    }
                    // Keep-alive response, then close the socket anyway (like a
                    // relay whose idle timeout is shorter than ours).
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        let uri: http::Uri = format!("http://{addr}/x").parse().unwrap();
        for _ in 0..20 {
            let (headers, ext) = cased_headers(addr);
            let resp = send_request(
                uri.clone(),
                http::Method::GET,
                headers,
                ext,
                Vec::new(),
                std::time::Duration::from_secs(5),
                None,
            )
            .await
            .expect("request on a closed pooled connection must not fail");
            assert_eq!(&resp.bytes().await.unwrap()[..], b"ok");
        }
    }

    #[tokio::test]
    async fn concurrent_raw_requests_each_get_their_own_response() {
        let (addr, _accepts, seen) = spawn_keepalive_server().await;
        let uri: http::Uri = format!("http://{addr}/x").parse().unwrap();
        let mut tasks = Vec::new();
        for _ in 0..12 {
            let uri = uri.clone();
            tasks.push(tokio::spawn(async move {
                let (headers, ext) = cased_headers(addr);
                let resp = send_request(
                    uri,
                    http::Method::POST,
                    headers,
                    ext,
                    b"{}".to_vec(),
                    std::time::Duration::from_secs(5),
                    None,
                )
                .await
                .expect("request");
                resp.bytes().await.expect("body")
            }));
        }
        for t in tasks {
            assert!(String::from_utf8_lossy(&t.await.unwrap()).starts_with("ok:"));
        }
        assert_eq!(seen.lock().unwrap().len(), 12);
    }

    #[test]
    fn connect_status_line_parsing() {
        assert_eq!(parse_status_code("HTTP/1.1 200\r\n"), Some(200));
        assert_eq!(
            parse_status_code("HTTP/1.0 200 Connection established\r\n"),
            Some(200)
        );
        assert_eq!(
            parse_status_code("HTTP/1.1 407 Proxy Auth Required"),
            Some(407)
        );
        assert_eq!(parse_status_code("garbage"), None);
    }

    #[test]
    fn only_pre_send_failures_allow_fallback() {
        let f = |m: &str| ProxyError::ForwardFailed(m.to_string());
        assert!(is_pre_send_failure(&f("TCP connect failed: refused")));
        assert!(is_pre_send_failure(&f("TLS handshake failed: x")));
        assert!(!is_pre_send_failure(&f("Write failed: broken pipe")));
        assert!(!is_pre_send_failure(&f("Response parse failed: garbage")));
        assert!(!is_pre_send_failure(&ProxyError::Timeout("t".into())));
    }

    fn buffered_with_content_type(content_type: Option<&str>) -> ProxyResponse {
        let mut headers = http::HeaderMap::new();
        if let Some(content_type) = content_type {
            headers.insert(
                http::header::CONTENT_TYPE,
                http::HeaderValue::from_str(content_type).unwrap(),
            );
        }
        ProxyResponse::buffered(http::StatusCode::OK, headers, Bytes::new())
    }

    #[test]
    fn json_content_type_detection_accepts_json_suffixes() {
        assert!(buffered_with_content_type(Some("application/json; charset=utf-8")).is_json());
        assert!(buffered_with_content_type(Some("application/problem+json")).is_json());
        assert!(!buffered_with_content_type(Some("text/event-stream")).is_json());
        assert!(!buffered_with_content_type(None).is_json());
    }
}
