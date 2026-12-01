//! URL / endpoint building and upstream request-body preparation for
//! `forward()` (REF-03).

use super::*;

/// Copilot optimizer output: classification plus the deterministic request /
/// interaction IDs.
pub(super) type CopilotOptimization = (
    crate::proxy::copilot_optimizer::CopilotClassification,
    Option<String>,
    Option<String>,
);

/// Per-attempt routing switches derived from the app, provider and endpoint.
pub(super) struct RouteFlags {
    pub(super) is_full_url: bool,
    /// GitHub Copilot API uses /chat/completions (no /v1 prefix).
    pub(super) is_copilot: bool,
    pub(super) codex_responses_to_chat: bool,
    pub(super) codex_responses_to_anthropic: bool,
    pub(super) codex_official_auth_passthrough: bool,
    /// Codex → Anthropic: Claude Code emulation is off by default and only
    /// enabled when the user explicitly turns it on in the UI, so requests can
    /// pass a gateway's "Claude Code only" fingerprint check (User-Agent /
    /// anthropic-beta / x-app / system prompt first line). Defaulting to off
    /// avoids leaking the Claude Code fingerprint and identity prompt to
    /// general-purpose gateways.
    pub(super) codex_impersonate_claude_code: bool,
}

impl RouteFlags {
    pub(super) fn new(
        app_type: &AppType,
        provider: &Provider,
        endpoint: &str,
        base_url: &str,
    ) -> Self {
        let is_full_url = provider
            .meta
            .as_ref()
            .and_then(|meta| meta.is_full_url)
            .unwrap_or(false);
        let is_copilot = provider
            .meta
            .as_ref()
            .and_then(|m| m.provider_type.as_deref())
            == Some("github_copilot")
            || base_url.contains("githubcopilot.com");
        // Codex upstream conversion mode — computed early because the [1m]-suffix
        // strip must be skipped on the Anthropic path (the marker has to survive to
        // catalog matching and to the transform's own strip+beta detection).
        let proxy = app_type.entry().proxy;
        let codex_responses_to_chat = proxy.codex_responses
            && crate::proxy::providers::should_convert_codex_responses_to_chat(provider, endpoint);
        let codex_responses_to_anthropic = proxy.codex_responses
            && crate::proxy::providers::should_convert_codex_responses_to_anthropic(
                provider, endpoint,
            );
        let codex_official_auth_passthrough = proxy.official_auth_passthrough
            && crate::proxy::providers::is_codex_official_provider(provider);
        let codex_impersonate_claude_code = codex_responses_to_anthropic
            && provider
                .meta
                .as_ref()
                .and_then(|meta| meta.impersonate_claude_code)
                == Some(true);
        Self {
            is_full_url,
            is_copilot,
            codex_responses_to_chat,
            codex_responses_to_anthropic,
            codex_official_auth_passthrough,
            codex_impersonate_claude_code,
        }
    }
}

/// Everything `forward()` needs after URL resolution and body conversion.
pub(super) struct PreparedRequest {
    pub(super) url: String,
    pub(super) effective_endpoint: String,
    /// Final outbound body (private params filtered, overrides applied).
    pub(super) body: Value,
    pub(super) resolved_claude_api_format: Option<String>,
    pub(super) needs_transform: bool,
    /// Real upstream model name after every mapping / rewrite.
    pub(super) outbound_model: Option<String>,
    /// Codex→Anthropic: the model carried the [1m] marker (adds the
    /// context-1m beta header).
    pub(super) codex_anthropic_one_m: bool,
    pub(super) copilot_optimization: Option<CopilotOptimization>,
}

