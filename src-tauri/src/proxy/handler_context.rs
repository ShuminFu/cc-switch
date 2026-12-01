//! 请求上下文模块
//!
//! 提供请求生命周期的上下文管理，封装通用初始化逻辑

use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::{
    extract_session_id,
    forwarder::RequestForwarder,
    server::ProxyState,
    types::{AppProxyConfig, CopilotOptimizerConfig, OptimizerConfig, RectifierConfig},
    ProxyError,
};
use axum::http::HeaderMap;
use std::time::Instant;

/// 流式超时配置（CCS-503：由 [`TimeoutPolicy`] 派生）
pub use crate::proxy::timeout_policy::StreamTimeouts as StreamingTimeoutConfig;
use crate::proxy::{ingress::ClientProtocol, timeout_policy::TimeoutPolicy};

/// 请求上下文
///
/// 贯穿整个请求生命周期，包含：
/// - 计时信息
/// - 应用级代理配置（per-app）
/// - 选中的 Provider 列表（用于故障转移）
/// - 请求模型名称
/// - 日志标签
/// - Session ID（用于日志关联）
pub struct RequestContext {
    /// 请求开始时间
    pub start_time: Instant,
    /// 应用级代理配置（per-app，包含重试次数和超时配置）
    pub app_config: AppProxyConfig,
    /// 本请求的超时策略（与故障转移开关无关，CCS-503）
    pub timeouts: TimeoutPolicy,
    /// 选中的 Provider（故障转移链的第一个）
    pub provider: Provider,
    /// 完整的 Provider 列表（用于故障转移）
    providers: Vec<Provider>,
    /// 请求开始时的"当前供应商"（用于判断是否需要同步 UI/托盘）
    ///
    /// 这里使用本地 settings 的设备级 current provider。
    /// 代理模式下如果实际使用的 provider 与此不一致，会触发切换以确保 UI 始终准确。
    pub current_provider_id: String,
    /// 请求中的模型名称
    pub request_model: String,
    /// 实际发往上游的模型名（路由接管/模型映射后的真值，forward 成功后回填）。
    ///
    /// usage 归因的兜底顺序：上游响应回显 → outbound_model → request_model。
    /// 不能直接用 request_model 兜底：接管场景下它是映射前的客户端别名。
    pub outbound_model: Option<String>,
    /// 日志标签（如 "Claude"、"Codex"、"Gemini"）
    pub tag: &'static str,
    /// 应用类型字符串（如 "claude"、"codex"、"gemini"）
    pub app_type_str: &'static str,
    /// 应用类型（预留，目前通过 app_type_str 使用）
    #[allow(dead_code)]
    pub app_type: AppType,
    /// Session ID（从客户端请求提取或新生成）
    pub session_id: String,
    /// Session ID 是否由客户端提供。生成的 UUID 不能作为上游缓存 key，否则每个请求都会换 key。
    pub session_client_provided: bool,
    /// 整流器配置
    pub rectifier_config: RectifierConfig,
    /// 优化器配置
    pub optimizer_config: OptimizerConfig,
    /// Copilot 优化器配置
    pub copilot_optimizer_config: CopilotOptimizerConfig,
    /// Inbound API key the request was made with (CCS-711), for attribution.
    pub inbound_key_id: Option<String>,
    /// Why the providers were picked in this order (roadmap risk #4).
    pub routing: crate::proxy::routing::decision::RoutingDecision,
    /// Model / API format rewrites decided by routing rules (CCS-702).
    pub route_overrides: crate::proxy::forwarder::RouteOverrides,
    /// The app's retry policy (CCS-706).
    pub retry_policy: crate::proxy::routing::retry_policy::RetryPolicy,
    /// What routing saw of the body (features and size estimate), computed
    /// once per request (CCS-1107).
    pub route: crate::proxy::provider_router::RouteRequest,
    /// Estimated cost of the request on its first provider (CCS-1007).
    pub estimated_cost_usd: f64,
    /// Budget reservations of the request (router budgets, inbound key);
    /// released once its usage was added, or when the request ends without
    /// usage (CCS-1007).
    pub reservations: Vec<std::sync::Arc<crate::proxy::routing::budget::Reservation>>,
}

