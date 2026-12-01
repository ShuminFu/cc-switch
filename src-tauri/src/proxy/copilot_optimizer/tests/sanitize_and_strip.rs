use super::*;

// === sanitize_orphan_tool_results 测试 ===

#[test]
fn test_sanitize_orphan_tool_results_converts_orphans() {
    let body = json!({
        "messages": [
            {"role": "user", "content": "Help me"},
            {"role": "assistant", "content": [
                {"type": "tool_use", "id": "tool_1", "name": "read_file", "input": {}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "tool_1", "content": "file contents"},
                {"type": "tool_result", "tool_use_id": "tool_orphan", "content": "orphan data"}
            ]}
        ]
    });
    let result = sanitize_orphan_tool_results(body);
    let msgs = result["messages"].as_array().unwrap();
    let last_content = msgs[2]["content"].as_array().unwrap();
    // tool_1 保留为 tool_result
    assert_eq!(last_content[0]["type"], "tool_result");
    // tool_orphan 转为 text
    assert_eq!(last_content[1]["type"], "text");
    assert!(last_content[1]["text"]
        .as_str()
        .unwrap()
        .contains("tool_orphan"));
}

#[test]
fn test_sanitize_orphan_tool_results_no_orphans() {
    let body = json!({
        "messages": [
            {"role": "assistant", "content": [
                {"type": "tool_use", "id": "tool_1", "name": "read_file", "input": {}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "tool_1", "content": "ok"}
            ]}
        ]
    });
    let result = sanitize_orphan_tool_results(body.clone());
    // 无孤立 tool_result，不应有变化
    assert_eq!(result["messages"][1]["content"][0]["type"], "tool_result");
}

#[test]
fn test_sanitize_orphan_non_adjacent_assistant_tool_use_is_orphan() {
    // tool_use 在更早的 assistant 中，但 tool_result 的紧邻上一条是另一个 assistant
    // → 对 Anthropic 协议来说这个 tool_result 是 orphan
    let body = json!({
        "messages": [
            {"role": "user", "content": "step 1"},
            {"role": "assistant", "content": [
                {"type": "tool_use", "id": "old_tool", "name": "search", "input": {}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "old_tool", "content": "found it"}
            ]},
            {"role": "assistant", "content": [
                {"type": "text", "text": "OK, now let me think..."}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "old_tool", "content": "stale ref"}
            ]}
        ]
    });
    let result = sanitize_orphan_tool_results(body);
    let msgs = result["messages"].as_array().unwrap();
    // messages[2]: 紧邻 assistant 有 old_tool → 保留
    assert_eq!(msgs[2]["content"][0]["type"], "tool_result");
    // messages[4]: 紧邻 assistant 无 tool_use → orphan → text
    assert_eq!(msgs[4]["content"][0]["type"], "text");
}

#[test]
fn test_sanitize_orphan_prev_not_assistant() {
    // tool_result 紧邻上一条是 user（非 assistant）→ 全部 orphan
    let body = json!({
        "messages": [
            {"role": "user", "content": "first"},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "data"}
            ]}
        ]
    });
    let result = sanitize_orphan_tool_results(body);
    assert_eq!(result["messages"][1]["content"][0]["type"], "text");
}

/// 关键场景：orphan tool_result（上下文压缩丢失了紧邻 tool_use）
/// 在分类时仍应被视为 agent continuation，不能因为后续的 sanitize
/// 将其转为 text 而变成 user 请求。
///
/// 这个测试验证 classify_request 在原始（未 sanitize）的 body 上
/// 正确识别 orphan tool_result 为 agent。
#[test]
fn test_orphan_tool_result_classified_as_agent_before_sanitize() {
    // 场景：最后一条 user 消息全是 tool_result，但紧邻的 assistant
    // 消息里没有对应的 tool_use（因上下文压缩丢失了）
    let body = json!({
        "messages": [
            {"role": "assistant", "content": "I'll help you with that."},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "orphan_tool_1", "content": "file contents here"},
                {"type": "tool_result", "tool_use_id": "orphan_tool_2", "content": "another result"}
            ]}
        ]
    });
    // 在原始 body 上分类 → 全是 tool_result → agent
    let classification = classify_request(&body, false, false, false);
    assert_eq!(classification.initiator, "agent");

    // sanitize 后 → tool_result 变为 text → 如果再分类就会变成 user
    let sanitized = sanitize_orphan_tool_results(body);
    let classification_after = classify_request(&sanitized, false, false, false);
    assert_eq!(
        classification_after.initiator, "user",
        "sanitize 后 orphan tool_result 变为 text，分类变成 user — \
             这就是为什么分类必须在 sanitize 之前执行"
    );
}

