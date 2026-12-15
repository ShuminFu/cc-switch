//! Shared mock-upstream harness for proxy tests (CCS-086).
//!
//! [`MockUpstream`] is a raw TCP HTTP/1.1 server on `127.0.0.1:0` that answers each
//! accepted connection with the next scripted [`Reply`] and records the exact request
//! bytes it received (header case and order included). [`MockConnectProxy`] answers
//! `CONNECT` requests with a scripted status and can tunnel to the target.
//!
//! Everything runs offline; servers stop when their handle is dropped.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// What the mock upstream does with one connection after reading the request.
#[derive(Clone, Debug)]
pub(crate) enum Reply {
    /// Write the bytes, then close the connection.
    Raw(Vec<u8>),
    /// Wait, then perform the inner reply.
    After(Duration, Box<Reply>),
    /// Never answer; keep the connection open.
    Hang,
    /// Write the bytes (a head, maybe part of a body), then keep the connection open.
    Stall(Vec<u8>),
    /// Write each chunk after its delay, then close (SSE scripts, slow bodies).
    Chunks(Vec<(Duration, Vec<u8>)>),
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

impl Reply {
    /// A complete JSON response that closes the connection.
    pub(crate) fn json(status: u16, body: &str) -> Self {
        Self::json_with_headers(status, &[], body)
    }

    pub(crate) fn json_with_headers(status: u16, headers: &[(&str, &str)], body: &str) -> Self {
        let mut head = format!(
            "HTTP/1.1 {status} {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
            reason(status),
            body.len()
        );
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        let mut raw = head.into_bytes();
        raw.extend_from_slice(body.as_bytes());
        Self::Raw(raw)
    }

    /// An SSE response whose body is the given events, delimited by connection close.
    pub(crate) fn sse(events: &[&str]) -> Self {
        Self::sse_chunks(
            events
                .iter()
                .map(|event| (Duration::ZERO, (*event).to_string()))
                .collect(),
        )
    }

    /// An SSE head followed by chunks written after their delays.
    pub(crate) fn sse_chunks(chunks: Vec<(Duration, String)>) -> Self {
        let mut script = vec![(Duration::ZERO, sse_head())];
        script.extend(
            chunks
                .into_iter()
                .map(|(delay, chunk)| (delay, chunk.into_bytes())),
        );
        Self::Chunks(script)
    }

    /// Head announcing `declared_len` bytes, `partial` of them, then the connection closes.
    pub(crate) fn close_mid_body(declared_len: usize, partial: &str) -> Self {
        let mut raw = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {declared_len}\r\n\r\n"
        )
        .into_bytes();
        raw.extend_from_slice(partial.as_bytes());
        Self::Raw(raw)
    }

    /// Delay the reply.
    pub(crate) fn after(delay: Duration, reply: Reply) -> Self {
        Self::After(delay, Box::new(reply))
    }
}

fn sse_head() -> Vec<u8> {
    b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\nconnection: close\r\n\r\n".to_vec()
}

/// One request as received on the wire.
#[derive(Clone, Debug)]
pub(crate) struct RecordedRequest {
    /// Request line and header lines exactly as sent, without the blank line.
    pub head: String,
    pub body: Vec<u8>,
}

impl RecordedRequest {
    pub(crate) fn request_line(&self) -> &str {
        self.head.lines().next().unwrap_or_default()
    }

    /// Header lines in wire order with their original case.
    pub(crate) fn header_lines(&self) -> Vec<&str> {
        self.head.lines().skip(1).collect()
    }

    /// Header names in wire order with their original case.
    pub(crate) fn header_names(&self) -> Vec<&str> {
        self.header_lines()
            .into_iter()
            .filter_map(|line| line.split_once(':').map(|(name, _)| name))
            .collect()
    }

    /// First value of a header, matched case-insensitively.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.header_lines().into_iter().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then_some(value.trim())
        })
    }

    pub(crate) fn body_json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).expect("request body is JSON")
    }
}

