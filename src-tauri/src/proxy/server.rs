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
    caller_auth,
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
    routing::{any, get, post},
    Router,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, RwLock};
use tokio::task::JoinHandle;

/// How long a client may take to send the full request head before the
/// connection is closed (slowloris protection).
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Serve one accepted TCP connection with the proxy router.
///
/// Request bodies are bounded by the handlers (`request_body::read_body_limited`);
/// the request head is bounded by `header_read_timeout`.
async fn serve_proxy_connection(
    stream: tokio::net::TcpStream,
    app: Router,
    header_read_timeout: Duration,
) {
    // Peek raw TCP bytes to capture original header casing
    // before hyper parses (and lowercases) the header names.
    let original_cases = {
        let mut peek_buf = vec![0u8; 8192];
        // `peek` waits for the first bytes; bound it too, otherwise a client that
        // connects and never sends anything would hold the connection forever.
        let peeked =
            match tokio::time::timeout(header_read_timeout, stream.peek(&mut peek_buf)).await {
                Ok(result) => result,
                Err(_) => {
                    log::debug!("[ProxyServer] closing idle connection: no request head received");
                    return;
                }
            };
        match peeked {
            Ok(n) => {
                let cases =
                    super::hyper_client::OriginalHeaderCases::from_raw_bytes(&peek_buf[..n]);
                log::debug!(
                    "[ProxyServer] Peeked {} bytes, captured {} header casings",
                    n,
                    cases.cases.len()
                );
                cases
            }
            Err(e) => {
                log::debug!("[ProxyServer] peek failed (non-fatal): {e}");
                super::hyper_client::OriginalHeaderCases::default()
            }
        }
    };

    // service_fn 将 axum Router（tower_service::Service）桥接到 hyper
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
            <Router as tower_service::Service<http::Request<axum::body::Body>>>::call(
                &mut router,
                axum_req,
            )
            .await
        }
    });

    if let Err(e) = hyper::server::conn::http1::Builder::new()
        .preserve_header_case(true)
        .timer(TokioTimer::new())
        .header_read_timeout(header_read_timeout)
        .serve_connection(TokioIo::new(stream), service)
        .await
    {
        // Connection reset / broken pipe 等在代理场景下很常见，debug 级别
        log::debug!("[{SRV}] connection error: {e}", SRV = log_srv::CONN_ERR);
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
        }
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
        let handle = tokio::spawn(async move {
            let mut shutdown_rx = shutdown_rx;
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

                        let app = app.clone();
                        tokio::spawn(serve_proxy_connection(stream, app, HEADER_READ_TIMEOUT));
                    }
                    _ = &mut shutdown_rx => {
                        break;
                    }
                }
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
            // Host/Origin 校验 + 调用方 token 认证（/health 除外），见 caller_auth 模块文档
            .layer(axum::middleware::from_fn_with_state(
                caller_auth::AccessGuard {
                    state: self.state.clone(),
                    loopback_bind: caller_auth::is_loopback_bind(&self.config.listen_address),
                },
                caller_auth::access_guard,
            ))
            .with_state(self.state.clone())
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
    pub fn failover_switch_manager(&self) -> Arc<FailoverSwitchManager> {
        self.state.failover_manager.clone()
    }

    pub async fn reset_provider_circuit_breaker(&self, provider_id: &str, app_type: &str) {
        self.state
            .provider_router
            .reset_provider_breaker(provider_id, app_type)
            .await;
    }

    /// Live breaker state of one provider (None if it has not served traffic yet).
    pub async fn get_circuit_breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<super::circuit_breaker::CircuitBreakerStats> {
        self.state
            .provider_router
            .get_circuit_breaker_stats(provider_id, app_type)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    /// Accept connections on an ephemeral port and serve them like the real accept loop.
    async fn spawn_test_server(header_read_timeout: Duration) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let db = Arc::new(Database::memory().expect("memory db"));
        crate::proxy::caller_auth::set_allow_unauthenticated(&db, true).unwrap();
        let app = ProxyServer::new(ProxyConfig::default(), db, None).build_router();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve_proxy_connection(
                    stream,
                    app.clone(),
                    header_read_timeout,
                ));
            }
        });
        addr
    }

    async fn read_until_close(stream: &mut TcpStream, within: Duration) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        tokio::time::timeout(within, async {
            loop {
                match stream.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => out.extend_from_slice(&buf[..n]),
                }
            }
        })
        .await
        .ok()
        .map(|_| out)
    }

    #[tokio::test]
    async fn oversized_body_gets_413_without_reading_it() {
        let addr = spawn_test_server(Duration::from_secs(5)).await;
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let declared = crate::proxy::request_body::MAX_PROXY_BODY_BYTES + 1;
        // Compat mode lets the unauthenticated request reach the handler's body read.
        let head = format!(
            "POST /v1/messages HTTP/1.1\r\nHost: 127.0.0.1\r\nx-api-key: anything\r\nContent-Type: application/json\r\nContent-Length: {declared}\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(b"{\"model\":").await.unwrap();

        let mut buf = vec![0u8; 1024];
        let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf))
            .await
            .expect("server should answer before the body is sent")
            .unwrap();
        let response = String::from_utf8_lossy(&buf[..n]);
        assert!(
            response.starts_with("HTTP/1.1 413"),
            "unexpected response: {response}"
        );
    }

    #[tokio::test]
    async fn partial_headers_connection_is_closed_after_header_timeout() {
        let addr = spawn_test_server(Duration::from_millis(300)).await;
        let mut stream = TcpStream::connect(addr).await.unwrap();
        // Request line and one header, but never the terminating blank line.
        stream
            .write_all(b"POST /v1/messages HTTP/1.1\r\nHost: 127.0.0.1\r\n")
            .await
            .unwrap();
        let closed = read_until_close(&mut stream, Duration::from_secs(5)).await;
        assert!(
            closed.is_some(),
            "connection with partial headers must be closed"
        );
    }

    #[tokio::test]
    async fn silent_connection_is_closed_after_header_timeout() {
        let addr = spawn_test_server(Duration::from_millis(300)).await;
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let closed = read_until_close(&mut stream, Duration::from_secs(5)).await;
        assert!(closed.is_some(), "idle connection must be closed");
    }

    #[tokio::test]
    async fn health_still_served() {
        let addr = spawn_test_server(Duration::from_secs(5)).await;
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let response = read_until_close(&mut stream, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&response).starts_with("HTTP/1.1 200"));
    }

    // ==================== CCS-023: caller auth + Host/Origin guard ====================

    use crate::provider::Provider;
    use crate::proxy::test_harness::{MockUpstream, Reply};

    /// Mock upstream that counts requests and answers 200 with an Anthropic message.
    async fn spawn_counting_upstream() -> MockUpstream {
        let body = r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-test","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}"#;
        MockUpstream::always(Reply::json(200, body)).await
    }

    struct GuardFixture {
        router: Router,
        db: Arc<Database>,
        state: ProxyState,
        upstream: MockUpstream,
        _home: crate::test_support::TestHome,
    }

    async fn guard_fixture(listen_address: &str, port: u16) -> GuardFixture {
        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let _ = rustls::crypto::ring::default_provider().install_default();
        let upstream = spawn_counting_upstream().await;
        let db = Arc::new(Database::memory().expect("memory db"));
        let provider = Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            serde_json::json!({"env": {
                "ANTHROPIC_BASE_URL": upstream.url(),
                "ANTHROPIC_API_KEY": "sk-upstream"
            }}),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db.set_current_provider("claude", "p1").unwrap();
        let config = ProxyConfig {
            listen_address: listen_address.to_string(),
            listen_port: port,
            ..ProxyConfig::default()
        };
        let server = ProxyServer::new(config, db.clone(), None);
        server.state.status.write().await.port = port;
        GuardFixture {
            router: server.build_router(),
            db,
            state: server.state.clone(),
            upstream,
            _home: home,
        }
    }

    fn messages_request(host: &str, extra: &[(&str, &str)]) -> http::Request<axum::body::Body> {
        let mut builder = http::Request::builder()
            .method("POST")
            .uri("/v1/messages")
            .header("host", host)
            .header("content-type", "application/json");
        for (name, value) in extra {
            builder = builder.header(*name, *value);
        }
        let body = serde_json::json!({
            "model": "claude-test",
            "max_tokens": 8,
            "messages": [{"role": "user", "content": "hi"}]
        });
        builder
            .body(axum::body::Body::from(body.to_string()))
            .unwrap()
    }

    async fn status_of(router: &Router, request: http::Request<axum::body::Body>) -> u16 {
        // axum's Router is always ready, so calling it directly matches `oneshot`.
        let mut router = router.clone();
        <Router as tower_service::Service<http::Request<axum::body::Body>>>::call(
            &mut router,
            request,
        )
        .await
        .unwrap()
        .status()
        .as_u16()
    }

    fn token(db: &Database) -> String {
        crate::proxy::caller_auth::get_or_create_token(db).unwrap()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn cross_site_origin_is_403_and_never_reaches_upstream() {
        let fx = guard_fixture("127.0.0.1", 15721).await;
        let token = token(&fx.db);
        for extra in [
            vec![
                ("origin", "https://evil.example"),
                ("x-api-key", token.as_str()),
            ],
            vec![
                ("sec-fetch-site", "cross-site"),
                ("x-api-key", token.as_str()),
            ],
        ] {
            let status = status_of(&fx.router, messages_request("127.0.0.1:15721", &extra)).await;
            assert_eq!(status, 403);
        }
        assert_eq!(fx.upstream.hits(), 0);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn loopback_bind_rejects_foreign_host_and_accepts_loopback_names() {
        let fx = guard_fixture("127.0.0.1", 15721).await;
        let token = token(&fx.db);
        let auth = [("x-api-key", token.as_str())];
        for bad in [
            "attacker.example:15721",
            "evil.example:15721",
            "127.0.0.1:1",
        ] {
            assert_eq!(
                status_of(&fx.router, messages_request(bad, &auth)).await,
                403
            );
        }
        assert_eq!(fx.upstream.hits(), 0);
        for good in ["127.0.0.1:15721", "localhost:15721", "[::1]:15721"] {
            assert_eq!(
                status_of(&fx.router, messages_request(good, &auth)).await,
                200,
                "{good} should be accepted"
            );
        }
        assert_eq!(fx.upstream.hits(), 3);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn llm_routes_require_caller_token_and_health_stays_open() {
        let fx = guard_fixture("0.0.0.0", 15721).await;
        let token = token(&fx.db);
        let host = "192.168.1.20:15721";

        assert_eq!(
            status_of(&fx.router, messages_request(host, &[])).await,
            401
        );
        let wrong = [("x-api-key", "PROXY_MANAGED")];
        assert_eq!(
            status_of(&fx.router, messages_request(host, &wrong)).await,
            401
        );
        assert_eq!(fx.upstream.hits(), 0, "rejected before upstream");

        let bearer = format!("Bearer {token}");
        for auth in [
            [("x-api-key", token.as_str())],
            [("authorization", bearer.as_str())],
            [("x-cc-switch-token", token.as_str())],
        ] {
            assert_eq!(
                status_of(&fx.router, messages_request(host, &auth)).await,
                200
            );
        }
        assert_eq!(fx.upstream.hits(), 3);

        let health = http::Request::builder()
            .uri("/health")
            .header("host", "anything.example")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(status_of(&fx.router, health).await, 200);
    }

    /// CCS-208: the guard keeps the token in memory, and a rotation still takes
    /// effect on the next request.
    #[tokio::test]
    #[serial_test::serial]
    async fn rotated_token_takes_effect_on_next_request() {
        let fx = guard_fixture("127.0.0.1", 15721).await;
        let host = "127.0.0.1:15721";
        let old = token(&fx.db);
        assert_eq!(
            status_of(&fx.router, messages_request(host, &[("x-api-key", &old)])).await,
            200
        );

        let new = crate::proxy::caller_auth::rotate_token(&fx.db).unwrap();
        assert_eq!(
            status_of(&fx.router, messages_request(host, &[("x-api-key", &old)])).await,
            401
        );
        assert_eq!(
            status_of(&fx.router, messages_request(host, &[("x-api-key", &new)])).await,
            200
        );

        // Turning the compatibility flag on is picked up the same way.
        crate::proxy::caller_auth::set_allow_unauthenticated(&fx.db, true).unwrap();
        assert_eq!(
            status_of(&fx.router, messages_request(host, &[])).await,
            200
        );
    }

    async fn wait_for_health_row(db: &Database, provider_id: &str) {
        for _ in 0..500 {
            let rows: i64 = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM provider_health WHERE provider_id = ?1",
                    [provider_id],
                    |row| row.get(0),
                )
                .unwrap();
            if rows > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no provider_health row for {provider_id}");
    }

    /// Snapshot rebuilds and caller-auth loads so far: both read SQLite.
    fn cache_reloads(state: &ProxyState) -> (usize, usize) {
        (
            state.provider_router.snapshot_build_count(),
            state.provider_router.caller_auth_load_count(),
        )
    }

    /// CCS-208 / CCS-125: once the caller token and the configuration are in
    /// memory, a proxied request runs no SQLite statement. The CCS-125 target is
    /// at most 3 statements before the upstream call with failover on.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial_test::serial]
    async fn steady_state_requests_run_no_sqlite_statements() {
        use crate::proxy::test_harness::SqlActivity;
        const CCS_125_TARGET: usize = 3;

        let fx = guard_fixture("127.0.0.1", 15721).await;
        fx.db.set_auto_failover_flag("claude", true).unwrap();
        fx.db.add_to_failover_queue("claude", "p1").unwrap();
        crate::settings::set_current_provider(&crate::app_config::AppType::Claude, Some("p1"))
            .unwrap();
        // Usage rows are written after the response (CCS-209); this measures the request path.
        fx.state.config.write().await.enable_logging = false;
        let token = token(&fx.db);
        let auth = [("x-api-key", token.as_str())];
        let host = "127.0.0.1:15721";
        let activity = SqlActivity::attach(&fx.db);

        for _attempt in 0..5 {
            // The first request after a change loads the token and the configuration,
            // and the first success writes provider_health once.
            assert_eq!(
                status_of(&fx.router, messages_request(host, &auth)).await,
                200
            );
            wait_for_health_row(&fx.db, "p1").await;
            let warm_up = activity.take();
            assert!(
                warm_up.iter().any(|entry| entry == "READ provider_health"),
                "the authorizer records statements: {warm_up:?}"
            );
            // Other tests change the process-wide counters at any time. Read them
            // before a second warm-up, which reloads whatever changed until then,
            // so any change that could reach the measured requests is seen below.
            let generation = crate::proxy::config_snapshot::generation();
            let health_epoch = crate::database::provider_health_epoch();
            assert_eq!(
                status_of(&fx.router, messages_request(host, &auth)).await,
                200
            );
            activity.take();
            // A cache can also reload without a generation change: the snapshot's
            // age limit, or another test switching the process-wide current provider.
            let reloads = cache_reloads(&fx.state);

            let mut per_request = Vec::new();
            let mut entries = Vec::new();
            for _ in 0..3 {
                assert_eq!(
                    status_of(&fx.router, messages_request(host, &auth)).await,
                    200
                );
                let request_entries = activity.take();
                per_request.push(SqlActivity::statements(&request_entries));
                entries.extend(request_entries);
            }
            if crate::proxy::config_snapshot::generation() != generation
                || crate::database::provider_health_epoch() != health_epoch
                || cache_reloads(&fx.state) != reloads
            {
                // The caches reloaded meanwhile (another test changed a database).
                continue;
            }
            assert!(
                per_request.iter().all(|&count| count <= CCS_125_TARGET),
                "{per_request:?}: {entries:?}"
            );
            assert_eq!(per_request, vec![0, 0, 0], "{entries:?}");
            return;
        }
        panic!("the configuration kept changing during the measurement");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn compat_setting_allows_unauthenticated_local_callers() {
        let fx = guard_fixture("127.0.0.1", 15721).await;
        crate::proxy::caller_auth::set_allow_unauthenticated(&fx.db, true).unwrap();
        let status = status_of(
            &fx.router,
            messages_request("127.0.0.1:15721", &[("x-api-key", "PROXY_MANAGED")]),
        )
        .await;
        assert_eq!(status, 200);
        // Origin / Host checks still apply in compat mode.
        let status = status_of(
            &fx.router,
            messages_request("127.0.0.1:15721", &[("origin", "https://evil.example")]),
        )
        .await;
        assert_eq!(status, 403);
    }
}
