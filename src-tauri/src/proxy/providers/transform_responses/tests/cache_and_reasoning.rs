use super::*;

#[test]
fn test_model_passthrough() {
    let input = json!({
        "model": "o3-mini",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["model"], "o3-mini");
}

#[test]
fn test_anthropic_to_responses_with_cache_key() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, Some("my-provider-id"), false, false).unwrap();
    assert_eq!(result["prompt_cache_key"], "my-provider-id");
}

#[test]
fn test_anthropic_to_responses_strip_cache_control_on_tools() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Weather?"}],
        "tools": [{
            "name": "get_weather",
            "description": "Get weather",
            "input_schema": {"type": "object"},
            "cache_control": {"type": "ephemeral"}
        }]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert!(result["tools"][0].get("cache_control").is_none());
}

#[test]
fn test_anthropic_to_responses_strip_cache_control_on_text() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{
            "role": "user",
            "content": [
                {"type": "text", "text": "Hello", "cache_control": {"type": "ephemeral"}}
            ]
        }]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert!(result["input"][0]["content"][0]
        .get("cache_control")
        .is_none());
}

#[test]
fn test_responses_to_anthropic_with_cache_tokens() {
    let input = json!({
        "id": "resp_123",
        "status": "completed",
        "model": "gpt-4o",
        "output": [{
            "type": "message",
            "content": [{"type": "output_text", "text": "Hello!"}]
        }],
        "usage": {
            "input_tokens": 100,
            "output_tokens": 50,
            "input_tokens_details": {
                "cached_tokens": 80
            }
        }
    });

    let result = responses_to_anthropic(input).unwrap();
    // input_tokens(100) 含 cached(80)，转换后 input 应为 fresh = 100 - 80 = 20
    assert_eq!(result["usage"]["input_tokens"], 20);
    assert_eq!(result["usage"]["output_tokens"], 50);
    assert_eq!(result["usage"]["cache_read_input_tokens"], 80);
}

#[test]
fn test_responses_to_anthropic_with_direct_cache_fields() {
    let input = json!({
        "id": "resp_123",
        "status": "completed",
        "model": "gpt-4o",
        "output": [{
            "type": "message",
            "content": [{"type": "output_text", "text": "Hello!"}]
        }],
        "usage": {
            "input_tokens": 100,
            "output_tokens": 50,
            "cache_read_input_tokens": 60,
            "cache_creation_input_tokens": 20
        }
    });

    let result = responses_to_anthropic(input).unwrap();
    // cache_read(60)+cache_creation(20) 均从 input(100) 扣除，fresh = 100 - 60 - 20 = 20
    // 守恒：input(20) + cache_read(60) + cache_creation(20) == 上游 input(100)
    assert_eq!(result["usage"]["input_tokens"], 20);
    assert_eq!(result["usage"]["cache_read_input_tokens"], 60);
    assert_eq!(result["usage"]["cache_creation_input_tokens"], 20);
}

#[test]
fn test_anthropic_to_responses_o_series_uses_max_output_tokens() {
    // Responses API always uses max_output_tokens, even for o-series models
    let input = json!({
        "model": "o3-mini",
        "max_tokens": 4096,
        "messages": [{"role": "user", "content": "Hello"}]
    });
    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["max_output_tokens"], 4096);
    assert!(result.get("max_completion_tokens").is_none());
}

#[test]
fn test_responses_output_config_max_sets_reasoning_xhigh() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "output_config": {"effort": "max"},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["reasoning"]["effort"], "xhigh");
}

#[test]
fn test_responses_output_config_takes_priority_over_thinking() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "output_config": {"effort": "low"},
        "thinking": {"type": "adaptive"},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["reasoning"]["effort"], "low");
}

#[test]
fn test_responses_thinking_enabled_small_budget_sets_reasoning_low() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "thinking": {"type": "enabled", "budget_tokens": 2048},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["reasoning"]["effort"], "low");
}

#[test]
fn test_responses_thinking_enabled_medium_budget_sets_reasoning_medium() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "thinking": {"type": "enabled", "budget_tokens": 8000},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["reasoning"]["effort"], "medium");
}

#[test]
fn test_responses_thinking_enabled_large_budget_sets_reasoning_high() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "thinking": {"type": "enabled", "budget_tokens": 32000},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["reasoning"]["effort"], "high");
}

#[test]
fn test_responses_thinking_adaptive_sets_reasoning_xhigh() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "thinking": {"type": "adaptive"},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["reasoning"]["effort"], "xhigh");
}

#[test]
fn test_responses_non_reasoning_model_no_reasoning() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "thinking": {"type": "enabled", "budget_tokens": 2048},
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert!(result.get("reasoning").is_none());
}
