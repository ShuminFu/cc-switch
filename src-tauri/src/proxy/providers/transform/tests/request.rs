use super::*;

#[test]
fn test_anthropic_to_openai_simple() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["model"], "claude-3-opus");
    assert_eq!(result["max_tokens"], 1024);
    assert_eq!(result["messages"][0]["role"], "user");
    assert_eq!(result["messages"][0]["content"], "Hello");
}

#[test]
fn test_anthropic_to_openai_with_system() {
    let input = json!({
        "model": "claude-3-sonnet",
        "max_tokens": 1024,
        "system": "You are a helpful assistant.",
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(
        result["messages"][0]["content"],
        "You are a helpful assistant."
    );
    assert_eq!(result["messages"][1]["role"], "user");
}

#[test]
fn test_anthropic_to_openai_strips_leading_billing_header_from_system_string() {
    let input = json!({
        "model": "claude-3-sonnet",
        "max_tokens": 1024,
        "system": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n\nYou are a helpful assistant.",
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(
        result["messages"][0]["content"],
        "You are a helpful assistant."
    );
    assert_eq!(result["messages"][1]["role"], "user");
}

#[test]
fn test_anthropic_to_openai_strips_billing_header_from_system_array_parts() {
    let input = json!({
        "model": "claude-3-sonnet",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n"},
            {"type": "text", "text": "Stable prompt"}
        ],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(result["messages"][0]["content"], "Stable prompt");
    assert_eq!(result["messages"][1]["role"], "user");
}

#[test]
fn test_anthropic_to_openai_preserves_prompt_after_billing_header_in_same_part() {
    let input = json!({
        "model": "claude-3-sonnet",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n\nStable prompt part 1"},
            {"type": "text", "text": "Stable prompt part 2"}
        ],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(
        result["messages"][0]["content"],
        "Stable prompt part 1\nStable prompt part 2"
    );
    assert_eq!(result["messages"][1]["role"], "user");
}

#[test]
fn test_anthropic_to_openai_keeps_non_leading_billing_header_text() {
    let input = json!({
        "model": "claude-3-sonnet",
        "max_tokens": 1024,
        "system": "Keep this literal:\nx-anthropic-billing-header: example",
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(
        result["messages"][0]["content"],
        "Keep this literal:\nx-anthropic-billing-header: example"
    );
}

#[test]
fn test_anthropic_to_openai_with_tools() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "What's the weather?"}],
        "tools": [{
            "name": "get_weather",
            "description": "Get weather info",
            "input_schema": {"type": "object", "properties": {"location": {"type": "string"}}}
        }]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["tools"][0]["type"], "function");
    assert_eq!(result["tools"][0]["function"]["name"], "get_weather");
    assert_eq!(
        result["tools"][0]["function"]["parameters"]["type"],
        json!("object")
    );
    assert_eq!(
        result["tools"][0]["function"]["parameters"]["properties"]["location"]["type"],
        json!("string")
    );
}

#[test]
fn test_anthropic_to_openai_defaults_missing_tool_schema_type() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "What's the weather?"}],
        "tools": [{
            "name": "get_weather",
            "description": "Get weather info",
            "input_schema": {"properties": {"location": {"type": "string"}}}
        }]
    });

    let result = anthropic_to_openai(input).unwrap();
    let parameters = &result["tools"][0]["function"]["parameters"];
    assert_eq!(parameters["type"], json!("object"));
    assert_eq!(
        parameters["properties"]["location"]["type"],
        json!("string")
    );
}

#[test]
fn test_anthropic_to_openai_defaults_empty_tool_schema() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Do work"}],
        "tools": [{"name": "do_work", "input_schema": {}}]
    });

    let result = anthropic_to_openai(input).unwrap();
    let parameters = &result["tools"][0]["function"]["parameters"];
    assert_eq!(parameters, &json!({"type": "object", "properties": {}}));
}

#[test]
fn test_clean_schema_only_defaults_root_to_object() {
    let schema = json!({
        "properties": {
            "nullable_value": {
                "anyOf": [{"type": "string"}, {"type": "null"}]
            },
            "list": {
                "items": {"type": "string"}
            }
        }
    });

    let result = clean_schema(schema);
    assert_eq!(result["type"], json!("object"));
    assert_eq!(
        result["properties"]["nullable_value"],
        json!({"anyOf": [{"type": "string"}, {"type": "null"}]})
    );
    assert_eq!(
        result["properties"]["list"],
        json!({"items": {"type": "string"}})
    );
}

