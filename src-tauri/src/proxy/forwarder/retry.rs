//! `forward_with_retry_inner` 的各步（REF-12：自主循环拆出，代码原样搬移）
//!
//! 主循环对每个供应商：[`RequestForwarder::admit_provider`]（尝试上限、消费上限、
//! 熔断器许可）→ `forward` → 成功则 `commit_success`，失败则
//! [`RequestForwarder::handle_attempt_error`]（media 降级 / thinking 签名 / budget
//! 整流器的同供应商重试，否则按错误分类决定故障转移或直接返回）。

use super::helpers::*;
use super::*;

/// 每个供应商独立的整流器重试标记，避免标记跨供应商短路故障转移——首家整流后被
/// 5xx/timeout 击落时，下家仍能用整流后的请求体走整流流程。
#[derive(Default)]
pub(super) struct RectifierRetries {
    signature: bool,
    budget: bool,
    media: bool,
}

/// 发起请求前的准入判定
pub(super) enum Admission {
    /// 发起请求；`used_half_open_permit` 表示占用了 HalfOpen 探测名额
    Proceed { used_half_open_permit: bool },
    /// 跳过该供应商（熔断器拒绝，或消费上限 failover 策略：附原因）
    Skip(Option<String>),
    /// 消费上限 block 策略：直接拒绝请求
    Reject(Box<ForwardError>),
}

/// 故障转移过程中的累计状态
pub(super) struct FailoverState<'a> {
    pub last_error: &'a mut Option<ProxyError>,
    pub last_provider: &'a mut Option<Provider>,
    pub attempted_providers: usize,
    pub total_providers: usize,
}

impl RequestForwarder {
    /// 消费上限（FEAT-01）与熔断器放行许可。
    ///
    /// 单 Provider 场景下跳过熔断器检查，避免熔断器阻塞所有请求；HalfOpen 会占用探测名额。
    pub(super) async fn admit_provider(
        &self,
        provider: &Provider,
        app_type_str: &str,
        bypass_circuit_breaker: bool,
    ) -> Admission {
        // 消费上限（FEAT-01）：failover 策略跳过该供应商，block 策略直接拒绝
        match self.router.budget_decision(provider, app_type_str) {
            super::super::provider_router::BudgetDecision::Allow => {}
            super::super::provider_router::BudgetDecision::Skip(reason) => {
                log::info!("[{app_type_str}] {reason}，跳过该供应商");
                return Admission::Skip(Some(reason));
            }
            super::super::provider_router::BudgetDecision::Block(reason) => {
                log::warn!("[{app_type_str}] {reason}，拒绝请求");
                return Admission::Reject(Box::new(ForwardError {
                    error: ProxyError::BudgetExceeded(reason),
                    provider: Some(provider.clone()),
                }));
            }
        }

        let (allowed, used_half_open_permit) = if bypass_circuit_breaker {
            (true, false)
        } else {
            let permit = self
                .router
                .allow_provider_request(&provider.id, app_type_str)
                .await;
            (permit.allowed, permit.used_half_open_permit)
        };
        if allowed {
            Admission::Proceed {
                used_half_open_permit,
            }
        } else {
            Admission::Skip(None)
        }
    }

    /// 更新状态中的当前 Provider 信息（per-attempt 维度的标识）。
    ///
    /// total_requests / last_request_at / active_connections 已由
    /// forward_with_retry wrapper 在客户端请求维度统一处理，这里只刷
    /// 新「正在尝试哪个 provider」的展示字段。
    pub(super) async fn mark_attempting(&self, provider: &Provider) {
        let mut status = self.status.write().await;
        status.current_provider = Some(provider.name.clone());
        status.current_provider_id = Some(provider.id.clone());
    }

    /// HalfOpen 许可守卫：forward 期间若客户端断开导致 future 被丢弃，归还探测许可（PRX-01）
    pub(super) async fn half_open_permit_guard(
        &self,
        provider: &Provider,
        app_type_str: &str,
        used_half_open_permit: bool,
    ) -> Option<super::super::circuit_breaker::HalfOpenPermitGuard> {
        if !used_half_open_permit {
            return None;
        }
        Some(
            self.router
                .circuit_breaker_for(&provider.id, app_type_str)
                .await
                .permit_guard(),
        )
    }

