use super::*;

// ==================== Usage Field Robustness Tests ====================

#[test]
fn test_build_usage_from_null_parameter() {
    let result = build_anthropic_usage_from_responses(None);
    assert_eq!(result["input_tokens"], json!(0));
    assert_eq!(result["output_tokens"], json!(0));
}

#[test]
fn test_build_usage_from_null_json_value() {
    let result = build_anthropic_usage_from_responses(Some(&json!(null)));
    assert_eq!(result["input_tokens"], json!(0));
    assert_eq!(result["output_tokens"], json!(0));
}

#[test]
fn test_build_usage_from_empty_object() {
    let result = build_anthropic_usage_from_responses(Some(&json!({})));
    assert_eq!(result["input_tokens"], json!(0));
    assert_eq!(result["output_tokens"], json!(0));
}

#[test]
fn test_build_usage_from_partial_input_only() {
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "input_tokens": 100
    })));
    assert_eq!(result["input_tokens"], json!(100));
    assert_eq!(result["output_tokens"], json!(0));
}

#[test]
fn test_build_usage_from_partial_output_only() {
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "output_tokens": 50
    })));
    assert_eq!(result["input_tokens"], json!(0));
    assert_eq!(result["output_tokens"], json!(50));
}

#[test]
fn test_build_usage_with_openai_field_names() {
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "prompt_tokens": 120,
        "completion_tokens": 45
    })));
    assert_eq!(result["input_tokens"], json!(120));
    assert_eq!(result["output_tokens"], json!(45));
}

#[test]
fn test_build_usage_anthropic_names_precedence() {
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "input_tokens": 100,
        "prompt_tokens": 120,
        "output_tokens": 50,
        "completion_tokens": 45
    })));
    assert_eq!(result["input_tokens"], json!(100)); // Anthropic name takes precedence
    assert_eq!(result["output_tokens"], json!(50)); // Anthropic name takes precedence
}

#[test]
fn test_build_usage_cache_tokens_from_nested_details() {
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "input_tokens": 100,
        "output_tokens": 50,
        "input_tokens_details": {
            "cached_tokens": 80
        }
    })));
    // input_tokens(100) 含 nested cached(80)，转换后 input 应为 fresh = 100 - 80 = 20
    assert_eq!(result["input_tokens"], json!(20));
    assert_eq!(result["output_tokens"], json!(50));
    assert_eq!(result["cache_read_input_tokens"], json!(80));
}

#[test]
fn test_build_usage_cache_write_tokens_from_nested_details() {
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "input_tokens": 100,
        "output_tokens": 10,
        "input_tokens_details": {
            "cached_tokens": 30,
            "cache_write_tokens": 20
        }
    })));
    assert_eq!(result["input_tokens"], json!(50));
    assert_eq!(result["cache_read_input_tokens"], json!(30));
    assert_eq!(result["cache_creation_input_tokens"], json!(20));
}

#[test]
fn test_build_usage_cache_tokens_direct_override() {
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "input_tokens": 100,
        "output_tokens": 50,
        "input_tokens_details": {
            "cached_tokens": 80
        },
        "cache_read_input_tokens": 100
    })));
    // 直传 cache_read(100) 优先于 nested(80)；input(100) - 100 = 0（fresh）
    assert_eq!(result["input_tokens"], json!(0));
    assert_eq!(result["cache_read_input_tokens"], json!(100)); // Direct field overrides nested
}

#[test]
fn test_build_usage_clamps_input_when_cache_exceeds_input() {
    // input(100) < cache_read(60)+cache_creation(50)=110：saturating 钳到 0，防下溢。
    // 钉桩：阻止未来把 saturating_sub 误改成普通减法(debug panic / release wrap)。
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "input_tokens": 100,
        "output_tokens": 10,
        "cache_read_input_tokens": 60,
        "cache_creation_input_tokens": 50
    })));
    assert_eq!(result["input_tokens"], json!(0));
    assert_eq!(result["cache_read_input_tokens"], json!(60));
    assert_eq!(result["cache_creation_input_tokens"], json!(50));
}

#[test]
fn test_build_usage_cache_tokens_without_input_output() {
    let result = build_anthropic_usage_from_responses(Some(&json!({
        "cache_read_input_tokens": 60,
        "cache_creation_input_tokens": 20
    })));
    assert_eq!(result["input_tokens"], json!(0));
    assert_eq!(result["output_tokens"], json!(0));
    assert_eq!(result["cache_read_input_tokens"], json!(60));
    assert_eq!(result["cache_creation_input_tokens"], json!(20));
}
