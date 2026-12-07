//! Hyper-based HTTP client for proxy forwarding
//!
//! Uses raw TCP/TLS writes to preserve exact original header name casing.
//! Raw-path connections are kept alive and reused per upstream (see `RAW_POOL_ENABLED`).
//! Supports HTTP CONNECT tunneling through upstream proxies.
//! Falls back to hyper-util Client (title-case headers) when raw write is not feasible.

use super::ProxyError;
use bytes::Bytes;
use futures::{stream::Stream, StreamExt};
use http_body_util::BodyExt;
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::{client::legacy::Client, rt::TokioExecutor};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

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

/// Upstream proxy URL as it may appear in logs: credentials masked, `none`
/// when the request goes direct.
fn proxy_for_log(proxy_url: Option<&str>) -> String {
    proxy_url
        .map(super::http_client::mask_url)
        .unwrap_or_else(|| "none".to_string())
}

/// Send an HTTP request with header-case preservation.
///
/// Uses a two-tier strategy:
/// 1. Primary: raw HTTP/1.1 write via TLS stream with exact original header casing
///    (from `OriginalHeaderCases` captured by peek in server.rs), then hand off to
///    hyper for response parsing. The connection is kept alive and reused for
///    later requests to the same upstream through the same proxy.
/// 2. Fallback: hyper-util Client with `title_case_headers(true)` when raw write
///    isn't feasible (e.g., missing original cases) or failed before the full
///    request was written. Once the request has been written and flushed, a
///    failure is returned as-is so the upstream never receives it twice.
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
         has_host={}, has_original_cases={has_cases}, proxy={}",
        headers.len(),
        headers.contains_key(http::header::HOST),
        proxy_for_log(proxy_url),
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
            Err(RawSendError::AfterWrite(e)) => {
                // The upstream may already be processing the request; sending it
                // again would duplicate a (billable) generation.
                log::warn!(
                    "[HyperClient] Raw request already written, not retrying via hyper-util: {e}"
                );
                return Err(e);
            }
            Err(RawSendError::BeforeWrite(e)) => {
                if proxy_url.is_some() {
                    // Don't bypass configured proxy with direct connect fallback
                    return Err(e);
                }
                log::warn!("[HyperClient] Raw write failed, falling back to hyper-util: {e}");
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
/// `connect_raw_conn` work with either variant generically.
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

/// Failure of the raw write path, classified by whether the upstream may have
/// received the complete request.
enum RawSendError {
    /// Failed before the full request was written and flushed (connect, TLS,
    /// CONNECT tunnel, or the write itself). The upstream cannot have processed
    /// a complete request, so retrying through another path is safe.
    BeforeWrite(ProxyError),
    /// Failed after the full request was written and flushed (e.g. while
    /// reading the response). The upstream may already be processing it, so it
    /// must not be sent again.
    AfterWrite(ProxyError),
}

/// Kill switch for raw-path connection reuse. `false` restores one TCP (+TLS)
/// connection per request.
const RAW_POOL_ENABLED: bool = true;
/// Pooled raw connections kept per upstream (scheme, host, port, proxy).
const RAW_POOL_MAX_PER_KEY: usize = 8;
/// A pooled connection that has read nothing for this long is not reused:
/// upstreams close idle keep-alive connections, and reusing one at the moment
/// it is closed fails the request after it was written.
const RAW_POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// Identity of a reusable raw connection. The proxy URL (credentials
/// included) is part of the key so a tunnel is only reused for the exact
/// proxy configuration it was opened through.
#[derive(Clone, PartialEq, Eq, Hash)]
struct PoolKey {
    scheme: String,
    host: String,
    port: u16,
    proxy: Option<String>,
}

/// An HTTP/1.1 connection of the raw path: hyper's request sender plus the
/// slot through which our raw request bytes replace hyper's own encoding.
struct RawConn {
    sender: hyper::client::conn::http1::SendRequest<http_body_util::Full<Bytes>>,
    slot: Arc<RawSlot>,
}

impl RawConn {
    fn is_expired(&self) -> bool {
        self.sender.is_closed() || self.slot.idle_for() > RAW_POOL_IDLE_TIMEOUT
    }
}

type RawPool = HashMap<PoolKey, Vec<RawConn>>;

fn raw_pool() -> MutexGuard<'static, RawPool> {
    static POOL: OnceLock<Mutex<RawPool>> = OnceLock::new();
    POOL.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn prune_raw_pool(pool: &mut RawPool) {
    pool.retain(|_, conns| {
        conns.retain(|conn| !conn.is_expired());
        !conns.is_empty()
    });
}

/// Take an idle pooled connection for `key`.
///
/// Pooled connections whose response body is still being read report
/// `is_ready() == false` (HTTP/1 serves one exchange at a time) and stay
/// pooled until that exchange completes.
fn checkout_raw_conn(key: &PoolKey) -> Option<RawConn> {
    let mut pool = raw_pool();
    prune_raw_pool(&mut pool);
    let conns = pool.get_mut(key)?;
    let index = conns.iter().rposition(|conn| conn.sender.is_ready())?;
    let conn = conns.remove(index);
    if conns.is_empty() {
        pool.remove(key);
    }
    Some(conn)
}

/// Return a connection to the pool, evicting the oldest one when full.
///
/// Dropping an evicted sender never cuts off a response that is still
/// streaming on it: hyper finishes the in-flight exchange and only then
/// closes the connection.
fn checkin_raw_conn(key: PoolKey, conn: RawConn) {
    let mut pool = raw_pool();
    prune_raw_pool(&mut pool);
    let conns = pool.entry(key).or_default();
    if conns.len() >= RAW_POOL_MAX_PER_KEY {
        conns.remove(0);
    }
    conns.push(conn);
}

/// Whether the request lets its connection be kept alive afterwards.
fn request_allows_reuse(headers: &http::HeaderMap) -> bool {
    !headers
        .get_all(http::header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|token| token.trim().eq_ignore_ascii_case("close"))
}

/// Send request via raw TCP/TLS with exact original header casing.
///
/// When `proxy_url` is provided, establishes an HTTP CONNECT tunnel through
/// the proxy first, then performs TLS + raw write through the tunnel.
/// This preserves header casing even when an upstream proxy is configured.
///
/// An idle pooled connection to the same upstream (and proxy) is reused when
/// available. If it fails before the request was fully written (typically the
/// upstream closed it while idle), the request is sent once more on a fresh
/// connection; the upstream cannot have received it complete. A failure after
/// the write is never retried here.
async fn send_raw_request(
    uri: &http::Uri,
    method: &http::Method,
    headers: &http::HeaderMap,
    original_cases: &OriginalHeaderCases,
    body: &[u8],
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, RawSendError> {
    use RawSendError::BeforeWrite;

    let scheme = uri.scheme_str().unwrap_or("https");
    let host = uri
        .host()
        .ok_or_else(|| BeforeWrite(ProxyError::ForwardFailed("URI has no host".into())))?;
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

    let pool_key = (RAW_POOL_ENABLED && request_allows_reuse(headers)).then(|| PoolKey {
        scheme: scheme.to_string(),
        host: host.to_ascii_lowercase(),
        port,
        proxy: proxy_url.map(str::to_owned),
    });

    if let Some(conn) = pool_key.as_ref().and_then(checkout_raw_conn) {
        match send_on_raw_conn(conn, method, raw.clone(), pool_key.as_ref()).await {
            Err(BeforeWrite(e)) => {
                log::debug!(
                    "[HyperClient] Reused connection failed before the request was written, reconnecting: {e}"
                );
            }
            result => return result,
        }
    }

    let conn = connect_raw_conn(scheme, host, port, proxy_url)
        .await
        .map_err(BeforeWrite)?;
    send_on_raw_conn(conn, method, raw, pool_key.as_ref()).await
}

/// Open a new raw-path connection — direct or through an HTTP CONNECT proxy,
/// TLS-wrapped for `https` — and start its hyper connection driver.
async fn connect_raw_conn(
    scheme: &str,
    host: &str,
    port: u16,
    proxy_url: Option<&str>,
) -> Result<RawConn, ProxyError> {
    let stream = if let Some(proxy) = proxy_url {
        connect_via_proxy(proxy, host, port).await?
    } else {
        ProxyStream::Tcp(
            tokio::net::TcpStream::connect((host, port))
                .await
                .map_err(|e| ProxyError::ForwardFailed(format!("TCP connect failed: {e}")))?,
        )
    };

    if scheme == "https" {
        let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
            .map_err(|e| ProxyError::ForwardFailed(format!("Invalid server name: {e}")))?;
        let tls_stream = global_tls_connector()
            .connect(server_name, stream)
            .await
            .map_err(|e| ProxyError::ForwardFailed(format!("TLS handshake failed: {e}")))?;
        open_raw_conn(tls_stream).await
    } else {
        open_raw_conn(stream).await
    }
}

/// Run hyper's HTTP/1.1 client over `stream` (behind `RawSubstitutingIo`).
async fn open_raw_conn<S>(stream: S) -> Result<RawConn, ProxyError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let slot = Arc::new(RawSlot::new());
    let io = hyper_util::rt::TokioIo::new(RawSubstitutingIo {
        inner: stream,
        slot: Arc::clone(&slot),
    });

    let (sender, conn) = hyper::client::conn::http1::Builder::new()
        .preserve_header_case(true)
        .handshake::<_, http_body_util::Full<Bytes>>(io)
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("Handshake failed: {e}")))?;

    // The driver reads responses and keeps the connection alive between them.
    tokio::spawn(async move {
        if let Err(e) = conn.await {
            log::debug!("[HyperClient] raw conn driver error: {e}");
        }
    });

    Ok(RawConn { sender, slot })
}

