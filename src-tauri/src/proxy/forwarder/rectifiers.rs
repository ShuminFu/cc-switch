//! Same-provider retry policies behind one [`Rectifier`] trait (REF-03).
//!
//! When an upstream rejects a request for a reason CC Switch can repair
//! (image input the model does not accept, an invalid thinking signature, a
//! thinking budget out of range), the request body is rewritten and sent to
//! the same provider once more. Each policy says whether it applies to the
//! error and how it rewrites the body; the retry, circuit-breaker and
//! failover bookkeeping is shared (`RequestForwarder::run_rectifier`).

use super::retry::RectifierFlags;
use super::*;

/// What a rectifier's rewrite decided.
pub(super) enum Rewrite {
    /// The body was rewritten: retry the same provider with it.
    Retry,
    /// Nothing to do; continue with the next rectifier.
    NotApplied,
    /// Retrying cannot help: return the original error as a client error.
    RejectClientError,
}

/// One same-provider retry policy.
pub(super) trait Rectifier: Sync {
    /// Only for Anthropic-protocol providers (Claude / Claude auth)?
    fn anthropic_only(&self) -> bool {
        false
    }
    /// Does this rectifier handle `error` for this request?
    fn applies(
        &self,
        fwd: &RequestForwarder,
        ctx: &AttemptCtx<'_>,
        body: &Value,
        error: &ProxyError,
        flags: &RectifierFlags,
    ) -> bool;
    /// Whether [`Self::rewrite`] edits the provider body itself (kept for the
    /// rest of the attempt) or a copy used only for the retry.
    fn rewrites_in_place(&self) -> bool {
        true
    }
    /// Rewrite the request body (and mark `flags`).
    fn rewrite(
        &self,
        ctx: &AttemptCtx<'_>,
        body: &mut Value,
        flags: &mut RectifierFlags,
    ) -> Rewrite;
    /// Internal label (logs / tests only; not shown in the UI).
    fn label(&self) -> &'static str;
    /// Log lines for a successful / failed retry.
    fn retry_logs(&self) -> (&'static str, &'static str);
}

/// Every rectifier, in the order they are tried.
pub(super) static RECTIFIERS: [&dyn Rectifier; 3] =
    [&MediaRectifier, &SignatureRectifier, &BudgetRectifier];

/// Reactive media fallback: the upstream rejected image input → replace
/// image blocks with a marker and retry the same provider once.
pub(super) struct MediaRectifier;

impl Rectifier for MediaRectifier {
    fn applies(
        &self,
        fwd: &RequestForwarder,
        ctx: &AttemptCtx<'_>,
        body: &Value,
        error: &ProxyError,
        flags: &RectifierFlags,
    ) -> bool {
        fwd.media_retry_should_trigger(ctx.adapter.supports_media_retry(), flags.media, body, error)
    }

    fn rewrites_in_place(&self) -> bool {
        false
    }

    fn rewrite(
        &self,
        ctx: &AttemptCtx<'_>,
        body: &mut Value,
        flags: &mut RectifierFlags,
    ) -> Rewrite {
        let replaced_images = crate::proxy::media_sanitizer::replace_image_blocks_with_marker(body);
        if replaced_images == 0 {
            return Rewrite::NotApplied;
        }
        flags.media = true;
        let model = body.get("model").and_then(Value::as_str).unwrap_or("");
        log::info!(
            "[{}] [Media] Upstream rejected image input; retrying provider={} model={} with {replaced_images} image block(s) replaced by {}",
            ctx.app_type_str,
            ctx.provider.id,
            model,
            crate::proxy::media_sanitizer::UNSUPPORTED_IMAGE_MARKER
        );
        Rewrite::Retry
    }

    fn label(&self) -> &'static str {
        "media 降级" // i18n-allow: internal label
    }

    fn retry_logs(&self) -> (&'static str, &'static str) {
        (
            "[Media] Unsupported-image retry succeeded",
            "[Media] Unsupported-image retry still failed",
        )
    }
}

/// Thinking-signature rectifier: strip thinking blocks / signatures the
/// upstream rejected.
pub(super) struct SignatureRectifier;

impl Rectifier for SignatureRectifier {
    fn anthropic_only(&self) -> bool {
        true
    }

