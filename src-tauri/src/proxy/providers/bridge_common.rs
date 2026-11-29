//! Leaf mappers shared by the protocol bridges (REF-04, step 1).
//!
//! The point-to-point transforms in `transform*.rs` / `streaming*.rs` used to
//! carry their own copies of these tables; every bridge fix had to be applied
//! to each copy. New shared mappers go here, each with a golden table test.

/// OpenAI Chat Completions `finish_reason` → Anthropic `stop_reason`.
///
/// `context` only labels the warning logged for unknown values.
pub(crate) fn openai_finish_reason_to_anthropic(reason: &str, context: &str) -> &'static str {
    match reason {
        "stop" => "end_turn",
        "length" => "max_tokens",
        "tool_calls" | "function_call" => "tool_use",
        "content_filter" => "end_turn",
        other => {
            log::warn!("[{context}] Unknown finish_reason: {other}");
            "end_turn"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
