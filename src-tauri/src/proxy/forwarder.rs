//! 请求转发器
//!
//! 负责将请求转发到上游Provider，支持故障转移

use super::hyper_client::ProxyResponse;
use super::{
    body_filter::filter_private_params_with_whitelist,
    circuit_breaker::HalfOpenPermit,
    content_encoding::{decompress_body, get_content_encoding},
    error::*,
    failover_switch::FailoverSwitchManager,
    json_canonical::{canonicalize_value, short_value_hash},
    log_codes::fwd as log_fwd,
    provider_router::ProviderRouter,
    providers::{
        codex_chat_history::CodexChatHistoryStore, gemini_shadow::GeminiShadowStore, get_adapter,
        AuthInfo, AuthStrategy, ProviderAdapter, ProviderType,
    },
    thinking_budget_rectifier::{rectify_thinking_budget, should_rectify_thinking_budget},
    thinking_rectifier::{
        normalize_thinking_type, rectify_anthropic_request, should_rectify_thinking_signature,
    },
    timeout_policy::TimeoutPolicy,
    types::{CopilotOptimizerConfig, OptimizerConfig, ProxyStatus, RectifierConfig},
    ProxyError,
};
use crate::commands::{CodexOAuthState, CopilotAuthState};
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use crate::proxy::providers::copilot_auth::CopilotAuthManager;
use crate::{
    app_config::AppType,
    provider::{LocalProxyRequestOverrides, Provider},
};
use bytes::Bytes;
use futures::StreamExt;
use http::Extensions;
use serde_json::Value;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::RwLock;

const PROXY_AUTH_PLACEHOLDER: &str = "PROXY_MANAGED";

fn validate_codex_official_authorization(headers: &http::HeaderMap) -> Result<(), ProxyError> {
    let authorization = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(str::trim);
    match authorization {
        None | Some("") => Err(ProxyError::AuthError(crate::tr!(
            "proxy.codexOfficialLoginUnavailable"
        ))),
        Some(value) if value.contains(PROXY_AUTH_PLACEHOLDER) => Err(ProxyError::AuthError(
            crate::tr!("proxy.codexSwitchedToOfficial"),
        )),
        Some(_) => Ok(()),
    }
}

mod auth;
mod copilot;
mod headers;
mod helpers;
mod overrides;
mod rectifiers;
mod request_builder;
mod resolution;
mod retry;
mod send;
mod validation;
use headers::{
    assemble_upstream_headers, build_anthropic_beta_value, resolve_custom_user_agent, HeaderPlan,
};
use helpers::*;
use overrides::*;
use request_builder::{PreparedRequest, RouteFlags};
use retry::AttemptCtx;
use send::UpstreamSend;

pub struct ForwardResult {
    pub response: ProxyResponse,
    pub provider: Provider,
    pub claude_api_format: Option<String>,
    /// 实际发往上游的模型名（路由接管/模型映射后的真值）。
    ///
    /// usage 归因不能依赖 ctx.request_model（映射前的客户端别名）：上游响应
    /// 缺失 model 或回显别名时，接管流量会被记成 claude-* 并按其定价计费。
    pub outbound_model: Option<String>,
    /// 活跃连接 RAII guard：随响应一起流转到 response_processor / handle_claude_transform，
    /// 最终被 move 进流式 body future（或非流式响应作用域），覆盖整个响应生命周期。
    pub(crate) connection_guard: Option<ActiveConnectionGuard>,
    /// FIX-29: set for streamed responses; moved into `connection_guard`.
    pub(crate) stream_health: Option<StreamHealthReporter>,
}

pub struct ForwardError {
    pub error: ProxyError,
    pub provider: Option<Provider>,
}

/// 活跃连接 RAII guard
///
/// 构造时把 `ProxyStatus.active_connections` +1；Drop 时在 tokio runtime 上调度
/// 一个异步任务执行 -1，从而支持把 guard move 进流式 body future（stream 自然结束
/// 时 guard 与 future 一起 drop）。
///
/// 设计动机：之前在 `forward_with_retry` 出口处同步 -1，但流式响应的 body 实际
/// 在 `create_logged_passthrough_stream` 内还会继续 yield 字节流，导致 UI 的
/// `active_connections` 计数过早归零。RAII guard 让"减量"由 Rust 类型系统驱动，
/// 不需要每条出口路径都手动调用。
pub(crate) struct ActiveConnectionGuard {
    status: Arc<RwLock<ProxyStatus>>,
    /// FIX-29: breaker verdict for a streamed response, decided when the
    /// stream ends (see [`ActiveConnectionGuard::report_stream_outcome`]).
    stream_health: Option<StreamHealthReporter>,
}

