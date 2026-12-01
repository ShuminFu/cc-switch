//! Hyper-based HTTP client for proxy forwarding
//!
//! Uses raw TCP/TLS writes to preserve exact original header name casing.
//! Supports HTTP CONNECT tunneling through upstream proxies.
//! Falls back to hyper-util Client (title-case headers) when raw write is not feasible.

use super::outbound_body::OutboundBody;
use super::ProxyError;
use bytes::Bytes;
use futures::{stream::Stream, StreamExt};
use http_body_util::BodyExt;
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::{client::legacy::Client, rt::TokioExecutor};
use std::sync::OnceLock;

/// Upper bound for a fully buffered (non-streaming) upstream response.
pub const MAX_BUFFERED_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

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
        let mut headers_buf = [httparse::EMPTY_HEADER; 256];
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

/// Request body of the fallback client: a buffered body or one streamed
/// from the outbound JSON serializer (NX-01).
type FallbackBody = http_body_util::combinators::BoxBody<Bytes, std::io::Error>;

type HyperClient = Client<
    hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>,
    FallbackBody,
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
    ///
    /// Bodies larger than [`MAX_BUFFERED_RESPONSE_BYTES`] are rejected so a
    /// misbehaving upstream cannot exhaust memory (PRX-11).
    pub async fn bytes(self) -> Result<Bytes, ProxyError> {
        fn too_large() -> ProxyError {
            ProxyError::ForwardFailed(format!(
                "Upstream response body exceeds {} MB",
                MAX_BUFFERED_RESPONSE_BYTES / (1024 * 1024)
            ))
        }
        let read_err = |e: &dyn std::fmt::Display| {
            ProxyError::ForwardFailed(format!("Failed to read response body: {e}"))
        };
        match self {
            Self::Hyper(r) => {
                let limited =
                    http_body_util::Limited::new(r.into_body(), MAX_BUFFERED_RESPONSE_BYTES);
                let collected = limited.collect().await.map_err(|e| {
                    if e.downcast_ref::<http_body_util::LengthLimitError>()
                        .is_some()
                    {
                        too_large()
                    } else {
                        read_err(&e)
                    }
                })?;
                Ok(collected.to_bytes())
            }
            Self::Reqwest(mut r) => {
                if r.content_length()
                    .is_some_and(|len| len as usize > MAX_BUFFERED_RESPONSE_BYTES)
                {
                    return Err(too_large());
                }
                let mut body = bytes::BytesMut::new();
                while let Some(chunk) = r.chunk().await.map_err(|e| read_err(&e))? {
                    if body.len() + chunk.len() > MAX_BUFFERED_RESPONSE_BYTES {
                        return Err(too_large());
                    }
                    body.extend_from_slice(&chunk);
                }
                Ok(body.freeze())
            }
            Self::Buffered { body, .. } => Ok(body),
            Self::Streamed { mut stream, .. } => {
                let mut body = bytes::BytesMut::new();
                while let Some(chunk) = stream.next().await {
                    let chunk = chunk.map_err(|e| read_err(&e))?;
                    if body.len() + chunk.len() > MAX_BUFFERED_RESPONSE_BYTES {
                        return Err(too_large());
                    }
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
#[cfg(test)]
pub async fn send_request(
    uri: http::Uri,
    method: http::Method,
    headers: http::HeaderMap,
    original_extensions: http::Extensions,
    body: OutboundBody<'_>,
    timeout: std::time::Duration,
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, ProxyError> {
    send_request_with_ca(
        uri,
        method,
        headers,
        original_extensions,
        body,
        timeout,
        proxy_url,
        None,
    )
    .await
}

/// [`send_request`] trusting the extra CA certificates of `ca_bundle` (RT-07).
#[allow(clippy::too_many_arguments)]
pub async fn send_request_with_ca(
    uri: http::Uri,
    method: http::Method,
    headers: http::HeaderMap,
    original_extensions: http::Extensions,
    body: OutboundBody<'_>,
    timeout: std::time::Duration,
    proxy_url: Option<&str>,
    ca_bundle: Option<&str>,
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
            send_raw_request(
                &uri,
                &method,
                &headers,
                original_cases,
                body,
                proxy_url,
                ca_bundle,
            ),
        )
        .await
        .map_err(|_| ProxyError::Timeout(format!("请求超时: {}s", timeout.as_secs())))?;

        match result {
            Ok(resp) => return Ok(resp),
            Err(RawSendError::AfterWrite(e)) => {
                // The request was fully written; falling back would send it a
                // second time (duplicate upstream request / double billing).
                return Err(e);
            }
            Err(e @ RawSendError::BeforeWrite(_)) => {
                let e = e.into_inner();
                if proxy_url.is_some() || ca_bundle.is_some() {
                    // Don't bypass configured proxy with direct connect fallback
                    // (nor a provider's own CA bundle, RT-07).
                    return Err(e);
                }
                log::warn!("[HyperClient] Raw write failed, falling back to hyper-util: {e}");
                // Fall through to hyper-util Client
            }
        }
    }

    // Fallback: hyper-util Client (title-case headers, no proxy support)
    let (fallback_body, feed) = if body.is_small() {
        let full = http_body_util::Full::new(Bytes::from(body.to_vec()))
            .map_err(|never| match never {})
            .boxed();
        (full, None)
    } else {
        let (streamed, feed) = body.channel();
        (streamed.boxed(), Some(feed))
    };
    let mut req = http::Request::builder()
        .method(method)
        .uri(&uri)
        .body(fallback_body)
        .map_err(|e| ProxyError::ForwardFailed(format!("Failed to build request: {e}")))?;

    *req.headers_mut() = headers;
    *req.extensions_mut() = original_extensions;

    let client = global_hyper_client();
    let send = client.request(req);
    let send = async move {
        match feed {
            Some(feed) => super::outbound_body::drive(send, feed).await,
            None => send.await,
        }
    };
    let resp = tokio::time::timeout(timeout, send)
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

/// Send request via raw TCP/TLS with exact original header casing.
///
/// When `proxy_url` is provided, establishes an HTTP CONNECT tunnel through
/// the proxy first, then performs TLS + raw write through the tunnel.
/// This preserves header casing even when an upstream proxy is configured.
/// Failure of the raw-write transport, split by whether the request may have
/// reached the upstream. Only `BeforeWrite` failures may be retried on another
/// transport; retrying an `AfterWrite` failure could send (and bill) the same
/// request twice.
#[derive(Debug)]
enum RawSendError {
    /// DNS / connect / proxy CONNECT / TLS handshake / partial write: the
    /// upstream cannot have received a complete request.
    BeforeWrite(ProxyError),
    /// The full request was written; the response failed afterwards.
    AfterWrite(ProxyError),
}

impl From<ProxyError> for RawSendError {
    fn from(e: ProxyError) -> Self {
        RawSendError::BeforeWrite(e)
    }
}

impl RawSendError {
    fn into_inner(self) -> ProxyError {
        match self {
            RawSendError::BeforeWrite(e) | RawSendError::AfterWrite(e) => e,
        }
    }
}

/// Any bidirectional byte stream (plain TCP, TLS, or TLS through a proxy tunnel).
trait RawIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin> RawIo for T {}
type BoxedIo = Box<dyn RawIo>;

/// A reusable raw-write connection (PRX-04): raw request bytes go to
/// `writer`; hyper parses responses from the read half via `sender`.
struct PooledRawConn {
    writer: tokio::io::WriteHalf<BoxedIo>,
    sender: hyper::client::conn::http1::SendRequest<http_body_util::Full<Bytes>>,
    /// Counts hyper's (discarded) writes: once it has written the dummy
    /// request it is waiting for the response (QA-06).
    hyper_writes: tokio::sync::watch::Receiver<u64>,
    idle_since: std::time::Instant,
}

/// Idle raw connections per `(scheme, host, port, proxy)`.
const RAW_POOL_MAX_IDLE_PER_HOST: usize = 8;
const RAW_POOL_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

fn raw_pool() -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<PooledRawConn>>> {
    static POOL: OnceLock<std::sync::Mutex<std::collections::HashMap<String, Vec<PooledRawConn>>>> =
        OnceLock::new();
    POOL.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Number of new upstream connections opened by the raw path (for tests).
static RAW_CONNECTIONS_OPENED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

fn checkout_raw_conn(key: &str) -> Option<PooledRawConn> {
    let mut pool = raw_pool().lock().unwrap_or_else(|e| e.into_inner());
    let conns = pool.get_mut(key)?;
    while let Some(conn) = conns.pop() {
        if conn.idle_since.elapsed() < RAW_POOL_IDLE_TIMEOUT
            && !conn.sender.is_closed()
            && conn.sender.is_ready()
        {
            return Some(conn);
        }
    }
    None
}

fn checkin_raw_conn(key: String, mut conn: PooledRawConn) {
    if conn.sender.is_closed() {
        return;
    }
    conn.idle_since = std::time::Instant::now();
    let mut pool = raw_pool().lock().unwrap_or_else(|e| e.into_inner());
    let conns = pool.entry(key).or_default();
    conns.retain(|c| !c.sender.is_closed() && c.idle_since.elapsed() < RAW_POOL_IDLE_TIMEOUT);
    if conns.len() < RAW_POOL_MAX_IDLE_PER_HOST {
        conns.push(conn);
    }
}

async fn open_raw_conn(
    scheme: &str,
    host: &str,
    port: u16,
    proxy_url: Option<&str>,
    ca_bundle: Option<&str>,
) -> Result<PooledRawConn, ProxyError> {
    // Establish TCP connection — either direct or through HTTP CONNECT proxy
    let stream = if let Some(proxy) = proxy_url {
        connect_via_proxy(proxy, host, port).await?
    } else {
        ProxyStream::Tcp(
            tokio::net::TcpStream::connect((host, port))
                .await
                .map_err(|e| ProxyError::ForwardFailed(format!("TCP connect failed: {e}")))?,
        )
    };

    let io: BoxedIo = if scheme == "https" {
        let custom;
        let tls_connector = match ca_bundle {
            Some(path) => {
                custom = super::outbound_route::tls_connector(Some(path))?;
                &custom
            }
            None => global_tls_connector(),
        };
        let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
            .map_err(|e| ProxyError::ForwardFailed(format!("Invalid server name: {e}")))?;
        let tls_stream = tls_connector
            .connect(server_name, stream)
            .await
            .map_err(|e| ProxyError::ForwardFailed(format!("TLS handshake failed: {e}")))?;
        Box::new(tls_stream)
    } else {
        Box::new(stream)
    };
    RAW_CONNECTIONS_OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

    let (read_half, writer) = tokio::io::split(io);
    let (writes_tx, hyper_writes) = tokio::sync::watch::channel(0u64);
    let hyper_io = hyper_util::rt::TokioIo::new(WriteFilter::new(read_half, writes_tx));
    let (sender, conn) = hyper::client::conn::http1::Builder::new()
        .preserve_header_case(true)
        .handshake::<_, http_body_util::Full<Bytes>>(hyper_io)
        .await
        .map_err(|e| ProxyError::ForwardFailed(format!("Handshake failed: {e}")))?;
    tokio::spawn(async move {
        if let Err(e) = conn.await {
            log::debug!("[HyperClient] raw conn driver error: {e}");
        }
    });
    Ok(PooledRawConn {
        writer,
        sender,
        hyper_writes,
        idle_since: std::time::Instant::now(),
    })
}

fn raw_pool_key(
    scheme: &str,
    host: &str,
    port: u16,
    proxy_url: Option<&str>,
    ca_bundle: Option<&str>,
) -> String {
    format!(
        "{scheme}://{host}:{port}|{}|{}",
        proxy_url.unwrap_or(""),
        ca_bundle.unwrap_or("")
    )
}

/// Open one idle raw connection to `uri`'s origin ahead of the first request
/// (PX-13), so that request skips TCP + TLS setup. Returns `false` when an
/// idle pooled connection already exists. `ca_bundle` is the provider's own
/// CA bundle (RT-07), which also keys the pool.
pub async fn prewarm_raw_connection_with_ca(
    uri: &http::Uri,
    proxy_url: Option<&str>,
    ca_bundle: Option<&str>,
) -> Result<bool, ProxyError> {
    let scheme = uri.scheme_str().unwrap_or("https");
    let host = uri
        .host()
        .ok_or_else(|| ProxyError::ForwardFailed("URI has no host".into()))?;
    let port = uri
        .port_u16()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    let key = raw_pool_key(scheme, host, port, proxy_url, ca_bundle);
    {
        let pool = raw_pool().lock().unwrap_or_else(|e| e.into_inner());
        let has_idle = pool.get(&key).is_some_and(|conns| {
            conns
                .iter()
                .any(|c| !c.sender.is_closed() && c.idle_since.elapsed() < RAW_POOL_IDLE_TIMEOUT)
        });
        if has_idle {
            return Ok(false);
        }
    }
    let conn = open_raw_conn(scheme, host, port, proxy_url, ca_bundle).await?;
    checkin_raw_conn(key, conn);
    Ok(true)
}

/// Whether a hyper error means the (reused) connection was already closed by
/// the server before it produced any response — safe to retry on a fresh
/// connection because the server never processed the request.
fn is_stale_connection_error(err: &hyper::Error) -> bool {
    err.is_incomplete_message() || err.is_canceled() || err.is_closed()
}

async fn send_raw_request(
    uri: &http::Uri,
    method: &http::Method,
    headers: &http::HeaderMap,
    original_cases: &OriginalHeaderCases,
    body: OutboundBody<'_>,
    proxy_url: Option<&str>,
    ca_bundle: Option<&str>,
) -> Result<ProxyResponse, RawSendError> {
    use tokio::io::AsyncWriteExt;

    let scheme = uri.scheme_str().unwrap_or("https");
    let host = uri
        .host()
        .ok_or_else(|| ProxyError::ForwardFailed("URI has no host".into()))?;
    let port = uri
        .port_u16()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    let path_and_query = uri.path_and_query().map(|pq| pq.as_str()).unwrap_or("/");
    let pool_key = raw_pool_key(scheme, host, port, proxy_url, ca_bundle);

    // Build raw HTTP request bytes
    let mut head = build_raw_head(method, path_and_query, headers, original_cases, body.len());
    // Small bodies go out in the same write as the head (one segment, as
    // before); large ones are serialized chunk by chunk straight into the
    // connection, so no full copy of the body is ever buffered (NX-01).
    let stream_body = !body.is_small();
    if !stream_body {
        if let Some(mut chunks) = body.chunks() {
            head.reserve_exact(body.len());
            chunks.finish_into(&mut head);
        }
    }

    // At most one retry, and only when a *pooled* connection turns out to be
    // stale; a fresh connection's failure is final.
    let mut reused = checkout_raw_conn(&pool_key);
    loop {
        let was_reused = reused.is_some();
        let mut conn = match reused.take() {
            Some(conn) => conn,
            None => open_raw_conn(scheme, host, port, proxy_url, ca_bundle).await?,
        };

        // Hyper "sends" a dummy request (discarded by WriteFilter) and parses
        // the response the upstream wrote for our raw request.
        //
        // QA-06: hand hyper the dummy request *before* the raw bytes go out
        // and wait until it has written it, i.e. until it expects a response.
        // Writing first let a fast upstream answer while hyper's connection
        // driver was still idle; hyper then rejected the answer as an
        // unexpected message and closed the connection, so a request the
        // upstream had already served failed as "canceled" (and a pooled
        // connection was retried: the request went out twice).
        let dummy_req = http::Request::builder()
            .method(method.clone())
            .uri("/")
            .body(http_body_util::Full::new(Bytes::new()))
            .map_err(|e| ProxyError::ForwardFailed(format!("Build dummy request: {e}")))?;
        let mut hyper_writes = conn.hyper_writes.clone();
        let writes_before = *hyper_writes.borrow_and_update();
        let response = conn.sender.send_request(dummy_req);
        let mut response = std::pin::pin!(response);
        let ready = tokio::select! {
            biased;
            early = &mut response => Err(early.err()),
            written = hyper_writes.wait_for(|n| *n > writes_before) => {
                written.map(|_| ()).map_err(|_| None)
            }
        };
        if let Err(e) = ready {
            // Nothing was written: the connection was already unusable.
            if was_reused {
                log::debug!(
                    "[HyperClient] pooled connection unusable before write, reconnecting: {e:?}"
                );
                continue;
            }
            return Err(ProxyError::ForwardFailed(format!(
                "Connection closed before the request was sent: {e:?}"
            ))
            .into());
        }

        let written = match conn.writer.write_all(&head).await {
            // A resend after a stale pooled connection re-runs the serializer.
            Ok(()) if stream_body => write_streamed_body(&mut conn.writer, body).await,
            Ok(()) => Ok(()),
            Err(e) => Err(e),
        };
        if let Err(e) = written {
            if was_reused {
                log::debug!("[HyperClient] pooled connection failed on write, reconnecting: {e}");
                continue;
            }
            return Err(ProxyError::ForwardFailed(format!("Write failed: {e}")).into());
        }
        if let Err(e) = conn.writer.flush().await {
            return Err(RawSendError::AfterWrite(ProxyError::ForwardFailed(
                format!("Flush failed: {e}"),
            )));
        }

        match response.await {
            Ok(resp) => return Ok(release_after_body(resp, pool_key, conn)),
            Err(e) if was_reused && is_stale_connection_error(&e) => {
                log::debug!("[HyperClient] pooled connection was closed by upstream, retrying on a fresh connection: {e}");
                continue;
            }
            Err(e) => {
                return Err(RawSendError::AfterWrite(ProxyError::ForwardFailed(
                    format!("Response parse failed: {e}"),
                )));
            }
        }
    }
}

/// Returns a raw connection to the pool once its response body has been read
/// to the end; a body dropped early (or failing) closes the connection.
struct PoolReturn {
    slot: Option<(String, PooledRawConn)>,
}

impl PoolReturn {
    fn release(&mut self) {
        if let Some((key, conn)) = self.slot.take() {
            checkin_raw_conn(key, conn);
        }
    }

    fn discard(&mut self) {
        self.slot = None;
    }
}

/// QA-06: a raw connection goes back to the pool only after its response
/// body is complete. Checking it in when the headers arrived let the next
/// request write onto a connection whose previous (streamed) body was still
/// being read; if that body was then dropped early, hyper closed the
/// connection, the queued request failed as "canceled" although the
/// upstream had already answered it, and the stale-connection retry sent it
/// a second time.
fn release_after_body(
    resp: hyper::Response<hyper::body::Incoming>,
    pool_key: String,
    conn: PooledRawConn,
) -> ProxyResponse {
    use futures::StreamExt;
    use hyper::body::Body as _;

    if resp.body().is_end_stream() {
        checkin_raw_conn(pool_key, conn);
        return ProxyResponse::Hyper(resp);
    }
    let (parts, body) = resp.into_parts();
    let guard = PoolReturn {
        slot: Some((pool_key, conn)),
    };
    let stream = futures::stream::unfold(Some((body, guard)), |state| async move {
        let (mut body, mut guard) = state?;
        match body.frame().await {
            Some(Ok(frame)) => {
                let data = frame.into_data().unwrap_or_default();
                if body.is_end_stream() {
                    guard.release();
                }
                Some((Ok(data), Some((body, guard))))
            }
            Some(Err(e)) => {
                guard.discard();
                Some((Err(std::io::Error::other(e.to_string())), None))
            }
            None => {
                guard.release();
                None
            }
        }
    })
    .filter(|chunk| futures::future::ready(!matches!(chunk, Ok(b) if b.is_empty())));
    ProxyResponse::streamed(parts.status, parts.headers, stream)
}

/// Serialize `body` into `writer` one [`CHUNK_SIZE`] buffer at a time, reusing
/// the buffer.
///
/// [`CHUNK_SIZE`]: super::outbound_body::CHUNK_SIZE
async fn write_streamed_body<W>(writer: &mut W, body: OutboundBody<'_>) -> std::io::Result<()>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    use super::outbound_body::CHUNK_SIZE;
    use tokio::io::AsyncWriteExt;

    let Some(mut chunks) = body.chunks() else {
        return Ok(());
    };
    let mut buf = Vec::with_capacity(CHUNK_SIZE + 64);
    while !chunks.is_done() {
        buf.clear();
        chunks.fill(&mut buf, CHUNK_SIZE);
        writer.write_all(&buf).await?;
    }
    Ok(())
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

    // Expect "HTTP/1.1 200 ..." or "HTTP/1.0 200 ..."
    if !status_line.contains(" 200 ") {
        if status_line.contains(" 407 ") {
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
/// Request line + headers + blank line. The body is written to the socket
/// separately so a large body is never copied into a second buffer (PRX-11).
fn build_raw_head(
    method: &http::Method,
    path_and_query: &str,
    headers: &http::HeaderMap,
    original_cases: &OriginalHeaderCases,
    body_len: usize,
) -> Vec<u8> {
    let mut raw = Vec::with_capacity(4096);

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
        raw.extend_from_slice(body_len.to_string().as_bytes());
        raw.extend_from_slice(b"\r\n");
    }

    // End of headers
    raw.extend_from_slice(b"\r\n");

    raw
}

/// A stream wrapper that discards all writes but passes reads through.
///
/// This lets hyper's connection driver think it sent a request (its encoded bytes
/// go to /dev/null), while correctly parsing the response that the upstream server
/// sends in reply to our raw-written request.
struct WriteFilter<S> {
    inner: S,
    /// Bumped on every discarded write (see `PooledRawConn::hyper_writes`).
    writes: tokio::sync::watch::Sender<u64>,
}

impl<S> WriteFilter<S> {
    fn new(inner: S, writes: tokio::sync::watch::Sender<u64>) -> Self {
        Self { inner, writes }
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
        self.writes.send_modify(|n| *n += 1);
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

    /// PRX-04: sequential requests reuse pooled raw connections.
    #[tokio::test]
    async fn raw_path_reuses_connections() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let accepted = Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = axum::Router::new().fallback(|| async { "{\"ok\":true}" });
        let counter = accepted.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                counter.fetch_add(1, Ordering::SeqCst);
                let app = app.clone();
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(
                        move |req: hyper::Request<hyper::body::Incoming>| {
                            let mut app = app.clone();
                            async move {
                                let (parts, body) = req.into_parts();
                                let req =
                                    http::Request::from_parts(parts, axum::body::Body::new(body));
                                <axum::Router as tower::Service<http::Request<axum::body::Body>>>::call(&mut app, req).await
                            }
                        },
                    );
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                        .await;
                });
            }
        });

        for _ in 0..10 {
            let uri: http::Uri = format!("http://{addr}/v1/messages").parse().unwrap();
            let mut headers = http::HeaderMap::new();
            headers.insert(http::header::HOST, addr.to_string().parse().unwrap());
            headers.insert(http::header::CONTENT_LENGTH, "2".parse().unwrap());
            let mut ext = http::Extensions::new();
            ext.insert(OriginalHeaderCases {
                cases: vec![("host".into(), b"Host".to_vec())],
            });
            let resp = send_request(
                uri,
                http::Method::POST,
                headers,
                ext,
                OutboundBody::json(&serde_json::json!({}), false),
                std::time::Duration::from_secs(5),
                None,
            )
            .await
            .expect("request");
            let body = resp.bytes().await.expect("body");
            assert_eq!(&body[..], b"{\"ok\":true}");
            // Give the connection driver a moment to mark the conn idle.
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let opened = accepted.load(Ordering::SeqCst);
        assert!(
            opened <= 2,
            "expected pooled reuse, opened {opened} connections"
        );
    }

    /// A pooled connection closed by the upstream is transparently replaced.
    #[tokio::test]
    async fn stale_pooled_connection_is_replaced() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Each connection answers exactly one request, then closes.
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let mut seen = Vec::new();
                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        seen.extend_from_slice(&buf[..n]);
                        if seen.ends_with(b"{}") {
                            break;
                        }
                    }
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .await;
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        for _ in 0..3 {
            let uri: http::Uri = format!("http://{addr}/x").parse().unwrap();
            let mut headers = http::HeaderMap::new();
            headers.insert(http::header::HOST, addr.to_string().parse().unwrap());
            headers.insert(http::header::CONTENT_LENGTH, "2".parse().unwrap());
            let mut ext = http::Extensions::new();
            ext.insert(OriginalHeaderCases {
                cases: vec![("host".into(), b"Host".to_vec())],
            });
            let resp = send_request(
                uri,
                http::Method::POST,
                headers,
                ext,
                OutboundBody::json(&serde_json::json!({}), false),
                std::time::Duration::from_secs(5),
                None,
            )
            .await
            .expect("request must succeed even if the pooled conn was closed");
            assert_eq!(&resp.bytes().await.unwrap()[..], b"ok");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    /// NX-01: a large body is serialized straight into the raw connection; when
    /// the pooled connection turns out to be stale the serializer runs again,
    /// and every copy the upstream sees is exactly `serde_json::to_vec`.
    #[tokio::test]
    async fn streamed_body_is_reserialized_after_a_stale_pooled_connection() {
        use std::sync::{Arc, Mutex};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let value = serde_json::json!({
            "model": "m",
            "messages": [{"role": "user", "content": "line\n\"q\" é ".repeat(60_000)}],
        });
        let expected = serde_json::to_vec(&value).unwrap();
        assert!(expected.len() > crate::proxy::outbound_body::STREAM_THRESHOLD * 2);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let bodies: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let seen_bodies = Arc::clone(&bodies);
        // Each connection answers exactly one request, then closes.
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let seen_bodies = Arc::clone(&seen_bodies);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 64 * 1024];
                    let mut seen = Vec::new();
                    let (head_end, len) = loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        seen.extend_from_slice(&buf[..n]);
                        if let Some(pos) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&seen[..pos]).to_lowercase();
                            let len: usize = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length: "))
                                .and_then(|v| v.trim().parse().ok())
                                .expect("content-length");
                            break (pos + 4, len);
                        }
                    };
                    while seen.len() < head_end + len {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        seen.extend_from_slice(&buf[..n]);
                    }
                    seen_bodies
                        .lock()
                        .unwrap()
                        .push(seen[head_end..head_end + len].to_vec());
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .await;
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        for _ in 0..3 {
            let uri: http::Uri = format!("http://{addr}/x").parse().unwrap();
            let mut headers = http::HeaderMap::new();
            headers.insert(http::header::HOST, addr.to_string().parse().unwrap());
            let mut ext = http::Extensions::new();
            ext.insert(OriginalHeaderCases {
                cases: vec![("host".into(), b"Host".to_vec())],
            });
            let resp = send_request(
                uri,
                http::Method::POST,
                headers,
                ext,
                OutboundBody::json(&value, false),
                std::time::Duration::from_secs(5),
                None,
            )
            .await
            .expect("request must succeed even if the pooled conn was closed");
            assert_eq!(&resp.bytes().await.unwrap()[..], b"ok");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let bodies = bodies.lock().unwrap();
        assert!(bodies.len() >= 3);
        assert!(bodies.iter().all(|b| *b == expected));
    }

    /// PRX-01: when the upstream accepts the full request and then replies with
    /// garbage, the request must NOT be re-sent through the fallback client.
    #[tokio::test]
    async fn raw_after_write_failure_does_not_resend_request() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&requests);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let counter = Arc::clone(&counter);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let mut seen = Vec::new();
                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        seen.extend_from_slice(&buf[..n]);
                        if seen.windows(4).any(|w| w == b"\r\n\r\n") && seen.ends_with(b"{}") {
                            break;
                        }
                    }
                    counter.fetch_add(1, Ordering::SeqCst);
                    let _ = sock.write_all(b"NOT-HTTP garbage\r\n\r\n").await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let uri: http::Uri = format!("http://{addr}/v1/messages").parse().unwrap();
        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::HOST, addr.to_string().parse().unwrap());
        headers.insert(http::header::CONTENT_LENGTH, "2".parse().unwrap());
        let mut ext = http::Extensions::new();
        ext.insert(OriginalHeaderCases {
            cases: vec![("host".into(), b"Host".to_vec())],
        });
        let result = send_request(
            uri,
            http::Method::POST,
            headers,
            ext,
            OutboundBody::json(&serde_json::json!({}), false),
            std::time::Duration::from_secs(5),
            None,
        )
        .await;
        assert!(result.is_err());
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert_eq!(requests.load(Ordering::SeqCst), 1);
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
