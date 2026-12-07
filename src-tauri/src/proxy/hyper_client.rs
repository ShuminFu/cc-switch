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
use std::time::{Duration, Instant};

/// Connect timeout for the raw write path's TCP connections (direct and to an
/// upstream CONNECT proxy). Matches reqwest's `connect_timeout` in `http_client.rs`.
const RAW_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Most header lines accepted in an upstream proxy's CONNECT response (after
/// the status line, not counting the terminating blank line).
const CONNECT_RESPONSE_MAX_HEADER_LINES: usize = 100;

/// Most bytes accepted for an upstream proxy's whole CONNECT response head
/// (status line, header lines and the terminating blank line).
const CONNECT_RESPONSE_MAX_BYTES: u64 = 16 * 1024;

/// How far the raw write path got before it failed.
///
/// Decides whether the request may be replayed through the hyper-util fallback:
/// once any byte of the request may have reached the upstream, a second send
/// could make the upstream process (and bill) the same request twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawStage {
    /// Nothing was written to the upstream yet: URI validation, CONNECT tunnel,
    /// TCP connect (error or timeout), server-name validation, TLS handshake.
    BeforeWrite,
    /// The request was (possibly partially) written: write, flush, or the
    /// response handshake/parse. A partial write is conservatively treated as
    /// written.
    AfterWrite,
}

/// Error from [`send_raw_request`], tagged with the stage it happened in.
#[derive(Debug)]
struct RawSendError {
    stage: RawStage,
    error: ProxyError,
}

impl RawSendError {
    fn before_write(error: ProxyError) -> Self {
        Self {
            stage: RawStage::BeforeWrite,
            error,
        }
    }

    fn after_write(error: ProxyError) -> Self {
        Self {
            stage: RawStage::AfterWrite,
            error,
        }
    }
}

/// Whether a raw-path failure may be retried through the hyper-util fallback.
///
/// Only errors that happened before any request byte was written may fall back,
/// and never when an upstream proxy is configured (the fallback client would
/// bypass it with a direct connection).
fn raw_error_allows_fallback(stage: RawStage, upstream_proxy_configured: bool) -> bool {
    stage == RawStage::BeforeWrite && !upstream_proxy_configured
}

fn request_timeout_error(timeout: Duration) -> ProxyError {
    ProxyError::Timeout(format!("请求超时: {}s", timeout.as_secs()))
}

/// Strip the brackets `url::Url::host_str` and `http::Uri::host` keep around
/// an IPv6 literal (`[::1]` → `::1`).
///
/// Socket connects and TLS server names need the bare address; the CONNECT
/// request line and the `Host` header keep the bracketed form.
fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host)
}

/// `Proxy-Authorization` value (`Basic …`) for the userinfo of an upstream
/// proxy URL, or `None` when the URL carries no credentials.
///
/// `url::Url::username()`/`password()` return the percent-encoded form, and the
/// settings UI builds the URL through the WHATWG `URL` setters, which encode
/// characters such as `@ : / # ?` and non-ASCII. Decode them like reqwest does
/// for the same URL, so every client sends the credentials the user typed.
fn proxy_basic_auth(parsed: &url::Url) -> Option<String> {
    use base64::Engine;
    use percent_encoding::percent_decode_str;

    if parsed.username().is_empty() && parsed.password().is_none() {
        return None;
    }
    let username = percent_decode_str(parsed.username()).decode_utf8_lossy();
    let password = percent_decode_str(parsed.password().unwrap_or("")).decode_utf8_lossy();
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
    Some(format!("Basic {encoded}"))
}

/// Status code of a CONNECT response status line (`HTTP/1.x <code> [reason]`).
///
/// The reason phrase is optional (some proxies omit it), and any 2xx means the
/// tunnel is up. Returns `None` when the line is not an HTTP/1.x status line.
fn parse_connect_status(line: &str) -> Option<u16> {
    let mut parts = line.split_ascii_whitespace();
    if !parts.next()?.starts_with("HTTP/1.") {
        return None;
    }
    let code = parts.next()?;
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    code.parse().ok()
}

