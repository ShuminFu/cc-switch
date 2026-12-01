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
/// Populated per request in `server.rs` (`header_case_tap`) from the raw bytes hyper reads.
/// Used in `send_request` to manually write headers with original casing when hyper's
/// own mechanism fails.
#[derive(Clone, Debug, Default)]
pub(crate) struct OriginalHeaderCases {
    /// Ordered list of (lowercase_name, original_wire_bytes) pairs.
    /// Multiple entries with the same name are allowed (for repeated headers).
    pub cases: Vec<(String, Vec<u8>)>,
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
    ///
    /// PERF-06: bodies larger than [`MAX_BUFFERED_BODY`] are refused (502)
    /// instead of being buffered without bound.
    pub async fn bytes(self) -> Result<Bytes, ProxyError> {
        self.bytes_limited(MAX_BUFFERED_BODY).await
    }

    /// [`Self::bytes`] with an explicit cap.
    pub async fn bytes_limited(self, limit: usize) -> Result<Bytes, ProxyError> {
        let too_large = || {
            ProxyError::ForwardFailed(crate::tr!(
                "proxy.upstreamBodyTooLarge",
                mb = limit / (1024 * 1024)
            ))
        };
        let declared = self
            .headers()
            .get(http::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        if declared.is_some_and(|len| len > limit as u64) {
            return Err(too_large());
        }
        if let Self::Buffered { body, .. } = self {
            return if body.len() > limit {
                Err(too_large())
            } else {
                Ok(body)
            };
        }
        let mut stream = std::pin::pin!(self.bytes_stream());
        let mut first: Option<Bytes> = None;
        let mut body = bytes::BytesMut::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| {
                ProxyError::ForwardFailed(format!("Failed to read response body: {e}"))
            })?;
            let so_far = first.as_ref().map_or(0, Bytes::len) + body.len();
            if so_far + chunk.len() > limit {
                return Err(too_large());
            }
            // Single-chunk bodies (the common case) are returned without a copy.
            match first.take() {
                None if body.is_empty() => first = Some(chunk),
                Some(previous) => {
                    body.extend_from_slice(&previous);
                    body.extend_from_slice(&chunk);
                }
                None => body.extend_from_slice(&chunk),
            }
        }
        Ok(first.unwrap_or_else(|| body.freeze()))
    }
    /// Consume the response and return a byte-chunk stream (for SSE pass-through).
    pub fn bytes_stream(self) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
        use futures::StreamExt;

        match self {
            Self::Hyper(r) => {
                // PERF-05: a pooled connection's ticket, told when the body ends.
                let ticket = r.extensions().get::<ReturnTicket>().cloned();
                let body = r.into_body();
                let stream = futures::stream::unfold((body, ticket), |(mut body, ticket)| async {
                    match body.frame().await {
                        Some(Ok(frame)) => {
                            if let Ok(data) = frame.into_data() {
                                if data.is_empty() {
                                    Some((Ok(Bytes::new()), (body, ticket)))
                                } else {
                                    Some((Ok(data), (body, ticket)))
                                }
                            } else {
                                Some((Ok(Bytes::new()), (body, ticket)))
                            }
                        }
                        Some(Err(e)) => {
                            Some((Err(std::io::Error::other(e.to_string())), (body, ticket)))
                        }
                        None => {
                            if let Some(ticket) = ticket {
                                ticket.body_done();
                            }
                            None
                        }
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

/// PERF-06: the largest upstream body the proxy buffers in memory.
pub const MAX_BUFFERED_BODY: usize = 64 * 1024 * 1024;

/// Send an HTTP request with header-case preservation.
///
/// Uses a two-tier strategy:
/// 1. Primary: raw HTTP/1.1 write with the exact original header casing and
///    order (from `OriginalHeaderCases` captured per request in server.rs),
///    with hyper parsing the response. Connections are kept alive and reused
///    (PERF-05), keyed by scheme, host, port and upstream proxy.
/// 2. Fallback: hyper-util Client with `title_case_headers(true)` when raw write
///    isn't feasible (e.g., missing original cases).
///
/// The caller is expected to include `Host` in the supplied `headers` at the
/// correct position, and to bound the call with its own timeout (FIX-31).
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
        proxy_url.map(super::http_client::mask_url),
    );

    let body = Bytes::from(body);
    if let Some(original_cases) = original_cases
        .as_ref()
        .filter(|cases| !cases.cases.is_empty())
    {
        // Primary path: use raw write + hyper handshake for exact header casing
        match send_raw_request(&uri, &method, &headers, original_cases, &body, proxy_url).await {
            Ok(resp) => return Ok(resp),
            Err(RawSendError {
                error,
                request_written: true,
            }) => {
                // The upstream already has the request: re-sending it on the
                // fallback path would run (and bill) a POST twice.
                return Err(error);
            }
            Err(RawSendError { error, .. }) => {
                if proxy_url.is_some() {
                    // Don't bypass configured proxy with direct connect fallback
                    return Err(error);
                }
                log::warn!("[HyperClient] Raw write failed, falling back to hyper-util: {error}");
                // Fall through to hyper-util Client
            }
        }
    }

    // Fallback: hyper-util Client (title-case headers, no proxy support)
    let mut req = http::Request::builder()
        .method(method)
        .uri(&uri)
        .body(http_body_util::Full::new(body))
        .map_err(|e| ProxyError::ForwardFailed(format!("Failed to build request: {e}")))?;

    *req.headers_mut() = headers;
    *req.extensions_mut() = original_extensions;

    let client = global_hyper_client();
    let resp = client
        .request(req)
        .await
        .map_err(|e| ProxyError::ForwardFailed(crate::tr!("proxy.upstreamRequestFailed", e)))?;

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

/// Error from the raw-write path, recording whether the request bytes had
/// already been written (then it must not be replayed elsewhere).
struct RawSendError {
    error: ProxyError,
    request_written: bool,
}

impl From<ProxyError> for RawSendError {
    fn from(error: ProxyError) -> Self {
        Self {
            error,
            request_written: false,
        }
    }
}

// ─── PERF-05: reusable raw connections ──────────────────────────────

/// Idle raw connections kept per upstream.
const MAX_IDLE_PER_UPSTREAM: usize = 8;
/// Idle raw connections older than this are not reused.
const RAW_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

trait RawIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> RawIo for T {}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PoolKey {
    scheme: String,
    host: String,
    port: u16,
    proxy: Option<String>,
}

/// State shared between a pooled connection's handle and its IO wrapper.
#[derive(Default)]
struct RawShared {
    /// The raw request to write in place of hyper's next request encoding.
    outbox: std::sync::Mutex<Option<[Bytes; 2]>>,
    /// Whether any byte of the current request reached the socket.
    wrote_any: std::sync::atomic::AtomicBool,
}

struct RawConn {
    sender: hyper::client::conn::http1::SendRequest<http_body_util::Full<Bytes>>,
    shared: std::sync::Arc<RawShared>,
    idle_since: std::time::Instant,
}

/// Connections of one upstream.
#[derive(Default)]
struct KeyPool {
    idle: Vec<RawConn>,
    /// PERF-05: connections whose response body has been read to the end and
    /// that are about to become idle (their check-in task has not run yet).
    returning: usize,
}

type PoolMap = std::collections::HashMap<PoolKey, KeyPool>;
type RawPool = std::sync::Mutex<PoolMap>;

fn raw_pool() -> &'static RawPool {
    static POOL: OnceLock<RawPool> = OnceLock::new();
    POOL.get_or_init(Default::default)
}

fn lock_pool() -> std::sync::MutexGuard<'static, PoolMap> {
    raw_pool().lock().unwrap_or_else(|p| p.into_inner())
}

/// Woken whenever a returning connection has been checked in (or dropped).
fn returned() -> &'static tokio::sync::Notify {
    static RETURNED: OnceLock<tokio::sync::Notify> = OnceLock::new();
    RETURNED.get_or_init(tokio::sync::Notify::new)
}

/// PERF-05: how long a request waits for a connection whose response was
/// just read before opening a new one. The check-in normally takes one
/// scheduler turn; the bound only matters if it never comes.
const RETURN_WAIT: std::time::Duration = std::time::Duration::from_millis(50);

const TICKET_IN_FLIGHT: u8 = 0;
const TICKET_BODY_DONE: u8 = 1;
const TICKET_SETTLED: u8 = 2;

/// PERF-05: carried in a pooled response's extensions. When the body has
/// been read to the end the connection counts as "returning", so the next
/// request to the same upstream waits for it instead of opening another.
#[derive(Clone)]
struct ReturnTicket(std::sync::Arc<(PoolKey, std::sync::atomic::AtomicU8)>);

impl ReturnTicket {
    fn new(key: PoolKey) -> Self {
        Self(std::sync::Arc::new((
            key,
            std::sync::atomic::AtomicU8::new(TICKET_IN_FLIGHT),
        )))
    }

    /// The response body ended: the connection is on its way back.
    fn body_done(&self) {
        use std::sync::atomic::Ordering;
        let mut pool = lock_pool();
        if self
            .0
             .1
            .compare_exchange(
                TICKET_IN_FLIGHT,
                TICKET_BODY_DONE,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            pool.entry(self.0 .0.clone()).or_default().returning += 1;
        }
    }

    /// The check-in finished (with `pool` locked): no longer returning.
    fn settle(&self, pool: &mut PoolMap) {
        use std::sync::atomic::Ordering;
        if self.0 .1.swap(TICKET_SETTLED, Ordering::AcqRel) == TICKET_BODY_DONE {
            if let Some(entry) = pool.get_mut(&self.0 .0) {
                entry.returning = entry.returning.saturating_sub(1);
            }
        }
    }
}

/// Wait (bounded) for a connection to `key` that is being returned; `false`
/// when none is on its way back or it did not arrive in time.
async fn wait_for_returning(key: &PoolKey) -> bool {
    let notified = returned().notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    if lock_pool().get(key).map_or(0, |k| k.returning) == 0 {
        return false;
    }
    tokio::time::timeout(RETURN_WAIT, notified).await.is_ok()
}

/// An idle, still-open connection for `key`, if any.
fn checkout(key: &PoolKey) -> Option<RawConn> {
    let mut pool = lock_pool();
    let idle = &mut pool.get_mut(key)?.idle;
    while let Some(conn) = idle.pop() {
        if conn.idle_since.elapsed() < RAW_IDLE_TIMEOUT
            && !conn.sender.is_closed()
            && conn.sender.is_ready()
        {
            return Some(conn);
        }
    }
    None
}

/// Return `conn` to the pool once its current response has been read to the
/// end (hyper signals readiness only then); a connection whose response is
/// dropped half-way, or that the server closes, is discarded.
fn checkin_when_idle(key: PoolKey, mut conn: RawConn, ticket: ReturnTicket) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        ticket.settle(&mut lock_pool());
        return;
    };
    handle.spawn(async move {
        let ready = conn.sender.ready().await.is_ok();
        {
            let mut pool = lock_pool();
            ticket.settle(&mut pool);
            let entry = pool.entry(key).or_default();
            if ready && entry.idle.len() < MAX_IDLE_PER_UPSTREAM {
                conn.idle_since = std::time::Instant::now();
                entry.idle.push(conn);
            }
        }
        returned().notify_waiters();
    });
}

