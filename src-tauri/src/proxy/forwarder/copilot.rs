//! GitHub Copilot request optimisation step of `forward()` (REF-03).

use super::*;

impl RequestForwarder {
    /// Classify the request, sanitize/merge tool results, strip thinking blocks,
    /// downgrade warm-up probes, and derive deterministic request/interaction IDs.
    ///
    /// Runs before format conversion because the body is moved afterwards.
    pub(super) fn apply_copilot_optimizer(
        &self,
        mapped_body: &mut Value,
        body: &Value,
        headers: &axum::http::HeaderMap,
    ) -> (
        crate::proxy::copilot_optimizer::CopilotClassification,
        Option<String>,
        Option<String>,
    ) {
        // 1. 在原始 body 上分类 — 必须在清洗/合并之前执行
        //    孤立 tool_result 仍保持 tool_result 类型，分类能正确识别为 agent
        let has_anthropic_beta = headers.contains_key("anthropic-beta");
        let classification = crate::proxy::copilot_optimizer::classify_request(
            mapped_body,
            has_anthropic_beta,
            self.copilot_optimizer_config.compact_detection,
            self.copilot_optimizer_config.subagent_detection,
        );

        log::debug!(
            "[Copilot] 优化器分类: initiator={}, is_warmup={}, is_compact={}, is_subagent={}",
            classification.initiator,
            classification.is_warmup,
            classification.is_compact,
            classification.is_subagent
        );

        // 2. 孤立 tool_result 清理 — 分类完成后再清洗
        //    防止上游 API 因不匹配的 tool_result 报错导致重试/重复计费
        *mapped_body = crate::proxy::copilot_optimizer::sanitize_orphan_tool_results(
            std::mem::take(mapped_body),
        );

        // 3. Tool result 合并 — 将 [tool_result, text] 变为 [tool_result(含text)]
        if self.copilot_optimizer_config.tool_result_merging {
            *mapped_body =
                crate::proxy::copilot_optimizer::merge_tool_results(std::mem::take(mapped_body));
        }

        // 3.5. 主动剥离 thinking block — Copilot 走 OpenAI 兼容端点不识别该块
        //      避免上游拒绝后由 rectifier 反应式重试（首次请求已消耗 quota）
        if self.copilot_optimizer_config.strip_thinking {
            *mapped_body =
                crate::proxy::copilot_optimizer::strip_thinking_blocks(std::mem::take(mapped_body));
        }

        // 4. Warmup 小模型降级
        if self.copilot_optimizer_config.warmup_downgrade && classification.is_warmup {
            log::info!(
                "[Copilot] Warmup 请求降级到模型: {}",
                self.copilot_optimizer_config.warmup_model
            );
            mapped_body["model"] = serde_json::json!(&self.copilot_optimizer_config.warmup_model);
        }

        // 预计算确定性 Request ID（在 body 被 move 之前）
        // Session 提取优先级（与 session.rs extract_from_metadata 对齐）：
        //   1. metadata.user_id 中的 _session_ 后缀
        //   2. metadata.session_id（直接字段）
        //   3. raw metadata.user_id（整串 fallback）
        //   4. x-session-id header
        let metadata = body.get("metadata");
        let session_id = metadata
            .and_then(|m| m.get("user_id"))
            .and_then(|v| v.as_str())
            .and_then(crate::proxy::session::parse_session_from_user_id)
            .or_else(|| {
                metadata
                    .and_then(|m| m.get("session_id"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
            .or_else(|| {
                metadata
                    .and_then(|m| m.get("user_id"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
            .or_else(|| {
                headers
                    .get("x-session-id")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
            .unwrap_or_default();
        let det_request_id = if self.copilot_optimizer_config.deterministic_request_id {
            Some(crate::proxy::copilot_optimizer::deterministic_request_id(
                mapped_body,
                &session_id,
            ))
        } else {
            None
        };

        // 从 session ID 派生稳定的 interaction ID（同一主对话共享）
        let interaction_id =
            crate::proxy::copilot_optimizer::deterministic_interaction_id(&session_id);
        (classification, det_request_id, interaction_id)
    }
}