/// Read one HTTP/1.1 request (head + Content-Length or chunked body).
async fn read_request(socket: &mut TcpStream) -> Option<RecordedRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        let Some(head_end) = find(&buf, b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
        let body_start = head_end + 4;
        let header_value = |name: &str| {
            head.lines().skip(1).find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.trim()
                    .eq_ignore_ascii_case(name)
                    .then(|| value.trim().to_ascii_lowercase())
            })
        };
        let complete = if header_value("transfer-encoding").is_some_and(|v| v.contains("chunked")) {
            buf[body_start..].ends_with(b"0\r\n\r\n")
        } else {
            let len = header_value("content-length")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            buf.len() >= body_start + len
        };
        if complete {
            return Some(RecordedRequest {
                head,
                body: buf[body_start..].to_vec(),
            });
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

async fn perform(mut socket: TcpStream, reply: Reply) {
    let mut reply = reply;
    loop {
        match reply {
            Reply::After(delay, inner) => {
                tokio::time::sleep(delay).await;
                reply = *inner;
            }
            Reply::Raw(bytes) => {
                let _ = socket.write_all(&bytes).await;
                let _ = socket.shutdown().await;
                return;
            }
            Reply::Hang => {
                tokio::time::sleep(Duration::from_secs(600)).await;
                return;
            }
            Reply::Stall(bytes) => {
                let _ = socket.write_all(&bytes).await;
                let _ = socket.flush().await;
                tokio::time::sleep(Duration::from_secs(600)).await;
                return;
            }
            Reply::Chunks(chunks) => {
                for (delay, bytes) in chunks {
                    tokio::time::sleep(delay).await;
                    if socket.write_all(&bytes).await.is_err() {
                        return;
                    }
                    let _ = socket.flush().await;
                }
                let _ = socket.shutdown().await;
                return;
            }
        }
    }
}

/// Scripted mock upstream. Connection `i` gets `script[i]`; the last reply repeats.
pub(crate) struct MockUpstream {
    addr: std::net::SocketAddr,
    hits: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    received: Arc<tokio::sync::Notify>,
    task: JoinHandle<()>,
}

impl MockUpstream {
    pub(crate) async fn start(script: Vec<Reply>) -> Self {
        assert!(!script.is_empty(), "script needs at least one reply");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::new(tokio::sync::Notify::new());
        let task = {
            let hits = hits.clone();
            let requests = requests.clone();
            let received = received.clone();
            tokio::spawn(async move {
                let mut connection = 0usize;
                while let Ok((mut socket, _)) = listener.accept().await {
                    let reply = script[connection.min(script.len() - 1)].clone();
                    connection += 1;
                    let hits = hits.clone();
                    let requests = requests.clone();
                    let received = received.clone();
                    tokio::spawn(async move {
                        let Some(request) = read_request(&mut socket).await else {
                            return;
                        };
                        requests.lock().unwrap().push(request);
                        hits.fetch_add(1, Ordering::SeqCst);
                        received.notify_waiters();
                        perform(socket, reply).await;
                    });
                }
            })
        };
        Self {
            addr,
            hits,
            requests,
            received,
            task,
        }
    }

    /// Every connection gets the same reply.
    pub(crate) async fn always(reply: Reply) -> Self {
        Self::start(vec![reply]).await
    }

    pub(crate) fn addr(&self) -> std::net::SocketAddr {
        self.addr
    }

    pub(crate) fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Number of complete requests received.
    pub(crate) fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    pub(crate) fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }

    pub(crate) fn last_request(&self) -> RecordedRequest {
        self.requests()
            .pop()
            .expect("mock upstream received no request")
    }

    /// Wait until at least `n` requests arrived.
    pub(crate) async fn wait_for_hits(&self, n: usize, within: Duration) {
        tokio::time::timeout(within, async {
            loop {
                let notified = self.received.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if self.hits() >= n {
                    return;
                }
                notified.await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("expected {n} upstream request(s), got {}", self.hits()));
    }
}

impl Drop for MockUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// How the mock CONNECT proxy answers.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ConnectReply {
    /// `200 Connection Established`, then tunnel bytes to the requested target.
    Tunnel,
    /// Any other status line, e.g. `"407 Proxy Authentication Required"`.
    Reject(&'static str),
}

/// Mock HTTP CONNECT proxy that records every CONNECT head it receives.
pub(crate) struct MockConnectProxy {
    addr: std::net::SocketAddr,
    heads: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl MockConnectProxy {
    pub(crate) async fn start(reply: ConnectReply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let heads = Arc::new(Mutex::new(Vec::new()));
        let task = {
            let heads = heads.clone();
            tokio::spawn(async move {
                while let Ok((mut socket, _)) = listener.accept().await {
                    let heads = heads.clone();
                    tokio::spawn(async move {
                        let Some(request) = read_request(&mut socket).await else {
                            return;
                        };
                        let target = request
                            .request_line()
                            .split_whitespace()
                            .nth(1)
                            .unwrap_or_default()
                            .to_string();
                        heads.lock().unwrap().push(request.head);
                        match reply {
                            ConnectReply::Reject(status) => {
                                let _ = socket
                                    .write_all(
                                        format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\n\r\n")
                                            .as_bytes(),
                                    )
                                    .await;
                            }
                            ConnectReply::Tunnel => {
                                let Ok(mut upstream) = TcpStream::connect(target).await else {
                                    let _ =
                                        socket.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                                    return;
                                };
                                if socket
                                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                                let _ =
                                    tokio::io::copy_bidirectional(&mut socket, &mut upstream).await;
                            }
                        }
                    });
                }
            })
        };
        Self { addr, heads, task }
    }

    pub(crate) fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Recorded CONNECT heads (request line + headers).
    pub(crate) fn connect_heads(&self) -> Vec<String> {
        self.heads.lock().unwrap().clone()
    }
}

impl Drop for MockConnectProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// SQL that the database's main connection compiled while attached (CCS-208):
/// one entry per statement (`SELECT`, `INSERT proxy_request_logs`, ...) and per
/// table it reads (`READ settings`). SQLite calls the authorizer while it
/// prepares a statement, and the code under test does not cache prepared
/// statements, so every executed statement shows up. Per-column repeats of one
/// action are folded into one entry.
#[derive(Clone, Default)]
pub(crate) struct SqlActivity(Arc<Mutex<Vec<String>>>);

impl SqlActivity {
    pub(crate) fn attach(db: &crate::database::Database) -> Self {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

        let activity = Self::default();
        let entries = activity.0.clone();
        db.conn
            .lock()
            .unwrap()
            .authorizer(Some(move |context: AuthContext<'_>| {
                let entry = match context.action {
                    AuthAction::Select => "SELECT".to_string(),
                    AuthAction::Read { table_name, .. } => format!("READ {table_name}"),
                    AuthAction::Insert { table_name } => format!("INSERT {table_name}"),
                    AuthAction::Update { table_name, .. } => format!("UPDATE {table_name}"),
                    AuthAction::Delete { table_name } => format!("DELETE {table_name}"),
                    other => format!("{other:?}"),
                };
                let mut entries = entries.lock().unwrap_or_else(|e| e.into_inner());
                if entries.last() != Some(&entry) {
                    entries.push(entry);
                }
                Authorization::Allow
            }));
        activity
    }

    /// Entries recorded since the last call.
    pub(crate) fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }

    /// Number of statements among `entries` (table reads belong to a statement).
    pub(crate) fn statements(entries: &[String]) -> usize {
        entries
            .iter()
            .filter(|entry| !entry.starts_with("READ "))
            .count()
    }
}
