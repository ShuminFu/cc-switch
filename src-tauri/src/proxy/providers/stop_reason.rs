//! 规范化停止原因（REF-13 PR 1）。
//!
//! 此前各桥接各写一份 stop-reason 映射（Chat/Gemini/Responses/Anthropic，
//! 流式与非流式共 6 处），彼此细节不一致。现在所有协议的停止原因都先映射到
//! [`StopReason`]，再从它投影到目标协议；各桥接里原有的同名函数只是薄包装。

/// 与协议无关的停止原因
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopReason {
    /// 正常结束
    EndTurn,
    /// 模型请求调用工具
    ToolUse,
    /// 达到输出 token 上限
    MaxTokens,
    /// 安全拦截 / 拒答
    Refusal,
    /// Anthropic 服务端工具暂停（本代理路径不应出现）
    PauseTurn,
    /// 上下文窗口耗尽
    ContextWindowExceeded,
}

impl StopReason {
    /// Anthropic Messages 的 `stop_reason`
    pub(crate) fn as_anthropic(self) -> &'static str {
        match self {
            Self::EndTurn => "end_turn",
            Self::ToolUse => "tool_use",
            Self::MaxTokens => "max_tokens",
            Self::Refusal => "refusal",
            Self::PauseTurn => "pause_turn",
            Self::ContextWindowExceeded => "model_context_window_exceeded",
        }
    }

    /// 解析 Anthropic `stop_reason`；未知或缺失时为 `EndTurn`
    pub(crate) fn from_anthropic(stop_reason: Option<&str>) -> Self {
        match stop_reason {
            Some("tool_use") => Self::ToolUse,
            Some("max_tokens") => Self::MaxTokens,
            Some("refusal") => Self::Refusal,
            Some("pause_turn") => Self::PauseTurn,
            Some("model_context_window_exceeded") => Self::ContextWindowExceeded,
            _ => Self::EndTurn,
        }
    }

    /// 解析 OpenAI Chat Completions 的 `finish_reason`。
    /// `content_filter` 按 `EndTurn` 处理（与历史行为一致）。
    pub(crate) fn from_openai_finish(finish_reason: &str) -> Self {
        match finish_reason {
            "tool_calls" | "function_call" => Self::ToolUse,
            "stop" | "content_filter" => Self::EndTurn,
            "length" => Self::MaxTokens,
            other => {
                log::warn!("[Proxy] Unknown OpenAI finish_reason `{other}`, using end_turn");
                Self::EndTurn
            }
        }
    }

    /// 解析 Gemini 的 `finishReason`。`blocked` 为 promptFeedback 拦截。
    ///
    /// 未知原因：若本轮产生了工具调用则为 `ToolUse`，否则 `EndTurn`。
    /// （此前非流式路径对未知原因一律 `EndTurn`，与流式路径不一致：
    /// 内容里有 tool_use 块却报 end_turn，客户端会跳过工具执行。）
    pub(crate) fn from_gemini(reason: Option<&str>, has_tool_use: bool, blocked: bool) -> Self {
        if blocked {
            return Self::Refusal;
        }
        match reason {
            Some("MAX_TOKENS") => Self::MaxTokens,
            Some("SAFETY" | "RECITATION" | "SPII" | "BLOCKLIST" | "PROHIBITED_CONTENT") => {
                Self::Refusal
            }
            Some("STOP" | "FINISH_REASON_UNSPECIFIED") | None => Self::end_or_tool(has_tool_use),
            Some(other) => {
                log::warn!("[Proxy] Unknown Gemini finishReason `{other}`");
                Self::end_or_tool(has_tool_use)
            }
        }
    }

    /// 解析 OpenAI Responses 的终态 `status` + `incomplete_details.reason`
    pub(crate) fn from_responses(
        status: &str,
        has_tool_use: bool,
        incomplete_reason: Option<&str>,
    ) -> Self {
        match status {
            "completed" if has_tool_use => Self::ToolUse,
            "incomplete"
                if matches!(
                    incomplete_reason,
                    None | Some("max_output_tokens" | "max_tokens")
                ) =>
            {
                Self::MaxTokens
            }
            _ => Self::EndTurn,
        }
    }

    /// 投影为 Responses 的 `(status, incomplete_details.reason)`
    pub(crate) fn to_responses_status(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::MaxTokens | Self::ContextWindowExceeded => {
                ("incomplete", Some("max_output_tokens"))
            }
            // 安全拒答报告为 incomplete，避免 Codex 把空回复当作正常完成
            Self::Refusal => ("incomplete", Some("content_filter")),
            // pause_turn 在 Codex 路径不可达（请求未声明 Anthropic 服务端工具）
            Self::PauseTurn => {
                log::warn!(
                    "[Codex] Received unexpected stop_reason=pause_turn, treating it as completed"
                );
                ("completed", None)
            }
            Self::EndTurn | Self::ToolUse => ("completed", None),
        }
    }

    fn end_or_tool(has_tool_use: bool) -> Self {
        if has_tool_use {
            Self::ToolUse
        } else {
            Self::EndTurn
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_finish_reasons() {
        assert_eq!(
            StopReason::from_openai_finish("tool_calls").as_anthropic(),
            "tool_use"
        );
        assert_eq!(
            StopReason::from_openai_finish("function_call").as_anthropic(),
            "tool_use"
        );
        assert_eq!(
            StopReason::from_openai_finish("stop").as_anthropic(),
            "end_turn"
        );
        assert_eq!(
            StopReason::from_openai_finish("length").as_anthropic(),
            "max_tokens"
        );
        assert_eq!(
            StopReason::from_openai_finish("content_filter").as_anthropic(),
            "end_turn"
        );
        assert_eq!(
            StopReason::from_openai_finish("weird").as_anthropic(),
            "end_turn"
        );
    }

    #[test]
    fn gemini_finish_reasons() {
        let g = |r, t, b| StopReason::from_gemini(r, t, b).as_anthropic();
        assert_eq!(g(Some("STOP"), false, false), "end_turn");
        assert_eq!(g(Some("STOP"), true, false), "tool_use");
        assert_eq!(g(None, true, false), "tool_use");
        assert_eq!(g(Some("MAX_TOKENS"), true, false), "max_tokens");
        assert_eq!(g(Some("SAFETY"), false, false), "refusal");
        assert_eq!(g(Some("STOP"), false, true), "refusal");
        assert_eq!(g(Some("MALFORMED_FUNCTION_CALL"), true, false), "tool_use");
        assert_eq!(g(Some("OTHER"), false, false), "end_turn");
    }

    #[test]
    fn responses_round_trip() {
        let r = |s, t, i| StopReason::from_responses(s, t, i).as_anthropic();
        assert_eq!(r("completed", true, None), "tool_use");
        assert_eq!(r("completed", false, None), "end_turn");
        assert_eq!(r("incomplete", false, None), "max_tokens");
        assert_eq!(
            r("incomplete", true, Some("max_output_tokens")),
            "max_tokens"
        );
        assert_eq!(r("incomplete", false, Some("content_filter")), "end_turn");
        assert_eq!(r("failed", false, None), "end_turn");

        let s = |a| StopReason::from_anthropic(a).to_responses_status();
        assert_eq!(
            s(Some("max_tokens")),
            ("incomplete", Some("max_output_tokens"))
        );
        assert_eq!(s(Some("refusal")), ("incomplete", Some("content_filter")));
        assert_eq!(
            s(Some("model_context_window_exceeded")),
            ("incomplete", Some("max_output_tokens"))
        );
        assert_eq!(s(Some("pause_turn")), ("completed", None));
        assert_eq!(s(Some("end_turn")), ("completed", None));
        assert_eq!(s(Some("tool_use")), ("completed", None));
        assert_eq!(s(None), ("completed", None));

        // Chat finish → Responses status（原 response_status_from_finish_reason）
        let c = |f| StopReason::from_openai_finish(f).to_responses_status().0;
        assert_eq!(c("length"), "incomplete");
        assert_eq!(c("stop"), "completed");
        assert_eq!(c("tool_calls"), "completed");
        assert_eq!(c("content_filter"), "completed");
    }
}