/// Send `raw` over `conn` and wait for the response head.
///
/// hyper is driven with a placeholder request of the same method (so it frames
/// the response correctly); `RawSubstitutingIo` writes `raw` in place of
/// hyper's encoding of it. With `pool_key`, the connection is pooled again as
/// soon as the head arrives: hyper only reports it ready for another request
/// once this response's body has been read to the end, and closes it if the
/// body is dropped early.
async fn send_on_raw_conn(
    mut conn: RawConn,
    method: &http::Method,
    raw: Bytes,
    pool_key: Option<&PoolKey>,
) -> Result<ProxyResponse, RawSendError> {
    let placeholder = http::Request::builder()
        .method(method.clone())
        .uri("/")
        .body(http_body_util::Full::new(Bytes::new()))
        .map_err(|e| {
            RawSendError::BeforeWrite(ProxyError::ForwardFailed(format!(
                "Build placeholder request: {e}"
            )))
        })?;

    conn.slot.arm(raw);
    match conn.sender.send_request(placeholder).await {
        Ok(response) => {
            // A head that arrives before our request was flushed is an early
            // reply (the upstream did not wait for the body); the connection
            // state is then unclear, so it is not reused.
            if let Some(key) = pool_key {
                if conn.slot.is_fully_written() {
                    checkin_raw_conn(key.clone(), conn);
                }
            }
            Ok(ProxyResponse::Hyper(response))
        }
        Err(e) => {
            let detail = hyper_error_detail(&e);
            if conn.slot.is_fully_written() {
                Err(RawSendError::AfterWrite(ProxyError::ForwardFailed(
                    format!("Response parse failed: {detail}"),
                )))
            } else {
                Err(RawSendError::BeforeWrite(ProxyError::ForwardFailed(
                    format!("Write failed: {detail}"),
                )))
            }
        }
    }
}

