//! PERF-05: the pool of raw upstream connections used by the header-case
//! preserving path, and the IO wrapper that writes raw requests on them
//! (REF-20: split out of `hyper_client.rs`).

use super::*;

// ─── PERF-05: reusable raw connections ──────────────────────────────

/// Idle raw connections kept per upstream.
pub(super) const MAX_IDLE_PER_UPSTREAM: usize = 8;
/// Idle raw connections older than this are not reused.
pub(super) const RAW_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

pub(super) trait RawIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> RawIo for T {}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct PoolKey {
    scheme: String,
    host: String,
    port: u16,
    proxy: Option<String>,
}

/// State shared between a pooled connection's handle and its IO wrapper.
#[derive(Default)]
pub(super) struct RawShared {
    /// The raw request to write in place of hyper's next request encoding.
    outbox: std::sync::Mutex<Option<[Bytes; 2]>>,
    /// Whether any byte of the current request reached the socket.
    wrote_any: std::sync::atomic::AtomicBool,
}

pub(super) struct RawConn {
    sender: hyper::client::conn::http1::SendRequest<http_body_util::Full<Bytes>>,
    shared: std::sync::Arc<RawShared>,
    idle_since: std::time::Instant,
}

/// Connections of one upstream.
#[derive(Default)]
pub(super) struct KeyPool {
    idle: Vec<RawConn>,
    /// PERF-05: connections whose response body has been read to the end and
    /// that are about to become idle (their check-in task has not run yet).
    returning: usize,
}

pub(super) type PoolMap = std::collections::HashMap<PoolKey, KeyPool>;
pub(super) type RawPool = std::sync::Mutex<PoolMap>;

pub(super) fn raw_pool() -> &'static RawPool {
    static POOL: OnceLock<RawPool> = OnceLock::new();
    POOL.get_or_init(Default::default)
}

pub(super) fn lock_pool() -> std::sync::MutexGuard<'static, PoolMap> {
    raw_pool().lock().unwrap_or_else(|p| p.into_inner())
}

/// Woken whenever a returning connection has been checked in (or dropped).
pub(super) fn returned() -> &'static tokio::sync::Notify {
    static RETURNED: OnceLock<tokio::sync::Notify> = OnceLock::new();
    RETURNED.get_or_init(tokio::sync::Notify::new)
}

/// PERF-05: how long a request waits for a connection whose response was
/// just read before opening a new one. The check-in normally takes one
/// scheduler turn; the bound only matters if it never comes (its runtime
/// went away). Tests use a generous bound so a loaded machine cannot turn
/// the scheduling delay into a second connection.
#[cfg(not(test))]
pub(super) const RETURN_WAIT: std::time::Duration = std::time::Duration::from_millis(50);
#[cfg(test)]
pub(super) const RETURN_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

pub(super) const TICKET_IN_FLIGHT: u8 = 0;
pub(super) const TICKET_BODY_DONE: u8 = 1;
pub(super) const TICKET_SETTLED: u8 = 2;

/// PERF-05: carried in a pooled response's extensions. When the body has
/// been read to the end the connection counts as "returning", so the next
/// request to the same upstream waits for it instead of opening another.
#[derive(Clone)]
pub(super) struct ReturnTicket(std::sync::Arc<(PoolKey, std::sync::atomic::AtomicU8)>);

impl ReturnTicket {
    fn new(key: PoolKey) -> Self {
        Self(std::sync::Arc::new((
            key,
            std::sync::atomic::AtomicU8::new(TICKET_IN_FLIGHT),
        )))
    }

    /// The response body ended: the connection is on its way back.
    pub(super) fn body_done(&self) {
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
///
/// Check-ins of other upstreams wake this too, so it waits until this key
/// has an idle connection or nothing is returning to it any more, instead of
/// giving up on the first (possibly foreign) wake-up.
pub(super) async fn wait_for_returning(key: &PoolKey) -> bool {
    let deadline = tokio::time::Instant::now() + RETURN_WAIT;
    loop {
        let notified = returned().notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        match lock_pool().get(key) {
            Some(entry) if !entry.idle.is_empty() => return true,
            Some(entry) if entry.returning > 0 => {}
            _ => return false,
        }
        if tokio::time::timeout_at(deadline, notified).await.is_err() {
            return false;
        }
    }
}

/// An idle, still-open connection for `key`, if any.
pub(super) fn checkout(key: &PoolKey) -> Option<RawConn> {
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
pub(super) fn checkin_when_idle(key: PoolKey, mut conn: RawConn, ticket: ReturnTicket) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        ticket.settle(&mut lock_pool());
        return;
    };
    handle.spawn(async move {
        // Settles the ticket even when this task is dropped before it runs
        // to the end (its runtime shut down), so the key is never left
        // "returning" for later requests to wait on.
        let ticket = SettleOnDrop(ticket);
        let ready = conn.sender.ready().await.is_ok();
        {
            let mut pool = lock_pool();
            ticket.0.settle(&mut pool);
            let entry = pool.entry(key).or_default();
            if ready && entry.idle.len() < MAX_IDLE_PER_UPSTREAM {
                conn.idle_since = std::time::Instant::now();
                entry.idle.push(conn);
            }
        }
        returned().notify_waiters();
    });
}

/// Settles its ticket (and wakes waiters) when dropped.
struct SettleOnDrop(ReturnTicket);

impl Drop for SettleOnDrop {
    fn drop(&mut self) {
        self.0.settle(&mut lock_pool());
        returned().notify_waiters();
    }
}

/// Attach the connection's return ticket to `resp` and check the
/// connection in once it is idle again.
pub(super) fn track_return(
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
pub(super) fn idle_raw_connections_to(port: u16) -> usize {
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
pub(super) async fn connect_raw(key: &PoolKey) -> Result<RawConn, ProxyError> {
    let stream = if let Some(proxy) = key.proxy.as_deref() {
        connect_via_proxy(proxy, &key.host, key.port).await?
    } else {
        let tcp = tokio::net::TcpStream::connect((key.host.as_str(), key.port))
            .await
            .map_err(|e| ProxyError::ForwardFailed(format!("TCP connect failed: {e}")))?;
        // The raw request is written as head + body: without NODELAY the
        // body waits for the head's (delayed) ACK, ~40 ms per request.
        if let Err(e) = tcp.set_nodelay(true) {
            log::debug!("[HyperClient] TCP_NODELAY not set: {e}");
        }
        ProxyStream::Tcp(tcp)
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
pub(super) async fn send_raw_request(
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

/// IO wrapper that hands hyper's connection the upstream's responses while
/// writing our raw request bytes in place of hyper's own request encoding.
///
/// For each exchange, [`RawConn::send`] puts the raw request in the shared
/// outbox and asks hyper to send a placeholder request. When hyper writes
/// the placeholder's encoding, the raw request is written instead (and the
/// placeholder bytes are discarded), so the upstream only ever sees the raw
/// request and hyper has a request in flight before any response can arrive.
pub(super) struct RawRequestIo<S> {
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
