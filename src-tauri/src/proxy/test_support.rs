//! 代理端到端测试的公共设施（仅测试编译）
//!
//! - [`MockUpstream`]：本地脚本化上游，按请求顺序返回预设响应（或卡住 / 读完即断开），
//!   并记录收到的每个请求（原始请求头文本 + 解码后的请求体）；
//! - [`start_proxy_with_claude_providers`]：在隔离的 HOME 下用内存数据库配置 N 个指向
//!   mock 上游的 Claude 供应商（含故障转移队列），并在 `127.0.0.1:0` 上启动 [`ProxyServer`]；
//! - 原始 HTTP/1.1 读写与轮询等辅助函数。
//!
//! 使用这些设施的用例都应标注 `#[serial]`：harness 会改写 HOME 等环境变量、全局 settings
//! 以及进程级的代理端口（`set_proxy_port`）。

use super::server::ProxyServer;
use super::types::ProxyConfig;
use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::Provider;
use serde_json::{json, Value};
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

// ============================================================================
// 原始 HTTP/1.1 读取
// ============================================================================

/// 带缓冲的 HTTP/1.1 消息读取器（只覆盖测试需要的子集）。
struct HttpReader<'a, S> {
    stream: &'a mut S,
    buf: Vec<u8>,
}

impl<'a, S: AsyncRead + Unpin> HttpReader<'a, S> {
    fn new(stream: &'a mut S) -> Self {
        Self {
            stream,
            buf: Vec::new(),
        }
    }

    /// 再读一批字节；返回 `false` 表示对端已关闭。
    async fn fill(&mut self) -> std::io::Result<bool> {
        let mut chunk = [0u8; 8192];
        let n = self.stream.read(&mut chunk).await?;
        self.buf.extend_from_slice(&chunk[..n]);
        Ok(n > 0)
    }

    /// 读到 `pattern`（含）为止；对端在此之前关闭时返回 `None`。
    async fn read_until(&mut self, pattern: &[u8]) -> std::io::Result<Option<Vec<u8>>> {
        loop {
            if let Some(pos) = self
                .buf
                .windows(pattern.len())
                .position(|window| window == pattern)
            {
                return Ok(Some(self.buf.drain(..pos + pattern.len()).collect()));
            }
            if !self.fill().await? {
                return Ok(None);
            }
        }
    }

    async fn read_exact(&mut self, n: usize) -> std::io::Result<Vec<u8>> {
        while self.buf.len() < n {
            if !self.fill().await? {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
        }
        Ok(self.buf.drain(..n).collect())
    }

    async fn read_to_end(&mut self) -> std::io::Result<Vec<u8>> {
        while self.fill().await? {}
        Ok(std::mem::take(&mut self.buf))
    }

    async fn read_chunked_body(&mut self) -> std::io::Result<Vec<u8>> {
        let mut body = Vec::new();
        loop {
            let line = self
                .read_until(b"\r\n")
                .await?
                .ok_or(std::io::ErrorKind::UnexpectedEof)?;
            let line = String::from_utf8_lossy(&line);
            let size_hex = line.trim().split(';').next().unwrap_or("").trim();
            let size = usize::from_str_radix(size_hex, 16).map_err(|e| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, format!("chunk size: {e}"))
            })?;
            if size == 0 {
                // 跳过 trailer，直到空行
                loop {
                    let trailer = self
                        .read_until(b"\r\n")
                        .await?
                        .ok_or(std::io::ErrorKind::UnexpectedEof)?;
                    if trailer == b"\r\n" {
                        return Ok(body);
                    }
                }
            }
            body.extend(self.read_exact(size).await?);
            self.read_exact(2).await?; // 每个 chunk 后的 CRLF
        }
    }

    /// 读取一条完整的 HTTP/1.1 消息，返回 `(消息头文本, 解码后的消息体)`。
    ///
    /// 消息体按 `Transfer-Encoding: chunked` / `Content-Length` 读取；两者都没有时，
    /// 请求视为无消息体，响应读到连接关闭为止。连接在消息头之前关闭时返回 `None`。
    async fn read_message(
        &mut self,
        is_response: bool,
    ) -> std::io::Result<Option<(String, Vec<u8>)>> {
        let Some(head) = self.read_until(b"\r\n\r\n").await? else {
            return Ok(None);
        };
        let head = String::from_utf8_lossy(&head[..head.len() - 4]).into_owned();
        let chunked = header_value(&head, "transfer-encoding")
            .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
        let content_length =
            header_value(&head, "content-length").and_then(|value| value.parse::<usize>().ok());

        let body = if chunked {
            self.read_chunked_body().await?
        } else if let Some(len) = content_length {
            self.read_exact(len).await?
        } else if is_response {
            self.read_to_end().await?
        } else {
            Vec::new()
        };
        Ok(Some((head, body)))
    }
}

