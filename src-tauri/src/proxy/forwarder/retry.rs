//! Provider loop: circuit-breaker permits, failover, rectifier retries and success bookkeeping.

use super::*;
use std::borrow::Cow;

impl RequestForwarder {
    /// 成功收到上游响应后的熔断器记录。
    ///
    /// SSE 流式响应在此时还远未成功：把结果推迟到流真正结束（见 `stream_health`），
    /// 中途的 error 事件、传输错误和截断都会计为失败。HalfOpen 探测名额随流一起移交，
    /// 直到流结束才归还。非流式响应保持原逻辑立即记录成功。
    pub(super) async fn finish_success_response(
        &self,
        response: ProxyResponse,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: bool,
        permit_guard: &mut crate::proxy::circuit_breaker::HalfOpenPermitGuard,
    ) -> ProxyResponse {
        if response.is_sse() {
            let guard = std::mem::replace(
                permit_guard,
                crate::proxy::circuit_breaker::HalfOpenPermitGuard::none(),
            );
            let reporter = crate::proxy::stream_health::StreamOutcomeReporter::new(
                self.router.clone(),
                provider_id.to_string(),
                app_type.to_string(),
                used_half_open_permit,
                guard,
            );
            return crate::proxy::stream_health::monitor_response(response, reporter);
        }
        self.record_success_result(provider_id, app_type, used_half_open_permit)
            .await;
        response
    }

    /// Bookkeeping after an attempt succeeded: remember which provider serves
    /// this app, count the success, and — when failover picked a different
    /// provider than the one current at request start — switch to it.
    pub(super) async fn on_attempt_success(&self, provider: &Provider, app_type_str: &str) {
        // CCS-1108: write the shared maps only when something changed.
        let unchanged = self
            .current_providers
            .read()
            .await
            .get(app_type_str)
            .is_some_and(|(id, name)| *id == provider.id && *name == provider.name);
        if !unchanged {
            self.current_providers.write().await.insert(
                app_type_str.to_string(),
                (provider.id.clone(), provider.name.clone()),
            );
        }

        let live = self.live().await;
        let failover = self.current_provider_id_at_start.as_str() != provider.id.as_str();
        live.request_succeeded(failover);
        if live.take_error() {
            self.status.write().await.last_error = None;
        }
        if failover {
            crate::proxy::metrics::global().failover();
            // 异步触发供应商切换，更新 UI/托盘，并把“当前供应商”同步为实际使用的 provider
            let fm = self.failover_manager.clone();
            let ah = self.app_handle.clone();
            let pid = provider.id.clone();
            let pname = provider.name.clone();
            let at = app_type_str.to_string();
            tokio::spawn(async move {
                let _ = fm.try_switch(ah.as_ref(), &at, &pid, &pname).await;
            });
        }
    }