/// Attach the connection's return ticket to `resp` and check the
/// connection in once it is idle again.
fn track_return(
    key: PoolKey,
    conn: RawConn,
    mut resp: hyper::Response<hyper::body::Incoming>,
) -> ProxyResponse {
    let ticket = ReturnTicket::new(key.clone());
    resp.extensions_mut().insert(ticket.clone());
    checkin_when_idle(key, conn, ticket);
    ProxyResponse::Hyper(resp)
}

#[cfg(test)]
pub(crate) fn idle_raw_connections_to(port: u16) -> usize {
    lock_pool()
        .iter()
        .filter(|(key, _)| key.port == port)
        .map(|(_, pool)| pool.idle.len())
        .sum()
}

impl RawConn {
    /// Write `head` + `body` on this connection and read the response.
    async fn send(
        &mut self,
        method: &http::Method,
        head: Bytes,
        body: Bytes,
    ) -> Result<hyper::Response<hyper::body::Incoming>, RawSendError> {
        use std::sync::atomic::Ordering;
        self.shared.wrote_any.store(false, Ordering::SeqCst);
        *self.shared.outbox.lock().unwrap_or_else(|p| p.into_inner()) = Some([head, body]);

        // hyper encodes this placeholder request; `RawRequestIo` writes the
        // raw request in its place and hyper parses the reply.
        let placeholder = http::Request::builder()
            .method(method.clone())
            .uri("/")
            .body(http_body_util::Full::new(Bytes::new()))
            .map_err(|e| ProxyError::ForwardFailed(format!("Build dummy request: {e}")))?;
        let result = self.sender.send_request(placeholder).await;
        // Never leave a request queued for a later exchange.
        self.shared
            .outbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        result.map_err(|e| RawSendError {
            error: ProxyError::ForwardFailed(format!("Response parse failed: {e}")),
            request_written: self.shared.wrote_any.load(Ordering::SeqCst),
        })
    }
}

