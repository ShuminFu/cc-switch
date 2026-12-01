//! Per-attempt outcome handling for `forward_with_retry_inner` (REF-03):
//! success bookkeeping, running the same-provider [`Rectifier`] retry
//! policies (see `rectifiers.rs`) and failover classification.

use super::rectifiers::{Rectifier, Rewrite, RECTIFIERS};
use super::*;

/// Everything that identifies one attempt against one provider.
pub(super) struct AttemptCtx<'a> {
    pub(super) app_type: &'a AppType,
    pub(super) app_type_str: &'a str,
    pub(super) method: &'a http::Method,
    pub(super) provider: &'a Provider,
    pub(super) endpoint: &'a str,
    pub(super) headers: &'a axum::http::HeaderMap,
    pub(super) extensions: &'a Extensions,
    pub(super) adapter: &'a dyn ProviderAdapter,
    /// FIX-28: HalfOpen probe slot held by this attempt (freed on drop).
    pub(super) permit: std::sync::Mutex<Option<HalfOpenPermit>>,
}

/// Rectifier retry markers. Held per provider so a marker never short-circuits
/// failover: when the first provider is knocked out by a 5xx/timeout after
/// rectification, the next one can still run the rectifier flow.
#[derive(Default)]
pub(super) struct RectifierFlags {
    pub(super) signature: bool,
    pub(super) budget: bool,
    pub(super) media: bool,
    /// The signature rectifier fired but had nothing to rewrite; unless the
    /// budget rectifier handles the error it is returned as a client error.
    pub(super) signature_non_retryable_client_error: bool,
}

/// What a retry policy decided.
pub(super) enum RetryStep {
    /// The policy does not apply; continue with the next one.
    NotApplied,
    /// Return this result to the client.
    Return(Box<Result<ForwardResult, ForwardError>>),
    /// Failure recorded; fail over to the next provider.
    FailOver,
    /// Non-retryable client error: release the permit neutrally and return
    /// the original error.
    RejectClientError,
}

type AttemptOk = (ProxyResponse, Option<String>, Option<String>);

fn refresh_success_rate(status: &mut ProxyStatus) {
    if status.total_requests > 0 {
        status.success_rate =
            (status.success_requests as f32 / status.total_requests as f32) * 100.0;
    }
}