/// 在 HTTP 消息头文本中按名称（大小写不敏感）查找第一个头的值。
fn header_value<'h>(head: &'h str, name: &str) -> Option<&'h str> {
    head.split("\r\n").skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then_some(value.trim())
    })
}

// ============================================================================
// MockUpstream
// ============================================================================

/// mock 上游对单个请求的处理方式。
#[derive(Debug, Clone)]
pub(crate) enum MockAction {
    /// 读完请求后返回脚本化响应
    Respond(MockResponse),
    /// 读完请求后既不响应也不断开（模拟上游挂起）
    Stall,
    /// 读完请求后立即关闭连接，不返回任何字节
    CloseAfterRead,
}

#[derive(Debug, Clone)]
enum MockBody {
    /// 一次性写出，带 `Content-Length`
    Full(Vec<u8>),
    /// `Transfer-Encoding: chunked`，每个分块写出前先等待对应的延迟
    Chunked(Vec<(Duration, Vec<u8>)>),
}

/// 脚本化的上游响应。
///
/// 默认带 `Connection: close` 并在写完后关闭连接，保证每个请求都使用新连接；
/// [`MockResponse::hold_open`] 可让连接在写完后保持打开（模拟流中途卡住）。
#[derive(Debug, Clone)]
pub(crate) struct MockResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: MockBody,
    hold_open: bool,
}