impl RequestContext {
    /// 创建请求上下文
    ///
    /// # Arguments
    /// * `state` - 代理服务器状态
    /// * `body` - 请求体 JSON
    /// * `headers` - 请求头（用于提取 Session ID）
    /// * `app_type` - 应用类型
    /// * `tag` - 日志标签
    /// * `app_type_str` - 应用类型字符串
    ///
    /// # Errors
    /// 返回 `ProxyError` 如果 Provider 选择失败
    pub async fn new(
        state: &ProxyState,
        body: &serde_json::Value,
        headers: &HeaderMap,
        app_type: AppType,
        tag: &'static str,
        app_type_str: &'static str,
    ) -> Result<Self, ProxyError> {
        Self::build(state, body, headers, app_type, tag, app_type_str, false).await
    }

    /// [`Self::new`] for an auxiliary request (`count_tokens`, CCS-1001):
    /// routing runs as a dry run, so round robin does not advance and the
    /// live A/B split is not rolled.
    pub async fn new_dry_run(
        state: &ProxyState,
        body: &serde_json::Value,
        headers: &HeaderMap,
        app_type: AppType,
        tag: &'static str,
        app_type_str: &'static str,
    ) -> Result<Self, ProxyError> {
        Self::build(state, body, headers, app_type, tag, app_type_str, true).await
    }

    async fn build(
        state: &ProxyState,
        body: &serde_json::Value,
        headers: &HeaderMap,
        app_type: AppType,
        tag: &'static str,
        app_type_str: &'static str,
        dry_run: bool,
    ) -> Result<Self, ProxyError> {
        let start_time = Instant::now();

        // CCS-512: per-app config and rectifier/optimizer settings come from
        // the routing snapshot — no database call while it is warm.
        let snapshot = state
            .provider_router
            .snapshot()
            .await
            .map_err(|e| ProxyError::DatabaseError(e.to_string()))?;
        let app_config = snapshot.app(app_type_str).config.clone();
        let retry_policy = snapshot.policy.app(app_type_str).retry.clone();
        let rectifier_config = snapshot.rectifier.clone();
        let optimizer_config = snapshot.optimizer.clone();
        let copilot_optimizer_config = snapshot.copilot_optimizer.clone();

        let current_provider_id =
            crate::settings::get_current_provider(&app_type).unwrap_or_default();

        // 从请求体提取模型名称
        let request_model = body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or("unknown")
            .to_string();

        // 提取 Session ID
        let session_result = extract_session_id(headers, body, app_type_str);
        let session_id = session_result.session_id.clone();

        log::debug!(
            "[{}] Session ID: {} (from {:?}, client_provided: {})",
            tag,
            session_id,
            session_result.source,
            session_result.client_provided
        );

        // 使用共享的 ProviderRouter 选择 Provider（熔断器状态跨请求保持）
        // 注意：只在这里调用一次，结果传递给 forwarder，避免重复消耗 HalfOpen 名额
        let mut route_request = crate::proxy::provider_router::RouteRequest::from_body(
            &request_model,
            if session_result.client_provided {
                &session_id
            } else {
                ""
            },
            body,
        );
        route_request.dry_run = dry_run;
        let selection = state
            .provider_router
            .select(app_type_str, &route_request)
            .await
            .map_err(|e| {
                use crate::proxy::provider_router::SelectError;
                match e {
                    SelectError::AllCircuitOpen => ProxyError::AllProvidersCircuitOpen,
                    SelectError::NoProviders => ProxyError::NoProvidersConfigured,
                    SelectError::Unavailable {
                        status,
                        message,
                        retry_after_secs,
                        budget_scope,
                        decision,
                    } => {
                        crate::proxy::routing::decision::publish_and_store(
                            state.provider_router.writer(),
                            crate::proxy::usage::recorder::logging_enabled(state),
                            &decision,
                            None,
                        );
                        ProxyError::RouteUnavailable {
                            status,
                            message,
                            retry_after_secs,
                            budget_scope,
                        }
                    }
                    SelectError::Internal(e) => ProxyError::DatabaseError(e.to_string()),
                }
            })?;
        let routing = selection.decision;
        let providers = selection.providers;
        let estimated_cost_usd = selection.estimated_cost_usd;
        let reservations = selection.reservation.into_iter().collect();
        let route_overrides = crate::proxy::forwarder::RouteOverrides {
            alias_model: selection.alias_model,
            model: selection.model_override,
            api_format: selection.api_format,
            priority: selection.priority,
        };

        let provider = providers
            .first()
            .cloned()
            .ok_or(ProxyError::NoAvailableProvider)?;

        log::debug!(
            "[{}] Provider: {}, model: {}, failover chain: {} providers, session: {}",
            tag,
            provider.name,
            request_model,
            providers.len(),
            session_id
        );

        let timeouts = TimeoutPolicy::from_config(&app_config);

        Ok(Self {
            start_time,
            app_config,
            timeouts,
            provider,
            providers,
            current_provider_id,
            request_model,
            outbound_model: None,
            tag,
            app_type_str,
            app_type,
            session_id,
            session_client_provided: session_result.client_provided,
            rectifier_config,
            optimizer_config,
            copilot_optimizer_config,
            inbound_key_id: None,
            routing,
            route_overrides,
            retry_policy,
            route: route_request,
            estimated_cost_usd,
            reservations,
        })
    }