    pub(super) async fn record_success_result(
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
    pub(super) async fn handle_rectifier_retry_failure(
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
            let _ = self
                .router
                .record_result_with_reason(
                    &provider.id,
                    app_type_str,
                    used_half_open_permit,
                    false,
                    Some(retry_err.to_string()),
                    crate::proxy::circuit_breaker::OpenReason::from_error(&retry_err),
                )
                .await;
            {
                let mut status = self.status.write().await;
                status.last_error = Some(format!(
                    "Provider {} {rectifier_label}重试失败: {}",
                    provider.name, retry_err
                ));
                status.live.error_recorded();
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
        status.live.error_recorded();
        recompute_success_rate(&mut status);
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
        let live = self.live().await;
        let guard = ActiveConnectionGuard::acquire(live.clone());
        live.request_started();
        let result = self
            .forward_with_retry_inner(
                app_type, method, endpoint, body, headers, extensions, providers,
            )
            .await;
        // 把 guard 注入到 Ok 结果，让它随响应一起流转到 response_processor，
        // 在流式 body 的 future 内才真正 drop。
        // Err 路径：guard 在函数 scope 内随返回值落地时自动 drop。
        // CCS-705: the answering attempt's limit slot travels with the guard.
        let limit_permit = self.take_limit();
        result.map(|mut fr| {
            let mut guard = guard;
            guard.limit_permit = limit_permit;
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
    pub(super) async fn forward_with_retry_inner(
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

        // 故障转移关闭时（只使用当前 Provider）跳过熔断器检查。
        // 注意：不能用 `providers.len() == 1` 判断——开启故障转移时 select_providers
        // 已过滤掉熔断的 Provider，剩下的唯一一家（可能处于 HalfOpen）仍需受熔断器约束。
        let bypass_circuit_breaker = !self.router.is_failover_enabled(app_type_str).await;

        // CCS-706: same-provider retries re-run one provider; the whole loop
        // stays within the request's timeout budget.
        let started = std::time::Instant::now();
        let mut index = 0usize;
        let mut same_retries = 0u32;
        let mut retrying = false;

        // CCS-705: per-provider concurrency / RPM / TPM limits.
        let snapshot = self.router.snapshot().await.ok();
        let app_policy = snapshot.as_ref().map(|s| s.policy.app(app_type_str));
        let mut raw_estimate: Option<u64> = None;
        let mut limit_blocked: Option<(String, Option<std::time::Duration>)> = None;

        // 依次尝试每个供应商
        while index < providers.len() {
            let provider = &providers[index];
            index += 1;
            let is_retry = std::mem::take(&mut retrying);
            if !is_retry {
                same_retries = 0;
            }
            // 整流器重试标记：每个 provider 独立持有，避免标记跨 provider 短路故障转移
            // —— 首家 provider 整流后被 5xx/timeout 击落时，下家仍能用整流后的请求体走整流流程
            let mut rectifier_retried = false;
            let mut budget_rectifier_retried = false;
            let mut media_rectifier_retried = false;

            // 上限检查：尊重用户在 AppProxyConfig.max_retries 上配置的「重试次数」。
            // 放在熔断器 allow 检查之前，避免在已经超限时还占用 HalfOpen 探测名额。
            if !is_retry && attempted_providers >= self.max_attempts {
                log::warn!(
                    "[{app_type_str}] 已达最大尝试次数上限 ({}/{}), 停止故障转移",
                    attempted_providers,
                    self.max_attempts
                );
                break;
            }

            // CCS-705: take a slot of the provider's limits first: wait in
            // its queue (bounded) or fail over. The previous attempt's slot is
            // released before waiting.
            self.hold_limit(None);
            if let Some(limits) = app_policy
                .as_ref()
                .and_then(|p| p.provider_limits.get(&provider.id))
                .filter(|l| !l.is_empty())
            {
                let estimate = if limits.tpm.is_some() {
                    *raw_estimate.get_or_insert_with(|| {
                        self.token_estimate.unwrap_or_else(|| {
                            crate::proxy::routing::limits::estimate_request_tokens(&body)
                        })
                    })
                } else {
                    1
                };
                let key = crate::proxy::kinds::BreakerKey::new(app_type_str, &provider.id);
                match self
                    .router
                    .limits()
                    .acquire_with_priority(
                        &key,
                        limits,
                        estimate,
                        crate::proxy::trace::current(),
                        self.route.priority,
                    )
                    .await
                {
                    Ok((permit, waited)) => {
                        if !waited.is_zero() {
                            self.note_attempt(format!(
                                "{} queued {}ms for its limits",
                                provider.name,
                                waited.as_millis()
                            ));
                        }
                        self.hold_limit(Some(permit));
                    }
                    Err(blocked) => {
                        let outcome = match limits.when_exhausted {
                            crate::proxy::routing::limits::LimitAction::Failover => {
                                "fail over".to_string()
                            }
                            crate::proxy::routing::limits::LimitAction::Queue => {
                                format!("gave up after {}ms in queue", blocked.waited.as_millis())
                            }
                        };
                        self.note_attempt(format!(
                            "{} at {} limit ({}): {outcome}",
                            provider.name,
                            blocked.kind.as_str(),
                            blocked.detail
                        ));
                        log::info!(
                            "[{app_type_str}] [Limits] {} {}: {outcome}",
                            provider.name,
                            blocked.detail
                        );
                        let wait = blocked
                            .retry_in
                            .or(limit_blocked.as_ref().and_then(|(_, w)| *w));
                        limit_blocked = Some((
                            format!("{} is at its {} limit", provider.name, blocked.detail),
                            wait,
                        ));
                        continue;
                    }
                }
            }

            // 发起请求前先获取熔断器放行许可（HalfOpen 会占用探测名额）
            // 单 Provider 场景下跳过此检查，避免熔断器阻塞所有请求
            let (allowed, used_half_open_permit, permit_id) = if bypass_circuit_breaker {
                (true, false, None)
            } else {
                let permit = self
                    .router
                    .allow_provider_request(&provider.id, app_type_str)
                    .await;
                (
                    permit.allowed,
                    permit.used_half_open_permit,
                    permit.permit_id,
                )
            };

            if !allowed {
                continue;
            }

            // 客户端断开导致本 future 被 drop 时，守卫会归还 HalfOpen 探测名额；
            // 正常路径下 record_* 已归还，守卫 drop 为空操作。
            let mut permit_guard = match permit_id {
                Some(id) => crate::proxy::circuit_breaker::HalfOpenPermitGuard::new(
                    self.router.breaker_for(&provider.id, app_type_str).await,
                    id,
                ),
                None => crate::proxy::circuit_breaker::HalfOpenPermitGuard::none(),
            };

            // PRE-SEND 优化器：每个 provider 独立决定是否优化
            // CCS-513: clone-on-write — the body is copied only when an optimizer
            // or rectifier actually mutates it for this provider, so Bedrock-only
            // fields never leak to the next provider and plain attempts copy nothing.
            let mut provider_body: Cow<'_, Value> =
                if self.optimizer_config.enabled && is_bedrock_provider(provider) {
                    let mut b = body.clone();
                    if self.optimizer_config.thinking_optimizer {
                        crate::proxy::thinking_optimizer::optimize(&mut b, &self.optimizer_config);
                    }
                    if self.optimizer_config.cache_injection {
                        crate::proxy::cache_injector::inject(&mut b, &self.optimizer_config);
                    }
                    Cow::Owned(b)
                } else {
                    Cow::Borrowed(&body)
                };

            if !is_retry {
                attempted_providers += 1;
            }
            crate::proxy::metrics::global().attempt();

            // 更新状态中的当前 Provider 信息（per-attempt 维度的标识）
            //
            // total_requests / last_request_at / active_connections 已由
            // forward_with_retry wrapper 在客户端请求维度统一处理，这里只刷
            // 新「正在尝试哪个 provider」的展示字段。
            // CCS-513: written only when the attempted provider changes.
            set_current_provider_if_changed(&self.status, provider).await;

            // 转发请求（每个 Provider 只尝试一次，重试由客户端控制）
            match self
                .forward(
                    app_type,
                    &method,
                    provider,
                    endpoint,
                    &provider_body,
                    &headers,
                    &extensions,
                    adapter.as_ref(),
                    matches!(provider_body, Cow::Borrowed(_)),
                )
                .await
            {
                Ok((response, claude_api_format, outbound_model)) => {
                    // 成功：普通闭合熔断状态异步记录，避免阻塞流式首包返回；
                    // HalfOpen 探测仍同步等待，保证 permit 与熔断状态及时释放。
                    let response = self
                        .finish_success_response(
                            response,
                            &provider.id,
                            app_type_str,
                            used_half_open_permit,
                            &mut permit_guard,
                        )
                        .await;

                    self.on_attempt_success(provider, app_type_str).await;

                    return Ok(ForwardResult {
                        response,
                        provider: provider.clone(),
                        claude_api_format,
                        outbound_model,
                        connection_guard: None,
                    });
                }
                Err(e) => {
                    // 检测是否需要触发整流器（仅 Claude/ClaudeAuth 供应商）
                    let provider_type = ProviderType::from_app_type_and_config(app_type, provider);
                    let is_anthropic_provider = matches!(
                        provider_type,
                        ProviderType::Claude | ProviderType::ClaudeAuth
                    );
                    let mut signature_rectifier_non_retryable_client_error = false;

                    if self.media_retry_should_trigger(
                        adapter.name(),
                        media_rectifier_retried,
                        &provider_body,
                        &e,
                    ) {
                        let mut media_body = provider_body.as_ref().clone();
                        let replaced_images =
                            crate::proxy::media_sanitizer::replace_image_blocks_with_marker(
                                &mut media_body,
                            );

                        if replaced_images > 0 {
                            let _ = std::mem::replace(&mut media_rectifier_retried, true);
                            let model = media_body
                                .get("model")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            log::info!(
                                "[{app_type_str}] [Media] Upstream rejected image input; retrying provider={} model={} with {replaced_images} image block(s) replaced by {}",
                                provider.id,
                                model,
                                crate::proxy::media_sanitizer::UNSUPPORTED_IMAGE_MARKER
                            );

                            match self
                                .forward(
                                    app_type,
                                    &method,
                                    provider,
                                    endpoint,
                                    &media_body,
                                    &headers,
                                    &extensions,
                                    adapter.as_ref(),
                                    false,
                                )
                                .await
                            {
                                Ok((response, claude_api_format, outbound_model)) => {
                                    log::info!(
                                        "[{app_type_str}] [Media] Unsupported-image retry succeeded"
                                    );
                                    let response = self
                                        .finish_success_response(
                                            response,
                                            &provider.id,
                                            app_type_str,
                                            used_half_open_permit,
                                            &mut permit_guard,
                                        )
                                        .await;

                                    self.on_attempt_success(provider, app_type_str).await;

                                    return Ok(ForwardResult {
                                        response,
                                        provider: provider.clone(),
                                        claude_api_format,
                                        outbound_model,
                                        connection_guard: None,
                                    });
                                }
                                Err(retry_err) => {
                                    log::warn!(
                                        "[{app_type_str}] [Media] Unsupported-image retry still failed: {retry_err}"
                                    );
                                    if let Some(err) = self
                                        .handle_rectifier_retry_failure(
                                            retry_err,
                                            provider,
                                            app_type_str,
                                            used_half_open_permit,
                                            "media 降级",
                                            &mut last_error,
                                            &mut last_provider,
                                        )
                                        .await
                                    {
                                        return Err(err);
                                    }
                                    continue;
                                }
                            }
                        }
                    }

                    if is_anthropic_provider {
                        let error_message = extract_error_message(&e);
                        if should_rectify_thinking_signature(
                            error_message.as_deref(),
                            &self.rectifier_config,
                        ) {
                            // 已经重试过：直接返回错误（不可重试客户端错误）
                            if rectifier_retried {
                                log::warn!("[{app_type_str}] [RECT-005] 整流器已触发过，不再重试");
                                // 释放 HalfOpen permit（不记录熔断器，这是客户端兼容性问题）
                                self.router
                                    .release_permit_neutral(
                                        &provider.id,
                                        app_type_str,
                                        used_half_open_permit,
                                    )
                                    .await;
                                let mut status = self.status.write().await;
                                status.failed_requests += 1;
                                status.last_error = Some(e.to_string());
                                status.live.error_recorded();
                                recompute_success_rate(&mut status);
                                return Err(ForwardError {
                                    error: e,
                                    provider: Some(provider.clone()),
                                });
                            }

                            // 首次触发：整流请求体
                            let rectified = rectify_anthropic_request(provider_body.to_mut());

                            // 整流未生效：继续尝试 budget 整流路径，避免误判后短路
                            if !rectified.applied {
                                log::warn!(
                                    "[{app_type_str}] [RECT-006] thinking 签名整流器触发但无可整流内容，继续检查 budget；若 budget 也未命中则按客户端错误返回"
                                );
                                signature_rectifier_non_retryable_client_error = true;
                            } else {
                                log::info!(
                                    "[{}] [RECT-001] thinking 签名整流器触发, 移除 {} thinking blocks, {} redacted_thinking blocks, {} signature fields",
                                    app_type_str,
                                    rectified.removed_thinking_blocks,
                                    rectified.removed_redacted_thinking_blocks,
                                    rectified.removed_signature_fields
                                );

                                // 标记已重试（当前逻辑下重试后必定 return，保留标记以备将来扩展）
                                let _ = std::mem::replace(&mut rectifier_retried, true);

                                // 使用同一供应商重试（不计入熔断器）
                                match self
                                    .forward(
                                        app_type,
                                        &method,
                                        provider,
                                        endpoint,
                                        &provider_body,
                                        &headers,
                                        &extensions,
                                        adapter.as_ref(),
                                        false,
                                    )
                                    .await
                                {
                                    Ok((response, claude_api_format, outbound_model)) => {
                                        log::info!("[{app_type_str}] [RECT-002] 整流重试成功");
                                        let response = self
                                            .finish_success_response(
                                                response,
                                                &provider.id,
                                                app_type_str,
                                                used_half_open_permit,
                                                &mut permit_guard,
                                            )
                                            .await;

                                        self.on_attempt_success(provider, app_type_str).await;

                                        return Ok(ForwardResult {
                                            response,
                                            provider: provider.clone(),
                                            claude_api_format,
                                            outbound_model,
                                            connection_guard: None,
                                        });
                                    }
                                    Err(retry_err) => {
                                        log::warn!(
                                            "[{app_type_str}] [RECT-003] 整流重试仍失败: {retry_err}"
                                        );
                                        if let Some(err) = self
                                            .handle_rectifier_retry_failure(
                                                retry_err,
                                                provider,
                                                app_type_str,
                                                used_half_open_permit,
                                                "整流",
                                                &mut last_error,
                                                &mut last_provider,
                                            )
                                            .await
                                        {
                                            return Err(err);
                                        }
                                        continue;
                                    }
                                }
                            }
                        }
                    }

                    // 检测是否需要触发 budget 整流器（仅 Claude/ClaudeAuth 供应商）
                    if is_anthropic_provider {
                        let error_message = extract_error_message(&e);
                        if should_rectify_thinking_budget(
                            error_message.as_deref(),
                            &self.rectifier_config,
                        ) {
                            // 已经重试过：直接返回错误（不可重试客户端错误）
                            if budget_rectifier_retried {
                                log::warn!(
                                    "[{app_type_str}] [RECT-013] budget 整流器已触发过，不再重试"
                                );
                                self.router
                                    .release_permit_neutral(
                                        &provider.id,
                                        app_type_str,
                                        used_half_open_permit,
                                    )
                                    .await;
                                let mut status = self.status.write().await;
                                status.failed_requests += 1;
                                status.last_error = Some(e.to_string());
                                status.live.error_recorded();
                                recompute_success_rate(&mut status);
                                return Err(ForwardError {
                                    error: e,
                                    provider: Some(provider.clone()),
                                });
                            }

                            let budget_rectified = rectify_thinking_budget(provider_body.to_mut());
                            if !budget_rectified.applied {
                                log::warn!(
                                    "[{app_type_str}] [RECT-014] budget 整流器触发但无可整流内容，不做无意义重试"
                                );
                                self.router
                                    .release_permit_neutral(
                                        &provider.id,
                                        app_type_str,
                                        used_half_open_permit,
                                    )
                                    .await;
                                let mut status = self.status.write().await;
                                status.failed_requests += 1;
                                status.last_error = Some(e.to_string());
                                status.live.error_recorded();
                                recompute_success_rate(&mut status);
                                return Err(ForwardError {
                                    error: e,
                                    provider: Some(provider.clone()),
                                });
                            }

                            log::info!(
                                "[{}] [RECT-010] thinking budget 整流器触发, before={:?}, after={:?}",
                                app_type_str,
                                budget_rectified.before,
                                budget_rectified.after
                            );

                            let _ = std::mem::replace(&mut budget_rectifier_retried, true);

                            // 使用同一供应商重试（不计入熔断器）
                            match self
                                .forward(
                                    app_type,
                                    &method,
                                    provider,
                                    endpoint,
                                    &provider_body,
                                    &headers,
                                    &extensions,
                                    adapter.as_ref(),
                                    false,
                                )
                                .await
                            {
                                Ok((response, claude_api_format, outbound_model)) => {
                                    log::info!("[{app_type_str}] [RECT-011] budget 整流重试成功");
                                    let response = self
                                        .finish_success_response(
                                            response,
                                            &provider.id,
                                            app_type_str,
                                            used_half_open_permit,
                                            &mut permit_guard,
                                        )
                                        .await;

                                    self.on_attempt_success(provider, app_type_str).await;

                                    return Ok(ForwardResult {
                                        response,
                                        provider: provider.clone(),
                                        claude_api_format,
                                        outbound_model,
                                        connection_guard: None,
                                    });
                                }
                                Err(retry_err) => {
                                    log::warn!(
                                        "[{app_type_str}] [RECT-012] budget 整流重试仍失败: {retry_err}"
                                    );
                                    if let Some(err) = self
                                        .handle_rectifier_retry_failure(
                                            retry_err,
                                            provider,
                                            app_type_str,
                                            used_half_open_permit,
                                            "budget 整流",
                                            &mut last_error,
                                            &mut last_provider,
                                        )
                                        .await
                                    {
                                        return Err(err);
                                    }
                                    continue;
                                }
                            }
                        }
                    }

                    if signature_rectifier_non_retryable_client_error {
                        self.router
                            .release_permit_neutral(
                                &provider.id,
                                app_type_str,
                                used_half_open_permit,
                            )
                            .await;
                        let mut status = self.status.write().await;
                        status.failed_requests += 1;
                        status.last_error = Some(e.to_string());
                        status.live.error_recorded();
                        recompute_success_rate(&mut status);
                        return Err(ForwardError {
                            error: e,
                            provider: Some(provider.clone()),
                        });
                    }

                    // 先分类错误，决定是否计入 provider 健康度
                    // —— NonRetryable / ClientAbort 是客户端层错误，无论换哪家 provider 都会被拒绝，
                    //    不应污染熔断器和数据库健康度（与 release_permit_neutral 同语义）。
                    // CCS-706: the app's retry policy decides first.
                    match self.retry.decide(
                        &e,
                        same_retries,
                        started.elapsed(),
                        self.timeouts.total_non_stream,
                        crate::proxy::routing::retry_policy::jitter_unit(),
                    ) {
                        crate::proxy::routing::retry_policy::RetryDecision::RetrySame(delay)
                            if !used_half_open_permit =>
                        {
                            same_retries += 1;
                            self.note_attempt(format!(
                                "{} failed: {} (retry {}/{} in {}ms)",
                                provider.name,
                                attempt_error_label(&e),
                                same_retries,
                                self.retry.same_provider_retries,
                                delay.as_millis()
                            ));
                            log::info!(
                                "[{app_type_str}] [Retry] {} 第 {same_retries} 次同供应商重试，等待 {}ms: {e}",
                                provider.name,
                                delay.as_millis()
                            );
                            drop(permit_guard);
                            tokio::time::sleep(delay).await;
                            index -= 1;
                            retrying = true;
                            continue;
                        }
                        crate::proxy::routing::retry_policy::RetryDecision::OutOfTime => {
                            self.note_attempt(format!(
                                "{}: same-provider retry skipped (timeout budget)",
                                provider.name
                            ));
                        }
                        crate::proxy::routing::retry_policy::RetryDecision::Stop => {
                            self.note_attempt(format!(
                                "{} failed: {} (never retry: no failover)",
                                provider.name,
                                attempt_error_label(&e)
                            ));
                            self.router
                                .release_permit_neutral(
                                    &provider.id,
                                    app_type_str,
                                    used_half_open_permit,
                                )
                                .await;
                            let mut status = self.status.write().await;
                            status.failed_requests += 1;
                            status.last_error = Some(e.to_string());
                            status.live.error_recorded();
                            recompute_success_rate(&mut status);
                            return Err(ForwardError {
                                error: e,
                                provider: Some(provider.clone()),
                            });
                        }
                        _ => {}
                    }

                    let category = self.categorize_proxy_error(&e, provider);

                    match category {
                        ErrorCategory::Retryable
                            if matches!(e, ProxyError::UpstreamError { status: 429, .. }) =>
                        {
                            // CCS-704: rate limited — the provider is cooling
                            // down (set in `forward`), the breaker is untouched.
                            self.router
                                .release_permit_neutral(
                                    &provider.id,
                                    app_type_str,
                                    used_half_open_permit,
                                )
                                .await;
                            self.note_attempt(format!(
                                "{} rate limited (429), cooling down",
                                provider.name
                            ));
                            {
                                let mut status = self.status.write().await;
                                status.last_error =
                                    Some(format!("Provider {} 限流: {}", provider.name, e));
                            }
                            last_error = Some(e);
                            last_provider = Some(provider.clone());
                            continue;
                        }
                        ErrorCategory::Retryable => {
                            self.note_attempt(format!(
                                "{} failed: {}",
                                provider.name,
                                attempt_error_label(&e)
                            ));
                            // 可重试：真正的 provider 故障 → 记录失败并更新熔断器/DB 健康度
                            let _ = self
                                .router
                                .record_result_with_reason(
                                    &provider.id,
                                    app_type_str,
                                    used_half_open_permit,
                                    false,
                                    Some(e.to_string()),
                                    crate::proxy::circuit_breaker::OpenReason::from_error(&e),
                                )
                                .await;

                            {
                                let mut status = self.status.write().await;
                                status.last_error =
                                    Some(format!("Provider {} 失败: {}", provider.name, e));
                            }

                            let (log_code, log_message) = build_retryable_failure_log(
                                &provider.name,
                                attempted_providers,
                                providers.len(),
                                &e,
                            );
                            log::warn!("[{app_type_str}] [{log_code}] {log_message}");

                            last_error = Some(e);
                            last_provider = Some(provider.clone());
                            // 继续尝试下一个供应商
                            continue;
                        }
                        ErrorCategory::NonRetryable | ErrorCategory::ClientAbort => {
                            // 不可重试：客户端层错误或客户端断连 → 不污染健康度，仅释放 HalfOpen permit
                            self.router
                                .release_permit_neutral(
                                    &provider.id,
                                    app_type_str,
                                    used_half_open_permit,
                                )
                                .await;
                            {
                                let mut status = self.status.write().await;
                                status.failed_requests += 1;
                                status.last_error = Some(e.to_string());
                                status.live.error_recorded();
                                recompute_success_rate(&mut status);
                            }
                            return Err(ForwardError {
                                error: e,
                                provider: Some(provider.clone()),
                            });
                        }
                    }
                }
            }
        }

        if attempted_providers == 0 {
            // CCS-705: every provider was at its limits: a local 429.
            if let Some((message, wait)) = limit_blocked {
                {
                    let mut status = self.status.write().await;
                    status.failed_requests += 1;
                    status.last_error = Some(message.clone());
                    status.live.error_recorded();
                    recompute_success_rate(&mut status);
                }
                return Err(ForwardError {
                    error: ProxyError::RouteUnavailable {
                        status: 429,
                        message: format!("Provider limits reached: {message}"),
                        retry_after_secs: Some(wait.map_or(1, |w| w.as_secs().max(1))),
                        budget_scope: None,
                    },
                    provider: None,
                });
            }
            // providers 列表非空，但全部被熔断器拒绝（典型：HalfOpen 探测名额被占用）
            {
                let mut status = self.status.write().await;
                status.failed_requests += 1;
                status.last_error = Some("所有供应商暂时不可用（熔断器限制）".to_string());
                status.live.error_recorded();
                recompute_success_rate(&mut status);
            }
            return Err(ForwardError {
                error: ProxyError::NoAvailableProvider,
                provider: None,
            });
        }

        // 所有供应商都失败了
        {
            let mut status = self.status.write().await;
            status.failed_requests += 1;
            status.last_error = Some("所有供应商都失败".to_string());
            status.live.error_recorded();
            recompute_success_rate(&mut status);
        }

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
}

/// Sets the status' "provider being attempted" fields, taking the global
/// status write lock only when they change (CCS-513). Returns whether it wrote.
pub(super) async fn set_current_provider_if_changed(
    status: &RwLock<ProxyStatus>,
    provider: &Provider,
) -> bool {
    {
        let current = status.read().await;
        if current.current_provider_id.as_deref() == Some(provider.id.as_str())
            && current.current_provider.as_deref() == Some(provider.name.as_str())
        {
            return false;
        }
    }
    let mut status = status.write().await;
    status.current_provider = Some(provider.name.clone());
    status.current_provider_id = Some(provider.id.clone());
    true
}
