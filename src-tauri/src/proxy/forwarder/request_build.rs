//! `forward` 的请求构建阶段（REF-12：自 `forward` 拆出，代码原样搬移）
//!
//! 路由判定 → 模型映射 / Copilot 优化 → API 格式解析与请求体转换 → 认证头 →
//! 有序出站头。发送与响应处理见 `send.rs`。

use super::helpers::*;
use super::*;

/// 一次转发的路由判定（只依赖供应商配置与端点，不读请求体）
#[derive(Clone, Copy)]
pub(super) struct RouteFlags {
    pub is_full_url: bool,
    /// GitHub Copilot API 使用 /chat/completions（无 /v1 前缀）
    pub is_copilot: bool,
    pub codex_responses_to_chat: bool,
    pub codex_responses_to_anthropic: bool,
    pub codex_official_auth_passthrough: bool,
    /// 多供应商共存应用的逐供应商透传（FEAT-09）
    pub additive_passthrough: bool,
    pub additive_anthropic: bool,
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

        // GitHub Copilot API 使用 /chat/completions（无 /v1 前缀）
        let is_copilot = provider
            .meta
            .as_ref()
            .and_then(|m| m.provider_type.as_deref())
            == Some("github_copilot")
            || base_url.contains("githubcopilot.com");

        // Codex upstream conversion mode — computed early because the [1m]-suffix strip
        // must be skipped on the Anthropic path (the marker has to survive to
        // catalog matching and to the transform's own strip+beta detection).
        let codex_responses_to_chat = matches!(app_type, AppType::Codex | AppType::GrokBuild)
            && super::super::providers::should_convert_codex_responses_to_chat(provider, endpoint);
        let codex_responses_to_anthropic = matches!(app_type, AppType::Codex | AppType::GrokBuild)
            && super::super::providers::should_convert_codex_responses_to_anthropic(
                provider, endpoint,
            );
        let codex_official_auth_passthrough = matches!(app_type, AppType::Codex)
            && super::super::providers::is_codex_official_provider(provider);

        // 多供应商共存应用的逐供应商透传（FEAT-09）：请求体与客户端协议头原样转发，
        // 只替换上游地址与凭据；不做模型映射、[1m] 剥离等改写。
        let additive_passthrough = app_type.is_additive_mode();
        let additive_anthropic = additive_passthrough
            && super::super::providers::additive::protocol_for(app_type, &provider.settings_config)
                == Some(super::super::providers::additive::AdditiveProtocol::Anthropic);

        Self {
            is_full_url,
            is_copilot,
            codex_responses_to_chat,
            codex_responses_to_anthropic,
            codex_official_auth_passthrough,
            additive_passthrough,
            additive_anthropic,
        }
    }
}

/// 请求体定稿后的结果
pub(super) struct PreparedRequest {
    /// 过滤私有参数并应用本地覆写后的出站请求体
    pub body: Value,
    pub effective_endpoint: String,
    pub url: String,
    pub resolved_claude_api_format: Option<String>,
    pub needs_transform: bool,
    pub codex_impersonate_claude_code: bool,
    /// Codex→Anthropic：模型名带 [1m] 标记时已剥离，需要加 context-1m beta
    pub codex_anthropic_one_m: bool,
    /// 出站模型真值（转换后若 body 不再带 model，保留转换前的映射结果）
    pub outbound_model: Option<String>,
}

fn non_empty_model(body: &Value) -> Option<String> {
    body.get("model")
        .and_then(|m| m.as_str())
        .filter(|m| !m.is_empty())
        .map(str::to_string)
}

/// Copilot 指纹头名（由 get_auth_headers 注入，需在原始头中去重）
pub(super) fn copilot_fingerprint_headers(is_copilot: bool) -> &'static [&'static str] {
    if is_copilot {
        &[
            "user-agent",
            "editor-version",
            "editor-plugin-version",
            "copilot-integration-id",
            "x-github-api-version",
            "openai-intent",
            // 新增 headers
            "x-initiator",
            "x-interaction-type",
            "x-interaction-id",
            "x-vscode-user-agent-library-version",
            "x-request-id",
            "x-agent-task-id",
        ]
    } else {
        &[]
    }
}

