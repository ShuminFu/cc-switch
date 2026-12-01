use super::*;

// === classify_request 测试 ===

#[test]
fn test_classify_user_text_message() {
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [
            {"role": "user", "content": "Hello, please help me write some code"}
        ]
    });
    let result = classify_request(&body, false, true, false);
    assert_eq!(result.initiator, "user");
    assert!(!result.is_compact);
}

#[test]
fn test_classify_user_text_array_message() {
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": "Please explain this code"}
            ]}
        ]
    });
    let result = classify_request(&body, false, true, false);
    assert_eq!(result.initiator, "user");
}

#[test]
fn test_classify_tool_result_only() {
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "tools": [{"name": "Read", "description": "Read a file", "input_schema": {}}],
        "messages": [
            {"role": "user", "content": "Read the file"},
            {"role": "assistant", "content": [
                {"type": "text", "text": "I'll read that file."},
                {"type": "tool_use", "id": "toolu_123", "name": "Read", "input": {"path": "/tmp/test.rs"}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_123", "content": "file contents here"}
            ]}
        ]
    });
    let result = classify_request(&body, true, true, false);
    assert_eq!(result.initiator, "agent");
    assert!(!result.is_warmup);
}

#[test]
fn test_classify_tool_result_with_text_block() {
    // tool_result + text block（skill/edit hook/plan follow-up 的常见形态）
    // 含有 tool_result → 视为工具续写 → agent
    // 与 copilot-api 的 merge-then-classify 效果对齐
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_123", "content": "file contents"},
                {"type": "text", "text": "Now please refactor this code"}
            ]}
        ]
    });
    let result = classify_request(&body, false, true, false);
    assert_eq!(result.initiator, "agent");
}

#[test]
fn test_classify_empty_messages() {
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": []
    });
    let result = classify_request(&body, false, true, false);
    assert_eq!(result.initiator, "user");
}

#[test]
fn test_classify_no_messages() {
    let body = json!({"model": "claude-sonnet-4-20250514"});
    let result = classify_request(&body, false, true, false);
    assert_eq!(result.initiator, "user");
}

#[test]
fn test_classify_compact_request_system_prompt() {
    // compact 通过 system prompt 强特征检测
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "system": "You are a helpful AI assistant tasked with summarizing conversations. Please create a summary.",
        "messages": [
            {"role": "user", "content": "Here is the conversation history to summarize..."}
        ]
    });
    let result = classify_request(&body, false, true, false);
    assert_eq!(result.initiator, "agent");
    assert!(result.is_compact);
}

#[test]
fn test_classify_compact_request_critical_marker() {
    // compact 通过 CRITICAL 机器指令检测
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": "CRITICAL: Respond with TEXT ONLY. Do NOT call any tools. Summarize the conversation."}
            ]}
        ]
    });
    let result = classify_request(&body, false, true, false);
    assert_eq!(result.initiator, "agent");
    assert!(result.is_compact);
}

#[test]
fn test_classify_compact_disabled_by_config() {
    // compact_detection=false 时，即使内容匹配也不标记为 compact
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "system": "You are a helpful AI assistant tasked with summarizing conversations.",
        "messages": [
            {"role": "user", "content": "Summarize"}
        ]
    });
    let result = classify_request(&body, false, false, false); // compact_detection=false
    assert_eq!(result.initiator, "user"); // 不被标记为 agent
    assert!(!result.is_compact);
}

#[test]
fn test_no_false_positive_on_user_summarize_request() {
    // P1 修复验证：用户手动输入 "summarize the conversation" 不应被误判为 compact
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [
            {"role": "user", "content": "Please summarize the conversation so far into a concise summary."}
        ]
    });
    let result = classify_request(&body, false, true, false);
    // 没有 system prompt 强特征，也没有 CRITICAL 指令 → 不是 compact → user
    assert_eq!(result.initiator, "user");
    assert!(!result.is_compact);
}

// === warmup 测试（与参考实现对齐） ===

#[test]
fn test_warmup_with_anthropic_beta_no_tools() {
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [
            {"role": "user", "content": "Hello"}
        ]
    });
    // has_anthropic_beta=true, 无 tools → warmup
    let result = classify_request(&body, true, true, false);
    assert!(result.is_warmup);
}

