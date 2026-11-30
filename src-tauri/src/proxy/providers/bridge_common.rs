//! Leaf mappers shared by the protocol bridges (REF-04, step 1).
//!
//! The point-to-point transforms in `transform*.rs` / `streaming*.rs` used to
//! carry their own copies of these tables; every bridge fix had to be applied
//! to each copy. New shared mappers go here, each with a golden table test.

/// OpenAI Chat Completions `finish_reason` → Anthropic `stop_reason`.
///
/// `context` only labels the warning logged for unknown values. Only the
/// legacy-oracle copies still call this; production code goes through
/// [`StopReason`].
#[cfg(test)]
pub(crate) fn openai_finish_reason_to_anthropic(reason: &str, context: &str) -> &'static str {
    openai_finish_reason_to_stop_reason(reason, context).as_anthropic()
}

/// Protocol-neutral stop reason (REF-04 IR).
///
/// This is the single stop-reason table of the bridges: every protocol
/// decodes its own vocabulary into it (`from_*`) and encodes from it
/// (`as_anthropic`, `responses_status`). The per-file mappers in
/// `streaming*.rs` / `transform_*.rs` that used to carry their own copies are
/// gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopReason {
    EndTurn,
    MaxTokens,
    ToolUse,
    /// Safety refusal / content filter.
    Refusal,
    StopSequence,
    /// Anthropic server-tool pause.
    PauseTurn,
    /// Anthropic `model_context_window_exceeded`.
    ContextWindowExceeded,
}

impl StopReason {
    /// Anthropic Messages `stop_reason` spelling.
    pub(crate) fn as_anthropic(self) -> &'static str {
        match self {
            StopReason::EndTurn => "end_turn",
            StopReason::MaxTokens => "max_tokens",
            StopReason::ToolUse => "tool_use",
            StopReason::Refusal => "refusal",
            StopReason::StopSequence => "stop_sequence",
            StopReason::PauseTurn => "pause_turn",
            StopReason::ContextWindowExceeded => "model_context_window_exceeded",
        }
    }

    /// Anthropic Messages `stop_reason` → IR. Unknown values are a normal
    /// end of turn.
    pub(crate) fn from_anthropic(reason: &str) -> StopReason {
        match reason {
            "max_tokens" => StopReason::MaxTokens,
            "tool_use" => StopReason::ToolUse,
            "refusal" => StopReason::Refusal,
            "stop_sequence" => StopReason::StopSequence,
            "pause_turn" => StopReason::PauseTurn,
            "model_context_window_exceeded" => StopReason::ContextWindowExceeded,
            _ => StopReason::EndTurn,
        }
    }

    /// IR → OpenAI Responses `(status, incomplete_details.reason)`.
    ///
    /// A refusal is reported as incomplete so Codex does not treat it as a
    /// normally completed empty reply.
    pub(crate) fn responses_status(self) -> (&'static str, Option<&'static str>) {
        match self {
            StopReason::MaxTokens | StopReason::ContextWindowExceeded => {
                ("incomplete", Some("max_output_tokens"))
            }
            StopReason::Refusal => ("incomplete", Some("content_filter")),
            StopReason::EndTurn
            | StopReason::ToolUse
            | StopReason::StopSequence
            | StopReason::PauseTurn => ("completed", None),
        }
    }

    /// OpenAI Responses `status` (+ `incomplete_details.reason`) → IR.
    /// `None` when the response carries no status.
    pub(crate) fn from_responses_status(
        status: Option<&str>,
        has_tool_use: bool,
        incomplete_reason: Option<&str>,
    ) -> Option<StopReason> {
        status.map(|s| match s {
            "completed" if has_tool_use => StopReason::ToolUse,
            "incomplete"
                if matches!(
                    incomplete_reason,
                    Some("max_output_tokens") | Some("max_tokens")
                ) || incomplete_reason.is_none() =>
            {
                StopReason::MaxTokens
            }
            _ => StopReason::EndTurn,
        })
    }

    /// Gemini `finishReason` → IR. `Err(reason)` for a value the table does
    /// not know; callers pick their fallback.
    pub(crate) fn from_gemini_finish_reason(
        reason: Option<&str>,
        has_tool_use: bool,
    ) -> Result<StopReason, &str> {
        match reason {
            Some("MAX_TOKENS") => Ok(StopReason::MaxTokens),
            Some("STOP") | Some("FINISH_REASON_UNSPECIFIED") | None => Ok(if has_tool_use {
                StopReason::ToolUse
            } else {
                StopReason::EndTurn
            }),
            Some("SAFETY")
            | Some("RECITATION")
            | Some("SPII")
            | Some("BLOCKLIST")
            | Some("PROHIBITED_CONTENT") => Ok(StopReason::Refusal),
            Some(other) => Err(other),
        }
    }
}