impl MockResponse {
    pub(crate) fn new(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: MockBody::Full(Vec::new()),
            hold_open: false,
        }
    }

    /// 带 JSON 响应体的响应
    pub(crate) fn json(status: u16, body: &Value) -> Self {
        Self::new(status)
            .header("Content-Type", "application/json")
            .body(body.to_string())
    }

    /// 分块下发的 SSE 响应：`events` 中每一项是一个完整的 SSE 事件块，
    /// 每块写出前等待 `delay`。
    pub(crate) fn sse<I, E>(events: I, delay: Duration) -> Self
    where
        I: IntoIterator<Item = E>,
        E: Into<Vec<u8>>,
    {
        let mut response = Self::new(200)
            .header("Content-Type", "text/event-stream")
            .header("Cache-Control", "no-cache");
        for event in events {
            response = response.chunk(delay, event);
        }
        response
    }

    pub(crate) fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// 设置一次性写出的响应体（`Content-Length`）
    pub(crate) fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = MockBody::Full(body.into());
        self
    }

    /// 追加一个分块（切换为 `Transfer-Encoding: chunked`），写出前等待 `delay`
    pub(crate) fn chunk(mut self, delay: Duration, data: impl Into<Vec<u8>>) -> Self {
        let chunk = (delay, data.into());
        match &mut self.body {
            MockBody::Chunked(chunks) => chunks.push(chunk),
            MockBody::Full(_) => self.body = MockBody::Chunked(vec![chunk]),
        }
        self
    }

    /// 写完已脚本化的部分后保持连接打开（对分块响应而言不发送结束块）
    pub(crate) fn hold_open(mut self) -> Self {
        self.hold_open = true;
        self
    }

    async fn write_to(&self, socket: &mut TcpStream) -> std::io::Result<()> {
        let reason = http::StatusCode::from_u16(self.status)
            .ok()
            .and_then(|status| status.canonical_reason())
            .unwrap_or("Mock");
        let mut head = format!("HTTP/1.1 {} {reason}\r\n", self.status);
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        match &self.body {
            MockBody::Full(body) => head.push_str(&format!("Content-Length: {}\r\n", body.len())),
            MockBody::Chunked(_) => head.push_str("Transfer-Encoding: chunked\r\n"),
        }
        if !self.hold_open {
            head.push_str("Connection: close\r\n");
        }
        head.push_str("\r\n");
        socket.write_all(head.as_bytes()).await?;

        match &self.body {
            MockBody::Full(body) => socket.write_all(body).await?,
            MockBody::Chunked(chunks) => {
                for (delay, data) in chunks {
                    if !delay.is_zero() {
                        tokio::time::sleep(*delay).await;
                    }
                    if data.is_empty() {
                        continue; // 空分块会被当成结束块
                    }
                    socket
                        .write_all(format!("{:x}\r\n", data.len()).as_bytes())
                        .await?;
                    socket.write_all(data).await?;
                    socket.write_all(b"\r\n").await?;
                    socket.flush().await?;
                }
                if !self.hold_open {
                    socket.write_all(b"0\r\n\r\n").await?;
                }
            }
        }
        socket.flush().await
    }
}

/// mock 上游收到的一个请求。
#[derive(Debug, Clone)]
pub(crate) struct RecordedRequest {
    /// 原始请求行 + 请求头（保留线上的大小写，不含结尾空行）
    pub head: String,
    /// 解码后的请求体（已去掉 chunked 分帧）
    pub body: Vec<u8>,
}

impl RecordedRequest {
    pub(crate) fn request_line(&self) -> &str {
        self.head.split("\r\n").next().unwrap_or("")
    }

