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

/// 整流重试失败后是否应换下一家 provider（REF-12：重试决策的纯函数）。
///
/// 超时、转发失败与上游 5xx 属于本家上游 / 网络问题，下一家可能可用 → 故障转移；
/// 其余（4xx、请求体问题等）说明整流后请求仍不合法，换谁都修不好 → 直接返回客户端。
pub(crate) fn rectifier_retry_should_fail_over(err: &ProxyError) -> bool {
    match err {
        ProxyError::Timeout(_) | ProxyError::ForwardFailed(_) => true,
        ProxyError::UpstreamError { status, .. } => *status >= 500,
        _ => false,
    }
}

/// `resolve_upstream_url` 的输入（REF-12）
pub(crate) struct UpstreamUrlInputs<'a> {
    pub base_url: &'a str,
    pub effective_endpoint: &'a str,
    pub passthrough_query: Option<&'a str>,
    pub is_full_url: bool,
    pub gemini_native: bool,
    pub codex_responses_to_chat: bool,
    pub codex_responses_to_anthropic: bool,
    pub build_url: &'a dyn Fn(&str, &str) -> String,
}

/// 决定最终上游 URL（REF-12：自 `forward` 拆出的纯函数）。
///
/// - Gemini Native：由 `resolve_gemini_native_url` 处理（模型在路径里）；
/// - 用户开启「完整 URL」，或 Codex 转换路径下 base URL 已以目标端点结尾
///   （`/chat/completions`、`/v1/messages`，用户粘贴了完整端点却没开开关）：
///   不再追加端点，只透传查询串，避免 `.../v1/messages/v1/messages` 这类 400；
/// - 其余：交给适配器拼接 base URL 与端点。
pub(crate) fn resolve_upstream_url(i: UpstreamUrlInputs<'_>) -> String {
    if i.gemini_native {
        return super::gemini_url::resolve_gemini_native_url(
            i.base_url,
            i.effective_endpoint,
            i.is_full_url,
        );
    }
    let codex_chat_base_is_full_endpoint =
        i.codex_responses_to_chat && base_url_is_full_endpoint(i.base_url, "/chat/completions");
    let codex_anthropic_base_is_full_endpoint =
        i.codex_responses_to_anthropic && base_url_is_full_endpoint(i.base_url, "/v1/messages");
    if i.is_full_url || codex_chat_base_is_full_endpoint || codex_anthropic_base_is_full_endpoint {
        append_query_to_full_url(i.base_url, i.passthrough_query)
    } else {
        (i.build_url)(i.base_url, i.effective_endpoint)
    }
}

/// Copilot 优化器的分类结果与确定性 request / interaction id
type CopilotOptimization = (
    super::copilot_optimizer::CopilotClassification,
    Option<String>,
    Option<String>,
);

/// 一次供应商尝试的固定上下文（REF-12）：整流器在同一供应商上重试时共用
struct AttemptCtx<'a> {
    app_type: &'a AppType,
    method: &'a http::Method,
    provider: &'a Provider,
    endpoint: &'a str,
    headers: &'a axum::http::HeaderMap,
    extensions: &'a Extensions,
    adapter: &'a dyn ProviderAdapter,
    app_type_str: &'a str,
    used_half_open_permit: bool,
}

/// 同供应商重试的日志文案（保持原有日志码不变）
struct RetryLabels<'a> {
    succeeded: &'a str,
    failed: &'a str,
    /// 写入 status.last_error 的整流类型（"整流" / "budget 整流" / "media 降级"）
    kind: &'a str,
}

/// 同供应商重试的结果
enum RetryOutcome {
    /// 已有最终结果（成功，或客户端错误需直接返回）
    Finished(Box<Result<ForwardResult, ForwardError>>),
    /// 本家上游 / 网络问题：换下一家供应商
    FailOver,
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
}