#[test]
fn test_anthropic_to_openai_strips_cache_control_from_merged_system() {
    let input = json!({
        "model": "claude-3-sonnet",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "You are Claude Code.", "cache_control": {"type": "ephemeral"}},
            {"type": "text", "text": "Be concise.", "cache_control": {"type": "ephemeral"}}
        ],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"].as_array().unwrap().len(), 2);
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(
        result["messages"][0]["content"],
        "You are Claude Code.\nBe concise."
    );
    assert!(result["messages"][0].get("cache_control").is_none());
    assert_eq!(result["messages"][1]["role"], "user");
}

#[test]
fn test_anthropic_to_openai_strips_cache_control_from_mixed_system() {
    let input = json!({
        "model": "claude-3-sonnet",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "You are Claude Code.", "cache_control": {"type": "ephemeral"}},
            {"type": "text", "text": "Be concise."}
        ],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(
        result["messages"][0]["content"],
        "You are Claude Code.\nBe concise."
    );
    assert!(result["messages"][0].get("cache_control").is_none());
}

#[test]
fn test_anthropic_to_openai_strips_cache_control_from_conflicting_system() {
    let input = json!({
        "model": "claude-3-sonnet",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "You are Claude Code.", "cache_control": {"type": "ephemeral"}},
            {"type": "text", "text": "Be concise.", "cache_control": {"type": "ephemeral", "ttl": "5m"}}
        ],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(
        result["messages"][0]["content"],
        "You are Claude Code.\nBe concise."
    );
    assert!(result["messages"][0].get("cache_control").is_none());
}

#[test]
fn test_anthropic_to_openai_tool_use() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "text", "text": "Let me check"},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let result = anthropic_to_openai(input).unwrap();
    let msg = &result["messages"][0];
    assert_eq!(msg["role"], "assistant");
    assert!(msg.get("tool_calls").is_some());
    assert_eq!(msg["tool_calls"][0]["id"], "call_123");
    assert!(msg.get("reasoning_content").is_none());
}

#[test]
fn test_anthropic_to_openai_tool_use_preserves_reasoning_content() {
    let input = json!({
        "model": "kimi-k2.6",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "I should call the tool."},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let result = anthropic_to_openai_with_reasoning_content(input, true).unwrap();
    let msg = &result["messages"][0];
    assert_eq!(msg["role"], "assistant");
    assert_eq!(msg["reasoning_content"], "I should call the tool.");
    assert!(msg.get("tool_calls").is_some());
    assert_eq!(msg["tool_calls"][0]["id"], "call_123");
}

#[test]
fn test_anthropic_to_openai_tool_use_injects_placeholder_reasoning_content_when_missing() {
    let input = json!({
        "model": "kimi-k2.6",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let result = anthropic_to_openai_with_reasoning_content(input, true).unwrap();
    let msg = &result["messages"][0];
    assert_eq!(msg["role"], "assistant");
    assert_eq!(msg["reasoning_content"], "tool call");
    assert!(msg.get("tool_calls").is_some());
    assert_eq!(msg["tool_calls"][0]["id"], "call_123");
}

#[test]
fn test_anthropic_to_openai_tool_use_uses_redacted_thinking_placeholder() {
    let input = json!({
        "model": "mimo-v2.5-pro",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "redacted_thinking", "data": "opaque"},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let result = anthropic_to_openai_with_reasoning_content(input, true).unwrap();
    let msg = &result["messages"][0];
    assert_eq!(msg["reasoning_content"], "[redacted thinking]");
    assert_eq!(msg["tool_calls"][0]["id"], "call_123");
}

#[test]
fn test_anthropic_to_openai_does_not_emit_reasoning_content_by_default() {
    let input = json!({
        "model": "gpt-5.4",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "I should call the tool."},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let result = anthropic_to_openai(input).unwrap();
    let msg = &result["messages"][0];
    assert_eq!(msg["role"], "assistant");
    assert!(msg.get("tool_calls").is_some());
    assert!(msg.get("reasoning_content").is_none());
}

#[test]
fn test_anthropic_to_openai_skips_thinking_only_message() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "No visible content yet."}
            ]
        }]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["messages"].as_array().unwrap().len(), 0);
}

#[test]
fn test_anthropic_to_openai_tool_result() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "messages": [{
            "role": "user",
            "content": [
                {"type": "tool_result", "tool_use_id": "call_123", "content": "Sunny, 25°C"}
            ]
        }]
    });

    let result = anthropic_to_openai(input).unwrap();
    let msg = &result["messages"][0];
    assert_eq!(msg["role"], "tool");
    assert_eq!(msg["tool_call_id"], "call_123");
    assert_eq!(msg["content"], "Sunny, 25°C");
}