    fn applies(
        &self,
        fwd: &RequestForwarder,
        _ctx: &AttemptCtx<'_>,
        _body: &Value,
        error: &ProxyError,
        _flags: &RectifierFlags,
    ) -> bool {
        let error_message = extract_error_message(error);
        should_rectify_thinking_signature(error_message.as_deref(), &fwd.rectifier_config)
    }

    fn rewrite(
        &self,
        ctx: &AttemptCtx<'_>,
        body: &mut Value,
        flags: &mut RectifierFlags,
    ) -> Rewrite {
        let app_type_str = ctx.app_type_str;
        // 已经重试过：直接返回错误（不可重试客户端错误；不记录熔断器）
        if flags.signature {
            log::warn!("[{app_type_str}] [RECT-005] 整流器已触发过，不再重试");
            return Rewrite::RejectClientError;
        }

        // 首次触发：整流请求体
        let rectified = rectify_anthropic_request(body);

        // 整流未生效：继续尝试 budget 整流路径，避免误判后短路
        if !rectified.applied {
            log::warn!(
                "[{app_type_str}] [RECT-006] thinking 签名整流器触发但无可整流内容，继续检查 budget；若 budget 也未命中则按客户端错误返回"
            );
            flags.signature_non_retryable_client_error = true;
            return Rewrite::NotApplied;
        }
        log::info!(
            "[{}] [RECT-001] thinking 签名整流器触发, 移除 {} thinking blocks, {} redacted_thinking blocks, {} signature fields",
            app_type_str,
            rectified.removed_thinking_blocks,
            rectified.removed_redacted_thinking_blocks,
            rectified.removed_signature_fields
        );
        flags.signature = true;
        Rewrite::Retry
    }

    fn label(&self) -> &'static str {
        "整流" // i18n-allow: internal label
    }

    fn retry_logs(&self) -> (&'static str, &'static str) {
        ("[RECT-002] 整流重试成功", "[RECT-003] 整流重试仍失败") // i18n-allow: log text
    }
}

/// Thinking-budget rectifier: bring `thinking.budget_tokens` back into range.
pub(super) struct BudgetRectifier;

impl Rectifier for BudgetRectifier {
    fn anthropic_only(&self) -> bool {
        true
    }

    fn applies(
        &self,
        fwd: &RequestForwarder,
        _ctx: &AttemptCtx<'_>,
        _body: &Value,
        error: &ProxyError,
        _flags: &RectifierFlags,
    ) -> bool {
        let error_message = extract_error_message(error);
        should_rectify_thinking_budget(error_message.as_deref(), &fwd.rectifier_config)
    }

    fn rewrite(
        &self,
        ctx: &AttemptCtx<'_>,
        body: &mut Value,
        flags: &mut RectifierFlags,
    ) -> Rewrite {
        let app_type_str = ctx.app_type_str;
        // 已经重试过：直接返回错误（不可重试客户端错误）
        if flags.budget {
            log::warn!("[{app_type_str}] [RECT-013] budget 整流器已触发过，不再重试");
            return Rewrite::RejectClientError;
        }

        let budget_rectified = rectify_thinking_budget(body);
        if !budget_rectified.applied {
            log::warn!(
                "[{app_type_str}] [RECT-014] budget 整流器触发但无可整流内容，不做无意义重试"
            );
            return Rewrite::RejectClientError;
        }

        log::info!(
            "[{}] [RECT-010] thinking budget 整流器触发, before={:?}, after={:?}",
            app_type_str,
            budget_rectified.before,
            budget_rectified.after
        );
        flags.budget = true;
        Rewrite::Retry
    }

    fn label(&self) -> &'static str {
        "budget 整流" // i18n-allow: internal label
    }

    fn retry_logs(&self) -> (&'static str, &'static str) {
        (
            "[RECT-011] budget 整流重试成功",   // i18n-allow: log text
            "[RECT-012] budget 整流重试仍失败", // i18n-allow: log text
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectifiers_run_media_then_signature_then_budget() {
        let order: Vec<_> = RECTIFIERS.iter().map(|r| r.label()).collect();
        assert_eq!(order, ["media 降级", "整流", "budget 整流"]);
        let anthropic_only: Vec<_> = RECTIFIERS.iter().map(|r| r.anthropic_only()).collect();
        assert_eq!(anthropic_only, [false, true, true]);
        assert!(!MediaRectifier.rewrites_in_place());
        assert!(SignatureRectifier.rewrites_in_place());
        assert!(BudgetRectifier.rewrites_in_place());
    }
}
