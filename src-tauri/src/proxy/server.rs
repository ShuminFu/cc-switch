//! HTTP代理服务器
//!
//! 基于Axum的HTTP服务器，处理代理请求
//!
//! Uses a manual hyper HTTP/1.1 accept loop with `preserve_header_case(true)` so
//! that the original header-name casing from the CLI client is captured in a
//! `HeaderCaseMap` extension.  This map is later forwarded to the upstream via
//! the hyper-based HTTP client, producing wire-level header casing identical to
//! a direct (non-proxied) CLI request.

use super::{
    failover_switch::FailoverSwitchManager,
    handlers,
    log_codes::srv as log_srv,
    provider_router::ProviderRouter,
    providers::{codex_chat_history::CodexChatHistoryStore, gemini_shadow::GeminiShadowStore},
    types::*,
    ProxyError,
};
use crate::database::Database;
use axum::{
    extract::DefaultBodyLimit,
    routing::{any, get, post},
    Router,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, watch, RwLock};
use tokio::task::{JoinHandle, JoinSet};

/// hyper 读取请求头的超时，同时用于首包 peek。
///
/// 配置了 timer 之后，hyper 在 keep-alive 连接空闲等待下一个请求时也会启动这个计时器，
/// 因此它同时是**空闲连接超时**。刻意取 120s：长于 reqwest 连接池的 90s 空闲回收
/// （Codex 使用）和 undici 的 4s，确保总是客户端先关闭空闲连接，避免复用到刚被我们
/// 关掉的连接。
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(120);

/// stop() 之后给在途连接（如 SSE 流）优雅结束的时间，超时后强制中止。
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// 服务器连接级超时（测试可通过 [`ProxyServer::with_timeouts`] 注入更短的值）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerTimeouts {
    /// 请求头读取 / 首包 peek / keep-alive 空闲超时
    pub header_read: Duration,
    /// 停止后等待在途连接结束的最长时间
    pub drain: Duration,
}

impl Default for ServerTimeouts {
    fn default() -> Self {
        Self {
            header_read: HEADER_READ_TIMEOUT,
            drain: DRAIN_TIMEOUT,
        }
    }
}

/// 代理服务器状态（共享）
#[derive(Clone)]
pub struct ProxyState {
    pub db: Arc<Database>,
    pub config: Arc<RwLock<ProxyConfig>>,
    pub status: Arc<RwLock<ProxyStatus>>,
    pub start_time: Arc<RwLock<Option<std::time::Instant>>>,
    /// 每个应用类型当前使用的 provider (app_type -> (provider_id, provider_name))
    pub current_providers: Arc<RwLock<std::collections::HashMap<String, (String, String)>>>,
    /// 共享的 ProviderRouter（持有熔断器状态，跨请求保持）
    pub provider_router: Arc<ProviderRouter>,
    /// Gemini Native shadow state，用于 thoughtSignature / tool call 回放
    pub gemini_shadow: Arc<GeminiShadowStore>,
    /// Codex Chat bridge history，用于恢复 previous_response_id 指向的 tool call
    pub codex_chat_history: Arc<CodexChatHistoryStore>,
    /// AppHandle，用于发射事件和更新托盘菜单
    pub app_handle: Option<tauri::AppHandle>,
    /// 故障转移切换管理器
    pub failover_manager: Arc<FailoverSwitchManager>,
}

/// 代理HTTP服务器
pub struct ProxyServer {
    config: ProxyConfig,
    state: ProxyState,
    shutdown_tx: Arc<RwLock<Option<oneshot::Sender<()>>>>,
    /// 服务器任务句柄，用于等待服务器实际关闭
    server_handle: Arc<RwLock<Option<JoinHandle<()>>>>,
    timeouts: ServerTimeouts,
    /// accept 循环当前跟踪的连接任务数（已结束的任务会被及时回收）
    tracked_connections: Arc<AtomicUsize>,
}

