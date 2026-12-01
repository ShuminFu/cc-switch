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
    /// Lock-free mirror of `config.enable_logging` so hot paths never need to
    /// guess when the config lock is contended (PRX-13).
    pub logging_enabled: Arc<std::sync::atomic::AtomicBool>,
    /// Response cache for identical non-streaming requests (PX-09).
    pub response_cache: Arc<super::response_cache::ResponseCache>,
    /// Client-key auth failures, loopback policy and pause (MO-04/05).
    pub remote: Arc<super::access::RemoteAccessState>,
}

/// Long-lived proxy state that must survive a server restart (e.g. a port
/// change): circuit breakers, Gemini shadow replay data, Codex
/// `previous_response_id` history and failover hysteresis (PRX-07).
#[derive(Clone)]
pub struct ProxySharedState {
    pub provider_router: Arc<ProviderRouter>,
    pub gemini_shadow: Arc<GeminiShadowStore>,
    pub codex_chat_history: Arc<CodexChatHistoryStore>,
    pub failover_manager: Arc<FailoverSwitchManager>,
    pub response_cache: Arc<super::response_cache::ResponseCache>,
    pub remote: Arc<super::access::RemoteAccessState>,
}

impl ProxySharedState {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            provider_router: Arc::new(ProviderRouter::new(db.clone())),
            gemini_shadow: Arc::new(GeminiShadowStore::default()),
            codex_chat_history: Arc::new(CodexChatHistoryStore::default()),
            failover_manager: Arc::new(FailoverSwitchManager::new(db)),
            response_cache: Arc::new(super::response_cache::ResponseCache::default()),
            remote: Arc::new(super::access::RemoteAccessState::default()),
        }
    }
}

/// How long `stop()` waits for in-flight requests to finish.
const GRACEFUL_DRAIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// 代理HTTP服务器
pub struct ProxyServer {
    config: ProxyConfig,
    state: ProxyState,
    shutdown_tx: Arc<RwLock<Option<oneshot::Sender<()>>>>,
    /// 服务器任务句柄，用于等待服务器实际关闭
    server_handle: Arc<RwLock<Option<JoinHandle<()>>>>,
    /// Active health prober for open breakers (FEAT-03).
    probe_handle: Arc<RwLock<Option<JoinHandle<()>>>>,
    /// One proxy per database (MO-01); released on stop.
    instance: Arc<std::sync::Mutex<Option<super::instance_lock::InstanceGuard>>>,
}

impl ProxyServer {
    /// Build a server that reuses long-lived state from a previous instance.
    pub fn with_shared_state(
        config: ProxyConfig,
        db: Arc<Database>,
        app_handle: Option<tauri::AppHandle>,
        shared: ProxySharedState,
    ) -> Self {
        let ProxySharedState {
            provider_router,
            gemini_shadow,
            codex_chat_history,
            failover_manager,
            response_cache,
            remote,
        } = shared;

        let state = ProxyState {
            db,
            config: Arc::new(RwLock::new(config.clone())),
            logging_enabled: Arc::new(std::sync::atomic::AtomicBool::new(config.enable_logging)),
            status: Arc::new(RwLock::new(ProxyStatus::default())),
            start_time: Arc::new(RwLock::new(None)),
            current_providers: Arc::new(RwLock::new(std::collections::HashMap::new())),
            provider_router,
            gemini_shadow,
            codex_chat_history,
            app_handle,
            failover_manager,
            response_cache,
            remote,
        };

        Self {
            config,
            state,
            shutdown_tx: Arc::new(RwLock::new(None)),
            server_handle: Arc::new(RwLock::new(None)),
            probe_handle: Arc::new(RwLock::new(None)),
            instance: Arc::new(std::sync::Mutex::new(None)),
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

        // OB-08: start the trace exporter only when export is enabled.
        super::otel::apply_settings(&self.state.db);

        // 创建关闭通道
        let (shutdown_tx, shutdown_rx) = oneshot::channel();

        // 构建路由
        let app = self.build_router();

        // SEC-05 / MO-05: when reachable from the network, non-loopback
        // clients must present a client key with the route's scope.
        if !super::access::is_loopback_listen_address(&self.config.listen_address) {
            // Keep the legacy token available unless the user revoked it.
            super::access::get_or_create_remote_access_token(&self.state.db)
                .map_err(|e| ProxyError::BindFailed(format!("无法生成远程访问令牌: {e}")))?;
            log::warn!(
                "[ProxyServer] Listening on non-loopback address {}; remote clients must present a client key",
                self.config.listen_address
            );
        }
        let access_db = self.state.db.clone();
        let remote_state = self.state.remote.clone();

        // MO-01: one proxy per database.
        let guard = super::instance_lock::acquire()
            .map_err(|other| ProxyError::BindFailed(super::instance_lock::describe(&other)))?;

        // 绑定监听器
        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|e| ProxyError::BindFailed(e.to_string()))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| ProxyError::BindFailed(e.to_string()))?;
        let actual_port = local_addr.port();
        guard.publish(&self.config.listen_address, actual_port);
        *self.instance.lock().unwrap_or_else(|e| e.into_inner()) = Some(guard);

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
            // Graceful drain (PRX-07): signal connections, then wait for them.
            let (drain_tx, drain_rx) = tokio::sync::watch::channel(false);
            let active_connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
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