/// Open a raw connection to `key` (directly or through an HTTP CONNECT proxy,
/// TLS-wrapped for https) and start hyper's response parser on it.
async fn connect_raw(key: &PoolKey) -> Result<RawConn, ProxyError> {
    let stream = if let Some(proxy) = key.proxy.as_deref() {
        connect_via_proxy(proxy, &key.host, key.port).await?
    } else {
        ProxyStream::Tcp(
            tokio::net::TcpStream::connect((key.host.as_str(), key.port))
                .await
                .map_err(|e| ProxyError::ForwardFailed(format!("TCP connect failed: {e}")))?,
        )
    };

    let io: Box<dyn RawIo> = if key.scheme == "https" {
        let server_name = rustls::pki_types::ServerName::try_from(key.host.clone())
            .map_err(|e| ProxyError::ForwardFailed(format!("Invalid server name: {e}")))?;
        let tls_stream = global_tls_connector()
            .connect(server_name, stream)
            .await
            .map_err(|e| ProxyError::ForwardFailed(format!("TLS handshake failed: {e}")))?;
        Box::new(tls_stream)
    } else {
        Box::new(stream)
    };

    let shared = std::sync::Arc::new(RawShared::default());
    let io = hyper_util::rt::TokioIo::new(RawRequestIo::new(io, shared.clone()));
    let (sender, conn) = hyper::client::conn::http1::Builder::new()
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

    Ok(RawConn {
        sender,
        shared,
        idle_since: std::time::Instant::now(),
    })
}