impl ProxyServer {
    pub fn new(
        config: ProxyConfig,
        db: Arc<Database>,
        app_handle: Option<tauri::AppHandle>,
    ) -> Self {
        // 创建共享的 ProviderRouter（熔断器状态将跨所有请求保持）
        let provider_router = Arc::new(ProviderRouter::new(db.clone()));
        // 创建故障转移切换管理器
        let failover_manager = Arc::new(FailoverSwitchManager::new(db.clone()));

        let state = ProxyState {
            db,
            config: Arc::new(RwLock::new(config.clone())),
            status: Arc::new(RwLock::new(ProxyStatus::default())),
            start_time: Arc::new(RwLock::new(None)),
            current_providers: Arc::new(RwLock::new(std::collections::HashMap::new())),
            provider_router,
            gemini_shadow: Arc::new(GeminiShadowStore::default()),
            codex_chat_history: Arc::new(CodexChatHistoryStore::default()),
            app_handle,
            failover_manager,
        };

        Self {
            config,
            state,
            shutdown_tx: Arc::new(RwLock::new(None)),
            server_handle: Arc::new(RwLock::new(None)),
            timeouts: ServerTimeouts::default(),
            tracked_connections: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// 覆盖连接级超时（仅测试使用）。
    #[cfg(test)]
    pub(crate) fn with_timeouts(mut self, timeouts: ServerTimeouts) -> Self {
        self.timeouts = timeouts;
        self
    }

    /// 运行中的 accept 循环当前跟踪的连接任务数（仅测试使用）。
    #[cfg(test)]
    pub(crate) fn tracked_connection_count(&self) -> usize {
        self.tracked_connections.load(Ordering::Relaxed)
    }

    /// 共享给 handler 的服务器状态（仅测试使用）。
    #[cfg(test)]
    pub(crate) fn state(&self) -> &ProxyState {
        &self.state
    }

    /// handler 当前看到的"启用日志"开关（仅测试使用）。
    #[cfg(test)]
    pub(crate) async fn runtime_logging_enabled(&self) -> bool {
        self.state.config.read().await.enable_logging
    }

    pub async fn start(&self) -> Result<ProxyServerInfo, ProxyError> {
        // 检查是否已在运行
        if self.shutdown_tx.read().await.is_some() {
            return Err(ProxyError::AlreadyRunning);
        }

        let addr: SocketAddr =
            format!("{}:{}", self.config.listen_address, self.config.listen_port)
                .parse()
                .map_err(|e| ProxyError::BindFailed(format!("无效的地址: {e}")))?;

        // 创建关闭通道
        let (shutdown_tx, shutdown_rx) = oneshot::channel();

        // 构建路由
        let app = self.build_router();

        // 绑定监听器
        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|e| ProxyError::BindFailed(e.to_string()))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| ProxyError::BindFailed(e.to_string()))?;
        let actual_port = local_addr.port();

        log::info!("[{}] 代理服务器启动于 {local_addr}", log_srv::STARTED);

        // 更新全局代理端口，用于系统代理检测
        crate::proxy::http_client::set_proxy_port(actual_port);

        // 保存关闭句柄
        *self.shutdown_tx.write().await = Some(shutdown_tx);

        // 更新状态
        let mut status = self.state.status.write().await;
        status.running = true;
        status.address = self.config.listen_address.clone();
        status.port = actual_port;
        drop(status);

        // 记录启动时间
        *self.state.start_time.write().await = Some(std::time::Instant::now());

        // 启动服务器 — 使用手动 hyper HTTP/1.1 accept loop
        // 开启 preserve_header_case 以捕获客户端请求头的原始大小写
        let state = self.state.clone();
        let timeouts = self.timeouts;
        let tracked_connections = self.tracked_connections.clone();
        let handle = tokio::spawn(async move {
            let mut shutdown_rx = shutdown_rx;
            // 连接级关闭信号：发送端留在 accept 循环里；发送端被 drop 同样视为关闭。
            let (conn_shutdown_tx, conn_shutdown_rx) = watch::channel(false);
            // 跟踪所有连接任务，stop 时统一通知并在超时后中止。
            let mut conns: JoinSet<()> = JoinSet::new();
            loop {
                tokio::select! {
                    result = listener.accept() => {
                        let (stream, _remote_addr) = match result {
                            Ok(v) => v,
                            Err(e) => {
                                log::error!("[{SRV}] accept 失败: {e}", SRV = log_srv::ACCEPT_ERR);
                                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                                continue;
                            }
                        };

                        conns.spawn(serve_connection(
                            stream,
                            app.clone(),
                            timeouts.header_read,
                            conn_shutdown_rx.clone(),
                        ));
                    }
                    // 回收已结束的连接任务，否则 JoinSet 会一直持有它们的结果
                    Some(joined) = conns.join_next(), if !conns.is_empty() => {
                        if let Err(e) = joined {
                            if e.is_panic() {
                                log::warn!("[{SRV}] 连接任务 panic: {e}", SRV = log_srv::CONN_ERR);
                            }
                        }
                    }
                    _ = &mut shutdown_rx => {
                        break;
                    }
                }
                tracked_connections.store(conns.len(), Ordering::Relaxed);
            }

            // 1. 停止接受新连接（释放端口，便于立即重启）
            drop(listener);
            // 2. 通知所有连接优雅关闭（空闲 keep-alive 连接立即关闭，在途请求完成后关闭）
            let _ = conn_shutdown_tx.send(true);
            // 3. 后台等待在途连接结束，超时后强制中止；stop() 不等待这一步
            tracked_connections.store(0, Ordering::Relaxed);
            if !conns.is_empty() {
                tokio::spawn(drain_connections(conns, timeouts.drain));
            }

            // 服务器停止后更新状态
            state.status.write().await.running = false;
            *state.start_time.write().await = None;
        });

        // 保存服务器任务句柄
        *self.server_handle.write().await = Some(handle);

        Ok(ProxyServerInfo {
            address: self.config.listen_address.clone(),
            port: actual_port,
            started_at: chrono::Utc::now().to_rfc3339(),
        })
    }