impl ActiveConnectionGuard {
    pub(crate) async fn acquire(status: Arc<RwLock<ProxyStatus>>) -> Self {
        {
            let mut s = status.write().await;
            s.active_connections = s.active_connections.saturating_add(1);
        }
        Self {
            status,
            stream_health: None,
        }
    }

    /// Whether the response's outcome still has to be reported.
    pub(crate) fn awaits_stream_outcome(&self) -> bool {
        self.stream_health.is_some()
    }

    /// FIX-29: report how the streamed response ended — a stream error,
    /// timeout, truncation or SSE `error` event is a provider failure. Only
    /// the first report counts; dropping the guard without one (client
    /// disconnect) releases a HalfOpen probe slot without a verdict.
    pub(crate) fn report_stream_outcome(&mut self, outcome: Result<(), String>) {
        if let Some(reporter) = self.stream_health.take() {
            reporter.report(outcome);
        }
    }
}

/// FIX-29: carries a streamed response's breaker bookkeeping (and its HalfOpen
/// permit) until the stream ends.
pub(crate) struct StreamHealthReporter {
    router: Arc<ProviderRouter>,
    provider_id: String,
    app_type: String,
    permit: Option<HalfOpenPermit>,
}

impl StreamHealthReporter {
    fn report(mut self, outcome: Result<(), String>) {
        let (success, error) = match outcome {
            Ok(()) => (true, None),
            Err(e) => (false, Some(e)),
        };
        let permit = self.permit.take();
        let (router, provider_id, app_type) = (
            self.router.clone(),
            std::mem::take(&mut self.provider_id),
            std::mem::take(&mut self.app_type),
        );
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        handle.spawn(async move {
            if let Err(e) = router
                .record_result(&provider_id, &app_type, permit, success, error)
                .await
            {
                log::warn!("[{app_type}] 记录流式结果失败: provider_id={provider_id}, error={e}");
            }
        });
    }
}

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        // Drop 不能 await：把减量操作调度到 tokio runtime
        let status = self.status.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let mut s = status.write().await;
                s.active_connections = s.active_connections.saturating_sub(1);
            });
        }
        // 没有 runtime 时静默丢失计数（仅 UI 展示用，可接受最终一致性）
    }
}

pub struct RequestForwarder {
    /// 共享的 ProviderRouter（持有熔断器状态）
    router: Arc<ProviderRouter>,
    status: Arc<RwLock<ProxyStatus>>,
    current_providers: Arc<RwLock<std::collections::HashMap<String, (String, String)>>>,
    gemini_shadow: Arc<GeminiShadowStore>,
    codex_chat_history: Arc<CodexChatHistoryStore>,
    /// 故障转移切换管理器
    failover_manager: Arc<FailoverSwitchManager>,
    /// AppHandle，用于发射事件和更新托盘
    app_handle: Option<tauri::AppHandle>,
    /// 请求开始时的"当前供应商 ID"（用于判断是否需要同步 UI/托盘）
    current_provider_id_at_start: String,
    /// 代理会话 ID（用于 Gemini Native shadow replay）
    session_id: String,
    /// Session ID 是否由客户端提供；生成值不能作为上游缓存身份。
    session_client_provided: bool,
    /// 整流器配置
    rectifier_config: RectifierConfig,
    /// 优化器配置
    optimizer_config: OptimizerConfig,
    /// Copilot 优化器配置
    copilot_optimizer_config: CopilotOptimizerConfig,
    /// FIX-31: first-byte / idle / total limits shared by both transports
    timeouts: TimeoutPolicy,
    /// 单个客户端请求最多尝试的 provider 数。
    ///
    /// 由 `AppProxyConfig.max_retries` (UI: "请求失败时的重试次数, 0-10") 派生：
    /// `max_attempts = max_retries + 1`，所以 max_retries=0 表示仅尝试一家、
    /// max_retries=3（默认）表示最多 4 家。loop 同时受 providers.len() 自然限制。
    max_attempts: usize,
}