/// 自定义 User-Agent：与 reachability / model_fetch 共用 parse_custom_user_agent，
/// 运行时静默忽略非法值（前端在输入处给非阻断提示，不在保存时阻断）。
/// Copilot 指纹 UA 不可覆盖。
pub(super) fn outbound_user_agent(
    provider: &Provider,
    is_copilot: bool,
    codex_impersonate_claude_code: bool,
) -> Option<http::HeaderValue> {
    let custom_user_agent = if is_copilot {
        None
    } else {
        provider
            .meta
            .as_ref()
            .and_then(|meta| meta.custom_user_agent_header().ok().flatten())
    };
    // Codex→Anthropic emulation: when there is no custom UA, override Codex's
    // codex_cli_rs UA with the Claude Code UA.
    if custom_user_agent.is_none() && codex_impersonate_claude_code {
        Some(http::HeaderValue::from_static(CLAUDE_CODE_USER_AGENT))
    } else {
        custom_user_agent
    }
}

/// Copilot 优化器的动态 header 注入：按分类改写 x-initiator / x-interaction-type，
/// 写入确定性 request id，有 session 时追加 x-interaction-id。
fn apply_copilot_optimization_headers(
    auth_headers: &mut Vec<(http::HeaderName, http::HeaderValue)>,
    optimization: &CopilotOptimization,
    request_classification: bool,
) {
    let (classification, det_request_id, interaction_id) = optimization;
    for (name, value) in auth_headers.iter_mut() {
        match name.as_str() {
            "x-initiator" if request_classification => {
                *value = http::HeaderValue::from_static(classification.initiator);
            }
            "x-interaction-type" if classification.is_subagent => {
                // 子代理请求：conversation-subagent 不计 premium interaction
                *value = http::HeaderValue::from_static("conversation-subagent");
            }
            "x-request-id" | "x-agent-task-id" => {
                if let Some(det_id) = det_request_id {
                    if let Ok(hv) = http::HeaderValue::from_str(det_id) {
                        *value = hv;
                    }
                }
            }
            _ => {}
        }
    }

    // x-interaction-id：仅在有 session 时注入（不在 get_auth_headers 中）
    if let Some(iid) = interaction_id {
        if let Ok(hv) = http::HeaderValue::from_str(iid) {
            auth_headers.push((http::HeaderName::from_static("x-interaction-id"), hv));
        }
    }

    if classification.is_subagent {
        log::info!(
            "[Copilot] 子代理请求: x-initiator=agent, x-interaction-type=conversation-subagent"
        );
    }
}

/// 出站认证头与 Codex OAuth 会话头
pub(super) struct OutboundAuth {
    pub auth_headers: Vec<(http::HeaderName, http::HeaderValue)>,
    pub codex_oauth_session_headers: Vec<(http::HeaderName, http::HeaderValue)>,
}

impl RequestForwarder {
    /// 模型映射、thinking 归一化、[1m] 剥离、Copilot 归一化与优化（在格式转换之前）。
    ///
    /// 确定性 ID 也在此处计算，因为请求体在格式转换时会被 move。
    pub(super) async fn map_request_model(
        &self,
        app_type: &AppType,
        provider: &Provider,
        body: &Value,
        headers: &axum::http::HeaderMap,
        flags: &RouteFlags,
    ) -> Result<(Value, Option<CopilotOptimization>), ProxyError> {
        // 应用模型映射（独立于格式转换）
        // Claude Desktop proxy 模式必须先把 Desktop 可见的 claude-* route
        // 映射成真实上游模型名，并且未知 route 要直接报错，不能使用默认模型兜底。
        let mapped_body = if flags.additive_passthrough {
            body.clone()
        } else if matches!(app_type, AppType::ClaudeDesktop) {
            crate::claude_desktop_config::map_proxy_request_model(body.clone(), provider)
                .map_err(|e| ProxyError::InvalidRequest(e.to_string()))?
        } else {
            // 规则路由（PRX-F1）优先，未命中时回落到 env 模型映射
            let (mapped_body, matched_rule) = super::super::model_routing::apply_model_routing(
                body.clone(),
                provider,
                self.routing_override.as_ref(),
            );
            if let Some(client_model) = body.get("model").and_then(Value::as_str) {
                super::super::model_routing::record_decision(
                    app_type.as_str(),
                    &provider.id,
                    client_model,
                    matched_rule.as_deref(),
                );
            }
            mapped_body
        };

        // 与 CCH 对齐：请求前不做 thinking 主动改写（仅保留兼容入口）
        let mut mapped_body = normalize_thinking_type(mapped_body);

        // Grok Build exposes a stable client-side model profile in config.toml.
        // Route requests to the provider's real upstream model before applying
        // the optional Responses -> Chat/Anthropic bridge.
        if matches!(app_type, AppType::GrokBuild) {
            super::super::providers::apply_codex_upstream_model(provider, &mut mapped_body);
        }

        if flags.is_copilot {
            mapped_body =
                super::super::providers::copilot_model_map::apply_copilot_model_normalization(
                    mapped_body,
                );
            self.apply_copilot_live_model_resolution(provider, &mut mapped_body)
                .await;
        } else if !flags.codex_responses_to_anthropic && !flags.additive_passthrough {
            // Skip on the Codex→Anthropic path: stripping [1m] here would break both the
            // model-catalog match (apply_codex_upstream_model) and the transform's own
            // strip+`context-1m` beta detection. The marker is stripped later, on the
            // final anthropic_body.
            mapped_body =
                super::super::model_mapper::strip_one_m_suffix_for_upstream_from_body(mapped_body);
        }

        // --- Copilot 优化器：分类 + 请求体优化（在格式转换之前执行） ---
        // 执行顺序（与 copilot-api 对齐）：
        //   1. 先在原始 body 上分类（保留 tool_result 语义，避免误判为 user）
        //   2. 再清洗孤立 tool_result（防止上游 API 报错）
        //   3. 再合并 tool_result + text（减少 premium 计费）
        let copilot_optimization = if flags.is_copilot && self.copilot_optimizer_config.enabled {
            let (optimized, optimization) =
                self.optimize_copilot_request(mapped_body, body, headers);
            mapped_body = optimized;
            Some(optimization)
        } else {
            None
        };
        Ok((mapped_body, copilot_optimization))
    }