/// hyper's `Display` omits the underlying cause (e.g. the I/O error).
fn hyper_error_detail(error: &hyper::Error) -> String {
    use std::error::Error as _;

    match error.source() {
        Some(source) => format!("{error}: {source}"),
        None => error.to_string(),
    }
}

/// Parse the status code of a CONNECT response status line, accepting lines
/// with or without a reason phrase (`HTTP/1.1 200 Connection established`,
/// `HTTP/1.1 200`).
fn parse_connect_status(status_line: &str) -> Option<u16> {
    let mut parts = status_line.split_whitespace();
    if !parts.next()?.starts_with("HTTP/") {
        return None;
    }
    parts.next()?.parse().ok()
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

    match parse_connect_status(&status_line) {
        Some(200) => {}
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

/// Hand-off between `send_on_raw_conn` and the connection's `RawSubstitutingIo`.
struct RawSlot(Mutex<RawSlotState>);

struct RawSlotState {
    /// Raw request bytes to write in place of hyper's next request encoding.
    pending: Option<Bytes>,
    /// Bytes of `pending` the inner stream has accepted so far.
    offset: usize,
    /// All of `pending` was accepted; the next successful flush sends it out.
    awaiting_flush: bool,
    /// The armed raw request was written and flushed in full.
    fully_written: bool,
    /// When bytes were last read from the upstream.
    last_read: Instant,
}

impl RawSlot {
    fn new() -> Self {
        Self(Mutex::new(RawSlotState {
            pending: None,
            offset: 0,
            awaiting_flush: false,
            fully_written: false,
            last_read: Instant::now(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, RawSlotState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queue `raw` as the bytes of the next request hyper writes.
    fn arm(&self, raw: Bytes) {
        let mut state = self.state();
        state.pending = Some(raw);
        state.offset = 0;
        state.awaiting_flush = false;
        state.fully_written = false;
    }

    fn is_fully_written(&self) -> bool {
        self.state().fully_written
    }

    fn idle_for(&self) -> Duration {
        self.state().last_read.elapsed()
    }
}

/// Stream wrapper that lets hyper run an HTTP/1.1 client connection while the
/// bytes on the wire are our raw request.
///
/// When hyper writes a request, the raw bytes armed in the slot are written to
/// the inner stream instead and hyper's own encoding is discarded. hyper still
/// frames each response and tracks keep-alive, so the connection can carry
/// many requests. Reads, flushes and shutdown pass through.
struct RawSubstitutingIo<S> {
    inner: S,
    slot: Arc<RawSlot>,
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for RawSubstitutingIo<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let filled_before = buf.filled().len();
        let poll = std::pin::Pin::new(&mut this.inner).poll_read(cx, buf);
        if matches!(poll, std::task::Poll::Ready(Ok(()))) && buf.filled().len() > filled_before {
            this.slot.state().last_read = Instant::now();
        }
        poll
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for RawSubstitutingIo<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        use std::task::Poll;

        let this = self.get_mut();
        let mut state = this.slot.state();
        if let Some(raw) = state.pending.clone() {
            while state.offset < raw.len() {
                match std::pin::Pin::new(&mut this.inner).poll_write(cx, &raw[state.offset..]) {
                    Poll::Ready(Ok(0)) => {
                        return Poll::Ready(Err(std::io::ErrorKind::WriteZero.into()));
                    }
                    Poll::Ready(Ok(n)) => state.offset += n,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => return Poll::Pending,
                }
            }
            state.pending = None;
            state.awaiting_flush = true;
        }
        // hyper's encoding of the placeholder request never reaches the wire.
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let poll = std::pin::Pin::new(&mut this.inner).poll_flush(cx);
        if matches!(poll, std::task::Poll::Ready(Ok(()))) {
            let mut state = this.slot.state();
            if state.awaiting_flush {
                state.awaiting_flush = false;
                state.fully_written = true;
            }
        }
        poll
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
    fn proxy_for_log_hides_credentials() {
        let logged = proxy_for_log(Some("http://user:secretpw@proxy.local:8080"));
        assert!(!logged.contains("secretpw"), "{logged}");
        assert!(!logged.contains("user:"), "{logged}");
        assert!(logged.contains("proxy.local:8080"), "{logged}");
        assert_eq!(proxy_for_log(None), "none");
    }

    #[test]
    fn json_content_type_detection_accepts_json_suffixes() {
        assert!(buffered_with_content_type(Some("application/json; charset=utf-8")).is_json());
        assert!(buffered_with_content_type(Some("application/problem+json")).is_json());
        assert!(!buffered_with_content_type(Some("text/event-stream")).is_json());
        assert!(!buffered_with_content_type(None).is_json());
    }

    /// The hyper-util fallback builds an HTTPS connector, which needs the
    /// process-level rustls provider that the app installs at startup.
    fn install_crypto_provider() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }

    fn raw_path_extensions() -> http::Extensions {
        let mut extensions = http::Extensions::new();
        extensions.insert(OriginalHeaderCases {
            cases: vec![("content-type".into(), b"Content-Type".to_vec())],
        });
        extensions
    }

    fn json_headers() -> http::HeaderMap {
        let mut headers = http::HeaderMap::new();
        headers.insert(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/json"),
        );
        headers
    }

    /// Read one complete request (header block plus Content-Length body).
    async fn read_full_request(socket: &mut tokio::net::TcpStream) {
        use tokio::io::AsyncReadExt;

        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            if let Some(header_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let header_block = String::from_utf8_lossy(&buf[..header_end]).to_string();
                let content_length = header_block
                    .lines()
                    .filter_map(|line| line.split_once(':'))
                    .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
                    .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if buf.len() >= header_end + 4 + content_length {
                    return;
                }
            }
            match socket.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
    }

    #[tokio::test]
    async fn post_write_failure_is_not_retried() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        install_crypto_provider();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let server_hits = Arc::clone(&hits);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                server_hits.fetch_add(1, Ordering::SeqCst);
                read_full_request(&mut socket).await;
                drop(socket);
            }
        });

        let uri: http::Uri = format!("http://127.0.0.1:{port}/v1/messages")
            .parse()
            .unwrap();
        let result = send_request(
            uri,
            http::Method::POST,
            json_headers(),
            raw_path_extensions(),
            b"{}".to_vec(),
            std::time::Duration::from_secs(5),
            None,
        )
        .await;

        assert!(
            matches!(result, Err(ProxyError::ForwardFailed(_))),
            "expected ForwardFailed after the upstream closed without responding"
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        server.abort();
    }

    #[tokio::test]
    async fn pre_write_failure_still_falls_back() {
        install_crypto_provider();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let uri: http::Uri = format!("http://127.0.0.1:{port}/v1/messages")
            .parse()
            .unwrap();
        let result = send_request(
            uri,
            http::Method::POST,
            json_headers(),
            raw_path_extensions(),
            b"{}".to_vec(),
            std::time::Duration::from_secs(5),
            None,
        )
        .await;

        let err = match result {
            Ok(_) => panic!("expected connection to a closed port to fail"),
            Err(err) => err,
        };
        assert!(
            matches!(err, ProxyError::ForwardFailed(ref m) if m.contains("上游请求失败")),
            "expected the hyper-util fallback error, got: {err}"
        );
    }

    #[test]
    fn parse_connect_status_accepts_missing_reason_phrase() {
        assert_eq!(parse_connect_status("HTTP/1.1 200\r\n"), Some(200));
    }

    #[test]
    fn parse_connect_status_accepts_reason_phrase() {
        assert_eq!(
            parse_connect_status("HTTP/1.0 200 Connection established\r\n"),
            Some(200)
        );
    }

    #[test]
    fn parse_connect_status_reports_proxy_auth_required() {
        assert_eq!(
            parse_connect_status("HTTP/1.1 407 Proxy Authentication Required\r\n"),
            Some(407)
        );
    }

    #[test]
    fn parse_connect_status_rejects_garbage() {
        assert_eq!(parse_connect_status("garbage"), None);
    }

    // ---- raw-path connection reuse ----

    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const MOCK_PATH: &str = "/v1/messages?beta=true";
    const MOCK_REQUEST_BODY: &[u8] = br#"{"model":"claude-sonnet-4-5","stream":true}"#;
    const MOCK_JSON_BODY: &[u8] = br#"{"ok":true}"#;
    const MOCK_SSE_EVENTS: [&str; 4] = [
        "event: message_start\ndata: {}\n\n",
        "event: content_block_delta\ndata: {\"n\":1}\n\n",
        "event: content_block_delta\ndata: {\"n\":2}\n\n",
        "event: message_stop\ndata: {}\n\n",
    ];

    /// How the mock upstream answers the N-th request it receives.
    #[derive(Clone, Copy)]
    enum MockReply {
        /// JSON with `Content-Length`; the connection stays open.
        KeepAlive,
        /// JSON with `Connection: close`, then the connection is closed.
        ConnectionClose,
        /// Keep-alive JSON, then the upstream closes the now idle connection.
        IdleClose,
        /// Read the request, then close without answering.
        HangUp,
        /// Chunked SSE: first event, then the rest once released.
        GatedSse,
        /// Chunked SSE: first event, then silence until the client hangs up.
        EndlessSse,
    }

    #[derive(Clone)]
    struct MockState {
        accepted: Arc<AtomicUsize>,
        requests: Arc<Mutex<Vec<Vec<u8>>>>,
        hung_up_mid_stream: Arc<AtomicUsize>,
        release: Arc<tokio::sync::watch::Sender<bool>>,
    }

    /// Minimal HTTP/1.1 upstream on 127.0.0.1 that counts accepted
    /// connections and records the exact bytes of every request.
    struct MockUpstream {
        port: u16,
        state: MockState,
        accept_loop: tokio::task::JoinHandle<()>,
    }

    impl Drop for MockUpstream {
        fn drop(&mut self) {
            self.accept_loop.abort();
        }
    }

    impl MockUpstream {
        async fn spawn(reply: fn(usize) -> MockReply) -> Self {
            install_crypto_provider();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let state = MockState {
                accepted: Arc::default(),
                requests: Arc::default(),
                hung_up_mid_stream: Arc::default(),
                release: Arc::new(tokio::sync::watch::channel(false).0),
            };
            let server_state = state.clone();
            let accept_loop = tokio::spawn(async move {
                while let Ok((socket, _)) = listener.accept().await {
                    server_state.accepted.fetch_add(1, Ordering::SeqCst);
                    tokio::spawn(serve_mock_connection(socket, server_state.clone(), reply));
                }
            });
            Self {
                port,
                state,
                accept_loop,
            }
        }

        fn accepted(&self) -> usize {
            self.state.accepted.load(Ordering::SeqCst)
        }

        fn requests(&self) -> Vec<Vec<u8>> {
            self.state.requests.lock().unwrap().clone()
        }

        fn release_streams(&self) {
            self.state.release.send_replace(true);
        }

        fn pool_key(&self) -> PoolKey {
            PoolKey {
                scheme: "http".into(),
                host: "127.0.0.1".into(),
                port: self.port,
                proxy: None,
            }
        }

        fn pooled_conns(&self) -> usize {
            raw_pool().get(&self.pool_key()).map_or(0, Vec::len)
        }

        fn headers(&self) -> http::HeaderMap {
            let mut headers = http::HeaderMap::new();
            for (name, value) in [
                ("host", format!("127.0.0.1:{}", self.port)),
                ("content-type", "application/json".to_string()),
                ("x-api-key", "sk-test".to_string()),
                ("anthropic-version", "2023-06-01".to_string()),
            ] {
                headers.insert(
                    http::HeaderName::from_static(name),
                    http::HeaderValue::from_str(&value).unwrap(),
                );
            }
            headers
        }

        fn original_cases() -> OriginalHeaderCases {
            OriginalHeaderCases {
                cases: ["Host", "Content-Type", "X-Api-Key", "anthropic-version"]
                    .iter()
                    .map(|name| (name.to_ascii_lowercase(), name.as_bytes().to_vec()))
                    .collect(),
            }
        }

        /// The exact bytes the raw path must put on the wire for `send`.
        fn expected_request(&self) -> Vec<u8> {
            build_raw_request(
                &http::Method::POST,
                MOCK_PATH,
                &self.headers(),
                &Self::original_cases(),
                MOCK_REQUEST_BODY,
            )
        }

        /// Send a request through the raw path with captured header cases.
        async fn send(&self) -> Result<ProxyResponse, ProxyError> {
            let mut extensions = http::Extensions::new();
            extensions.insert(Self::original_cases());
            send_request(
                format!("http://127.0.0.1:{}{MOCK_PATH}", self.port)
                    .parse()
                    .unwrap(),
                http::Method::POST,
                self.headers(),
                extensions,
                MOCK_REQUEST_BODY.to_vec(),
                std::time::Duration::from_secs(5),
                None,
            )
            .await
        }
    }

    /// Length of the first complete request (head + Content-Length body) in `buf`.
    fn complete_request_len(buf: &[u8]) -> Option<usize> {
        let header_end = buf.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
        let content_length = String::from_utf8_lossy(&buf[..header_end])
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let total = header_end + content_length;
        (buf.len() >= total).then_some(total)
    }

    fn mock_json_response(connection_close: bool) -> Vec<u8> {
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}\r\n",
            MOCK_JSON_BODY.len(),
            if connection_close {
                "Connection: close\r\n"
            } else {
                ""
            }
        )
        .into_bytes();
        response.extend_from_slice(MOCK_JSON_BODY);
        response
    }

    fn mock_sse_head_and_first_event() -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{}",
            sse_chunk(MOCK_SSE_EVENTS[0])
        )
    }

    fn sse_chunk(event: &str) -> String {
        format!("{:x}\r\n{event}\r\n", event.len())
    }

    async fn serve_mock_connection(
        mut socket: tokio::net::TcpStream,
        state: MockState,
        reply: fn(usize) -> MockReply,
    ) {
        let mut buf = Vec::new();
        loop {
            let request = loop {
                if let Some(len) = complete_request_len(&buf) {
                    break buf.drain(..len).collect::<Vec<u8>>();
                }
                let mut chunk = [0u8; 4096];
                match socket.read(&mut chunk).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
            };
            let index = {
                let mut requests = state.requests.lock().unwrap();
                requests.push(request);
                requests.len() - 1
            };

            match reply(index) {
                MockReply::KeepAlive => {
                    let _ = socket.write_all(&mock_json_response(false)).await;
                }
                MockReply::ConnectionClose => {
                    let _ = socket.write_all(&mock_json_response(true)).await;
                    return;
                }
                MockReply::IdleClose => {
                    let _ = socket.write_all(&mock_json_response(false)).await;
                    return;
                }
                MockReply::HangUp => return,
                MockReply::GatedSse => {
                    let _ = socket
                        .write_all(mock_sse_head_and_first_event().as_bytes())
                        .await;
                    let mut release = state.release.subscribe();
                    let _ = release.wait_for(|released| *released).await;
                    let mut rest: String =
                        MOCK_SSE_EVENTS[1..].iter().map(|e| sse_chunk(e)).collect();
                    rest.push_str("0\r\n\r\n");
                    let _ = socket.write_all(rest.as_bytes()).await;
                }
                MockReply::EndlessSse => {
                    let _ = socket
                        .write_all(mock_sse_head_and_first_event().as_bytes())
                        .await;
                    let mut sink = [0u8; 1024];
                    while matches!(socket.read(&mut sink).await, Ok(n) if n > 0) {}
                    state.hung_up_mid_stream.fetch_add(1, Ordering::SeqCst);
                    return;
                }
            }
        }
    }

    fn full_sse_body() -> Bytes {
        Bytes::from(MOCK_SSE_EVENTS.concat())
    }

    async fn wait_until(what: &str, condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Inner stream for driving `RawSubstitutingIo` without a socket: records
    /// what reaches it, optionally fails writes or flushes, and never yields
    /// data to reads.
    #[derive(Default)]
    struct ScriptedIo {
        written: Arc<Mutex<Vec<u8>>>,
        write_attempts: Arc<AtomicUsize>,
        max_write: Option<usize>,
        fail_writes: bool,
        fail_flush: bool,
    }

    impl tokio::io::AsyncRead for ScriptedIo {
        fn poll_read(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            _buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Pending
        }
    }

    impl tokio::io::AsyncWrite for ScriptedIo {
        fn poll_write(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            self.write_attempts.fetch_add(1, Ordering::SeqCst);
            if self.fail_writes {
                return std::task::Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
            }
            let n = self.max_write.map_or(buf.len(), |max| buf.len().min(max));
            self.written.lock().unwrap().extend_from_slice(&buf[..n]);
            std::task::Poll::Ready(Ok(n))
        }

        fn poll_flush(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            if self.fail_flush {
                return std::task::Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
            }
            std::task::Poll::Ready(Ok(()))
        }

        fn poll_shutdown(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn substituting_io_writes_only_raw_bytes_and_marks_them_written_on_flush() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let slot = Arc::new(RawSlot::new());
        let mut io = RawSubstitutingIo {
            inner: ScriptedIo {
                written: Arc::clone(&written),
                max_write: Some(3),
                ..ScriptedIo::default()
            },
            slot: Arc::clone(&slot),
        };

        slot.arm(Bytes::from_static(b"RAW REQUEST BYTES"));
        let placeholder = b"POST / HTTP/1.1\r\n\r\n";
        assert_eq!(io.write(placeholder).await.unwrap(), placeholder.len());
        assert!(
            !slot.is_fully_written(),
            "accepted bytes are not on the wire before a flush"
        );
        io.flush().await.unwrap();
        assert!(slot.is_fully_written());

        io.write_all(b"hyper-encoded leftovers").await.unwrap();
        io.flush().await.unwrap();
        assert_eq!(written.lock().unwrap().as_slice(), b"RAW REQUEST BYTES");

        slot.arm(Bytes::from_static(b"NEXT"));
        assert!(!slot.is_fully_written(), "arming resets the write state");
    }

    #[tokio::test]
    async fn substituting_io_flush_failure_leaves_request_unwritten() {
        let slot = Arc::new(RawSlot::new());
        let mut io = RawSubstitutingIo {
            inner: ScriptedIo {
                fail_flush: true,
                ..ScriptedIo::default()
            },
            slot: Arc::clone(&slot),
        };

        slot.arm(Bytes::from_static(b"RAW"));
        io.write_all(b"placeholder").await.unwrap();
        assert!(io.flush().await.is_err());
        assert!(!slot.is_fully_written());
    }

    #[tokio::test]
    async fn write_failure_on_raw_connection_is_before_write() {
        let conn = open_raw_conn(ScriptedIo {
            fail_writes: true,
            ..ScriptedIo::default()
        })
        .await
        .unwrap();

        let result =
            send_on_raw_conn(conn, &http::Method::POST, Bytes::from_static(b"RAW"), None).await;
        assert!(matches!(result, Err(RawSendError::BeforeWrite(_))));
    }

    #[test]
    fn connection_close_request_is_not_reusable() {
        let mut headers = http::HeaderMap::new();
        assert!(request_allows_reuse(&headers));
        headers.insert(
            http::header::CONNECTION,
            http::HeaderValue::from_static("keep-alive"),
        );
        assert!(request_allows_reuse(&headers));
        headers.insert(
            http::header::CONNECTION,
            http::HeaderValue::from_static("Upgrade, Close"),
        );
        assert!(!request_allows_reuse(&headers));
    }

    #[tokio::test]
    async fn sequential_raw_requests_reuse_one_connection() {
        let upstream = MockUpstream::spawn(|_| MockReply::KeepAlive).await;

        for _ in 0..2 {
            let response = upstream.send().await.expect("raw request");
            assert_eq!(response.status(), http::StatusCode::OK);
            assert_eq!(response.bytes().await.unwrap().as_ref(), MOCK_JSON_BODY);
        }

        assert_eq!(
            upstream.accepted(),
            1,
            "second request must reuse the connection"
        );
        let expected = upstream.expected_request();
        assert!(
            String::from_utf8_lossy(&expected).contains("\r\nX-Api-Key: sk-test\r\n"),
            "raw request keeps the captured header casing"
        );
        assert_eq!(upstream.requests(), vec![expected.clone(), expected]);
        assert_eq!(upstream.pooled_conns(), 1);
    }

    #[tokio::test]
    async fn connection_close_response_is_not_reused() {
        let upstream = MockUpstream::spawn(|_| MockReply::ConnectionClose).await;

        for _ in 0..2 {
            let response = upstream.send().await.expect("raw request");
            assert_eq!(response.bytes().await.unwrap().as_ref(), MOCK_JSON_BODY);
        }

        assert_eq!(upstream.accepted(), 2);
        assert_eq!(upstream.requests().len(), 2);
    }

    #[tokio::test]
    async fn idle_connection_closed_by_upstream_is_replaced() {
        let upstream = MockUpstream::spawn(|_| MockReply::IdleClose).await;

        let first = upstream.send().await.expect("first request");
        assert_eq!(first.bytes().await.unwrap().as_ref(), MOCK_JSON_BODY);
        tokio::time::sleep(Duration::from_millis(50)).await;
        let second = upstream.send().await.expect("second request");
        assert_eq!(second.bytes().await.unwrap().as_ref(), MOCK_JSON_BODY);

        assert_eq!(upstream.accepted(), 2);
        let expected = upstream.expected_request();
        assert_eq!(upstream.requests(), vec![expected.clone(), expected]);
    }

    #[tokio::test]
    async fn dropped_body_never_returns_connection_to_service() {
        let upstream = MockUpstream::spawn(|index| {
            if index == 0 {
                MockReply::EndlessSse
            } else {
                MockReply::KeepAlive
            }
        })
        .await;

        let mut stream = upstream
            .send()
            .await
            .expect("streaming request")
            .bytes_stream();
        let first = stream.next().await.expect("first event").unwrap();
        assert_eq!(first.as_ref(), MOCK_SSE_EVENTS[0].as_bytes());
        drop(stream);

        let next = upstream.send().await.expect("next request");
        assert_eq!(next.bytes().await.unwrap().as_ref(), MOCK_JSON_BODY);
        assert_eq!(
            upstream.accepted(),
            2,
            "abandoned stream must not be reused"
        );

        let hung_up = Arc::clone(&upstream.state.hung_up_mid_stream);
        wait_until("the abandoned connection to be closed", || {
            hung_up.load(Ordering::SeqCst) == 1
        })
        .await;
    }

    #[tokio::test]
    async fn pooled_connection_failing_before_write_is_retried_on_fresh_connection() {
        let upstream = MockUpstream::spawn(|_| MockReply::KeepAlive).await;
        let stale_writes = Arc::new(AtomicUsize::new(0));
        let mut stale = open_raw_conn(ScriptedIo {
            fail_writes: true,
            write_attempts: Arc::clone(&stale_writes),
            ..ScriptedIo::default()
        })
        .await
        .unwrap();
        stale.sender.ready().await.expect("idle connection");
        checkin_raw_conn(upstream.pool_key(), stale);

        let response = upstream
            .send()
            .await
            .expect("retried on a fresh connection");
        assert_eq!(response.status(), http::StatusCode::OK);
        assert_eq!(response.bytes().await.unwrap().as_ref(), MOCK_JSON_BODY);

        assert_eq!(
            stale_writes.load(Ordering::SeqCst),
            1,
            "the pooled connection is tried first"
        );
        assert_eq!(upstream.accepted(), 1);
        assert_eq!(upstream.requests(), vec![upstream.expected_request()]);
    }

    #[tokio::test]
    async fn reused_connection_failing_after_write_is_not_retried() {
        let upstream = MockUpstream::spawn(|index| {
            if index == 0 {
                MockReply::KeepAlive
            } else {
                MockReply::HangUp
            }
        })
        .await;

        let first = upstream.send().await.expect("first request");
        assert_eq!(first.bytes().await.unwrap().as_ref(), MOCK_JSON_BODY);

        let result = upstream.send().await;
        assert!(
            matches!(result, Err(ProxyError::ForwardFailed(ref m)) if m.contains("Response parse failed")),
            "expected the post-write failure itself"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(upstream.accepted(), 1, "no retry on another connection");
        assert_eq!(upstream.requests().len(), 2);
    }

    #[tokio::test]
    async fn reused_connection_streams_sse_incrementally() {
        let upstream = MockUpstream::spawn(|index| {
            if index == 0 {
                MockReply::KeepAlive
            } else {
                MockReply::GatedSse
            }
        })
        .await;

        let warm_up = upstream.send().await.expect("first request");
        assert_eq!(warm_up.bytes().await.unwrap().as_ref(), MOCK_JSON_BODY);

        let response = upstream.send().await.expect("streaming request");
        assert!(response.is_sse());
        let mut stream = response.bytes_stream();
        let first = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("first event arrives before the rest of the body is sent")
            .expect("first event")
            .unwrap();
        assert_eq!(first.as_ref(), MOCK_SSE_EVENTS[0].as_bytes());

        upstream.release_streams();
        let mut body = first.to_vec();
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(body, full_sse_body());
        assert_eq!(upstream.accepted(), 1);
    }

    #[tokio::test]
    async fn concurrent_streams_beyond_pool_capacity_complete_in_full() {
        let upstream = MockUpstream::spawn(|_| MockReply::GatedSse).await;
        let count = RAW_POOL_MAX_PER_KEY + 4;

        // Every response head arrives (and its connection is pooled) while all
        // bodies are still held back, so pool overflow evicts live streams.
        let responses = futures::future::join_all((0..count).map(|_| upstream.send())).await;
        assert_eq!(upstream.accepted(), count);
        assert_eq!(upstream.pooled_conns(), RAW_POOL_MAX_PER_KEY);

        upstream.release_streams();
        let bodies = futures::future::join_all(
            responses
                .into_iter()
                .map(|response| response.expect("streaming request").bytes()),
        )
        .await;
        for body in bodies {
            assert_eq!(body.expect("complete body"), full_sse_body());
        }
    }
}