impl RequestForwarder {
    /// 预防式 media 降级：发送前对 text-only 模型把图片块替换为标记。
    ///
    /// 受 `enabled && request_media_fallback` 管辖；其中"启发式模型名单预测"
    /// 再受 `request_media_heuristic` 单独管辖（显式声明 text-only 始终生效）。
    /// 返回被替换的图片块数量（0 = 未触发或开关关闭）。
    fn apply_media_prevention(&self, body: &mut Value, provider: &Provider) -> usize {
        if !(self.rectifier_config.enabled && self.rectifier_config.request_media_fallback) {
            return 0;
        }
        let replaced_images = super::media_sanitizer::replace_images_for_text_only_model(
            body,
            provider,
            self.rectifier_config.request_media_heuristic,
        );
        if replaced_images > 0 {
            let model = body.get("model").and_then(Value::as_str).unwrap_or("");
            log::info!(
                "[Media] Replaced {replaced_images} image block(s) with {} for text-only provider={}, model={}",
                super::media_sanitizer::UNSUPPORTED_IMAGE_MARKER,
                provider.id,
                model
            );
        }
        replaced_images
    }

    /// 反应式 media 重试判定：上游因图片输入报错后，是否应替换图片块并对同一供应商重试一次。
    ///
    /// 受 `enabled && request_media_fallback` 管辖；不涉及 `request_media_heuristic`——
    /// 这里是上游"实测"错误后的纯恢复，不是预测，故启发式开关与它无关。
    fn media_retry_should_trigger(
        &self,
        supports_media_retry: bool,
        already_retried: bool,
        provider_body: &Value,
        error: &ProxyError,
    ) -> bool {
        supports_media_retry
            && self.rectifier_config.enabled
            && self.rectifier_config.request_media_fallback
            && !already_retried
            && super::media_sanitizer::contains_image_blocks(provider_body)
            && super::media_sanitizer::is_unsupported_image_error(error)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        router: Arc<ProviderRouter>,
        timeouts: TimeoutPolicy,
        status: Arc<RwLock<ProxyStatus>>,
        current_providers: Arc<RwLock<std::collections::HashMap<String, (String, String)>>>,
        gemini_shadow: Arc<GeminiShadowStore>,
        codex_chat_history: Arc<CodexChatHistoryStore>,
        failover_manager: Arc<FailoverSwitchManager>,
        app_handle: Option<tauri::AppHandle>,
        current_provider_id_at_start: String,
        session_id: String,
        session_client_provided: bool,
        rectifier_config: RectifierConfig,
        optimizer_config: OptimizerConfig,
        copilot_optimizer_config: CopilotOptimizerConfig,
        max_retries: u32,
    ) -> Self {
        // max_retries 是「失败后重试次数」语义，attempt 上限 = retries + 1。
        // saturating_add 防止 u32::MAX + 1 溢出。
        let max_attempts = (max_retries as usize).saturating_add(1);
        Self {
            router,
            status,
            current_providers,
            gemini_shadow,
            codex_chat_history,
            failover_manager,
            app_handle,
            current_provider_id_at_start,
            session_id,
            session_client_provided,
            rectifier_config,
            optimizer_config,
            copilot_optimizer_config,
            timeouts,
            max_attempts,
        }
    }

    async fn record_success_result(
        &self,
        provider_id: &str,
        app_type: &str,
        permit: Option<HalfOpenPermit>,
    ) {
        if permit.is_some() {
            if let Err(e) = self
                .router
                .record_result(provider_id, app_type, permit, true, None)
                .await
            {
                log::warn!(
                    "[{app_type}] 记录 Provider 成功结果失败: provider_id={provider_id}, error={e}"
                );
            }
            return;
        }

        let router = self.router.clone();
        let provider_id = provider_id.to_string();
        let app_type = app_type.to_string();
        tokio::spawn(async move {
            if let Err(e) = router
                .record_result(&provider_id, &app_type, None, true, None)
                .await
            {
                log::warn!(
                    "[{app_type}] 异步记录 Provider 成功结果失败: provider_id={provider_id}, error={e}"
                );
            }
        });
    }