/// `TcpStream::connect` bounded by [`RAW_CONNECT_TIMEOUT`].
async fn connect_tcp_with_timeout(
    host: &str,
    port: u16,
    what: &str,
) -> Result<tokio::net::TcpStream, ProxyError> {
    match tokio::time::timeout(
        RAW_CONNECT_TIMEOUT,
        tokio::net::TcpStream::connect((host, port)),
    )
    .await
    {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(e)) => Err(ProxyError::ForwardFailed(format!(
            "{what} connect failed: {e}"
        ))),
        Err(_) => Err(ProxyError::Timeout(format!(
            "{what} connect timed out after {}s",
            RAW_CONNECT_TIMEOUT.as_secs()
        ))),
    }
}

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
        let connector = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .build();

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
/// 2. Fallback: hyper-util Client with `title_case_headers(true)` when no upstream
///    proxy is configured and either no original cases were captured or the raw
///    path failed before writing any request byte.
///    Errors after the request was written are never replayed.
///
/// `timeout` bounds the whole call: the fallback only gets what the raw attempt
/// left of it.
///
/// The caller is expected to include `Host` in the supplied `headers` at the
/// correct position.
///
/// `proxy_url`: optional upstream HTTP proxy URL (e.g. `http://127.0.0.1:7890`).
/// When set, the raw write path uses HTTP CONNECT tunneling through the proxy,
/// so header-case preservation works even when an upstream proxy is configured.
/// The raw path is then always taken (lowercase header names when nothing was
/// captured), because the fallback client would bypass the proxy.
pub async fn send_request(
    uri: http::Uri,
    method: http::Method,
    headers: http::HeaderMap,
    original_extensions: http::Extensions,
    body: Vec<u8>,
    timeout: Duration,
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, ProxyError> {
    let started = Instant::now();

    // Extract our own OriginalHeaderCases if available
    let original_cases = original_extensions
        .get::<OriginalHeaderCases>()
        .filter(|cases| !cases.cases.is_empty())
        .cloned();
    let has_cases = original_cases.is_some();

    log::debug!(
        "[HyperClient] Sending request: uri={uri}, header_count={}, \
         has_host={}, has_original_cases={has_cases}, proxy={:?}",
        headers.len(),
        headers.contains_key(http::header::HOST),
        proxy_url,
    );

    // Only the raw path honours an upstream proxy (CONNECT tunnel); the hyper-util
    // fallback would connect directly. So with a proxy configured, take the raw
    // path even when nothing was captured, emitting every header name in lowercase.
    let raw_cases = match original_cases {
        Some(cases) => Some(cases),
        None if proxy_url.is_some() => Some(OriginalHeaderCases::default()),
        None => None,
    };

    if let Some(original_cases) = raw_cases.as_ref() {
        // Primary path: use raw write + hyper handshake for exact header casing
        let result = tokio::time::timeout(
            timeout,
            send_raw_request(&uri, &method, &headers, original_cases, &body, proxy_url),
        )
        .await
        .map_err(|_| request_timeout_error(timeout))?;

        match result {
            Ok(resp) => return Ok(resp),
            Err(RawSendError { stage, error }) => {
                // Don't bypass a configured proxy with a direct-connect fallback, and
                // never replay a request that may already have reached the upstream.
                if !raw_error_allows_fallback(stage, proxy_url.is_some()) {
                    log::debug!(
                        "[HyperClient] Raw request failed ({stage:?}), not falling back: {error}"
                    );
                    return Err(error);
                }
                log::warn!(
                    "[HyperClient] Raw request failed before writing, falling back to hyper-util: {error}"
                );
                // Fall through to hyper-util Client
            }
        }
    }

    // The fallback shares the caller's timeout budget with the raw attempt.
    let remaining = timeout.saturating_sub(started.elapsed());
    if remaining.is_zero() {
        return Err(request_timeout_error(timeout));
    }

    // Fallback: hyper-util Client (title-case headers, no proxy support). Never
    // reached with an upstream proxy: the raw path above handles those requests
    // and its errors never fall back.
    debug_assert!(proxy_url.is_none());
    let mut req = http::Request::builder()
        .method(method)
        .uri(&uri)
        .body(http_body_util::Full::new(Bytes::from(body)))
        .map_err(|e| ProxyError::ForwardFailed(format!("Failed to build request: {e}")))?;

    *req.headers_mut() = headers;
    *req.extensions_mut() = original_extensions;

    let client = global_hyper_client();
    let resp = tokio::time::timeout(remaining, client.request(req))
        .await
        .map_err(|_| request_timeout_error(timeout))?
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

/// Send request via raw TCP/TLS with exact original header casing.
///
/// When `proxy_url` is provided, establishes an HTTP CONNECT tunnel through
/// the proxy first, then performs TLS + raw write through the tunnel.
/// This preserves header casing even when an upstream proxy is configured.
///
/// Errors are tagged with the [`RawStage`] they happened in so the caller can
/// tell whether replaying the request is safe.
async fn send_raw_request(
    uri: &http::Uri,
    method: &http::Method,
    headers: &http::HeaderMap,
    original_cases: &OriginalHeaderCases,
    body: &[u8],
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, RawSendError> {
    let scheme = uri.scheme_str().unwrap_or("https");
    let host = uri.host().ok_or_else(|| {
        RawSendError::before_write(ProxyError::ForwardFailed("URI has no host".into()))
    })?;
    let port = uri
        .port_u16()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    let path_and_query = uri.path_and_query().map(|pq| pq.as_str()).unwrap_or("/");

    // Build raw HTTP request bytes
    let raw = build_raw_request(method, path_and_query, headers, original_cases, body);

    // Establish TCP connection — either direct or through HTTP CONNECT proxy.
    // `host` keeps an IPv6 literal's brackets, as the CONNECT line needs them.
    let stream = if let Some(proxy) = proxy_url {
        connect_via_proxy(proxy, host, port)
            .await
            .map_err(RawSendError::before_write)?
    } else {
        ProxyStream::Tcp(
            connect_tcp_with_timeout(strip_ipv6_brackets(host), port, "TCP")
                .await
                .map_err(RawSendError::before_write)?,
        )
    };

    if scheme == "https" {
        let tls_connector = global_tls_connector();
        let server_name =
            rustls::pki_types::ServerName::try_from(strip_ipv6_brackets(host).to_string())
                .map_err(|e| {
                    RawSendError::before_write(ProxyError::ForwardFailed(format!(
                        "Invalid server name: {e}"
                    )))
                })?;
        let tls_stream = tls_connector
            .connect(server_name, stream)
            .await
            .map_err(|e| {
                RawSendError::before_write(ProxyError::ForwardFailed(format!(
                    "TLS handshake failed: {e}"
                )))
            })?;

        write_raw_and_read_response(tls_stream, &raw, method).await
    } else {
        write_raw_and_read_response(stream, &raw, method).await
    }
}

/// Write the raw request bytes, then let hyper parse the response.
///
/// Every error from here on is [`RawStage::AfterWrite`]: even a failed
/// `write_all` may already have delivered part (or all) of the request.
async fn write_raw_and_read_response<S>(
    mut stream: S,
    raw: &[u8],
    method: &http::Method,
) -> Result<ProxyResponse, RawSendError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    use tokio::io::AsyncWriteExt;

    stream.write_all(raw).await.map_err(|e| {
        RawSendError::after_write(ProxyError::ForwardFailed(format!("Write failed: {e}")))
    })?;
    stream.flush().await.map_err(|e| {
        RawSendError::after_write(ProxyError::ForwardFailed(format!("Flush failed: {e}")))
    })?;

    let filtered = WriteFilter::new(stream);
    do_hyper_response(filtered, method.clone())
        .await
        .map_err(RawSendError::after_write)
}

/// Establish a connection through an HTTP CONNECT proxy tunnel.
///
/// 1. Connect TCP to the proxy server (TLS-wrapped when `https://` proxy)
/// 2. Send `CONNECT host:port HTTP/1.1` with optional `Proxy-Authorization`
/// 3. Read the proxy's 2xx response (407 → `AuthError`)
/// 4. Return the tunneled stream (ready for target TLS handshake + raw write)
///
/// `target_host` is used verbatim in the CONNECT line and `Host` header, so an
/// IPv6 literal must keep its brackets (`[::1]`).
async fn connect_via_proxy(
    proxy_url: &str,
    target_host: &str,
    target_port: u16,
) -> Result<ProxyStream, ProxyError> {
    use tokio::io::{AsyncWriteExt, BufReader};

    let parsed = url::Url::parse(proxy_url)
        .map_err(|e| ProxyError::ForwardFailed(format!("Invalid proxy URL: {e}")))?;

    let proxy_host = parsed
        .host_str()
        .map(strip_ipv6_brackets)
        .ok_or_else(|| ProxyError::ForwardFailed("Proxy URL has no host".into()))?;
    let proxy_port = parsed
        .port()
        .unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 });

    // Build Proxy-Authorization header if credentials are present.
    // Never log this value: it carries the decoded credentials.
    let proxy_auth = proxy_basic_auth(&parsed);

    // Connect to the proxy
    let tcp = connect_tcp_with_timeout(proxy_host, proxy_port, "Proxy TCP").await?;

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
        connect_req.push_str("Proxy-Authorization: ");
        connect_req.push_str(auth);
        connect_req.push_str("\r\n");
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

    // Read the proxy's response head. BufReader might buffer data past it; drop it
    // to get the raw stream back. A CONNECT response is headers-only (no body) and
    // the target does not speak first, so nothing beyond the head is expected.
    read_connect_response(BufReader::new(&mut stream)).await?;

    log::debug!(
        "[HyperClient] CONNECT tunnel established via {proxy_host}:{proxy_port} -> {target_host}:{target_port}"
    );

    Ok(stream)
}

