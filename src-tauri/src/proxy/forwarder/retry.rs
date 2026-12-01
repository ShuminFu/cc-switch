//! Failover / retry loop across providers (forward_with_retry_inner).

#[allow(unused_imports)]
use super::*;

impl RequestForwarder {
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
    pub(crate) async fn forward_with_retry_inner(
        &self,
        app_type: &AppType,
        method: http::Method,
        endpoint: &str,
        body: &Value,
        headers: axum::http::HeaderMap,
        extensions: Extensions,
        providers: Vec<Provider>,
    ) -> Result<ForwardResult, ForwardError> {
        // 获取适配器
        let adapter = get_adapter(app_type);
        let app_type_str = self.accounting_app(app_type);

        if providers.is_empty() {
            return Err(ForwardError {
                error: ProxyError::NoAvailableProvider,
                provider: None,
            });
        }

        let mut last_error = None;
        let mut last_provider = None;
        let mut attempted_providers = 0usize;

        // 单 Provider 场景下跳过熔断器检查（故障转移关闭时）
        let bypass_circuit_breaker = providers.len() == 1;

        // PX-08: providers skipped because they were at their concurrency
        // limit, and the total time spent waiting for a slot.
        let mut saturated_skips = 0usize;
        // RT-04: after a context overflow, the window it did not fit into;
        // providers known to be no larger are skipped.
        let mut overflow_floor: Option<u64> = None;
        let request_model = body.get("model").and_then(Value::as_str).unwrap_or("");
        let mut total_queue_wait = std::time::Duration::ZERO;
        let queue_wait_ms =
            |waited: std::time::Duration| (!waited.is_zero()).then_some(waited.as_millis() as u64);

        // 依次尝试每个供应商
        for (index, provider) in providers.iter().enumerate() {
            // 整流器重试标记：每个 provider 独立持有，避免标记跨 provider 短路故障转移
            // —— 首家 provider 整流后被 5xx/timeout 击落时，下家仍能用整流后的请求体走整流流程
            let mut rectifier_retried = false;
            let mut budget_rectifier_retried = false;
            let mut media_rectifier_retried = false;

            // PX-14: the opt-in emergency provider ignores breakers and the
            // attempt cap; it is the chain's last resort.
            let is_emergency =
                self.policy.emergency_provider_id.as_deref() == Some(provider.id.as_str());

            if let Some(floor) = overflow_floor {
                if crate::proxy::route_plan::provider_context_window(provider, request_model)
                    .is_some_and(|window| window <= floor)
                {
                    continue;
                }
            }

            // 上限检查：尊重用户在 AppProxyConfig.max_retries 上配置的「重试次数」。
            // 放在熔断器 allow 检查之前，避免在已经超限时还占用 HalfOpen 探测名额。
            if attempted_providers >= self.max_attempts && !is_emergency {
                if self.policy.emergency_provider_id.is_some() {
                    continue;
                }
                log::warn!(
                    "[{app_type_str}] 已达最大尝试次数上限 ({}/{}), 停止故障转移",
                    attempted_providers,
                    self.max_attempts
                );
                break;
            }

            // PX-08: per-provider concurrency limit. Earlier candidates spill
            // over immediately; the last one waits (bounded) for a slot.
            let mut slot_permit = None;
            let slot_wait = if index + 1 == providers.len() {
                std::time::Duration::from_millis(self.policy.queue_timeout_ms)
            } else {
                std::time::Duration::ZERO
            };
            match self
                .router
                .acquire_slot(
                    &provider.id,
                    app_type_str,
                    self.policy.concurrency_limit(&provider.id),
                    slot_wait,
                )
                .await
            {
                crate::proxy::provider_router::SlotResult::Unlimited => {}
                crate::proxy::provider_router::SlotResult::Acquired { permit, waited } => {
                    total_queue_wait += waited;
                    slot_permit = Some(permit);
                }
                crate::proxy::provider_router::SlotResult::Saturated { waited } => {
                    total_queue_wait += waited;
                    saturated_skips += 1;
                    log::info!(
                        "[{app_type_str}] [PX-08] Provider {} 并发已满，转下一家",
                        provider.name
                    );
                    continue;
                }
            }

            // 发起请求前先获取熔断器放行许可（HalfOpen 会占用探测名额）
            // 单 Provider 场景下跳过此检查，避免熔断器阻塞所有请求
            let (allowed, used_half_open_permit) = if bypass_circuit_breaker || is_emergency {
                (true, false)
            } else {
                let permit = self
                    .router
                    .allow_provider_request(&provider.id, app_type_str)
                    .await;
                (permit.allowed, permit.used_half_open_permit)
            };

            if !allowed {
                continue;
            }

            // PRE-SEND 优化器：每个 provider 独立决定是否优化
            // clone body 以避免 Bedrock 优化字段泄漏到非 Bedrock provider（failover 场景）
            // PRX-11: borrow the request body and only copy it when this
            // provider actually rewrites it (optimizer / rectifier retries).
            let mut provider_body: std::borrow::Cow<'_, Value> =
                if self.optimizer_config.enabled && is_bedrock_provider(provider) {
                    let mut b = body.clone();
                    if self.optimizer_config.thinking_optimizer {
                        crate::proxy::thinking_optimizer::optimize(&mut b, &self.optimizer_config);
                    }
                    if self.optimizer_config.cache_injection {
                        crate::proxy::cache_injector::inject(&mut b, &self.optimizer_config);
                    }
                    std::borrow::Cow::Owned(b)
                } else {
                    std::borrow::Cow::Borrowed(body)
                };

            // PX-02: the routing rule may rewrite the model for its target.
            if let Some(model) = self.routing_model_rewrite(provider) {
                let mut b = provider_body.into_owned();
                if let Some(obj) = b.as_object_mut() {
                    obj.insert("model".to_string(), Value::String(model.to_string()));
                }
                provider_body = std::borrow::Cow::Owned(b);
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

            // 转发请求；可按策略对同一 Provider 的瞬时错误重试（FEAT-13）
            let attempt_started = std::time::Instant::now();
            let mut same_provider_retry = 0u32;
            let attempt_result = loop {
                let result = self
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
                match &result {
                    // A rate-limit response with a reset time parks the
                    // provider instead (PX-01): retrying it now is pointless.
                    Err(e)
                        if same_provider_retry < self.per_provider_retries
                            && Self::is_transient_error(e)
                            && !self.peek_rate_limit_hint() =>
                    {
                        same_provider_retry += 1;
                        let delay = self.retry_delay(same_provider_retry);
                        log::info!(
                            "[{app_type_str}] Provider {} 瞬时错误，{}ms 后重试 ({}/{}): {e}",
                            provider.name,
                            delay.as_millis(),
                            same_provider_retry,
                            self.per_provider_retries
                        );
                        tokio::time::sleep(delay).await;
                    }
                    _ => break result,
                }
            };
            match attempt_result {
                Ok((response, claude_api_format, outbound_model)) => {
                    // 成功：普通闭合熔断状态异步记录，避免阻塞流式首包返回；
                    // HalfOpen 探测仍同步等待，保证 permit 与熔断状态及时释放。
                    self.record_success_result(&provider.id, app_type_str, used_half_open_permit)
                        .await;

                    // 更新当前应用类型使用的 provider
                    {
                        let mut current_providers = self.current_providers.write().await;
                        current_providers.insert(
                            app_type_str.to_string(),
                            (provider.id.clone(), provider.name.clone()),
                        );
                    }

                    // 更新成功统计
                    {
                        let mut status = self.status.write().await;
                        status.success_requests += 1;
                        status.last_error = None;
                        let should_switch = self.should_switch_to(provider);
                        if should_switch {
                            status.failover_count += 1;

                            // 异步触发供应商切换，更新 UI/托盘，并把“当前供应商”同步为实际使用的 provider
                            let fm = self.failover_manager.clone();
                            let ah = self.app_handle.clone();
                            let pid = provider.id.clone();
                            let pname = provider.name.clone();
                            let at = app_type_str.to_string();

                            tokio::spawn(async move {
                                if let Err(e) = fm.try_switch(ah.as_ref(), &at, &pid, &pname).await
                                {
                                    log::warn!("[Failover] 切换到 {pid} 失败: {e}");
                                }
                            });
                        }
                        // 重新计算成功率
                        if status.total_requests > 0 {
                            status.success_rate = (status.success_requests as f32
                                / status.total_requests as f32)
                                * 100.0;
                        }
                    }

                    self.note_success(provider, app_type_str, attempt_started.elapsed());
                    return Ok(ForwardResult {
                        response,
                        provider: provider.clone(),
                        claude_api_format,
                        outbound_model,
                        connection_guard: None,
                        concurrency_permit: slot_permit.take(),
                        queue_wait_ms: queue_wait_ms(total_queue_wait),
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
                                )
                                .await
                            {
                                Ok((response, claude_api_format, outbound_model)) => {
                                    log::info!(
                                        "[{app_type_str}] [Media] Unsupported-image retry succeeded"
                                    );
                                    self.record_success_result(
                                        &provider.id,
                                        app_type_str,
                                        used_half_open_permit,
                                    )
                                    .await;

                                    {
                                        let mut current_providers =
                                            self.current_providers.write().await;
                                        current_providers.insert(
                                            app_type_str.to_string(),
                                            (provider.id.clone(), provider.name.clone()),
                                        );
                                    }

                                    {
                                        let mut status = self.status.write().await;
                                        status.success_requests += 1;
                                        status.last_error = None;
                                        let should_switch = self.should_switch_to(provider);
                                        if should_switch {
                                            status.failover_count += 1;
                                            let fm = self.failover_manager.clone();
                                            let ah = self.app_handle.clone();
                                            let pid = provider.id.clone();
                                            let pname = provider.name.clone();
                                            let at = app_type_str.to_string();

                                            tokio::spawn(async move {
                                                if let Err(e) = fm
                                                    .try_switch(ah.as_ref(), &at, &pid, &pname)
                                                    .await
                                                {
                                                    log::warn!("[Failover] 切换到 {pid} 失败: {e}");
                                                }
                                            });
                                        }
                                        if status.total_requests > 0 {
                                            status.success_rate = (status.success_requests as f32
                                                / status.total_requests as f32)
                                                * 100.0;
                                        }
                                    }

                                    self.note_success(
                                        provider,
                                        app_type_str,
                                        attempt_started.elapsed(),
                                    );
                                    return Ok(ForwardResult {
                                        response,
                                        provider: provider.clone(),
                                        claude_api_format,
                                        outbound_model,
                                        connection_guard: None,
                                        concurrency_permit: slot_permit.take(),
                                        queue_wait_ms: queue_wait_ms(total_queue_wait),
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
                                if status.total_requests > 0 {
                                    status.success_rate = (status.success_requests as f32
                                        / status.total_requests as f32)
                                        * 100.0;
                                }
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
                                    )
                                    .await
                                {
                                    Ok((response, claude_api_format, outbound_model)) => {
                                        log::info!("[{app_type_str}] [RECT-002] 整流重试成功");
                                        self.record_success_result(
                                            &provider.id,
                                            app_type_str,
                                            used_half_open_permit,
                                        )
                                        .await;

                                        // 更新当前应用类型使用的 provider
                                        {
                                            let mut current_providers =
                                                self.current_providers.write().await;
                                            current_providers.insert(
                                                app_type_str.to_string(),
                                                (provider.id.clone(), provider.name.clone()),
                                            );
                                        }

                                        // 更新成功统计
                                        {
                                            let mut status = self.status.write().await;
                                            status.success_requests += 1;
                                            status.last_error = None;
                                            let should_switch = self.should_switch_to(provider);
                                            if should_switch {
                                                status.failover_count += 1;

                                                // 异步触发供应商切换，更新 UI/托盘
                                                let fm = self.failover_manager.clone();
                                                let ah = self.app_handle.clone();
                                                let pid = provider.id.clone();
                                                let pname = provider.name.clone();
                                                let at = app_type_str.to_string();

                                                tokio::spawn(async move {
                                                    if let Err(e) = fm
                                                        .try_switch(ah.as_ref(), &at, &pid, &pname)
                                                        .await
                                                    {
                                                        log::warn!(
                                                            "[Failover] 切换到 {pid} 失败: {e}"
                                                        );
                                                    }
                                                });
                                            }
                                            if status.total_requests > 0 {
                                                status.success_rate = (status.success_requests
                                                    as f32
                                                    / status.total_requests as f32)
                                                    * 100.0;
                                            }
                                        }

                                        self.note_success(
                                            provider,
                                            app_type_str,
                                            attempt_started.elapsed(),
                                        );
                                        return Ok(ForwardResult {
                                            response,
                                            provider: provider.clone(),
                                            claude_api_format,
                                            outbound_model,
                                            connection_guard: None,
                                            concurrency_permit: slot_permit.take(),
                                            queue_wait_ms: queue_wait_ms(total_queue_wait),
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
                                if status.total_requests > 0 {
                                    status.success_rate = (status.success_requests as f32
                                        / status.total_requests as f32)
                                        * 100.0;
                                }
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
                                if status.total_requests > 0 {
                                    status.success_rate = (status.success_requests as f32
                                        / status.total_requests as f32)
                                        * 100.0;
                                }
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
                                )
                                .await
                            {
                                Ok((response, claude_api_format, outbound_model)) => {
                                    log::info!("[{app_type_str}] [RECT-011] budget 整流重试成功");
                                    self.record_success_result(
                                        &provider.id,
                                        app_type_str,
                                        used_half_open_permit,
                                    )
                                    .await;

                                    {
                                        let mut current_providers =
                                            self.current_providers.write().await;
                                        current_providers.insert(
                                            app_type_str.to_string(),
                                            (provider.id.clone(), provider.name.clone()),
                                        );
                                    }

                                    {
                                        let mut status = self.status.write().await;
                                        status.success_requests += 1;
                                        status.last_error = None;
                                        let should_switch = self.should_switch_to(provider);
                                        if should_switch {
                                            status.failover_count += 1;
                                            let fm = self.failover_manager.clone();
                                            let ah = self.app_handle.clone();
                                            let pid = provider.id.clone();
                                            let pname = provider.name.clone();
                                            let at = app_type_str.to_string();
                                            tokio::spawn(async move {
                                                if let Err(e) = fm
                                                    .try_switch(ah.as_ref(), &at, &pid, &pname)
                                                    .await
                                                {
                                                    log::warn!("[Failover] 切换到 {pid} 失败: {e}");
                                                }
                                            });
                                        }
                                        if status.total_requests > 0 {
                                            status.success_rate = (status.success_requests as f32
                                                / status.total_requests as f32)
                                                * 100.0;
                                        }
                                    }

                                    self.note_success(
                                        provider,
                                        app_type_str,
                                        attempt_started.elapsed(),
                                    );
                                    return Ok(ForwardResult {
                                        response,
                                        provider: provider.clone(),
                                        claude_api_format,
                                        outbound_model,
                                        connection_guard: None,
                                        concurrency_permit: slot_permit.take(),
                                        queue_wait_ms: queue_wait_ms(total_queue_wait),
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
                        if status.total_requests > 0 {
                            status.success_rate = (status.success_requests as f32
                                / status.total_requests as f32)
                                * 100.0;
                        }
                        return Err(ForwardError {
                            error: e,
                            provider: Some(provider.clone()),
                        });
                    }

                    // 先分类错误，决定是否计入 provider 健康度
                    // —— NonRetryable / ClientAbort 是客户端层错误，无论换哪家 provider 都会被拒绝，
                    //    不应污染熔断器和数据库健康度（与 release_permit_neutral 同语义）。
                    // RT-04: a context overflow is not the provider's fault.
                    // Retry on the next provider with a larger (or unknown)
                    // window without touching the breaker.
                    if crate::proxy::context_overflow::is_context_overflow(&e) {
                        let window = crate::proxy::route_plan::provider_context_window(
                            provider,
                            request_model,
                        );
                        let floor = window.unwrap_or(0);
                        let larger_next = providers[index + 1..].iter().any(|p| {
                            crate::proxy::route_plan::provider_context_window(p, request_model)
                                .is_none_or(|w| w > floor)
                        });
                        if larger_next {
                            self.router
                                .release_permit_neutral(
                                    &provider.id,
                                    app_type_str,
                                    used_half_open_permit,
                                )
                                .await;
                            let note = match window {
                                Some(w) => format!(
                                    "{}: context_overflow (window {w}), retried on a larger window",
                                    provider.name
                                ),
                                None => format!(
                                    "{}: context_overflow, retried on the next provider",
                                    provider.name
                                ),
                            };
                            log::info!("[{app_type_str}] [RT-04] {note}");
                            if let Some(meta) = &self.meta {
                                meta.add_routing_note(note);
                            }
                            overflow_floor = Some(floor);
                            last_error = Some(e);
                            last_provider = Some(provider.clone());
                            continue;
                        }
                    }

                    let category = self.categorize_proxy_error(&e, provider);

                    match category {
                        ErrorCategory::Retryable => {
                            // PX-01: a 429/503 that says when to come back parks
                            // the provider instead of counting a breaker failure.
                            let park = match &e {
                                ProxyError::UpstreamError { status, .. }
                                    if crate::proxy::rate_limit::is_rate_limit_status(*status) =>
                                {
                                    self.take_rate_limit_hint()
                                }
                                _ => None,
                            };
                            if let Some(park) = park {
                                self.router
                                    .park_provider(&provider.id, app_type_str, park)
                                    .await;
                                self.router
                                    .release_permit_neutral(
                                        &provider.id,
                                        app_type_str,
                                        used_half_open_permit,
                                    )
                                    .await;
                                {
                                    let mut status = self.status.write().await;
                                    status.last_error = Some(format!(
                                        "Provider {} rate limited for {}s",
                                        provider.name,
                                        park.as_secs()
                                    ));
                                }
                                last_error = Some(e);
                                last_provider = Some(provider.clone());
                                continue;
                            }

                            // 可重试：真正的 provider 故障 → 记录失败并更新熔断器/DB 健康度
                            if let Err(err) = self
                                .router
                                .record_result(
                                    &provider.id,
                                    app_type_str,
                                    used_half_open_permit,
                                    false,
                                    Some(e.to_string()),
                                )
                                .await
                            {
                                log::warn!("[{app_type_str}] 记录 Provider 失败结果失败: provider_id={}, error={err}", provider.id);
                            }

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
                        ErrorCategory::NonRetryable => {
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
                                if status.total_requests > 0 {
                                    status.success_rate = (status.success_requests as f32
                                        / status.total_requests as f32)
                                        * 100.0;
                                }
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
            // providers 列表非空，但全部被熔断器拒绝（典型：HalfOpen 探测名额被占用）
            {
                let mut status = self.status.write().await;
                status.failed_requests += 1;
                status.last_error = Some("所有供应商暂时不可用（熔断器限制）".to_string());
                if status.total_requests > 0 {
                    status.success_rate =
                        (status.success_requests as f32 / status.total_requests as f32) * 100.0;
                }
            }
            if saturated_skips > 0 {
                // PX-08: every candidate was at its concurrency limit. A 429
                // makes clients back off and retry on their own.
                return Err(ForwardError {
                    error: concurrency_exhausted_error(total_queue_wait),
                    provider: None,
                });
            }
            // PX-14: name the providers and the next probe time.
            let summary = self.router.unavailable_summary(app_type_str).await;
            return Err(ForwardError {
                error: ProxyError::AllProvidersCircuitOpen {
                    providers: if summary.providers.is_empty() {
                        providers.iter().map(|p| p.name.clone()).collect()
                    } else {
                        summary.providers
                    },
                    retry_after_secs: summary.retry_after_secs,
                    protocol: crate::proxy::error::ErrorProtocol::from_app(app_type.as_str()),
                },
                provider: None,
            });
        }

        // 所有供应商都失败了
        {
            let mut status = self.status.write().await;
            status.failed_requests += 1;
            status.last_error = Some("所有供应商都失败".to_string());
            if status.total_requests > 0 {
                status.success_rate =
                    (status.success_requests as f32 / status.total_requests as f32) * 100.0;
            }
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

/// Error returned when every candidate provider is at its concurrency limit
/// (PX-08). Shaped like an upstream 429 so clients back off and retry.
fn concurrency_exhausted_error(waited: std::time::Duration) -> ProxyError {
    let message = format!(
        "CC Switch: every provider is at its concurrency limit (waited {} ms); retry shortly.",
        waited.as_millis()
    );
    ProxyError::UpstreamError {
        status: 429,
        body: Some(
            serde_json::json!({
                "type": "error",
                "error": { "type": "rate_limit_error", "message": message },
            })
            .to_string(),
        ),
    }
}