    /// Estimated prompt tokens of the request (CCS-1107: the walk done for
    /// routing, reused for TPM limits and mirrors).
    pub fn token_estimate(&self) -> u64 {
        self.route.context_tokens
    }

    /// 从 URI 提取模型名称（Gemini 专用）
    ///
    /// Gemini API 的模型名称在 URI 中，格式如：
    /// `/v1beta/models/gemini-pro:generateContent`
    pub fn with_model_from_uri(mut self, uri: &axum::http::Uri) -> Self {
        // 用 path() 而不是 path_and_query()：模型名必须从路径段中解析，
        // 否则 GET /v1beta/models/<id>?key=... 会把 query 拼到 request_model 上。
        let endpoint = uri.path();

        self.request_model =
            extract_gemini_model_from_path(endpoint).unwrap_or_else(|| "unknown".to_string());

        self
    }

    /// 创建 RequestForwarder
    ///
    /// 使用共享的 ProviderRouter，确保熔断器状态跨请求保持
    ///
    /// 超时策略（`self.timeouts`）无论故障转移是否开启都生效；故障转移只决定
    /// 超时之后是否换下一家 provider（CCS-503）。
    pub fn create_forwarder(&self, state: &ProxyState) -> RequestForwarder {
        // 故障转移关闭时强制 max_retries=0（仅尝试 1 个 provider）：超时直接返回错误。
        let max_retries = if self.app_config.auto_failover_enabled {
            self.app_config.max_retries
        } else {
            0
        };

        RequestForwarder::new(
            state.provider_router.clone(),
            self.timeouts,
            self.app_config.auto_failover_enabled,
            state.status.clone(),
            state.current_providers.clone(),
            state.gemini_shadow.clone(),
            state.codex_chat_history.clone(),
            state.failover_manager.clone(),
            state.app_handle.clone(),
            self.current_provider_id.clone(),
            self.session_id.clone(),
            self.session_client_provided,
            self.rectifier_config.clone(),
            self.optimizer_config.clone(),
            self.copilot_optimizer_config.clone(),
            max_retries,
        )
        .with_route_overrides(self.route_overrides.clone())
        .with_retry_policy(self.retry_policy.clone())
        .with_token_estimate(self.token_estimate())
    }