/// Read and check an upstream proxy's CONNECT response head.
///
/// Any 2xx status establishes the tunnel; 407 → `AuthError`; anything else →
/// `ForwardFailed`. The remaining header lines are drained up to the blank line,
/// bounded by [`CONNECT_RESPONSE_MAX_HEADER_LINES`] and
/// [`CONNECT_RESPONSE_MAX_BYTES`].
async fn read_connect_response<R>(reader: R) -> Result<(), ProxyError>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    use tokio::io::AsyncReadExt;

    let mut limited = reader.take(CONNECT_RESPONSE_MAX_BYTES);

    let status_line = read_connect_response_line(&mut limited).await?;
    match parse_connect_status(&status_line) {
        Some(200..=299) => {}
        Some(407) => {
            return Err(ProxyError::AuthError(format!(
                "Proxy authentication required (407): {}",
                status_line.trim()
            )));
        }
        _ => {
            return Err(ProxyError::ForwardFailed(format!(
                "Proxy CONNECT rejected: {}",
                status_line.trim()
            )));
        }
    }

    // Drain the remaining response headers (until the blank line).
    for _ in 0..=CONNECT_RESPONSE_MAX_HEADER_LINES {
        let line = read_connect_response_line(&mut limited).await?;
        if line.trim().is_empty() {
            return Ok(());
        }
    }
    Err(ProxyError::ForwardFailed(format!(
        "Proxy CONNECT response has more than {CONNECT_RESPONSE_MAX_HEADER_LINES} header lines"
    )))
}

/// Read one `\n`-terminated line of a CONNECT response head.
///
/// Decoded lossily: header fields may carry non-UTF-8 bytes (obs-text, or a
/// reason phrase in a legacy charset), which must not fail the tunnel or hide
/// the status code.
async fn read_connect_response_line<R>(
    reader: &mut tokio::io::Take<R>,
) -> Result<String, ProxyError>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    use tokio::io::AsyncBufReadExt;

    let mut line = Vec::new();
    reader
        .read_until(b'\n', &mut line)
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("CONNECT read failed: {e}")))?;
    if line.ends_with(b"\n") {
        return Ok(String::from_utf8_lossy(&line).into_owned());
    }
    if reader.limit() == 0 {
        Err(ProxyError::ForwardFailed(format!(
            "Proxy CONNECT response head exceeds {CONNECT_RESPONSE_MAX_BYTES} bytes"
        )))
    } else {
        Err(ProxyError::ForwardFailed(
            "Proxy closed the connection during CONNECT".into(),
        ))
    }
}

/// Lazily-initialized TLS connector for raw connections.
///
/// Loads both webpki roots AND native system certificates so that
/// proxy MITM CAs (e.g. Clash, mitmproxy) installed in the system
/// keychain are trusted through the CONNECT tunnel.
fn global_tls_connector() -> &'static tokio_rustls::TlsConnector {
    static CONNECTOR: OnceLock<tokio_rustls::TlsConnector> = OnceLock::new();
    CONNECTOR.get_or_init(|| {
        let mut root_store = rustls::RootCertStore::empty();
        // Baseline: Mozilla/webpki roots
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        // Native system certs (includes user-installed proxy CAs)
        let native = rustls_native_certs::load_native_certs();
        let (added, _errors) = root_store.add_parsable_certificates(native.certs);
        log::debug!("[HyperClient] TLS root store: webpki + {added} native certs");
        let config = rustls::ClientConfig::builder()
            .with_root_certificates(root_store)
            .with_no_client_auth();
        tokio_rustls::TlsConnector::from(std::sync::Arc::new(config))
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

/// Use hyper's low-level client to parse the response on a stream where we've
/// already written the request.
///
/// `WriteFilter` discards any writes from hyper (it would try to send its own
/// request encoding), while passing reads through transparently.
async fn do_hyper_response<S>(
    stream: WriteFilter<S>,
    method: http::Method,
) -> Result<ProxyResponse, ProxyError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let io = hyper_util::rt::TokioIo::new(stream);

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

    // Send a dummy request through hyper — hyper will encode this and try to write it,
    // but WriteFilter discards all writes. Hyper will then read the response from the stream.
    let dummy_req = http::Request::builder()
        .method(method)
        .uri("/")
        .body(http_body_util::Full::new(Bytes::new()))
        .map_err(|e| ProxyError::ForwardFailed(format!("Build dummy request: {e}")))?;

    let resp = sender
        .send_request(dummy_req)
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("Response parse failed: {e}")))?;

    Ok(ProxyResponse::Hyper(resp))
}