    /// 按名称（大小写不敏感）读取请求头的值
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        header_value(&self.head, name)
    }

    /// 请求头名称，保留线上的原始大小写
    pub(crate) fn header_names(&self) -> Vec<&str> {
        self.head
            .split("\r\n")
            .skip(1)
            .filter_map(|line| line.split_once(':').map(|(name, _)| name.trim()))
            .collect()
    }

    pub(crate) fn body_json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| {
            panic!(
                "upstream request body is not JSON ({e}): {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }
}

/// 本地脚本化上游。
///
/// 第 i 个请求（跨连接按到达顺序计数）使用 `actions[i]`，超出脚本长度后重复最后一项。
/// drop 时停止监听并中止所有连接任务。
pub(crate) struct MockUpstream {
    addr: std::net::SocketAddr,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    accept_task: JoinHandle<()>,
}

impl MockUpstream {
    pub(crate) async fn start(actions: Vec<MockAction>) -> Self {
        assert!(
            !actions.is_empty(),
            "MockUpstream needs at least one action"
        );
        install_rustls_provider();

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock upstream");
        let addr = listener.local_addr().expect("mock upstream addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let actions = Arc::new(actions);
        let next_index = Arc::new(AtomicUsize::new(0));

        let recorded = requests.clone();
        let accept_task = tokio::spawn(async move {
            // 连接任务归 accept 任务所有：accept 任务被中止时一并中止
            let mut connections = JoinSet::new();
            while let Ok((socket, _)) = listener.accept().await {
                connections.spawn(serve_mock_connection(
                    socket,
                    actions.clone(),
                    next_index.clone(),
                    recorded.clone(),
                ));
                // 顺便回收已结束的连接任务
                while connections.try_join_next().is_some() {}
            }
        });

        Self {
            addr,
            requests,
            accept_task,
        }
    }

    /// 只返回一种响应的 mock 上游
    pub(crate) async fn respond(response: MockResponse) -> Self {
        Self::start(vec![MockAction::Respond(response)]).await
    }

    /// 形如 `http://127.0.0.1:<port>` 的基础 URL
    pub(crate) fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// 迄今收到的全部请求（按到达顺序）
    pub(crate) fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("mock requests lock").clone()
    }

    pub(crate) fn request_count(&self) -> usize {
        self.requests.lock().expect("mock requests lock").len()
    }
}

impl Drop for MockUpstream {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

async fn serve_mock_connection(
    mut socket: TcpStream,
    actions: Arc<Vec<MockAction>>,
    next_index: Arc<AtomicUsize>,
    recorded: Arc<Mutex<Vec<RecordedRequest>>>,
) {
    // 每个连接只处理一个请求：响应总带 `Connection: close`（hold_open 除外，它之后不再读取）
    let message = HttpReader::new(&mut socket).read_message(false).await;
    let Ok(Some((head, body))) = message else {
        return;
    };
    recorded
        .lock()
        .expect("mock requests lock")
        .push(RecordedRequest { head, body });

    let index = next_index.fetch_add(1, Ordering::SeqCst);
    match &actions[index.min(actions.len() - 1)] {
        MockAction::Respond(response) => {
            if response.write_to(&mut socket).await.is_ok() && response.hold_open {
                std::future::pending::<()>().await;
            }
        }
        MockAction::Stall => std::future::pending::<()>().await,
        MockAction::CloseAfterRead => {}
    }
}

/// hyper 路径会初始化 rustls 客户端配置；与 `lib.rs` 启动流程一致安装 ring provider。
pub(crate) fn install_rustls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

// ============================================================================
// 代理 harness
// ============================================================================

/// 隔离 HOME / settings 的测试守卫（配合 `#[serial]` 使用）。
pub(crate) struct TempHome {
    _dir: tempfile::TempDir,
    original: Vec<(&'static str, Option<String>)>,
}

impl TempHome {
    pub(crate) fn new() -> Self {
        let dir = tempfile::TempDir::new().expect("failed to create temp home");
        let keys = ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"];
        let original = keys
            .iter()
            .map(|key| (*key, std::env::var(key).ok()))
            .collect();
        for key in keys {
            std::env::set_var(key, dir.path());
        }
        crate::settings::reload_settings().expect("reload settings");
        Self {
            _dir: dir,
            original,
        }
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        for (key, value) in &self.original {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

/// e2e 用例里各类超时的上限（秒）：远小于默认值，出问题时快速失败而不是挂住。
const E2E_TIMEOUT_SECS: u32 = 5;

/// 运行中的端到端代理。
///
/// 字段按 drop 顺序排列：先 server，最后才恢复 HOME。
pub(crate) struct E2eProxy {
    pub server: ProxyServer,
    pub db: Arc<Database>,
    pub port: u16,
    /// 按故障转移队列顺序排列的供应商 ID（`p1`、`p2`……）
    pub provider_ids: Vec<String>,
    _home: TempHome,
}

impl E2eProxy {
    /// 代理上某个路径的完整 URL
    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub(crate) async fn stop(self) {
        self.server.stop().await.expect("stop proxy");
    }
}

/// 在隔离的 HOME 下启动一个代理，配置 `upstreams.len()` 个 Claude 供应商。
///
/// - 供应商 `p{i}` 的 `ANTHROPIC_BASE_URL` 指向 `upstreams[i-1]`，按顺序加入 claude 的
///   故障转移队列；claude 的 `enabled` 与 `auto_failover_enabled` 打开，超时调小；
/// - 设备级当前供应商设为 `p1`（请求开始时的"当前供应商"，决定 `failover_count`）；
/// - 服务器监听 `127.0.0.1:0`，没有 AppHandle（故障转移不会热切换）。
pub(crate) async fn start_proxy_with_claude_providers(upstreams: &[&MockUpstream]) -> E2eProxy {
    assert!(!upstreams.is_empty(), "need at least one upstream");
    install_rustls_provider();
    let home = TempHome::new();

    let db = Arc::new(Database::memory().expect("memory db"));
    let mut provider_ids = Vec::with_capacity(upstreams.len());
    for (index, upstream) in upstreams.iter().enumerate() {
        let id = format!("p{}", index + 1);
        let provider = Provider::with_id(
            id.clone(),
            format!("Provider {}", index + 1),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": upstream.url(),
                    "ANTHROPIC_AUTH_TOKEN": format!("sk-e2e-{}", index + 1),
                }
            }),
            None,
        );
        db.save_provider("claude", &provider)
            .expect("save e2e provider");
        db.add_to_failover_queue("claude", &id)
            .expect("queue e2e provider");
        provider_ids.push(id);
    }
    crate::settings::set_current_provider(&AppType::Claude, Some(&provider_ids[0]))
        .expect("set current claude provider");

    let mut app_config = db
        .get_proxy_config_for_app("claude")
        .await
        .expect("claude proxy config");
    app_config.enabled = true;
    app_config.auto_failover_enabled = true;
    app_config.streaming_first_byte_timeout = E2E_TIMEOUT_SECS;
    app_config.streaming_idle_timeout = E2E_TIMEOUT_SECS;
    app_config.non_streaming_timeout = E2E_TIMEOUT_SECS;
    db.update_proxy_config_for_app(app_config)
        .await
        .expect("enable claude failover");

    let config = ProxyConfig {
        listen_address: "127.0.0.1".to_string(),
        listen_port: 0,
        ..Default::default()
    };
    let server = ProxyServer::new(config, db.clone(), None);
    let info = server.start().await.expect("start e2e proxy");

    E2eProxy {
        server,
        db,
        port: info.port,
        provider_ids,
        _home: home,
    }
}

// ============================================================================
// 客户端与断言辅助
// ============================================================================

/// 直连本地代理的 reqwest 客户端（忽略环境变量里的 HTTP(S)_PROXY）
pub(crate) fn e2e_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("build e2e client")
}

/// 一个最小的 Anthropic Messages 请求体
pub(crate) fn claude_messages_body(stream: bool) -> Value {
    json!({
        "model": "claude-e2e",
        "max_tokens": 32,
        "stream": stream,
        "messages": [{"role": "user", "content": "ping"}]
    })
}

/// 带已签名 thinking 历史的 Anthropic Messages 请求体（签名整流器的输入）。
///
/// 上一轮 assistant 消息里有一个带 `signature` 的 thinking 块和一个
/// redacted_thinking 块；没有 tool_use，因此整流只移除这两个块，保留顶层 `thinking`。
pub(crate) fn claude_body_with_signed_thinking() -> Value {
    json!({
        "model": "claude-e2e",
        "max_tokens": 2048,
        "stream": false,
        "thinking": {"type": "enabled", "budget_tokens": 1024},
        "messages": [
            {"role": "user", "content": "ping"},
            {
                "role": "assistant",
                "content": [
                    {
                        "type": "thinking",
                        "thinking": "the user wants a pong",
                        "signature": "sig-issued-by-another-provider"
                    },
                    {"type": "redacted_thinking", "data": "opaque-redacted"},
                    {"type": "text", "text": "pong"}
                ]
            },
            {"role": "user", "content": "again"}
        ]
    })
}

/// thinking `budget_tokens` 为 `budget_tokens` 的 Anthropic Messages 请求体
/// （budget 整流器的输入；`max_tokens` 小于整流后的下限，整流时会一并调大）。
pub(crate) fn claude_body_with_budget(budget_tokens: u64) -> Value {
    json!({
        "model": "claude-e2e",
        "max_tokens": 4096,
        "stream": false,
        "thinking": {"type": "enabled", "budget_tokens": budget_tokens},
        "messages": [{"role": "user", "content": "ping"}]
    })
}

/// 带一个 base64 图片块的 Anthropic Messages 请求体（media 降级的输入）。
///
/// 模型 `claude-e2e` 不在确认纯文本注册表里，发送前的 media 预防不会剥离图片。
pub(crate) fn claude_body_with_image() -> Value {
    json!({
        "model": "claude-e2e",
        "max_tokens": 32,
        "stream": false,
        "messages": [{
            "role": "user",
            "content": [
                {"type": "text", "text": "what is in this picture?"},
                {
                    "type": "image",
                    "source": {
                        "type": "base64",
                        "media_type": "image/png",
                        "data": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="
                    }
                }
            ]
        }]
    })
}

/// Anthropic 风格的 `invalid_request_error` 错误响应体
pub(crate) fn anthropic_error_body(message: &str) -> Value {
    json!({
        "type": "error",
        "error": {"type": "invalid_request_error", "message": message}
    })
}

/// 原始 HTTP 响应
#[derive(Debug)]
pub(crate) struct RawHttpResponse {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

/// 通过裸 TCP 发送一条完整的 HTTP/1.1 请求（调用方负责请求头，含 `Connection: close`）
/// 并读取响应。用于需要精确控制请求头大小写的场景。
pub(crate) async fn send_raw_http(port: u16, request: &[u8]) -> RawHttpResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect to proxy");
    stream.write_all(request).await.expect("write request");
    stream.flush().await.expect("flush request");

    let (head, body) = tokio::time::timeout(
        Duration::from_secs(10),
        HttpReader::new(&mut stream).read_message(true),
    )
    .await
    .expect("proxy response within 10s")
    .expect("read proxy response")
    .expect("proxy closed the connection without a response");
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("bad status line: {head}"));
    RawHttpResponse { status, head, body }
}

/// 每隔一小段时间调用 `probe`，直到它返回 `Some` 或超过 `deadline`。
pub(crate) async fn poll_until<T, F, Fut>(deadline: Duration, mut probe: F) -> Option<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<T>>,
{
    let started = Instant::now();
    loop {
        if let Some(value) = probe().await {
            return Some(value);
        }
        if started.elapsed() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// `proxy_request_logs` 中的一行（测试关心的列）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RequestLogRow {
    pub provider_id: String,
    pub app_type: String,
    pub model: String,
    pub status_code: u16,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub is_streaming: bool,
    pub error_message: Option<String>,
}

/// 读取 `proxy_request_logs` 的全部行（按写入顺序）
pub(crate) fn request_log_rows(db: &Database) -> Vec<RequestLogRow> {
    let conn = db.conn.lock().expect("db lock");
    let mut stmt = conn
        .prepare(
            "SELECT provider_id, app_type, model, status_code, input_tokens, output_tokens,
                    is_streaming, error_message
             FROM proxy_request_logs ORDER BY rowid",
        )
        .expect("prepare request log query");
    stmt.query_map([], |row| {
        Ok(RequestLogRow {
            provider_id: row.get(0)?,
            app_type: row.get(1)?,
            model: row.get(2)?,
            status_code: row.get::<_, i64>(3)? as u16,
            input_tokens: row.get::<_, i64>(4)? as u32,
            output_tokens: row.get::<_, i64>(5)? as u32,
            is_streaming: row.get::<_, i64>(6)? != 0,
            error_message: row.get(7)?,
        })
    })
    .expect("query request logs")
    .collect::<Result<Vec<_>, _>>()
    .expect("read request log rows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_value_is_case_insensitive_and_skips_request_line() {
        let head = "POST /x HTTP/1.1\r\nX-Custom-Case: 1\r\ncontent-length: 5";
        assert_eq!(header_value(head, "x-custom-case"), Some("1"));
        assert_eq!(header_value(head, "Content-Length"), Some("5"));
        assert_eq!(header_value(head, "post /x http/1.1"), None);
    }

    #[tokio::test]
    async fn mock_upstream_scripts_responses_and_records_requests() {
        let upstream = MockUpstream::start(vec![
            MockAction::Respond(MockResponse::json(500, &json!({"error": "first"}))),
            MockAction::Respond(
                MockResponse::new(200)
                    .header("Content-Type", "text/plain")
                    .chunk(Duration::ZERO, "hel")
                    .chunk(Duration::from_millis(5), "lo"),
            ),
        ])
        .await;
        let port = upstream.addr.port();
        let request = |body: &str| {
            format!(
                "POST /v1/messages HTTP/1.1\r\nHost: x\r\nX-Mixed-Case: yes\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };

        let first = send_raw_http(port, request("{\"n\":1}").as_bytes()).await;
        assert_eq!(first.status, 500);
        assert_eq!(first.body, br#"{"error":"first"}"#);

        let second = send_raw_http(port, request("{\"n\":2}").as_bytes()).await;
        assert_eq!(second.status, 200);
        assert_eq!(second.body, b"hello");

        // 脚本用完后重复最后一项
        let third = send_raw_http(port, request("{\"n\":3}").as_bytes()).await;
        assert_eq!(third.body, b"hello");

        let requests = upstream.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].request_line(), "POST /v1/messages HTTP/1.1");
        assert!(requests[0].header_names().contains(&"X-Mixed-Case"));
        assert_eq!(requests[1].header("x-mixed-case"), Some("yes"));
        assert_eq!(requests[2].body_json(), json!({"n": 3}));
    }

    #[tokio::test]
    async fn mock_upstream_close_after_read_and_stall() {
        let closing = MockUpstream::start(vec![MockAction::CloseAfterRead]).await;
        let mut stream = TcpStream::connect(closing.addr).await.expect("connect");
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .expect("write");
        let mut buf = [0u8; 16];
        let n = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buf))
            .await
            .expect("closed promptly")
            .unwrap_or(0);
        assert_eq!(n, 0, "close-after-read must not send any bytes");
        assert_eq!(closing.request_count(), 1);

        let stalling = MockUpstream::start(vec![MockAction::Stall]).await;
        let mut stream = TcpStream::connect(stalling.addr).await.expect("connect");
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .expect("write");
        let read = tokio::time::timeout(Duration::from_millis(200), stream.read(&mut buf)).await;
        assert!(read.is_err(), "stalled upstream must not answer");
        assert!(
            poll_until(Duration::from_secs(2), || async {
                (stalling.request_count() == 1).then_some(())
            })
            .await
            .is_some(),
            "stalled request should still be recorded"
        );
    }

    #[tokio::test]
    async fn mock_upstream_hold_open_stops_mid_stream() {
        let upstream = MockUpstream::respond(
            MockResponse::sse(["data: first\n\n"], Duration::ZERO).hold_open(),
        )
        .await;
        let mut stream = TcpStream::connect(upstream.addr).await.expect("connect");
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .expect("write");

        // 能读到响应头和第一个分块……
        let mut received = Vec::new();
        let mut buf = [0u8; 1024];
        while !String::from_utf8_lossy(&received).contains("data: first") {
            let n = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buf))
                .await
                .expect("first chunk within 2s")
                .expect("read");
            assert!(n > 0, "connection closed before the first chunk");
            received.extend_from_slice(&buf[..n]);
        }
        let head = String::from_utf8_lossy(&received);
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
        assert!(!head.contains("Connection: close"), "{head}");

        // ……之后既没有结束块也不关闭连接
        let read = tokio::time::timeout(Duration::from_millis(200), stream.read(&mut buf)).await;
        assert!(read.is_err(), "held-open stream must stay silent");
    }
}