/// OpenAI Chat Completions `finish_reason` → IR [`StopReason`].
pub(crate) fn openai_finish_reason_to_stop_reason(reason: &str, context: &str) -> StopReason {
    match reason {
        "stop" => StopReason::EndTurn,
        "length" => StopReason::MaxTokens,
        "tool_calls" | "function_call" => StopReason::ToolUse,
        "content_filter" => StopReason::EndTurn,
        other => {
            log::warn!("[{context}] Unknown finish_reason: {other}");
            StopReason::EndTurn
        }
    }
}

/// Protocol-neutral token counts (REF-04 usage IR). All four buckets are
/// mutually exclusive: `fresh_input + cache_read + cache_write` is the full
/// prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TokenCounts {
    pub fresh_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl TokenCounts {
    /// From OpenAI-style usage whose `prompt_tokens` *includes* cached tokens.
    pub(crate) fn from_openai_inclusive(
        prompt_tokens: u64,
        cache_read: u64,
        cache_write: u64,
        output: u64,
    ) -> Self {
        Self {
            fresh_input: prompt_tokens
                .saturating_sub(cache_read)
                .saturating_sub(cache_write),
            cache_read,
            cache_write,
            output,
        }
    }

    /// Parse OpenAI Chat Completions `usage` JSON. Direct `cache_*_input_tokens`
    /// fields (compatible gateways) win over the nested OpenAI details.
    pub(crate) fn from_openai_chat_usage_json(usage: &serde_json::Value) -> Self {
        let cache_read = usage
            .get("cache_read_input_tokens")
            .and_then(|v| v.as_u64())
            .or_else(|| {
                usage
                    .pointer("/prompt_tokens_details/cached_tokens")
                    .and_then(|v| v.as_u64())
            })
            .unwrap_or(0);
        let cache_write = usage
            .get("cache_creation_input_tokens")
            .and_then(|v| v.as_u64())
            .or_else(|| {
                usage
                    .pointer("/prompt_tokens_details/cache_write_tokens")
                    .or_else(|| usage.pointer("/input_tokens_details/cache_write_tokens"))
                    .and_then(|v| v.as_u64())
            })
            .unwrap_or(0);
        let prompt = usage
            .get("prompt_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output = usage
            .get("completion_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        Self::from_openai_inclusive(prompt, cache_read, cache_write, output)
    }

    /// Parse Anthropic Messages `usage` JSON (`input_tokens` is already the
    /// cache-excluded fresh input). Missing / non-integer fields count as 0.
    pub(crate) fn from_anthropic_usage_json(usage: &serde_json::Value) -> Self {
        let field = |name: &str| usage.get(name).and_then(|v| v.as_u64()).unwrap_or(0);
        Self {
            fresh_input: field("input_tokens"),
            cache_read: field("cache_read_input_tokens"),
            cache_write: field("cache_creation_input_tokens"),
            output: field("output_tokens"),
        }
    }

    /// Full prompt size (`fresh + cache_read + cache_write`), saturating.
    pub(crate) fn inclusive_input(self) -> u64 {
        self.fresh_input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }

    /// OpenAI Responses `input_tokens_details`, present only when either cache
    /// bucket is non-zero.
    pub(crate) fn responses_input_tokens_details(self) -> Option<serde_json::Value> {
        (self.cache_read > 0 || self.cache_write > 0).then(|| {
            serde_json::json!({
                "cached_tokens": self.cache_read,
                "cache_write_tokens": self.cache_write
            })
        })
    }

    /// Render as OpenAI Responses `usage` (`input_tokens` is inclusive).
    ///
    /// The top-level `cache_creation_input_tokens` alias is kept for one
    /// compatibility window; new readers use the nested `cache_write_tokens`.
    pub(crate) fn to_responses_json(self, reasoning_tokens: u64) -> serde_json::Value {
        let input_tokens = self.inclusive_input();
        let mut result = serde_json::json!({
            "input_tokens": input_tokens,
            "output_tokens": self.output,
            "total_tokens": input_tokens.saturating_add(self.output),
            "output_tokens_details": { "reasoning_tokens": reasoning_tokens }
        });
        if let Some(details) = self.responses_input_tokens_details() {
            result["input_tokens_details"] = details;
        }
        if self.cache_write > 0 {
            result["cache_creation_input_tokens"] = serde_json::json!(self.cache_write);
        }
        result
    }

    /// Render as Anthropic Messages `usage` (cache fields only when non-zero).
    pub(crate) fn to_anthropic_json(self) -> serde_json::Value {
        let mut usage = serde_json::json!({
            "input_tokens": self.fresh_input,
            "output_tokens": self.output,
        });
        if self.cache_read > 0 {
            usage["cache_read_input_tokens"] = serde_json::json!(self.cache_read);
        }
        if self.cache_write > 0 {
            usage["cache_creation_input_tokens"] = serde_json::json!(self.cache_write);
        }
        usage
    }
}

/// Usage payloads in every shape the bridges see (Anthropic, Chat, Responses,
/// partial, malformed). Shared by the per-transform differential tests that
/// compare the `TokenCounts` path with the pre-REF-04 implementations.
#[cfg(test)]
pub(crate) fn usage_corpus() -> Vec<Option<serde_json::Value>> {
    use serde_json::json;
    vec![
        None,
        Some(json!(null)),
        Some(json!("not-an-object")),
        Some(json!([])),
        Some(json!({})),
        Some(json!({"input_tokens": 10, "output_tokens": 5})),
        Some(json!({"input_tokens": 10})),
        Some(json!({"output_tokens": 3})),
        Some(json!({"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 80})),
        Some(json!({"input_tokens": 10, "output_tokens": 5, "cache_creation_input_tokens": 7})),
        Some(
            json!({"input_tokens": 1, "output_tokens": 2, "cache_read_input_tokens": 3, "cache_creation_input_tokens": 4}),
        ),
        Some(json!({"input_tokens": 1, "output_tokens": 2, "cache_read_input_tokens": 0})),
        Some(
            json!({"input_tokens": 5, "output_tokens": 9, "output_tokens_details": {"thinking_tokens": 4}}),
        ),
        Some(json!({"input_tokens": "5", "output_tokens": null, "cache_read_input_tokens": -1})),
        Some(json!({"input_tokens": u64::MAX, "output_tokens": 1, "cache_read_input_tokens": 1})),
        Some(json!({"prompt_tokens": 100, "completion_tokens": 7})),
        Some(json!({"prompt_tokens": 100, "completion_tokens": 7, "total_tokens": 120})),
        Some(
            json!({"prompt_tokens": 100, "completion_tokens": 7, "prompt_tokens_details": {"cached_tokens": 80}}),
        ),
        Some(
            json!({"prompt_tokens": 100, "completion_tokens": 7, "prompt_tokens_details": {"cached_tokens": 80, "cache_write_tokens": 5}}),
        ),
        Some(
            json!({"prompt_tokens": 100, "completion_tokens": 7, "cache_read_input_tokens": 60, "prompt_tokens_details": {"cached_tokens": 99}}),
        ),
        Some(
            json!({"prompt_tokens": 100, "completion_tokens": 7, "cache_creation_input_tokens": 6}),
        ),
        Some(
            json!({"prompt_tokens": 10, "completion_tokens": 6, "completion_tokens_details": {"reasoning_tokens": 3}}),
        ),
        Some(
            json!({"prompt_tokens": 10, "completion_tokens": 6, "completion_tokens_details": {"accepted_prediction_tokens": 1}}),
        ),
        Some(
            json!({"input_tokens": 100, "output_tokens": 7, "input_tokens_details": {"cached_tokens": 80}}),
        ),
        Some(
            json!({"input_tokens": 100, "output_tokens": 7, "input_tokens_details": {"cached_tokens": 80, "cache_write_tokens": 10}}),
        ),
        Some(
            json!({"input_tokens": 50, "output_tokens": 7, "input_tokens_details": {"cached_tokens": 80}}),
        ),
        Some(
            json!({"input_tokens": 100, "output_tokens": 7, "cache_creation": {"ephemeral_5m_input_tokens": 3}}),
        ),
        Some(json!({"cache_read_input_tokens": 50})),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_usage_to_anthropic_golden_cases() {
        let cases = [
            (
                serde_json::json!({"prompt_tokens": 10, "completion_tokens": 5}),
                serde_json::json!({"input_tokens": 10, "output_tokens": 5}),
            ),
            (
                serde_json::json!({"prompt_tokens": 100, "completion_tokens": 7, "prompt_tokens_details": {"cached_tokens": 80}}),
                serde_json::json!({"input_tokens": 20, "output_tokens": 7, "cache_read_input_tokens": 80}),
            ),
            (
                serde_json::json!({"prompt_tokens": 100, "completion_tokens": 1, "cache_read_input_tokens": 60, "prompt_tokens_details": {"cached_tokens": 99, "cache_write_tokens": 10}}),
                serde_json::json!({"input_tokens": 30, "output_tokens": 1, "cache_read_input_tokens": 60, "cache_creation_input_tokens": 10}),
            ),
            (
                serde_json::json!({"prompt_tokens": 5, "cache_read_input_tokens": 50}),
                serde_json::json!({"input_tokens": 0, "output_tokens": 0, "cache_read_input_tokens": 50}),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(
                TokenCounts::from_openai_chat_usage_json(&input).to_anthropic_json(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn anthropic_usage_to_responses_golden_cases() {
        let cases = [
            (
                serde_json::json!({}),
                0,
                serde_json::json!({"input_tokens": 0, "output_tokens": 0, "total_tokens": 0, "output_tokens_details": {"reasoning_tokens": 0}}),
            ),
            (
                serde_json::json!({"input_tokens": 10, "output_tokens": 5}),
                2,
                serde_json::json!({"input_tokens": 10, "output_tokens": 5, "total_tokens": 15, "output_tokens_details": {"reasoning_tokens": 2}}),
            ),
            (
                serde_json::json!({"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 80}),
                0,
                serde_json::json!({"input_tokens": 90, "output_tokens": 5, "total_tokens": 95, "output_tokens_details": {"reasoning_tokens": 0}, "input_tokens_details": {"cached_tokens": 80, "cache_write_tokens": 0}}),
            ),
            (
                serde_json::json!({"input_tokens": 1, "output_tokens": 1, "cache_read_input_tokens": 2, "cache_creation_input_tokens": 3}),
                0,
                serde_json::json!({"input_tokens": 6, "output_tokens": 1, "total_tokens": 7, "output_tokens_details": {"reasoning_tokens": 0}, "input_tokens_details": {"cached_tokens": 2, "cache_write_tokens": 3}, "cache_creation_input_tokens": 3}),
            ),
            (
                serde_json::json!({"input_tokens": "x", "output_tokens": null}),
                0,
                serde_json::json!({"input_tokens": 0, "output_tokens": 0, "total_tokens": 0, "output_tokens_details": {"reasoning_tokens": 0}}),
            ),
        ];
        for (input, reasoning, expected) in cases {
            let rendered =
                TokenCounts::from_anthropic_usage_json(&input).to_responses_json(reasoning);
            assert_eq!(
                serde_json::to_string(&rendered).unwrap(),
                serde_json::to_string(&expected).unwrap(),
                "{input}"
            );
        }
    }

    #[test]
    fn inclusive_input_saturates() {
        let counts = TokenCounts {
            fresh_input: u64::MAX,
            cache_read: 1,
            cache_write: 1,
            output: 0,
        };
        assert_eq!(counts.inclusive_input(), u64::MAX);
    }

    #[test]
    fn openai_finish_reason_golden_table() {
        for (input, expected) in [
            ("stop", "end_turn"),
            ("length", "max_tokens"),
            ("tool_calls", "tool_use"),
            ("function_call", "tool_use"),
            ("content_filter", "end_turn"),
            ("something_new", "end_turn"),
        ] {
            assert_eq!(
                openai_finish_reason_to_anthropic(input, "test"),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn stop_reason_anthropic_round_trip_and_responses_status_golden_table() {
        let table = [
            ("end_turn", StopReason::EndTurn, ("completed", None)),
            (
                "max_tokens",
                StopReason::MaxTokens,
                ("incomplete", Some("max_output_tokens")),
            ),
            ("tool_use", StopReason::ToolUse, ("completed", None)),
            (
                "refusal",
                StopReason::Refusal,
                ("incomplete", Some("content_filter")),
            ),
            (
                "stop_sequence",
                StopReason::StopSequence,
                ("completed", None),
            ),
            ("pause_turn", StopReason::PauseTurn, ("completed", None)),
            (
                "model_context_window_exceeded",
                StopReason::ContextWindowExceeded,
                ("incomplete", Some("max_output_tokens")),
            ),
        ];
        for (wire, ir, status) in table {
            assert_eq!(StopReason::from_anthropic(wire), ir);
            assert_eq!(ir.as_anthropic(), wire);
            assert_eq!(ir.responses_status(), status, "{wire}");
        }
        assert_eq!(StopReason::from_anthropic("weird"), StopReason::EndTurn);
    }

    #[test]
    fn stop_reason_from_responses_status_golden_table() {
        let f = StopReason::from_responses_status;
        assert_eq!(f(None, true, None), None);
        assert_eq!(f(Some("completed"), true, None), Some(StopReason::ToolUse));
        assert_eq!(f(Some("completed"), false, None), Some(StopReason::EndTurn));
        assert_eq!(
            f(Some("incomplete"), false, None),
            Some(StopReason::MaxTokens)
        );
        assert_eq!(
            f(Some("incomplete"), true, Some("max_output_tokens")),
            Some(StopReason::MaxTokens)
        );
        assert_eq!(
            f(Some("incomplete"), false, Some("max_tokens")),
            Some(StopReason::MaxTokens)
        );
        assert_eq!(
            f(Some("incomplete"), false, Some("content_filter")),
            Some(StopReason::EndTurn)
        );
        assert_eq!(f(Some("failed"), true, None), Some(StopReason::EndTurn));
    }

    #[test]
    fn stop_reason_from_gemini_golden_table() {
        let f = StopReason::from_gemini_finish_reason;
        assert_eq!(f(Some("MAX_TOKENS"), true), Ok(StopReason::MaxTokens));
        for reason in [Some("STOP"), Some("FINISH_REASON_UNSPECIFIED"), None] {
            assert_eq!(f(reason, false), Ok(StopReason::EndTurn));
            assert_eq!(f(reason, true), Ok(StopReason::ToolUse));
        }
        for reason in [
            "SAFETY",
            "RECITATION",
            "SPII",
            "BLOCKLIST",
            "PROHIBITED_CONTENT",
        ] {
            assert_eq!(f(Some(reason), true), Ok(StopReason::Refusal));
        }
        assert_eq!(
            f(Some("MALFORMED_FUNCTION_CALL"), true),
            Err("MALFORMED_FUNCTION_CALL")
        );
    }
}
