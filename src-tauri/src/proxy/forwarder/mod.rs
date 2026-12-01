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
    thinking_rectifier::{
        normalize_thinking_type, rectify_anthropic_request, should_rectify_thinking_signature,
    },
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

#[cfg(test)]
mod alloc_tests;
mod attempt;
mod headers;
mod helpers;
mod response;
mod retry;
pub(crate) mod shadow;
#[cfg(test)]
mod tests;

use helpers::*;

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
    pub claude_api_format: Option<crate::proxy::kinds::ApiFormat>,
    /// 实际发往上游的模型名（路由接管/模型映射后的真值）。
    ///
    /// usage 归因不能依赖 ctx.request_model（映射前的客户端别名）：上游响应
    /// 缺失 model 或回显别名时，接管流量会被记成 claude-* 并按其定价计费。
    pub outbound_model: Option<String>,
    /// 活跃连接 RAII guard：随响应一起流转到 response_processor / handle_claude_transform，
    /// 最终被 move 进流式 body future（或非流式响应作用域），覆盖整个响应生命周期。
    pub(crate) connection_guard: Option<ActiveConnectionGuard>,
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
    /// CCS-1108: an atomic counter; no status write lock, no task on drop.
    live: Arc<super::types::LiveCounters>,
    /// The provider limit slot of the answering attempt (CCS-705): held
    /// for as long as the response, stream included, is being relayed.
    limit_permit: Option<crate::proxy::routing::limits::LimitPermit>,
}

impl ActiveConnectionGuard {
    pub(crate) fn acquire(live: Arc<super::types::LiveCounters>) -> Self {
        live.connection_opened();
        Self {
            live,
            limit_permit: None,
        }
    }
}

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.live.connection_closed();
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
    /// 超时策略（CCS-503）
    timeouts: crate::proxy::timeout_policy::TimeoutPolicy,
    /// 故障转移是否开启：仅决定成功响应是否在重试循环内预读/校验
    failover_enabled: bool,
    /// 单个客户端请求最多尝试的 provider 数。
    ///
    /// 由 `AppProxyConfig.max_retries` (UI: "请求失败时的重试次数, 0-10") 派生：
    /// `max_attempts = max_retries + 1`，所以 max_retries=0 表示仅尝试一家、
    /// max_retries=3（默认）表示最多 4 家。loop 同时受 providers.len() 自然限制。
    max_attempts: usize,
    /// Attempt outcomes for the routing explanation ("A failed: 502").
    attempts: std::sync::Mutex<Vec<String>>,
    /// Rewrites decided by routing rules (CCS-702).
    route: RouteOverrides,
    /// The app's retry policy (CCS-706).
    retry: crate::proxy::routing::retry_policy::RetryPolicy,
    /// Upstream bodies prepared for this request, by
    /// [`RequestForwarder::prepared_body_key`] (CCS-513).
    prepared: std::sync::Mutex<std::collections::HashMap<String, Arc<PreparedBody>>>,
    /// Limit slot of the current attempt (CCS-705); handed to the
    /// response's connection guard when the attempt answers.
    held_limit: std::sync::Mutex<Option<crate::proxy::routing::limits::LimitPermit>>,
    /// Prompt token estimate computed with the request's routing features
    /// (CCS-1107); `None` walks the body when a TPM limit needs it.
    token_estimate: Option<u64>,
    /// Model the latest attempt sent upstream (CCS-1009: error metrics).
    last_outbound_model: std::sync::Mutex<Option<String>>,
    /// The status's atomic counters, read once per request (CCS-1108).
    live: std::sync::OnceLock<Arc<super::types::LiveCounters>>,
}

/// An upstream request body ready to send, with what was derived while
/// preparing it (CCS-513). Shared by every attempt with the same key.
pub(crate) struct PreparedBody {
    pub body: Value,
    /// `body` serialized (empty for GET/HEAD).
    pub bytes: Bytes,
    pub outbound_model: Option<String>,
    pub resolved_claude_api_format: Option<crate::proxy::kinds::ApiFormat>,
    pub needs_transform: bool,
    pub effective_endpoint: String,
    pub passthrough_query: Option<String>,
    pub codex_anthropic_one_m: bool,
    pub request_is_streaming: bool,
}

/// Model / API format rewrites a routing rule or alias decided (CCS-702).
#[derive(Debug, Clone, Default)]
pub struct RouteOverrides {
    /// Alias target: replaces the client model before provider mapping.
    pub alias_model: Option<String>,
    /// Outbound model, applied after provider model mapping.
    pub model: Option<String>,
    /// Upstream API format for Claude-app providers (not for managed-auth
    /// providers, whose format is fixed).
    pub api_format: Option<crate::proxy::kinds::ApiFormat>,
    /// Limit-queue priority a routing rule set (CCS-1314).
    pub priority: crate::proxy::routing::limits::RequestPriority,
}

