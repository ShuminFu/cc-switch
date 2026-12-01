use super::*;

#[test]
fn responses_usage_from_anthropic_matches_legacy_oracle() {
    for usage in super::super::super::bridge_common::usage_corpus() {
        assert_eq!(
            serde_json::to_string(&build_responses_usage_from_anthropic(usage.as_ref())).unwrap(),
            serde_json::to_string(&legacy_build_responses_usage_from_anthropic(usage.as_ref()))
                .unwrap(),
            "{usage:?}"
        );
    }
}

// ==================== Request: Responses → Anthropic ====================

#[test]
fn test_request_simple_text() {
    let input = json!({
        "model": "claude-3-5-sonnet",
        "max_output_tokens": 1024,
        "input": [
            { "role": "user", "content": [{ "type": "input_text", "text": "Hello" }] }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(result["model"], "claude-3-5-sonnet");
    assert_eq!(result["max_tokens"], 1024);
    assert_eq!(result["messages"][0]["role"], "user");
    assert_eq!(result["messages"][0]["content"][0]["type"], "text");
    assert_eq!(result["messages"][0]["content"][0]["text"], "Hello");
}

#[test]
fn test_request_missing_max_output_tokens_injects_default() {
    let input = json!({
        "model": "claude",
        "input": [{ "role": "user", "content": "Hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(result["max_tokens"], 4096);
}

#[test]
fn test_request_instructions_to_system() {
    let input = json!({
        "model": "claude",
        "max_output_tokens": 100,
        "instructions": "You are helpful.",
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(result["system"], "You are helpful.");
}

#[test]
fn test_request_system_and_developer_history_are_hoisted() {
    let input = json!({
        "model":"claude",
        "instructions":"base",
        "input":[
            {"role":"system","content":"system history"},
            {"role":"developer","content":[{"type":"input_text","text":"developer history"}]},
            {"role":"user","content":"hi"}
        ]
    });

    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert_eq!(
        result["system"],
        "base\n\nsystem history\n\ndeveloper history"
    );
    assert_eq!(result["messages"].as_array().unwrap().len(), 1);
    assert_eq!(result["messages"][0]["role"], "user");
}

#[test]
fn test_request_no_instructions_no_system() {
    let input = json!({
        "model": "claude",
        "max_output_tokens": 100,
        "input": [{ "role": "user", "content": "hi" }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    assert!(result.get("system").is_none());
}

#[test]
fn test_request_tools_and_filtering() {
    let input = json!({
        "model": "claude",
        "max_output_tokens": 100,
        "input": [{ "role": "user", "content": "hi" }],
        "tools": [
            { "type": "function", "name": "get_weather", "description": "d", "parameters": {"type": "object"} },
            { "type": "web_search" },
            { "type": "custom", "name": "apply_patch" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let tools = result["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["name"], "get_weather");
    assert_eq!(tools[0]["input_schema"]["type"], "object");
    assert!(tools[0].get("parameters").is_none());
    assert_eq!(tools[1]["name"], "apply_patch");
}

#[test]
fn test_request_tool_choice_mapping() {
    // A function tool must be present, else tool_choice is (correctly) dropped.
    let base = |tc: Value| {
        json!({
            "model": "c", "max_output_tokens": 100,
            "input": [{ "role": "user", "content": "hi" }],
            "tools": [{ "type": "function", "name": "x", "parameters": {"type": "object"} }],
            "tool_choice": tc
        })
    };
    assert_eq!(
        responses_request_to_anthropic(base(json!("required")), 4096).unwrap()["tool_choice"],
        json!({"type": "any"})
    );
    assert_eq!(
        responses_request_to_anthropic(base(json!("auto")), 4096).unwrap()["tool_choice"],
        json!({"type": "auto"})
    );
    assert_eq!(
        responses_request_to_anthropic(base(json!({"type": "function", "name": "x"})), 4096)
            .unwrap()["tool_choice"],
        json!({"type": "tool", "name": "x"})
    );
}

#[test]
fn test_request_function_call_renests_into_assistant_tool_use() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "role": "assistant", "content": [{ "type": "output_text", "text": "Let me check" }] },
            { "type": "function_call", "call_id": "call_1", "name": "get_weather", "arguments": "{\"city\":\"Tokyo\"}" },
            { "type": "function_call_output", "call_id": "call_1", "output": "sunny" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    // The assistant-first history is normalized: a synthetic user message is
    // prepended, and the complete assistant tool turn remains intact.
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(messages[1]["content"][0]["type"], "text");
    assert_eq!(messages[1]["content"][1]["type"], "tool_use");
    assert_eq!(messages[1]["content"][1]["id"], "call_1");
    assert_eq!(messages[1]["content"][1]["input"]["city"], "Tokyo");
}

#[test]
fn test_request_function_call_outputs_merge_into_one_user_message() {
    // Consecutive function_call_output items (each paired with a preceding
    // function_call) merge into a single user message of tool_result blocks.
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "{}" },
            { "type": "function_call", "call_id": "c2", "name": "t", "arguments": "{}" },
            { "type": "function_call_output", "call_id": "c1", "output": "A" },
            { "type": "function_call_output", "call_id": "c2", "output": "B" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    // Leading assistant history is normalized with a synthetic leading user.
    let last = messages.last().unwrap();
    assert_eq!(last["role"], "user");
    let content = last["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "tool_result");
    assert_eq!(content[0]["tool_use_id"], "c1");
    assert_eq!(content[0]["content"], "A");
    assert_eq!(content[1]["tool_use_id"], "c2");
}

#[test]
fn test_request_unanswered_trailing_tool_use_is_dropped() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "role": "user", "content": "run it" },
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "{}" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"][0]["text"], "run it");
}

#[test]
fn test_request_partial_parallel_tool_turn_is_dropped_as_a_unit() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "role": "user", "content": "run both" },
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "{}" },
            { "type": "function_call", "call_id": "c2", "name": "t", "arguments": "{}" },
            { "type": "function_call_output", "call_id": "c1", "output": "one" },
            { "role": "user", "content": [{ "type": "input_text", "text": "continue" }] }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    assert!(messages.iter().all(|message| {
        message["content"].as_array().unwrap().iter().all(|block| {
            !matches!(
                block.get("type").and_then(Value::as_str),
                Some("tool_use" | "tool_result")
            )
        })
    }));
    assert_eq!(messages.last().unwrap()["content"][0]["text"], "continue");
}

#[test]
fn test_request_tool_results_precede_user_text() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "role": "user", "content": "run it" },
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "{}" },
            { "role": "user", "content": [{ "type": "input_text", "text": "then explain" }] },
            { "type": "function_call_output", "call_id": "c1", "output": "ok" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let content = result["messages"].as_array().unwrap().last().unwrap()["content"]
        .as_array()
        .unwrap();
    assert_eq!(content[0]["type"], "tool_result");
    assert_eq!(content[0]["tool_use_id"], "c1");
    assert_eq!(content[1]["type"], "text");
    assert_eq!(content[1]["text"], "then explain");
}

#[test]
fn test_request_orphan_tool_result_dropped() {
    // A function_call_output whose matching function_call was dropped (e.g. by
    // compaction) becomes an orphan tool_result; it must be removed so Anthropic
    // does not 400, while the rest of the turn is preserved.
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "type": "function_call_output", "call_id": "ghost", "output": "X" },
            { "role": "user", "content": [{ "type": "input_text", "text": "hello" }] }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    let content = messages[0]["content"].as_array().unwrap();
    // Only the text survives; the orphan tool_result is gone.
    assert_eq!(content.len(), 1);
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[0]["text"], "hello");
}

#[test]
fn test_request_empty_text_blocks_dropped() {
    // An empty/whitespace-only assistant text emitted alongside a tool_use must be
    // filtered out (Anthropic 400s on empty text blocks), keeping the tool_use, and
    // a user turn made up solely of empty text must not leave an empty message.
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "role": "user", "content": [{ "type": "input_text", "text": "hi" }] },
            { "role": "assistant", "content": [{ "type": "output_text", "text": "" }] },
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "{}" },
            { "type": "function_call_output", "call_id": "c1", "output": "ok" },
            { "role": "user", "content": [{ "type": "input_text", "text": "   " }] }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    // Empty assistant text is gone; no message carries an empty text block.
    for msg in messages {
        for block in msg["content"].as_array().unwrap() {
            if block["type"] == "text" {
                assert!(!block["text"].as_str().unwrap().trim().is_empty());
            }
        }
        assert!(!msg["content"].as_array().unwrap().is_empty());
    }
    // The whitespace-only trailing user turn collapsed into the tool_result user message.
    let last = messages.last().unwrap();
    assert_eq!(last["role"], "user");
    assert_eq!(last["content"][0]["type"], "tool_result");
}

#[test]
fn test_request_all_orphan_tool_results_error() {
    // If the entire input is orphan tool_results, dropping them empties the
    // message list and conversion errors (nothing valid to send to Anthropic).
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "type": "function_call_output", "call_id": "c1", "output": "A" },
            { "type": "function_call_output", "call_id": "c2", "output": "B" }
        ]
    });
    assert!(responses_request_to_anthropic(input, 4096).is_err());
}

#[test]
fn test_request_paired_tool_result_kept() {
    // A tool_result whose function_call is present survives the orphan guard.
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "{}" },
            { "type": "function_call_output", "call_id": "c1", "output": "ok" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    let last = messages.last().unwrap();
    assert_eq!(last["role"], "user");
    assert_eq!(last["content"][0]["type"], "tool_result");
    assert_eq!(last["content"][0]["tool_use_id"], "c1");
}

#[test]
fn test_request_empty_arguments_parses_to_empty_object() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "type": "function_call", "call_id": "c1", "name": "t", "arguments": "" },
            { "type": "function_call_output", "call_id": "c1", "output": "ok" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    // function_call at the head → a synthetic user is prepended, tool_use is in the second assistant message.
    assert_eq!(result["messages"][1]["content"][0]["input"], json!({}));
}

#[test]
fn test_request_invalid_or_non_object_arguments_error() {
    for arguments in ["{broken", "[1,2]"] {
        let input = json!({
            "model":"c",
            "input":[
                {"type":"function_call","call_id":"c1","name":"t","arguments":arguments},
                {"type":"function_call_output","call_id":"c1","output":"ok"}
            ]
        });
        assert!(matches!(
            responses_request_to_anthropic(input, 4096),
            Err(ProxyError::InvalidRequest(_))
        ));
    }
}

#[test]
fn test_request_drops_incomplete_tool_call_and_orphaned_output() {
    let input = json!({
        "model":"c",
        "input":[
            {"role":"user","content":[{"type":"input_text","text":"run it"}]},
            {
                "type":"function_call",
                "call_id":"c1",
                "name":"exec",
                "arguments":"{\"cmd\":",
                "status":"incomplete"
            },
            {"type":"function_call_output","call_id":"c1","output":"never ran"}
        ]
    });

    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let serialized = result["messages"].to_string();
    assert!(!serialized.contains("tool_use"));
    assert!(!serialized.contains("tool_result"));
    assert!(serialized.contains("run it"));
}

#[test]
fn test_request_image_data_url() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [{
            "role": "user",
            "content": [
                { "type": "input_text", "text": "what?" },
                { "type": "input_image", "image_url": "data:image/png;base64,abc123" }
            ]
        }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let content = result["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["source"]["type"], "base64");
    assert_eq!(content[1]["source"]["media_type"], "image/png");
    assert_eq!(content[1]["source"]["data"], "abc123");
}

#[test]
fn test_request_top_level_content_items() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [
            { "type": "input_text", "text": "what?" },
            { "type": "input_image", "image_url": "data:image/png;base64,abc123" }
        ]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let messages = result["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    let content = messages[0]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[0]["text"], "what?");
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["source"]["type"], "base64");
    assert_eq!(content[1]["source"]["data"], "abc123");
}

#[test]
fn test_request_image_http_url() {
    let input = json!({
        "model": "c",
        "max_output_tokens": 100,
        "input": [{
            "role": "user",
            "content": [{ "type": "input_image", "image_url": "https://x/y.png" }]
        }]
    });
    let result = responses_request_to_anthropic(input, 4096).unwrap();
    let block = &result["messages"][0]["content"][0];
    assert_eq!(block["type"], "image");
    assert_eq!(block["source"]["type"], "url");
    assert_eq!(block["source"]["url"], "https://x/y.png");
}
