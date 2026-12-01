//! 请求上下文模块
//!
//! 提供请求生命周期的上下文管理，封装通用初始化逻辑

use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::{
    error::ErrorProtocol,
    extract_session_id,
    forwarder::RequestForwarder,
    server::ProxyState,
    types::{
        AppProxyConfig, CopilotOptimizerConfig, FailoverPolicy, OptimizerConfig, RectifierConfig,
    },
    ProxyError,
};
use axum::http::HeaderMap;
use std::time::Instant;

/// Upper bound for a replay / shadow request when no timeout is configured.
const SIDE_REQUEST_TIMEOUT_SECS: u64 = 120;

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
    /// Per-app failover policy (FEAT-13, PX-06/07/08/14), loaded once per request.
    pub failover_policy: FailoverPolicy,
    /// Sticky-routing key: the client session id, or a hash of the first
    /// message when the client sends none (PX-07).
    pub sticky_key: Option<String>,
    /// Per-request annotations shared with the logger (PX-02/03/08/09).
    pub meta: std::sync::Arc<crate::proxy::request_meta::RequestMeta>,
    /// Target of the matched routing rule: (provider id, model rewrite) (PX-02).
    pub routing_target: Option<(String, Option<String>)>,
}

/// Key that identifies a conversation for sticky routing (PX-07): the client
/// session id when provided, else a hash of the model and first message
/// (stable for every turn of the same conversation).
pub(crate) fn sticky_session_key(
    session: &crate::proxy::SessionIdResult,
    body: &serde_json::Value,
) -> Option<String> {
    if session.client_provided {
        return Some(session.session_id.clone());
    }
    let first = body
        .get("messages")
        .or_else(|| body.get("input"))
        .or_else(|| body.get("contents"))
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())?;
    // Hash by reference: the first message can be huge (PRX-11).
    let system = body.get("system").or_else(|| body.get("instructions"));
    Some(format!(
        "h:{}:{}",
        crate::proxy::json_canonical::short_value_hash(system),
        crate::proxy::json_canonical::short_value_hash(Some(first))
    ))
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
        extensions: &http::Extensions,
        app_type: AppType,
        tag: &'static str,
        app_type_str: &'static str,
    ) -> Result<Self, ProxyError> {
        let start_time = Instant::now();

        // 从数据库读取应用级代理配置（per-app）
        let app_config = state
            .db
            .get_proxy_config_for_app(app_type_str)
            .await
            .map_err(|e| ProxyError::DatabaseError(e.to_string()))?;

        // 从数据库读取整流器配置
        let rectifier_config = state.db.get_rectifier_config().unwrap_or_default();
        let optimizer_config = state.db.get_optimizer_config().unwrap_or_default();
        let copilot_optimizer_config = state.db.get_copilot_optimizer_config().unwrap_or_default();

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

        let failover_policy = FailoverPolicy::load(&state.db, app_type_str);
        let sticky_key = if failover_policy.sticky_sessions {
            sticky_session_key(&session_result, body)
        } else {
            None
        };

        let meta = crate::proxy::request_meta::from_extensions(extensions)
            .unwrap_or_else(|| crate::proxy::request_meta::RequestMeta::shared(None));
        // UX-13: hints for linking this request to a CLI session.
        let client_cwd = crate::proxy::client_cwd::extract_client_cwd(body);
        meta.set_client_attribution(session_result.client_provided, client_cwd.clone());

        // PX-04/05: a side request is pinned to one provider and skips
        // selection, routing rules, limits and breakers.
        if let Some(side) = meta.side.clone() {
            let provider = state
                .db
                .get_provider_by_id(&side.provider_id, app_type_str)
                .map_err(|e| ProxyError::DatabaseError(e.to_string()))?
                .ok_or(ProxyError::NoAvailableProvider)?;
            return Ok(Self {
                start_time,
                app_config,
                provider: provider.clone(),
                providers: vec![provider],
                current_provider_id,
                request_model,
                outbound_model: None,
                tag,
                app_type_str,
                session_id,
                session_client_provided: session_result.client_provided,
                rectifier_config,
                optimizer_config,
                copilot_optimizer_config,
                failover_policy,
                sticky_key: None,
                meta,
                routing_target: None,
            });
        }

        // 使用共享的 ProviderRouter 选择 Provider（熔断器状态跨请求保持）
        // 注意：只在这里调用一次，结果传递给 forwarder，避免重复消耗 HalfOpen 名额
        // PX-02 / RT-04 / RT-05: the candidate order, routing rules and the
        // context-window check live in `route_plan::plan`, which the routing
        // simulator (RT-06) runs too.
        let active_project = {
            let conn = state.db.conn.lock().unwrap_or_else(|e| e.into_inner());
            crate::services::usage_controls::projects::active_project_on_conn(&conn, app_type_str)
        };
        // OB-01: session and project budgets (same identification as RT-05).
        if let Err(budgets) = state
            .provider_router
            .request_budget_gate(
                app_type_str,
                Some(session_id.as_str()),
                active_project.as_deref(),
            )
            .await
        {
            return Err(ProxyError::BudgetExceeded {
                budgets,
                protocol: ErrorProtocol::from_app(app_type_str),
            });
        }
        let facts = crate::proxy::routing::RequestFacts {
            model: &request_model,
            shape: crate::proxy::routing::RequestShape::Body(body),
            now: chrono::Local::now().time(),
            project_id: active_project.as_deref(),
            cwd: client_cwd.as_deref(),
            session_id: Some(&session_id),
        };
        let planned = crate::proxy::route_plan::plan(
            &state.provider_router,
            &state.db,
            crate::proxy::route_plan::PlanInput {
                app_type: app_type_str,
                facts,
                policy: &failover_policy,
                sticky_key: sticky_key.as_deref(),
                prompt: crate::proxy::route_plan::PromptSize::Body(body),
            },
            false,
        )
        .await;
        let planned = match planned {
            Ok(planned) => planned,
            Err(crate::error::AppError::AllProvidersCircuitOpen) => {
                let summary = state
                    .provider_router
                    .unavailable_summary(app_type_str)
                    .await;
                return Err(ProxyError::AllProvidersCircuitOpen {
                    providers: summary.providers,
                    retry_after_secs: summary.retry_after_secs,
                    protocol: ErrorProtocol::from_app(app_type_str),
                });
            }
            Err(crate::error::AppError::NoProvidersConfigured) => {
                return Err(ProxyError::NoProvidersConfigured)
            }
            Err(crate::error::AppError::ProviderLimitExceeded(msg)) => {
                return Err(ProxyError::ProviderLimitExceeded(msg))
            }
            Err(e) => return Err(ProxyError::DatabaseError(e.to_string())),
        };
        let providers = planned.providers;
        let mut routing_target = None;
        if let Some(rule) = &planned.rule {
            log::info!(
                "[{tag}] [PX-02] routing rule '{}' -> provider {}",
                rule.name,
                rule.target_provider_id
            );
            meta.set_routing_rule(&rule.id, &rule.name);
            routing_target = Some((rule.target_provider_id.clone(), rule.model_rewrite.clone()));
        } else if let Some(rule) = &planned.unavailable_rule {
            log::info!(
                "[{tag}] [PX-02] routing rule '{}' matched but provider {} is unavailable",
                rule.name,
                rule.target_provider_id
            );
        }
        for decision in planned
            .decisions
            .iter()
            .filter(|d| d.reason != "rule_target")
        {
            log::info!("[{tag}] [RT-04] {}", decision.summary());
            meta.add_routing_note(decision.summary());
        }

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
            session_id,
            session_client_provided: session_result.client_provided,
            rectifier_config,
            optimizer_config,
            copilot_optimizer_config,
            failover_policy,
            sticky_key,
            meta,
            routing_target,
        })
    }

    /// Context of a passthrough request (RT-01, CA-18): the provider chain is
    /// given (the addressed provider plus its fallbacks) instead of planned,
    /// and filtered by limits, budgets and breakers. Accounted to `app`.
    pub async fn for_passthrough(
        state: &ProxyState,
        body: &serde_json::Value,
        headers: &HeaderMap,
        extensions: &http::Extensions,
        app: &'static str,
        chain: Vec<Provider>,
        protocol: ErrorProtocol,
    ) -> Result<Self, ProxyError> {
        let start_time = Instant::now();
        let app_config = state
            .db
            .get_proxy_config_for_app(app)
            .await
            .map_err(|e| ProxyError::DatabaseError(e.to_string()))?;
        let current_provider_id = chain.first().map(|p| p.id.clone()).unwrap_or_default();
        let request_model = body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or("unknown")
            .to_string();
        let session_result = extract_session_id(headers, body, app);
        let meta = crate::proxy::request_meta::from_extensions(extensions)
            .unwrap_or_else(|| crate::proxy::request_meta::RequestMeta::shared(None));
        let client_cwd = crate::proxy::client_cwd::extract_client_cwd(body);
        meta.set_client_attribution(session_result.client_provided, client_cwd);

        let providers = match state.provider_router.select_chain(app, chain).await {
            Ok(providers) => providers,
            Err(crate::error::AppError::AllProvidersCircuitOpen) => {
                let summary = state.provider_router.unavailable_summary(app).await;
                return Err(ProxyError::AllProvidersCircuitOpen {
                    providers: summary.providers,
                    retry_after_secs: summary.retry_after_secs,
                    protocol,
                });
            }
            Err(crate::error::AppError::ProviderLimitExceeded(msg)) => {
                return Err(ProxyError::ProviderLimitExceeded(msg))
            }
            Err(_) => return Err(ProxyError::NoAvailableProvider),
        };
        let provider = providers
            .first()
            .cloned()
            .ok_or(ProxyError::NoAvailableProvider)?;
        Ok(Self {
            start_time,
            app_config,
            provider,
            providers,
            current_provider_id,
            request_model,
            outbound_model: None,
            tag: app,
            app_type_str: app,
            session_id: session_result.session_id,
            session_client_provided: session_result.client_provided,
            rectifier_config: state.db.get_rectifier_config().unwrap_or_default(),
            optimizer_config: state.db.get_optimizer_config().unwrap_or_default(),
            copilot_optimizer_config: state.db.get_copilot_optimizer_config().unwrap_or_default(),
            failover_policy: FailoverPolicy::load(&state.db, app),
            sticky_key: None,
            meta,
            routing_target: None,
        })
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
    /// 配置生效规则：
    /// - 故障转移开启：超时配置正常生效（0 表示禁用超时）
    /// - 故障转移关闭：超时配置不生效（全部传入 0）
    pub fn create_forwarder(&self, state: &ProxyState) -> RequestForwarder {
        let (non_streaming_timeout, first_byte_timeout, idle_timeout) =
            if self.app_config.auto_failover_enabled {
                // 故障转移开启：使用配置的值（0 = 禁用超时）
                (
                    self.app_config.non_streaming_timeout as u64,
                    self.app_config.streaming_first_byte_timeout as u64,
                    self.app_config.streaming_idle_timeout as u64,
                )
            } else {
                // 故障转移关闭：不启用超时配置
                log::debug!(
                    "[{}] Failover disabled, timeout configs are bypassed",
                    self.tag
                );
                (0, 0, 0)
            };

        // 故障转移关闭时强制 max_retries=0（仅尝试 1 个 provider），与「不超时 + 不切换」语义一致。
        let max_retries = if self.app_config.auto_failover_enabled {
            self.app_config.max_retries
        } else {
            0
        };

        // PX-04/05: side requests get a throwaway router and status so they
        // never touch breakers, health, counters or the active target, and a
        // bounded timeout so a hung shadow call cannot pin a worker.
        let side = self.meta.side.is_some();
        let (router, status, current_providers) = if side {
            (
                std::sync::Arc::new(crate::proxy::ProviderRouter::isolated(state.db.clone())),
                std::sync::Arc::new(tokio::sync::RwLock::new(
                    crate::proxy::ProxyStatus::default(),
                )),
                std::sync::Arc::new(tokio::sync::RwLock::new(std::collections::HashMap::new())),
            )
        } else {
            (
                state.provider_router.clone(),
                state.status.clone(),
                state.current_providers.clone(),
            )
        };
        let non_streaming_timeout = if side && non_streaming_timeout == 0 {
            SIDE_REQUEST_TIMEOUT_SECS
        } else {
            non_streaming_timeout
        };

        RequestForwarder::new(
            router,
            non_streaming_timeout,
            status,
            current_providers,
            state.gemini_shadow.clone(),
            state.codex_chat_history.clone(),
            state.failover_manager.clone(),
            state.app_handle.clone(),
            self.current_provider_id.clone(),
            self.session_id.clone(),
            self.session_client_provided,
            first_byte_timeout,
            idle_timeout,
            self.rectifier_config.clone(),
            self.optimizer_config.clone(),
            self.copilot_optimizer_config.clone(),
            max_retries,
        )
        .with_failover_policy(&self.failover_policy)
        .with_sticky_key(
            self.failover_policy
                .sticky_sessions
                .then(|| self.sticky_key.clone())
                .flatten(),
        )
        .with_request_tools(
            self.meta.clone(),
            self.routing_target.clone(),
            state.db.clone(),
        )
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
    /// - 故障转移关闭：首包超时禁用；静默期使用安全兜底值
    ///   [`SAFETY_STREAM_IDLE_TIMEOUT_SECS`]，避免已断开的 TCP 流把 CLI 挂起数小时
    ///   （PRX-02）。慢速推理模型在 5 分钟内总会有 keep-alive / delta 数据。
    #[inline]
    pub fn streaming_timeout_config(&self) -> StreamingTimeoutConfig {
        streaming_timeout_config_for(
            self.app_config.auto_failover_enabled,
            self.app_config.streaming_first_byte_timeout as u64,
            self.app_config.streaming_idle_timeout as u64,
        )
    }
}

/// Safety idle timeout between SSE chunks applied even when failover (and
/// thus user-configured timeouts) is disabled.
pub const SAFETY_STREAM_IDLE_TIMEOUT_SECS: u64 = 300;

pub(crate) fn streaming_timeout_config_for(
    failover_enabled: bool,
    first_byte_timeout: u64,
    idle_timeout: u64,
) -> StreamingTimeoutConfig {
    if failover_enabled {
        // 故障转移开启：使用配置的值（0 = 用户明确禁用）
        StreamingTimeoutConfig {
            first_byte_timeout,
            idle_timeout,
        }
    } else {
        StreamingTimeoutConfig {
            first_byte_timeout: 0,
            idle_timeout: SAFETY_STREAM_IDLE_TIMEOUT_SECS,
        }
    }
}

#[cfg(test)]
mod sticky_key_tests {
    use super::*;
    use crate::proxy::{SessionIdResult, SessionIdSource};

    fn generated() -> SessionIdResult {
        SessionIdResult {
            session_id: "random".into(),
            source: SessionIdSource::Generated,
            client_provided: false,
        }
    }

    #[test]
    fn client_session_id_is_the_key() {
        let session = SessionIdResult {
            session_id: "abc".into(),
            source: SessionIdSource::Header,
            client_provided: true,
        };
        assert_eq!(
            sticky_session_key(&session, &serde_json::json!({})).as_deref(),
            Some("abc")
        );
    }

    #[test]
    fn first_message_hash_is_stable_across_turns() {
        let turn1 = serde_json::json!({
            "system": "be nice",
            "messages": [{"role": "user", "content": "hi"}]
        });
        let turn2 = serde_json::json!({
            "system": "be nice",
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "hello"},
                {"role": "user", "content": "more"}
            ]
        });
        let other = serde_json::json!({
            "system": "be nice",
            "messages": [{"role": "user", "content": "different"}]
        });
        let k1 = sticky_session_key(&generated(), &turn1).unwrap();
        assert_eq!(Some(k1.clone()), sticky_session_key(&generated(), &turn2));
        assert_ne!(Some(k1), sticky_session_key(&generated(), &other));
        assert!(sticky_session_key(&generated(), &serde_json::json!({})).is_none());
    }
}

#[cfg(test)]
mod timeout_tests {
    use super::*;

    #[test]
    fn failover_off_still_has_safety_idle_timeout() {
        let cfg = streaming_timeout_config_for(false, 60, 120);
        assert_eq!(cfg.first_byte_timeout, 0);
        assert_eq!(cfg.idle_timeout, SAFETY_STREAM_IDLE_TIMEOUT_SECS);
    }

    #[test]
    fn failover_on_uses_configured_values() {
        let cfg = streaming_timeout_config_for(true, 60, 120);
        assert_eq!(cfg.first_byte_timeout, 60);
        assert_eq!(cfg.idle_timeout, 120);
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