impl RequestForwarder {
    /// One attempt against `provider`, outside the failover loop: no retry,
    /// no breaker, cooldown or quota bookkeeping. For auxiliary calls whose failure
    /// must not count against the provider, such as
    /// `/v1/messages/count_tokens` (CCS-709). The request goes through the
    /// same mapping, URL, header and auth handling as a normal attempt.
    #[allow(clippy::too_many_arguments)]
    pub async fn forward_single(
        &self,
        app_type: &AppType,
        method: http::Method,
        provider: &Provider,
        endpoint: &str,
        body: &Value,
        headers: &axum::http::HeaderMap,
        extensions: &Extensions,
    ) -> Result<ProxyResponse, ProxyError> {
        let adapter = get_adapter(app_type);
        self.forward_with(
            app_type,
            &method,
            provider,
            endpoint,
            body,
            headers,
            extensions,
            adapter.as_ref(),
            // A one-off body: not worth keeping in the prepared-body cache.
            false,
            // CCS-1001: no cooldown or quota updates either.
            false,
        )
        .await
        .map(|(response, _, _)| response)
    }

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
        timeouts: crate::proxy::timeout_policy::TimeoutPolicy,
        failover_enabled: bool,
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
            failover_enabled,
            max_attempts,
            attempts: Default::default(),
            route: RouteOverrides::default(),
            retry: Default::default(),
            prepared: Default::default(),
            held_limit: Default::default(),
            token_estimate: None,
            last_outbound_model: Default::default(),
            live: Default::default(),
        }
    }

    /// The status's atomic counters (one read lock per forwarder).
    async fn live(&self) -> Arc<super::types::LiveCounters> {
        if let Some(live) = self.live.get() {
            return live.clone();
        }
        let live = self.status.read().await.live.clone();
        self.live.get_or_init(|| live).clone()
    }

    /// Cache key of the body `forward` would prepare for `provider`, or
    /// `None` when the preparation may depend on more than the key captures
    /// (CCS-513). Only Claude-app requests to Anthropic / OpenAI Chat /
    /// OpenAI Responses upstreams are shared: Copilot, Codex OAuth and Gemini
    /// Native preparation reads per-account or per-session state, local
    /// request overrides rewrite arbitrary fields, and Codex / Grok / Claude
    /// Desktop map models per provider in ways the key does not capture.
    /// The key holds everything provider-specific the preparation reads:
    /// API format, outbound model (provider mapping → rule override →
    /// `[1m]` strip), image capability of that model, and
    /// [`crate::proxy::providers::request_body_profile`].
    fn prepared_body_key(
        &self,
        app_type: &AppType,
        provider: &Provider,
        body: &Value,
        endpoint: &str,
        is_copilot: bool,
        adapter: &dyn ProviderAdapter,
    ) -> Option<String> {
        use crate::proxy::kinds::{ApiFormat, ProviderKind};
        if !matches!(app_type, AppType::Claude)
            || adapter.name() != "Claude"
            || is_copilot
            || ProviderKind::is_codex_oauth(provider)
            || provider
                .meta
                .as_ref()
                .is_some_and(|m| m.local_proxy_request_overrides.is_some())
        {
            return None;
        }
        let format = self
            .route
            .api_format
            .unwrap_or_else(|| crate::proxy::providers::claude_api_format(provider));
        if format == ApiFormat::GeminiNative {
            return None;
        }
        let client_model = body.get("model").and_then(Value::as_str);
        let model = match (&self.route.model, client_model) {
            (Some(forced), _) => forced.clone(),
            (None, Some(model)) => {
                crate::proxy::model_mapper::ModelMapping::from_provider(provider).map_model(model)
            }
            (None, None) => String::new(),
        };
        let model = crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(&model);
        let image = crate::model_capabilities::image_input_capability_from_settings(
            &provider.settings_config,
            model.trim(),
            self.rectifier_config.request_media_heuristic,
        );
        // CCS-710: the provider's prompt-caching policy shapes the body too.
        let prompt_caching = provider
            .meta
            .as_ref()
            .and_then(|m| m.prompt_caching.as_ref())
            .filter(|c| c.enabled);
        Some(format!(
            "{format}|{endpoint}|{model}|img={image:?}|{}|pc={prompt_caching:?}",
            crate::proxy::providers::request_body_profile(provider)
        ))
    }

    fn prepared_body(&self, key: &str) -> Option<Arc<PreparedBody>> {
        self.prepared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned()
    }

    fn store_prepared_body(&self, key: String, body: Arc<PreparedBody>) {
        self.prepared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, body);
    }

    /// Applies the app's retry policy (CCS-706).
    pub fn with_retry_policy(
        mut self,
        retry: crate::proxy::routing::retry_policy::RetryPolicy,
    ) -> Self {
        self.retry = retry;
        self
    }

    /// Uses the token estimate already computed for routing (CCS-1107).
    pub fn with_token_estimate(mut self, tokens: u64) -> Self {
        self.token_estimate = Some(tokens);
        self
    }

    /// Applies the routing rule's rewrites to every attempt.
    pub fn with_route_overrides(mut self, route: RouteOverrides) -> Self {
        self.route = route;
        self
    }

    /// Records one attempt outcome for the routing explanation.
    fn note_attempt(&self, note: String) {
        self.attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(note);
    }

    /// Replaces the limit slot of the current attempt (`None` releases it).
    fn hold_limit(&self, permit: Option<crate::proxy::routing::limits::LimitPermit>) {
        *self.held_limit.lock().unwrap_or_else(|e| e.into_inner()) = permit;
    }

    fn take_limit(&self) -> Option<crate::proxy::routing::limits::LimitPermit> {
        self.held_limit
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// Model the latest attempt sent upstream, if one was sent.
    pub fn last_outbound_model(&self) -> Option<String> {
        self.last_outbound_model
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn note_outbound_model(&self, model: Option<&str>) {
        if let Some(model) = model.filter(|m| !m.is_empty()) {
            *self
                .last_outbound_model
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(model.to_string());
        }
    }

    /// Attempt outcomes recorded so far (drained).
    pub fn take_attempts(&self) -> Vec<String> {
        std::mem::take(&mut *self.attempts.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Short form of an attempt error for the routing explanation.
fn attempt_error_label(error: &ProxyError) -> String {
    match error {
        ProxyError::UpstreamError { status, .. } => format!("HTTP {status}"),
        ProxyError::Timeout(_) | ProxyError::StreamIdleTimeout(_) => "timeout".to_string(),
        ProxyError::ForwardFailed(_) => "connection failed".to_string(),
        other => {
            let text = other.to_string();
            text.chars().take(80).collect()
        }
    }
}
