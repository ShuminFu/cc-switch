use super::*;

// ==================== Codex OAuth (ChatGPT 反代) 协议约束 ====================

#[test]
fn test_anthropic_to_responses_codex_oauth_sets_store_and_include() {
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, true, true).unwrap();

    // store 必须显式为 false（ChatGPT 后端拒绝 true）
    assert_eq!(result["store"], json!(false));
    assert_eq!(result["service_tier"], json!("priority"));

    // include 必须包含 reasoning.encrypted_content（无服务端状态下保持多轮 reasoning）
    assert_eq!(result["include"], json!(["reasoning.encrypted_content"]));
}

#[test]
fn test_anthropic_to_responses_non_codex_omits_store_and_include() {
    // 回归护栏：is_codex_oauth=false 时，行为必须与今日字节级一致
    // —— 不写 store、不写 include，OpenRouter / Azure / OpenAI 付费 API 路径不受影响
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();

    assert!(result.get("store").is_none());
    assert!(result.get("service_tier").is_none());
    assert!(result.get("include").is_none());
}

#[test]
fn test_anthropic_to_responses_codex_oauth_preserves_existing_include() {
    // 客户端预置了 include：union 保留原有项 + 添加 marker，不重复
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}],
        "include": ["something.else", "reasoning.encrypted_content"]
    });

    let result = anthropic_to_responses(input, None, true, true).unwrap();
    let includes = result["include"]
        .as_array()
        .expect("include should be array");

    // 原有项必须保留
    assert!(includes
        .iter()
        .any(|v| v.as_str() == Some("something.else")));
    // marker 必须存在
    assert!(includes
        .iter()
        .any(|v| v.as_str() == Some("reasoning.encrypted_content")));
    // 不重复：marker 只出现一次
    let marker_count = includes
        .iter()
        .filter(|v| v.as_str() == Some("reasoning.encrypted_content"))
        .count();
    assert_eq!(marker_count, 1, "marker 不应被重复添加（idempotent 失败）");
}

#[test]
fn test_anthropic_to_responses_codex_oauth_fast_mode_can_be_disabled() {
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, true, false).unwrap();

    assert_eq!(result["store"], json!(false));
    assert!(result.get("service_tier").is_none());
    assert_eq!(result["include"], json!(["reasoning.encrypted_content"]));
}

#[test]
fn test_anthropic_to_responses_codex_oauth_strips_max_output_tokens() {
    // ChatGPT Plus/Pro 反代不接受 max_output_tokens（OpenAI 官方 codex-rs 的
    // ResponsesApiRequest 结构体里也没有这个字段），必须删除，否则服务端 400：
    // "Unsupported parameter: max_output_tokens"
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, true, true).unwrap();

    assert!(
        result.get("max_output_tokens").is_none(),
        "Codex OAuth 路径必须删除 max_output_tokens"
    );
}

#[test]
fn test_anthropic_to_responses_non_codex_keeps_max_output_tokens() {
    // 回归护栏：非 Codex OAuth 路径必须保留 max_output_tokens
    // —— OpenAI 付费 Responses API / Azure 等仍然依赖这个字段
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();

    assert_eq!(result["max_output_tokens"], json!(1024));
}

// ==================== 第二轮：P0 + P1 字段对齐 ====================

#[test]
fn test_codex_oauth_strips_temperature() {
    // P0: ChatGPT 反代不接受 temperature
    // 依据：OpenAI 官方 codex-rs 的 ResponsesApiRequest 结构体根本没有这个字段
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "temperature": 0.7,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, true, true).unwrap();

    assert!(
        result.get("temperature").is_none(),
        "Codex OAuth 路径必须删除 temperature"
    );
}

#[test]
fn test_codex_oauth_strips_top_p() {
    // P0: ChatGPT 反代不接受 top_p
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "top_p": 0.9,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, true, true).unwrap();

    assert!(
        result.get("top_p").is_none(),
        "Codex OAuth 路径必须删除 top_p"
    );
}

#[test]
fn test_codex_oauth_defaults_required_fields_when_absent() {
    // P1: 极简输入（无 system / 无 tools / 无 stream），断言四个必填字段都被注入默认值
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, true, true).unwrap();

    assert_eq!(
        result["instructions"],
        json!(""),
        "instructions 缺失时应兜底为空字符串"
    );
    assert_eq!(result["tools"], json!([]), "tools 缺失时应兜底为空数组");
    assert_eq!(
        result["parallel_tool_calls"],
        json!(false),
        "parallel_tool_calls 应兜底为 false"
    );
    assert_eq!(result["stream"], json!(true), "stream 应被强制设为 true");
}

#[test]
fn test_codex_oauth_preserves_existing_instructions_and_tools() {
    // P1: 客户端送了 system 和 tools，应保留原值，不被默认值覆盖
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "system": "You are a helpful assistant",
        "tools": [{
            "name": "get_weather",
            "description": "Get weather",
            "input_schema": {
                "type": "object",
                "properties": {"city": {"type": "string"}}
            }
        }],
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, true, true).unwrap();

    assert_eq!(
        result["instructions"],
        json!("You are a helpful assistant"),
        "client 已送的 instructions 必须保留"
    );

    let tools = result["tools"].as_array().expect("tools 应为数组");
    assert_eq!(tools.len(), 1, "client 已送的 tools 必须保留");
    assert_eq!(tools[0]["name"], json!("get_weather"));
}

#[test]
fn test_codex_oauth_forces_stream_true_even_when_client_sends_false() {
    // 即使客户端误传 stream:false，也要强制覆盖为 true
    // 依据：cc-switch SSE 解析层只支持流式响应
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "stream": false,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, true, true).unwrap();

    assert_eq!(
        result["stream"],
        json!(true),
        "Codex OAuth 路径下 stream 必须强制为 true"
    );
}

#[test]
fn test_non_codex_keeps_temperature_and_top_p() {
    // 回归护栏：非 Codex OAuth 路径必须保留 temperature/top_p
    // —— 防止 P0 删除逻辑误扩散到 OpenRouter / Azure / 付费 OpenAI 路径
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "temperature": 0.7,
        "top_p": 0.9,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();

    assert_eq!(result["temperature"], json!(0.7));
    assert_eq!(result["top_p"], json!(0.9));
}

#[test]
fn test_non_codex_does_not_inject_default_required_fields() {
    // 回归护栏：非 Codex OAuth 路径不应被 P1 默认值污染
    // —— OpenRouter / Azure / 付费 OpenAI 等保持原有"条件写入"语义
    let input = json!({
        "model": "gpt-5-codex",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_responses(input, None, false, false).unwrap();

    assert!(
        result.get("parallel_tool_calls").is_none(),
        "非 Codex OAuth 路径不应注入 parallel_tool_calls"
    );
    assert!(
        result.get("stream").is_none(),
        "非 Codex OAuth 路径不应注入 stream"
    );
    // instructions 和 tools 因为客户端没送，所以不应出现
    assert!(
        result.get("instructions").is_none(),
        "非 Codex OAuth 路径下 instructions 在客户端未送时不应被注入"
    );
    assert!(
        result.get("tools").is_none(),
        "非 Codex OAuth 路径下 tools 在客户端未送时不应被注入"
    );
}
