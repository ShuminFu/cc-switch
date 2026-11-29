//! Canonical stop-reason mapping shared by streaming and non-streaming
//! protocol bridges (PRX-14). Keeping a single table guarantees that the same
//! upstream reason produces the same Anthropic `stop_reason` regardless of the
//! response mode.

/// OpenAI Chat Completions `finish_reason` → Anthropic `stop_reason`.
///
/// `content_filter` maps to `refusal` (the Anthropic reason for safety
/// stops), consistent with the Gemini safety mapping below.
pub(crate) fn openai_finish_reason_to_anthropic(reason: &str) -> &'static str {
    match reason {
        "stop" => "end_turn",
        "length" => "max_tokens",
        "tool_calls" | "function_call" => "tool_use",
        "content_filter" => "refusal",
        other => {
            log::warn!("[Proxy] Unknown OpenAI finish_reason `{other}`, using end_turn");
            "end_turn"
        }
    }
}

/// Gemini `finishReason` → Anthropic `stop_reason`.
///
/// `blocked` is true when the prompt itself was blocked (promptFeedback).
/// An unknown or unspecified reason with a tool call is reported as
/// `tool_use` so the client executes the tool.
pub(crate) fn gemini_finish_reason_to_anthropic(
    reason: Option<&str>,
    has_tool_use: bool,
    blocked: bool,
) -> &'static str {
    if blocked {
        return "refusal";
    }
    match reason {
        Some("MAX_TOKENS") => "max_tokens",
        Some("SAFETY")
        | Some("RECITATION")
        | Some("SPII")
        | Some("BLOCKLIST")
        | Some("PROHIBITED_CONTENT")
        | Some("IMAGE_SAFETY") => "refusal",
        Some("STOP") | Some("FINISH_REASON_UNSPECIFIED") | None => {
            if has_tool_use {
                "tool_use"
            } else {
                "end_turn"
            }
        }
        Some(other) => {
            log::warn!("[Proxy] Unknown Gemini finishReason `{other}`");
            if has_tool_use {
                "tool_use"
            } else {
                "end_turn"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_mapping_table() {
        for (input, expected) in [
            ("stop", "end_turn"),
            ("length", "max_tokens"),
            ("tool_calls", "tool_use"),
            ("function_call", "tool_use"),
            ("content_filter", "refusal"),
            ("something_new", "end_turn"),
        ] {
            assert_eq!(
                openai_finish_reason_to_anthropic(input),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn gemini_mapping_table() {
        let cases: &[(Option<&str>, bool, bool, &str)] = &[
            (Some("STOP"), false, false, "end_turn"),
            (Some("STOP"), true, false, "tool_use"),
            (None, true, false, "tool_use"),
            (Some("MAX_TOKENS"), true, false, "max_tokens"),
            (Some("SAFETY"), false, false, "refusal"),
            (Some("RECITATION"), true, false, "refusal"),
            (Some("MALFORMED_FUNCTION_CALL"), true, false, "tool_use"),
            (Some("MALFORMED_FUNCTION_CALL"), false, false, "end_turn"),
            (Some("STOP"), false, true, "refusal"),
        ];
        for (reason, tool, blocked, expected) in cases {
            assert_eq!(
                gemini_finish_reason_to_anthropic(*reason, *tool, *blocked),
                *expected,
                "{reason:?} tool={tool} blocked={blocked}"
            );
        }
    }
}