impl RequestForwarder {
    /// Model mapping, URL resolution and body conversion for one attempt.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn prepare_request(
        &self,
        app_type: &AppType,
        provider: &Provider,
        endpoint: &str,
        body: &Value,
        headers: &axum::http::HeaderMap,
        adapter: &dyn ProviderAdapter,
        route: &RouteFlags,
        base_url: String,
    ) -> Result<PreparedRequest, ProxyError> {
        let mut mapped_body = self
            .map_request_model(app_type, provider, body, route)
            .await?;

        // --- Copilot 优化器：分类 + 请求体优化（在格式转换之前执行） ---
        // 注意：确定性 ID 也在此处计算，因为 mapped_body 在格式转换时会被 move
        //
        // 执行顺序（与 copilot-api 对齐）：
        //   1. 先在原始 body 上分类（保留 tool_result 语义，避免误判为 user）
        //   2. 再清洗孤立 tool_result（防止上游 API 报错）
        //   3. 再合并 tool_result + text（减少 premium 计费）
        let copilot_optimization = if route.is_copilot && self.copilot_optimizer_config.enabled {
            Some(self.apply_copilot_optimizer(&mut mapped_body, body, headers))
        } else {
            None
        };

        let base_url = self
            .resolve_copilot_base_url(provider, route, base_url)
            .await;

        let resolved_claude_api_format = if adapter.is_anthropic_native() {
            Some(
                self.resolve_claude_api_format(provider, &mapped_body, route.is_copilot)
                    .await,
            )
        } else {
            None
        };
        if adapter.is_anthropic_native() {
            if let Some(api_format) = resolved_claude_api_format.as_deref() {
                crate::proxy::providers::normalize_anthropic_messages_for_provider(
                    &mut mapped_body,
                    provider,
                    api_format,
                );
                self.apply_media_prevention(&mut mapped_body, provider);
            }
        }
        let needs_transform = match resolved_claude_api_format.as_deref() {
            Some(api_format) => {
                crate::proxy::providers::claude_api_format_needs_transform(api_format)
            }
            None => adapter.needs_transform(provider),
        };

        let (effective_endpoint, url) = resolve_upstream_url(
            adapter,
            provider,
            endpoint,
            &base_url,
            route,
            resolved_claude_api_format.as_deref(),
            needs_transform,
            &mapped_body,
        );

        // 记录映射后的出站模型名（此时 mapped_body 已完成接管映射 / [1m] 剥离 /
        // Copilot 归一化）。格式转换后若 body 仍带 model 字段会在下方刷新覆盖；
        // gemini_native 等模型在 URL 中的格式则保留此处的转换前真值。
        let mut outbound_model = mapped_body
            .get("model")
            .and_then(|m| m.as_str())
            .filter(|m| !m.is_empty())
            .map(str::to_string);

        let (mut request_body, codex_anthropic_one_m) = self
            .convert_request_body(
                provider,
                adapter,
                route,
                resolved_claude_api_format.as_deref(),
                needs_transform,
                mapped_body,
            )
            .await?;

        if app_type.entry().proxy.codex_responses {
            self.apply_media_prevention(&mut request_body, provider);
        }

        let filtered_body = finalize_request_body(request_body, provider, route.is_copilot);
        // 出站 body 定稿后刷新真值（覆盖 Codex chat 上游模型覆写、转换层模型改写）
        if let Some(m) = filtered_body
            .get("model")
            .and_then(|m| m.as_str())
            .filter(|m| !m.is_empty())
        {
            outbound_model = Some(m.to_string());
        }

        Ok(PreparedRequest {
            url,
            effective_endpoint,
            body: filtered_body,
            resolved_claude_api_format,
            needs_transform,
            outbound_model,
            codex_anthropic_one_m,
            copilot_optimization,
        })
    }

    /// Apply model mapping (independent of format conversion), thinking-type
    /// normalisation, Grok/Copilot model routing and the `[1m]` suffix strip.
    async fn map_request_model(
        &self,
        app_type: &AppType,
        provider: &Provider,
        body: &Value,
        route: &RouteFlags,
    ) -> Result<Value, ProxyError> {
        // App-specific mapping (Claude Desktop proxy 模式必须先把 Desktop 可见的
        // claude-* route 映射成真实上游模型名，并且未知 route 要直接报错，不能使用
        // 默认模型兜底) replaces the generic model mapper.
        let mapped_body = if let Some(map_model) = app_type.entry().proxy.map_request_model {
            map_model(body.clone(), provider)
                .map_err(|e| ProxyError::InvalidRequest(e.to_string()))?
        } else {
            let (mapped_body, _original_model, _mapped_model) =
                crate::proxy::model_mapper::apply_model_mapping(body.clone(), provider);
            mapped_body
        };

        // 与 CCH 对齐：请求前不做 thinking 主动改写（仅保留兼容入口）
        let mut mapped_body = normalize_thinking_type(mapped_body);

        // Grok Build exposes a stable client-side model profile in config.toml.
        // Route requests to the provider's real upstream model before applying
        // the optional Responses -> Chat/Anthropic bridge.
        if app_type.entry().proxy.pins_upstream_model {
            crate::proxy::providers::apply_codex_upstream_model(provider, &mut mapped_body);
        }

        if route.is_copilot {
            mapped_body =
                crate::proxy::providers::copilot_model_map::apply_copilot_model_normalization(
                    mapped_body,
                );
            self.apply_copilot_live_model_resolution(provider, &mut mapped_body)
                .await;
        } else if !route.codex_responses_to_anthropic {
            // Skip on the Codex→Anthropic path: stripping [1m] here would break both the
            // model-catalog match (apply_codex_upstream_model) and the transform's own
            // strip+`context-1m` beta detection. The marker is stripped later, on the
            // final anthropic_body.
            mapped_body =
                crate::proxy::model_mapper::strip_one_m_suffix_for_upstream_from_body(mapped_body);
        }
        Ok(mapped_body)
    }

    /// GitHub Copilot 动态 endpoint 路由：从 CopilotAuthManager 获取缓存的 API
    /// endpoint（支持企业版等非默认 endpoint）。
    async fn resolve_copilot_base_url(
        &self,
        provider: &Provider,
        route: &RouteFlags,
        base_url: String,
    ) -> String {
        if !route.is_copilot || route.is_full_url {
            return base_url;
        }
        let Some(app_handle) = &self.app_handle else {
            return base_url;
        };
        let copilot_state = app_handle.state::<CopilotAuthState>();
        let copilot_auth = copilot_state.0.read().await;

        // 从 provider.meta 获取关联的 GitHub 账号 ID
        let account_id = provider
            .meta
            .as_ref()
            .and_then(|m| m.managed_account_id_for("github_copilot"));

        let dynamic_endpoint = match &account_id {
            Some(id) => copilot_auth.get_api_endpoint(id).await,
            None => copilot_auth.get_default_api_endpoint().await,
        };

        // 只在动态 endpoint 与当前 base_url 不同时替换
        if dynamic_endpoint != base_url {
            log::debug!(
                "[Copilot] 使用动态 API endpoint: {} (原: {})",
                dynamic_endpoint,
                base_url
            );
            return dynamic_endpoint;
        }
        base_url
    }

    /// Convert the mapped body into the upstream protocol (Codex→Chat,
    /// Codex→Anthropic, Claude→OpenAI/Gemini/…, or adapter transform).
    ///
    /// Returns the converted body and whether the Codex→Anthropic model carried
    /// the `[1m]` marker.
    async fn convert_request_body(
        &self,
        provider: &Provider,
        adapter: &dyn ProviderAdapter,
        route: &RouteFlags,
        resolved_claude_api_format: Option<&str>,
        needs_transform: bool,
        mapped_body: Value,
    ) -> Result<(Value, bool), ProxyError> {
        if route.codex_responses_to_chat {
            return Ok((
                self.convert_codex_responses_to_chat(provider, mapped_body)
                    .await?,
                false,
            ));
        }
        if route.codex_responses_to_anthropic {
            return self.convert_codex_responses_to_anthropic(provider, route, mapped_body);
        }
        if !needs_transform {
            return Ok((mapped_body, false));
        }
        let body = if adapter.is_anthropic_native() {
            let api_format = resolved_claude_api_format
                .unwrap_or_else(|| crate::proxy::providers::get_claude_api_format(provider));
            crate::proxy::providers::transform_claude_request_for_api_format(
                mapped_body,
                provider,
                api_format,
                self.session_client_provided
                    .then_some(self.session_id.as_str()),
                Some(self.gemini_shadow.as_ref()),
            )?
        } else {
            adapter.transform_request(mapped_body, provider)?
        };
        Ok((body, false))
    }

    async fn convert_codex_responses_to_chat(
        &self,
        provider: &Provider,
        mut mapped_body: Value,
    ) -> Result<Value, ProxyError> {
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
        crate::proxy::providers::apply_codex_chat_upstream_model(provider, &mut mapped_body);
        let reasoning_config =
            crate::proxy::providers::resolve_codex_chat_reasoning_config(provider, &mapped_body);
        crate::proxy::bridge_capture::capture_with(
            "resp2c",
            || serde_json::json!({ "body": mapped_body, "reasoning": reasoning_config }),
        );
        let mut chat_body = crate::proxy::providers::transform_codex_chat::responses_to_chat_completions_with_reasoning(
            mapped_body,
            reasoning_config.as_ref(),
        )?;
        crate::proxy::providers::inject_codex_chat_prompt_cache_key(
            provider,
            &mut chat_body,
            explicit_prompt_cache_key.as_deref(),
            self.session_client_provided
                .then_some(self.session_id.as_str()),
        );
        Ok(chat_body)
    }

    fn convert_codex_responses_to_anthropic(
        &self,
        provider: &Provider,
        route: &RouteFlags,
        mut mapped_body: Value,
    ) -> Result<(Value, bool), ProxyError> {
        crate::proxy::providers::apply_codex_upstream_model(provider, &mut mapped_body);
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
        crate::proxy::bridge_capture::capture_with("resp2a", || {
            serde_json::json!({
                "body": mapped_body,
                "default_max_tokens": DEFAULT_CODEX_ANTHROPIC_MAX_TOKENS,
            })
        });
        let mut anthropic_body =
            crate::proxy::providers::transform_codex_anthropic::responses_request_to_anthropic(
                mapped_body,
                DEFAULT_CODEX_ANTHROPIC_MAX_TOKENS,
            )?;
        // Handle the 1M-context marker [1m]: strip the model-name suffix (the
        // gateway doesn't recognize it) and set the flag so the beta header is
        // added. apply_codex_upstream_model may have just written back a model
        // name carrying [1m] from the provider config, so strip it once more on
        // the final body here.
        let mut one_m = false;
        if let Some(model) = anthropic_body.get("model").and_then(|v| v.as_str()) {
            let stripped = crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(model);
            if stripped != model {
                one_m = true;
                anthropic_body["model"] = Value::String(stripped.to_string());
            }
        }
        if route.codex_impersonate_claude_code {
            prepend_claude_code_system_prompt(&mut anthropic_body);
        }
        // Enable Anthropic prompt caching (no beta header required). Reuse the
        // configured TTL rather than silently forcing 5m on this conversion path.
        // otherwise system/tools/history are re-sent at full price every round,
        // inflating cost and first-token latency. The injector handles the
        // string→array `system` conversion and the new-breakpoint budget.
        crate::proxy::cache_injector::inject(
            &mut anthropic_body,
            &codex_anthropic_cache_config(&self.optimizer_config),
        );
        Ok((anthropic_body, one_m))
    }
}