    /// 转发请求（带故障转移）
    ///
    /// 这是 thin wrapper：在客户端请求维度记一次 `total_requests` / 调整
    /// `active_connections` / 刷新 `last_request_at`，无论 inner 走哪条出口路径，
    /// 出口处都会把 `active_connections` 回收。Per-attempt 维度（成功/失败/熔断
    /// 等）仍由 inner 内自行更新 `success_requests` / `failed_requests`。
    #[allow(clippy::too_many_arguments)]
    pub async fn forward_with_retry(
        &self,
        app_type: &AppType,
        method: http::Method,
        endpoint: &str,
        body: Value,
        headers: axum::http::HeaderMap,
        extensions: Extensions,
        providers: Arc<Vec<Provider>>,
    ) -> Result<ForwardResult, ForwardError> {
        let guard = ActiveConnectionGuard::acquire(self.status.clone()).await;
        {
            let mut s = self.status.write().await;
            s.total_requests = s.total_requests.saturating_add(1);
            s.last_request_at = Some(chrono::Utc::now().to_rfc3339());
        }
        let result = self
            .forward_with_retry_inner(
                app_type, method, endpoint, body, headers, extensions, &providers,
            )
            .await;
        // 把 guard 注入到 Ok 结果，让它随响应一起流转到 response_processor，
        // 在流式 body 的 future 内才真正 drop。
        // Err 路径：guard 在函数 scope 内随返回值落地时自动 drop。
        result.map(|mut fr| {
            let mut guard = guard;
            guard.stream_health = fr.stream_health.take();
            fr.connection_guard = Some(guard);
            fr
        })
    }