    /// 记一次失败请求（客户端维度）并刷新成功率
    pub(super) async fn record_request_failure(&self, last_error: String) {
        let mut status = self.status.write().await;
        status.failed_requests += 1;
        status.last_error = Some(last_error);
        if status.total_requests > 0 {
            status.success_rate =
                (status.success_requests as f32 / status.total_requests as f32) * 100.0;
        }
    }

    /// 一次尝试失败后的处理：先尝试整流器在同一供应商上重试，否则按错误分类
    /// 决定换下一家（`FailOver`）还是把错误返回给客户端（`Finished`）。
    pub(super) async fn handle_attempt_error(
        &self,
        attempt: &AttemptCtx<'_>,
        provider_body: &mut Value,
        e: ProxyError,
        retried: &mut RectifierRetries,
        state: FailoverState<'_>,
    ) -> RetryOutcome {
        let FailoverState {
            last_error,
            last_provider,
            attempted_providers,
            total_providers,
        } = state;
        // 检测是否需要触发整流器（仅 Claude/ClaudeAuth 供应商）
        let provider_type =
            ProviderType::from_app_type_and_config(attempt.app_type, attempt.provider);
        let is_anthropic_provider = matches!(
            provider_type,
            ProviderType::Claude | ProviderType::ClaudeAuth
        );

        if let Some(outcome) = self
            .try_media_retry(
                attempt,
                provider_body,
                &e,
                retried,
                last_error,
                last_provider,
            )
            .await
        {
            return outcome;
        }

        let (e, signature_rectifier_non_retryable_client_error) = if is_anthropic_provider {
            match self
                .try_signature_rectifier(
                    attempt,
                    provider_body,
                    e,
                    retried,
                    last_error,
                    last_provider,
                )
                .await
            {
                SignatureStep::Done(outcome) => return outcome,
                SignatureStep::NotApplied(e) => (e, true),
                SignatureStep::NotTriggered(e) => (e, false),
            }
        } else {
            (e, false)
        };

        // 检测是否需要触发 budget 整流器（仅 Claude/ClaudeAuth 供应商）
        let e = if is_anthropic_provider {
            match self
                .try_budget_rectifier(
                    attempt,
                    provider_body,
                    e,
                    retried,
                    last_error,
                    last_provider,
                )
                .await
            {
                Ok(outcome) => return outcome,
                Err(e) => e,
            }
        } else {
            e
        };

        if signature_rectifier_non_retryable_client_error {
            return self.finish_client_error(attempt, e).await;
        }

        self.fail_over_or_return(
            attempt,
            e,
            FailoverState {
                last_error,
                last_provider,
                attempted_providers,
                total_providers,
            },
        )
        .await
    }