/// Send request via raw TCP/TLS with exact original header casing, reusing an
/// idle connection to the same upstream when one is available.
async fn send_raw_request(
    uri: &http::Uri,
    method: &http::Method,
    headers: &http::HeaderMap,
    original_cases: &OriginalHeaderCases,
    body: &Bytes,
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, RawSendError> {
    let scheme = uri.scheme_str().unwrap_or("https");
    let host = uri
        .host()
        .ok_or_else(|| ProxyError::ForwardFailed("URI has no host".into()))?;
    let port = uri
        .port_u16()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    let path_and_query = uri.path_and_query().map(|pq| pq.as_str()).unwrap_or("/");
    let key = PoolKey {
        scheme: scheme.to_string(),
        host: host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string(),
        port,
        proxy: proxy_url.map(str::to_string),
    };

    // Build raw HTTP request head; the body is written as-is (no copy).
    let head = Bytes::from(build_raw_head(
        method,
        path_and_query,
        headers,
        original_cases,
        body.len(),
    ));

    // A reused connection the server has meanwhile closed fails before any
    // byte is written; then the next idle one (or a fresh one) is tried.
    // PERF-05: when none is idle but one is being returned (its response
    // was just read), wait for it briefly instead of opening a second one.
    for _ in 0..3 {
        while let Some(mut conn) = checkout(&key) {
            match conn.send(method, head.clone(), body.clone()).await {
                Ok(resp) => return Ok(track_return(key, conn, resp)),
                Err(e) if e.request_written => return Err(e),
                Err(e) => log::debug!("[HyperClient] stale pooled connection: {}", e.error),
            }
        }
        if !wait_for_returning(&key).await {
            break;
        }
    }

    let mut conn = connect_raw(&key).await?;
    let resp = conn.send(method, head, body.clone()).await?;
    Ok(track_return(key, conn, resp))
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
    let authority = if target_host.contains(':') {
        format!("[{target_host}]:{target_port}")
    } else {
        format!("{target_host}:{target_port}")
    };
    let mut connect_req = format!(
        "CONNECT {authority} HTTP/1.1\r\n\
         Host: {authority}\r\n"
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
    if !status_line.contains(" 200 ") && !status_line.trim_end().ends_with(" 200") {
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
        let read = reader
            .read_line(&mut line)
            .await
            .map_err(|e| ProxyError::ForwardFailed(format!("CONNECT header read: {e}")))?;
        if read == 0 {
            return Err(ProxyError::ForwardFailed(
                "Proxy closed the connection during CONNECT".into(),
            ));
        }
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

/// Build the raw HTTP/1.1 request head (request line + headers + blank line)
/// with original header casing and order. The body is written separately.
fn build_raw_head(
    method: &http::Method,
    path_and_query: &str,
    headers: &http::HeaderMap,
    original_cases: &OriginalHeaderCases,
    body_len: usize,
) -> Vec<u8> {
    let mut raw = Vec::with_capacity(4096);

    fn push_header(raw: &mut Vec<u8>, name: &[u8], value: &http::HeaderValue) {
        raw.extend_from_slice(name);
        raw.extend_from_slice(b": ");
        raw.extend_from_slice(value.as_bytes());
        raw.extend_from_slice(b"\r\n");
    }

    // Request line
    raw.extend_from_slice(method.as_str().as_bytes());
    raw.extend_from_slice(b" ");
    raw.extend_from_slice(path_and_query.as_bytes());
    raw.extend_from_slice(b" HTTP/1.1\r\n");

    // Headers with original casing, emitted in original wire order.
    //
    // 1. Walk `original_cases.cases` in order — this preserves the exact
    //    header sequence the client sent.  For each entry, emit the stored
    //    original-casing name plus the current value from `headers` (the
    //    proxy may have rewritten the value, e.g. Authorization). Repeated
    //    headers step through `get_all()` in order with a per-name cursor.
    // 2. QA-10: values beyond the client's own occurrences (the proxy added
    //    more of a header the client sent) are appended with the original
    //    casing instead of being dropped.
    // 3. Headers the client did not send (added by the proxy) are appended
    //    in lowercase.
    let mut value_cursor: std::collections::HashMap<&str, (usize, &[u8])> =
        std::collections::HashMap::with_capacity(original_cases.cases.len());

    for (lower_name, orig_name_bytes) in &original_cases.cases {
        let Ok(header_name) = http::header::HeaderName::from_bytes(lower_name.as_bytes()) else {
            continue;
        };
        let (cursor, _) = value_cursor
            .entry(lower_name.as_str())
            .or_insert((0, orig_name_bytes.as_slice()));
        if let Some(value) = headers.get_all(&header_name).iter().nth(*cursor) {
            push_header(&mut raw, orig_name_bytes, value);
            *cursor += 1;
        }
    }

    for name in headers.keys() {
        match value_cursor.get(name.as_str()) {
            Some(&(cursor, orig_name)) => {
                for value in headers.get_all(name).iter().skip(cursor) {
                    push_header(&mut raw, orig_name, value);
                }
            }
            None => {
                for value in headers.get_all(name) {
                    push_header(&mut raw, name.as_str().as_bytes(), value);
                }
            }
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

/// IO wrapper that hands hyper's connection the upstream's responses while
/// writing our raw request bytes in place of hyper's own request encoding.
///
/// For each exchange, [`RawConn::send`] puts the raw request in the shared
/// outbox and asks hyper to send a placeholder request. When hyper writes
/// the placeholder's encoding, the raw request is written instead (and the
/// placeholder bytes are discarded), so the upstream only ever sees the raw
/// request and hyper has a request in flight before any response can arrive.
struct RawRequestIo<S> {
    inner: S,
    shared: std::sync::Arc<RawShared>,
    /// Raw request being written: parts and the position within them.
    current: Option<([Bytes; 2], usize, usize)>,
}

impl<S> RawRequestIo<S> {
    fn new(inner: S, shared: std::sync::Arc<RawShared>) -> Self {
        Self {
            inner,
            shared,
            current: None,
        }
    }
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for RawRequestIo<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for RawRequestIo<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        use std::task::Poll;
        let this = self.get_mut();
        if this.current.is_none() {
            let pending = this
                .shared
                .outbox
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            match pending {
                Some(parts) => this.current = Some((parts, 0, 0)),
                // Rest of the placeholder encoding: discard it.
                None => return Poll::Ready(Ok(buf.len())),
            }
        }
        if let Some((parts, index, offset)) = this.current.as_mut() {
            while *index < parts.len() {
                let part = &parts[*index];
                if *offset >= part.len() {
                    *index += 1;
                    *offset = 0;
                    continue;
                }
                match std::pin::Pin::new(&mut this.inner).poll_write(cx, &part[*offset..]) {
                    Poll::Ready(Ok(0)) => {
                        return Poll::Ready(Err(std::io::ErrorKind::WriteZero.into()))
                    }
                    Poll::Ready(Ok(n)) => {
                        this.shared
                            .wrote_any
                            .store(true, std::sync::atomic::Ordering::SeqCst);
                        *offset += n;
                    }
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => return Poll::Pending,
                }
            }
        }
        this.current = None;
        // The placeholder chunk counts as written.
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_flush(cx)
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
    fn json_content_type_detection_accepts_json_suffixes() {
        assert!(buffered_with_content_type(Some("application/json; charset=utf-8")).is_json());
        assert!(buffered_with_content_type(Some("application/problem+json")).is_json());
        assert!(!buffered_with_content_type(Some("text/event-stream")).is_json());
        assert!(!buffered_with_content_type(None).is_json());
    }

    fn cases(names: &[&str]) -> OriginalHeaderCases {
        OriginalHeaderCases {
            cases: names
                .iter()
                .map(|n| (n.to_ascii_lowercase(), n.as_bytes().to_vec()))
                .collect(),
        }
    }

    fn header_map(pairs: &[(&str, &str)]) -> http::HeaderMap {
        let mut headers = http::HeaderMap::new();
        for (k, v) in pairs {
            headers.append(
                http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                http::HeaderValue::from_str(v).unwrap(),
            );
        }
        headers
    }

    // QA-10: extra values of a header the client sent once used to be dropped.
    #[test]
    fn raw_head_keeps_every_value_of_a_repeated_header() {
        let headers = header_map(&[
            ("host", "up"),
            ("x-dup", "one"),
            ("x-dup", "two"),
            ("x-dup", "three"),
            ("x-added", "a"),
        ]);
        let head = build_raw_head(
            &http::Method::POST,
            "/v1/messages",
            &headers,
            &cases(&["Host", "X-Dup"]),
            2,
        );
        let text = String::from_utf8(head).unwrap();
        assert_eq!(
            text,
            "POST /v1/messages HTTP/1.1\r\nHost: up\r\nX-Dup: one\r\nX-Dup: two\r\nX-Dup: three\r\n\
             x-added: a\r\nContent-Length: 2\r\n\r\n"
        );
    }

    #[test]
    fn raw_head_skips_headers_the_proxy_removed_and_keeps_client_order() {
        let headers = header_map(&[("b-second", "2"), ("a-first", "1")]);
        let head = build_raw_head(
            &http::Method::GET,
            "/",
            &headers,
            &cases(&["A-First", "Removed", "B-Second"]),
            0,
        );
        let text = String::from_utf8(head).unwrap();
        assert_eq!(
            text,
            "GET / HTTP/1.1\r\nA-First: 1\r\nB-Second: 2\r\nContent-Length: 0\r\n\r\n"
        );
    }

    async fn wait_for_idle_connection(port: u16) {
        for _ in 0..200 {
            if idle_raw_connections_to(port) >= 1 {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    // PERF-05: sequential requests to one upstream reuse one connection, and
    // every request keeps the client's header order and casing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sequential_raw_requests_reuse_one_connection() {
        use crate::proxy::test_upstream::{RawReply, RawUpstream};
        let upstream = RawUpstream::spawn(RawReply::Json).await;
        let headers = header_map(&[
            ("host", &upstream.addr.to_string()),
            ("anthropic-version", "2023-06-01"),
            ("x-api-key", "k"),
            ("content-type", "application/json"),
        ]);
        let mut extensions = http::Extensions::new();
        extensions.insert(cases(&[
            "Host",
            "Anthropic-Version",
            "X-Api-Key",
            "content-type",
        ]));
        for i in 0..10 {
            let uri: http::Uri = format!("{}/v1/messages", upstream.base_url())
                .parse()
                .unwrap();
            let resp = send_request(
                uri,
                http::Method::POST,
                headers.clone(),
                extensions.clone(),
                format!("{{\"n\":{i}}}").into_bytes(),
                None,
            )
            .await
            .expect("request");
            assert_eq!(resp.status(), http::StatusCode::OK);
            assert!(!resp.bytes().await.unwrap().is_empty());
            // The connection returns to the pool once its response is read.
            wait_for_idle_connection(upstream.addr.port()).await;
        }
        assert_eq!(upstream.connection_count(), 1, "one keep-alive connection");
        let requests = upstream.requests();
        assert_eq!(requests.len(), 10);
        let expected = format!(
            "POST /v1/messages HTTP/1.1\r\nHost: {}\r\nAnthropic-Version: 2023-06-01\r\nX-Api-Key: k\r\n\
             content-type: application/json\r\nContent-Length: 7\r\n\r\n",
            upstream.addr
        );
        for request in &requests {
            assert_eq!(request.conn, 0);
            assert_eq!(request.head, expected);
        }
    }

    // PERF-05: a request sent right after the previous response was read
    // (without waiting for the connection to be checked in) waits for that
    // connection instead of opening a second one.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn back_to_back_requests_reuse_the_returning_connection() {
        use crate::proxy::test_upstream::{RawReply, RawUpstream};
        let upstream = RawUpstream::spawn(RawReply::Json).await;
        let headers = header_map(&[
            ("host", &upstream.addr.to_string()),
            ("x-api-key", "k"),
            ("content-type", "application/json"),
        ]);
        let mut extensions = http::Extensions::new();
        extensions.insert(cases(&["Host", "X-Api-Key", "content-type"]));
        for i in 0..20 {
            let uri: http::Uri = format!("{}/v1/messages", upstream.base_url())
                .parse()
                .unwrap();
            let resp = send_request(
                uri,
                http::Method::POST,
                headers.clone(),
                extensions.clone(),
                format!("{{\"n\":{i}}}").into_bytes(),
                None,
            )
            .await
            .expect("request");
            assert!(!resp.bytes().await.unwrap().is_empty());
        }
        assert_eq!(upstream.requests().len(), 20);
        assert_eq!(
            upstream.connection_count(),
            1,
            "back-to-back requests share one keep-alive connection"
        );
    }

    #[tokio::test]
    async fn oversized_bodies_are_refused_not_buffered() {
        let body = Bytes::from(vec![b'x'; 2048]);
        let resp = ProxyResponse::streamed(
            http::StatusCode::OK,
            http::HeaderMap::new(),
            futures::stream::iter(vec![Ok(body.clone()), Ok(body)]),
        );
        let err = resp.bytes_limited(3000).await.unwrap_err();
        assert!(matches!(err, ProxyError::ForwardFailed(_)), "{err:?}");

        let mut headers = http::HeaderMap::new();
        headers.insert(
            http::header::CONTENT_LENGTH,
            "999999999999".parse().unwrap(),
        );
        let resp = ProxyResponse::buffered(http::StatusCode::OK, headers, Bytes::new());
        assert!(resp.bytes().await.is_err(), "declared length over the cap");

        let ok = ProxyResponse::streamed(
            http::StatusCode::OK,
            http::HeaderMap::new(),
            futures::stream::iter(vec![
                Ok(Bytes::from_static(b"ab")),
                Ok(Bytes::from_static(b"cd")),
            ]),
        );
        assert_eq!(
            ok.bytes_limited(4).await.unwrap(),
            Bytes::from_static(b"abcd")
        );
    }

    #[tokio::test]
    async fn connect_proxy_errors_are_reported() {
        // A "proxy" that refuses the tunnel.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            for status in ["407 Proxy Authentication Required", "403 Forbidden"] {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf).await;
                let _ = s
                    .write_all(format!("HTTP/1.1 {status}\r\n\r\n").as_bytes())
                    .await;
            }
        });
        let proxy = format!("http://user:pw@{addr}");
        let err = connect_via_proxy(&proxy, "example.invalid", 443)
            .await
            .err()
            .expect("407");
        assert!(matches!(err, ProxyError::AuthError(_)), "{err:?}");
        let err = connect_via_proxy(&proxy, "example.invalid", 443)
            .await
            .err()
            .expect("403");
        assert!(matches!(err, ProxyError::ForwardFailed(_)), "{err:?}");
        let err = connect_via_proxy("not a url", "h", 1)
            .await
            .err()
            .expect("bad url");
        assert!(matches!(err, ProxyError::ForwardFailed(_)));
    }
}
