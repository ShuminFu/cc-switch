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
use hyper_util::rt::TokioIo;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{oneshot, RwLock};
use tokio::task::JoinHandle;

/// Where the Codex Chat bridge persists its tool-call history.
fn codex_chat_history_path() -> std::path::PathBuf {
    crate::config::get_app_config_dir().join("codex_chat_history.json")
}

/// How often the Codex Chat history is flushed to disk while running.
const CODEX_HISTORY_FLUSH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

/// 读取请求头的最长时间
const HEADER_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// 停止服务时等待 in-flight 连接完成的最长时间
const CONNECTION_DRAIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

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

impl ProxyState {
    /// Largest accepted request body (CCS-402), read per request so a changed
    /// setting applies without a restart (CCS-1315).
    pub fn max_request_body_bytes(&self) -> usize {
        super::ingress::current_max_request_body_bytes()
    }
}

/// 代理HTTP服务器
pub struct ProxyServer {
    config: ProxyConfig,
    state: ProxyState,
    shutdown_tx: Arc<RwLock<Option<oneshot::Sender<()>>>>,
    /// 服务器任务句柄，用于等待服务器实际关闭
    server_handle: Arc<RwLock<Option<JoinHandle<()>>>>,
    /// Connection caps of the accept loop (CCS-912).
    connection_limits: Arc<super::conn_limit::ConnectionLimiter>,
}

impl ProxyServer {
    pub fn new(
        config: ProxyConfig,
        db: Arc<Database>,
        app_handle: Option<tauri::AppHandle>,
    ) -> Self {
        Self::with_router(config, db, app_handle, None)
    }

    /// A server that keeps `router` — breakers, cooldowns, limits, latency,
    /// round-robin state and the seeded spend counters — when it replaces
    /// one whose listen address changed (CCS-1315); `None` builds a new one.
    pub fn with_router(
        config: ProxyConfig,
        db: Arc<Database>,
        app_handle: Option<tauri::AppHandle>,
        router: Option<Arc<ProviderRouter>>,
    ) -> Self {
        // 创建共享的 ProviderRouter（熔断器状态将跨所有请求保持）
        let provider_router = router.unwrap_or_else(|| Arc::new(ProviderRouter::new(db.clone())));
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
            codex_chat_history: Arc::new(CodexChatHistoryStore::load_from_file(
                &codex_chat_history_path(),
            )),
            app_handle,
            failover_manager,
        };

