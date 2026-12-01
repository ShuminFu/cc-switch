use super::*;

#[test]
fn anthropic_to_gemini_maps_system_and_messages() {
    let input = json!({
        "model": "gemini-2.5-pro",
        "max_tokens": 128,
        "system": "You are helpful.",
        "messages": [
            { "role": "user", "content": "Hello" }
        ]
    });

    let result = anthropic_to_gemini(input).unwrap();
    assert_eq!(
        result["systemInstruction"]["parts"][0]["text"],
        "You are helpful."
    );
    assert_eq!(result["contents"][0]["role"], "user");
    assert_eq!(result["contents"][0]["parts"][0]["text"], "Hello");
    assert_eq!(result["generationConfig"]["maxOutputTokens"], 128);
}

#[test]
fn anthropic_to_gemini_merges_system_messages_into_system_instruction() {
    let input = json!({
        "model": "gemini-3-pro",
        "system": [{ "type": "text", "text": "Top level system." }],
        "messages": [
            { "role": "system", "content": "Message system." },
            {
                "role": "system",
                "content": [{ "type": "text", "text": "Block system." }]
            },
            { "role": "user", "content": "Hello" }
        ]
    });

    let result = anthropic_to_gemini(input).unwrap();

    assert_eq!(
        result["systemInstruction"]["parts"][0]["text"],
        "Top level system.\n\nMessage system.\n\nBlock system."
    );
    assert_eq!(result["contents"].as_array().unwrap().len(), 1);
    assert_eq!(result["contents"][0]["role"], "user");
    assert_eq!(result["contents"][0]["parts"][0]["text"], "Hello");
}

#[test]
fn anthropic_to_gemini_maps_tools_and_tool_results() {
    let input = json!({
        "messages": [
            {
                "role": "assistant",
                "content": [
                    { "type": "tool_use", "id": "call_1", "name": "get_weather", "input": { "city": "Tokyo" } }
                ]
            },
            {
                "role": "user",
                "content": [
                    { "type": "tool_result", "tool_use_id": "call_1", "content": "Sunny" }
                ]
            }
        ],
        "tools": [
            {
                "name": "get_weather",
                "description": "Weather lookup",
                "input_schema": { "type": "object", "properties": { "city": { "type": "string" } } }
            }
        ],
        "tool_choice": { "type": "tool", "name": "get_weather" }
    });

    let result = anthropic_to_gemini(input).unwrap();
    assert_eq!(
        result["tools"][0]["functionDeclarations"][0]["name"],
        "get_weather"
    );
    assert!(result["tools"][0]["functionDeclarations"][0]
        .get("parameters")
        .is_some());
    assert_eq!(
        result["contents"][0]["parts"][0]["functionCall"]["name"],
        "get_weather"
    );
    assert_eq!(
        result["contents"][1]["parts"][0]["functionResponse"]["name"],
        "get_weather"
    );
    assert_eq!(
        result["toolConfig"]["functionCallingConfig"]["allowedFunctionNames"][0],
        "get_weather"
    );
}

#[test]
fn anthropic_to_gemini_resolves_tool_result_name_from_shadow_content() {
    let store = GeminiShadowStore::with_limits(8, 4);
    store.record_assistant_turn(
        "provider-a",
        "session-1",
        json!({
            "parts": [{
                "functionCall": {
                    "id": "call_1",
                    "name": "get_weather",
                    "args": { "city": "Tokyo" }
                }
            }]
        }),
        vec![],
    );

    let input = json!({
        "messages": [
            {
                "role": "user",
                "content": [
                    { "type": "tool_result", "tool_use_id": "call_1", "content": "Sunny" }
                ]
            }
        ]
    });

    let result =
        anthropic_to_gemini_with_shadow(input, Some(&store), Some("provider-a"), Some("session-1"))
            .unwrap();

    assert_eq!(
        result["contents"][0]["parts"][0]["functionResponse"]["name"],
        "get_weather"
    );
}

#[test]
fn anthropic_to_gemini_rejects_tool_result_without_resolvable_name() {
    let input = json!({
        "messages": [
            {
                "role": "user",
                "content": [
                    { "type": "tool_result", "tool_use_id": "call_1", "content": "Sunny" }
                ]
            }
        ]
    });

    let error = anthropic_to_gemini(input).unwrap_err();
    assert!(error
        .to_string()
        .contains("Unable to resolve Gemini functionResponse.name"));
}