/// Rewrite the endpoint for the target protocol and join it with the base URL.
///
/// Returns `(effective_endpoint, url)`.
#[allow(clippy::too_many_arguments)]
fn resolve_upstream_url(
    adapter: &dyn ProviderAdapter,
    provider: &Provider,
    endpoint: &str,
    base_url: &str,
    route: &RouteFlags,
    resolved_claude_api_format: Option<&str>,
    needs_transform: bool,
    mapped_body: &Value,
) -> (String, String) {
    let (effective_endpoint, passthrough_query) = if route.codex_responses_to_chat {
        rewrite_codex_responses_endpoint_to_chat(endpoint)
    } else if route.codex_responses_to_anthropic {
        rewrite_codex_responses_endpoint_to_anthropic(endpoint)
    } else if needs_transform && adapter.is_anthropic_native() {
        let api_format = resolved_claude_api_format
            .unwrap_or_else(|| crate::proxy::providers::get_claude_api_format(provider));
        rewrite_claude_transform_endpoint(endpoint, api_format, route.is_copilot, mapped_body)
    } else {
        (
            endpoint.to_string(),
            split_endpoint_and_query(endpoint)
                .1
                .map(ToString::to_string),
        )
    };

    let codex_chat_base_is_full_endpoint =
        route.codex_responses_to_chat && base_url_is_full_endpoint(base_url, "/chat/completions");

    // Defensive fallback mirroring `codex_chat_base_is_full_endpoint`: if a user pastes
    // a base URL already ending in the Anthropic `/v1/messages` endpoint but leaves the
    // "full URL" switch off, treat it as a full endpoint so we don't double-append
    // `/v1/messages` (→ `.../v1/messages/v1/messages`, a non-retryable 400). Matches the
    // exact endpoint suffix, so prefixed gateways like `.../api/v1/messages` are covered.
    let codex_anthropic_base_is_full_endpoint =
        route.codex_responses_to_anthropic && base_url_is_full_endpoint(base_url, "/v1/messages");

    let url = if matches!(resolved_claude_api_format, Some("gemini_native")) {
        crate::proxy::gemini_url::resolve_gemini_native_url(
            base_url,
            &effective_endpoint,
            route.is_full_url,
        )
    } else if route.is_full_url
        || codex_chat_base_is_full_endpoint
        || codex_anthropic_base_is_full_endpoint
    {
        append_query_to_full_url(base_url, passthrough_query.as_deref())
    } else {
        adapter.build_url(base_url, &effective_endpoint)
    };
    (effective_endpoint, url)
}

/// 过滤私有参数（以 `_` 开头的字段），防止内部信息泄露到上游；随后应用
/// provider 的本地代理 body 覆盖（Copilot 除外）。
fn finalize_request_body(request_body: Value, provider: &Provider, is_copilot: bool) -> Value {
    // 默认使用空白名单，过滤所有 _ 前缀字段
    let mut filtered_body = prepare_upstream_request_body(request_body);
    if !is_copilot {
        if let Some(overrides) = provider
            .meta
            .as_ref()
            .and_then(|meta| meta.local_proxy_request_overrides.as_ref())
        {
            if apply_local_proxy_body_overrides(&mut filtered_body, overrides) {
                filtered_body = prepare_upstream_request_body(filtered_body);
            }
        }
    }
    filtered_body
}
