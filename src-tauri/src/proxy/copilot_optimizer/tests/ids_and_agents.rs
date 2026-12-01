use super::*;

// === deterministic_request_id 测试 ===

#[test]
fn test_deterministic_id_stable() {
    let body = json!({
        "model": "claude-sonnet-4-20250514",
        "messages": [{"role": "user", "content": "Hello"}]
    });
    let id1 = deterministic_request_id(&body, "session1");
    let id2 = deterministic_request_id(&body, "session1");
    assert_eq!(id1, id2);
}

#[test]
fn test_deterministic_id_varies_by_content() {
    let body1 = json!({
        "messages": [{"role": "user", "content": "Hello"}]
    });
    let body2 = json!({
        "messages": [{"role": "user", "content": "Goodbye"}]
    });
    let id1 = deterministic_request_id(&body1, "session1");
    let id2 = deterministic_request_id(&body2, "session1");
    assert_ne!(id1, id2);
}

#[test]
fn test_deterministic_id_varies_by_session() {
    let body = json!({
        "messages": [{"role": "user", "content": "Hello"}]
    });
    let id1 = deterministic_request_id(&body, "session1");
    let id2 = deterministic_request_id(&body, "session2");
    assert_ne!(id1, id2);
}

#[test]
fn test_deterministic_id_ignores_tool_result() {
    // tool_result 内容不同，但 user text 相同 → 相同 ID
    let body1 = json!({
        "messages": [
            {"role": "user", "content": "Hello"},
            {"role": "assistant", "content": "Hi"},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "version_A"}
            ]},
            {"role": "user", "content": "do something"}
        ]
    });
    let body2 = json!({
        "messages": [
            {"role": "user", "content": "Hello"},
            {"role": "assistant", "content": "Hi"},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "version_B"}
            ]},
            {"role": "user", "content": "do something"}
        ]
    });
    let id1 = deterministic_request_id(&body1, "s");
    let id2 = deterministic_request_id(&body2, "s");
    assert_eq!(id1, id2);
}

#[test]
fn test_deterministic_id_fallback_when_no_user_content() {
    // 无用户消息 → 退化为随机 UUID（每次不同）
    let body = json!({
        "messages": [
            {"role": "assistant", "content": "Hi"}
        ]
    });
    let id1 = deterministic_request_id(&body, "s");
    let id2 = deterministic_request_id(&body, "s");
    // 随机 UUID，每次应不同
    assert_ne!(id1, id2);
}

#[test]
fn test_deterministic_id_is_valid_uuid() {
    let body = json!({
        "messages": [{"role": "user", "content": "test"}]
    });
    let id = deterministic_request_id(&body, "session");
    assert!(Uuid::parse_str(&id).is_ok());
}

// === deterministic_interaction_id 测试 ===

#[test]
fn test_interaction_id_stable_for_same_session() {
    let id1 = deterministic_interaction_id("session_abc");
    let id2 = deterministic_interaction_id("session_abc");
    assert_eq!(id1, id2);
}

#[test]
fn test_interaction_id_differs_across_sessions() {
    let id1 = deterministic_interaction_id("session_abc");
    let id2 = deterministic_interaction_id("session_def");
    assert_ne!(id1, id2);
}

#[test]
fn test_interaction_id_differs_from_request_id() {
    let body = json!({
        "messages": [{"role": "user", "content": "Hello"}]
    });
    let interaction = deterministic_interaction_id("session_abc").unwrap();
    let request = deterministic_request_id(&body, "session_abc");
    assert_ne!(interaction, request);
}

#[test]
fn test_interaction_id_empty_session_is_none() {
    // 无 session 时不应生成 interaction ID（避免碎片化）
    assert!(deterministic_interaction_id("").is_none());
}

#[test]
fn test_interaction_id_is_valid_uuid() {
    let id = deterministic_interaction_id("test_session").unwrap();
    assert!(Uuid::parse_str(&id).is_ok());
}

// === compact 检测增强测试 ===

#[test]
fn test_compact_detection_system_prompt() {
    let body = json!({
        "system": "You are a helpful AI assistant tasked with summarizing conversations. Please provide a concise summary.",
        "messages": [
            {"role": "user", "content": "Here is the conversation to summarize..."}
        ]
    });
    assert!(is_compact_request(&body));
}

