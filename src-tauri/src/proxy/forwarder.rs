//! 请求转发器
//!
//! 负责将请求转发到上游Provider，支持故障转移

use super::hyper_client::ProxyResponse;
use super::{
    body_filter::filter_private_params_with_whitelist,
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
    thinking_rectifier::{rectify_anthropic_request, should_rectify_thinking_signature},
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
        None | Some("") => Err(ProxyError::AuthError(
            "Codex 官方登录不可用，请先在 Codex 中完成 ChatGPT 登录".to_string(),
        )),
        Some(value) if value.contains(PROXY_AUTH_PLACEHOLDER) => Err(ProxyError::AuthError(
            "已切换到 OpenAI 官方供应商，请重启 Codex 或新建会话以加载官方登录配置".to_string(),
        )),
        Some(_) => Ok(()),
    }
}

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
    /// Concurrency slot on the serving provider (PX-08); moved into the
    /// connection guard so it is held until the response body ends.
    pub(crate) concurrency_permit: Option<tokio::sync::OwnedSemaphorePermit>,
    /// Time this request waited for a provider concurrency slot (PX-08).
    pub queue_wait_ms: Option<u64>,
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
    /// Provider concurrency slot released together with the response (PX-08).
    _slot: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl ActiveConnectionGuard {
    pub(crate) async fn acquire(status: Arc<RwLock<ProxyStatus>>) -> Self {
        {
            let mut s = status.write().await;
            s.active_connections = s.active_connections.saturating_add(1);
        }
        Self {
            status,
            _slot: None,
        }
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
    /// 非流式请求超时（秒）
    non_streaming_timeout: std::time::Duration,
    /// 流式请求响应头等待超时（秒）
    streaming_first_byte_timeout: std::time::Duration,
    /// 单个客户端请求最多尝试的 provider 数。
    ///
    /// 由 `AppProxyConfig.max_retries` (UI: "请求失败时的重试次数, 0-10") 派生：
    /// `max_attempts = max_retries + 1`，所以 max_retries=0 表示仅尝试一家、
    /// max_retries=3（默认）表示最多 4 家。loop 同时受 providers.len() 自然限制。
    max_attempts: usize,
    /// Same-provider retries for transient errors (FEAT-13).
    per_provider_retries: u32,
    retry_backoff: std::time::Duration,
    /// Full per-app policy (concurrency limits, emergency provider, ...).
    policy: super::types::FailoverPolicy,
    /// Sticky-routing key of this request when sticky sessions are on (PX-07).
    sticky_key: Option<String>,
    /// Park time parsed from the last rate-limit response (PX-01).
    rate_limit_hint: std::sync::Mutex<Option<std::time::Duration>>,
    /// Per-request annotations (queue wait, side-request flag) (PX-03/08).
    meta: Option<Arc<super::request_meta::RequestMeta>>,
    /// Matched routing rule target: (provider id, model rewrite) (PX-02).
    routing_target: Option<(String, Option<String>)>,
    /// Database for provider hooks (PX-10).
    db: Option<Arc<crate::database::Database>>,
    /// Passthrough routes (RT-01, CA-18): the app the request is accounted
    /// to (breakers, slots, hooks, status) instead of the protocol's app type.
    /// Such requests never switch a live config.
    accounting_app: Option<&'static str>,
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

    /// [`Self::apply_media_prevention`] for a borrow-or-clone body: copies the
    /// request only when images will actually be replaced (NX-01).
    fn apply_media_prevention_cow(
        &self,
        body: &mut std::borrow::Cow<'_, Value>,
        provider: &Provider,
    ) -> usize {
        if !(self.rectifier_config.enabled && self.rectifier_config.request_media_fallback) {
            return 0;
        }
        if !super::media_sanitizer::should_replace_images_for_text_only_model(
            body,
            provider,
            self.rectifier_config.request_media_heuristic,
        ) {
            return 0;
        }
        self.apply_media_prevention(body.to_mut(), provider)
    }

    /// 反应式 media 重试判定：上游因图片输入报错后，是否应替换图片块并对同一供应商重试一次。
    ///
    /// 受 `enabled && request_media_fallback` 管辖；不涉及 `request_media_heuristic`——
    /// 这里是上游"实测"错误后的纯恢复，不是预测，故启发式开关与它无关。
    fn media_retry_should_trigger(
        &self,
        adapter_name: &str,
        already_retried: bool,
        provider_body: &Value,
        error: &ProxyError,
    ) -> bool {
        matches!(adapter_name, "Claude" | "Codex")
            && self.rectifier_config.enabled
            && self.rectifier_config.request_media_fallback
            && !already_retried
            && super::media_sanitizer::contains_image_blocks(provider_body)
            && super::media_sanitizer::is_unsupported_image_error(error)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        router: Arc<ProviderRouter>,
        non_streaming_timeout: u64,
        status: Arc<RwLock<ProxyStatus>>,
        current_providers: Arc<RwLock<std::collections::HashMap<String, (String, String)>>>,
        gemini_shadow: Arc<GeminiShadowStore>,
        codex_chat_history: Arc<CodexChatHistoryStore>,
        failover_manager: Arc<FailoverSwitchManager>,
        app_handle: Option<tauri::AppHandle>,
        current_provider_id_at_start: String,
        session_id: String,
        session_client_provided: bool,
        streaming_first_byte_timeout: u64,
        _streaming_idle_timeout: u64,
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
            non_streaming_timeout: std::time::Duration::from_secs(non_streaming_timeout),
            streaming_first_byte_timeout: std::time::Duration::from_secs(
                streaming_first_byte_timeout,
            ),
            max_attempts,
            per_provider_retries: 0,
            retry_backoff: std::time::Duration::from_millis(500),
            policy: super::types::FailoverPolicy::default(),
            sticky_key: None,
            rate_limit_hint: std::sync::Mutex::new(None),
            meta: None,
            routing_target: None,
            db: None,
            accounting_app: None,
        }
    }

    /// Account the request to `app` and allow up to `max_attempts`
    /// providers (the passthrough chain, RT-01/RT-02).
    pub fn with_passthrough(mut self, app: &'static str, max_attempts: usize) -> Self {
        self.accounting_app = Some(app);
        self.max_attempts = max_attempts.max(1);
        self
    }

    /// The app id breakers, slots and hooks are keyed on.
    fn accounting_app<'a>(&self, app_type: &'a AppType) -> &'a str {
        self.accounting_app.unwrap_or(app_type.as_str())
    }

    /// Attach the request metadata, the matched routing target and the
    /// database used for provider hooks (PX-02/03/08/10).
    pub fn with_request_tools(
        mut self,
        meta: Arc<super::request_meta::RequestMeta>,
        routing_target: Option<(String, Option<String>)>,
        db: Arc<crate::database::Database>,
    ) -> Self {
        self.meta = Some(meta);
        self.routing_target = routing_target;
        self.db = Some(db);
        self
    }

    fn is_side_request(&self) -> bool {
        self.meta.as_ref().is_some_and(|m| m.side.is_some())
    }

    /// Whether serving a request from `provider` should switch the app's
    /// current provider. Routed requests (PX-02) and side requests
    /// (PX-04/05) never switch live configs.
    fn should_switch_to(&self, provider: &Provider) -> bool {
        self.routing_target.is_none()
            && self.accounting_app.is_none()
            && !self.is_side_request()
            && self.current_provider_id_at_start.as_str() != provider.id.as_str()
    }

    /// Model rewrite of the routing rule for this provider (PX-02).
    fn routing_model_rewrite(&self, provider: &Provider) -> Option<&str> {
        match &self.routing_target {
            Some((id, Some(model))) if id == &provider.id => Some(model.as_str()),
            _ => None,
        }
    }

    /// Set the sticky-routing key recorded on success (PX-07).
    pub fn with_sticky_key(mut self, key: Option<String>) -> Self {
        self.sticky_key = key;
        self
    }

    /// Remember the park time of a rate-limit response (PX-01).
    pub(crate) fn set_rate_limit_hint(&self, hint: Option<std::time::Duration>) {
        *self
            .rate_limit_hint
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = hint;
    }

    fn take_rate_limit_hint(&self) -> Option<std::time::Duration> {
        self.rate_limit_hint
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    fn peek_rate_limit_hint(&self) -> bool {
        self.rate_limit_hint
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Bookkeeping shared by every successful attempt: latency sample
    /// (PX-06) and sticky pin (PX-07).
    fn note_success(&self, provider: &Provider, app_type: &str, ttfb: std::time::Duration) {
        if self.is_side_request() {
            return;
        }
        self.router.record_latency(&provider.id, app_type, ttfb);
        if let Some(key) = self.sticky_key.as_deref() {
            self.router.pin_session(app_type, key, &provider.id);
        }
    }

    async fn record_success_result(
        &self,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: bool,
    ) {
        if used_half_open_permit {
            if let Err(e) = self
                .router
                .record_result(provider_id, app_type, true, true, None)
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
                .record_result(&provider_id, &app_type, false, true, None)
                .await
            {
                log::warn!(
                    "[{app_type}] 异步记录 Provider 成功结果失败: provider_id={provider_id}, error={e}"
                );
            }
        });
    }

    /// 整流（thinking signature 或 budget）重试失败后的统一收尾。
    ///
    /// `None` 表示已记录熔断器、累积 `last_error`/`last_provider`，
    /// 调用方应 `continue` 让下一家 provider 继续故障转移；
    /// `Some(ForwardError)` 表示是客户端错误，没有 provider 能修复，
    /// 调用方应直接 `return` 把错误返回给客户端。
    #[allow(clippy::too_many_arguments)]
    async fn handle_rectifier_retry_failure(
        &self,
        retry_err: ProxyError,
        provider: &Provider,
        app_type_str: &str,
        used_half_open_permit: bool,
        rectifier_label: &str,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> Option<ForwardError> {
        // Provider 错误：本家上游/网络确实出问题，下一家 provider 可能可用 → 继续故障转移。
        // 客户端错误：整流后请求仍违法，下一家也修不好 → 直接返回。
        let is_provider_error = match &retry_err {
            ProxyError::Timeout(_) | ProxyError::ForwardFailed(_) => true,
            ProxyError::UpstreamError { status, .. } => *status >= 500,
            _ => false,
        };

        if is_provider_error {
            if let Err(err) = self
                .router
                .record_result(
                    &provider.id,
                    app_type_str,
                    used_half_open_permit,
                    false,
                    Some(retry_err.to_string()),
                )
                .await
            {
                log::warn!(
                    "[{app_type_str}] 记录 Provider 失败结果失败: provider_id={}, error={err}",
                    provider.id
                );
            }
            {
                let mut status = self.status.write().await;
                status.last_error = Some(format!(
                    "Provider {} {rectifier_label}重试失败: {}",
                    provider.name, retry_err
                ));
            }
            *last_error = Some(retry_err);
            *last_provider = Some(provider.clone());
            return None;
        }

        self.router
            .release_permit_neutral(&provider.id, app_type_str, used_half_open_permit)
            .await;
        let mut status = self.status.write().await;
        status.failed_requests += 1;
        status.last_error = Some(retry_err.to_string());
        if status.total_requests > 0 {
            status.success_rate =
                (status.success_requests as f32 / status.total_requests as f32) * 100.0;
        }
        Some(ForwardError {
            error: retry_err,
            provider: Some(provider.clone()),
        })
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
        body: &Value,
        headers: axum::http::HeaderMap,
        extensions: Extensions,
        providers: Vec<Provider>,
    ) -> Result<ForwardResult, ForwardError> {
        let guard = ActiveConnectionGuard::acquire(self.status.clone()).await;
        {
            let mut s = self.status.write().await;
            s.total_requests = s.total_requests.saturating_add(1);
            s.last_request_at = Some(chrono::Utc::now().to_rfc3339());
        }
        crate::usage_events::notify_proxy_state_changed();
        let result = self
            .forward_with_retry_inner(
                app_type, method, endpoint, body, headers, extensions, providers,
            )
            .await;
        // UX-04: breaker / health state changes once the attempt settles, so
        // tell the UI again (debounced) instead of making it poll.
        crate::usage_events::notify_proxy_state_changed();
        // 把 guard 注入到 Ok 结果，让它随响应一起流转到 response_processor，
        // 在流式 body 的 future 内才真正 drop。
        // Err 路径：guard 在函数 scope 内随返回值落地时自动 drop。
        result.map(|mut fr| {
            if let Some(meta) = &self.meta {
                meta.set_queue_wait_ms(fr.queue_wait_ms);
            }
            if let Some(waited) = fr.queue_wait_ms {
                log::info!(
                    "[{}] [PX-08] waited {waited} ms for a concurrency slot on {}",
                    app_type.as_str(),
                    fr.provider.name
                );
            }
            let mut guard = guard;
            guard._slot = fr.concurrency_permit.take();
            fr.connection_guard = Some(guard);
            fr
        })
    }

    /// Apply a failover policy's same-provider retry settings (FEAT-13).
    pub fn with_failover_policy(mut self, policy: &super::types::FailoverPolicy) -> Self {
        self.per_provider_retries = policy.per_provider_retries;
        self.retry_backoff = std::time::Duration::from_millis(policy.retry_backoff_ms);
        self.policy = policy.clone();
        self
    }

    /// Whether an attempt error is worth retrying on the *same* provider.
    fn is_transient_error(error: &ProxyError) -> bool {
        match error {
            ProxyError::Timeout(_) | ProxyError::ForwardFailed(_) => true,
            ProxyError::UpstreamError { status, .. } => {
                matches!(*status, 429 | 500 | 502 | 503 | 504)
            }
            _ => false,
        }
    }

    /// Backoff before same-provider retry `n` (1-based): base * 2^(n-1),
    /// with up to 25% jitter, capped at 8s.
    fn retry_delay(&self, n: u32) -> std::time::Duration {
        let base = self.retry_backoff.as_millis() as u64;
        let exp = base.saturating_mul(1u64 << (n.saturating_sub(1)).min(5));
        let jitter = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64)
            .unwrap_or(0))
            % (exp / 4 + 1);
        std::time::Duration::from_millis((exp + jitter).min(8_000))
    }

    fn categorize_proxy_error(&self, error: &ProxyError, provider: &Provider) -> ErrorCategory {
        // Authentication belongs to the Codex client for the built-in official
        // route. Retrying another provider would silently move the conversation
        // away from the selected official account and poison its health state.
        if super::providers::is_codex_official_provider(provider)
            && (matches!(error, ProxyError::AuthError(_))
                || matches!(
                    error,
                    ProxyError::UpstreamError {
                        status: 401 | 403,
                        ..
                    }
                ))
        {
            return ErrorCategory::NonRetryable;
        }

        match error {
            // 网络和上游错误：都应该尝试下一个供应商
            ProxyError::Timeout(_) => ErrorCategory::Retryable,
            ProxyError::ForwardFailed(_) => ErrorCategory::Retryable,
            // 上游 HTTP 错误：按状态码分桶。
            //
            // 客户端请求自身有问题的状态码无论换哪个 provider 都会被拒绝，
            // 继续轮询只会放大错误率、污染熔断器健康度、浪费配额：
            //   400 Bad Request / 422 Unprocessable Entity   ← 请求体格式或语义错误
            //   405 Method Not Allowed / 406 Not Acceptable  ← 方法或 Accept 错误
            //   413 Payload Too Large / 414 URI Too Long     ← 客户端构造超限
            //   415 Unsupported Media Type                    ← Content-Type 错误
            //   501 Not Implemented                           ← 上游协议确实不支持
            //
            // 其他 4xx（401/403/404/408/409/429/451 等）和全部 5xx 都保留
            // Retryable —— 换一家 provider 可能持有不同的 key、配额、地域或模型映射。
            ProxyError::UpstreamError { status, .. } => match *status {
                400 | 405 | 406 | 413 | 414 | 415 | 422 | 501 => ErrorCategory::NonRetryable,
                _ => ErrorCategory::Retryable,
            },
            // Provider 级配置/转换问题：换一个 Provider 可能就能成功
            ProxyError::ConfigError(_) => ErrorCategory::Retryable,
            ProxyError::TransformError(_) => ErrorCategory::Retryable,
            ProxyError::AuthError(_) => ErrorCategory::Retryable,
            // 无可用供应商：所有供应商都试过了，无法重试
            ProxyError::NoAvailableProvider => ErrorCategory::NonRetryable,
            // 其他错误（数据库/内部错误等）：不是换供应商能解决的问题
            _ => ErrorCategory::NonRetryable,
        }
    }
}

mod logging;
#[allow(unused_imports)]
use logging::*;
mod endpoint;
#[allow(unused_imports)]
use endpoint::*;
mod headers;
#[allow(unused_imports)]
use headers::*;
mod overrides;
#[allow(unused_imports)]
use overrides::*;
mod cache_trace;
#[allow(unused_imports)]
use cache_trace::*;

mod attempt;
mod retry;
mod send;
#[cfg(test)]
mod tests;
mod validate;