    pub async fn stop(&self) -> Result<(), ProxyError> {
        // 1. 发送关闭信号
        if let Some(tx) = self.shutdown_tx.write().await.take() {
            let _ = tx.send(());
        } else {
            return Err(ProxyError::NotRunning);
        }

        // 2. 等待服务器任务结束（带 5 秒超时保护）
        if let Some(handle) = self.server_handle.write().await.take() {
            match tokio::time::timeout(std::time::Duration::from_secs(5), handle).await {
                Ok(Ok(())) => {
                    log::info!("[{}] 代理服务器已完全停止", log_srv::STOPPED);
                    Ok(())
                }
                Ok(Err(e)) => {
                    log::warn!("[{}] 代理服务器任务异常终止: {e}", log_srv::TASK_ERROR);
                    Err(ProxyError::StopFailed(e.to_string()))
                }
                Err(_) => {
                    log::warn!(
                        "[{}] 代理服务器停止超时（5秒），强制继续",
                        log_srv::STOP_TIMEOUT
                    );
                    Err(ProxyError::StopTimeout)
                }
            }
        } else {
            Ok(())
        }
    }

    pub async fn get_status(&self) -> ProxyStatus {
        let mut status = self.state.status.read().await.clone();

        // 计算运行时间
        if let Some(start) = *self.state.start_time.read().await {
            status.uptime_seconds = start.elapsed().as_secs();
        }

        // 从 current_providers HashMap 获取每个应用类型当前正在使用的 provider
        let current_providers = self.state.current_providers.read().await;
        status.active_targets = current_providers
            .iter()
            .map(|(app_type, (provider_id, provider_name))| ActiveTarget {
                app_type: app_type.clone(),
                provider_id: provider_id.clone(),
                provider_name: provider_name.clone(),
            })
            .collect();

        status
    }

