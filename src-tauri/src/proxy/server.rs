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
    /// SEC-09: accepted-token cache and per-peer backoff for the request guard
    pub guard: Arc<super::request_guard::GuardState>,
    /// SEC-09: port of the running LAN HTTPS listener (0 = not running);
    /// while it runs, other devices must use it.
    pub lan_tls_port: Arc<std::sync::atomic::AtomicU16>,
}

/// SEC-09: a TLS client gets this long to finish its handshake.
const TLS_HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Marks requests that arrived over the LAN TLS listener (SEC-09).
#[derive(Debug, Clone, Copy)]
pub struct ViaTls;

/// Accept on `listener`, or wait forever when there is none.
async fn accept_optional(
    listener: Option<&tokio::net::TcpListener>,
) -> std::io::Result<(tokio::net::TcpStream, SocketAddr)> {
    match listener {
        Some(listener) => listener.accept().await,
        None => std::future::pending().await,
    }
}

/// Serve one accepted connection (plain TCP or TLS) until it closes or the
/// server stops.
async fn serve_connection<S>(
    stream: S,
    remote_addr: SocketAddr,
    via_tls: bool,
    app: Router,
    mut conn_shutdown: tokio::sync::watch::Receiver<bool>,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    // FIX-32: capture each request's original header casing
    // (not just the first one on the connection) from the
    // bytes hyper reads, before it lowercases the names.
    let tracker = std::sync::Arc::new(std::sync::Mutex::new(
        super::header_case_tap::HeadTracker::default(),
    ));
    let io = super::header_case_tap::TapIo::new(stream, tracker.clone());

    // service_fn 将 axum Router（tower::Service）桥接到 hyper
    let service = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
        let mut router = app.clone();
        let cases = super::header_case_tap::lock_tracker(&tracker).next_request();
        async move {
            // 将 hyper::body::Incoming 转为 axum::body::Body，保留 extensions
            let (mut parts, body) = req.into_parts();

            // Insert our own header case map alongside hyper's internal one
            parts.extensions.insert(cases);
            // FEAT-03：记录对端地址，供请求守卫区分本机 / 局域网客户端
            parts
                .extensions
                .insert(super::request_guard::PeerAddr(remote_addr));
            if via_tls {
                parts.extensions.insert(ViaTls);
            }

            let body = axum::body::Body::new(body);
            let axum_req = http::Request::from_parts(parts, body);
            <Router as tower::Service<http::Request<axum::body::Body>>>::call(&mut router, axum_req)
                .await
        }
    });

    let conn = hyper::server::conn::http1::Builder::new()
        .preserve_header_case(true)
        .serve_connection(TokioIo::new(io), service);
    tokio::pin!(conn);
    let finished = tokio::select! {
        result = conn.as_mut() => Some(result),
        _ = async {
            // Err only if the server task is gone: stop as well.
            let _ = conn_shutdown.wait_for(|stop| *stop).await;
        } => None,
    };
    let result = match finished {
        Some(result) => result,
        None => {
            // Finish the in-flight request, then close.
            conn.as_mut().graceful_shutdown();
            conn.as_mut().await
        }
    };
    if let Err(e) = result {
        // Connection reset / broken pipe 等在代理场景下很常见，debug 级别
        log::debug!("[{SRV}] connection error: {e}", SRV = log_srv::CONN_ERR);
    }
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
            guard: Arc::new(super::request_guard::GuardState::default()),
            lan_tls_port: Arc::new(std::sync::atomic::AtomicU16::new(0)),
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
                .map_err(|e| ProxyError::BindFailed(crate::tr!("proxy.invalidAddress", e)))?;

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

        // SEC-09: HTTPS listener for other devices (failures only disable it).
        let (mut tls_listener, tls_acceptor) = match self.bind_lan_tls().await {
            Ok(Some((listener, acceptor))) => (Some(listener), Some(acceptor)),
            Ok(None) => (None, None),
            Err(e) => {
                log::warn!("[SEC-09] {e}");
                (None, None)
            }
        };

        // 启动服务器 — 使用手动 hyper HTTP/1.1 accept loop
        // 开启 preserve_header_case 以捕获客户端请求头的原始大小写
        let state = self.state.clone();
        let handle = tokio::spawn(async move {
            let mut shutdown_rx = shutdown_rx;
            // QA-04: stop() must also end keep-alive connections accepted
            // earlier; otherwise they keep forwarding with the old state
            // after the server is "stopped" (or restarted on the same port).
            let (conn_shutdown_tx, conn_shutdown_rx) = tokio::sync::watch::channel(false);
            let mut connections = tokio::task::JoinSet::new();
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

                        connections.spawn(serve_connection(
                            stream,
                            remote_addr,
                            false,
                            app.clone(),
                            conn_shutdown_rx.clone(),
                        ));
                    }
                    // SEC-09: the optional HTTPS listener for other devices.
                    result = accept_optional(tls_listener.as_ref()) => {
                        let (stream, remote_addr) = match result {
                            Ok(v) => v,
                            Err(e) => {
                                log::error!("[{SRV}] TLS accept 失败: {e}", SRV = log_srv::ACCEPT_ERR);
                                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                                continue;
                            }
                        };
                        let Some(acceptor) = tls_acceptor.clone() else { continue };
                        // SEC-09: at most MAX_TLS_HANDSHAKES handshakes run at
                        // once; beyond that new connections are closed at once
                        // instead of each holding a task for the full timeout.
                        let Some(slot) = state.guard.try_tls_handshake_slot() else {
                            log::debug!("[SEC-09] too many TLS handshakes in progress; closing {remote_addr}");
                            drop(stream);
                            continue;
                        };
                        let (app, conn_shutdown) = (app.clone(), conn_shutdown_rx.clone());
                        connections.spawn(async move {
                            let handshake =
                                tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await;
                            drop(slot);
                            match handshake {
                                Ok(Ok(tls)) => {
                                    serve_connection(tls, remote_addr, true, app, conn_shutdown).await
                                }
                                Ok(Err(e)) => log::debug!("[SEC-09] TLS handshake from {remote_addr} failed: {e}"),
                                Err(_) => log::debug!("[SEC-09] TLS handshake from {remote_addr} timed out"),
                            }
                        });
                    }
                    _ = &mut shutdown_rx => {
                        if conn_shutdown_tx.send(true).is_err() {
                            log::debug!("[ProxyServer] no open connections to close");
                        }
                        break;
                    }
                    // Reap finished connection tasks so the set does not grow.
                    Some(_) = connections.join_next(), if !connections.is_empty() => {}
                }
            }
            drop(listener);
            if tls_listener.take().is_some() {
                super::lan_tls::set_active_port(0);
                state
                    .lan_tls_port
                    .store(0, std::sync::atomic::Ordering::Release);
            }

            // Idle keep-alive connections close at once; give in-flight
            // requests a moment to finish. Long streams are detached and
            // still close when they end (graceful shutdown was requested).
            let drained = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while connections.join_next().await.is_some() {}
            })
            .await;
            if drained.is_err() {
                log::info!(
                    "[ProxyServer] {} connection(s) still streaming after stop; letting them finish",
                    connections.len()
                );
                connections.detach_all();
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

    /// SEC-09: bind the HTTPS listener for other devices when it is turned on
    /// and other devices are allowed; `Ok(None)` when it is off.
    async fn bind_lan_tls(
        &self,
    ) -> Result<Option<(tokio::net::TcpListener, tokio_rustls::TlsAcceptor)>, String> {
        let listen_port = self.config.listen_port;
        let setup = self
            .state
            .db
            .run_blocking(move |db| {
                if !super::lan_tls::is_enabled(db) || !super::access_token::lan_clients_enabled(db)
                {
                    return Ok(None);
                }
                let cert = super::lan_tls::load_or_create(&super::lan_tls::tls_dir())?;
                Ok(Some((
                    super::lan_tls::port(db, listen_port),
                    cert.server_config()?,
                )))
            })
            .await
            .map_err(|e| e.to_string())?;
        let Some((port, server_config)) = setup else {
            return Ok(None);
        };
        let addr = format!("{}:{port}", self.config.listen_address);
        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|e| crate::tr!("proxy.lanTlsBindFailed", addr = addr, e = e))?;
        let bound = listener.local_addr().map_err(|e| e.to_string())?.port();
        super::lan_tls::set_active_port(bound);
        self.state
            .lan_tls_port
            .store(bound, std::sync::atomic::Ordering::Release);
        log::info!("[SEC-09] HTTPS listener for other devices on port {bound}");
        Ok(Some((
            listener,
            tokio_rustls::TlsAcceptor::from(server_config),
        )))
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
        status.capture_active = crate::proxy::bridge_capture::enabled();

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
            // SEC-03：拒绝 DNS rebinding / 跨站浏览器请求 / CSRF 简单请求
            .layer(axum::middleware::from_fn_with_state(
                self.state.clone(),
                super::request_guard::guard,
            ))
            // 提高默认请求体大小限制（避免 413 Payload Too Large）
            .layer(DefaultBodyLimit::max(200 * 1024 * 1024))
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

    /// Drop the breaker of a deleted provider (FIX-38).
    pub async fn remove_provider_circuit_breaker(&self, provider_id: &str, app_type: &str) {
        self.state
            .provider_router
            .remove_provider_breaker(provider_id, app_type)
            .await;
    }

    /// 重置指定 Provider 的熔断器
    pub async fn reset_provider_circuit_breaker(&self, provider_id: &str, app_type: &str) {
        self.state
            .provider_router
            .reset_provider_breaker(provider_id, app_type)
            .await;
    }

    /// The shared provider router (breakers and in-memory health).
    pub(crate) fn provider_router(&self) -> Arc<ProviderRouter> {
        self.state.provider_router.clone()
    }

    #[cfg(test)]
    pub(crate) fn state(&self) -> &ProxyState {
        &self.state
    }

    /// FIX-32: live statistics of a provider's breaker.
    pub async fn circuit_breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<super::circuit_breaker::CircuitBreakerStats> {
        self.state
            .provider_router
            .breaker_stats(provider_id, app_type)
            .await
    }
}
