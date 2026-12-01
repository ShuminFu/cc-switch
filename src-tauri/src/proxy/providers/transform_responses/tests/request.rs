use super::*;

#[test]
fn test_anthropic_to_responses_simple() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["model"], "gpt-4o");
    assert_eq!(result["max_output_tokens"], 1024);
    assert_eq!(result["input"][0]["role"], "user");
    assert_eq!(result["input"][0]["content"][0]["type"], "input_text");
    assert_eq!(result["input"][0]["content"][0]["text"], "Hello");
    // stop_sequences should not appear
    assert!(result.get("stop_sequences").is_none());
}

#[test]
fn test_anthropic_to_responses_with_system_string() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "system": "You are a helpful assistant.",
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["instructions"], "You are a helpful assistant.");
    // system should not appear in input
    assert_eq!(result["input"].as_array().unwrap().len(), 1);
}

#[test]
fn test_anthropic_to_responses_strips_leading_billing_header_from_system_string() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "system": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n\nYou are a helpful assistant.",
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["instructions"], "You are a helpful assistant.");
}

#[test]
fn test_anthropic_to_responses_strips_billing_header_with_crlf() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "system": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\r\n\r\nYou are a helpful assistant.",
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["instructions"], "You are a helpful assistant.");
}

#[test]
fn test_anthropic_to_responses_keeps_non_leading_billing_header_text() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "system": "Keep this literal:\nx-anthropic-billing-header: example",
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(
        result["instructions"],
        "Keep this literal:\nx-anthropic-billing-header: example"
    );
}

#[test]
fn test_anthropic_to_responses_with_system_array() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "Part 1"},
            {"type": "text", "text": "Part 2"}
        ],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["instructions"], "Part 1\n\nPart 2");
}

#[test]
fn test_anthropic_to_responses_strips_billing_header_from_system_array_parts() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n"},
            {"type": "text", "text": "Stable prompt"}
        ],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["instructions"], "Stable prompt");
}

#[test]
fn test_anthropic_to_responses_preserves_prompt_after_billing_header_in_same_part() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n\nStable prompt part 1"},
            {"type": "text", "text": "Stable prompt part 2"}
        ],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(
        result["instructions"],
        "Stable prompt part 1\n\nStable prompt part 2"
    );
}

#[test]
fn test_anthropic_to_responses_with_tools() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Weather?"}],
        "tools": [{
            "name": "get_weather",
            "description": "Get weather info",
            "input_schema": {"type": "object", "properties": {"location": {"type": "string"}}}
        }]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["tools"][0]["type"], "function");
    assert_eq!(result["tools"][0]["name"], "get_weather");
    assert!(result["tools"][0].get("parameters").is_some());
    assert_eq!(result["tools"][0]["parameters"]["type"], json!("object"));
    assert_eq!(
        result["tools"][0]["parameters"]["properties"]["location"]["type"],
        json!("string")
    );
    // input_schema should not appear
    assert!(result["tools"][0].get("input_schema").is_none());
}

#[test]
fn test_anthropic_to_responses_defaults_missing_tool_schema_type() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Weather?"}],
        "tools": [{
            "name": "get_weather",
            "description": "Get weather info",
            "input_schema": {"properties": {"location": {"type": "string"}}}
        }]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    let parameters = &result["tools"][0]["parameters"];
    assert_eq!(parameters["type"], json!("object"));
    assert_eq!(
        parameters["properties"]["location"]["type"],
        json!("string")
    );
}

#[test]
fn test_anthropic_to_responses_defaults_empty_tool_schema() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Do work"}],
        "tools": [{"name": "do_work", "input_schema": {}}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    let parameters = &result["tools"][0]["parameters"];
    assert_eq!(parameters, &json!({"type": "object", "properties": {}}));
}

#[test]
fn test_anthropic_to_responses_tool_choice_any_to_required() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Weather?"}],
        "tool_choice": {"type": "any"}
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["tool_choice"], "required");
}

#[test]
fn test_anthropic_to_responses_tool_choice_tool_to_function() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Weather?"}],
        "tool_choice": {"type": "tool", "name": "get_weather"}
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    assert_eq!(result["tool_choice"]["type"], "function");
    assert_eq!(result["tool_choice"]["name"], "get_weather");
}