    /// 更新某个应用类型当前“目标供应商”（用于 UI 展示 active_targets）
    ///
    /// 注意：这不代表该供应商一定已经处理过请求，而是用于“热切换/启用故障转移立即切 P1”
    /// 等场景下，让 UI 能立刻反映最新目标。
    pub async fn set_active_target(&self, app_type: &str, provider_id: &str, provider_name: &str) {
        let mut current_providers = self.state.current_providers.write().await;
        current_providers.insert(
            app_type.to_string(),
            (provider_id.to_string(), provider_name.to_string()),
        );
    }

    fn build_router(&self) -> Router {
        Router::new()
            // 健康检查
            .route("/health", get(handlers::health_check))
            .route("/status", get(handlers::get_status))
            // Claude API (支持带前缀和不带前缀两种格式)
            .route("/v1/messages", post(handlers::handle_messages))
            .route("/claude/v1/messages", post(handlers::handle_messages))
            // Claude Desktop 3P 本地 gateway（独立 provider namespace）
            .route(
                "/claude-desktop/v1/models",
                get(handlers::handle_claude_desktop_models),
            )
            .route(
                "/claude-desktop/v1/messages",
                post(handlers::handle_claude_desktop_messages),
            )
            // OpenAI Chat Completions API (Codex CLI，支持带前缀和不带前缀)
            .route("/chat/completions", post(handlers::handle_chat_completions))
            .route(
                "/v1/chat/completions",
                post(handlers::handle_chat_completions),
            )
            .route(
                "/v1/v1/chat/completions",
                post(handlers::handle_chat_completions),
            )
            .route(
                "/codex/v1/chat/completions",
                post(handlers::handle_chat_completions),
            )
            // OpenAI Models API (Codex CLI reachability check)
            .route("/models", get(handlers::handle_models))
            .route("/v1/models", get(handlers::handle_models))
            // OpenAI Responses API (Codex CLI，支持带前缀和不带前缀)
            .route("/responses", post(handlers::handle_responses))
            .route("/v1/responses", post(handlers::handle_responses))
            .route("/v1/v1/responses", post(handlers::handle_responses))
            .route("/codex/v1/responses", post(handlers::handle_responses))
            // Grok Build uses the Responses protocol but has an independent
            // provider namespace and failover queue.
            .route(
                "/grokbuild/v1/responses",
                post(handlers::handle_grokbuild_responses),
            )
            // OpenAI Responses Compact API (Codex CLI 远程压缩，透传)
            .route(
                "/responses/compact",
                post(handlers::handle_responses_compact),
            )
            .route(
                "/v1/responses/compact",
                post(handlers::handle_responses_compact),
            )
            .route(
                "/v1/v1/responses/compact",
                post(handlers::handle_responses_compact),
            )
            .route(
                "/codex/v1/responses/compact",
                post(handlers::handle_responses_compact),
            )
            .route(
                "/grokbuild/v1/responses/compact",
                post(handlers::handle_grokbuild_responses_compact),
            )
            // Gemini API (支持带前缀和不带前缀)
            //
            // 用 `any(..)` 覆盖所有 HTTP 方法：除了 POST `:generateContent` /
            // `:streamGenerateContent` / `:countTokens` 之外，Gemini SDK / CLI 还会发
            // GET `/models`、GET `/models/<id>` 等只读端点。如果只挂 POST，这些 GET
            // 请求会在路由层 404，绕过本地代理的统计、整流和故障转移。
            .route("/v1beta/*path", any(handlers::handle_gemini))
            .route("/gemini/v1beta/*path", any(handlers::handle_gemini))
            // Gemini 的 GA 版本也叫 /v1，给原 SDK 留一条出口
            .route("/gemini/v1/*path", any(handlers::handle_gemini))
            // 提高默认请求体大小限制（避免 413 Payload Too Large）。
            // 注意：该层只作用于 Bytes/Json 等提取器；handler 读取原始请求体时由
            // handlers::read_body_limited 以同一上限强制执行。
            .layer(DefaultBodyLimit::max(handlers::MAX_REQUEST_BODY_BYTES))
            .with_state(self.state.clone())
    }