    /// 获取 Provider 列表（用于故障转移）
    ///
    /// 返回在创建上下文时已选择的 providers，避免重复调用 select_providers()
    pub fn get_providers(&self) -> Vec<Provider> {
        self.providers.clone()
    }

    /// 计算请求延迟（毫秒）
    #[inline]
    pub fn latency_ms(&self) -> u64 {
        self.start_time.elapsed().as_millis() as u64
    }

    /// 获取流式超时配置：首包/静默期超时始终生效（CCS-503），超时时以客户端
    /// 协议的 SSE 错误事件结束流。
    #[inline]
    pub fn streaming_timeout_config(&self) -> StreamingTimeoutConfig {
        self.timeouts
            .streaming(ClientProtocol::for_app(self.app_type_str))
    }
}

/// Pull the Gemini model name out of an API path.
///
/// Accepts forms like `/v1beta/models/gemini-pro:generateContent`,
/// `/v1/models/gemini-1.5-flash`, `gemini/v1beta/models/<model>:streamGenerateContent`.
/// Returns `None` when no `models/<name>` segment is present.
pub(crate) fn extract_gemini_model_from_path(endpoint: &str) -> Option<String> {
    let segments: Vec<&str> = endpoint.split('/').collect();
    segments
        .iter()
        .position(|s| *s == "models")
        .and_then(|i| segments.get(i + 1).copied())
        // 防御性裁剪：即便调用方传入带 ? 或 :action 的字符串，也只保留 model id 本身
        .map(|s| s.split('?').next().unwrap_or(s))
        .map(|s| s.split(':').next().unwrap_or(s))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::extract_gemini_model_from_path;

    #[test]
    fn extract_model_with_action() {
        assert_eq!(
            extract_gemini_model_from_path("/v1beta/models/gemini-pro:generateContent").as_deref(),
            Some("gemini-pro"),
        );
    }

    #[test]
    fn extract_model_with_dotted_version() {
        assert_eq!(
            extract_gemini_model_from_path("/v1beta/models/gemini-1.5-flash:streamGenerateContent")
                .as_deref(),
            Some("gemini-1.5-flash"),
        );
    }

    #[test]
    fn extract_model_without_action() {
        assert_eq!(
            extract_gemini_model_from_path("/v1/models/gemini-1.5-pro").as_deref(),
            Some("gemini-1.5-pro"),
        );
    }

    #[test]
    fn extract_model_with_proxy_prefix() {
        assert_eq!(
            extract_gemini_model_from_path("/gemini/v1beta/models/gemini-2.0-flash:countTokens")
                .as_deref(),
            Some("gemini-2.0-flash"),
        );
    }

    #[test]
    fn extract_model_with_query_string() {
        assert_eq!(
            extract_gemini_model_from_path("/v1beta/models/gemini-pro:generateContent?key=abc")
                .as_deref(),
            Some("gemini-pro"),
        );
    }

    #[test]
    fn extract_model_missing_segment() {
        assert_eq!(extract_gemini_model_from_path("/v1beta/operations"), None);
    }

    #[test]
    fn extract_model_trailing_models_segment() {
        // `/v1beta/models` (list endpoint) has no following segment → None.
        assert_eq!(extract_gemini_model_from_path("/v1beta/models"), None);
    }

    #[test]
    fn extract_model_get_with_query_only() {
        // GET /v1beta/models/<id>?key=... 无 action verb，仅靠 ':' 拆分会把 query 带进 model 名。
        // 修复后应该把 query 剥掉。
        assert_eq!(
            extract_gemini_model_from_path("/v1beta/models/gemini-pro?key=abc").as_deref(),
            Some("gemini-pro"),
        );
    }

    #[test]
    fn extract_model_get_with_proxy_prefix_and_query() {
        assert_eq!(
            extract_gemini_model_from_path("/gemini/v1beta/models/gemini-2.0-flash?key=abc")
                .as_deref(),
            Some("gemini-2.0-flash"),
        );
    }
}