impl ActiveConnectionGuard {
    pub(crate) async fn acquire(status: Arc<RwLock<ProxyStatus>>) -> Self {
        {
            let mut s = status.write().await;
            s.active_connections = s.active_connections.saturating_add(1);
        }
        Self { status }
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
    /// 选择供应商时已命中的 providerOverride 规则（PRX-F1）
    routing_override: Option<super::model_routing::RuleMatch>,
    /// 请求检查器环形缓冲（PRX-F3）
    inspector: Option<Arc<super::inspector::RequestInspector>>,
}

impl RequestForwarder {
    /// 预防式 media 降级：发送前对 text-only 模型把图片块替换为标记。
    ///
    /// 受 `enabled && request_media_fallback` 管辖；其中"启发式模型名单预测"
    /// 再受 `request_media_heuristic` 单独管辖（显式声明 text-only 始终生效）。
    /// 返回被替换的图片块数量（0 = 未触发或开关关闭）。
    /// 每个供应商各自的请求体副本；Bedrock 供应商按配置应用 thinking 优化与
    /// cache 注入（REF-12：从重试循环抽出）。始终 clone，避免优化字段在故障
    /// 转移时泄漏到下一个非 Bedrock 供应商。
    fn pre_send_body(&self, body: &Value, provider: &Provider) -> Value {
        let mut provider_body = body.clone();
        if self.optimizer_config.enabled && is_bedrock_provider(provider) {
            if self.optimizer_config.thinking_optimizer {
                super::thinking_optimizer::optimize(&mut provider_body, &self.optimizer_config);
            }
            if self.optimizer_config.cache_injection {
                super::cache_injector::inject(&mut provider_body, &self.optimizer_config);
            }
        }
        provider_body
    }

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
            && super::media_sanitizer::contains_strippable_media_blocks(provider_body)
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
            routing_override: None,
            inspector: None,
        }
    }

    /// 设置选择阶段命中的 providerOverride 规则（PRX-F1）
    pub fn with_routing_override(
        mut self,
        routing_override: Option<super::model_routing::RuleMatch>,
    ) -> Self {
        self.routing_override = routing_override;
        self
    }

    /// 挂接请求检查器（PRX-F3）
    pub fn with_inspector(
        mut self,
        inspector: Option<Arc<super::inspector::RequestInspector>>,
    ) -> Self {
        self.inspector = inspector;
        self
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

    /// GitHub Copilot 的动态 API endpoint（企业版等非默认 endpoint；REF-12：自 `forward` 拆出）
    async fn copilot_api_endpoint(&self, provider: &Provider) -> Option<String> {
        let app_handle = self.app_handle.as_ref()?;
        let copilot_state = app_handle.state::<CopilotAuthState>();
        let copilot_auth = copilot_state.0.read().await;
        // 从 provider.meta 获取关联的 GitHub 账号 ID
        let account_id = provider
            .meta
            .as_ref()
            .and_then(|m| m.managed_account_id_for("github_copilot"));
        Some(match &account_id {
            Some(id) => copilot_auth.get_api_endpoint(id).await,
            None => copilot_auth.get_default_api_endpoint().await,
        })
    }

    /// GitHub Copilot：按供应商关联的账号（无则默认账号）取有效 token
    async fn copilot_auth(&self, provider: &Provider) -> Result<AuthInfo, ProxyError> {
        if let Some(app_handle) = &self.app_handle {
            let copilot_state = app_handle.state::<CopilotAuthState>();
            let copilot_auth: tokio::sync::RwLockReadGuard<'_, CopilotAuthManager> =
                copilot_state.0.read().await;

            // 从 provider.meta 获取关联的 GitHub 账号 ID（多账号支持）
            let account_id = provider
                .meta
                .as_ref()
                .and_then(|m| m.managed_account_id_for("github_copilot"));

            // 根据账号 ID 获取对应 token（向后兼容：无账号 ID 时使用第一个账号）
            let token_result = match &account_id {
                Some(id) => {
                    log::debug!("[Copilot] 使用指定账号 {id} 获取 token");
                    copilot_auth.get_valid_token_for_account(id).await
                }
                None => {
                    log::debug!("[Copilot] 使用默认账号获取 token");
                    copilot_auth.get_valid_token().await
                }
            };

            match token_result {
                Ok(token) => {
                    log::debug!(
                        "[Copilot] 成功获取 Copilot token (account={})",
                        account_id.as_deref().unwrap_or("default")
                    );
                    Ok(AuthInfo::new(token, AuthStrategy::GitHubCopilot))
                }
                Err(e) => {
                    log::error!(
                        "[Copilot] 获取 Copilot token 失败 (account={}): {e}",
                        account_id.as_deref().unwrap_or("default")
                    );
                    Err(ProxyError::AuthError(format!(
                        "GitHub Copilot 认证失败: {e}"
                    )))
                }
            }
        } else {
            log::error!("[Copilot] AppHandle 不可用");
            Err(ProxyError::AuthError(
                "GitHub Copilot 认证不可用（无 AppHandle）".to_string(),
            ))
        }
    }

    /// Codex OAuth：按供应商关联的 ChatGPT 账号取 access_token，并返回实际使用的账号 id
    /// （用于 `ChatGPT-Account-Id` 头）
    async fn codex_oauth_auth(
        &self,
        provider: &Provider,
    ) -> Result<(AuthInfo, Option<String>), ProxyError> {
        if let Some(app_handle) = &self.app_handle {
            let codex_state = app_handle.state::<CodexOAuthState>();
            let codex_auth: tokio::sync::RwLockReadGuard<'_, CodexOAuthManager> =
                codex_state.0.read().await;

            // 从 provider.meta 获取关联的 ChatGPT 账号 ID
            let account_id = provider
                .meta
                .as_ref()
                .and_then(|m| m.managed_account_id_for("codex_oauth"));

            let token_result = match &account_id {
                Some(id) => {
                    log::debug!("[CodexOAuth] 使用指定账号 {id} 获取 token");
                    codex_auth.get_valid_token_for_account(id).await
                }
                None => {
                    log::debug!("[CodexOAuth] 使用默认账号获取 token");
                    codex_auth.get_valid_token().await
                }
            };

            match token_result {
                Ok(token) => {
                    // 解析使用的 account_id（用于注入 ChatGPT-Account-Id header）
                    let account_id = match account_id {
                        Some(id) => Some(id),
                        None => codex_auth.default_account_id().await,
                    };
                    log::debug!(
                        "[CodexOAuth] 成功获取 access_token (account={})",
                        account_id.as_deref().unwrap_or("default")
                    );
                    Ok((AuthInfo::new(token, AuthStrategy::CodexOAuth), account_id))
                }
                Err(e) => {
                    log::error!("[CodexOAuth] 获取 access_token 失败: {e}");
                    Err(ProxyError::AuthError(format!("Codex OAuth 认证失败: {e}")))
                }
            }
        } else {
            log::error!("[CodexOAuth] AppHandle 不可用");
            Err(ProxyError::AuthError(
                "Codex OAuth 认证不可用（无 AppHandle）".to_string(),
            ))
        }
    }

    /// Codex Responses → Chat Completions 请求体（REF-12：自 `forward` 拆出）：恢复缓存的
    /// function call、应用上游模型与推理配置、注入 prompt cache key。
    async fn build_codex_chat_body(
        &self,
        provider: &Provider,
        mapped_body: Value,
    ) -> Result<Value, ProxyError> {
        let mut mapped_body = mapped_body;
        let explicit_prompt_cache_key = mapped_body
            .get("prompt_cache_key")
            .and_then(|value| value.as_str())
            .map(ToString::to_string);
        let restored = self
            .codex_chat_history
            .enrich_request(&mut mapped_body)
            .await;
        if restored > 0 {
            log::debug!(
                "[Codex] Restored or enriched {restored} cached function call item(s) for Chat upstream"
            );
        }
        super::providers::apply_codex_chat_upstream_model(provider, &mut mapped_body);
        let reasoning_config =
            super::providers::resolve_codex_chat_reasoning_config(provider, &mapped_body);
        let mut chat_body =
            super::providers::transform_codex_chat::responses_to_chat_completions_with_reasoning(
                mapped_body,
                reasoning_config.as_ref(),
            )?;
        super::providers::inject_codex_chat_prompt_cache_key(
            provider,
            &mut chat_body,
            explicit_prompt_cache_key.as_deref(),
            self.session_client_provided
                .then_some(self.session_id.as_str()),
        );
        Ok(chat_body)
    }

    /// Codex Responses → Anthropic Messages 请求体（REF-12：自 `forward` 拆出）。
    /// 返回 (请求体, 是否剥离了 [1m] 标记——需要加 context-1m beta 头)。
    fn build_codex_anthropic_body(
        &self,
        provider: &Provider,
        mapped_body: Value,
        impersonate_claude_code: bool,
    ) -> Result<(Value, bool), ProxyError> {
        let mut one_m = false;
        let mut mapped_body = mapped_body;
        super::providers::apply_codex_upstream_model(provider, &mut mapped_body);
        // Per-provider output ceiling override. Codex does not forward its
        // `model_max_output_tokens` in the request body, so honor the value
        // configured on the provider here — it takes precedence over any
        // request-supplied `max_output_tokens` and over the default below.
        // Injecting it into the body (rather than overriding after transform)
        // lets the thinking-budget clamp size its headroom against the real
        // ceiling too. Kept per-provider to avoid a global large default that
        // would 400 on low-output-ceiling gateways.
        if let Some(max_out) = provider
            .meta
            .as_ref()
            .and_then(|meta| meta.max_output_tokens)
            .filter(|v| *v > 0)
        {
            mapped_body["max_output_tokens"] = Value::from(max_out);
        }
        // Anthropic requires max_tokens; fall back to this default only when the
        // Codex request omits max_output_tokens (rare — Codex normally sends it).
        // Kept conservative so a low-output-ceiling model or relay does not hard-400
        // on the fallback (a too-high default 400s and is non-retryable); 8192 is
        // accepted by every current Claude model and virtually all gateways. The
        // transform clamps any thinking budget below this value.
        const DEFAULT_CODEX_ANTHROPIC_MAX_TOKENS: u64 = 8192;
        let mut anthropic_body =
            super::providers::transform_codex_anthropic::responses_request_to_anthropic(
                mapped_body,
                DEFAULT_CODEX_ANTHROPIC_MAX_TOKENS,
            )?;
        // Handle the 1M-context marker [1m]: strip the model-name suffix (the
        // gateway doesn't recognize it) and set the flag so the beta header is
        // added. apply_codex_upstream_model may have just written back a model
        // name carrying [1m] from the provider config, so strip it once more on
        // the final body here.
        if let Some(model) = anthropic_body.get("model").and_then(|v| v.as_str()) {
            let stripped = super::model_mapper::strip_one_m_suffix_for_upstream(model);
            if stripped != model {
                one_m = true;
                anthropic_body["model"] = Value::String(stripped.to_string());
            }
        }
        if impersonate_claude_code {
            prepend_claude_code_system_prompt(&mut anthropic_body);
        }
        // Enable Anthropic prompt caching (no beta header required). Reuse the
        // configured TTL rather than silently forcing 5m on this conversion path.
        // otherwise system/tools/history are re-sent at full price every round,
        // inflating cost and first-token latency. The injector handles the
        // string→array `system` conversion and the new-breakpoint budget.
        super::cache_injector::inject(
            &mut anthropic_body,
            &codex_anthropic_cache_config(&self.optimizer_config),
        );
        Ok((anthropic_body, one_m))
    }

    /// Copilot 优化器（REF-12：自 `forward` 拆出）：先在原始请求体上分类，再清洗孤立
    /// tool_result、合并 tool_result、剥离 thinking、warmup 降级，并预计算确定性
    /// request / interaction id。顺序与 copilot-api 对齐，不可调换。
    fn optimize_copilot_request(
        &self,
        mut mapped_body: Value,
        body: &Value,
        headers: &axum::http::HeaderMap,
    ) -> (Value, CopilotOptimization) {
        // 1. 在原始 body 上分类 — 必须在清洗/合并之前执行
        //    孤立 tool_result 仍保持 tool_result 类型，分类能正确识别为 agent
        let has_anthropic_beta = headers.contains_key("anthropic-beta");
        let classification = super::copilot_optimizer::classify_request(
            &mapped_body,
            has_anthropic_beta,
            self.copilot_optimizer_config.compact_detection,
            self.copilot_optimizer_config.subagent_detection,
        );

        log::debug!(
            "[Copilot] 优化器分类: initiator={}, is_warmup={}, is_compact={}, is_subagent={}",
            classification.initiator,
            classification.is_warmup,
            classification.is_compact,
            classification.is_subagent
        );

        // 2. 孤立 tool_result 清理 — 分类完成后再清洗
        //    防止上游 API 因不匹配的 tool_result 报错导致重试/重复计费
        mapped_body = super::copilot_optimizer::sanitize_orphan_tool_results(mapped_body);

        // 3. Tool result 合并 — 将 [tool_result, text] 变为 [tool_result(含text)]
        if self.copilot_optimizer_config.tool_result_merging {
            mapped_body = super::copilot_optimizer::merge_tool_results(mapped_body);
        }

        // 3.5. 主动剥离 thinking block — Copilot 走 OpenAI 兼容端点不识别该块
        //      避免上游拒绝后由 rectifier 反应式重试（首次请求已消耗 quota）
        if self.copilot_optimizer_config.strip_thinking {
            mapped_body = super::copilot_optimizer::strip_thinking_blocks(mapped_body);
        }

        // 4. Warmup 小模型降级
        if self.copilot_optimizer_config.warmup_downgrade && classification.is_warmup {
            log::info!(
                "[Copilot] Warmup 请求降级到模型: {}",
                self.copilot_optimizer_config.warmup_model
            );
            mapped_body["model"] = serde_json::json!(&self.copilot_optimizer_config.warmup_model);
        }

        // 预计算确定性 Request ID（在 body 被 move 之前）
        // Session 提取优先级（与 session.rs extract_from_metadata 对齐）：
        //   1. metadata.user_id 中的 _session_ 后缀
        //   2. metadata.session_id（直接字段）
        //   3. raw metadata.user_id（整串 fallback）
        //   4. x-session-id header
        let metadata = body.get("metadata");
        let session_id = metadata
            .and_then(|m| m.get("user_id"))
            .and_then(|v| v.as_str())
            .and_then(super::session::parse_session_from_user_id)
            .or_else(|| {
                metadata
                    .and_then(|m| m.get("session_id"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
            .or_else(|| {
                metadata
                    .and_then(|m| m.get("user_id"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
            .or_else(|| {
                headers
                    .get("x-session-id")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
            .unwrap_or_default();
        let det_request_id = if self.copilot_optimizer_config.deterministic_request_id {
            Some(super::copilot_optimizer::deterministic_request_id(
                &mapped_body,
                &session_id,
            ))
        } else {
            None
        };

        // 从 session ID 派生稳定的 interaction ID（同一主对话共享）
        let interaction_id = super::copilot_optimizer::deterministic_interaction_id(&session_id);
        (
            mapped_body,
            (classification, det_request_id, interaction_id),
        )
    }

    /// 整流后在同一供应商上重试一次（REF-12：媒体降级、thinking 签名、budget 三条路径共用）。
    /// 成功走 `commit_success`；失败交给 `handle_rectifier_retry_failure` 决定换家还是返回。
    async fn retry_same_provider(
        &self,
        attempt: &AttemptCtx<'_>,
        body: &Value,
        labels: RetryLabels<'_>,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> RetryOutcome {
        let app_type_str = attempt.app_type_str;
        match self
            .forward(
                attempt.app_type,
                attempt.method,
                attempt.provider,
                attempt.endpoint,
                body,
                attempt.headers,
                attempt.extensions,
                attempt.adapter,
            )
            .await
        {
            Ok((response, claude_api_format, outbound_model)) => {
                log::info!("[{app_type_str}] {}", labels.succeeded);
                RetryOutcome::Finished(Box::new(Ok(self
                    .commit_success(
                        attempt.provider,
                        app_type_str,
                        attempt.used_half_open_permit,
                        response,
                        claude_api_format,
                        outbound_model,
                    )
                    .await)))
            }
            Err(retry_err) => {
                log::warn!("[{app_type_str}] {}: {retry_err}", labels.failed);
                match self
                    .handle_rectifier_retry_failure(
                        retry_err,
                        attempt.provider,
                        app_type_str,
                        attempt.used_half_open_permit,
                        labels.kind,
                        last_error,
                        last_provider,
                    )
                    .await
                {
                    Some(err) => RetryOutcome::Finished(Box::new(Err(err))),
                    None => RetryOutcome::FailOver,
                }
            }
        }
    }

    /// 客户端层错误（换哪家供应商都会被拒绝）：中性归还 HalfOpen 许可、不计入熔断器，
    /// 记一次失败请求并把错误返回给客户端（REF-12：原先在整流器各分支复制多份）。
    async fn reject_client_error(
        &self,
        provider: &Provider,
        app_type_str: &str,
        used_half_open_permit: bool,
        e: ProxyError,
    ) -> ForwardError {
        self.router
            .release_permit_neutral(&provider.id, app_type_str, used_half_open_permit)
            .await;
        let mut status = self.status.write().await;
        status.failed_requests += 1;
        status.last_error = Some(e.to_string());
        if status.total_requests > 0 {
            status.success_rate =
                (status.success_requests as f32 / status.total_requests as f32) * 100.0;
        }
        ForwardError {
            error: e,
            provider: Some(provider.clone()),
        }
    }

    /// 一次尝试成功后的统一收尾（REF-12：原先在主路径与三个整流器重试路径各复制一份）：
    /// 记录熔断器成功、把该应用的当前供应商更新为实际使用的 provider、更新成功统计；
    /// 若实际使用的 provider 不是请求开始时的当前供应商，则计一次故障转移并异步切换
    /// （更新 UI / 托盘）。
    #[allow(clippy::too_many_arguments)]
    async fn commit_success(
        &self,
        provider: &Provider,
        app_type_str: &str,
        used_half_open_permit: bool,
        response: ProxyResponse,
        claude_api_format: Option<String>,
        outbound_model: Option<String>,
    ) -> ForwardResult {
        // 普通闭合熔断状态异步记录，避免阻塞流式首包返回；HalfOpen 探测仍同步等待
        self.record_success_result(&provider.id, app_type_str, used_half_open_permit)
            .await;

        {
            let mut current_providers = self.current_providers.write().await;
            current_providers.insert(
                app_type_str.to_string(),
                (provider.id.clone(), provider.name.clone()),
            );
        }

        {
            let mut status = self.status.write().await;
            status.success_requests += 1;
            status.last_error = None;
            if self.current_provider_id_at_start.as_str() != provider.id.as_str() {
                status.failover_count += 1;
                let fm = self.failover_manager.clone();
                let ah = self.app_handle.clone();
                let pid = provider.id.clone();
                let pname = provider.name.clone();
                let at = app_type_str.to_string();
                tokio::spawn(async move {
                    let _ = fm.try_switch(ah.as_ref(), &at, &pid, &pname).await;
                });
            }
            if status.total_requests > 0 {
                status.success_rate =
                    (status.success_requests as f32 / status.total_requests as f32) * 100.0;
            }
        }

        ForwardResult {
            response,
            provider: provider.clone(),
            claude_api_format,
            outbound_model,
            connection_guard: None,
        }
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
        if rectifier_retry_should_fail_over(&retry_err) {
            let _ = self
                .router
                .record_result(
                    &provider.id,
                    app_type_str,
                    used_half_open_permit,
                    false,
                    Some(retry_err.to_string()),
                )
                .await;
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
        body: Value,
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
        let result = self
            .forward_with_retry_inner(
                app_type, method, endpoint, body, headers, extensions, providers,
            )
            .await;
        // 把 guard 注入到 Ok 结果，让它随响应一起流转到 response_processor，
        // 在流式 body 的 future 内才真正 drop。
        // Err 路径：guard 在函数 scope 内随返回值落地时自动 drop。
        result.map(|mut fr| {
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
        providers: Vec<Provider>,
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
        // 因消费上限被跳过的供应商原因（全部被跳过时返回 429 而不是“无可用供应商”）
        let mut budget_skipped: Option<String> = None;

        // 单 Provider 场景下跳过熔断器检查（故障转移关闭时）
        let bypass_circuit_breaker = providers.len() == 1;

        // 依次尝试每个供应商
        for provider in providers.iter() {
            // 整流器重试标记：每个 provider 独立持有
            let mut retried = RectifierRetries::default();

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

            let used_half_open_permit = match self
                .admit_provider(provider, app_type_str, bypass_circuit_breaker)
                .await
            {
                Admission::Proceed {
                    used_half_open_permit,
                } => used_half_open_permit,
                Admission::Skip(reason) => {
                    if reason.is_some() {
                        budget_skipped = reason;
                    }
                    continue;
                }
                Admission::Reject(error) => return Err(*error),
            };

            // PRE-SEND 优化器：每个 provider 独立决定是否优化
            // clone body 以避免 Bedrock 优化字段泄漏到非 Bedrock provider（failover 场景）
            let mut provider_body = self.pre_send_body(&body, provider);

            attempted_providers += 1;
            self.mark_attempting(provider).await;

            // HalfOpen 许可守卫：forward 期间若客户端断开导致 future 被丢弃，归还探测许可（PRX-01）
            let permit_guard = self
                .half_open_permit_guard(provider, app_type_str, used_half_open_permit)
                .await;

            // 转发请求（每个 Provider 只尝试一次，重试由客户端控制）
            // 本次尝试的固定上下文，供整流器的同供应商重试共用
            let attempt = AttemptCtx {
                app_type,
                method: &method,
                provider,
                endpoint,
                headers: &headers,
                extensions: &extensions,
                adapter: adapter.as_ref(),
                app_type_str,
                used_half_open_permit,
            };
            let attempt_started = std::time::Instant::now();
            let forward_result = self
                .forward(
                    app_type,
                    &method,
                    provider,
                    endpoint,
                    &provider_body,
                    &headers,
                    &extensions,
                    adapter.as_ref(),
                )
                .await;
            if let Some(guard) = permit_guard {
                guard.disarm();
            }
            match forward_result {
                Ok((response, claude_api_format, outbound_model)) => {
                    // 成功：普通闭合熔断状态异步记录，避免阻塞流式首包返回；
                    // HalfOpen 探测仍同步等待，保证 permit 与熔断状态及时释放。
                    // 首包延迟样本，供 lowest_latency 路由策略使用（FEAT-08）
                    self.router.record_latency(
                        &provider.id,
                        app_type_str,
                        attempt_started.elapsed(),
                    );
                    return Ok(self
                        .commit_success(
                            provider,
                            app_type_str,
                            used_half_open_permit,
                            response,
                            claude_api_format,
                            outbound_model,
                        )
                        .await);
                }
                Err(e) => {
                    match self
                        .handle_attempt_error(
                            &attempt,
                            &mut provider_body,
                            e,
                            &mut retried,
                            FailoverState {
                                last_error: &mut last_error,
                                last_provider: &mut last_provider,
                                attempted_providers,
                                total_providers: providers.len(),
                            },
                        )
                        .await
                    {
                        RetryOutcome::Finished(result) => return *result,
                        RetryOutcome::FailOver => continue,
                    }
                }
            }
        }

        Err(self
            .finish_without_success(
                app_type_str,
                budget_skipped,
                attempted_providers,
                providers.len(),
                last_error,
                last_provider,
            )
            .await)
    }

    /// 转发单个请求（使用适配器）
    ///
    /// 成功时返回 `(response, claude_api_format, outbound_model)`，其中
    /// `outbound_model` 是最终发往上游的模型名（所有映射/改写之后）。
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
        let flags = RouteFlags::new(app_type, provider, endpoint, &base_url);
        if flags.codex_official_auth_passthrough {
            validate_codex_official_authorization(headers)?;
        }

        let (mapped_body, copilot_optimization) = self
            .map_request_model(app_type, provider, body, headers, &flags)
            .await?;
        let base_url = self.effective_base_url(provider, base_url, &flags).await;
        let prepared = self
            .prepare_request(
                app_type,
                provider,
                endpoint,
                adapter,
                &flags,
                &base_url,
                mapped_body,
            )
            .await?;

        log_prompt_cache_trace(
            app_type,
            provider,
            &prepared.effective_endpoint,
            prepared.resolved_claude_api_format.as_deref(),
            &prepared.body,
            self.session_client_provided,
        );
        let request_is_streaming =
            is_streaming_request(&prepared.effective_endpoint, &prepared.body, headers);
        let force_identity_encoding = prepared.needs_transform
            || flags.codex_responses_to_chat
            || flags.codex_responses_to_anthropic
            || request_is_streaming;

        let auth = self
            .outbound_auth(adapter, provider, copilot_optimization.as_ref())
            .await?;

        // 序列化请求体。GET/HEAD 是 idempotent/safe 方法，按 HTTP 语义不应携带 body；
        // 强行附带 JSON body 会让某些上游（如 Google Gemini 的 models.list）拒绝请求。
        let body_bytes = if matches!(method, &http::Method::GET | &http::Method::HEAD) {
            Vec::new()
        } else {
            serde_json::to_vec(&prepared.body).map_err(|e| {
                ProxyError::Internal(format!("Failed to serialize request body: {e}"))
            })?
        };

        let ordered_headers = assemble_outbound_headers(
            headers,
            adapter.name(),
            provider,
            &flags,
            &prepared,
            auth,
            force_identity_encoding,
        )?;

        // 请求检查器（PRX-F3）：记录定稿后的出站请求（凭据脱敏，正文受 logProxyBodies 管辖）
        let inspect_guard = self.inspector.as_ref().map(|inspector| {
            inspector.begin(super::inspector::InspectStart {
                app_type,
                provider_id: &provider.id,
                provider_name: &provider.name,
                method,
                endpoint,
                url: &prepared.url,
                outbound_headers: &ordered_headers,
                outbound_body: &prepared.body,
                client_headers: headers,
                client_body: body,
            })
        });

        log_outbound_request(adapter.name(), &prepared.url, &prepared.body);

        let preserve_exact_header_case = should_preserve_exact_header_case(
            adapter.name(),
            provider,
            prepared.resolved_claude_api_format.as_deref(),
            flags.is_copilot,
        );
        let response = self
            .send_upstream(UpstreamSend {
                method,
                url: &prepared.url,
                headers: ordered_headers,
                extensions,
                body_bytes,
                request_is_streaming,
                preserve_exact_header_case,
            })
            .await?;

        let response = self
            .finish_upstream_response(
                response,
                inspect_guard,
                request_is_streaming,
                flags.codex_responses_to_anthropic,
                prepared.resolved_claude_api_format.as_deref(),
            )
            .await?;
        Ok((
            response,
            prepared.resolved_claude_api_format,
            prepared.outbound_model,
        ))
    }

    /// 故障转移开启时，成功不能只看上游响应头。
    ///
    /// - 非流式：先把完整 body 读到内存，读超时/连接中断会回到 retry loop 尝试下一家。
    /// - 流式：至少等首个 chunk 到达，避免上游返回 200 后一直不吐 SSE 时被误记成功。
    async fn prepare_success_response_for_failover(
        &self,
        response: ProxyResponse,
        request_is_streaming: bool,
    ) -> Result<ProxyResponse, ProxyError> {
        if request_is_streaming {
            return self.prime_streaming_response(response).await;
        }

        if self.non_streaming_timeout.is_zero() {
            return Ok(response);
        }

        let status = response.status();
        let headers = response.headers().clone();
        let body_timeout = self.non_streaming_timeout;
        let body = tokio::time::timeout(body_timeout, response.bytes())
            .await
            .map_err(|_| {
                ProxyError::Timeout(format!(
                    "响应体读取超时: {}s（上游发完响应头后 body 未到达）",
                    body_timeout.as_secs()
                ))
            })??;

        Ok(ProxyResponse::buffered(status, headers, body))
    }

    /// Some Anthropic-compatible gateways return an Anthropic error envelope with
    /// HTTP 2xx. Validate it inside the retry loop so the request can fail over to
    /// the next provider; the response transformer runs too late for that.
    async fn validate_codex_anthropic_success_response(
        &self,
        response: ProxyResponse,
    ) -> Result<ProxyResponse, ProxyError> {
        let status = response.status();
        let headers = response.headers().clone();
        let encoding = get_content_encoding(&headers);
        let raw = response.bytes().await?;
        let decoded = match encoding {
            Some(encoding) => match decompress_body(&encoding, &raw) {
                Ok(Some(decompressed)) => decompressed,
                _ => raw.to_vec(),
            },
            None => raw.to_vec(),
        };

        if let Some(message) = codex_anthropic_error_envelope_message(&decoded) {
            return Err(ProxyError::TransformError(format!(
                "Anthropic upstream returned a 2xx error envelope: {message}"
            )));
        }

        Ok(ProxyResponse::buffered(status, headers, raw))
    }

    async fn validate_responses_success_response(
        &self,
        response: ProxyResponse,
    ) -> Result<ProxyResponse, ProxyError> {
        let status = response.status();
        let headers = response.headers().clone();
        let encoding = get_content_encoding(&headers);
        let raw = response.bytes().await?;
        let decoded = match encoding {
            Some(encoding) => match decompress_body(&encoding, &raw) {
                Ok(Some(decompressed)) => decompressed,
                _ => raw.to_vec(),
            },
            None => raw.to_vec(),
        };

        if let Some(message) = responses_error_envelope_message(&decoded) {
            return Err(ProxyError::TransformError(format!(
                "Responses upstream returned a 2xx failure: {message}"
            )));
        }

        Ok(ProxyResponse::buffered(status, headers, raw))
    }

    async fn validate_responses_stream_start(
        &self,
        response: ProxyResponse,
    ) -> Result<ProxyResponse, ProxyError> {
        const MAX_PRIME_BYTES: usize = 256 * 1024;

        let status = response.status();
        let headers = response.headers().clone();
        let mut stream = Box::pin(response.bytes_stream());
        let mut replay_chunks: Vec<Bytes> = Vec::new();
        let mut parse_buffer = String::new();
        let mut sse_scanned = 0usize;
        let mut utf8_remainder = Vec::new();

        loop {
            let next = if self.streaming_first_byte_timeout.is_zero() {
                stream.next().await
            } else {
                tokio::time::timeout(self.streaming_first_byte_timeout, stream.next())
                    .await
                    .map_err(|_| {
                        ProxyError::Timeout(format!(
                            "Responses stream produced no semantic output within {}s",
                            self.streaming_first_byte_timeout.as_secs()
                        ))
                    })?
            };

            let Some(chunk) = next else {
                if let Some(outcome) = inspect_responses_json_document(&parse_buffer) {
                    outcome?;
                    let replay = futures::stream::iter(replay_chunks.into_iter().map(Ok));
                    return Ok(ProxyResponse::streamed(status, headers, replay));
                }
                if !parse_buffer.trim().is_empty() {
                    if let Some(outcome) = inspect_responses_start_event(parse_buffer.trim()) {
                        outcome?;
                        let replay = futures::stream::iter(replay_chunks.into_iter().map(Ok));
                        return Ok(ProxyResponse::streamed(status, headers, replay));
                    }
                }
                return Err(ProxyError::ForwardFailed(
                    "Responses stream ended before producing output or a terminal event"
                        .to_string(),
                ));
            };
            let chunk = chunk.map_err(|error| {
                ProxyError::ForwardFailed(format!(
                    "Failed while validating Responses stream start: {error}"
                ))
            })?;
            crate::proxy::sse::append_utf8_safe(&mut parse_buffer, &mut utf8_remainder, &chunk);
            replay_chunks.push(chunk);

            // Some compatible gateways ignore `stream:true` and return a complete
            // Responses JSON document without a JSON content-type. Recognize that
            // shape before looking for SSE delimiters; pretty-printed JSON may itself
            // contain blank lines and must stay intact.
            if let Some(outcome) = inspect_responses_json_document(&parse_buffer) {
                outcome?;
                let replay = futures::stream::iter(replay_chunks.into_iter().map(Ok)).chain(stream);
                return Ok(ProxyResponse::streamed(status, headers, replay));
            }

            while let Some(block) =
                crate::proxy::sse::take_sse_block_resume(&mut parse_buffer, &mut sse_scanned)
            {
                if let Some(outcome) = inspect_responses_start_event(&block) {
                    outcome?;
                    let replay =
                        futures::stream::iter(replay_chunks.into_iter().map(Ok)).chain(stream);
                    return Ok(ProxyResponse::streamed(status, headers, replay));
                }
            }

            if replay_chunks.iter().map(Bytes::len).sum::<usize>() >= MAX_PRIME_BYTES {
                log::warn!(
                    "[Claude/Responses] semantic stream priming exceeded {MAX_PRIME_BYTES} bytes; committing buffered stream"
                );
                let replay = futures::stream::iter(replay_chunks.into_iter().map(Ok)).chain(stream);
                return Ok(ProxyResponse::streamed(status, headers, replay));
            }
        }
    }

    async fn prime_streaming_response(
        &self,
        response: ProxyResponse,
    ) -> Result<ProxyResponse, ProxyError> {
        if self.streaming_first_byte_timeout.is_zero() {
            return Ok(response);
        }

        let status = response.status();
        let headers = response.headers().clone();
        let timeout = self.streaming_first_byte_timeout;
        let mut stream = Box::pin(response.bytes_stream());

        let first = tokio::time::timeout(timeout, stream.next())
            .await
            .map_err(|_| {
                ProxyError::Timeout(format!(
                    "流式响应首包超时: {}s（上游已返回响应头但未返回数据）",
                    timeout.as_secs()
                ))
            })?;

        let Some(first) = first else {
            return Err(ProxyError::ForwardFailed(
                "流式响应在首包到达前结束".to_string(),
            ));
        };

        let first =
            first.map_err(|e| ProxyError::ForwardFailed(format!("读取流式响应首包失败: {e}")))?;

        let replay = futures::stream::once(async move { Ok(first) }).chain(stream);
        Ok(ProxyResponse::streamed(status, headers, replay))
    }

    async fn resolve_claude_api_format(
        &self,
        provider: &Provider,
        body: &Value,
        is_copilot: bool,
    ) -> String {
        if !is_copilot {
            return super::providers::get_claude_api_format(provider).to_string();
        }

        let model = body.get("model").and_then(|value| value.as_str());
        if let Some(model_id) = model {
            if self
                .is_copilot_openai_vendor_model(provider, model_id)
                .await
            {
                return "openai_responses".to_string();
            }
        }

        "openai_chat".to_string()
    }

    /// 用 Copilot live `/models` 列表确认 model ID 真实可用，找不到时按 family 降级。
    /// 命中缓存后是同步的；首次请求或 5 min 缓存过期后会触发一次 HTTP。
    async fn apply_copilot_live_model_resolution(
        &self,
        provider: &Provider,
        body: &mut serde_json::Value,
    ) {
        let Some(model_id) = body.get("model").and_then(|v| v.as_str()) else {
            return;
        };
        let model_id = model_id.to_string();

        let Some(app_handle) = &self.app_handle else {
            return;
        };
        let copilot_state = app_handle.state::<CopilotAuthState>();
        let copilot_auth = copilot_state.0.read().await;
        let account_id = provider
            .meta
            .as_ref()
            .and_then(|m| m.managed_account_id_for("github_copilot"));

        let models_result = match account_id.as_deref() {
            Some(id) => copilot_auth.fetch_models_for_account(id).await,
            None => copilot_auth.fetch_models().await,
        };

        let models = match models_result {
            Ok(m) => m,
            Err(err) => {
                log::debug!("[Copilot] live model list unavailable, skip resolution: {err}");
                return;
            }
        };

        if let Some(resolved) =
            super::providers::copilot_model_map::resolve_against_models(&model_id, &models)
        {
            log::info!("[Copilot] live-model resolve: {model_id} → {resolved}");
            body["model"] = serde_json::Value::String(resolved);
        }
    }

    async fn is_copilot_openai_vendor_model(&self, provider: &Provider, model_id: &str) -> bool {
        let Some(app_handle) = &self.app_handle else {
            log::debug!("[Copilot] AppHandle unavailable, fallback to chat/completions");
            return false;
        };

        let copilot_state = app_handle.state::<CopilotAuthState>();
        let copilot_auth = copilot_state.0.read().await;
        let account_id = provider
            .meta
            .as_ref()
            .and_then(|m| m.managed_account_id_for("github_copilot"));

        let vendor_result = match account_id.as_deref() {
            Some(id) => {
                copilot_auth
                    .get_model_vendor_for_account(id, model_id)
                    .await
            }
            None => copilot_auth.get_model_vendor(model_id).await,
        };

        match vendor_result {
            Ok(Some(vendor)) => vendor.eq_ignore_ascii_case("openai"),
            Ok(None) => {
                log::debug!(
                    "[Copilot] Model vendor unavailable for {model_id}, fallback to chat/completions"
                );
                false
            }
            Err(err) => {
                log::warn!(
                    "[Copilot] Failed to resolve model vendor for {model_id}, fallback to chat/completions: {err}"
                );
                false
            }
        }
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
            ProxyError::ProviderUnhealthy(_) => ErrorCategory::Retryable,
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
            ProxyError::StreamIdleTimeout(_) => ErrorCategory::Retryable,
            // 无可用供应商：所有供应商都试过了，无法重试
            ProxyError::NoAvailableProvider => ErrorCategory::NonRetryable,
            // 其他错误（数据库/内部错误等）：不是换供应商能解决的问题
            _ => ErrorCategory::NonRetryable,
        }
    }
}

mod helpers;
pub(crate) use helpers::is_request_hop_by_hop_or_private;
mod request_build;
mod retry;
use request_build::{assemble_outbound_headers, RouteFlags};
use retry::{Admission, FailoverState, RectifierRetries};
mod send;
#[allow(unused_imports)]
use helpers::*;
use send::{log_outbound_request, UpstreamSend};

#[cfg(test)]
mod tests;
