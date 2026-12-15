//! HTTP代理服务器
//!
//! 基于Axum的HTTP服务器，处理代理请求
//!
//! Uses a manual hyper HTTP/1.1 accept loop with `preserve_header_case(true)` so
//! that the original header-name casing from the CLI client is captured in a
//! `HeaderCaseMap` extension.  This map is later forwarded to the upstream via
//! the hyper-based HTTP client, producing wire-level header casing identical to
//! a direct (non-proxied) CLI request.

pub(crate) mod access_guard;
mod dashboard;
mod header_capture;
mod ip_limit;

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
pub(crate) use access_guard::MAX_REQUEST_BODY_BYTES;
use access_guard::{AccessContext, AccessGuard, PeerInfo};
use axum::{
    extract::{DefaultBodyLimit, State},
    response::IntoResponse,
    routing::{any, get, post},
    Extension, Json, Router,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, RwLock, Semaphore};
use tokio::task::JoinHandle;

/// Maximum time a client may take to send a complete request head (also closes
/// idle keep-alive connections). SEC-14.
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Maximum number of simultaneously open client connections. SEC-14.
const MAX_CONCURRENT_CONNECTIONS: usize = 1024;
/// How long `stop()` lets in-flight requests finish before aborting them (PROXY-14).
const DRAIN_TIMEOUT: Duration = Duration::from_secs(4);
/// Upper bound for the whole stop sequence (drain + task shutdown).
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// 代理服务器状态（共享）
#[derive(Clone)]
pub struct ProxyState {
    pub db: Arc<Database>,
    pub config: Arc<RwLock<ProxyConfig>>,
    /// Mirror of `config.enable_logging` (PERF-49), readable without the
    /// config lock so a concurrent config write can never flip logging on.
    pub logging_enabled: Arc<std::sync::atomic::AtomicBool>,
    /// Server-level status (running, address, port).
    pub status: Arc<RwLock<ProxyStatus>>,
    /// Request counters (PROXY-34), merged into the status on read.
    pub metrics: Arc<super::pipeline::metrics::ProxyMetrics>,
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
    /// Managed-account auth managers used when the AppHandle does not provide
    /// them (headless proxy).
    pub auth_managers: super::pipeline::auth::AuthManagers,
    /// 故障转移切换管理器
    pub failover_manager: Arc<FailoverSwitchManager>,
}

impl ProxyState {
    /// Server status with the request counters filled in.
    pub async fn status_snapshot(&self) -> ProxyStatus {
        let mut status = self.status.read().await.clone();
        self.metrics.apply_to(&mut status);
        status
    }
}