        Self {
            config,
            state,
            shutdown_tx: Arc::new(RwLock::new(None)),
            server_handle: Arc::new(RwLock::new(None)),
            connection_limits: Arc::new(Default::default()),
        }
    }

    /// Replaces the connection caps (tests use small ones).
    #[cfg(test)]
    pub(crate) fn set_connection_limits(&mut self, global: usize, per_peer: usize) {
        self.connection_limits =
            Arc::new(super::conn_limit::ConnectionLimiter::new(global, per_peer));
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

        // CCS-401 / CCS-711: a non-loopback bind exposes the user's upstream
        // keys to the network. It is allowed only while an enabled inbound
        // key exists; every non-local caller must then present one.
        super::inbound_keys::reload(&self.state.db);
        if !super::ingress::is_loopback_bind(addr.ip()) && !super::inbound_keys::has_enabled_keys()
        {
            return Err(ProxyError::BindFailed(format!(
                "refusing to listen on non-loopback address {}: binding to the network \
                 requires an enabled inbound API key; create one or use 127.0.0.1",
                addr.ip()
            )));
        }

        // 创建关闭通道
        let (shutdown_tx, shutdown_rx) = oneshot::channel();

        // 绑定监听器
        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|e| ProxyError::BindFailed(e.to_string()))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| ProxyError::BindFailed(e.to_string()))?;
        let actual_port = local_addr.port();

        // 构建路由（访问控制需要实际监听端口）
        let app = self.build_router(addr.ip(), actual_port);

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
        let limits = self.connection_limits.clone();
        let handle = tokio::spawn(async move {
            let mut shutdown_rx = shutdown_rx;
            // 跟踪所有活动连接，停止时优雅排空（等待 in-flight 请求完成）
            let graceful = hyper_util::server::graceful::GracefulShutdown::new();
            // 主动健康探测（受设置开关控制），随服务器一起停止
            let prober = super::health_probe::spawn(state.clone());
            // CCS-1307: quotas and balances are polled while the proxy runs.
            let quota_poller = super::quota_poller::spawn(state.provider_router.clone());
            let mut history_flush = tokio::time::interval(CODEX_HISTORY_FLUSH_INTERVAL);
            history_flush.tick().await;
            loop {
                tokio::select! {
                    result = listener.accept() => {
                        let (stream, remote_addr) = match result {
                            Ok(v) => v,
                            Err(e) => {
                                log::error!("[{SRV}] accept 失败: {e}", SRV = log_srv::ACCEPT_ERR);
                                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                                continue;
                            }
                        };

                        // CCS-912: global and per-peer connection caps.
                        let permit = match limits.try_acquire(remote_addr.ip()) {
                            Ok(permit) => permit,
                            Err(refused) => {
                                if super::conn_limit::should_log_refusal() {
                                    log::warn!(
                                        "[{SRV}] refused a connection from {}: {refused:?} connection cap reached",
                                        remote_addr.ip(),
                                        SRV = log_srv::ACCEPT_ERR
                                    );
                                }
                                drop(stream);
                                continue;
                            }
                        };
                        let app = app.clone();
                        let watcher = graceful.watcher();
                        tokio::spawn(async move {
                            let _permit = permit;
                            // 按请求捕获客户端请求头的原始大小写（keep-alive 下每个请求各自独立）
                            let case_queue: super::header_case_tap::CaseQueue = Default::default();
                            let stream = super::header_case_tap::HeaderCaseTap::new(stream, case_queue.clone());

                            // service_fn 将 axum Router（tower::Service）桥接到 hyper
                            let service = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                                let mut router = app.clone();
                                // hyper 在调用 service 前已读完该请求的头部，因此队首即为本请求的大小写
                                let cases = case_queue
                                    .lock()
                                    .ok()
                                    .and_then(|mut q| q.pop_front())
                                    .unwrap_or_default();
                                async move {
                                    // 将 hyper::body::Incoming 转为 axum::body::Body，保留 extensions
                                    let (mut parts, body) = req.into_parts();

                                    // Insert our own header case map alongside hyper's internal one
                                    parts.extensions.insert(cases);
                                    parts.extensions.insert(super::ingress::PeerAddr(remote_addr));

                                    let body = axum::body::Body::new(body);
                                    let axum_req = http::Request::from_parts(parts, body);
                                    <Router as tower::Service<http::Request<axum::body::Body>>>::call(&mut router, axum_req).await
                                }
                            });

                            // header_read_timeout：防止慢速/空闲客户端长期占用连接（slowloris）
                            let conn = hyper::server::conn::http1::Builder::new()
                                .preserve_header_case(true)
                                .timer(hyper_util::rt::TokioTimer::new())
                                .header_read_timeout(HEADER_READ_TIMEOUT)
                                .serve_connection(TokioIo::new(stream), service);
                            if let Err(e) = watcher.watch(conn).await
                            {
                                // Connection reset / broken pipe 等在代理场景下很常见，debug 级别
                                log::debug!("[{SRV}] connection error: {e}", SRV = log_srv::CONN_ERR);
                            }
                        });
                    }
                    _ = history_flush.tick() => {
                        state
                            .codex_chat_history
                            .save_to_file_if_dirty(&codex_chat_history_path())
                            .await;
                    }
                    _ = &mut shutdown_rx => {
                        break;
                    }
                }
            }

            prober.abort();
            quota_poller.abort();

            // 停止接受新连接后，通知现有连接在当前请求完成后关闭，并限时等待
            drop(listener);
            tokio::select! {
                _ = graceful.shutdown() => {
                    log::info!("[{}] 所有连接已优雅关闭", log_srv::STOPPED);
                }
                _ = tokio::time::sleep(CONNECTION_DRAIN_TIMEOUT) => {
                    log::warn!(
                        "[{}] 等待连接关闭超时（{}秒），剩余连接将被丢弃",
                        log_srv::STOP_TIMEOUT,
                        CONNECTION_DRAIN_TIMEOUT.as_secs()
                    );
                }
            }

            state
                .codex_chat_history
                .save_to_file_if_dirty(&codex_chat_history_path())
                .await;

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

        // 2. 等待服务器任务结束（包含连接排空时间，带超时保护）
        if let Some(handle) = self.server_handle.write().await.take() {
            match tokio::time::timeout(
                CONNECTION_DRAIN_TIMEOUT + std::time::Duration::from_secs(2),
                handle,
            )
            .await
            {
                Ok(Ok(())) => {
                    log::info!("[{}] 代理服务器已完全停止", log_srv::STOPPED);
                    Ok(())
                }
                Ok(Err(e)) => {
                    log::warn!("[{}] 代理服务器任务异常终止: {e}", log_srv::TASK_ERROR);
                    Err(ProxyError::StopFailed(e.to_string()))
                }
                Err(_) => {
                    log::warn!("[{}] 代理服务器停止超时，强制继续", log_srv::STOP_TIMEOUT);
                    Err(ProxyError::StopTimeout)
                }
            }
        } else {
            Ok(())
        }
    }

    pub async fn get_status(&self) -> ProxyStatus {
        let mut status = self.state.status.read().await.clone();
        // CCS-1108: request counters live in atomics.
        status.live.clone().fill(&mut status);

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

    fn build_router(&self, ip: std::net::IpAddr, port: u16) -> Router {
        let ingress = Arc::new(super::ingress::Ingress {
            // CCS-1315: the body limit is read per request.
            policy: super::ingress::AccessPolicy::for_listener(ip, port),
            // CCS-1308: inbound keys' own limits live in the shared registry.
            limits: self.state.provider_router.limits().clone(),
        });
        Router::new()
            // 健康检查
            .route("/health", get(handlers::health_check))
            .route("/status", get(handlers::get_status))
            // Prometheus exposition, opt-in and loopback-only (CCS-707)
            .route("/metrics", get(handlers::handle_metrics))
            // Claude API (支持带前缀和不带前缀两种格式)
            .route("/v1/messages", post(handlers::handle_messages))
            .route("/claude/v1/messages", post(handlers::handle_messages))
            // Token counting (CCS-709): passthrough or local estimate
            .route(
                "/v1/messages/count_tokens",
                post(handlers::handle_count_tokens),
            )
            .route(
                "/claude/v1/messages/count_tokens",
                post(handlers::handle_count_tokens),
            )
            .route(
                "/claude-desktop/v1/messages/count_tokens",
                post(handlers::handle_claude_desktop_count_tokens),
            )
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
            // 提取器（Bytes/Json）的上限；handler 直接读 body 时由 read_limited_body 限制
            // No handler uses a body extractor; this only bounds one added
            // later. Handlers read bodies with the limit configured now.
            .layer(DefaultBodyLimit::max(self.state.max_request_body_bytes()))
            .layer(axum::middleware::from_fn(super::trace::middleware))
            // CCS-401: runs before tracing/inspection so rejected requests are
            // never buffered or recorded.
            .layer(axum::middleware::from_fn_with_state(
                ingress,
                super::ingress::middleware,
            ))
            .with_state(self.state.clone())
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

    /// The shared router (routing snapshot, writer, breakers).
    pub(crate) fn provider_router(&self) -> Arc<ProviderRouter> {
        self.state.provider_router.clone()
    }

    /// 读取指定 Provider 的熔断器状态（未创建则为 None）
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

    /// 列出某应用全部熔断器状态
    pub async fn list_circuit_breaker_stats(
        &self,
        app_type: &str,
    ) -> Vec<(String, super::circuit_breaker::CircuitBreakerStats)> {
        self.state
            .provider_router
            .list_circuit_breaker_stats(app_type)
            .await
    }

    /// Clears the in-memory routing state of a deleted provider (CCS-1003).
    pub async fn forget_provider(&self, app_type: &str, provider_id: &str) {
        self.state
            .provider_router
            .forget_provider(app_type, provider_id)
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(address: &str) -> ProxyServer {
        let config = ProxyConfig {
            listen_address: address.to_string(),
            listen_port: 0,
            ..ProxyConfig::default()
        };
        ProxyServer::new(config, Arc::new(Database::memory().unwrap()), None)
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn start_serves_health_and_stop_shuts_down() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let server = server("127.0.0.1");
        let info = server.start().await.expect("start");
        assert!(info.port > 0);
        let status = server.get_status().await;
        assert!(status.running);
        assert_eq!(status.port, info.port);

        let resp = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://127.0.0.1:{}/health", info.port))
            .send()
            .await
            .expect("health request");
        assert!(resp.status().is_success());

        server.set_active_target("claude", "p1", "Provider 1").await;
        let status = server.get_status().await;
        assert_eq!(status.active_targets.len(), 1);
        assert_eq!(status.active_targets[0].provider_id, "p1");

        // Second start is rejected while running.
        assert!(matches!(
            server.start().await,
            Err(ProxyError::AlreadyRunning)
        ));
        server.stop().await.expect("stop");
        // Stopping twice reports NotRunning.
        assert!(matches!(server.stop().await, Err(ProxyError::NotRunning)));
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn non_loopback_bind_is_refused_without_inbound_keys() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        for address in ["0.0.0.0", "192.0.2.1"] {
            let server = server(address);
            match server.start().await {
                Err(ProxyError::BindFailed(message)) => {
                    assert!(message.contains("non-loopback"), "{message}")
                }
                other => panic!(
                    "{address}: expected BindFailed, got {:?}",
                    other.map(|_| ())
                ),
            }
            assert!(matches!(server.stop().await, Err(ProxyError::NotRunning)));
        }
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    /// CCS-912: a connection beyond the cap is closed right after accept,
    /// and a slot frees up when an open connection closes.
    #[tokio::test]
    #[serial_test::serial]
    async fn connections_beyond_the_cap_are_refused() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let mut server = server("127.0.0.1");
        server.set_connection_limits(2, 2);
        let info = server.start().await.expect("start");
        let addr = format!("127.0.0.1:{}", info.port);

        let first = tokio::net::TcpStream::connect(&addr).await.unwrap();
        let second = tokio::net::TcpStream::connect(&addr).await.unwrap();
        // Give the accept loop time to take both slots.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let mut third = tokio::net::TcpStream::connect(&addr).await.unwrap();
        let _ = third
            .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await;
        let mut buf = [0u8; 64];
        let read = tokio::time::timeout(std::time::Duration::from_secs(5), third.read(&mut buf))
            .await
            .expect("the refused connection is closed, not left hanging");
        assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");

        drop(first);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let mut fourth = tokio::net::TcpStream::connect(&addr).await.unwrap();
        fourth
            .write_all(
                format!(
                    "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
                    info.port
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut response = Vec::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            fourth.read_to_end(&mut response),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(String::from_utf8_lossy(&response).starts_with("HTTP/1.1 200"));

        drop(second);
        server.stop().await.expect("stop");
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    /// CCS-1315 AC: a changed body limit applies to the running listener
    /// without a restart.
    #[tokio::test]
    #[serial_test::serial]
    async fn body_limit_changes_apply_without_a_restart() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        crate::settings::reload_settings().expect("reload settings");
        let set_limit = |mb: Option<u32>| {
            let mut settings = crate::settings::get_settings();
            settings.proxy_max_request_body_mb = mb;
            crate::settings::update_settings(settings).expect("update settings");
        };
        set_limit(Some(4));
        let server = server("127.0.0.1");
        let info = server.start().await.expect("start");
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let body = format!(
            "{{\"model\":\"m\",\"messages\":[{{\"role\":\"user\",\"content\":\"{}\"}}]}}",
            "x".repeat(2 * 1024 * 1024)
        );
        let post = || {
            client
                .post(format!("http://127.0.0.1:{}/v1/messages", info.port))
                .header("content-type", "application/json")
                .body(body.clone())
                .send()
        };
        let status = post().await.unwrap().status().as_u16();
        assert_ne!(status, 413, "2 MB fits the 4 MB limit");

        set_limit(Some(1));
        assert_eq!(server.state.max_request_body_bytes(), 1024 * 1024);
        assert_eq!(post().await.unwrap().status().as_u16(), 413);

        set_limit(None);
        assert_ne!(post().await.unwrap().status().as_u16(), 413);
        server.stop().await.expect("stop");
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    /// CCS-1315: a server built with an existing router keeps its state.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_replacement_server_keeps_the_router() {
        let db = Arc::new(Database::memory().unwrap());
        let first = ProxyServer::new(ProxyConfig::default(), db.clone(), None);
        let router = first.provider_router();
        router
            .set_cooldown(
                "p1",
                "claude",
                std::time::Duration::from_secs(60),
                crate::proxy::routing::cooldown::CooldownKind::RateLimited,
                "test".into(),
            )
            .await;
        let second =
            ProxyServer::with_router(ProxyConfig::default(), db, None, Some(router.clone()));
        assert!(Arc::ptr_eq(&second.provider_router(), &router));
        assert_eq!(second.provider_router().list_cooldowns("claude").len(), 1);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn invalid_listen_address_fails_to_bind() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let server = server("not an address");
        assert!(matches!(
            server.start().await,
            Err(ProxyError::BindFailed(_))
        ));
        // A failed start leaves the server stopped.
        assert!(matches!(server.stop().await, Err(ProxyError::NotRunning)));
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}