    /// 运行时切换"启用日志"开关，无需重启即可对后续请求生效。
    ///
    /// 只修改 `enable_logging`：监听地址/端口等字段描述的是已绑定的监听器，
    /// 不能被全局配置里的值覆盖。
    pub async fn set_runtime_enable_logging(&self, enabled: bool) {
        self.state.config.write().await.enable_logging = enabled;
    }

    /// 在不重启服务的情况下更新运行时配置
    pub async fn apply_runtime_config(&self, config: &ProxyConfig) {
        *self.state.config.write().await = config.clone();
    }

    /// 热更新熔断器配置
    ///
    /// 将新配置应用到所有已创建的熔断器实例
    pub async fn update_circuit_breaker_configs(
        &self,
        config: super::circuit_breaker::CircuitBreakerConfig,
    ) {
        self.state.provider_router.update_all_configs(config).await;
    }

    pub async fn update_circuit_breaker_config_for_app(
        &self,
        app_type: &str,
        config: super::circuit_breaker::CircuitBreakerConfig,
    ) {
        self.state
            .provider_router
            .update_app_configs(app_type, config)
            .await;
    }

    /// 重置指定 Provider 的熔断器
    pub async fn reset_provider_circuit_breaker(&self, provider_id: &str, app_type: &str) {
        self.state
            .provider_router
            .reset_provider_breaker(provider_id, app_type)
            .await;
    }
}

/// 处理单个客户端连接。
///
/// - 首包 peek 有超时：一个字节都不发的连接不会永远占着任务；
/// - hyper 配置 timer + header_read_timeout：请求头读取超时，同时也是 keep-alive 空闲超时；
/// - 收到关闭信号（或发送端被 drop）后调用 `graceful_shutdown`，并继续驱动连接直至结束。
async fn serve_connection(
    stream: tokio::net::TcpStream,
    app: Router,
    header_read_timeout: Duration,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    // Peek raw TCP bytes to capture original header casing
    // before hyper parses (and lowercases) the header names.
    let peeked = {
        let peek = async {
            let mut peek_buf = vec![0u8; 8192];
            match tokio::time::timeout(header_read_timeout, stream.peek(&mut peek_buf)).await {
                Ok(Ok(n)) => {
                    let cases =
                        super::hyper_client::OriginalHeaderCases::from_raw_bytes(&peek_buf[..n]);
                    log::debug!(
                        "[ProxyServer] Peeked {} bytes, captured {} header casings",
                        n,
                        cases.cases.len()
                    );
                    Some(cases)
                }
                Ok(Err(e)) => {
                    log::debug!("[ProxyServer] peek failed (non-fatal): {e}");
                    Some(super::hyper_client::OriginalHeaderCases::default())
                }
                Err(_) => {
                    log::debug!(
                        "[ProxyServer] no request bytes within {}s, closing connection",
                        header_read_timeout.as_secs_f32()
                    );
                    None
                }
            }
        };
        tokio::select! {
            cases = peek => cases,
            // 关闭信号（或发送端已 drop）：连接尚未发出请求，直接关闭
            _ = shutdown_rx.changed() => None,
        }
    };
    let Some(original_cases) = peeked else {
        return;
    };

    // service_fn 将 axum Router（tower::Service）桥接到 hyper
    let service = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
        let mut router = app.clone();
        let cases = original_cases.clone();
        async move {
            // 将 hyper::body::Incoming 转为 axum::body::Body，保留 extensions
            let (mut parts, body) = req.into_parts();

            // Insert our own header case map alongside hyper's internal one
            parts.extensions.insert(cases);

            let body = axum::body::Body::new(body);
            let axum_req = http::Request::from_parts(parts, body);
            <Router as tower::Service<http::Request<axum::body::Body>>>::call(&mut router, axum_req)
                .await
        }
    });

    let conn = hyper::server::conn::http1::Builder::new()
        .preserve_header_case(true)
        .timer(TokioTimer::new())
        .header_read_timeout(header_read_timeout)
        .serve_connection(TokioIo::new(stream), service);
    tokio::pin!(conn);

    let result = tokio::select! {
        result = conn.as_mut() => result,
        // 值变化或发送端被 drop（Err）都视为关闭
        _ = shutdown_rx.changed() => {
            conn.as_mut().graceful_shutdown();
            conn.as_mut().await
        }
    };

    if let Err(e) = result {
        // Connection reset / broken pipe 等在代理场景下很常见，debug 级别
        log::debug!("[{SRV}] connection error: {e}", SRV = log_srv::CONN_ERR);
    }
}