                        let app = app.clone();
                        let access_db = access_db.clone();
                        let remote_state = remote_state.clone();
                        let mut drain_rx = drain_rx.clone();
                        let active_connections = active_connections.clone();
                        active_connections.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        tokio::spawn(async move {
                            struct ActiveGuard(Arc<std::sync::atomic::AtomicUsize>);
                            impl Drop for ActiveGuard {
                                fn drop(&mut self) {
                                    self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                                }
                            }
                            let _active = ActiveGuard(active_connections);
                            // Record raw bytes so each request's original header
                            // casing can be recovered after hyper lowercases names
                            // (works for every request on a keep-alive connection).
                            let (stream, recorder) =
                                super::recording_stream::RecordingStream::new(stream);

                            // service_fn 将 axum Router（tower::Service）桥接到 hyper
                            let service = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                                let mut router = app.clone();
                                let target = req
                                    .uri()
                                    .path_and_query()
                                    .map(|pq| pq.as_str().to_string())
                                    .unwrap_or_else(|| req.uri().path().to_string());
                                let cases = recorder
                                    .take_request_head(req.method().as_str(), &target)
                                    .map(|head| super::hyper_client::OriginalHeaderCases::from_raw_bytes(&head))
                                    .unwrap_or_default();
                                let access_db = access_db.clone();
                                let remote_state = remote_state.clone();
                                async move {
                                    // MO-03: a disabled dashboard does not exist, for anyone.
                                    let path = req.uri().path();
                                    if (path == "/ui" || path.starts_with("/ui/"))
                                        && !super::remote::dashboard_enabled(&access_db)
                                    {
                                        let mut resp = axum::response::Response::new(axum::body::Body::empty());
                                        *resp.status_mut() = http::StatusCode::NOT_FOUND;
                                        return Ok::<_, std::convert::Infallible>(resp);
                                    }
                                    let decision = super::access::decide(
                                        &remote_state,
                                        Some(&access_db),
                                        remote_addr,
                                        req.method(),
                                        req.uri().path(),
                                        req.headers(),
                                        req.uri().query(),
                                    );
                                    if let Some(resp) = super::access::rejection(&decision) {
                                        log::warn!(
                                            "[ProxyServer] Rejected request from {remote_addr} to {}: {decision:?}",
                                            req.uri().path()
                                        );
                                        return Ok(resp);
                                    }
                                    if remote_state.is_paused()
                                        && super::access::route_access(req.method(), req.uri().path())
                                            == super::access::RouteAccess::Scoped(super::client_keys::Scope::Proxy)
                                    {
                                        return Ok(super::access::paused_response());
                                    }
                                    // 将 hyper::body::Incoming 转为 axum::body::Body，保留 extensions
                                    let (mut parts, body) = req.into_parts();

                                    // Insert our own header case map alongside hyper's internal one
                                    parts.extensions.insert(cases);
                                    parts.extensions.insert(super::remote::PeerAddr(remote_addr));
                                    if let super::access::AccessDecision::Allow(Some(identity)) = decision {
                                        // MO-05: usage rows carry the key name.
                                        if let Some(name) = identity.key_name() {
                                            let meta = super::request_meta::RequestMeta::shared(None);
                                            meta.set_client_key_name(name);
                                            parts.extensions.insert(meta);
                                        }
                                        parts.extensions.insert(Arc::new(identity));
                                    }

                                    let body = axum::body::Body::new(body);
                                    let axum_req = http::Request::from_parts(parts, body);
                                    <Router as tower::Service<http::Request<axum::body::Body>>>::call(&mut router, axum_req).await
                                }
                            });