    /// GitHub Copilot 动态 endpoint 路由：从 CopilotAuthManager 获取缓存的 API endpoint
    /// （支持企业版等非默认 endpoint），只在与当前 base_url 不同时替换。
    pub(super) async fn effective_base_url(
        &self,
        provider: &Provider,
        base_url: String,
        flags: &RouteFlags,
    ) -> String {
        if flags.is_copilot && !flags.is_full_url {
            if let Some(dynamic_endpoint) = self.copilot_api_endpoint(provider).await {
                if dynamic_endpoint != base_url {
                    log::debug!(
                        "[Copilot] 使用动态 API endpoint: {} (原: {})",
                        dynamic_endpoint,
                        base_url
                    );
                    return dynamic_endpoint;
                }
            }
        }
        base_url
    }

    /// 解析 Claude API 格式、改写端点、拼出上游 URL，并转换 / 过滤请求体
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn prepare_request(
        &self,
        app_type: &AppType,
        provider: &Provider,
        endpoint: &str,
        adapter: &dyn ProviderAdapter,
        flags: &RouteFlags,
        base_url: &str,
        mut mapped_body: Value,
    ) -> Result<PreparedRequest, ProxyError> {
        let is_claude = adapter.name() == "Claude";
        let resolved_claude_api_format = if is_claude {
            Some(
                self.resolve_claude_api_format(provider, &mapped_body, flags.is_copilot)
                    .await,
            )
        } else {
            None
        };
        if let Some(api_format) = resolved_claude_api_format.as_deref() {
            super::super::providers::normalize_anthropic_messages_for_provider(
                &mut mapped_body,
                provider,
                api_format,
            );
            self.apply_media_prevention(&mut mapped_body, provider);
        }
        let needs_transform = match resolved_claude_api_format.as_deref() {
            Some(api_format) => {
                super::super::providers::claude_api_format_needs_transform(api_format)
            }
            None => adapter.needs_transform(provider),
        };
        // Codex → Anthropic: Claude Code emulation is off by default and only
        // enabled when the user explicitly turns it on in the UI, so requests can
        // pass a gateway's "Claude Code only" fingerprint check (User-Agent /
        // anthropic-beta / x-app / system prompt first line). Defaulting to off
        // avoids leaking the Claude Code fingerprint and identity prompt to
        // general-purpose gateways.
        let codex_impersonate_claude_code = flags.codex_responses_to_anthropic
            && provider
                .meta
                .as_ref()
                .and_then(|meta| meta.impersonate_claude_code)
                == Some(true);
        let api_format = || {
            resolved_claude_api_format
                .as_deref()
                .unwrap_or_else(|| super::super::providers::get_claude_api_format(provider))
        };
        let (effective_endpoint, passthrough_query) = if flags.codex_responses_to_chat {
            rewrite_codex_responses_endpoint_to_chat(endpoint)
        } else if flags.codex_responses_to_anthropic {
            rewrite_codex_responses_endpoint_to_anthropic(endpoint)
        } else if needs_transform && is_claude {
            rewrite_claude_transform_endpoint(
                endpoint,
                api_format(),
                flags.is_copilot,
                &mapped_body,
            )
        } else {
            (
                endpoint.to_string(),
                split_endpoint_and_query(endpoint)
                    .1
                    .map(ToString::to_string),
            )
        };

        let url = resolve_upstream_url(UpstreamUrlInputs {
            base_url,
            effective_endpoint: &effective_endpoint,
            passthrough_query: passthrough_query.as_deref(),
            is_full_url: flags.is_full_url,
            gemini_native: matches!(resolved_claude_api_format.as_deref(), Some("gemini_native")),
            codex_responses_to_chat: flags.codex_responses_to_chat,
            codex_responses_to_anthropic: flags.codex_responses_to_anthropic,
            build_url: &|base, endpoint| adapter.build_url(base, endpoint),
        });

        // 记录映射后的出站模型名（此时 mapped_body 已完成接管映射 / [1m] 剥离 /
        // Copilot 归一化）。格式转换后若 body 仍带 model 字段会在下方刷新覆盖；
        // gemini_native 等模型在 URL 中的格式则保留此处的转换前真值。
        let mapped_model = non_empty_model(&mapped_body);

        let (body, codex_anthropic_one_m) = self
            .convert_request_body(
                app_type,
                provider,
                adapter,
                flags,
                mapped_body,
                needs_transform,
                needs_transform.then(api_format),
                codex_impersonate_claude_code,
            )
            .await?;
        // 出站 body 定稿后刷新真值（覆盖 Codex chat 上游模型覆写、转换层模型改写）
        let outbound_model = non_empty_model(&body).or(mapped_model);

        Ok(PreparedRequest {
            body,
            effective_endpoint,
            url,
            resolved_claude_api_format,
            needs_transform,
            codex_impersonate_claude_code,
            codex_anthropic_one_m,
            outbound_model,
        })
    }