    /// 上游拒绝图片 / 文档输入时，把媒体块换成占位符后在同一供应商重试一次
    async fn try_media_retry(
        &self,
        attempt: &AttemptCtx<'_>,
        provider_body: &Value,
        e: &ProxyError,
        retried: &mut RectifierRetries,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> Option<RetryOutcome> {
        if !self.media_retry_should_trigger(attempt.adapter.name(), retried.media, provider_body, e)
        {
            return None;
        }
        let mut media_body = provider_body.clone();
        let replaced_images =
            super::super::media_sanitizer::replace_image_blocks_with_marker(&mut media_body);
        if replaced_images == 0 {
            return None;
        }
        retried.media = true;
        let model = media_body
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("");
        log::info!(
            "[{}] [Media] Upstream rejected media input; retrying provider={} model={} with {replaced_images} image/document block(s) replaced by placeholders",
            attempt.app_type_str,
            attempt.provider.id,
            model,
        );
        Some(
            self.retry_same_provider(
                attempt,
                &media_body,
                RetryLabels {
                    succeeded: "[Media] Unsupported-image retry succeeded",
                    failed: "[Media] Unsupported-image retry still failed",
                    kind: "media 降级",
                },
                last_error,
                last_provider,
            )
            .await,
        )
    }

    /// thinking 签名整流器：整流请求体后在同一供应商重试（不计入熔断器）
    async fn try_signature_rectifier(
        &self,
        attempt: &AttemptCtx<'_>,
        provider_body: &mut Value,
        e: ProxyError,
        retried: &mut RectifierRetries,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> SignatureStep {
        let app_type_str = attempt.app_type_str;
        let error_message = extract_error_message(&e);
        if !should_rectify_thinking_signature(error_message.as_deref(), &self.rectifier_config) {
            return SignatureStep::NotTriggered(e);
        }
        // 已经重试过：直接返回错误（不可重试客户端错误）
        if retried.signature {
            log::warn!("[{app_type_str}] [RECT-005] 整流器已触发过，不再重试");
            // 释放 HalfOpen permit（不记录熔断器，这是客户端兼容性问题）
            return SignatureStep::Done(self.finish_client_error(attempt, e).await);
        }

        // 首次触发：整流请求体
        let rectified = rectify_anthropic_request(provider_body);

        // 整流未生效：继续尝试 budget 整流路径，避免误判后短路
        if !rectified.applied {
            log::warn!(
                "[{app_type_str}] [RECT-006] thinking 签名整流器触发但无可整流内容，继续检查 budget；若 budget 也未命中则按客户端错误返回"
            );
            return SignatureStep::NotApplied(e);
        }
        log::info!(
            "[{}] [RECT-001] thinking 签名整流器触发, 移除 {} thinking blocks, {} redacted_thinking blocks, {} signature fields",
            app_type_str,
            rectified.removed_thinking_blocks,
            rectified.removed_redacted_thinking_blocks,
            rectified.removed_signature_fields
        );

        // 标记已重试（当前逻辑下重试后必定 return，保留标记以备将来扩展）
        retried.signature = true;

        // 使用同一供应商重试（不计入熔断器）
        SignatureStep::Done(
            self.retry_same_provider(
                attempt,
                provider_body,
                RetryLabels {
                    succeeded: "[RECT-002] 整流重试成功",
                    failed: "[RECT-003] 整流重试仍失败",
                    kind: "整流",
                },
                last_error,
                last_provider,
            )
            .await,
        )
    }

    /// thinking budget 整流器：整流后在同一供应商重试（不计入熔断器）。
    /// 未触发时把错误原样交回（`Err`）。
    async fn try_budget_rectifier(
        &self,
        attempt: &AttemptCtx<'_>,
        provider_body: &mut Value,
        e: ProxyError,
        retried: &mut RectifierRetries,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> Result<RetryOutcome, ProxyError> {
        let app_type_str = attempt.app_type_str;
        let error_message = extract_error_message(&e);
        if !should_rectify_thinking_budget(error_message.as_deref(), &self.rectifier_config) {
            return Err(e);
        }
        {
            // 已经重试过：直接返回错误（不可重试客户端错误）
            if retried.budget {
                log::warn!("[{app_type_str}] [RECT-013] budget 整流器已触发过，不再重试");
                return Ok(self.finish_client_error(attempt, e).await);
            }

            let budget_rectified = rectify_thinking_budget(provider_body);
            if !budget_rectified.applied {
                log::warn!(
                    "[{app_type_str}] [RECT-014] budget 整流器触发但无可整流内容，不做无意义重试"
                );
                return Ok(self.finish_client_error(attempt, e).await);
            }

            log::info!(
                "[{}] [RECT-010] thinking budget 整流器触发, before={:?}, after={:?}",
                app_type_str,
                budget_rectified.before,
                budget_rectified.after
            );

            retried.budget = true;

            // 使用同一供应商重试（不计入熔断器）
            Ok(self
                .retry_same_provider(
                    attempt,
                    provider_body,
                    RetryLabels {
                        succeeded: "[RECT-011] budget 整流重试成功",
                        failed: "[RECT-012] budget 整流重试仍失败",
                        kind: "budget 整流",
                    },
                    last_error,
                    last_provider,
                )
                .await)
        }
    }

    async fn finish_client_error(&self, attempt: &AttemptCtx<'_>, e: ProxyError) -> RetryOutcome {
        RetryOutcome::Finished(Box::new(Err(self
            .reject_client_error(
                attempt.provider,
                attempt.app_type_str,
                attempt.used_half_open_permit,
                e,
            )
            .await)))
    }

    /// 先分类错误，决定是否计入 provider 健康度——NonRetryable / ClientAbort 是客户端层
    /// 错误，无论换哪家 provider 都会被拒绝，不应污染熔断器和数据库健康度
    /// （与 release_permit_neutral 同语义）。
    async fn fail_over_or_return(
        &self,
        attempt: &AttemptCtx<'_>,
        e: ProxyError,
        state: FailoverState<'_>,
    ) -> RetryOutcome {
        let provider = attempt.provider;
        let app_type_str = attempt.app_type_str;
        let used_half_open_permit = attempt.used_half_open_permit;
        match self.categorize_proxy_error(&e, provider) {
            ErrorCategory::Retryable => {
                // 429 是限流而不是供应商故障：换下一家重试，但不计入熔断器失败，
                // 否则一次限流突发就会让该供应商被熔断 60 秒（PRX-04）
                if is_rate_limited(&e) {
                    if let Some(cooldown) = retry_after_cooldown(&e) {
                        log::info!(
                            "[{app_type_str}] provider={} rate limited; cooling down for {:.1}s",
                            provider.id,
                            cooldown.as_secs_f64()
                        );
                        self.router
                            .set_rate_limit_cooldown(&provider.id, app_type_str, cooldown);
                    }
                    self.router
                        .release_permit_neutral(&provider.id, app_type_str, used_half_open_permit)
                        .await;
                } else {
                    // 可重试：真正的 provider 故障 → 记录失败并更新熔断器/DB 健康度
                    let _ = self
                        .router
                        .record_result(
                            &provider.id,
                            app_type_str,
                            used_half_open_permit,
                            false,
                            Some(e.to_string()),
                        )
                        .await;
                }

                {
                    let mut status = self.status.write().await;
                    status.last_error = Some(format!("Provider {} 失败: {}", provider.name, e));
                }

                let (log_code, log_message) = build_retryable_failure_log(
                    &provider.name,
                    state.attempted_providers,
                    state.total_providers,
                    &e,
                );
                log::warn!("[{app_type_str}] [{log_code}] {log_message}");

                *state.last_error = Some(e);
                *state.last_provider = Some(provider.clone());
                // 继续尝试下一个供应商
                RetryOutcome::FailOver
            }
            ErrorCategory::NonRetryable | ErrorCategory::ClientAbort => {
                // 不可重试：客户端层错误或客户端断连 → 不污染健康度，仅释放 HalfOpen permit
                self.finish_client_error(attempt, e).await
            }
        }
    }

    /// 循环结束仍未成功：全部被跳过 / 熔断，或全部失败
    pub(super) async fn finish_without_success(
        &self,
        app_type_str: &str,
        budget_skipped: Option<String>,
        attempted_providers: usize,
        total_providers: usize,
        last_error: Option<ProxyError>,
        last_provider: Option<Provider>,
    ) -> ForwardError {
        if attempted_providers == 0 {
            if let Some(reason) = budget_skipped {
                return ForwardError {
                    error: ProxyError::BudgetExceeded(reason),
                    provider: None,
                };
            }
            // providers 列表非空，但全部被熔断器拒绝（典型：HalfOpen 探测名额被占用）
            self.record_request_failure("所有供应商暂时不可用（熔断器限制）".to_string())
                .await;
            return ForwardError {
                error: ProxyError::NoAvailableProvider,
                provider: None,
            };
        }

        // 所有供应商都失败了
        self.record_request_failure("所有供应商都失败".to_string())
            .await;

        if let Some((log_code, log_message)) =
            build_terminal_failure_log(attempted_providers, total_providers, last_error.as_ref())
        {
            log::warn!("[{app_type_str}] [{log_code}] {log_message}");
        }

        ForwardError {
            error: last_error.unwrap_or(ProxyError::MaxRetriesExceeded),
            provider: last_provider,
        }
    }
}

/// thinking 签名整流器的结果
enum SignatureStep {
    /// 已有结果（重试结果，或已整流过而直接返回的客户端错误）
    Done(RetryOutcome),
    /// 触发但无可整流内容：继续检查 budget，未命中则按客户端错误返回
    NotApplied(ProxyError),
    /// 未触发
    NotTriggered(ProxyError),
}