/// orphan tool_result + text 混合场景：
/// 分类器直接识别含 tool_result 的消息为 agent（无论是否有 text block），
/// 不依赖 merge 的执行顺序。即使 orphan tool_result 后续被 sanitize 转为 text，
/// 分类结果在此之前已经确定为 agent。
#[test]
fn test_orphan_tool_result_with_text_classified_as_agent() {
    let body = json!({
        "messages": [
            {"role": "assistant", "content": "Processing..."},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "orphan_1", "content": "result data"},
                {"type": "text", "text": "Here's the output from the tool"}
            ]}
        ]
    });
    // 含有 tool_result → agent（无论是否有 text block）
    let classification = classify_request(&body, false, false, false);
    assert_eq!(classification.initiator, "agent");

    // sanitize 后 orphan tool_result 变为 text → 纯 text → 分类会变成 user
    // 但正确的执行顺序是先分类再 sanitize，所以这不是问题
    let sanitized = sanitize_orphan_tool_results(body);
    let classification_after = classify_request(&sanitized, false, false, false);
    assert_eq!(classification_after.initiator, "user");
}

#[test]
fn test_sanitize_orphan_empty_tool_use_id_is_orphan() {
    // tool_use_id 为空或缺失 → 无法匹配任何 tool_use → orphan
    let body = json!({
        "messages": [
            {"role": "assistant", "content": [
                {"type": "tool_use", "id": "tool_1", "name": "read", "input": {}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "", "content": "empty id"},
                {"type": "tool_result", "content": "missing id field"}
            ]}
        ]
    });
    let result = sanitize_orphan_tool_results(body);
    let content = result["messages"][1]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[1]["type"], "text");
}

// === strip_thinking_blocks 测试 ===

#[test]
fn test_strip_thinking_removes_assistant_thinking_blocks() {
    let body = serde_json::json!({
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "hi"}]},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "let me ponder", "signature": "sig"},
                {"type": "redacted_thinking", "data": "opaque"},
                {"type": "text", "text": "hello"},
                {"type": "tool_use", "id": "t1", "name": "read", "input": {}}
            ]}
        ]
    });
    let result = strip_thinking_blocks(body);
    let content = result["messages"][1]["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[1]["type"], "tool_use");
}

#[test]
fn test_strip_thinking_leaves_user_messages_untouched() {
    // 仅处理 assistant，user 的 thinking 块（极少见，但可能）不动
    let body = serde_json::json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "thinking", "thinking": "x"},
                {"type": "text", "text": "hi"}
            ]}
        ]
    });
    let result = strip_thinking_blocks(body);
    let content = result["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
}

#[test]
fn test_strip_thinking_handles_missing_messages() {
    let body = serde_json::json!({ "model": "claude-3-5-sonnet" });
    let result = strip_thinking_blocks(body.clone());
    assert_eq!(result, body);
}

#[test]
fn test_strip_thinking_leaves_empty_content_array() {
    // 仅含 thinking 的 assistant 消息剥完后 content 为空——保留上游自处理
    let body = serde_json::json!({
        "messages": [
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "solo"}
            ]}
        ]
    });
    let result = strip_thinking_blocks(body);
    let content = result["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content.len(), 0);
}

#[test]
fn test_strip_thinking_preserves_signature_on_non_thinking_blocks() {
    // signature 留给 thinking_rectifier 在错误路径处理，此处不动
    let body = serde_json::json!({
        "messages": [
            {"role": "assistant", "content": [
                {"type": "tool_use", "id": "t1", "name": "x", "input": {}, "signature": "s"}
            ]}
        ]
    });
    let result = strip_thinking_blocks(body);
    let block = &result["messages"][0]["content"][0];
    assert_eq!(block["signature"], "s");
}

#[test]
fn test_strip_thinking_multiple_assistant_turns() {
    let body = serde_json::json!({
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "q1"}]},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "a"},
                {"type": "text", "text": "r1"}
            ]},
            {"role": "user", "content": [{"type": "text", "text": "q2"}]},
            {"role": "assistant", "content": [
                {"type": "redacted_thinking", "data": "x"},
                {"type": "text", "text": "r2"}
            ]}
        ]
    });
    let result = strip_thinking_blocks(body);
    let a1 = result["messages"][1]["content"].as_array().unwrap();
    let a2 = result["messages"][3]["content"].as_array().unwrap();
    assert_eq!(a1.len(), 1);
    assert_eq!(a1[0]["text"], "r1");
    assert_eq!(a2.len(), 1);
    assert_eq!(a2[0]["text"], "r2");
}

#[test]
fn test_strip_thinking_ignores_string_content() {
    // assistant.content 是字符串而非 block 数组 — 历史请求或极简客户端会这样
    // 不应崩溃，也不应转换结构
    let body = serde_json::json!({
        "messages": [
            {"role": "assistant", "content": "plain text response"}
        ]
    });
    let result = strip_thinking_blocks(body.clone());
    assert_eq!(result, body);
}

#[test]
fn test_strip_thinking_preserves_block_order() {
    let body = serde_json::json!({
        "messages": [
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "pre"},
                {"type": "text", "text": "A"},
                {"type": "tool_use", "id": "t1", "name": "x", "input": {}},
                {"type": "redacted_thinking", "data": "mid"},
                {"type": "text", "text": "B"}
            ]}
        ]
    });
    let result = strip_thinking_blocks(body);
    let content = result["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content.len(), 3);
    assert_eq!(content[0]["text"], "A");
    assert_eq!(content[1]["type"], "tool_use");
    assert_eq!(content[2]["text"], "B");
}