    /// 实际转发逻辑（不包含客户端维度的入口/出口计数）
    ///
    /// # Arguments
    /// * `app_type` - 应用类型
    /// * `method` - 客户端请求的 HTTP 方法（透传给上游，支持 GET/POST 等）
    /// * `endpoint` - API 端点
    /// * `body` - 请求体
    /// * `headers` - 请求头
    /// * `providers` - 已选择的 Provider 列表（由 RequestContext 提供，避免重复调用 select_providers）
    #[allow(clippy::too_many_arguments)]
    async fn forward_with_retry_inner(
        &self,
        app_type: &AppType,
        method: http::Method,
        endpoint: &str,
        body: Value,
        headers: axum::http::HeaderMap,
        extensions: Extensions,
        providers: &[Provider],
    ) -> Result<ForwardResult, ForwardError> {
        // 获取适配器
        let adapter = get_adapter(app_type);
        let app_type_str = app_type.as_str();

        if providers.is_empty() {
            return Err(ForwardError {
                error: ProxyError::NoAvailableProvider,
                provider: None,
            });
        }

        let mut last_error = None;
        let mut last_provider = None;
        let mut attempted_providers = 0usize;
        // PERF-06: the body is cloned only while another attempt may follow;
        // the last attempt takes it by value.
        let mut body = Some(body);

        // 单 Provider 场景下跳过熔断器检查（故障转移关闭时）
        let bypass_circuit_breaker = providers.len() == 1;

        // 依次尝试每个供应商
        for (index, provider) in providers.iter().enumerate() {
            // 上限检查：尊重用户在 AppProxyConfig.max_retries 上配置的「重试次数」。
            // 放在熔断器 allow 检查之前，避免在已经超限时还占用 HalfOpen 探测名额。
            if attempted_providers >= self.max_attempts {
                log::warn!(
                    "[{app_type_str}] 已达最大尝试次数上限 ({}/{}), 停止故障转移",
                    attempted_providers,
                    self.max_attempts
                );
                break;
            }

            // 发起请求前先获取熔断器放行许可（HalfOpen 会占用探测名额）
            // 单 Provider 场景下跳过此检查，避免熔断器阻塞所有请求
            let permit = if bypass_circuit_breaker {
                None
            } else {
                let allow = self
                    .router
                    .allow_provider_request(&provider.id, app_type_str)
                    .await;
                if !allow.allowed {
                    continue;
                }
                allow.permit
            };

            let last_attempt =
                index + 1 == providers.len() || attempted_providers + 1 >= self.max_attempts;
            let base_body = if last_attempt {
                body.take()
            } else {
                body.clone()
            };
            let Some(mut provider_body) = base_body else {
                break;
            };

            // PRE-SEND 优化器：每个 provider 独立决定是否优化
            // 每个 provider 用独立副本，避免 Bedrock 优化字段泄漏到非 Bedrock provider（failover 场景）
            if self.optimizer_config.enabled && is_bedrock_provider(provider) {
                if self.optimizer_config.thinking_optimizer {
                    super::thinking_optimizer::optimize(&mut provider_body, &self.optimizer_config);
                }
                if self.optimizer_config.cache_injection {
                    super::cache_injector::inject(&mut provider_body, &self.optimizer_config);
                }
            }

            attempted_providers += 1;

            // 更新状态中的当前 Provider 信息（per-attempt 维度的标识）
            //
            // total_requests / last_request_at / active_connections 已由
            // forward_with_retry wrapper 在客户端请求维度统一处理，这里只刷
            // 新「正在尝试哪个 provider」的展示字段。
            {
                let mut status = self.status.write().await;
                status.current_provider = Some(provider.name.clone());
                status.current_provider_id = Some(provider.id.clone());
            }

            // FIX-28: the permit lives in the attempt context; if this future
            // is dropped (client disconnect) the permit's Drop frees the slot.
            let ctx = AttemptCtx {
                app_type,
                app_type_str,
                method: &method,
                provider,
                endpoint,
                headers: &headers,
                extensions: &extensions,
                adapter: adapter.as_ref(),
                permit: std::sync::Mutex::new(permit),
            };

            // 转发请求（每个 Provider 只尝试一次，重试由客户端控制；整流器
            // 重试策略见 forwarder/retry.rs）
            match self.forward_attempt(&ctx, &provider_body).await {
                Ok(ok) => return Ok(self.finish_success(&ctx, ok).await),
                Err(e) => {
                    if let Some(result) = self
                        .handle_attempt_error(
                            &ctx,
                            e,
                            &mut provider_body,
                            attempted_providers,
                            providers.len(),
                            &mut last_error,
                            &mut last_provider,
                        )
                        .await
                    {
                        return result;
                    }
                }
            }
        }

        if attempted_providers == 0 {
            // providers 列表非空，但全部被熔断器拒绝（典型：HalfOpen 探测名额被占用）
            self.record_failed_request(crate::tr!("proxy.allProvidersTemporarilyUnavailable"))
                .await;
            return Err(ForwardError {
                error: ProxyError::NoAvailableProvider,
                provider: None,
            });
        }

        // 所有供应商都失败了
        self.record_failed_request(crate::tr!("proxy.allProvidersFailed"))
            .await;

        if let Some((log_code, log_message)) =
            build_terminal_failure_log(attempted_providers, providers.len(), last_error.as_ref())
        {
            log::warn!("[{app_type_str}] [{log_code}] {log_message}");
        }

        Err(ForwardError {
            error: last_error.unwrap_or(ProxyError::MaxRetriesExceeded),
            provider: last_provider,
        })
    }