    /// 转换请求体（如果需要），再过滤私有参数（以 `_` 开头的字段）并应用本地覆写。
    ///
    /// 返回 `(出站请求体, Codex→Anthropic 是否剥离了 [1m])`。
    #[allow(clippy::too_many_arguments)]
    async fn convert_request_body(
        &self,
        app_type: &AppType,
        provider: &Provider,
        adapter: &dyn ProviderAdapter,
        flags: &RouteFlags,
        mapped_body: Value,
        needs_transform: bool,
        claude_api_format: Option<&str>,
        codex_impersonate_claude_code: bool,
    ) -> Result<(Value, bool), ProxyError> {
        let mut codex_anthropic_one_m = false;
        let mut request_body = if flags.codex_responses_to_chat {
            self.build_codex_chat_body(provider, mapped_body).await?
        } else if flags.codex_responses_to_anthropic {
            let (anthropic_body, one_m) = self.build_codex_anthropic_body(
                provider,
                mapped_body,
                codex_impersonate_claude_code,
            )?;
            codex_anthropic_one_m = one_m;
            anthropic_body
        } else if needs_transform {
            match (adapter.name() == "Claude", claude_api_format) {
                (true, Some(api_format)) => {
                    super::super::providers::transform_claude_request_for_api_format(
                        mapped_body,
                        provider,
                        api_format,
                        self.session_client_provided
                            .then_some(self.session_id.as_str()),
                        Some(self.gemini_shadow.as_ref()),
                    )?
                }
                _ => adapter.transform_request(mapped_body, provider)?,
            }
        } else {
            mapped_body
        };

        if matches!(app_type, AppType::Codex | AppType::GrokBuild) {
            self.apply_media_prevention(&mut request_body, provider);
        }

        // 过滤私有参数（以 `_` 开头的字段），防止内部信息泄露到上游
        // 默认使用空白名单，过滤所有 _ 前缀字段
        let mut filtered_body = prepare_upstream_request_body(request_body);
        if !flags.is_copilot {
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
        Ok((filtered_body, codex_anthropic_one_m))
    }

    /// 获取认证头（托管账号从各自的 AuthManager 取真实 token），标记敏感值，
    /// 注入 ChatGPT-Account-Id 与 Copilot 优化器的动态头。
    pub(super) async fn outbound_auth(
        &self,
        adapter: &dyn ProviderAdapter,
        provider: &Provider,
        copilot_optimization: Option<&CopilotOptimization>,
    ) -> Result<OutboundAuth, ProxyError> {
        // Codex OAuth 需要注入的 ChatGPT-Account-Id（在动态 token 获取期间填充）
        let mut codex_oauth_account_id: Option<String> = None;
        let mut should_send_codex_oauth_session_headers = false;

        let mut auth_headers = if let Some(mut auth) = adapter.extract_auth(provider) {
            if auth.strategy == AuthStrategy::GitHubCopilot {
                auth = self.copilot_auth(provider).await?;
            }
            if auth.strategy == AuthStrategy::CodexOAuth {
                let (codex_auth, account_id) = self.codex_oauth_auth(provider).await?;
                auth = codex_auth;
                should_send_codex_oauth_session_headers = true;
                codex_oauth_account_id = account_id;
            }

            adapter.get_auth_headers(&auth)?
        } else {
            Vec::new()
        };
        for (name, value) in auth_headers.iter_mut() {
            if matches!(
                name.as_str(),
                "authorization" | "x-api-key" | "x-goog-api-key" | "api-key"
            ) {
                value.set_sensitive(true);
            }
        }

        // 注入 Codex OAuth 的 ChatGPT-Account-Id header（如果有 account_id）
        if let Some(ref account_id) = codex_oauth_account_id {
            if let Ok(hv) = http::HeaderValue::from_str(account_id) {
                auth_headers.push((http::HeaderName::from_static("chatgpt-account-id"), hv));
            }
        }

        let codex_oauth_session_headers =
            if should_send_codex_oauth_session_headers && self.session_client_provided {
                build_codex_oauth_session_headers(&self.session_id)
            } else {
                Vec::new()
            };

        if let Some(optimization) = copilot_optimization {
            apply_copilot_optimization_headers(
                &mut auth_headers,
                optimization,
                self.copilot_optimizer_config.request_classification,
            );
        }

        Ok(OutboundAuth {
            auth_headers,
            codex_oauth_session_headers,
        })
    }
}

/// 构建有序出站 HeaderMap（内联替换，保持客户端原始顺序），补 content-type，
/// 应用本地 header 覆写，并拒绝把占位凭据发往托管账号上游。
#[allow(clippy::too_many_arguments)]
pub(super) fn assemble_outbound_headers(
    headers: &axum::http::HeaderMap,
    adapter_name: &str,
    provider: &Provider,
    flags: &RouteFlags,
    prepared: &PreparedRequest,
    auth: OutboundAuth,
    force_identity_encoding: bool,
) -> Result<http::HeaderMap, ProxyError> {
    let custom_user_agent = outbound_user_agent(
        provider,
        flags.is_copilot,
        prepared.codex_impersonate_claude_code,
    );

    // 预计算上游 host 值（用于在原位替换 host header）
    let upstream_host = prepared
        .url
        .parse::<http::Uri>()
        .ok()
        .and_then(|u| u.authority().map(|a| a.to_string()));

    let should_send_anthropic_headers = (adapter_name == "Claude"
        && matches!(
            prepared.resolved_claude_api_format.as_deref(),
            Some("anthropic")
        ))
        || flags.additive_anthropic;

    // 预计算 anthropic-beta 值（仅 Claude）；透传路径原样保留客户端的值，
    // 不注入 Claude Code 标记
    let anthropic_beta_value = if flags.additive_passthrough {
        headers
            .get("anthropic-beta")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    } else {
        outbound_anthropic_beta(
            headers,
            should_send_anthropic_headers,
            prepared.codex_impersonate_claude_code,
            prepared.codex_anthropic_one_m,
        )
    };

    let mut ordered_headers = build_outbound_headers(OutboundHeaderInputs {
        headers,
        upstream_host: upstream_host.as_deref(),
        auth_headers: &auth.auth_headers,
        codex_official_auth_passthrough: flags.codex_official_auth_passthrough,
        codex_impersonate_claude_code: prepared.codex_impersonate_claude_code,
        codex_responses_to_anthropic: flags.codex_responses_to_anthropic,
        force_identity_encoding,
        is_copilot: flags.is_copilot,
        copilot_fingerprint_headers: copilot_fingerprint_headers(flags.is_copilot),
        custom_user_agent: custom_user_agent.as_ref(),
        anthropic_beta_value: anthropic_beta_value.as_deref(),
        should_send_anthropic_headers,
        codex_oauth_session_headers: auth.codex_oauth_session_headers,
    });

    // 确保 content-type 存在
    if !ordered_headers.contains_key(http::header::CONTENT_TYPE) {
        ordered_headers.insert(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/json"),
        );
    }

    apply_local_proxy_header_overrides(
        &mut ordered_headers,
        provider
            .meta
            .as_ref()
            .and_then(|meta| meta.local_proxy_request_overrides.as_ref()),
        flags.is_copilot,
    );

    reject_proxy_placeholder_for_managed_account_upstream(&prepared.url, &ordered_headers)?;
    Ok(ordered_headers)
}