                            let conn = hyper::server::conn::http1::Builder::new()
                                .preserve_header_case(true)
                                .serve_connection(TokioIo::new(stream), service);
                            tokio::pin!(conn);
                            let result = tokio::select! {
                                res = conn.as_mut() => res,
                                _ = drain_rx.changed() => {
                                    // Finish the in-flight request, close idle keep-alive.
                                    conn.as_mut().graceful_shutdown();
                                    conn.as_mut().await
                                }
                            };
                            if let Err(e) = result {
                                // Connection reset / broken pipe 等在代理场景下很常见，debug 级别
                                log::debug!("[{SRV}] connection error: {e}", SRV = log_srv::CONN_ERR);
                            }
                        });
                    }
                    _ = &mut shutdown_rx => {
                        break;
                    }
                }
            }

            // Stop accepting, then let in-flight requests finish (bounded).
            let _ = drain_tx.send(true);
            let deadline = tokio::time::Instant::now() + GRACEFUL_DRAIN_TIMEOUT;
            while active_connections.load(std::sync::atomic::Ordering::SeqCst) > 0
                && tokio::time::Instant::now() < deadline
            {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            let remaining = active_connections.load(std::sync::atomic::Ordering::SeqCst);
            if remaining > 0 {
                log::warn!("[ProxyServer] {remaining} connection(s) still active after graceful drain timeout");
            }

            // 服务器停止后更新状态
            state.status.write().await.running = false;
            *state.start_time.write().await = None;
        });

        // 保存服务器任务句柄
        *self.server_handle.write().await = Some(handle);
        *self.probe_handle.write().await = Some(super::health_probe::spawn(
            self.state.provider_router.clone(),
            self.state.db.clone(),
        ));
        // PX-13: warm one upstream connection per routable provider.
        super::prewarm::spawn_all(self.state.db.clone());

        Ok(ProxyServerInfo {
            address: self.config.listen_address.clone(),
            port: actual_port,
            started_at: chrono::Utc::now().to_rfc3339(),
        })
    }

    pub async fn stop(&self) -> Result<(), ProxyError> {
        if let Some(probe) = self.probe_handle.write().await.take() {
            probe.abort();
        }
        // 1. 发送关闭信号
        if let Some(tx) = self.shutdown_tx.write().await.take() {
            let _ = tx.send(());
        } else {
            return Err(ProxyError::NotRunning);
        }

        // 2. 等待服务器任务结束（带 5 秒超时保护）
        let _instance = self
            .instance
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(handle) = self.server_handle.write().await.take() {
            let wait = GRACEFUL_DRAIN_TIMEOUT + std::time::Duration::from_secs(5);
            match tokio::time::timeout(wait, handle).await {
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
        build_router(self.state.clone())
    }

    /// Shared request state (replay runs side requests through it, PX-04).
    pub(crate) fn state(&self) -> &ProxyState {
        &self.state
    }
}

/// The proxy's routes plus the request-tools middleware (PX-03/05) and the
/// optional `/metrics` endpoint (PX-12). Also used in-process for replay and
/// shadow side requests.
pub(crate) fn build_router(state: ProxyState) -> Router {
    Router::new()
        // 健康检查
        .route("/health", get(handlers::health_check))
        .route("/status", get(handlers::get_status))
        .route("/metrics", get(super::metrics::handle_metrics))
        // MO-03 / MO-04: web dashboard (404 unless enabled).
        .merge(super::remote::routes(state.clone()))
        // Claude API (支持带前缀和不带前缀两种格式)
        .route("/v1/messages", post(handlers::handle_messages))
        .route("/claude/v1/messages", post(handlers::handle_messages))
        // RT-03: token counting (forwarded or estimated; never logged as usage)
        .route(
            "/v1/messages/count_tokens",
            post(handlers::handle_count_tokens),
        )
        .route(
            "/claude/v1/messages/count_tokens",
            post(handlers::handle_count_tokens),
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
        // RT-01 / CA-18: passthrough routes keyed by app and provider id.
        .route(
            "/opencode/:provider_id/*rest",
            any(handlers::handle_opencode_passthrough),
        )
        .route(
            "/openclaw/:provider_id/*rest",
            any(handlers::handle_openclaw_passthrough),
        )
        .route(
            "/hermes/:provider_id/*rest",
            any(handlers::handle_hermes_passthrough),
        )
        .route(
            "/x/:app_id/:provider_id/*rest",
            any(handlers::handle_declarative_passthrough),
        )
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            super::request_tools::request_tools_layer,
        ))
        // 提高默认请求体大小限制（避免 413 Payload Too Large）
        .layer(DefaultBodyLimit::max(200 * 1024 * 1024))
        .with_state(state)
}

impl ProxyServer {
    /// 在不重启服务的情况下更新运行时配置
    pub async fn apply_runtime_config(&self, config: &ProxyConfig) {
        self.state
            .logging_enabled
            .store(config.enable_logging, std::sync::atomic::Ordering::Relaxed);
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

    /// Live breaker statistics for one provider (FEAT-01).
    pub async fn circuit_breaker_stats(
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