    /// 转发单个请求（使用适配器）
    ///
    /// 成功时返回 `(response, claude_api_format, outbound_model)`，其中
    /// `outbound_model` 是最终发往上游的模型名（所有映射/改写之后）。
    ///
    /// Stages live in child modules: `request_builder` (model mapping, URL,
    /// body conversion), `headers` (auth + header assembly) and `send`
    /// (transport + response classification).
    #[allow(clippy::too_many_arguments)]
    async fn forward(
        &self,
        app_type: &AppType,
        method: &http::Method,
        provider: &Provider,
        endpoint: &str,
        body: &Value,
        headers: &axum::http::HeaderMap,
        extensions: &Extensions,
        adapter: &dyn ProviderAdapter,
    ) -> Result<(ProxyResponse, Option<String>, Option<String>), ProxyError> {
        // 使用适配器提取 base_url
        let base_url = adapter.extract_base_url(provider)?;
        let route = RouteFlags::new(app_type, provider, endpoint, &base_url);

        if route.codex_official_auth_passthrough {
            validate_codex_official_authorization(headers)?;
        }

        let prepared = self
            .prepare_request(
                app_type, provider, endpoint, body, headers, adapter, &route, base_url,
            )
            .await?;
        let PreparedRequest {
            url,
            effective_endpoint,
            body: filtered_body,
            resolved_claude_api_format,
            needs_transform,
            outbound_model,
            codex_anthropic_one_m,
            copilot_optimization,
        } = prepared;

        log_prompt_cache_trace(
            app_type,
            provider,
            &effective_endpoint,
            resolved_claude_api_format.as_deref(),
            &filtered_body,
            self.session_client_provided,
        );
        let request_is_streaming =
            is_streaming_request(&effective_endpoint, &filtered_body, headers);
        let force_identity_encoding = needs_transform
            || route.codex_responses_to_chat
            || route.codex_responses_to_anthropic
            || request_is_streaming;

        let (mut auth_headers, codex_oauth_session_headers) =
            self.resolve_auth_headers(adapter, provider).await?;
        let custom_user_agent = resolve_custom_user_agent(provider, &route);
        if let Some(ref optimization) = copilot_optimization {
            self.apply_copilot_optimization_headers(&mut auth_headers, optimization);
        }

        // 预计算上游 host 值（用于在原位替换 host header）
        let upstream_host = url
            .parse::<http::Uri>()
            .ok()
            .and_then(|u| u.authority().map(|a| a.to_string()));

        let should_send_anthropic_headers = adapter.is_anthropic_native()
            && matches!(resolved_claude_api_format.as_deref(), Some("anthropic"));
        let anthropic_beta_value = build_anthropic_beta_value(
            headers,
            should_send_anthropic_headers,
            route.codex_impersonate_claude_code,
            codex_anthropic_one_m,
        );

        let mut ordered_headers = assemble_upstream_headers(
            headers,
            HeaderPlan {
                route: &route,
                upstream_host,
                auth_headers: &auth_headers,
                force_identity_encoding,
                custom_user_agent,
                anthropic_beta_value,
                should_send_anthropic_headers,
                codex_oauth_session_headers,
            },
        );

        // 序列化请求体。GET/HEAD 是 idempotent/safe 方法，按 HTTP 语义不应携带 body；
        // 强行附带 JSON body 会让某些上游（如 Google Gemini 的 models.list）拒绝请求。
        let body_bytes = if matches!(method, &http::Method::GET | &http::Method::HEAD) {
            Vec::new()
        } else {
            serde_json::to_vec(&filtered_body).map_err(|e| {
                ProxyError::Internal(format!("Failed to serialize request body: {e}"))
            })?
        };

        apply_local_proxy_header_overrides(
            &mut ordered_headers,
            provider
                .meta
                .as_ref()
                .and_then(|meta| meta.local_proxy_request_overrides.as_ref()),
            route.is_copilot,
        );

        reject_proxy_placeholder_for_managed_account_upstream(&url, &ordered_headers)?;

        // 输出请求信息日志
        let tag = adapter.name();
        let request_model = filtered_body
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("<none>");
        log::info!("[{tag}] >>> 请求 URL: {url} (model={request_model})");
        if log::log_enabled!(log::Level::Debug) {
            if let Ok(body_str) = serde_json::to_string(&filtered_body) {
                log::debug!(
                    "[{tag}] >>> 请求体内容 ({}字节): {}",
                    body_str.len(),
                    body_str
                );
            }
        }

        let preserve_exact_header_case = should_preserve_exact_header_case(
            adapter.is_anthropic_native(),
            provider,
            resolved_claude_api_format.as_deref(),
            route.is_copilot,
        );

        let response = self
            .send_upstream(UpstreamSend {
                method,
                url: &url,
                headers: ordered_headers,
                extensions,
                body_bytes,
                request_is_streaming,
                preserve_exact_header_case,
            })
            .await?;

        let response = self
            .classify_upstream_response(
                response,
                request_is_streaming,
                route.codex_responses_to_anthropic,
                resolved_claude_api_format.as_deref(),
            )
            .await?;
        Ok((response, resolved_claude_api_format, outbound_model))
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod transport_tests;