/// 代理HTTP服务器
pub struct ProxyServer {
    config: ProxyConfig,
    state: ProxyState,
    shutdown_tx: Arc<RwLock<Option<oneshot::Sender<()>>>>,
    /// 服务器任务句柄，用于等待服务器实际关闭
    server_handle: Arc<RwLock<Option<JoinHandle<()>>>>,
    /// Access policy of the listener; token and strict mode are hot-updatable
    /// (CCS-048).
    access_guard: AccessGuard,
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
            logging_enabled: Arc::new(std::sync::atomic::AtomicBool::new(config.enable_logging)),
            status: Arc::new(RwLock::new(ProxyStatus::default())),
            metrics: super::pipeline::metrics::ProxyMetrics::new(),
            start_time: Arc::new(RwLock::new(None)),
            current_providers: Arc::new(RwLock::new(std::collections::HashMap::new())),
            provider_router,
            gemini_shadow: Arc::new(GeminiShadowStore::default()),
            codex_chat_history: Arc::new(CodexChatHistoryStore::default()),
            app_handle,
            auth_managers: Default::default(),
            failover_manager,
        };

        Self {
            config,
            state,
            shutdown_tx: Arc::new(RwLock::new(None)),
            server_handle: Arc::new(RwLock::new(None)),
            access_guard: AccessGuard::new(String::new()),
        }
    }

    /// The listener's access guard, to swap the token or toggle strict mode
    /// without a restart.
    pub fn access_guard(&self) -> &AccessGuard {
        &self.access_guard
    }

    /// Account managers for managed-auth providers when the AppHandle does not
    /// provide them (the headless proxy has no AppHandle).
    pub fn with_auth_managers(mut self, managers: super::pipeline::auth::AuthManagers) -> Self {
        self.state.auth_managers = managers;
        self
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

        // 访问控制：非本机请求需要访问令牌（SEC-01 / PROXY-03）
        let access_token = self
            .state
            .db
            .get_or_create_proxy_access_token()
            .map_err(|e| ProxyError::BindFailed(format!("无法加载访问令牌: {e}")))?;
        if !addr.ip().is_loopback() {
            log::warn!(
                "[{}] 代理监听非回环地址 {addr}，来自其他主机的请求需要访问令牌",
                log_srv::STARTED
            );
        }

        let require_local_token = self
            .state
            .db
            .get_proxy_require_local_token()
            .map_err(|e| ProxyError::BindFailed(format!("无法加载访问令牌设置: {e}")))?;
        self.access_guard.set_token(access_token);
        self.access_guard
            .set_require_local_token(require_local_token);

        // 构建路由
        let app = self.build_router(self.access_guard.clone());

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
        let connection_slots = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
        let per_ip = ip_limit::PerIpLimiter::new(ip_limit::MAX_CONNECTIONS_PER_REMOTE_IP);
        let handle = tokio::spawn(async move {
            let mut shutdown_rx = shutdown_rx;
            // PROXY-14: connection tasks are tracked so stop() can drain them.
            let mut connections = tokio::task::JoinSet::new();
            let (drain_tx, drain_rx) = tokio::sync::watch::channel(false);
            loop {
                tokio::select! {
                    Some(_) = connections.join_next(), if !connections.is_empty() => {}
                    result = listener.accept() => {
                        let (stream, remote_addr) = match result {
                            Ok(v) => v,
                            Err(e) => {
                                log::error!("[{SRV}] accept 失败: {e}", SRV = log_srv::ACCEPT_ERR);
                                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                                continue;
                            }
                        };

                        // SEC-14: bound concurrently open connections.
                        let Ok(permit) = connection_slots.clone().try_acquire_owned() else {
                            log::warn!(
                                "[{SRV}] 连接数已达上限 {MAX_CONCURRENT_CONNECTIONS}，拒绝 {remote_addr}",
                                SRV = log_srv::CONN_ERR
                            );
                            drop(stream);
                            continue;
                        };
                        // One non-loopback host cannot take every slot.
                        let Some(ip_permit) = per_ip.try_acquire(remote_addr.ip()) else {
                            log::warn!(
                                "[{SRV}] {} 的连接数已达上限 {}，拒绝",
                                remote_addr.ip(),
                                ip_limit::MAX_CONNECTIONS_PER_REMOTE_IP,
                                SRV = log_srv::CONN_ERR
                            );
                            drop(stream);
                            continue;
                        };
                        let peer_info = PeerInfo {
                            remote: remote_addr,
                            local: stream.local_addr().unwrap_or(local_addr),
                        };

                        let app = app.clone();
                        let mut drain_rx = drain_rx.clone();
                        connections.spawn(async move {
                            let _permit = permit;
                            let _ip_permit = ip_permit;
                            // Wait (bounded by the header timeout) for the client to
                            // send something so silent connections cannot park here.
                            if tokio::time::timeout(HEADER_READ_TIMEOUT, stream.readable()).await.is_err() {
                                log::debug!("[ProxyServer] connection from {remote_addr} sent nothing before timeout");
                                return;
                            }
                            // Record the raw bytes hyper reads so each request's
                            // original header casing/order is captured when it is
                            // dispatched (per request, not per connection: SEC-25).
                            let recorder = header_capture::HeaderRecorder::default();
                            let recorder_io = recorder.clone();

                            // service_fn 将 axum Router（tower::Service）桥接到 hyper
                            let service = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                                let mut router = app.clone();
                                let cases = recorder.take_request_cases(
                                    req.method().as_str(),
                                    &req.uri().to_string(),
                                );
                                log::debug!(
                                    "[ProxyServer] captured {} header casings",
                                    cases.cases.len()
                                );
                                async move {
                                    // 将 hyper::body::Incoming 转为 axum::body::Body，保留 extensions
                                    let (mut parts, body) = req.into_parts();

                                    // Insert our own header case map alongside hyper's internal one
                                    parts.extensions.insert(cases);
                                    // Connection endpoints for the access guard
                                    parts.extensions.insert(peer_info);

                                    let body = axum::body::Body::new(body);
                                    let axum_req = http::Request::from_parts(parts, body);
                                    <Router as tower::Service<http::Request<axum::body::Body>>>::call(&mut router, axum_req).await
                                }
                            });

                            let builder = {
                                let mut builder = hyper::server::conn::http1::Builder::new();
                                builder
                                    .preserve_header_case(true)
                                    .timer(TokioTimer::new())
                                    .header_read_timeout(HEADER_READ_TIMEOUT);
                                builder
                            };
                            let conn = builder.serve_connection(
                                TokioIo::new(header_capture::RecordingIo::new(stream, recorder_io)),
                                service,
                            );
                            tokio::pin!(conn);
                            let served = tokio::select! {
                                result = conn.as_mut() => result,
                                _ = drain_rx.changed() => {
                                    // Finish the in-flight request, then close.
                                    conn.as_mut().graceful_shutdown();
                                    conn.as_mut().await
                                }
                            };
                            if let Err(e) = served {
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

            // Stop accepting (frees the port), then drain open connections.
            drop(listener);
            let open = connections.len();
            let _ = drain_tx.send(true);
            if open > 0 {
                log::info!(
                    "[{}] 等待 {open} 个连接完成（最多 {}s）",
                    log_srv::STOPPED,
                    DRAIN_TIMEOUT.as_secs()
                );
                let drained = tokio::time::timeout(DRAIN_TIMEOUT, async {
                    while connections.join_next().await.is_some() {}
                })
                .await;
                if drained.is_err() {
                    log::warn!(
                        "[{}] {} 个连接未在 {}s 内结束，已中断",
                        log_srv::STOP_TIMEOUT,
                        connections.len(),
                        DRAIN_TIMEOUT.as_secs()
                    );
                    connections.abort_all();
                    while connections.join_next().await.is_some() {}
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

    /// Stop the server: close the listener at once, let in-flight requests finish
    /// for up to [`DRAIN_TIMEOUT`], then abort the rest (PROXY-14).
    ///
    /// A drain that overruns is not an error: the listener is already closed and
    /// the remaining connections are aborted, so callers (config updates, restarts)
    /// can proceed.
    pub async fn stop(&self) -> Result<(), ProxyError> {
        // 1. 发送关闭信号
        if let Some(tx) = self.shutdown_tx.write().await.take() {
            let _ = tx.send(());
        } else {
            return Err(ProxyError::NotRunning);
        }

        // 2. 等待 accept 循环与连接排空
        let Some(mut handle) = self.server_handle.write().await.take() else {
            return Ok(());
        };
        match tokio::time::timeout(STOP_TIMEOUT, &mut handle).await {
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
                    "[{}] 代理服务器停止超时（{}秒），已强制中断",
                    log_srv::STOP_TIMEOUT,
                    STOP_TIMEOUT.as_secs()
                );
                handle.abort();
                let _ = handle.await;
                self.state.status.write().await.running = false;
                *self.state.start_time.write().await = None;
                Ok(())
            }
        }
    }

    pub async fn get_status(&self) -> ProxyStatus {
        let mut status = self.state.status_snapshot().await;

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

    fn build_router(&self, guard: AccessGuard) -> Router {
        Router::new()
            // 健康检查
            .route("/health", get(handlers::health_check))
            .route("/status", get(status_endpoint))
            // Prometheus text metrics (PROXY-20)
            .route("/metrics", get(metrics_endpoint))
            // Read-only web dashboard (PRODUCT-30)
            .route("/dashboard", get(dashboard::page))
            .route("/api/status", get(dashboard::api_status))
            .route("/api/requests", get(dashboard::api_requests))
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
            // Codex standalone Alpha Search API. All local aliases normalize to
            // the selected provider's canonical sibling `/alpha/search` route.
            .route("/alpha/search", post(handlers::handle_alpha_search))
            .route("/v1/alpha/search", post(handlers::handle_alpha_search))
            .route("/v1/v1/alpha/search", post(handlers::handle_alpha_search))
            .route(
                "/codex/v1/alpha/search",
                post(handlers::handle_alpha_search),
            )
            // Codex built-in ImageGen still calls the legacy OpenAI Images API.
            .route(
                "/images/generations",
                post(handlers::handle_images_generations),
            )
            .route(
                "/v1/images/generations",
                post(handlers::handle_images_generations),
            )
            .route(
                "/v1/v1/images/generations",
                post(handlers::handle_images_generations),
            )
            .route(
                "/codex/v1/images/generations",
                post(handlers::handle_images_generations),
            )
            // Codex ImageGen posts to `/images/edits` when it references existing images.
            .route("/images/edits", post(handlers::handle_images_edits))
            .route("/v1/images/edits", post(handlers::handle_images_edits))
            .route("/v1/v1/images/edits", post(handlers::handle_images_edits))
            .route(
                "/codex/v1/images/edits",
                post(handlers::handle_images_edits),
            )
            // Gemini API (支持带前缀和不带前缀)
            //
            // 用 `any(..)` 覆盖所有 HTTP 方法：除了 POST `:generateContent` /
            // `:streamGenerateContent` / `:countTokens` 之外，Gemini SDK / CLI 还会发
            // GET `/models`、GET `/models/<id>` 等只读端点。如果只挂 POST，这些 GET
            // 请求会在路由层 404，绕过本地代理的统计、整流和故障转移。
            .route("/v1beta/{*path}", any(handlers::handle_gemini))
            .route("/gemini/v1beta/{*path}", any(handlers::handle_gemini))
            // Gemini 的 GA 版本也叫 /v1，给原 SDK 留一条出口
            .route("/gemini/v1/{*path}", any(handlers::handle_gemini))
            // 请求体大小限制（SEC-14）；access guard 还会对原始 body 施加同样的上限
            .layer(DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES))
            // 访问控制：Origin/Host 校验 + 非本机请求的访问令牌（在读取 body 之前执行）
            .layer(axum::middleware::from_fn_with_state(
                guard,
                access_guard::enforce,
            ))
            .with_state(self.state.clone())
    }

    /// 在不重启服务的情况下更新运行时配置
    pub async fn apply_runtime_config(&self, config: &ProxyConfig) {
        let mut guard = self.state.config.write().await;
        *guard = config.clone();
        self.state
            .logging_enabled
            .store(config.enable_logging, std::sync::atomic::Ordering::Relaxed);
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

    /// The server's shared failover switch manager (its dedupe state spans
    /// every request and the circuit recovery, CCS-076).
    pub fn failover_manager(&self) -> Arc<FailoverSwitchManager> {
        self.state.failover_manager.clone()
    }

    /// 重置指定 Provider 的熔断器
    pub async fn reset_provider_circuit_breaker(&self, provider_id: &str, app_type: &str) {
        self.state
            .provider_router
            .reset_provider_breaker(provider_id, app_type)
            .await;
    }
}

impl Drop for ProxyServer {
    /// A server dropped without `stop()` still releases its port: signal the
    /// accept loop, which closes the listener and drains connections (PROXY-14).
    fn drop(&mut self) {
        if let Ok(mut tx) = self.shutdown_tx.try_write() {
            if let Some(tx) = tx.take() {
                let _ = tx.send(());
            }
        }
    }
}

/// `/status`: full details (provider names/ids, last error) only for requests that
/// presented the access token; everyone else gets liveness information only. SEC-15.
async fn status_endpoint(
    State(state): State<ProxyState>,
    ctx: Option<Extension<AccessContext>>,
) -> axum::response::Response {
    let authenticated = ctx.is_some_and(|Extension(ctx)| ctx.token_authenticated);
    if authenticated {
        return match handlers::get_status(State(state)).await {
            Ok(json) => json.into_response(),
            Err(e) => e.into_response(),
        };
    }
    let status = state.status.read().await;
    Json(public_status(&status)).into_response()
}

/// `/metrics`: Prometheus text exposition of the proxy counters, per-provider
/// attempt counters / latency histograms and circuit-breaker states.
///
/// Provider ids and names are not public, so the full body is only served to
/// token-authenticated callers or peers on this machine.
async fn metrics_endpoint(
    State(state): State<ProxyState>,
    ctx: Option<Extension<AccessContext>>,
    peer: Option<Extension<PeerInfo>>,
) -> axum::response::Response {
    let authenticated = ctx.is_some_and(|Extension(ctx)| ctx.token_authenticated);
    let local = peer.is_some_and(|Extension(p)| p.remote.ip().to_canonical().is_loopback());
    if !(authenticated || local) {
        return (
            axum::http::StatusCode::UNAUTHORIZED,
            "metrics require the CC Switch access token\n",
        )
            .into_response();
    }

    let mut breakers = Vec::new();
    for (key, breaker) in super::circuit_breaker::registered_breakers() {
        let Some((app, provider_id)) = super::circuit_breaker::split_breaker_key(&key) else {
            continue;
        };
        let state = match breaker.get_state().await {
            super::circuit_breaker::CircuitState::Closed => 0,
            super::circuit_breaker::CircuitState::HalfOpen => 1,
            super::circuit_breaker::CircuitState::Open => 2,
        };
        breakers.push(super::pipeline::metrics::BreakerGauge {
            app_type: app.to_string(),
            provider_id: provider_id.to_string(),
            state,
        });
    }
    breakers.sort_by(|a, b| (&a.app_type, &a.provider_id).cmp(&(&b.app_type, &b.provider_id)));

    let uptime = state
        .start_time
        .read()
        .await
        .map(|t| t.elapsed().as_secs())
        .unwrap_or(0);
    let history = state.codex_chat_history.stats().await;
    let body = state.metrics.render_prometheus(
        &breakers,
        &[
            (
                "ccswitch_proxy_uptime_seconds",
                "Seconds since the proxy server started.",
                uptime,
            ),
            (
                "ccswitch_codex_chat_history_responses",
                "Responses held in the Codex chat bridge history cache.",
                history.responses as u64,
            ),
            (
                "ccswitch_codex_chat_history_bytes",
                "Approximate bytes held in the Codex chat bridge history cache.",
                history.bytes as u64,
            ),
        ],
    );
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response()
}

fn public_status(status: &ProxyStatus) -> serde_json::Value {
    serde_json::json!({
        "running": status.running,
        "port": status.port,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{Provider, ProviderMeta};
    use crate::AppError;
    use axum::http::{header, HeaderMap, StatusCode};
    use serde_json::{json, Value};
    use tokio::sync::Mutex;

    #[derive(Debug)]
    struct CapturedRequest {
        path_and_query: String,
        authorization: Option<String>,
        body: Value,
    }

    /// A base URL pasted as a complete endpoint with the full-URL switch left off
    /// must derive the sibling standalone endpoint instead of having the
    /// standalone path appended to it.
    #[tokio::test]
    async fn codex_standalone_endpoints_derive_from_pasted_full_base_url() {
        let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
        let capture_handler = {
            let captured = captured.clone();
            move |request: axum::extract::Request| {
                let captured = captured.clone();
                async move {
                    let (parts, _body) = request.into_parts();
                    captured.lock().await.push(CapturedRequest {
                        path_and_query: parts
                            .uri
                            .path_and_query()
                            .map(|value| value.as_str().to_string())
                            .unwrap_or_else(|| parts.uri.path().to_string()),
                        authorization: parts
                            .headers
                            .get(header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok())
                            .map(ToString::to_string),
                        body: Value::Null,
                    });

                    (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "application/json")],
                        r#"{"created":1,"data":[{"b64_json":"aW1hZ2U="}],"usage":{"input_tokens":7,"output_tokens":11,"total_tokens":18}}"#,
                    )
                }
            }
        };
        let mock_app = Router::new()
            .route("/v1/images/generations", post(capture_handler.clone()))
            .route("/v1/images/edits", post(capture_handler.clone()))
            .route("/Gateway/v1/images/edits", post(capture_handler.clone()))
            .route("/v1/alpha/search", post(capture_handler));
        let mock_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind mock upstream");
        let mock_addr = mock_listener.local_addr().expect("mock upstream address");
        let mock_handle = tokio::spawn(async move {
            axum::serve(mock_listener, mock_app)
                .await
                .expect("serve mock upstream");
        });

        let db = Arc::new(Database::memory().expect("memory database"));
        let proxy = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                ..ProxyConfig::default()
            },
            db.clone(),
            None,
        );
        let proxy_info = proxy.start().await.expect("start test proxy");
        let client = reqwest::Client::new();

        let cases = [
            (
                "pasted-mixed-case-chat-completions",
                format!("http://{mock_addr}/v1/Chat/Completions?api-version=CaseValue"),
                "/v1/images/edits",
                "/v1/images/edits?api-version=CaseValue&client_version=0.145.0",
            ),
            (
                "pasted-mixed-case-images-generations",
                format!("http://{mock_addr}/Gateway/v1/Images/Generations/?api-version=CaseValue#fragment"),
                "/v1/images/edits",
                "/Gateway/v1/images/edits?api-version=CaseValue&client_version=0.145.0",
            ),
            (
                "pasted-mixed-case-images-edits",
                format!("http://{mock_addr}/v1/Images/Edits/"),
                "/v1/images/generations",
                "/v1/images/generations?client_version=0.145.0",
            ),
            (
                "pasted-mixed-case-responses-compact",
                format!("http://{mock_addr}/v1/Responses/Compact/"),
                "/v1/alpha/search",
                "/v1/alpha/search?client_version=0.145.0",
            ),
            (
                "pasted-chat-completions",
                format!("http://{mock_addr}/v1/chat/completions"),
                "/v1/images/generations",
                "/v1/images/generations?client_version=0.145.0",
            ),
            (
                "pasted-chat-completions",
                format!("http://{mock_addr}/v1/chat/completions"),
                "/v1/images/edits",
                "/v1/images/edits?client_version=0.145.0",
            ),
            (
                "pasted-images-generations",
                format!("http://{mock_addr}/v1/images/generations?api-version=test"),
                "/v1/images/edits",
                "/v1/images/edits?api-version=test&client_version=0.145.0",
            ),
            (
                "pasted-responses",
                format!("http://{mock_addr}/v1/responses"),
                "/v1/alpha/search",
                "/v1/alpha/search?client_version=0.145.0",
            ),
        ];

        for (provider_id, base_url, local_path, expected_upstream) in cases {
            let provider = Provider::with_id(
                provider_id.to_string(),
                provider_id.to_string(),
                json!({
                    "base_url": base_url,
                    "auth": {"OPENAI_API_KEY": "upstream-secret"}
                }),
                None,
            );
            db.save_provider("codex", &provider)
                .expect("save pasted base URL provider");
            db.set_current_provider("codex", &provider.id)
                .expect("select pasted base URL provider");

            let response = client
                .post(format!(
                    "http://127.0.0.1:{}{local_path}?client_version=0.145.0",
                    proxy_info.port
                ))
                .header(header::AUTHORIZATION, "Bearer client-secret")
                .json(&json!({"model": "gpt-image-1", "prompt": "pasted base URL"}))
                .send()
                .await
                .expect("send images request");

            assert_eq!(
                response.status(),
                StatusCode::OK,
                "{local_path} via {base_url}"
            );
            let request = captured
                .lock()
                .await
                .pop()
                .expect("upstream request captured");
            assert_eq!(
                request.path_and_query, expected_upstream,
                "{local_path} via {base_url}"
            );
            assert_eq!(
                request.authorization.as_deref(),
                Some("Bearer upstream-secret")
            );
        }

        proxy.stop().await.expect("stop test proxy");
        mock_handle.abort();
    }

    #[tokio::test]
    async fn codex_images_generation_aliases_forward_and_record_usage() {
        let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
        let mock_app = Router::new().route(
            "/v1/images/generations",
            post({
                let captured = captured.clone();
                move |request: axum::extract::Request| {
                    let captured = captured.clone();
                    async move {
                        let (parts, body) = request.into_parts();
                        let body = axum::body::to_bytes(body, 1024 * 1024)
                            .await
                            .expect("read mock request body");
                        captured.lock().await.push(CapturedRequest {
                            path_and_query: parts
                                .uri
                                .path_and_query()
                                .map(|value| value.as_str().to_string())
                                .unwrap_or_else(|| parts.uri.path().to_string()),
                            authorization: parts
                                .headers
                                .get(header::AUTHORIZATION)
                                .and_then(|value| value.to_str().ok())
                                .map(ToString::to_string),
                            body: serde_json::from_slice(&body).expect("parse mock request body"),
                        });

                        (
                            StatusCode::OK,
                            [(header::CONTENT_TYPE, "application/json")],
                            r#"{"created":1,"data":[{"b64_json":"aW1hZ2U="}],"usage":{"input_tokens":7,"output_tokens":11,"total_tokens":18}}"#,
                        )
                    }
                }
            }),
        );
        let mock_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind mock upstream");
        let mock_addr = mock_listener.local_addr().expect("mock upstream address");
        let mock_handle = tokio::spawn(async move {
            axum::serve(mock_listener, mock_app)
                .await
                .expect("serve mock upstream");
        });

        let db = Arc::new(Database::memory().expect("memory database"));
        let provider = Provider::with_id(
            "images-api-upstream".to_string(),
            "Images API Upstream".to_string(),
            json!({
                "base_url": format!("http://{mock_addr}/v1"),
                "auth": {"OPENAI_API_KEY": "upstream-secret"}
            }),
            None,
        );
        db.save_provider("codex", &provider)
            .expect("save test provider");
        db.set_current_provider("codex", &provider.id)
            .expect("select test provider");

        let proxy = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                enable_logging: true,
                ..ProxyConfig::default()
            },
            db.clone(),
            None,
        );
        let proxy_info = proxy.start().await.expect("start test proxy");
        let client = reqwest::Client::new();
        let aliases = [
            "/images/generations",
            "/v1/images/generations",
            "/v1/v1/images/generations",
            "/codex/v1/images/generations",
        ];

        for (index, path) in aliases.iter().enumerate() {
            let response = client
                .post(format!(
                    "http://127.0.0.1:{}{}?client_version=0.145.0",
                    proxy_info.port, path
                ))
                .header(header::AUTHORIZATION, "Bearer client-secret")
                .json(&json!({
                    "model": "gpt-image-1",
                    "prompt": format!("image generation alias {index}")
                }))
                .send()
                .await
                .expect("send images request");

            assert_eq!(response.status(), StatusCode::OK, "alias {path}");
            assert_eq!(
                response.text().await.expect("read proxy response"),
                r#"{"created":1,"data":[{"b64_json":"aW1hZ2U="}],"usage":{"input_tokens":7,"output_tokens":11,"total_tokens":18}}"#,
                "alias {path}"
            );
        }

        let (log_count, input_tokens, output_tokens): (i64, i64, i64) =
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    let totals = {
                        let conn = crate::database::lock_conn!(db.conn);
                        match conn.query_row(
                            "SELECT COUNT(*), COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0)
                             FROM proxy_request_logs WHERE provider_id = ?1",
                            ["images-api-upstream"],
                            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                        ) {
                            Ok(totals) => totals,
                            Err(error) => panic!("query images usage logs: {error}"),
                        }
                    };

                    if totals.0 == aliases.len() as i64 {
                        break Ok::<_, AppError>(totals);
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("images usage logs were not recorded")
            .expect("read images usage logs");
        assert_eq!(log_count, aliases.len() as i64);
        assert_eq!(input_tokens, 7 * aliases.len() as i64);
        assert_eq!(output_tokens, 11 * aliases.len() as i64);

        let mut full_url_provider = Provider::with_id(
            "images-api-full-url".to_string(),
            "Images API Full URL".to_string(),
            json!({
                "base_url": format!("http://{mock_addr}/v1/responses?api-version=test"),
                "auth": {"OPENAI_API_KEY": "full-url-secret"}
            }),
            None,
        );
        full_url_provider.meta = Some(ProviderMeta {
            is_full_url: Some(true),
            ..ProviderMeta::default()
        });
        db.save_provider("codex", &full_url_provider)
            .expect("save full URL images provider");
        db.set_current_provider("codex", &full_url_provider.id)
            .expect("select full URL images provider");

        let response = client
            .post(format!(
                "http://127.0.0.1:{}/v1/images/generations?client_version=0.145.0",
                proxy_info.port
            ))
            .header(header::AUTHORIZATION, "Bearer client-secret")
            .json(&json!({
                "model": "gpt-image-1",
                "prompt": "image generation full URL"
            }))
            .send()
            .await
            .expect("send full URL images request");

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.text().await.expect("read full URL image response"),
            r#"{"created":1,"data":[{"b64_json":"aW1hZ2U="}],"usage":{"input_tokens":7,"output_tokens":11,"total_tokens":18}}"#
        );

        let captured = captured.lock().await;
        assert_eq!(captured.len(), aliases.len() + 1);
        for (index, request) in captured.iter().take(aliases.len()).enumerate() {
            assert_eq!(
                request.path_and_query,
                "/v1/images/generations?client_version=0.145.0"
            );
            assert_eq!(
                request.authorization.as_deref(),
                Some("Bearer upstream-secret")
            );
            assert_eq!(request.body["model"], "gpt-image-1");
            assert_eq!(
                request.body["prompt"],
                format!("image generation alias {index}")
            );
        }

        let full_url_request = captured.last().expect("full URL image request captured");
        assert_eq!(
            full_url_request.path_and_query,
            "/v1/images/generations?api-version=test&client_version=0.145.0"
        );
        assert_eq!(
            full_url_request.authorization.as_deref(),
            Some("Bearer full-url-secret")
        );
        assert_eq!(full_url_request.body["model"], "gpt-image-1");
        assert_eq!(full_url_request.body["prompt"], "image generation full URL");

        proxy.stop().await.expect("stop test proxy");
        mock_handle.abort();
    }

    #[tokio::test]
    async fn codex_images_edit_aliases_forward_and_record_usage() {
        // Real Images API responses carry `input_tokens_details` with text/image
        // splits; the shared Codex usage parser must tolerate them.
        const UPSTREAM_BODY: &str = r#"{"created":1,"data":[{"b64_json":"ZWRpdA=="}],"usage":{"input_tokens":13,"output_tokens":17,"total_tokens":30,"input_tokens_details":{"text_tokens":5,"image_tokens":8}}}"#;
        const IMAGE_DATA_URL: &str = "data:image/png;base64,Zm9v";

        let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
        let mock_app = Router::new().route(
            "/v1/images/edits",
            post({
                let captured = captured.clone();
                move |request: axum::extract::Request| {
                    let captured = captured.clone();
                    async move {
                        let (parts, body) = request.into_parts();
                        let body = axum::body::to_bytes(body, 1024 * 1024)
                            .await
                            .expect("read mock request body");
                        captured.lock().await.push(CapturedRequest {
                            path_and_query: parts
                                .uri
                                .path_and_query()
                                .map(|value| value.as_str().to_string())
                                .unwrap_or_else(|| parts.uri.path().to_string()),
                            authorization: parts
                                .headers
                                .get(header::AUTHORIZATION)
                                .and_then(|value| value.to_str().ok())
                                .map(ToString::to_string),
                            body: serde_json::from_slice(&body).expect("parse mock request body"),
                        });

                        (
                            StatusCode::OK,
                            [(header::CONTENT_TYPE, "application/json")],
                            UPSTREAM_BODY,
                        )
                    }
                }
            }),
        );
        let mock_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind mock upstream");
        let mock_addr = mock_listener.local_addr().expect("mock upstream address");
        let mock_handle = tokio::spawn(async move {
            axum::serve(mock_listener, mock_app)
                .await
                .expect("serve mock upstream");
        });

        let db = Arc::new(Database::memory().expect("memory database"));
        let provider = Provider::with_id(
            "images-edit-upstream".to_string(),
            "Images Edit Upstream".to_string(),
            json!({
                "base_url": format!("http://{mock_addr}/v1"),
                "auth": {"OPENAI_API_KEY": "upstream-secret"}
            }),
            None,
        );
        db.save_provider("codex", &provider)
            .expect("save test provider");
        db.set_current_provider("codex", &provider.id)
            .expect("select test provider");

        let proxy = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                enable_logging: true,
                ..ProxyConfig::default()
            },
            db.clone(),
            None,
        );
        let proxy_info = proxy.start().await.expect("start test proxy");
        let client = reqwest::Client::new();
        let aliases = [
            "/images/edits",
            "/v1/images/edits",
            "/v1/v1/images/edits",
            "/codex/v1/images/edits",
        ];

        for (index, path) in aliases.iter().enumerate() {
            let response = client
                .post(format!(
                    "http://127.0.0.1:{}{}?client_version=0.145.0",
                    proxy_info.port, path
                ))
                .header(header::AUTHORIZATION, "Bearer client-secret")
                .json(&json!({
                    "model": "gpt-image-2",
                    "prompt": format!("image edit alias {index}"),
                    "images": [{"image_url": IMAGE_DATA_URL}]
                }))
                .send()
                .await
                .expect("send images edit request");

            assert_eq!(response.status(), StatusCode::OK, "alias {path}");
            assert_eq!(
                response.text().await.expect("read proxy response"),
                UPSTREAM_BODY,
                "alias {path}"
            );
        }

        let (log_count, input_tokens, output_tokens): (i64, i64, i64) =
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    let totals = {
                        let conn = crate::database::lock_conn!(db.conn);
                        match conn.query_row(
                            "SELECT COUNT(*), COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0)
                             FROM proxy_request_logs WHERE provider_id = ?1",
                            ["images-edit-upstream"],
                            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                        ) {
                            Ok(totals) => totals,
                            Err(error) => panic!("query images edit usage logs: {error}"),
                        }
                    };

                    if totals.0 == aliases.len() as i64 {
                        break Ok::<_, AppError>(totals);
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("images edit usage logs were not recorded")
            .expect("read images edit usage logs");
        assert_eq!(log_count, aliases.len() as i64);
        assert_eq!(input_tokens, 13 * aliases.len() as i64);
        assert_eq!(output_tokens, 17 * aliases.len() as i64);

        // A full URL pasted for the sibling generations route must derive
        // `/images/edits` instead of posting edit payloads to generations.
        let mut full_url_provider = Provider::with_id(
            "images-edit-full-url".to_string(),
            "Images Edit Full URL".to_string(),
            json!({
                "base_url": format!("http://{mock_addr}/v1/images/generations?api-version=test"),
                "auth": {"OPENAI_API_KEY": "full-url-secret"}
            }),
            None,
        );
        full_url_provider.meta = Some(ProviderMeta {
            is_full_url: Some(true),
            ..ProviderMeta::default()
        });
        db.save_provider("codex", &full_url_provider)
            .expect("save full URL images edit provider");
        db.set_current_provider("codex", &full_url_provider.id)
            .expect("select full URL images edit provider");

        let response = client
            .post(format!(
                "http://127.0.0.1:{}/v1/images/edits?client_version=0.145.0",
                proxy_info.port
            ))
            .header(header::AUTHORIZATION, "Bearer client-secret")
            .json(&json!({
                "model": "gpt-image-2",
                "prompt": "image edit full URL",
                "images": [{"image_url": IMAGE_DATA_URL}]
            }))
            .send()
            .await
            .expect("send full URL images edit request");

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .text()
                .await
                .expect("read full URL image edit response"),
            UPSTREAM_BODY
        );

        let captured = captured.lock().await;
        assert_eq!(captured.len(), aliases.len() + 1);
        for (index, request) in captured.iter().take(aliases.len()).enumerate() {
            assert_eq!(
                request.path_and_query,
                "/v1/images/edits?client_version=0.145.0"
            );
            assert_eq!(
                request.authorization.as_deref(),
                Some("Bearer upstream-secret")
            );
            assert_eq!(request.body["model"], "gpt-image-2");
            assert_eq!(request.body["prompt"], format!("image edit alias {index}"));
            assert_eq!(request.body["images"][0]["image_url"], IMAGE_DATA_URL);
        }

        let full_url_request = captured
            .last()
            .expect("full URL image edit request captured");
        assert_eq!(
            full_url_request.path_and_query,
            "/v1/images/edits?api-version=test&client_version=0.145.0"
        );
        assert_eq!(
            full_url_request.authorization.as_deref(),
            Some("Bearer full-url-secret")
        );
        assert_eq!(full_url_request.body["model"], "gpt-image-2");
        assert_eq!(full_url_request.body["prompt"], "image edit full URL");
        assert_eq!(
            full_url_request.body["images"][0]["image_url"],
            IMAGE_DATA_URL
        );

        proxy.stop().await.expect("stop test proxy");
        mock_handle.abort();
    }

    #[tokio::test]
    async fn alpha_search_routes_forward_to_canonical_upstream() {
        let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
        let mock_app = Router::new().route(
            "/v1/alpha/search",
            post({
                let captured = captured.clone();
                move |request: axum::extract::Request| {
                    let captured = captured.clone();
                    async move {
                        let (parts, body) = request.into_parts();
                        let body = axum::body::to_bytes(body, 1024 * 1024)
                            .await
                            .expect("read mock request body");
                        captured.lock().await.push(CapturedRequest {
                            path_and_query: parts
                                .uri
                                .path_and_query()
                                .map(|value| value.as_str().to_string())
                                .unwrap_or_else(|| parts.uri.path().to_string()),
                            authorization: parts
                                .headers
                                .get(header::AUTHORIZATION)
                                .and_then(|value| value.to_str().ok())
                                .map(ToString::to_string),
                            body: serde_json::from_slice(&body).expect("parse mock request body"),
                        });

                        let mut headers = HeaderMap::new();
                        headers.insert(
                            header::CONTENT_TYPE,
                            "application/json".parse().expect("content type"),
                        );
                        headers.insert(
                            "x-upstream-request-id",
                            "search-1".parse().expect("request id"),
                        );
                        (
                            StatusCode::ACCEPTED,
                            headers,
                            r#"{"encrypted_output":"ciphertext"}"#,
                        )
                    }
                }
            }),
        );
        let mock_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind mock upstream");
        let mock_addr = mock_listener.local_addr().expect("mock upstream address");
        let mock_handle = tokio::spawn(async move {
            axum::serve(mock_listener, mock_app)
                .await
                .expect("serve mock upstream");
        });

        let db = Arc::new(Database::memory().expect("memory database"));
        let provider = Provider::with_id(
            "alpha-search-upstream".to_string(),
            "Alpha Search Upstream".to_string(),
            json!({
                "base_url": format!("http://{mock_addr}/v1"),
                "auth": {"OPENAI_API_KEY": "upstream-secret"}
            }),
            None,
        );
        db.save_provider("codex", &provider)
            .expect("save test provider");
        db.set_current_provider("codex", &provider.id)
            .expect("select test provider");

        let proxy = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                enable_logging: false,
                ..ProxyConfig::default()
            },
            db.clone(),
            None,
        );
        let proxy_info = proxy.start().await.expect("start test proxy");
        let client = reqwest::Client::new();
        let aliases = [
            "/alpha/search",
            "/v1/alpha/search",
            "/v1/v1/alpha/search",
            "/codex/v1/alpha/search",
        ];

        for (index, path) in aliases.iter().enumerate() {
            let response = client
                .post(format!(
                    "http://127.0.0.1:{}{}?client_version=0.144.6",
                    proxy_info.port, path
                ))
                .header(header::AUTHORIZATION, "Bearer client-secret")
                .json(&json!({
                    "id": format!("search-{index}"),
                    "model": "gpt-5.6-sol",
                    "commands": {"search_query": [{"q": "test"}]}
                }))
                .send()
                .await
                .expect("send alpha search request");

            assert_eq!(response.status(), StatusCode::ACCEPTED, "alias {path}");
            assert_eq!(
                response
                    .headers()
                    .get("x-upstream-request-id")
                    .and_then(|value| value.to_str().ok()),
                Some("search-1"),
                "alias {path}"
            );
            assert_eq!(
                response.text().await.expect("read proxy response"),
                r#"{"encrypted_output":"ciphertext"}"#,
                "alias {path}"
            );
        }

        // Full-URL providers were the known flaw in the original PR: without a
        // sibling-endpoint rewrite, this request would be posted back to
        // `/v1/responses` instead of `/v1/alpha/search`.
        let mut full_url_provider = Provider::with_id(
            "alpha-search-full-url".to_string(),
            "Alpha Search Full URL".to_string(),
            json!({
                "base_url": format!("http://{mock_addr}/v1/responses?api-version=test"),
                "auth": {"OPENAI_API_KEY": "full-url-secret"}
            }),
            None,
        );
        full_url_provider.meta = Some(ProviderMeta {
            is_full_url: Some(true),
            ..ProviderMeta::default()
        });
        db.save_provider("codex", &full_url_provider)
            .expect("save full URL provider");
        db.set_current_provider("codex", &full_url_provider.id)
            .expect("select full URL provider");

        let response = client
            .post(format!(
                "http://127.0.0.1:{}/v1/alpha/search?client_version=0.144.6",
                proxy_info.port
            ))
            .header(header::AUTHORIZATION, "Bearer client-secret")
            .json(&json!({
                "id": "search-full-url",
                "model": "gpt-5.6-sol",
                "commands": {"search_query": [{"q": "full URL"}]}
            }))
            .send()
            .await
            .expect("send full URL alpha search request");
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(
            response.text().await.expect("read full URL response"),
            r#"{"encrypted_output":"ciphertext"}"#
        );

        proxy.stop().await.expect("stop test proxy");
        mock_handle.abort();

        let captured = captured.lock().await;
        assert_eq!(captured.len(), aliases.len() + 1);
        for (index, request) in captured.iter().take(aliases.len()).enumerate() {
            assert_eq!(
                request.path_and_query,
                "/v1/alpha/search?client_version=0.144.6"
            );
            assert_eq!(
                request.authorization.as_deref(),
                Some("Bearer upstream-secret")
            );
            assert_eq!(request.body["id"], format!("search-{index}"));
            assert_eq!(request.body["model"], "gpt-5.6-sol");
            assert_eq!(request.body["commands"]["search_query"][0]["q"], "test");
        }

        let full_url_request = captured.last().expect("full URL request captured");
        assert_eq!(
            full_url_request.path_and_query,
            "/v1/alpha/search?api-version=test&client_version=0.144.6"
        );
        assert_eq!(
            full_url_request.authorization.as_deref(),
            Some("Bearer full-url-secret")
        );
        assert_eq!(full_url_request.body["id"], "search-full-url");
        assert_eq!(
            full_url_request.body["commands"]["search_query"][0]["q"],
            "full URL"
        );
    }

    #[test]
    fn public_status_hides_provider_details() {
        let status = ProxyStatus {
            running: true,
            port: 15721,
            current_provider: Some("My Relay".into()),
            current_provider_id: Some("p1".into()),
            last_error: Some("Provider My Relay 失败: secret body".into()),
            active_targets: vec![ActiveTarget {
                app_type: "claude".into(),
                provider_name: "My Relay".into(),
                provider_id: "p1".into(),
            }],
            ..Default::default()
        };
        let value = public_status(&status);
        assert_eq!(value, serde_json::json!({"running": true, "port": 15721}));
        assert!(!value.to_string().contains("My Relay"));
    }

    fn test_server() -> ProxyServer {
        let db = Arc::new(Database::memory().expect("memory db"));
        let config = ProxyConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: 0,
            ..ProxyConfig::default()
        };
        ProxyServer::new(config, db, None)
    }

    async fn wait_until_port_is_free(port: u16) -> bool {
        for _ in 0..50 {
            if tokio::net::TcpListener::bind(("127.0.0.1", port))
                .await
                .is_ok()
            {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    #[tokio::test]
    async fn stop_closes_the_listener_and_aborts_hanging_connections_within_budget() {
        let server = test_server();
        let info = server.start().await.expect("start");
        // An idle client connection that never sends a request.
        let _idle = tokio::net::TcpStream::connect(("127.0.0.1", info.port))
            .await
            .expect("connect");
        tokio::time::sleep(Duration::from_millis(50)).await;

        let started = std::time::Instant::now();
        server
            .stop()
            .await
            .expect("stop is not an error even when draining");
        assert!(started.elapsed() < STOP_TIMEOUT + Duration::from_secs(1));
        assert!(wait_until_port_is_free(info.port).await, "port still bound");
        assert!(!server.get_status().await.running);
    }

    /// axum 0.8 changed wildcard syntax from `/*path` to `/{*path}` and panics
    /// on the old form when the router is built; this pins that every Gemini
    /// route still reaches `handle_gemini` instead of the 404 fallback.
    #[tokio::test]
    async fn gemini_wildcard_routes_match_nested_paths() {
        const TOKEN: &str = "ccsp-test-token-0123456789abcdef";
        let server = test_server();
        let status_of = |path: &'static str| {
            let mut router = server.build_router(AccessGuard::new(TOKEN.to_string()));
            async move {
                let req = axum::extract::Request::builder()
                    .method("POST")
                    .uri(path)
                    .header(access_guard::ACCESS_TOKEN_HEADER, TOKEN)
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from("{}"))
                    .unwrap();
                let resp =
                    <Router as tower::Service<axum::extract::Request>>::call(&mut router, req)
                        .await
                        .unwrap_or_else(|never| match never {});
                resp.status()
            }
        };
        for path in [
            "/v1beta/models/gemini-2.5-pro:generateContent",
            "/gemini/v1beta/models/gemini-2.5-pro:streamGenerateContent",
            "/gemini/v1/models/gemini-2.5-pro:countTokens",
        ] {
            assert_ne!(
                status_of(path).await,
                axum::http::StatusCode::NOT_FOUND,
                "{path} must reach the Gemini handler"
            );
        }
        assert_eq!(
            status_of("/v1beta-unknown/x").await,
            axum::http::StatusCode::NOT_FOUND
        );
    }

    /// `(method, path)` of every route registered in `build_router`, read from
    /// this file's source so a new route cannot skip the route-table test.
    fn registered_routes() -> Vec<(String, String)> {
        let src = include_str!("server.rs");
        let start = src.find("fn build_router(").expect("build_router");
        let end = start + src[start..].find(".with_state(").expect("with_state");
        let body = &src[start..end];
        let mut routes = Vec::new();
        let mut rest = body;
        while let Some(i) = rest.find(".route(") {
            rest = &rest[i + ".route(".len()..];
            let open = rest.find('"').expect("route path");
            let close = open + 1 + rest[open + 1..].find('"').expect("route path end");
            let path = rest[open + 1..close].to_string();
            let after = &rest[close..];
            let method = [("get(", "GET"), ("post(", "POST"), ("any(", "POST")]
                .iter()
                .filter_map(|(needle, m)| after.find(needle).map(|at| (at, *m)))
                .min_by_key(|(at, _)| *at)
                .map(|(_, m)| m)
                .expect("route method");
            routes.push((method.to_string(), path));
        }
        routes
    }

    async fn call_router(
        router: &mut Router,
        method: &str,
        path: &str,
        peer: access_guard::PeerInfo,
        host: &str,
    ) -> (axum::http::StatusCode, String) {
        let mut req = axum::extract::Request::builder()
            .method(method)
            .uri(path)
            .header("host", host)
            .header("content-type", "application/json")
            .body(axum::body::Body::from("{}"))
            .unwrap();
        req.extensions_mut().insert(peer);
        let resp = <Router as tower::Service<axum::extract::Request>>::call(router, req)
            .await
            .unwrap_or_else(|never| match never {});
        let status = resp.status();
        let body = http_body_util::BodyExt::collect(resp.into_body())
            .await
            .map(|b| String::from_utf8_lossy(&b.to_bytes()).into_owned())
            .unwrap_or_default();
        (status, body)
    }

    /// CCS-029: the router has exactly one auth middleware layer.
    #[test]
    fn router_has_exactly_one_auth_layer() {
        let src = include_str!("server.rs");
        let start = src.find("fn build_router(").expect("build_router");
        let end = start + src[start..].find(".with_state(").expect("with_state");
        let needle = concat!("from_fn", "_with_state(");
        assert_eq!(src[start..end].matches(needle).count(), 1);
        assert_eq!(src[start..end].matches("access_guard::enforce").count(), 1);
    }

    /// CCS-029: every route except `/health` and `/claude-desktop/*` returns 401
    /// to a non-local peer without a token, including the image and search routes.
    #[tokio::test]
    async fn every_route_requires_the_token_from_a_non_local_peer() {
        let server = test_server();
        let mut router = server.build_router(AccessGuard::new(
            "ccsp-test-token-0123456789abcdef".to_string(),
        ));
        let lan = access_guard::PeerInfo {
            remote: "192.168.1.20:50000".parse().unwrap(),
            local: "192.168.1.5:15721".parse().unwrap(),
        };
        let routes = registered_routes();
        assert!(routes.len() >= 40, "route parser found only {routes:?}");
        for required in [
            "/alpha/search",
            "/codex/v1/alpha/search",
            "/images/generations",
            "/v1/v1/images/generations",
            "/images/edits",
            "/codex/v1/images/edits",
            "/status",
        ] {
            assert!(
                routes.iter().any(|(_, path)| path == required),
                "{required} must be registered"
            );
        }
        for (method, path) in &routes {
            let path = path.replace("{*path}", "models/gemini-2.5-pro:generateContent");
            let (status, body) =
                call_router(&mut router, method, &path, lan, "192.168.1.5:15721").await;
            // The guard's own rejection; exempt routes may still answer 401
            // from their own credential check (the Claude Desktop gateway).
            let guard_rejected = status == axum::http::StatusCode::UNAUTHORIZED
                && body.contains("CC Switch proxy access token required");
            if path == "/health" || path.starts_with("/claude-desktop/") {
                assert!(
                    !guard_rejected,
                    "{method} {path} is exempt from the proxy token: {body}"
                );
            } else {
                assert!(
                    guard_rejected,
                    "{method} {path} must require the token, got {status}: {body}"
                );
            }
        }
    }

    /// CCS-029: on a 0.0.0.0 bind, a DNS-rebinding page (loopback peer, foreign
    /// Host, no Origin) cannot read `/status`.
    #[tokio::test]
    async fn rebinding_host_is_rejected_on_a_wildcard_bind() {
        let db = Arc::new(Database::memory().expect("memory db"));
        let server = ProxyServer::new(
            ProxyConfig {
                listen_address: "0.0.0.0".into(),
                listen_port: 0,
                ..ProxyConfig::default()
            },
            db,
            None,
        );
        let mut router = server.build_router(AccessGuard::new(
            "ccsp-test-token-0123456789abcdef".to_string(),
        ));
        let loopback = access_guard::PeerInfo {
            remote: "127.0.0.1:50000".parse().unwrap(),
            local: "127.0.0.1:15721".parse().unwrap(),
        };
        let (status, _) = call_router(
            &mut router,
            "GET",
            "/status",
            loopback,
            "attacker.example:15721",
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn dropping_a_running_server_frees_its_port() {
        let server = test_server();
        let info = server.start().await.expect("start");
        drop(server);
        assert!(wait_until_port_is_free(info.port).await, "port still bound");
    }
}
