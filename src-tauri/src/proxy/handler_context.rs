//! 请求上下文模块
//!
//! 提供请求生命周期的上下文管理，封装通用初始化逻辑

use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::routing::RoutingConfig;
use crate::proxy::{
    extract_session_id,
    forwarder::{ForwarderSettings, RequestForwarder},
    pipeline::timeout::TimeoutPolicy,
    server::ProxyState,
    types::{AppProxyConfig, CopilotOptimizerConfig, OptimizerConfig, RectifierConfig},
    ProxyError,
};
use axum::http::HeaderMap;
use std::sync::Arc;
use std::time::Instant;

/// 流式超时配置
#[derive(Debug, Clone, Copy)]
pub struct StreamingTimeoutConfig {
    /// 首字节超时（秒），0 表示禁用
    pub first_byte_timeout: u64,
    /// 静默期超时（秒），0 表示禁用
    pub idle_timeout: u64,
}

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
    /// 选中的 Provider（故障转移链的第一个）
    pub provider: Provider,
    /// 完整的 Provider 列表（用于故障转移）
    providers: Vec<Provider>,
    /// 请求开始时的"当前供应商"（用于判断是否需要同步 UI/托盘）
    ///
    /// The effective current provider (the device-local setting, else the
    /// database `is_current` row), so a fresh install whose local setting is
    /// empty does not count its first request as a failover (CCS-076).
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
    /// The client's own session id (sent in upstream session headers, PROXY-44).
    pub upstream_session_id: String,
    /// 整流器配置
    pub rectifier_config: RectifierConfig,
    /// 优化器配置
    pub optimizer_config: OptimizerConfig,
    /// Copilot 优化器配置
    pub copilot_optimizer_config: CopilotOptimizerConfig,
    /// Per-app routing config (PROXY-19; default = fixed priority order).
    pub routing_config: Arc<RoutingConfig>,
    /// Model routing rule that fired for this request (PRODUCT-13/57).
    pub routing_rule: Option<String>,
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
    /// * `uri` - Gemini-style routes: the request model is taken from the URI
    ///   path (`/v1beta/models/<model>:action`) *before* routing, so model
    ///   rules see the real model instead of "unknown" (P2-10, CCS-076)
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
        uri: Option<&axum::http::Uri>,
    ) -> Result<Self, ProxyError> {
        let start_time = Instant::now();

        // 一次性获取该 app 的配置快照（per-app 代理配置、整流器/优化器配置、供应商列表、
        // 故障转移队列）。命中缓存时不访问数据库；配置写入后由 update_hook 自动失效。
        let snapshot = state
            .db
            .proxy_request_snapshot_async(app_type_str)
            .await
            .map_err(|e| ProxyError::DatabaseError(e.to_string()))?;

        let app_config = snapshot.app_config.clone();
        let rectifier_config = snapshot.rectifier_config.clone();
        let optimizer_config = snapshot.optimizer_config.clone();
        let copilot_optimizer_config = snapshot.copilot_optimizer_config.clone();

        let current_provider_id =
            crate::proxy::provider_router::effective_current_provider_id(&snapshot)
                .unwrap_or_default();

        // 从请求体（Gemini: URI 路径）提取模型名称
        let request_model = match uri {
            Some(uri) => model_from_uri(uri),
            None => body
                .get("model")
                .and_then(|m| m.as_str())
                .unwrap_or("unknown")
                .to_string(),
        };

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
        let providers = state
            .provider_router
            .select_providers_from_snapshot(&snapshot)
            .await
            .map_err(|e| match e {
                crate::error::AppError::AllProvidersCircuitOpen => {
                    ProxyError::AllProvidersCircuitOpen
                }
                crate::error::AppError::NoProvidersConfigured => ProxyError::NoProvidersConfigured,
                _ => ProxyError::DatabaseError(e.to_string()),
            })?;

        // PROXY-19: optional strategy / sticky-session reordering of the
        // available providers. The default config returns them unchanged.
        let routing = state.provider_router.routing();
        let routing_config = routing
            .config_for(state.provider_router.db(), app_type_str)
            .await;
        let sticky_session = session_result
            .client_provided
            .then_some(session_id.as_str());
        let decision = routing.route(
            app_type_str,
            &routing_config,
            sticky_session,
            &request_model,
            providers,
        );
        if let Some(rule) = &decision.rule {
            log::debug!(
                "[{tag}] routing rule '{rule}' matched model {request_model} (fell back: {})",
                decision.rule_fell_back
            );
        }
        let routing_rule = decision.rule.clone();
        let providers = decision.providers;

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

        Ok(Self {
            start_time,
            app_config,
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
            upstream_session_id: session_result.upstream_session_id().to_string(),
            rectifier_config,
            optimizer_config,
            copilot_optimizer_config,
            routing_config,
            routing_rule,
        })
    }

    /// 创建 RequestForwarder
    ///
    /// 使用共享的 ProviderRouter，确保熔断器状态跨请求保持
    ///
    /// 配置生效规则：
    /// - 故障转移开启：超时配置正常生效（0 表示禁用超时）
    /// - 故障转移关闭：超时配置不生效（全部传入 0）
    pub fn create_forwarder(&self, state: &ProxyState) -> RequestForwarder {
        // 故障转移关闭时强制 max_retries=0（仅尝试 1 个 provider），与「不超时 + 不切换」语义一致。
        let max_retries = if self.app_config.auto_failover_enabled {
            self.app_config.max_retries
        } else {
            log::debug!(
                "[{}] Failover disabled, timeout configs are bypassed",
                self.tag
            );
            0
        };

        RequestForwarder::new(
            state.provider_router.clone(),
            state.metrics.clone(),
            state.current_providers.clone(),
            state.gemini_shadow.clone(),
            state.codex_chat_history.clone(),
            state.failover_manager.clone(),
            state.app_handle.clone(),
            &state.auth_managers,
            ForwarderSettings {
                timeouts: self.timeout_policy(),
                max_retries,
                current_provider_id_at_start: self.current_provider_id.clone(),
                session_id: self.session_id.clone(),
                upstream_session_id: self.upstream_session_id.clone(),
                session_client_provided: self.session_client_provided,
                rectifier_config: self.rectifier_config.clone(),
                optimizer_config: self.optimizer_config.clone(),
                copilot_optimizer_config: self.copilot_optimizer_config.clone(),
                routing_config: self.routing_config.clone(),
                routing_rule: self.routing_rule.clone(),
            },
        )
    }

    /// The request's timeout policy (PROXY-08), resolved once from the app config.
    pub fn timeout_policy(&self) -> TimeoutPolicy {
        TimeoutPolicy::from_app_config(&self.app_config)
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

    /// 获取流式超时配置
    ///
    /// 配置生效规则：
    /// - 故障转移开启：返回配置的值（0 表示禁用超时检查）
    /// - 故障转移关闭：返回 0（禁用超时检查）
    #[inline]
    pub fn streaming_timeout_config(&self) -> StreamingTimeoutConfig {
        self.timeout_policy().streaming_config()
    }

    /// Body read limit for response handlers (zero = none); see [`TimeoutPolicy`].
    #[inline]
    pub fn body_read_timeout(&self) -> std::time::Duration {
        self.timeout_policy().body_read_timeout()
    }

    /// The session id per-session proxy state (the Gemini shadow store) may
    /// be keyed by: only a client-provided id. A generated id is new on every
    /// request, so state recorded under it is never read back (CCS-058).
    pub fn client_session_id(&self) -> Option<&str> {
        client_session_id(&self.session_id, self.session_client_provided)
    }
}

