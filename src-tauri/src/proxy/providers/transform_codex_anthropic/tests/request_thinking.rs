use super::*;

#[test]
fn test_request_effort_to_thinking_and_drops_temperature() {
    let input = json!({
        "model": "c",
        // Well above 2× the high-effort budget so the output-headroom cap
        // (max_tokens/2) does not clamp it — this test covers effort mapping.
        "max_output_tokens": 40000,
        "temperature": 0.7,
        "top_p": 0.9,
        "reasoning": { "effort": "high" },
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(result["thinking"]["type"], "enabled");
    assert_eq!(result["thinking"]["budget_tokens"], 16384);
    assert!(result.get("temperature").is_none());
    assert!(result.get("top_p").is_none());
}

#[test]
fn test_adaptive_thinking_respects_model_defaults() {
    let request = |model: &str| {
        json!({
            "model": model,
            "max_output_tokens": 4096,
            "input": [{"role": "user", "content": "hi"}]
        })
    };
    let sonnet = responses_request_to_anthropic(request("claude-sonnet-5"), 4096).unwrap();
    assert_eq!(sonnet["thinking"]["type"], "adaptive");

    let opus = responses_request_to_anthropic(request("claude-opus-4.8"), 4096).unwrap();
    assert!(opus.get("thinking").is_none());
}

#[test]
fn test_request_unknown_effort_keeps_sampling_params() {
    // An unrecognized effort should not enable thinking, nor swallow temperature/top_p.
    let input = json!({
        "model": "c",
        "max_output_tokens": 20000,
        "temperature": 0.7,
        "top_p": 0.9,
        "reasoning": { "effort": "turbo" },
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert!(result.get("thinking").is_none());
    assert_eq!(result["temperature"], 0.7);
    assert_eq!(result["top_p"], 0.9);
}

#[test]
fn test_request_tool_history_disables_thinking() {
    // When tool history is present (function_call_output), do not inject thinking
    // even if effort is set, and fall back to passing temperature/top_p through,
    // to avoid the Anthropic 400 caused by a missing thinking block.
    let input = json!({
        "model": "c",
        "max_output_tokens": 20000,
        "temperature": 0.5,
        "reasoning": { "effort": "high" },
        "input": [
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "{}" },
            { "type": "function_call_output", "call_id": "c1", "output": "ok" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert!(result.get("thinking").is_none());
    assert_eq!(result["temperature"], 0.5);
}

#[test]
fn test_older_signed_turn_does_not_enable_thinking_for_unsigned_tool_call() {
    let encrypted = encode_anthropic_thinking_block(&json!({
        "type": "thinking",
        "thinking": "old reasoning",
        "signature": "sig_old"
    }))
    .unwrap();
    let input = json!({
        "model": "claude-sonnet-5",
        "max_output_tokens": 4096,
        "reasoning": { "effort": "high" },
        "input": [
            { "role": "user", "content": "first question" },
            { "type": "reasoning", "encrypted_content": encrypted },
            { "role": "assistant", "content": [{ "type": "output_text", "text": "first answer" }] },
            { "role": "user", "content": "call the tool" },
            { "type": "function_call", "call_id": "c2", "name": "Read", "arguments": "{}" },
            { "type": "function_call_output", "call_id": "c2", "output": "ok" }
        ]
    });

    let result = responses_request_to_anthropic(input, 4096).unwrap();

    assert_eq!(result["thinking"]["type"], "disabled");
    let messages = result["messages"].as_array().unwrap();
    let paired_assistant = &messages[messages.len() - 2];
    assert_eq!(paired_assistant["role"], "assistant");
    assert_eq!(paired_assistant["content"][0]["type"], "tool_use");
}

#[test]
fn test_thinking_requires_all_parallel_tool_results_to_match_paired_turn() {
    let paired = json!([
        {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "reason", "signature": "sig"},
            {"type": "tool_use", "id": "c1", "name": "a", "input": {}},
            {"type": "tool_use", "id": "c2", "name": "b", "input": {}}
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "c1", "content": "one"},
            {"type": "tool_result", "tool_use_id": "c2", "content": "two"}
        ]}
    ]);
    assert!(trailing_turn_supports_thinking(paired.as_array().unwrap()));

    let mismatched = json!([
        paired[0].clone(),
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "c1", "content": "one"},
            {"type": "tool_result", "tool_use_id": "c3", "content": "three"}
        ]}
    ]);
    assert!(!trailing_turn_supports_thinking(
        mismatched.as_array().unwrap()
    ));
}

#[test]
fn test_request_completed_tool_round_reenables_thinking() {
    // A *completed* tool round (assistant answered after the tool_result) followed
    // by a fresh user question: the trailing turn is text-only, so thinking must be
    // re-enabled — unlike a whole-history scan, which would stay off forever.
    let input = json!({
        "model": "c",
        "max_output_tokens": 20000,
        "reasoning": { "effort": "high" },
        "input": [
            { "role": "user", "content": [{ "type": "input_text", "text": "hi" }] },
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "{}" },
            { "type": "function_call_output", "call_id": "c1", "output": "ok" },
            { "role": "assistant", "content": [{ "type": "output_text", "text": "done" }] },
            { "role": "user", "content": [{ "type": "input_text", "text": "next question" }] }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    // The last message is a text-only user turn → not mid tool-cycle → thinking on.
    let messages = result["messages"].as_array().unwrap();
    let last = messages.last().unwrap();
    assert_eq!(last["role"], "user");
    assert_eq!(last["content"][0]["type"], "text");
    assert_eq!(result["thinking"]["type"], "enabled");
}

#[test]
fn test_request_custom_tool_survives_with_required_choice() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [{ "role": "user", "content": "hi" }],
        "tools": [
            { "type": "web_search" },
            { "type": "custom", "name": "apply_patch" }
        ],
        "tool_choice": "required"
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(result["tools"].as_array().unwrap().len(), 1);
    assert_eq!(result["tools"][0]["name"], "apply_patch");
    assert_eq!(result["tool_choice"], json!({ "type": "any" }));
}

#[test]
fn test_request_forced_tool_choice_disables_thinking_instead_of_downgrading() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 20000,
        "reasoning": { "effort": "high" },
        "tools": [{ "type": "function", "name": "x", "parameters": {"type": "object"} }],
        "tool_choice": "required",
        "input": [
            { "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(result["thinking"]["type"], "disabled");
    assert_eq!(result["tool_choice"], json!({ "type": "any" }));
}

#[test]
fn test_request_forced_tool_choice_kept_without_thinking() {
    // With no effort (thinking off), a forced tool_choice is kept as-is.
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "tools": [{ "type": "function", "name": "x", "parameters": {"type": "object"} }],
        "tool_choice": "required",
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(result["tool_choice"], json!({ "type": "any" }));
}

#[test]
fn test_request_small_max_tokens_disables_thinking() {
    // The chosen effort budget is clamped below max_tokens; after clamping it is
    // < 1024 → disable thinking, fall back to sampling, and do not raise the
    // caller's max_tokens (to avoid exceeding the model's output ceiling and 400).
    let input = json!({
        "model": "c",
        "max_output_tokens": 1000,
        "temperature": 0.7,
        "reasoning": { "effort": "high" },
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert!(result.get("thinking").is_none());
    assert_eq!(result["max_tokens"], 1000);
    assert_eq!(result["temperature"], 0.7);
}

#[test]
fn test_request_thinking_budget_clamped_below_max_tokens() {
    // The chosen effort budget exceeds half of max_tokens, so it is capped at
    // max_tokens/2 (reserving the other half for the visible answer) while staying
    // >= 1024, so thinking stays enabled.
    let input = json!({
        "model": "c",
        "max_output_tokens": 5000,
        "reasoning": { "effort": "high" }, // budget 16384
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(result["thinking"]["type"], "enabled");
    assert_eq!(result["thinking"]["budget_tokens"], 2500);
    assert_eq!(result["max_tokens"], 5000);
}

#[test]
fn test_request_default_max_tokens_leaves_output_headroom() {
    // Regression: on the no-max_output_tokens fallback path, a large derived thinking
    // budget must not consume nearly all of the default max_tokens. With default 8192
    // and high effort (16384), the budget is capped at 8192/2 = 4096, leaving 4096 for
    // the visible answer (previously it clamped to 8191, leaving ~1 output token).
    let input = json!({
        "model": "c",
        "reasoning": { "effort": "high" },
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 8192).unwrap();
    assert_eq!(result["thinking"]["type"], "enabled");
    assert_eq!(result["thinking"]["budget_tokens"], 4096);
    assert_eq!(result["max_tokens"], 8192);
    assert!(
        result["max_tokens"].as_u64().unwrap()
            - result["thinking"]["budget_tokens"].as_u64().unwrap()
            >= 4096,
        "at least half of max_tokens must remain for the visible answer"
    );
}

#[test]
fn test_request_unpaired_tool_turn_is_dropped_before_thinking_gate() {
    // A resumed/compacted history ending in an unpaired assistant tool_use is
    // removed, leaving the original user prompt as a fresh thinking turn.
    let input = json!({
        "model": "c",
        "max_output_tokens": 40000,
        "reasoning": { "effort": "high" },
        "input": [
            { "role": "user", "content": [{ "type": "input_text", "text": "run it" }] },
            { "type": "function_call", "call_id": "c1", "name": "sh", "arguments": "{}" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(result["thinking"]["type"], "enabled");
}

#[test]
fn test_request_reasoning_item_dropped() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "type": "reasoning", "id": "rs_1", "encrypted_content": "xxx" },
            { "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
}

#[test]
fn test_request_drops_openai_only_fields() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "store": false,
        "include": ["reasoning.encrypted_content"],
        "service_tier": "priority",
        "parallel_tool_calls": true,
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert!(result.get("store").is_none());
    assert!(result.get("include").is_none());
    assert!(result.get("service_tier").is_none());
    assert!(result.get("parallel_tool_calls").is_none());
}
