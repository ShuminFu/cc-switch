use super::*;

#[test]
fn test_is_openai_o_series() {
    assert!(is_openai_o_series("o1"));
    assert!(is_openai_o_series("o1-preview"));
    assert!(is_openai_o_series("o1-mini"));
    assert!(is_openai_o_series("o3"));
    assert!(is_openai_o_series("o3-mini"));
    assert!(is_openai_o_series("o4-mini"));
    assert!(!is_openai_o_series("gpt-4o"));
    assert!(!is_openai_o_series("openai-gpt"));
    assert!(!is_openai_o_series("o"));
    assert!(!is_openai_o_series(""));
}

#[test]
fn test_supports_reasoning_effort() {
    assert!(supports_reasoning_effort("o1"));
    assert!(supports_reasoning_effort("o3-mini"));
    assert!(supports_reasoning_effort("gpt-5"));
    assert!(supports_reasoning_effort("gpt-5.4"));
    assert!(supports_reasoning_effort("gpt-5-codex"));
    assert!(!supports_reasoning_effort("gpt-4o"));
    assert!(!supports_reasoning_effort("claude-sonnet-4-6"));
}

// ── resolve_reasoning_effort unit tests ──

#[test]
fn test_output_config_low_maps_to_reasoning_effort_low() {
    let body = json!({"output_config": {"effort": "low"}});
    assert_eq!(resolve_reasoning_effort(&body), Some("low"));
}

#[test]
fn test_output_config_medium_maps_to_reasoning_effort_medium() {
    let body = json!({"output_config": {"effort": "medium"}});
    assert_eq!(resolve_reasoning_effort(&body), Some("medium"));
}

#[test]
fn test_output_config_high_maps_to_reasoning_effort_high() {
    let body = json!({"output_config": {"effort": "high"}});
    assert_eq!(resolve_reasoning_effort(&body), Some("high"));
}

#[test]
fn test_output_config_max_maps_to_reasoning_effort_xhigh() {
    let body = json!({"output_config": {"effort": "max"}});
    assert_eq!(resolve_reasoning_effort(&body), Some("xhigh"));
}

#[test]
fn test_output_config_takes_priority_over_thinking() {
    // Even with thinking.adaptive present, explicit effort wins
    let body = json!({
        "output_config": {"effort": "low"},
        "thinking": {"type": "adaptive"}
    });
    assert_eq!(resolve_reasoning_effort(&body), Some("low"));
}

#[test]
fn test_output_config_unknown_value_no_reasoning_effort() {
    let body = json!({"output_config": {"effort": "turbo"}});
    assert_eq!(resolve_reasoning_effort(&body), None);
}

#[test]
fn test_thinking_enabled_small_budget_maps_low() {
    let body = json!({"thinking": {"type": "enabled", "budget_tokens": 1024}});
    assert_eq!(resolve_reasoning_effort(&body), Some("low"));
}

#[test]
fn test_thinking_enabled_medium_budget_maps_medium() {
    let body = json!({"thinking": {"type": "enabled", "budget_tokens": 8000}});
    assert_eq!(resolve_reasoning_effort(&body), Some("medium"));
}

#[test]
fn test_thinking_enabled_large_budget_maps_high() {
    let body = json!({"thinking": {"type": "enabled", "budget_tokens": 32000}});
    assert_eq!(resolve_reasoning_effort(&body), Some("high"));
}

#[test]
fn test_thinking_enabled_without_budget_maps_high() {
    let body = json!({"thinking": {"type": "enabled"}});
    assert_eq!(resolve_reasoning_effort(&body), Some("high"));
}

#[test]
fn test_thinking_adaptive_maps_xhigh() {
    let body = json!({"thinking": {"type": "adaptive"}});
    assert_eq!(resolve_reasoning_effort(&body), Some("xhigh"));
}

#[test]
fn test_thinking_disabled_no_reasoning_effort() {
    let body = json!({"thinking": {"type": "disabled"}});
    assert_eq!(resolve_reasoning_effort(&body), None);
}

#[test]
fn test_no_thinking_field_no_reasoning_effort() {
    let body = json!({"messages": [{"role": "user", "content": "Hello"}]});
    assert_eq!(resolve_reasoning_effort(&body), None);
}

// ── Integration: anthropic_to_openai with resolve_reasoning_effort ──

#[test]
fn test_non_reasoning_model_no_reasoning_effort() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "thinking": {"type": "enabled", "budget_tokens": 2048},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert!(result.get("reasoning_effort").is_none());
}

#[test]
fn test_reasoning_model_with_output_config_effort() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "output_config": {"effort": "medium"},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["reasoning_effort"], "medium");
}

#[test]
fn test_reasoning_model_with_output_config_max() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "output_config": {"effort": "max"},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["reasoning_effort"], "xhigh");
}

#[test]
fn test_reasoning_model_thinking_enabled_small_budget() {
    let input = json!({
        "model": "o3",
        "max_tokens": 1024,
        "thinking": {"type": "enabled", "budget_tokens": 2048},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["reasoning_effort"], "low");
}

#[test]
fn test_reasoning_model_thinking_adaptive() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "thinking": {"type": "adaptive"},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["reasoning_effort"], "xhigh");
}

#[test]
fn test_reasoning_model_no_thinking_no_effort() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert!(result.get("reasoning_effort").is_none());
}

#[test]
fn test_anthropic_to_openai_o_series_max_completion_tokens() {
    for model in &["o1", "o3-mini", "o4-mini"] {
        let input = json!({
            "model": model,
            "max_tokens": 4096,
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert!(
            result.get("max_tokens").is_none(),
            "{model} should not have max_tokens"
        );
        assert_eq!(
            result["max_completion_tokens"], 4096,
            "{model} should use max_completion_tokens"
        );
    }
}

#[test]
fn test_anthropic_to_openai_non_o_series_keeps_max_tokens() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["max_tokens"], 1024);
    assert!(result.get("max_completion_tokens").is_none());
}

#[test]
fn tool_choice_string_any_maps_to_required() {
    assert_eq!(run_tool_choice(json!("any")), json!("required"));
}

#[test]
fn tool_choice_string_auto_and_none_pass_through() {
    assert_eq!(run_tool_choice(json!("auto")), json!("auto"));
    assert_eq!(run_tool_choice(json!("none")), json!("none"));
}

#[test]
fn tool_choice_object_any_maps_to_required() {
    assert_eq!(run_tool_choice(json!({"type": "any"})), json!("required"));
}

#[test]
fn tool_choice_object_auto_and_none_collapse_to_string() {
    assert_eq!(run_tool_choice(json!({"type": "auto"})), json!("auto"));
    assert_eq!(run_tool_choice(json!({"type": "none"})), json!("none"));
}

#[test]
fn tool_choice_forced_tool_maps_to_nested_function_selector() {
    // Anthropic {"type":"tool","name":"X"} must become OpenAI Chat
    // {"type":"function","function":{"name":"X"}} — the *nested* form, not
    // the flat Responses-API form.
    assert_eq!(
        run_tool_choice(json!({"type": "tool", "name": "search"})),
        json!({"type": "function", "function": {"name": "search"}}),
    );
}