#[test]
fn test_compact_detection_critical_keyword() {
    let body = json!({
        "messages": [
            {"role": "user", "content": "CRITICAL: Respond with TEXT ONLY. Do NOT call any tools. Summarize this conversation."}
        ]
    });
    assert!(is_compact_request(&body));
}

#[test]
fn test_compact_detection_structural_markers() {
    // Claude Code compact 特有的结构标记
    let body = json!({
        "messages": [
            {"role": "user", "content": "Summary of conversation:\n\nPending Tasks:\n- Fix bug\n\nCurrent Work:\n- Implementing feature"}
        ]
    });
    assert!(is_compact_request(&body));
}

#[test]
fn test_compact_no_false_positive_on_generic_summary() {
    // 通用短语不应触发 compact 检测
    let body = json!({
        "messages": [
            {"role": "user", "content": "Your task is to create a detailed summary of the conversation so far."}
        ]
    });
    assert!(!is_compact_request(&body));
}

#[test]
fn test_compact_detection_negative() {
    let body = json!({
        "messages": [
            {"role": "user", "content": "What is the weather today?"}
        ]
    });
    assert!(!is_compact_request(&body));
}

#[test]
fn test_compact_detection_system_array() {
    let body = json!({
        "system": [
            {"type": "text", "text": "You are a helpful AI assistant tasked with summarizing conversations."}
        ],
        "messages": [
            {"role": "user", "content": "Summarize"}
        ]
    });
    assert!(is_compact_request(&body));
}

// === detect_subagent 测试 ===

#[test]
fn test_detect_subagent_with_marker_in_user_message() {
    let body = json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": "<system-reminder>\n{\"__SUBAGENT_MARKER__\":{\"session_id\":\"abc123\",\"agent_id\":\"explore-1\",\"agent_type\":\"Explore\"}}\n</system-reminder>\nPlease search the codebase for auth handlers"}
            ]}
        ]
    });
    assert!(detect_subagent(&body));
}

#[test]
fn test_detect_subagent_with_marker_in_system() {
    let body = json!({
        "system": "You are an agent. {\"__SUBAGENT_MARKER__\":{\"session_id\":\"abc\",\"agent_id\":\"plan-1\",\"agent_type\":\"Plan\"}}",
        "messages": [
            {"role": "user", "content": "Design the implementation plan"}
        ]
    });
    assert!(detect_subagent(&body));
}

#[test]
fn test_detect_subagent_no_marker() {
    let body = json!({
        "messages": [
            {"role": "user", "content": "Hello, please help me write code"}
        ]
    });
    assert!(!detect_subagent(&body));
}

#[test]
fn test_detect_subagent_via_metadata_user_id() {
    // fallback 信号: metadata.user_id 包含 "_agent_" 标记
    let body = json!({
        "metadata": {
            "user_id": "session_abc123_agent_explore-1"
        },
        "messages": [
            {"role": "user", "content": "Search for files"}
        ]
    });
    assert!(detect_subagent(&body));
}

#[test]
fn test_detect_subagent_normal_user_id_not_matched() {
    // 普通 session ID 不应被误判
    let body = json!({
        "metadata": {
            "user_id": "session_abc123"
        },
        "messages": [
            {"role": "user", "content": "Hello"}
        ]
    });
    assert!(!detect_subagent(&body));
}

#[test]
fn test_classify_subagent_sets_agent_initiator() {
    let body = json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": "<system-reminder>\n{\"__SUBAGENT_MARKER__\":{\"session_id\":\"abc\",\"agent_id\":\"explore-1\",\"agent_type\":\"Explore\"}}\n</system-reminder>\nSearch for files"}
            ]}
        ]
    });
    let result = classify_request(&body, false, true, true);
    assert_eq!(result.initiator, "agent");
    assert!(result.is_subagent);
}

#[test]
fn test_classify_subagent_disabled_flag() {
    let body = json!({
        "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": "<system-reminder>\n{\"__SUBAGENT_MARKER__\":{\"session_id\":\"abc\",\"agent_id\":\"explore-1\",\"agent_type\":\"Explore\"}}\n</system-reminder>\nSearch for files"}
            ]}
        ]
    });
    // subagent_detection=false → 不检测子代理
    let result = classify_request(&body, false, true, false);
    assert_eq!(result.initiator, "user");
    assert!(!result.is_subagent);
}
