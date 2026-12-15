//! Hyper-based HTTP client for proxy forwarding
//!
//! Uses raw TCP/TLS writes to preserve exact original header name casing.
//! Supports HTTP CONNECT tunneling through upstream proxies.
//! Falls back to hyper-util Client (title-case headers) only when the raw path fails
//! before any request bytes were written (never after, to avoid duplicate requests).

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
        http.set_connect_timeout(Some(CONNECT_TIMEOUT));
        // Same roots (webpki + native) as the raw TLS path, so a CA installed in
        // the OS store (e.g. a TLS-inspecting corporate proxy) is trusted here too.
        let connector = HttpsConnectorBuilder::new()
            .with_tls_config(shared_tls_client_config())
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

    /// Best-effort read of at most `max_bytes` of the body, giving up after `timeout`.
    ///
    /// Used for upstream error bodies: a trickling or never-ending body must not block
    /// failover, and a huge error page must not be buffered whole. Whatever arrived
    /// before the cap, the timeout or a read error is returned (truncated to the cap).
    pub async fn bytes_bounded(self, max_bytes: usize, timeout: std::time::Duration) -> Bytes {
        if let Self::Buffered { body, .. } = self {
            return body.slice(..body.len().min(max_bytes));
        }

        let mut body = bytes::BytesMut::new();
        let mut stream = Box::pin(self.bytes_stream());
        let read = async {
            while body.len() < max_bytes {
                match stream.next().await {
                    Some(Ok(chunk)) => body.extend_from_slice(&chunk),
                    Some(Err(e)) => {
                        log::debug!("[HyperClient] error body read stopped early: {e}");
                        break;
                    }
                    None => break,
                }
            }
        };
        if tokio::time::timeout(timeout, read).await.is_err() {
            log::debug!(
                "[HyperClient] error body read timed out after {}s; using {} bytes",
                timeout.as_secs(),
                body.len()
            );
        }
        body.truncate(max_bytes);
        body.freeze()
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

/// Upper bound for establishing a connection on the raw transport: TCP dial (direct or
/// to the upstream proxy), the proxy CONNECT exchange and the TLS handshake. Matches the
/// reqwest client's `connect_timeout` so both transports fail over equally fast.
pub(crate) const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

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
/// `head_timeout` bounds the wait for the response head (status + headers) across
/// both tiers: the fallback only gets whatever time the raw attempt left over.
/// Connection setup is additionally capped by [`CONNECT_TIMEOUT`].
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
    head_timeout: std::time::Duration,
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, ProxyError> {
    send_request_with_connect_timeout(
        uri,
        method,
        headers,
        original_extensions,
        body,
        head_timeout,
        CONNECT_TIMEOUT,
        proxy_url,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn send_request_with_connect_timeout(
    uri: http::Uri,
    method: http::Method,
    headers: http::HeaderMap,
    original_extensions: http::Extensions,
    body: Vec<u8>,
    head_timeout: std::time::Duration,
    connect_timeout: std::time::Duration,
    proxy_url: Option<&str>,
) -> Result<ProxyResponse, ProxyError> {
    let head_deadline = tokio::time::Instant::now() + head_timeout;
    let head_timeout_error = || {
        ProxyError::Timeout(format!(
            "请求超时: {}s（上游未返回响应头）",
            head_timeout.as_secs()
        ))
    };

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
        let result = tokio::time::timeout_at(
            head_deadline,
            send_raw_request(
                &uri,
                &method,
                &headers,
                original_cases,
                &body,
                proxy_url,
                connect_timeout,
            ),
        )
        .await
        .map_err(|_| head_timeout_error())?;

        match result {
            Ok(resp) => return Ok(resp),
            Err(RawSendError::AfterWrite(e)) => {
                // The request may already have reached the upstream (and been
                // billed): never re-send it. The forwarder's retry/failover
                // loop decides what happens next.
                return Err(e);
            }
            Err(RawSendError::BeforeWrite(e)) => {
                if proxy_url.is_some() {
                    // Don't bypass configured proxy with direct connect fallback
                    return Err(e);
                }
                if matches!(e, ProxyError::Timeout(_)) {
                    // A connect/TLS timeout would only repeat on the fallback client.
                    return Err(e);
                }
                log::warn!(
                    "[HyperClient] Raw connect failed before sending, falling back to hyper-util: {e}"
                );
                // Fall through to hyper-util Client (bounded by the same deadline)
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
    let resp = tokio::time::timeout_at(head_deadline, client.request(req))
        .await
        .map_err(|_| head_timeout_error())?
        .map_err(|e| ProxyError::ForwardFailed(format!("上游请求失败: {e}")))?;

    Ok(ProxyResponse::Hyper(resp))
}

/// Run one connection-setup step (TCP dial, CONNECT exchange, TLS handshake) under the
/// connect timeout, mapping expiry to a retryable [`ProxyError::Timeout`].
async fn with_connect_timeout<T>(
    connect_timeout: std::time::Duration,
    what: &str,
    fut: impl std::future::Future<Output = Result<T, ProxyError>>,
) -> Result<T, ProxyError> {
    tokio::time::timeout(connect_timeout, fut)
        .await
        .map_err(|_| {
            ProxyError::Timeout(format!(
                "{what} timed out after {}s",
                connect_timeout.as_secs_f32()
            ))
        })?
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

/// Error from [`send_raw_request`], tagged by whether any request bytes may
/// have been sent. Only [`RawSendError::BeforeWrite`] may be retried on the
/// fallback client: anything later could duplicate a billable request.
#[derive(Debug)]
enum RawSendError {
    BeforeWrite(ProxyError),
    AfterWrite(ProxyError),
}

impl RawSendError {
    /// Classify a hyper send error: a canceled request was never written
    /// (hyper had not started encoding it); anything else may have been.
    fn from_send(e: hyper::Error) -> Self {
        let err = ProxyError::ForwardFailed(format!("Response parse failed: {e}"));
        if e.is_canceled() {
            Self::BeforeWrite(err)
        } else {
            Self::AfterWrite(err)
        }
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
    connect_timeout: std::time::Duration,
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
    let key = RawPoolKey {
        scheme: scheme.to_string(),
        host: host.to_string(),
        port,
        proxy: proxy_url.map(str::to_string),
    };

    // Reuse an idle keep-alive connection when one is available. When it turns
    // out dead (the server timed the idle connection out) before the request was
    // completely written, the upstream cannot have received the request, so it is
    // retried once on a fresh raw connection. Once every byte was written the
    // failure is AfterWrite and nothing is re-sent; the short idle timeout keeps
    // that window small.
    if let Some(mut conn) = raw_pool_checkout(&key) {
        match conn.send(raw.clone(), method.clone()).await {
            Ok(resp) => {
                raw_pool_checkin(key, conn);
                return Ok(ProxyResponse::Hyper(resp));
            }
            // Never (fully) written: the pooled connection was closed under us.
            Err(e) if e.is_canceled() || !conn.request_fully_written() => {
                log::debug!("[HyperClient] pooled connection was closed, reconnecting: {e}");
            }
            // May have reached the upstream: AfterWrite, no re-send anywhere.
            Err(e) => return Err(RawSendError::from_send(e)),
        }
    }

    // Establish TCP connection — either direct or through HTTP CONNECT proxy.
    // The whole setup (dial, CONNECT, TLS) is bounded by the connect timeout.
    let stream = if let Some(proxy) = proxy_url {
        with_connect_timeout(
            connect_timeout,
            "Proxy connect",
            connect_via_proxy(proxy, host, port),
        )
        .await
        .map_err(BeforeWrite)?
    } else {
        ProxyStream::Tcp(
            with_connect_timeout(connect_timeout, "TCP connect", async {
                tokio::net::TcpStream::connect((host, port))
                    .await
                    .map_err(|e| ProxyError::ForwardFailed(format!("TCP connect failed: {e}")))
            })
            .await
            .map_err(BeforeWrite)?,
        )
    };

    let mut conn = if scheme == "https" {
        let tls_connector = global_tls_connector();
        let server_name =
            rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| {
                BeforeWrite(ProxyError::ForwardFailed(format!(
                    "Invalid server name: {e}"
                )))
            })?;
        let tls_stream = with_connect_timeout(connect_timeout, "TLS handshake", async {
            tls_connector
                .connect(server_name, stream)
                .await
                .map_err(|e| ProxyError::ForwardFailed(format!("TLS handshake failed: {e}")))
        })
        .await
        .map_err(BeforeWrite)?;
        RawConn::handshake(tls_stream).await.map_err(BeforeWrite)?
    } else {
        RawConn::handshake(stream).await.map_err(BeforeWrite)?
    };

    // From here on, only a request hyper reports as canceled (never encoded)
    // is BeforeWrite; any other failure may have sent bytes upstream.
    let resp = conn
        .send(raw, method.clone())
        .await
        .map_err(RawSendError::from_send)?;
    raw_pool_checkin(key, conn);
    Ok(ProxyResponse::Hyper(resp))
}

/// Idle keep-alive connections are dropped after this long: below the idle
/// timeout of common servers and load balancers (often 30-60s), so a reused
/// connection is rarely closed under us.
const RAW_POOL_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
/// Idle (ready) connections kept per (scheme, host, port, proxy).
const RAW_POOL_MAX_PER_KEY: usize = 8;
/// Distinct (scheme, host, port, proxy) keys kept in the pool.
const RAW_POOL_MAX_KEYS: usize = 64;

#[cfg(test)]
thread_local! {
    /// A shorter idle timeout for the test running on this thread.
    static RAW_POOL_IDLE_TIMEOUT_OVERRIDE: std::cell::Cell<Option<std::time::Duration>> =
        const { std::cell::Cell::new(None) };
}

fn raw_pool_idle_timeout() -> std::time::Duration {
    #[cfg(test)]
    if let Some(timeout) = RAW_POOL_IDLE_TIMEOUT_OVERRIDE.with(std::cell::Cell::get) {
        return timeout;
    }
    RAW_POOL_IDLE_TIMEOUT
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RawPoolKey {
    scheme: String,
    host: String,
    port: u16,
    proxy: Option<String>,
}

type RawPool = std::sync::Mutex<std::collections::HashMap<RawPoolKey, Vec<RawConn>>>;

fn raw_pool() -> &'static RawPool {
    static POOL: OnceLock<RawPool> = OnceLock::new();
    POOL.get_or_init(Default::default)
}

/// Take an idle connection for `key`. Only connections hyper reports as ready
/// qualify: one whose previous response body is still being read, that was
/// closed (`Connection: close`, an early-dropped body, an error) or that sat
/// idle too long is never handed out.
fn raw_pool_checkout(key: &RawPoolKey) -> Option<RawConn> {
    let idle_timeout = raw_pool_idle_timeout();
    let mut pool = raw_pool().lock().unwrap_or_else(|e| e.into_inner());
    let conns = pool.get_mut(key)?;
    conns.retain(|conn| !conn.sender.is_closed() && conn.last_used.elapsed() < idle_timeout);
    let index = conns.iter().position(|conn| conn.sender.is_ready())?;
    Some(conns.swap_remove(index))
}

/// Hand a connection back after its response head arrived. hyper reports a
/// keep-alive connection ready only once the response body was read to the end,
/// so it is parked then and its idle clock starts there: a stream can outlast
/// the idle timeout. A connection that closes instead is dropped.
fn raw_pool_checkin(key: RawPoolKey, mut conn: RawConn) {
    tokio::spawn(async move {
        if conn.sender.ready().await.is_ok() {
            raw_pool_park(key, conn);
        }
    });
}

/// Park an idle connection for reuse.
fn raw_pool_park(key: RawPoolKey, mut conn: RawConn) {
    if conn.sender.is_closed() {
        return;
    }
    conn.last_used = std::time::Instant::now();
    let idle_timeout = raw_pool_idle_timeout();
    let mut pool = raw_pool().lock().unwrap_or_else(|e| e.into_inner());
    if !pool.contains_key(&key) && pool.len() >= RAW_POOL_MAX_KEYS {
        // Make room: drop keys with nothing usable left, else the stalest key.
        pool.retain(|_, conns| {
            conns
                .retain(|conn| !conn.sender.is_closed() && conn.last_used.elapsed() < idle_timeout);
            !conns.is_empty()
        });
        if pool.len() >= RAW_POOL_MAX_KEYS {
            let stalest = pool
                .iter()
                .min_by_key(|(_, conns)| conns.iter().map(|conn| conn.last_used).max())
                .map(|(key, _)| key.clone());
            if let Some(stalest) = stalest {
                pool.remove(&stalest);
            }
        }
    }
    let conns = pool.entry(key).or_default();
    conns.retain(|conn| !conn.sender.is_closed());
    // Only idle (ready) connections count toward the cap: one still streaming
    // its response body is in use, not spare capacity.
    while conns.iter().filter(|conn| conn.sender.is_ready()).count() >= RAW_POOL_MAX_PER_KEY {
        let oldest_ready = conns
            .iter()
            .enumerate()
            .filter(|(_, conn)| conn.sender.is_ready())
            .min_by_key(|(_, conn)| conn.last_used)
            .map(|(index, _)| index);
        match oldest_ready {
            Some(index) => {
                conns.remove(index);
            }
            None => break,
        }
    }
    conns.push(conn);
}

/// A hyper HTTP/1 client connection whose request bytes are written raw.
///
/// hyper parses responses and handles keep-alive; the bytes it would encode for
/// a request are swapped for the pre-built raw request (see [`RawRequestWriter`]),
/// so the wire keeps the client's exact header case and order on every request.
struct RawConn {
    sender: hyper::client::conn::http1::SendRequest<http_body_util::Full<Bytes>>,
    pending: std::sync::Arc<std::sync::Mutex<Option<Bytes>>>,
    last_used: std::time::Instant,
}

impl RawConn {
    async fn handshake<S>(stream: S) -> Result<Self, ProxyError>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let pending = std::sync::Arc::new(std::sync::Mutex::new(None));
        let io = hyper_util::rt::TokioIo::new(RawRequestWriter {
            inner: stream,
            pending: pending.clone(),
        });
        let (sender, conn) = hyper::client::conn::http1::Builder::new()
            .preserve_header_case(true)
            .handshake::<_, http_body_util::Full<Bytes>>(io)
            .await
            .map_err(|e| ProxyError::ForwardFailed(format!("Handshake failed: {e}")))?;

        // Spawn the connection driver (writes the raw request, reads responses)
        tokio::spawn(async move {
            if let Err(e) = conn.await {
                log::debug!("[HyperClient] raw conn driver error: {e}");
            }
        });

        Ok(Self {
            sender,
            pending,
            last_used: std::time::Instant::now(),
        })
    }

    /// Send `raw` and wait for the response head. hyper encodes a placeholder
    /// request with the same method (so it parses the response correctly); the
    /// writer replaces those bytes with `raw`.
    async fn send(
        &mut self,
        raw: Bytes,
        method: http::Method,
    ) -> Result<hyper::Response<hyper::body::Incoming>, hyper::Error> {
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(raw);
        let placeholder = http::Request::builder()
            .method(method)
            .uri("/")
            .body(http_body_util::Full::new(Bytes::new()))
            .expect("placeholder request is valid");
        self.sender.send_request(placeholder).await
    }

    /// Whether every byte of the last request reached the socket. The writer
    /// clears the pending request only once it is completely written.
    fn request_fully_written(&self) -> bool {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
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
        tokio_rustls::TlsConnector::from(std::sync::Arc::new(shared_tls_client_config()))
    })
}

/// Root store shared by the raw TLS connector and the hyper-util fallback:
/// Mozilla/webpki roots plus native system certificates.
fn shared_root_store() -> &'static rustls::RootCertStore {
    static ROOTS: OnceLock<rustls::RootCertStore> = OnceLock::new();
    ROOTS.get_or_init(|| {
        let mut root_store = rustls::RootCertStore::empty();
        // Baseline: Mozilla/webpki roots
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        // Native system certs (includes user-installed proxy CAs)
        let native = rustls_native_certs::load_native_certs();
        let (added, _errors) = root_store.add_parsable_certificates(native.certs);
        log::debug!("[HyperClient] TLS root store: webpki + {added} native certs");
        root_store
    })
}

/// Client TLS config built from [`shared_root_store`].
fn shared_tls_client_config() -> rustls::ClientConfig {
    // Explicit ring provider (as hyper-rustls used before) so this never
    // depends on a process-wide default provider having been installed.
    rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("ring supports the default TLS versions")
    .with_root_certificates(shared_root_store().clone())
    .with_no_client_auth()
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

/// Stream wrapper that writes the pending raw request instead of hyper's own
/// request encoding, and passes reads through.
///
/// When hyper writes its placeholder request, the queued raw bytes are written
/// to the socket first and hyper's bytes are discarded, so hyper's connection
/// state machine (response parsing, keep-alive) stays in sync with the wire.
struct RawRequestWriter<S> {
    inner: S,
    pending: std::sync::Arc<std::sync::Mutex<Option<Bytes>>>,
}

impl<S: tokio::io::AsyncWrite + Unpin> RawRequestWriter<S> {
    /// Write out whatever is left of the pending raw request.
    fn poll_drain_pending(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        use bytes::Buf;
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        while let Some(bytes) = pending.as_mut().filter(|bytes| !bytes.is_empty()) {
            match std::pin::Pin::new(&mut self.inner).poll_write(cx, bytes) {
                std::task::Poll::Ready(Ok(0)) => {
                    return std::task::Poll::Ready(Err(std::io::ErrorKind::WriteZero.into()));
                }
                std::task::Poll::Ready(Ok(n)) => bytes.advance(n),
                std::task::Poll::Ready(Err(e)) => return std::task::Poll::Ready(Err(e)),
                std::task::Poll::Pending => return std::task::Poll::Pending,
            }
        }
        *pending = None;
        std::task::Poll::Ready(Ok(()))
    }
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for RawRequestWriter<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for RawRequestWriter<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        // Send the raw request first, then pretend hyper's bytes were written.
        match self.get_mut().poll_drain_pending(cx) {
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
        match this.poll_drain_pending(cx) {
            std::task::Poll::Ready(Ok(())) => std::pin::Pin::new(&mut this.inner).poll_flush(cx),
            other => other,
        }
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        // The socket is closed when the connection is dropped.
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

    fn endless_stream_response() -> ProxyResponse {
        ProxyResponse::streamed(
            http::StatusCode::INTERNAL_SERVER_ERROR,
            http::HeaderMap::new(),
            futures::stream::unfold((), |()| async {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                Some((Ok::<Bytes, std::io::Error>(Bytes::from_static(b"x")), ()))
            }),
        )
    }

    #[tokio::test]
    async fn bounded_body_read_gives_up_on_never_ending_body() {
        let started = std::time::Instant::now();
        let body = endless_stream_response()
            .bytes_bounded(1024 * 1024, std::time::Duration::from_millis(200))
            .await;
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(!body.is_empty(), "partial body is kept");
    }

    #[tokio::test]
    async fn bounded_body_read_truncates_at_cap() {
        let big = ProxyResponse::streamed(
            http::StatusCode::INTERNAL_SERVER_ERROR,
            http::HeaderMap::new(),
            futures::stream::repeat_with(|| {
                Ok::<Bytes, std::io::Error>(Bytes::from(vec![b'a'; 4096]))
            }),
        );
        let body = big
            .bytes_bounded(10_000, std::time::Duration::from_secs(5))
            .await;
        assert_eq!(body.len(), 10_000);

        let buffered = ProxyResponse::buffered(
            http::StatusCode::BAD_GATEWAY,
            http::HeaderMap::new(),
            Bytes::from(vec![b'b'; 100]),
        );
        let body = buffered
            .bytes_bounded(10, std::time::Duration::from_secs(5))
            .await;
        assert_eq!(body.len(), 10);
    }

    #[tokio::test]
    async fn raw_tls_handshake_stall_fails_within_connect_timeout() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        // Accepts TCP but never answers the TLS ClientHello.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                held.push(socket);
            }
        });

        let mut extensions = http::Extensions::new();
        extensions.insert(OriginalHeaderCases {
            cases: vec![("host".to_string(), b"Host".to_vec())],
        });
        let started = std::time::Instant::now();
        let result = send_request_with_connect_timeout(
            format!("https://localhost:{}/v1/messages", addr.port())
                .parse()
                .unwrap(),
            http::Method::POST,
            http::HeaderMap::new(),
            extensions,
            Vec::new(),
            std::time::Duration::from_secs(60),
            std::time::Duration::from_millis(300),
            None,
        )
        .await;

        assert!(matches!(result, Err(ProxyError::Timeout(_))));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "connect phase must be bounded by the connect timeout, not the request timeout"
        );
        server.abort();
    }

    #[tokio::test]
    async fn raw_dial_to_blackholed_address_fails_within_connect_timeout() {
        let mut extensions = http::Extensions::new();
        extensions.insert(OriginalHeaderCases {
            cases: vec![("host".to_string(), b"Host".to_vec())],
        });
        let started = std::time::Instant::now();
        // 10.255.255.1 is a non-routable address: the SYN is dropped (or rejected
        // outright by sandboxed networks). Either way it must not wait for 60s.
        let result = send_request_with_connect_timeout(
            "http://10.255.255.1:81/v1/messages".parse().unwrap(),
            http::Method::POST,
            http::HeaderMap::new(),
            extensions,
            Vec::new(),
            std::time::Duration::from_secs(60),
            std::time::Duration::from_millis(500),
            None,
        )
        .await;

        assert!(result.is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// CCS-104: an upstream that receives the request and then drops the
    /// connection must not get the request a second time via the fallback.
    #[tokio::test]
    async fn raw_error_after_write_is_not_resent_via_fallback() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::AsyncReadExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = std::sync::Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        let server = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let counter = counter.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let mut seen = Vec::new();
                    while let Ok(n) = socket.read(&mut buf).await {
                        if n == 0 {
                            break;
                        }
                        seen.extend_from_slice(&buf[..n]);
                        if seen.windows(4).any(|w| w == b"\r\n\r\n") {
                            counter.fetch_add(1, Ordering::SeqCst);
                            break;
                        }
                    }
                    // Close without responding.
                    drop(socket);
                });
            }
        });

        let mut extensions = http::Extensions::new();
        extensions.insert(OriginalHeaderCases {
            cases: vec![("host".to_string(), b"Host".to_vec())],
        });
        let mut headers = http::HeaderMap::new();
        headers.insert(
            http::header::HOST,
            http::HeaderValue::from_str(&addr.to_string()).unwrap(),
        );
        let result = send_request_with_connect_timeout(
            format!("http://{addr}/v1/messages").parse().unwrap(),
            http::Method::POST,
            headers,
            extensions,
            b"{}".to_vec(),
            std::time::Duration::from_secs(10),
            std::time::Duration::from_secs(5),
            None,
        )
        .await;

        assert!(
            matches!(result, Err(ProxyError::ForwardFailed(_))),
            "expected a retryable ForwardFailed"
        );
        // Give a (wrong) fallback attempt time to arrive.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert_eq!(requests.load(Ordering::SeqCst), 1, "request sent once");
        server.abort();
    }

    #[test]
    fn fallback_and_raw_tls_share_webpki_and_native_roots() {
        let roots = shared_root_store();
        assert!(roots.len() >= webpki_roots::TLS_SERVER_ROOTS.len());
        // Both connectors are built from shared_tls_client_config(); building
        // them must not panic and the fallback client must be constructible.
        let _ = global_tls_connector();
        let _ = global_hyper_client();
    }

    #[test]
    fn json_content_type_detection_accepts_json_suffixes() {
        assert!(buffered_with_content_type(Some("application/json; charset=utf-8")).is_json());
        assert!(buffered_with_content_type(Some("application/problem+json")).is_json());
        assert!(!buffered_with_content_type(Some("text/event-stream")).is_json());
        assert!(!buffered_with_content_type(None).is_json());
    }

    // ==================== wire format and CONNECT tunnelling (CCS-086) ====================

    fn cases(names: &[&str]) -> OriginalHeaderCases {
        OriginalHeaderCases {
            cases: names
                .iter()
                .map(|name| (name.to_ascii_lowercase(), name.as_bytes().to_vec()))
                .collect(),
        }
    }

    #[test]
    fn build_raw_request_emits_original_case_and_order_then_added_headers() {
        let mut headers = http::HeaderMap::new();
        headers.insert("x-api-key", "sk-rewritten".parse().unwrap());
        headers.insert("host", "upstream.test".parse().unwrap());
        headers.append("x-multi", "one".parse().unwrap());
        headers.append("x-multi", "two".parse().unwrap());
        headers.insert("x-added", "by-proxy".parse().unwrap());
        let original = cases(&["Host", "X-Multi", "X-Api-Key", "X-Multi", "X-Dropped"]);

        let raw = build_raw_request(
            &http::Method::POST,
            "/v1/messages?beta=true",
            &headers,
            &original,
            b"{\"a\":1}",
        );

        assert_eq!(
            String::from_utf8(raw).unwrap(),
            "POST /v1/messages?beta=true HTTP/1.1\r\n\
             Host: upstream.test\r\n\
             X-Multi: one\r\n\
             X-Api-Key: sk-rewritten\r\n\
             X-Multi: two\r\n\
             x-added: by-proxy\r\n\
             Content-Length: 7\r\n\
             \r\n\
             {\"a\":1}"
        );
    }

    #[test]
    fn build_raw_request_keeps_an_explicit_content_length() {
        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::CONTENT_LENGTH, "2".parse().unwrap());
        let raw = build_raw_request(
            &http::Method::GET,
            "/",
            &headers,
            &cases(&["Content-Length"]),
            b"{}",
        );
        let text = String::from_utf8(raw).unwrap();
        assert_eq!(text, "GET / HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}");
    }

    #[tokio::test]
    async fn connect_via_proxy_tunnels_and_sends_proxy_authorization() {
        use crate::proxy::test_harness::{ConnectReply, MockConnectProxy, MockUpstream, Reply};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let upstream = MockUpstream::always(Reply::json(200, "{}")).await;
        let proxy = MockConnectProxy::start(ConnectReply::Tunnel).await;
        let proxy_url = proxy.url().replace("http://", "http://user:secret@");

        let mut stream = connect_via_proxy(&proxy_url, "127.0.0.1", upstream.addr().port())
            .await
            .expect("tunnel established");
        stream
            .write_all(b"GET /through HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();

        assert!(String::from_utf8_lossy(&response).starts_with("HTTP/1.1 200"));
        assert_eq!(
            upstream.last_request().request_line(),
            "GET /through HTTP/1.1"
        );
        let port = upstream.addr().port();
        assert_eq!(
            proxy.connect_heads(),
            [format!(
                "CONNECT 127.0.0.1:{port} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nProxy-Authorization: Basic dXNlcjpzZWNyZXQ="
            )]
        );
    }

    #[tokio::test]
    async fn connect_via_proxy_without_credentials_sends_no_proxy_authorization() {
        use crate::proxy::test_harness::{ConnectReply, MockConnectProxy};

        let proxy = MockConnectProxy::start(ConnectReply::Reject("502 Bad Gateway")).await;
        let _ = connect_via_proxy(&proxy.url(), "upstream.test", 443).await;
        let heads = proxy.connect_heads();
        assert_eq!(heads.len(), 1);
        assert!(heads[0].starts_with("CONNECT upstream.test:443 HTTP/1.1\r\n"));
        assert!(!heads[0]
            .to_ascii_lowercase()
            .contains("proxy-authorization"));
    }

    #[tokio::test]
    async fn connect_via_proxy_maps_407_to_auth_error() {
        use crate::proxy::test_harness::{ConnectReply, MockConnectProxy};

        let proxy =
            MockConnectProxy::start(ConnectReply::Reject("407 Proxy Authentication Required"))
                .await;
        match connect_via_proxy(&proxy.url(), "upstream.test", 443).await {
            Err(ProxyError::AuthError(message)) => assert!(message.contains("407"), "{message}"),
            Err(other) => panic!("expected AuthError, got {other}"),
            Ok(_) => panic!("a 407 must not establish a tunnel"),
        }
    }

    #[tokio::test]
    async fn connect_via_proxy_maps_other_rejections_to_forward_failed() {
        use crate::proxy::test_harness::{ConnectReply, MockConnectProxy};

        let proxy = MockConnectProxy::start(ConnectReply::Reject("403 Forbidden")).await;
        match connect_via_proxy(&proxy.url(), "upstream.test", 443).await {
            Err(ProxyError::ForwardFailed(message)) => {
                assert!(message.starts_with("Proxy CONNECT rejected"), "{message}");
                assert!(message.contains("403"), "{message}");
            }
            Err(other) => panic!("expected ForwardFailed, got {other}"),
            Ok(_) => panic!("a 403 must not establish a tunnel"),
        }
    }

    // ==================== raw-transport connection reuse (CCS-127) ====================

    #[derive(Clone, Copy)]
    enum KeepAliveReply {
        Ok,
        Close,
        Large,
        /// Answer the first request on a connection, then read the next one in
        /// full and close without answering.
        DropSecond,
        /// Send the head and half the body, then the rest after this pause.
        Slow(std::time::Duration),
    }

    /// HTTP/1.1 server that serves many requests per connection, counts accepted
    /// connections and records every raw request it reads.
    struct KeepAliveServer {
        addr: std::net::SocketAddr,
        accepts: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        requests: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl KeepAliveServer {
        async fn start(reply: KeepAliveReply) -> Self {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};

            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let accepts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let (accepts_c, requests_c) = (accepts.clone(), requests.clone());
            let task = tokio::spawn(async move {
                while let Ok((mut socket, _)) = listener.accept().await {
                    accepts_c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let requests = requests_c.clone();
                    tokio::spawn(async move {
                        let mut buf = Vec::new();
                        let mut served_on_conn = 0usize;
                        loop {
                            // Read one request: head plus Content-Length body.
                            let head_end = loop {
                                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                    break i + 4;
                                }
                                let mut chunk = [0u8; 4096];
                                match socket.read(&mut chunk).await {
                                    Ok(0) | Err(_) => return,
                                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                                }
                            };
                            let head =
                                String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
                            let body_len = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length:"))
                                .map(|v| v.trim().parse::<usize>().unwrap())
                                .unwrap_or(0);
                            while buf.len() < head_end + body_len {
                                let mut chunk = [0u8; 4096];
                                match socket.read(&mut chunk).await {
                                    Ok(0) | Err(_) => return,
                                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                                }
                            }
                            let request: Vec<u8> = buf.drain(..head_end + body_len).collect();
                            requests.lock().unwrap().push(request);
                            served_on_conn += 1;
                            if matches!(reply, KeepAliveReply::DropSecond) && served_on_conn > 1 {
                                return;
                            }

                            let response = match reply {
                                KeepAliveReply::Ok | KeepAliveReply::DropSecond => {
                                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec()
                                }
                                KeepAliveReply::Close => {
                                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                                        .to_vec()
                                }
                                KeepAliveReply::Slow(pause) => {
                                    let head = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\no";
                                    if socket.write_all(head).await.is_err() {
                                        return;
                                    }
                                    tokio::time::sleep(pause).await;
                                    b"k".to_vec()
                                }
                                KeepAliveReply::Large => {
                                    let body = vec![b'x'; 4 * 1024 * 1024];
                                    let mut out = format!(
                                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                                        body.len()
                                    )
                                    .into_bytes();
                                    out.extend_from_slice(&body);
                                    out
                                }
                            };
                            if socket.write_all(&response).await.is_err() {
                                return;
                            }
                            if matches!(reply, KeepAliveReply::Close) {
                                return;
                            }
                        }
                    });
                }
            });
            Self {
                addr,
                accepts,
                requests,
                task,
            }
        }

        fn accepts(&self) -> usize {
            self.accepts.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn requests(&self) -> Vec<Vec<u8>> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Drop for KeepAliveServer {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    async fn send_raw(addr: std::net::SocketAddr) -> hyper::Response<hyper::body::Incoming> {
        match try_send_raw(addr).await.expect("request succeeds") {
            ProxyResponse::Hyper(response) => response,
            _ => panic!("expected the raw transport"),
        }
    }

    async fn try_send_raw(addr: std::net::SocketAddr) -> Result<ProxyResponse, ProxyError> {
        let mut headers = http::HeaderMap::new();
        headers.insert("x-api-key", "secret".parse().unwrap());
        headers.insert("anthropic-version", "2023-06-01".parse().unwrap());
        headers.insert(
            http::header::CONTENT_TYPE,
            "application/json".parse().unwrap(),
        );
        let mut extensions = http::Extensions::new();
        extensions.insert(cases(&["X-Api-Key", "Anthropic-Version", "Content-Type"]));
        send_request(
            format!("http://{addr}/v1/messages").parse().unwrap(),
            http::Method::POST,
            headers,
            extensions,
            br#"{"a":1}"#.to_vec(),
            std::time::Duration::from_secs(10),
            None,
        )
        .await
    }

    async fn read_body(response: hyper::Response<hyper::body::Incoming>) -> Bytes {
        use http_body_util::BodyExt;
        response.into_body().collect().await.unwrap().to_bytes()
    }

    /// Let the connection driver mark a finished connection idle again.
    async fn settle() {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    #[tokio::test]
    async fn raw_transport_reuses_keep_alive_connection_with_identical_wire_bytes() {
        let server = KeepAliveServer::start(KeepAliveReply::Ok).await;

        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");
        settle().await;
        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");

        assert_eq!(
            server.accepts(),
            1,
            "second request must reuse the connection"
        );
        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[0], requests[1],
            "reused connection sends the same bytes"
        );
        let wire = String::from_utf8_lossy(&requests[0]);
        let api_key = wire.find("X-Api-Key: secret").expect("original case kept");
        let version = wire.find("Anthropic-Version: 2023-06-01").unwrap();
        let content_type = wire.find("Content-Type: application/json").unwrap();
        assert!(api_key < version && version < content_type, "{wire}");
    }

    #[tokio::test]
    async fn reused_connection_dropped_after_a_full_write_is_not_resent() {
        let server = KeepAliveServer::start(KeepAliveReply::DropSecond).await;
        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");
        settle().await;

        // The upstream read the whole request before dropping the connection:
        // it may have acted on it, so the request must not be sent again.
        assert!(try_send_raw(server.addr).await.is_err());
        assert_eq!(server.requests().len(), 2);
        assert_eq!(server.accepts(), 1);
    }

    /// Accepts `limit` bytes, then fails every write like a reset socket.
    struct FailingWriter {
        limit: usize,
        written: usize,
    }

    impl tokio::io::AsyncWrite for FailingWriter {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            let room = self.limit - self.written;
            if room == 0 {
                return std::task::Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
            }
            let n = room.min(buf.len());
            self.written += n;
            std::task::Poll::Ready(Ok(n))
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

    #[tokio::test]
    async fn raw_writer_keeps_the_request_pending_until_fully_written() {
        use tokio::io::AsyncWriteExt;

        for (limit, fully_written) in [(0, false), (5, false), (1024, true)] {
            let pending = std::sync::Arc::new(std::sync::Mutex::new(Some(Bytes::from_static(
                b"POST / HTTP/1.1\r\nHost: x\r\n\r\n",
            ))));
            let mut writer = RawRequestWriter {
                inner: FailingWriter { limit, written: 0 },
                pending: pending.clone(),
            };
            let result = writer.write(b"placeholder").await;
            assert_eq!(result.is_ok(), fully_written, "limit {limit}");
            assert_eq!(
                pending.lock().unwrap().is_none(),
                fully_written,
                "limit {limit}"
            );
        }
    }

    #[tokio::test]
    async fn raw_transport_opens_new_connection_after_connection_close() {
        let server = KeepAliveServer::start(KeepAliveReply::Close).await;

        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");
        settle().await;
        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");

        assert_eq!(server.accepts(), 2);
    }

    #[tokio::test]
    async fn raw_transport_does_not_reuse_connection_with_unread_body() {
        use http_body_util::BodyExt;

        let server = KeepAliveServer::start(KeepAliveReply::Large).await;

        let mut body = send_raw(server.addr).await.into_body();
        let first = body.frame().await.unwrap().unwrap();
        assert!(first.data_ref().is_some_and(|data| !data.is_empty()));
        drop(body);
        settle().await;

        let response = send_raw(server.addr).await;
        assert_eq!(read_body(response).await.len(), 4 * 1024 * 1024);
        assert_eq!(
            server.accepts(),
            2,
            "a half-read connection must not be reused"
        );
    }

    /// Shortens the raw pool's idle timeout for the test on this thread.
    struct IdleTimeoutOverride;

    impl IdleTimeoutOverride {
        fn set(timeout: std::time::Duration) -> Self {
            RAW_POOL_IDLE_TIMEOUT_OVERRIDE.with(|cell| cell.set(Some(timeout)));
            Self
        }
    }

    impl Drop for IdleTimeoutOverride {
        fn drop(&mut self) {
            RAW_POOL_IDLE_TIMEOUT_OVERRIDE.with(|cell| cell.set(None));
        }
    }

    /// CCS-227: the idle clock starts when the response body is finished, so a
    /// connection whose stream outlasted the idle timeout is still reused.
    #[tokio::test]
    async fn connection_that_streamed_past_the_idle_timeout_is_reused() {
        let idle_timeout = std::time::Duration::from_millis(500);
        let _timeout = IdleTimeoutOverride::set(idle_timeout);
        let server = KeepAliveServer::start(KeepAliveReply::Slow(idle_timeout * 2)).await;

        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");
        settle().await;
        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");

        assert_eq!(
            server.accepts(),
            1,
            "the connection that finished streaming must be reused"
        );
    }

    #[tokio::test]
    async fn connection_idle_past_the_timeout_after_its_body_is_discarded() {
        let idle_timeout = std::time::Duration::from_millis(300);
        let _timeout = IdleTimeoutOverride::set(idle_timeout);
        let server = KeepAliveServer::start(KeepAliveReply::Slow(idle_timeout / 3)).await;

        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");
        tokio::time::sleep(idle_timeout * 2).await;
        assert_eq!(read_body(send_raw(server.addr).await).await, "ok");

        assert_eq!(
            server.accepts(),
            2,
            "a connection idle past the timeout must not be reused"
        );
    }
}