/// 从 URI 提取模型名称（Gemini 专用）
///
/// Gemini API 的模型名称在 URI 中，格式如：
/// `/v1beta/models/gemini-pro:generateContent`
fn model_from_uri(uri: &axum::http::Uri) -> String {
    // 用 path() 而不是 path_and_query()：模型名必须从路径段中解析，
    // 否则 GET /v1beta/models/<id>?key=... 会把 query 拼到 request_model 上。
    extract_gemini_model_from_path(uri.path()).unwrap_or_else(|| "unknown".to_string())
}

fn client_session_id(session_id: &str, client_provided: bool) -> Option<&str> {
    client_provided.then_some(session_id)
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
    use super::{client_session_id, extract_gemini_model_from_path, RequestContext};
    use crate::app_config::AppType;
    use crate::database::Database;
    use crate::provider::Provider;
    use crate::proxy::routing::{save_routing_config, ModelRoutingRule, RoutingConfig};
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    /// CCS-076 / P2-10: a Gemini request's model lives in the URI. Routing
    /// must see it, so a rule on `gemini-2.5-flash*` picks its provider first
    /// and the request names the rule.
    #[tokio::test]
    #[serial]
    async fn ccs076_gemini_uri_model_drives_model_routing_rules() {
        let home = tempfile::tempdir().expect("temp home");
        let home_str = home.path().to_string_lossy().to_string();
        let _env = crate::test_support::EnvGuard::new(&[
            ("HOME", Some(&home_str)),
            ("USERPROFILE", Some(&home_str)),
            ("CC_SWITCH_TEST_HOME", Some(&home_str)),
        ]);
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("db"));
        for (id, sort) in [("g-default", 1), ("g-flash", 2)] {
            let mut provider = Provider::with_id(id.to_string(), id.to_string(), json!({}), None);
            provider.sort_index = Some(sort);
            db.save_provider("gemini", &provider).unwrap();
            db.add_to_failover_queue("gemini", id).unwrap();
        }
        db.set_current_provider("gemini", "g-default").unwrap();
        let mut config = db.get_proxy_config_for_app("gemini").await.unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).await.unwrap();
        save_routing_config(
            &db,
            "gemini",
            &RoutingConfig {
                model_rules: vec![ModelRoutingRule {
                    name: "flash".to_string(),
                    pattern: "gemini-2.5-flash*".to_string(),
                    providers: vec!["g-flash".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .unwrap();

        let state = crate::proxy::response_processor::tests::build_state(db);
        let uri: axum::http::Uri = "/v1beta/models/gemini-2.5-flash:generateContent?key=abc"
            .parse()
            .unwrap();
        let ctx = RequestContext::new(
            &state,
            &json!({"contents": []}),
            &axum::http::HeaderMap::new(),
            AppType::Gemini,
            "Gemini",
            "gemini",
            Some(&uri),
        )
        .await
        .expect("request context");
        assert_eq!(ctx.request_model, "gemini-2.5-flash");
        assert_eq!(ctx.provider.id, "g-flash", "the rule's provider is first");
        assert_eq!(ctx.routing_rule.as_deref(), Some("flash"));
        // The failover tail is kept (non-exclusive rule).
        let chain: Vec<String> = ctx.get_providers().into_iter().map(|p| p.id).collect();
        assert_eq!(chain, ["g-flash", "g-default"]);
        // Local current unset: the database row is the effective current.
        assert_eq!(ctx.current_provider_id, "g-default");
        crate::settings::set_current_provider(&AppType::Gemini, None).ok();
    }

    /// CCS-058: a generated session id never keys per-session state.
    #[test]
    fn client_session_id_requires_a_client_provided_id() {
        assert_eq!(client_session_id("sess-1", true), Some("sess-1"));
        assert_eq!(client_session_id("generated-uuid", false), None);
    }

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