#[test]
fn test_anthropic_to_responses_tool_use_lifting() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "text", "text": "Let me check"},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    let input_arr = result["input"].as_array().unwrap();

    // Should produce: assistant message (text) + function_call item
    assert_eq!(input_arr.len(), 2);

    // First: assistant message with output_text
    assert_eq!(input_arr[0]["role"], "assistant");
    assert_eq!(input_arr[0]["content"][0]["type"], "output_text");
    assert_eq!(input_arr[0]["content"][0]["text"], "Let me check");

    // Second: function_call item (lifted from message)
    assert_eq!(input_arr[1]["type"], "function_call");
    assert_eq!(input_arr[1]["call_id"], "call_123");
    assert_eq!(input_arr[1]["name"], "get_weather");
}

#[test]
fn test_anthropic_to_responses_tool_result_lifting() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{
            "role": "user",
            "content": [
                {"type": "tool_result", "tool_use_id": "call_123", "content": "Sunny, 25°C"}
            ]
        }]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    let input_arr = result["input"].as_array().unwrap();

    // Should produce: function_call_output item (lifted)
    assert_eq!(input_arr.len(), 1);
    assert_eq!(input_arr[0]["type"], "function_call_output");
    assert_eq!(input_arr[0]["call_id"], "call_123");
    assert_eq!(input_arr[0]["output"], "Sunny, 25°C");
}

#[test]
fn test_anthropic_to_responses_tool_result_preserves_blocks_and_error() {
    let input = json!({
        "model":"gpt-5",
        "messages":[{"role":"user","content":[{
            "type":"tool_result",
            "tool_use_id":"call_1",
            "is_error":true,
            "content":[
                {"type":"text","text":"command failed"},
                {"type":"image","source":{"type":"url","url":"https://example.com/error.png"}},
                {"type":"document","title":"trace.pdf","source":{"type":"base64","media_type":"application/pdf","data":"JVBERi0="}}
            ]
        }]}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    let output = result["input"][0]["output"].as_array().unwrap();
    assert_eq!(output[0]["text"], TOOL_RESULT_ERROR_MARKER);
    assert_eq!(
        output[1],
        json!({"type":"input_text","text":"command failed"})
    );
    assert_eq!(output[2]["image_url"], "https://example.com/error.png");
    assert_eq!(output[3]["type"], "input_file");
    assert_eq!(output[3]["filename"], "trace.pdf");
}

#[test]
fn test_anthropic_to_responses_thinking_discarded() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "Let me think..."},
                {"type": "text", "text": "The answer is 42"}
            ]
        }]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    let input_arr = result["input"].as_array().unwrap();

    // thinking should be discarded, only text remains
    assert_eq!(input_arr.len(), 1);
    assert_eq!(input_arr[0]["content"][0]["type"], "output_text");
    assert_eq!(input_arr[0]["content"][0]["text"], "The answer is 42");
}

#[test]
fn test_anthropic_to_responses_image() {
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{
            "role": "user",
            "content": [
                {"type": "text", "text": "What is this?"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "abc123"}}
            ]
        }]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    let content = result["input"][0]["content"].as_array().unwrap();

    assert_eq!(content[0]["type"], "input_text");
    assert_eq!(content[1]["type"], "input_image");
    assert_eq!(content[1]["image_url"], "data:image/png;base64,abc123");
}

#[test]
fn test_anthropic_to_responses_url_image_and_document() {
    let input = json!({
        "model":"gpt-5",
        "messages":[{"role":"user","content":[
            {"type":"image","source":{"type":"url","url":"https://example.com/a.png"}},
            {"type":"document","title":"manual.pdf","source":{"type":"url","url":"https://example.com/manual.pdf"}}
        ]}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();
    let content = result["input"][0]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "input_image");
    assert_eq!(content[0]["image_url"], "https://example.com/a.png");
    assert_eq!(content[1]["type"], "input_file");
    assert_eq!(content[1]["file_url"], "https://example.com/manual.pdf");
    assert_eq!(content[1]["filename"], "manual.pdf");
}