/// A stream wrapper that discards all writes but passes reads through.
///
/// This lets hyper's connection driver think it sent a request (its encoded bytes
/// go to /dev/null), while correctly parsing the response that the upstream server
/// sends in reply to our raw-written request.
struct WriteFilter<S> {
    inner: S,
}

impl<S> WriteFilter<S> {
    fn new(inner: S) -> Self {
        Self { inner }
    }
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for WriteFilter<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        // Pass reads through to the underlying stream
        let inner = std::pin::Pin::new(&mut self.get_mut().inner);
        inner.poll_read(cx, buf)
    }
}

impl<S: Unpin> tokio::io::AsyncWrite for WriteFilter<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        // Discard all writes — pretend they succeeded
        std::task::Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn raw_before_write_errors_allow_fallback() {
        assert!(raw_error_allows_fallback(RawStage::BeforeWrite, false));
    }

    #[test]
    fn raw_after_write_errors_do_not_fallback() {
        assert!(!raw_error_allows_fallback(RawStage::AfterWrite, false));
    }

    #[test]
    fn raw_errors_never_fallback_with_upstream_proxy() {
        assert!(!raw_error_allows_fallback(RawStage::BeforeWrite, true));
        assert!(!raw_error_allows_fallback(RawStage::AfterWrite, true));
    }

    /// 原始写出路径必须使用客户端的原始头名写法；这里刻意选不等于 Title-Case 的
    /// 名字，以免与 hyper-util 回退客户端的 title-case 编码混淆。
    #[test]
    fn build_raw_request_writes_non_title_case_names_verbatim() {
        let cases = OriginalHeaderCases::from_raw_bytes(
            b"POST /v1/messages HTTP/1.1\r\nHost: x\r\nx-cUSTOM-Case: 1\r\n\
              anthropic-beta: b\r\n\r\n",
        );
        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::HOST, "upstream".parse().unwrap());
        headers.insert("x-custom-case", "1".parse().unwrap());
        headers.insert("anthropic-beta", "rewritten".parse().unwrap());
        headers.insert("x-proxy-added", "yes".parse().unwrap());

        let raw = build_raw_request(&http::Method::POST, "/v1/messages", &headers, &cases, b"{}");
        let raw = String::from_utf8(raw).unwrap();

        assert!(
            raw.starts_with(
                "POST /v1/messages HTTP/1.1\r\nHost: upstream\r\nx-cUSTOM-Case: 1\r\n\
                 anthropic-beta: rewritten\r\n"
            ),
            "{raw}"
        );
        assert!(raw.contains("\r\nx-proxy-added: yes\r\n"), "{raw}");
        assert!(!raw.contains("X-Custom-Case"), "{raw}");
        assert!(!raw.contains("Anthropic-Beta"), "{raw}");
        assert!(raw.ends_with("\r\nContent-Length: 2\r\n\r\n{}"), "{raw}");
    }

    // ---- End-to-end tests against a local mock upstream ----

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::AsyncReadExt;
    use tokio::net::{TcpListener, TcpStream};

    /// Read one HTTP/1.1 message (head plus `Content-Length` body) as text.
    /// Returns `None` if the peer closed the connection before it was complete.
    async fn read_http_message(sock: &mut TcpStream) -> Option<String> {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            if let Some(head_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
                let content_length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if buf.len() >= head_end + 4 + content_length {
                    return Some(String::from_utf8_lossy(&buf).into_owned());
                }
            }
            match sock.read(&mut chunk).await {
                Ok(0) | Err(_) => return None,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
    }

    /// Read one HTTP/1.1 request (head plus `Content-Length` body).
    /// Returns `false` if the peer closed the connection before it was complete.
    async fn read_full_request(sock: &mut TcpStream) -> bool {
        read_http_message(sock).await.is_some()
    }

    /// The app installs the ring provider at startup (`lib.rs`); tests that reach
    /// rustls must do the same.
    fn install_crypto_provider() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }

    /// Build the inputs `forwarder.rs` passes to `send_request` for a JSON POST,
    /// including the peeked `OriginalHeaderCases` that enable the raw path.
    fn post_inputs(port: u16, body: &[u8]) -> (http::HeaderMap, http::Extensions) {
        let host = format!("127.0.0.1:{port}");
        let raw_head = format!(
            "POST /v1/messages HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n",
            body.len()
        );
        let mut extensions = http::Extensions::new();
        extensions.insert(OriginalHeaderCases::from_raw_bytes(raw_head.as_bytes()));

        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::HOST, host.parse().unwrap());
        headers.insert(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/json"),
        );
        (headers, extensions)
    }

    #[tokio::test]
    async fn no_replay_after_request_written() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(AtomicUsize::new(0));

        // Upstream that reads the whole request, then resets without responding.
        let server_received = received.clone();
        let server = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let received = server_received.clone();
                tokio::spawn(async move {
                    if read_full_request(&mut sock).await {
                        received.fetch_add(1, Ordering::SeqCst);
                    }
                    drop(sock);
                });
            }
        });

        let body = br#"{"model":"m","messages":[]}"#.to_vec();
        let (headers, extensions) = post_inputs(port, &body);
        let uri: http::Uri = format!("http://127.0.0.1:{port}/v1/messages")
            .parse()
            .unwrap();

        let result = send_request(
            uri,
            http::Method::POST,
            headers,
            extensions,
            body,
            Duration::from_secs(5),
            None,
        )
        .await;

        assert!(result.is_err(), "upstream never responded");
        assert_eq!(
            received.load(Ordering::SeqCst),
            1,
            "a request written by the raw path must not be replayed by the fallback"
        );
        server.abort();
    }

    #[tokio::test]
    async fn before_write_error_still_falls_back() {
        install_crypto_provider();
        // A plain-TCP upstream behind an https:// URI: the raw path's TLS handshake
        // fails before any request byte is written, so the hyper-util fallback still
        // gets its attempt (a second connection).
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicUsize::new(0));

        let server_accepted = accepted.clone();
        let server = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                server_accepted.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf).await;
                    drop(sock);
                });
            }
        });

        let body = b"{}".to_vec();
        let (headers, extensions) = post_inputs(port, &body);
        let uri: http::Uri = format!("https://127.0.0.1:{port}/v1/messages")
            .parse()
            .unwrap();

        let result = send_request(
            uri,
            http::Method::POST,
            headers,
            extensions,
            body,
            Duration::from_secs(5),
            None,
        )
        .await;

        assert!(result.is_err());
        assert_eq!(accepted.load(Ordering::SeqCst), 2);
        server.abort();
    }

    #[tokio::test]
    async fn fallback_shares_the_overall_timeout_budget() {
        install_crypto_provider();
        // The raw attempt burns most of the budget in a TLS handshake that finally
        // fails (before write); the fallback must only get what is left instead of a
        // fresh full timeout.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicUsize::new(0));

        let server_accepted = accepted.clone();
        let server = tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                let n = server_accepted.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let hold = if n == 0 {
                        Duration::from_millis(1500)
                    } else {
                        Duration::from_secs(30)
                    };
                    tokio::time::sleep(hold).await;
                    drop(sock);
                });
            }
        });

        let body = b"{}".to_vec();
        let (headers, extensions) = post_inputs(port, &body);
        let uri: http::Uri = format!("https://127.0.0.1:{port}/v1/messages")
            .parse()
            .unwrap();

        let timeout = Duration::from_secs(2);
        let started = Instant::now();
        let result = send_request(
            uri,
            http::Method::POST,
            headers,
            extensions,
            body,
            timeout,
            None,
        )
        .await;
        let elapsed = started.elapsed();

        assert!(
            matches!(result, Err(ProxyError::Timeout(_))),
            "expected a timeout, got {:?}",
            result.err()
        );
        assert_eq!(
            accepted.load(Ordering::SeqCst),
            2,
            "fallback should have run"
        );
        // Old behaviour: 1.5s (raw) + a fresh 2s (fallback) = 3.5s.
        assert!(
            elapsed < timeout + Duration::from_millis(800),
            "send_request took {elapsed:?}, budget was {timeout:?}"
        );
        server.abort();
    }

    // ---- Upstream HTTP proxy (CONNECT tunnel) ----

    fn basic_auth_value(credentials: &str) -> String {
        use base64::Engine;
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(credentials)
        )
    }

    #[test]
    fn proxy_basic_auth_percent_decodes_userinfo() {
        let auth = |url: &str| proxy_basic_auth(&url::Url::parse(url).unwrap());

        assert_eq!(
            auth("http://user:p%40ss@127.0.0.1:7890"),
            Some(basic_auth_value("user:p@ss"))
        );
        assert_eq!(
            auth("http://user:pass@127.0.0.1:7890"),
            Some(basic_auth_value("user:pass")),
            "unencoded credentials are unchanged"
        );
        assert_eq!(
            auth("http://user@127.0.0.1:7890"),
            Some(basic_auth_value("user:"))
        );
        assert_eq!(auth("http://127.0.0.1:7890"), None);

        // The settings UI builds the URL through the WHATWG URL setters; `url`
        // applies the same userinfo encode set.
        let username = "dom\\user name";
        let password = "p@ss:/#?;=[]^| ü密码";
        let mut url = url::Url::parse("http://127.0.0.1:7890").unwrap();
        url.set_username(username).unwrap();
        url.set_password(Some(password)).unwrap();
        assert_ne!(url.password(), Some(password), "stored percent-encoded");
        assert_eq!(
            auth(url.as_str()),
            Some(basic_auth_value(&format!("{username}:{password}")))
        );
    }

    #[test]
    fn strip_ipv6_brackets_variants() {
        assert_eq!(strip_ipv6_brackets("[::1]"), "::1");
        assert_eq!(strip_ipv6_brackets("[fe80::1:2]"), "fe80::1:2");
        assert_eq!(strip_ipv6_brackets("::1"), "::1");
        assert_eq!(strip_ipv6_brackets("127.0.0.1"), "127.0.0.1");
        assert_eq!(strip_ipv6_brackets("example.com"), "example.com");
        assert_eq!(strip_ipv6_brackets("[::1"), "[::1");
        assert_eq!(strip_ipv6_brackets("::1]"), "::1]");

        // Both URL types keep the brackets; the stripped host is a plain address.
        let uri: http::Uri = "https://[::1]:8443/v1/messages".parse().unwrap();
        assert_eq!(uri.host(), Some("[::1]"));
        let proxy = url::Url::parse("http://[::1]:7890").unwrap();
        assert_eq!(proxy.host_str(), Some("[::1]"));
        assert!(strip_ipv6_brackets(uri.host().unwrap())
            .parse::<std::net::Ipv6Addr>()
            .is_ok());
        assert!(rustls::pki_types::ServerName::try_from("::1".to_string()).is_ok());
    }

    #[test]
    fn parse_connect_status_variants() {
        assert_eq!(
            parse_connect_status("HTTP/1.1 200 Connection established\r\n"),
            Some(200)
        );
        assert_eq!(parse_connect_status("HTTP/1.1 200\r\n"), Some(200));
        assert_eq!(parse_connect_status("HTTP/1.0 200 OK\r\n"), Some(200));
        assert_eq!(parse_connect_status("HTTP/1.1  204  No Content"), Some(204));
        assert_eq!(
            parse_connect_status("HTTP/1.1 407 Proxy Authentication Required\r\n"),
            Some(407)
        );
        assert_eq!(parse_connect_status("HTTP/1.1 502 Bad Gateway"), Some(502));
        // A reason phrase that merely contains " 200 " is not a 200.
        assert_eq!(
            parse_connect_status("HTTP/1.1 403 Forbidden 200 times"),
            Some(403)
        );

        assert_eq!(parse_connect_status(""), None);
        assert_eq!(parse_connect_status("\r\n"), None);
        assert_eq!(parse_connect_status("HTTP/2 200"), None);
        assert_eq!(parse_connect_status("SSH-2.0-OpenSSH 200"), None);
        assert_eq!(parse_connect_status("HTTP/1.1"), None);
        assert_eq!(parse_connect_status("HTTP/1.1 2000 OK"), None);
        assert_eq!(parse_connect_status("HTTP/1.1 +20 OK"), None);
        assert_eq!(parse_connect_status("HTTP/1.1 OK 200"), None);
    }

    fn connect_response_with_headers(header_lines: usize) -> Vec<u8> {
        let mut reply = b"HTTP/1.1 200 Connection established\r\n".to_vec();
        for i in 0..header_lines {
            reply.extend_from_slice(format!("X-Pad-{i}: y\r\n").as_bytes());
        }
        reply.extend_from_slice(b"\r\n");
        reply
    }

    #[tokio::test]
    async fn read_connect_response_enforces_limits() {
        let ok = connect_response_with_headers(CONNECT_RESPONSE_MAX_HEADER_LINES);
        assert!(read_connect_response(ok.as_slice()).await.is_ok());

        let too_many = connect_response_with_headers(CONNECT_RESPONSE_MAX_HEADER_LINES + 1);
        let err = read_connect_response(too_many.as_slice())
            .await
            .unwrap_err();
        assert!(matches!(err, ProxyError::ForwardFailed(_)), "{err:?}");

        let mut too_long = b"HTTP/1.1 200 OK\r\nX-Big: ".to_vec();
        too_long.extend(std::iter::repeat_n(
            b'y',
            CONNECT_RESPONSE_MAX_BYTES as usize,
        ));
        too_long.extend_from_slice(b"\r\n\r\n");
        let err = read_connect_response(too_long.as_slice())
            .await
            .unwrap_err();
        assert!(
            matches!(&err, ProxyError::ForwardFailed(msg) if msg.contains("exceeds")),
            "{err:?}"
        );

        let truncated = b"HTTP/1.1 200 OK\r\nVia: x\r\n".to_vec();
        let err = read_connect_response(truncated.as_slice())
            .await
            .unwrap_err();
        assert!(
            matches!(&err, ProxyError::ForwardFailed(msg) if msg.contains("closed")),
            "{err:?}"
        );

        let empty: &[u8] = b"";
        assert!(matches!(
            read_connect_response(empty).await,
            Err(ProxyError::ForwardFailed(_))
        ));
    }

    #[tokio::test]
    async fn read_connect_response_tolerates_non_utf8_bytes() {
        // obs-text in a header value and a Latin-1 reason phrase.
        let ok: &[u8] = b"HTTP/1.1 200 Connexion \xe9tablie\r\nProxy-Agent: \xff\xfe\r\n\r\n";
        assert!(read_connect_response(ok).await.is_ok());

        // A GBK reason phrase must not hide the 407.
        let auth: &[u8] = b"HTTP/1.1 407 \xd0\xe8\xd2\xaa\xc8\xcf\xd6\xa4\r\n\r\n";
        assert!(
            matches!(
                read_connect_response(auth).await,
                Err(ProxyError::AuthError(_))
            ),
            "407 with a non-UTF-8 reason phrase"
        );
    }

    /// What the fake upstream proxy saw on its single connection.
    #[derive(Default)]
    struct ProxyCapture {
        /// The CONNECT request head.
        connect_head: Option<String>,
        /// The request sent through the tunnel (only when serving the target).
        tunneled_request: Option<String>,
    }

    /// A one-connection fake HTTP proxy: captures the CONNECT head, replies with
    /// `reply`, and — when `serve_target` is set — then acts as a plain-HTTP target
    /// through the tunnel, answering `200 ok`.
    fn spawn_fake_proxy(
        listener: TcpListener,
        reply: Vec<u8>,
        serve_target: bool,
    ) -> (
        Arc<std::sync::Mutex<ProxyCapture>>,
        tokio::task::JoinHandle<()>,
    ) {
        use tokio::io::AsyncWriteExt;

        let capture = Arc::new(std::sync::Mutex::new(ProxyCapture::default()));
        let server_capture = capture.clone();
        let task = tokio::spawn(async move {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let Some(head) = read_http_message(&mut sock).await else {
                return;
            };
            server_capture.lock().unwrap().connect_head = Some(head);
            if sock.write_all(&reply).await.is_err() || !serve_target {
                return;
            }
            let Some(request) = read_http_message(&mut sock).await else {
                return;
            };
            server_capture.lock().unwrap().tunneled_request = Some(request);
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .await;
        });
        (capture, task)
    }

    async fn send_post_through_proxy(
        target: &str,
        proxy_url: &str,
        extensions: http::Extensions,
    ) -> Result<ProxyResponse, ProxyError> {
        let body = br#"{"model":"m","messages":[]}"#.to_vec();
        let uri: http::Uri = target.parse().unwrap();
        let mut headers = http::HeaderMap::new();
        headers.insert(
            http::header::HOST,
            uri.authority().unwrap().as_str().parse().unwrap(),
        );
        headers.insert(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/json"),
        );
        headers.insert("X-Api-Key", http::HeaderValue::from_static("k"));
        send_request(
            uri,
            http::Method::POST,
            headers,
            extensions,
            body,
            Duration::from_secs(5),
            Some(proxy_url),
        )
        .await
    }

    fn captured_cases_extensions() -> http::Extensions {
        let mut extensions = http::Extensions::new();
        extensions.insert(OriginalHeaderCases::from_raw_bytes(
            b"POST /v1/messages HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
              X-Api-Key: k\r\n\r\n",
        ));
        extensions
    }

    async fn assert_ok_response(result: Result<ProxyResponse, ProxyError>) {
        let response = result.expect("request through the tunnel should succeed");
        assert_eq!(response.status(), http::StatusCode::OK);
        assert_eq!(response.bytes().await.unwrap(), Bytes::from_static(b"ok"));
    }

    #[tokio::test]
    async fn connect_via_proxy_sends_decoded_credentials() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (capture, server) = spawn_fake_proxy(
            listener,
            b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec(),
            true,
        );

        let result = send_post_through_proxy(
            "http://upstream.test/v1/messages",
            &format!("http://user:p%40ss@127.0.0.1:{port}"),
            captured_cases_extensions(),
        )
        .await;
        assert_ok_response(result).await;

        let capture = capture.lock().unwrap();
        let head = capture.connect_head.as_deref().unwrap();
        assert!(
            head.starts_with("CONNECT upstream.test:80 HTTP/1.1\r\nHost: upstream.test:80\r\n"),
            "{head}"
        );
        assert!(
            head.contains(&format!(
                "\r\nProxy-Authorization: {}\r\n",
                basic_auth_value("user:p@ss")
            )),
            "{head}"
        );
        let request = capture.tunneled_request.as_deref().unwrap();
        assert!(
            request.starts_with("POST /v1/messages HTTP/1.1\r\n"),
            "{request}"
        );
        assert!(
            !request.to_ascii_lowercase().contains("proxy-authorization"),
            "{request}"
        );
        server.abort();
    }

    #[tokio::test]
    async fn connect_via_proxy_accepts_status_without_reason() {
        for reply in [
            &b"HTTP/1.1 200\r\n\r\n"[..],
            &b"HTTP/1.0 200 Connection established\r\nProxy-Agent: test\r\n\r\n"[..],
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let (capture, server) = spawn_fake_proxy(listener, reply.to_vec(), true);

            let result = send_post_through_proxy(
                "http://upstream.test:8080/v1/messages",
                &format!("http://127.0.0.1:{port}"),
                captured_cases_extensions(),
            )
            .await;
            assert_ok_response(result).await;

            let capture = capture.lock().unwrap();
            let head = capture.connect_head.as_deref().unwrap();
            assert!(!head.contains("Proxy-Authorization"), "{head}");
            assert!(capture.tunneled_request.is_some());
            server.abort();
        }
    }

    async fn connect_via_fake_proxy(reply: Vec<u8>) -> Result<ProxyStream, ProxyError> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (_capture, server) = spawn_fake_proxy(listener, reply, false);
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            connect_via_proxy(&format!("http://127.0.0.1:{port}"), "upstream.test", 443),
        )
        .await
        .expect("connect_via_proxy must not hang");
        server.abort();
        result
    }

    #[tokio::test]
    async fn connect_via_proxy_maps_407_to_auth_error() {
        let result = connect_via_fake_proxy(
            b"HTTP/1.1 407 Proxy Authentication Required\r\n\
              Proxy-Authenticate: Basic realm=\"proxy\"\r\n\r\n"
                .to_vec(),
        )
        .await;
        assert!(
            matches!(&result, Err(ProxyError::AuthError(msg)) if msg.contains("407")),
            "{:?}",
            result.err()
        );
    }

    #[tokio::test]
    async fn connect_via_proxy_maps_other_statuses_to_forward_failed() {
        for reply in [
            &b"HTTP/1.1 502 Bad Gateway\r\n\r\n"[..],
            &b"HTTP/1.1 403 Forbidden 200 \r\n\r\n"[..],
            &b"garbage\r\n\r\n"[..],
        ] {
            let result = connect_via_fake_proxy(reply.to_vec()).await;
            assert!(
                matches!(&result, Err(ProxyError::ForwardFailed(msg)) if msg.contains("rejected")),
                "{:?}",
                result.err()
            );
        }
    }

    #[tokio::test]
    async fn connect_via_proxy_rejects_endless_headers() {
        let result = connect_via_fake_proxy(connect_response_with_headers(
            CONNECT_RESPONSE_MAX_HEADER_LINES + 1,
        ))
        .await;
        assert!(
            matches!(&result, Err(ProxyError::ForwardFailed(msg)) if msg.contains("header lines")),
            "{:?}",
            result.err()
        );

        // A proxy that never ends its header block is cut off as well.
        use tokio::io::AsyncWriteExt;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let _ = read_http_message(&mut sock).await;
            let _ = sock.write_all(b"HTTP/1.1 200 OK\r\n").await;
            while sock.write_all(b"X-Pad: yyyyyyyyyyyyyyyy\r\n").await.is_ok() {}
        });
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            connect_via_proxy(&format!("http://127.0.0.1:{port}"), "upstream.test", 443),
        )
        .await
        .expect("connect_via_proxy must not hang");
        assert!(
            matches!(&result, Err(ProxyError::ForwardFailed(_))),
            "{:?}",
            result.err()
        );
        server.abort();
    }

    /// Bind an IPv6 loopback listener, or `None` when the host has no `::1`.
    async fn bind_ipv6_loopback() -> Option<TcpListener> {
        match TcpListener::bind("[::1]:0").await {
            Ok(listener) => Some(listener),
            Err(e) => {
                eprintln!("skipping: no IPv6 loopback ({e})");
                None
            }
        }
    }

    #[tokio::test]
    async fn connect_via_proxy_ipv6_proxy_host() {
        let Some(listener) = bind_ipv6_loopback().await else {
            return;
        };
        let port = listener.local_addr().unwrap().port();
        let (capture, server) = spawn_fake_proxy(
            listener,
            b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec(),
            true,
        );

        // IPv6 proxy and IPv6 target: the CONNECT line and Host keep the brackets.
        let result = send_post_through_proxy(
            "http://[::1]:8080/v1/messages",
            &format!("http://[::1]:{port}"),
            captured_cases_extensions(),
        )
        .await;
        assert_ok_response(result).await;

        let capture = capture.lock().unwrap();
        let head = capture.connect_head.as_deref().unwrap();
        assert!(
            head.starts_with("CONNECT [::1]:8080 HTTP/1.1\r\nHost: [::1]:8080\r\n"),
            "{head}"
        );
        server.abort();
    }

    #[tokio::test]
    async fn connect_via_proxy_keeps_ipv6_target_brackets() {
        install_crypto_provider();
        // Runs without host IPv6 support: only the (IPv4) proxy is contacted.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (capture, server) = spawn_fake_proxy(
            listener,
            b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec(),
            true,
        );
        let result = send_post_through_proxy(
            "http://[::1]:8080/v1/messages",
            &format!("http://127.0.0.1:{port}"),
            captured_cases_extensions(),
        )
        .await;
        assert_ok_response(result).await;
        let head = capture.lock().unwrap().connect_head.clone().unwrap();
        assert!(
            head.starts_with("CONNECT [::1]:8080 HTTP/1.1\r\nHost: [::1]:8080\r\n"),
            "{head}"
        );
        server.abort();

        // An https:// IPv6 target gets a valid TLS server name (the bare address):
        // the attempt reaches the handshake, which fails only because the fake
        // proxy closes the tunnel.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (_capture, server) = spawn_fake_proxy(
            listener,
            b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec(),
            false,
        );
        let result = send_post_through_proxy(
            "https://[::1]:8443/v1/messages",
            &format!("http://127.0.0.1:{port}"),
            captured_cases_extensions(),
        )
        .await;
        assert!(
            matches!(&result, Err(ProxyError::ForwardFailed(msg)) if msg.contains("TLS handshake")),
            "{:?}",
            result.err()
        );
        server.abort();
    }

    #[tokio::test]
    async fn send_request_direct_ipv6_target_uses_raw_path() {
        let Some(listener) = bind_ipv6_loopback().await else {
            return;
        };
        let port = listener.local_addr().unwrap().port();
        let request = Arc::new(std::sync::Mutex::new(None::<String>));
        let server_request = request.clone();
        let server = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            while let Ok((mut sock, _)) = listener.accept().await {
                if let Some(text) = read_http_message(&mut sock).await {
                    *server_request.lock().unwrap() = Some(text);
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .await;
                }
            }
        });

        let body = b"{}".to_vec();
        let mut extensions = http::Extensions::new();
        extensions.insert(OriginalHeaderCases::from_raw_bytes(
            b"POST /v1/messages HTTP/1.1\r\nHost: x\r\nx-cUSTOM-Case: 1\r\n\r\n",
        ));
        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::HOST, format!("[::1]:{port}").parse().unwrap());
        headers.insert("x-custom-case", http::HeaderValue::from_static("1"));
        let uri: http::Uri = format!("http://[::1]:{port}/v1/messages").parse().unwrap();

        let result = send_request(
            uri,
            http::Method::POST,
            headers,
            extensions,
            body,
            Duration::from_secs(5),
            None,
        )
        .await;
        assert_ok_response(result).await;

        // Only the raw path writes the captured casing (the fallback title-cases).
        let request = request.lock().unwrap().clone().unwrap();
        assert!(request.contains("\r\nx-cUSTOM-Case: 1\r\n"), "{request}");
        server.abort();
    }

    #[tokio::test]
    async fn send_request_without_captured_cases_still_uses_proxy() {
        // A target that must never be contacted directly.
        let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_port = target.local_addr().unwrap().port();
        let direct_hits = Arc::new(AtomicUsize::new(0));
        let target_hits = direct_hits.clone();
        let target_server = tokio::spawn(async move {
            while let Ok((sock, _)) = target.accept().await {
                target_hits.fetch_add(1, Ordering::SeqCst);
                drop(sock);
            }
        });

        let mut empty_capture = http::Extensions::new();
        empty_capture.insert(OriginalHeaderCases::default());
        for extensions in [http::Extensions::new(), empty_capture] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let (capture, server) = spawn_fake_proxy(
                listener,
                b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec(),
                true,
            );

            let result = send_post_through_proxy(
                &format!("http://127.0.0.1:{target_port}/v1/messages"),
                &format!("http://127.0.0.1:{port}"),
                extensions,
            )
            .await;
            assert_ok_response(result).await;

            let capture = capture.lock().unwrap();
            let head = capture.connect_head.as_deref().unwrap();
            assert!(
                head.starts_with(&format!("CONNECT 127.0.0.1:{target_port} HTTP/1.1\r\n")),
                "{head}"
            );
            // Nothing was captured, so every header name goes out in lowercase.
            let request = capture.tunneled_request.as_deref().unwrap();
            assert!(request.contains("\r\nx-api-key: k\r\n"), "{request}");
            assert!(
                request.contains("\r\ncontent-type: application/json\r\n"),
                "{request}"
            );
            server.abort();
        }

        assert_eq!(
            direct_hits.load(Ordering::SeqCst),
            0,
            "the configured proxy must not be bypassed"
        );
        target_server.abort();
    }
}