impl AttemptCtx<'_> {
    /// Take the HalfOpen permit to hand it to the breaker (at most once).
    pub(super) fn take_permit(&self) -> Option<HalfOpenPermit> {
        self.permit
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

impl RequestForwarder {
    pub(super) async fn forward_attempt(
        &self,
        ctx: &AttemptCtx<'_>,
        body: &Value,
    ) -> Result<AttemptOk, ProxyError> {
        self.forward(
            ctx.app_type,
            ctx.method,
            ctx.provider,
            ctx.endpoint,
            body,
            ctx.headers,
            ctx.extensions,
            ctx.adapter,
        )
        .await
    }

    /// Success: record the circuit-breaker result, remember the provider in use,
    /// update stats and (when it differs from the provider at request start)
    /// trigger the async provider switch for UI/tray.
    pub(super) async fn finish_success(
        &self,
        ctx: &AttemptCtx<'_>,
        (response, claude_api_format, outbound_model): AttemptOk,
    ) -> ForwardResult {
        let provider = ctx.provider;
        let app_type_str = ctx.app_type_str;
        // FIX-29: a streamed response is only a success once the stream ends
        // cleanly; its verdict (and HalfOpen permit) travel with the response.
        let stream_health = if response.is_sse() {
            Some(StreamHealthReporter {
                router: self.router.clone(),
                provider_id: provider.id.clone(),
                app_type: app_type_str.to_string(),
                permit: ctx.take_permit(),
            })
        } else {
            // 普通闭合熔断状态异步记录；HalfOpen 探测仍同步等待，保证 permit 与
            // 熔断状态及时释放。
            self.record_success_result(&provider.id, app_type_str, ctx.take_permit())
                .await;
            None
        };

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
            let should_switch = self.current_provider_id_at_start.as_str() != provider.id.as_str();
            if should_switch {
                status.failover_count += 1;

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
            refresh_success_rate(&mut status);
        }

        ForwardResult {
            response,
            provider: provider.clone(),
            claude_api_format,
            outbound_model,
            connection_guard: None,
            stream_health,
        }
    }

    /// Count a failed client request and remember `last_error`.
    pub(super) async fn record_failed_request(&self, last_error: String) {
        let mut status = self.status.write().await;
        status.failed_requests += 1;
        status.last_error = Some(last_error);
        refresh_success_rate(&mut status);
    }

    /// Client-side error no provider can fix: release the HalfOpen permit
    /// without touching provider health, count the failure, return the error.
    pub(super) async fn reject_client_error(
        &self,
        ctx: &AttemptCtx<'_>,
        error: ProxyError,
    ) -> ForwardError {
        self.router.release_permit_neutral(ctx.take_permit());
        self.record_failed_request(error.to_string()).await;
        ForwardError {
            error,
            provider: Some(ctx.provider.clone()),
        }
    }

    /// 整流（thinking signature / budget / media）重试失败后的统一收尾。
    ///
    /// Provider 错误（本家上游/网络确实出问题）→ 记录熔断器、累积
    /// `last_error`/`last_provider`，返回 `FailOver` 让下一家继续；
    /// 客户端错误（整流后请求仍违法，下一家也修不好）→ 直接返回给客户端。
    async fn handle_rectifier_retry_failure(
        &self,
        ctx: &AttemptCtx<'_>,
        retry_err: ProxyError,
        _rectifier_label: &str,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> RetryStep {
        let is_provider_error = match &retry_err {
            ProxyError::Timeout(_) | ProxyError::ForwardFailed(_) => true,
            ProxyError::UpstreamError { status, .. } => *status >= 500,
            _ => false,
        };

        if is_provider_error {
            let _ = self
                .router
                .record_result(
                    &ctx.provider.id,
                    ctx.app_type_str,
                    ctx.take_permit(),
                    false,
                    Some(retry_err.to_string()),
                )
                .await;
            {
                let mut status = self.status.write().await;
                status.last_error = Some(crate::tr!(
                    "proxy.rectifiedRetryFailed",
                    name = ctx.provider.name,
                    retry_err
                ));
            }
            *last_error = Some(retry_err);
            *last_provider = Some(ctx.provider.clone());
            return RetryStep::FailOver;
        }

        RetryStep::Return(Box::new(Err(self
            .reject_client_error(ctx, retry_err)
            .await)))
    }

    /// Retry the same provider once with a rewritten body (not counted by the
    /// circuit breaker unless the retry itself fails with a provider error).
    #[allow(clippy::too_many_arguments)]
    async fn retry_same_provider(
        &self,
        ctx: &AttemptCtx<'_>,
        body: &Value,
        success_log: &str,
        failure_log: &str,
        rectifier_label: &str,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> RetryStep {
        let app_type_str = ctx.app_type_str;
        match self.forward_attempt(ctx, body).await {
            Ok(ok) => {
                log::info!("[{app_type_str}] {success_log}");
                RetryStep::Return(Box::new(Ok(self.finish_success(ctx, ok).await)))
            }
            Err(retry_err) => {
                log::warn!("[{app_type_str}] {failure_log}: {retry_err}");
                self.handle_rectifier_retry_failure(
                    ctx,
                    retry_err,
                    rectifier_label,
                    last_error,
                    last_provider,
                )
                .await
            }
        }
    }

    /// Run one [`Rectifier`]: when it applies, rewrite the body and retry the
    /// same provider once.
    #[allow(clippy::too_many_arguments)]
    async fn run_rectifier(
        &self,
        rectifier: &dyn Rectifier,
        ctx: &AttemptCtx<'_>,
        provider_body: &mut Value,
        flags: &mut RectifierFlags,
        error: &ProxyError,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> RetryStep {
        if !rectifier.applies(self, ctx, provider_body, error, flags) {
            return RetryStep::NotApplied;
        }
        let mut copy;
        let body: &mut Value = if rectifier.rewrites_in_place() {
            provider_body
        } else {
            copy = provider_body.clone();
            &mut copy
        };
        match rectifier.rewrite(ctx, body, flags) {
            Rewrite::NotApplied => RetryStep::NotApplied,
            Rewrite::RejectClientError => RetryStep::RejectClientError,
            Rewrite::Retry => {
                // 使用同一供应商重试（不计入熔断器）
                let (success_log, failure_log) = rectifier.retry_logs();
                self.retry_same_provider(
                    ctx,
                    body,
                    success_log,
                    failure_log,
                    rectifier.label(),
                    last_error,
                    last_provider,
                )
                .await
            }
        }
    }

    /// Turn a policy's [`RetryStep`] into "keep going with `error`" (`Ok`) or
    /// "leave the attempt" (`Err(Some(result))` returns to the client,
    /// `Err(None)` fails over).
    async fn settle_step(
        &self,
        ctx: &AttemptCtx<'_>,
        step: RetryStep,
        error: ProxyError,
    ) -> Result<ProxyError, Option<Result<ForwardResult, ForwardError>>> {
        match step {
            RetryStep::NotApplied => Ok(error),
            RetryStep::Return(result) => Err(Some(*result)),
            RetryStep::FailOver => Err(None),
            RetryStep::RejectClientError => {
                Err(Some(Err(self.reject_client_error(ctx, error).await)))
            }
        }
    }

    /// Handle a failed attempt: run the rectifier retry policies in order
    /// (media → thinking signature → thinking budget), then classify the error.
    ///
    /// `Some(result)` → return it to the client; `None` → fail over to the
    /// next provider (`last_error` / `last_provider` updated).
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn handle_attempt_error(
        &self,
        ctx: &AttemptCtx<'_>,
        error: ProxyError,
        provider_body: &mut Value,
        attempted_providers: usize,
        total_providers: usize,
        last_error: &mut Option<ProxyError>,
        last_provider: &mut Option<Provider>,
    ) -> Option<Result<ForwardResult, ForwardError>> {
        // 整流器仅对 Claude/ClaudeAuth 供应商触发（media 降级另有 adapter 判定）
        let provider_type = ProviderType::from_app_type_and_config(ctx.app_type, ctx.provider);
        let is_anthropic_provider = matches!(
            provider_type,
            ProviderType::Claude | ProviderType::ClaudeAuth
        );
        let mut flags = RectifierFlags::default();
        let mut error = error;

        for rectifier in RECTIFIERS {
            if rectifier.anthropic_only() && !is_anthropic_provider {
                continue;
            }
            let step = self
                .run_rectifier(
                    rectifier,
                    ctx,
                    provider_body,
                    &mut flags,
                    &error,
                    last_error,
                    last_provider,
                )
                .await;
            error = match self.settle_step(ctx, step, error).await {
                Ok(error) => error,
                Err(exit) => return exit,
            };
        }

        if flags.signature_non_retryable_client_error {
            return Some(Err(self.reject_client_error(ctx, error).await));
        }

        // 先分类错误，决定是否计入 provider 健康度
        // —— NonRetryable 是客户端层错误，无论换哪家 provider 都会被拒绝，
        //    不应污染熔断器和数据库健康度（与 release_permit_neutral 同语义）。
        match self.categorize_proxy_error(&error, ctx.provider) {
            ErrorCategory::Retryable => {
                // 可重试：真正的 provider 故障 → 记录失败并更新熔断器/DB 健康度
                let _ = self
                    .router
                    .record_result(
                        &ctx.provider.id,
                        ctx.app_type_str,
                        ctx.take_permit(),
                        false,
                        Some(error.to_string()),
                    )
                    .await;

                {
                    let mut status = self.status.write().await;
                    status.last_error = Some(crate::tr!(
                        "proxy.providerFailed",
                        name = ctx.provider.name,
                        error
                    ));
                }

                let (log_code, log_message) = build_retryable_failure_log(
                    &ctx.provider.name,
                    attempted_providers,
                    total_providers,
                    &error,
                );
                log::warn!("[{}] [{log_code}] {log_message}", ctx.app_type_str);

                *last_error = Some(error);
                *last_provider = Some(ctx.provider.clone());
                // 继续尝试下一个供应商
                None
            }
            // 不可重试：客户端层错误或客户端断连 → 不污染健康度，仅释放 HalfOpen permit
            ErrorCategory::NonRetryable => Some(Err(self.reject_client_error(ctx, error).await)),
        }
    }
}