/// 后台等待在途连接结束；超过 `drain` 仍未结束的连接任务会被强制中止。
async fn drain_connections(mut conns: JoinSet<()>, drain: Duration) {
    let drained = tokio::time::timeout(drain, async { while conns.join_next().await.is_some() {} })
        .await
        .is_ok();

    if !drained {
        log::info!(
            "[ProxyServer] {} connection(s) still open {}s after stop, aborting",
            conns.len(),
            drain.as_secs_f32()
        );
        conns.abort_all();
        while conns.join_next().await.is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    // 所有用例都标 `#[serial]`：`start()` 会改写进程级的 CC Switch 代理端口
    // （`set_proxy_port`），与 http_client 中依赖该端口的测试共享状态。

    fn test_server(timeouts: Option<ServerTimeouts>) -> ProxyServer {
        let config = ProxyConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: 0,
            ..Default::default()
        };
        let db = Arc::new(Database::memory().expect("memory db"));
        let server = ProxyServer::new(config, db, None);
        match timeouts {
            Some(timeouts) => server.with_timeouts(timeouts),
            None => server,
        }
    }

    /// 读取一个完整的 HTTP/1.1 响应（响应头 + Content-Length 指定的响应体）。
    async fn read_response(stream: &mut TcpStream) -> String {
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
                    return String::from_utf8_lossy(&buf).into_owned();
                }
            }
            let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk))
                .await
                .expect("response within 5s")
                .expect("read response");
            assert!(n > 0, "connection closed before a full response arrived");
            buf.extend_from_slice(&chunk[..n]);
        }
    }

    /// 断言服务端在 `within` 内关闭连接（read 返回 0 / 连接被重置）。
    /// 关闭前收到的字节（例如超时响应）会被丢弃。
    async fn assert_closed_within(stream: &mut TcpStream, within: Duration) {
        let deadline = Instant::now() + within;
        let mut chunk = [0u8; 1024];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match tokio::time::timeout(remaining, stream.read(&mut chunk)).await {
                Ok(Ok(0)) | Ok(Err(_)) => return,
                Ok(Ok(_)) => continue,
                Err(_) => panic!("connection still open after {within:?}"),
            }
        }
    }

    async fn connect(info: &ProxyServerInfo) -> TcpStream {
        TcpStream::connect(("127.0.0.1", info.port))
            .await
            .expect("connect to proxy")
    }

    const HEALTH_REQUEST: &[u8] = b"GET /health HTTP/1.1\r\nHost: x\r\n\r\n";

    #[tokio::test]
    #[serial]
    async fn stop_closes_idle_keepalive_connection() {
        let server = test_server(None);
        let info = server.start().await.expect("start");

        let mut client = connect(&info).await;
        client.write_all(HEALTH_REQUEST).await.unwrap();
        let response = read_response(&mut client).await;
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");

        // 连接保持 keep-alive 空闲；stop 之后服务端必须主动关闭它
        let started = Instant::now();
        server.stop().await.expect("stop");
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_closed_within(&mut client, Duration::from_secs(2)).await;
    }

    #[tokio::test]
    #[serial]
    async fn silent_connection_is_closed_after_header_timeout() {
        let server = test_server(Some(ServerTimeouts {
            header_read: Duration::from_millis(200),
            drain: DRAIN_TIMEOUT,
        }));
        let info = server.start().await.expect("start");

        // 连上之后一个字节都不发
        let mut client = connect(&info).await;
        assert_closed_within(&mut client, Duration::from_secs(2)).await;

        server.stop().await.expect("stop");
    }

    #[tokio::test]
    #[serial]
    async fn idle_keepalive_closed_after_header_timeout() {
        let server = test_server(Some(ServerTimeouts {
            header_read: Duration::from_millis(200),
            drain: DRAIN_TIMEOUT,
        }));
        let info = server.start().await.expect("start");

        // 一个请求之后保持空闲：header_read 计时器同时充当 keep-alive 空闲超时
        let mut client = connect(&info).await;
        client.write_all(HEALTH_REQUEST).await.unwrap();
        let response = read_response(&mut client).await;
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert_closed_within(&mut client, Duration::from_secs(2)).await;

        server.stop().await.expect("stop");
    }

    #[tokio::test]
    #[serial]
    async fn stop_does_not_wait_for_in_flight_requests_and_drain_aborts_them() {
        let server = test_server(Some(ServerTimeouts {
            header_read: Duration::from_secs(10),
            drain: Duration::from_millis(300),
        }));
        let info = server.start().await.expect("start");

        // 在途请求：声明 100 字节请求体但只发 1 字节，handler 卡在读取请求体
        let mut client = connect(&info).await;
        client
            .write_all(
                b"POST /v1/messages HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
                  Content-Length: 100\r\n\r\n{",
            )
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;

        let started = Instant::now();
        server.stop().await.expect("stop");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "stop() waited {:?} for an in-flight request",
            started.elapsed()
        );

        // 在途请求不会自行结束：drain 超时（300ms）后连接被强制中止
        assert_closed_within(&mut client, Duration::from_secs(2)).await;
    }

    #[tokio::test]
    #[serial]
    async fn finished_connection_tasks_are_reaped() {
        let server = test_server(None);
        let info = server.start().await.expect("start");

        for _ in 0..5 {
            let mut client = connect(&info).await;
            client
                .write_all(b"GET /health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let response = read_response(&mut client).await;
            assert!(response.starts_with("HTTP/1.1 200"), "{response}");
            assert_closed_within(&mut client, Duration::from_secs(2)).await;
        }

        let deadline = Instant::now() + Duration::from_secs(2);
        while server.tracked_connection_count() > 0 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(server.tracked_connection_count(), 0);

        server.stop().await.expect("stop");
    }

    #[tokio::test]
    #[serial]
    async fn server_can_restart_on_the_same_port_after_stop() {
        let server = test_server(None);
        let info = server.start().await.expect("start");
        server.stop().await.expect("stop");

        let config = ProxyConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: info.port,
            ..Default::default()
        };
        let db = Arc::new(Database::memory().expect("memory db"));
        let restarted = ProxyServer::new(config, db, None);
        let restarted_info = restarted.start().await.expect("rebind the same port");
        assert_eq!(restarted_info.port, info.port);
        restarted.stop().await.expect("stop");
    }

    #[tokio::test]
    #[serial]
    async fn malformed_json_request_gets_400() {
        let server = test_server(None);
        let info = server.start().await.expect("start");

        let body = b"{not json";
        let mut client = connect(&info).await;
        let request = format!(
            "POST /v1/messages HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n",
            body.len()
        );
        client.write_all(request.as_bytes()).await.unwrap();
        client.write_all(body).await.unwrap();
        let response = read_response(&mut client).await;
        assert!(response.starts_with("HTTP/1.1 400"), "{response}");

        server.stop().await.expect("stop");
    }
}