#[test]
fn anthropic_to_gemini_uses_parameters_json_schema_for_rich_tool_schema() {
    let input = json!({
        "tools": [
            {
                "name": "search",
                "description": "Search data",
                "input_schema": {
                    "$schema": "https://json-schema.org/draft/2020-12/schema",
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            }
        ]
    });

    let result = anthropic_to_gemini(input).unwrap();
    let declaration = &result["tools"][0]["functionDeclarations"][0];

    assert!(declaration.get("parameters").is_none());
    assert!(declaration.get("parametersJsonSchema").is_some());
    assert!(declaration["parametersJsonSchema"].get("$schema").is_none());
    assert_eq!(
        declaration["parametersJsonSchema"]["additionalProperties"],
        false
    );
}

#[test]
fn gemini_to_anthropic_maps_text_and_usage() {
    let input = json!({
        "responseId": "resp_1",
        "modelVersion": "gemini-2.5-pro",
        "candidates": [{
            "finishReason": "STOP",
            "content": {
                "parts": [{ "text": "Hello from Gemini" }]
            }
        }],
        "usageMetadata": {
            "promptTokenCount": 12,
            "totalTokenCount": 20,
            "cachedContentTokenCount": 3
        }
    });

    let result = gemini_to_anthropic(input).unwrap();
    assert_eq!(result["id"], "resp_1");
    assert_eq!(result["content"][0]["type"], "text");
    assert_eq!(result["content"][0]["text"], "Hello from Gemini");
    assert_eq!(result["stop_reason"], "end_turn");
    // input_tokens = promptTokenCount(12) - cachedContentTokenCount(3) = 9（fresh input）。
    // Gemini 的 promptTokenCount 含缓存命中，但 Anthropic 语义要求 input 不含 cache、
    // cache_read 单列；二者相加(9+3)=总输入 12。扣减避免本路径以 app_type=claude
    // 记账时把缓存 token 双重计费。
    assert_eq!(result["usage"]["input_tokens"], 9);
    assert_eq!(result["usage"]["output_tokens"], 8);
    assert_eq!(result["usage"]["cache_read_input_tokens"], 3);
}

#[test]
fn gemini_to_anthropic_maps_function_calls_to_tool_use() {
    let input = json!({
        "responseId": "resp_2",
        "modelVersion": "gemini-2.5-pro",
        "candidates": [{
            "finishReason": "STOP",
            "content": {
                "parts": [{
                    "functionCall": {
                        "id": "call_1",
                        "name": "get_weather",
                        "args": { "city": "Tokyo" }
                    }
                }]
            }
        }],
        "usageMetadata": {
            "promptTokenCount": 10,
            "totalTokenCount": 15
        }
    });

    let result = gemini_to_anthropic(input).unwrap();
    assert_eq!(result["content"][0]["type"], "tool_use");
    assert_eq!(result["content"][0]["id"], "call_1");
    assert_eq!(result["stop_reason"], "tool_use");
}

#[test]
fn gemini_to_anthropic_rectifies_tool_args_from_schema_hints() {
    let input = json!({
        "responseId": "resp_2",
        "modelVersion": "gemini-2.5-pro",
        "candidates": [{
            "finishReason": "STOP",
            "content": {
                "parts": [{
                    "functionCall": {
                        "id": "call_1",
                        "name": "Skill",
                        "args": {
                            "name": "git-commit",
                            "parameters": {
                                "args": ["详细分析内容 编写提交信息 分多次提交代码"]
                            }
                        }
                    }
                }]
            }
        }]
    });
    let hints = extract_anthropic_tool_schema_hints(&json!({
        "tools": [{
            "name": "Skill",
            "input_schema": {
                "type": "object",
                "properties": {
                    "skill": { "type": "string" },
                    "args": { "type": "string" }
                },
                "required": ["skill"]
            }
        }]
    }));

    let result =
        gemini_to_anthropic_with_shadow_and_hints(input, None, None, None, Some(&hints)).unwrap();

    assert_eq!(result["content"][0]["input"]["skill"], "git-commit");
    assert_eq!(
        result["content"][0]["input"]["args"],
        "详细分析内容 编写提交信息 分多次提交代码"
    );
    assert!(result["content"][0]["input"].get("name").is_none());
    assert!(result["content"][0]["input"].get("parameters").is_none());
}

#[test]
fn gemini_to_anthropic_preserves_legitimate_parameters_arg() {
    let input = json!({
        "responseId": "resp_params",
        "modelVersion": "gemini-2.5-pro",
        "candidates": [{
            "finishReason": "STOP",
            "content": {
                "parts": [{
                    "functionCall": {
                        "id": "call_1",
                        "name": "ConfigTool",
                        "args": {
                            "parameters": {
                                "mode": "safe",
                                "retries": 2
                            }
                        }
                    }
                }]
            }
        }]
    });
    let hints = extract_anthropic_tool_schema_hints(&json!({
        "tools": [{
            "name": "ConfigTool",
            "input_schema": {
                "type": "object",
                "properties": {
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "mode": { "type": "string" },
                            "retries": { "type": "integer" }
                        }
                    }
                },
                "required": ["parameters"]
            }
        }]
    }));

    let result =
        gemini_to_anthropic_with_shadow_and_hints(input, None, None, None, Some(&hints)).unwrap();

    assert_eq!(result["content"][0]["input"]["parameters"]["mode"], "safe");
    assert_eq!(result["content"][0]["input"]["parameters"]["retries"], 2);
}

#[test]
fn gemini_to_anthropic_maps_blocked_prompt_to_refusal() {
    let input = json!({
        "responseId": "resp_3",
        "modelVersion": "gemini-2.5-flash",
        "promptFeedback": { "blockReason": "SAFETY" },
        "usageMetadata": {
            "promptTokenCount": 4,
            "totalTokenCount": 4
        }
    });

    let result = gemini_to_anthropic(input).unwrap();
    assert_eq!(result["stop_reason"], "refusal");
    assert_eq!(result["content"][0]["type"], "text");
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("SAFETY"));
}