#[test]
fn test_not_warmup_without_anthropic_beta() {
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [
            {"role": "user", "content": "Hello"}
        ]
    });
    // has_anthropic_beta=false → 不是 warmup
    let result = classify_request(&body, false, true, false);
    assert!(!result.is_warmup);
}

#[test]
fn test_not_warmup_with_tools() {
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "tools": [{"name": "Read", "description": "Read a file", "input_schema": {}}],
        "messages": [
            {"role": "user", "content": "Hello"}
        ]
    });
    // 有 tools → 不是 warmup（即使有 anthropic-beta）
    let result = classify_request(&body, true, true, false);
    assert!(!result.is_warmup);
}

#[test]
fn test_not_warmup_when_agent() {
    // tool_result → agent → 不判定 warmup
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_123", "content": "ok"}
            ]}
        ]
    });
    let result = classify_request(&body, true, true, false);
    assert_eq!(result.initiator, "agent");
    assert!(!result.is_warmup);
}

// === merge_tool_results 测试 ===

#[test]
fn test_merge_intra_message_tool_result_text() {
    // 核心场景：消息内部 tool_result + text → text 被吸收进 tool_result
    let body = json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "file contents"},
                {"type": "text", "text": "skill output here"}
            ]}
        ]
    });
    let result = merge_tool_results(body);
    let content = result["messages"][0]["content"].as_array().unwrap();
    // 应只剩 1 个 tool_result block（text 被吸收）
    assert_eq!(content.len(), 1);
    assert_eq!(content[0]["type"], "tool_result");
    // tool_result 的 content 应包含原始内容 + 吸收的 text
    let tr_content = content[0]["content"].as_str().unwrap();
    assert!(tr_content.contains("file contents"));
    assert!(tr_content.contains("skill output here"));
}

#[test]
fn test_merge_intra_message_equal_count() {
    // 数量相等：一一对应合并
    let body = json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "result1"},
                {"type": "text", "text": "text1"},
                {"type": "tool_result", "tool_use_id": "t2", "content": "result2"},
                {"type": "text", "text": "text2"}
            ]}
        ]
    });
    let result = merge_tool_results(body);
    let content = result["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert!(content[0]["content"].as_str().unwrap().contains("text1"));
    assert!(content[1]["content"].as_str().unwrap().contains("text2"));
}

#[test]
fn test_merge_intra_message_empty_text_ignored() {
    // 空 text block 不追加内容
    let body = json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "result"},
                {"type": "text", "text": ""}
            ]}
        ]
    });
    let result = merge_tool_results(body);
    let content = result["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content.len(), 1);
    // 空 text 不改变原始 content
    assert_eq!(content[0]["content"], "result");
}

#[test]
fn test_merge_intra_skips_other_block_types() {
    // 有非 tool_result/text 的 block → 跳过整条消息
    let body = json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "result"},
                {"type": "image", "source": {"data": "..."}},
                {"type": "text", "text": "caption"}
            ]}
        ]
    });
    let result = merge_tool_results(body);
    let content = result["messages"][0]["content"].as_array().unwrap();
    // 未合并，保持原样 3 个 block
    assert_eq!(content.len(), 3);
}

#[test]
fn test_merge_cross_message_consecutive() {
    // 跨消息合并：连续 tool_result-only 用户消息
    let body = json!({
        "messages": [
            {"role": "user", "content": "Read files"},
            {"role": "assistant", "content": [
                {"type": "tool_use", "id": "t1", "name": "Read", "input": {}},
                {"type": "tool_use", "id": "t2", "name": "Read", "input": {}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "file1"}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t2", "content": "file2"}
            ]}
        ]
    });
    let result = merge_tool_results(body);
    let messages = result["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    let merged_content = messages[2]["content"].as_array().unwrap();
    assert_eq!(merged_content.len(), 2);
}

#[test]
fn test_merge_does_not_affect_normal_messages() {
    let body = json!({
        "messages": [
            {"role": "user", "content": "Hello"},
            {"role": "assistant", "content": "Hi!"},
            {"role": "user", "content": "How are you?"}
        ]
    });
    let result = merge_tool_results(body.clone());
    assert_eq!(result["messages"], body["messages"]);
}
