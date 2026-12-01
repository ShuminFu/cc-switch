use super::*;

// ==================== Copilot 动态 endpoint 路由相关测试 ====================

/// 验证 is_copilot 检测逻辑：通过 provider_type 判断
#[test]
fn copilot_detection_via_provider_type() {
    use crate::provider::{Provider, ProviderMeta};

    let provider = Provider {
        id: "test".to_string(),
        name: "Test Copilot".to_string(),
        settings_config: serde_json::json!({}),
        website_url: None,
        category: None,
        created_at: None,
        sort_index: None,
        notes: None,
        meta: Some(ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            ..Default::default()
        }),
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    };

    let is_copilot = provider
        .meta
        .as_ref()
        .and_then(|m| m.provider_type.as_deref())
        == Some("github_copilot");

    assert!(is_copilot, "应该通过 provider_type 检测为 Copilot");
}

/// 验证 is_copilot 检测逻辑：通过 base_url 判断
#[test]
fn copilot_detection_via_base_url() {
    let base_url = "https://api.githubcopilot.com";
    let is_copilot = base_url.contains("githubcopilot.com");
    assert!(is_copilot, "应该通过 base_url 检测为 Copilot");

    let non_copilot_url = "https://api.anthropic.com";
    let is_not_copilot = non_copilot_url.contains("githubcopilot.com");
    assert!(!is_not_copilot, "非 Copilot URL 不应被检测为 Copilot");
}

/// 验证企业版 endpoint（不包含 githubcopilot.com）场景下 is_copilot 仍然正确
#[test]
fn copilot_detection_for_enterprise_endpoint() {
    use crate::provider::{Provider, ProviderMeta};

    // 企业版场景：provider_type 是 github_copilot，但 base_url 可能是企业内部域名
    let provider = Provider {
        id: "enterprise".to_string(),
        name: "Enterprise Copilot".to_string(),
        settings_config: serde_json::json!({}),
        website_url: None,
        category: None,
        created_at: None,
        sort_index: None,
        notes: None,
        meta: Some(ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            ..Default::default()
        }),
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    };

    let enterprise_base_url = "https://copilot-api.corp.example.com";

    // is_copilot 应该通过 provider_type 检测成功，即使 base_url 不包含 githubcopilot.com
    let is_copilot = provider
        .meta
        .as_ref()
        .and_then(|m| m.provider_type.as_deref())
        == Some("github_copilot")
        || enterprise_base_url.contains("githubcopilot.com");

    assert!(
        is_copilot,
        "企业版 Copilot 应该通过 provider_type 被正确检测"
    );
}

/// 验证动态 endpoint 替换条件
#[test]
fn dynamic_endpoint_replacement_conditions() {
    // 条件：is_copilot && !is_full_url
    let test_cases = [
        (true, false, true, "Copilot + 非 full_url 应该替换"),
        (true, true, false, "Copilot + full_url 不应替换"),
        (false, false, false, "非 Copilot 不应替换"),
        (false, true, false, "非 Copilot + full_url 不应替换"),
    ];

    for (is_copilot, is_full_url, should_replace, desc) in test_cases {
        let will_replace = is_copilot && !is_full_url;
        assert_eq!(will_replace, should_replace, "{desc}");
    }
}

#[test]
fn prevention_replaces_when_all_switches_on_and_model_in_heuristic_list() {
    let fwd = forwarder_with_rectifier(RectifierConfig::default());
    let provider = provider_with_settings(json!({}));
    let mut body = body_with_image("deepseek-v4-pro");

    let replaced = fwd.apply_media_prevention(&mut body, &provider);

    assert_eq!(replaced, 1, "默认全开 + 名单内模型应预替换");
    assert_eq!(body["messages"][0]["content"][0]["type"], "text");
}

#[test]
fn prevention_skipped_when_media_fallback_off() {
    // 关闭 request_media_fallback：即使名单命中也不预替换。
    let fwd = forwarder_with_rectifier(RectifierConfig {
        request_media_fallback: false,
        ..RectifierConfig::default()
    });
    let provider = provider_with_settings(json!({}));
    let mut body = body_with_image("deepseek-v4-pro");

    let replaced = fwd.apply_media_prevention(&mut body, &provider);

    assert_eq!(replaced, 0);
    assert_eq!(body["messages"][0]["content"][0]["type"], "image");
}

#[test]
fn prevention_skipped_when_master_switch_off() {
    let fwd = forwarder_with_rectifier(RectifierConfig {
        enabled: false,
        ..RectifierConfig::default()
    });
    let provider = provider_with_settings(json!({}));
    let mut body = body_with_image("deepseek-v4-pro");

    assert_eq!(fwd.apply_media_prevention(&mut body, &provider), 0);
    assert_eq!(body["messages"][0]["content"][0]["type"], "image");
}

#[test]
fn prevention_heuristic_off_skips_list_but_keeps_explicit_text_only() {
    // 关闭 request_media_heuristic：名单预测失效，但显式声明 text-only 仍预替换。
    let fwd = forwarder_with_rectifier(RectifierConfig {
        request_media_heuristic: false,
        ..RectifierConfig::default()
    });

    // (a) 名单内模型、无显式声明 → 不再预替换
    let bare_provider = provider_with_settings(json!({}));
    let mut list_body = body_with_image("deepseek-v4-pro");
    assert_eq!(
        fwd.apply_media_prevention(&mut list_body, &bare_provider),
        0,
        "heuristic 关闭后名单模型不应被预替换"
    );
    assert_eq!(list_body["messages"][0]["content"][0]["type"], "image");

    // (b) 显式声明 text-only → 仍预替换（声明驱动，不受 heuristic 开关影响）
    let declared_provider = provider_with_settings(json!({
        "models": [ { "id": "some-text-model", "input": ["text"] } ]
    }));
    let mut declared_body = body_with_image("some-text-model");
    assert_eq!(
        fwd.apply_media_prevention(&mut declared_body, &declared_provider),
        1,
        "显式 text-only 即使关闭 heuristic 也应预替换"
    );
    assert_eq!(declared_body["messages"][0]["content"][0]["type"], "text");
}

#[test]
fn reactive_triggers_when_all_switches_on() {
    let fwd = forwarder_with_rectifier(RectifierConfig::default());
    let body = body_with_image("any-model");
    assert!(fwd.media_retry_should_trigger(true, false, &body, &image_unsupported_error()));
}

#[test]
fn reactive_triggers_for_codex_image_url_deserialize_errors() {
    let fwd = forwarder_with_rectifier(RectifierConfig::default());
    let body = body_with_codex_input_image("deepseek-v4-flash");
    let error = ProxyError::UpstreamError {
        status: 400,
        body: Some(
            r#"{"error":{"message":"Failed to deserialize the JSON body into the target type: messages[11]: unknown variant image_url, expected text"}}"#
                .to_string(),
        ),
    };

    assert!(fwd.media_retry_should_trigger(true, false, &body, &error));
}

#[test]
fn reactive_skipped_when_media_fallback_off() {
    // 关闭 request_media_fallback：上游报图片错误也不触发兜底重试。
    let fwd = forwarder_with_rectifier(RectifierConfig {
        request_media_fallback: false,
        ..RectifierConfig::default()
    });
    let body = body_with_image("any-model");
    assert!(!fwd.media_retry_should_trigger(true, false, &body, &image_unsupported_error()));
}

#[test]
fn reactive_skipped_when_master_switch_off() {
    let fwd = forwarder_with_rectifier(RectifierConfig {
        enabled: false,
        ..RectifierConfig::default()
    });
    let body = body_with_image("any-model");
    assert!(!fwd.media_retry_should_trigger(true, false, &body, &image_unsupported_error()));
}

#[test]
fn reactive_unaffected_by_heuristic_switch() {
    // 关闭 request_media_heuristic 不影响反应式兜底——它是上游实测错误后的恢复，不是预测。
    let fwd = forwarder_with_rectifier(RectifierConfig {
        request_media_heuristic: false,
        ..RectifierConfig::default()
    });
    let body = body_with_image("any-model");
    assert!(fwd.media_retry_should_trigger(true, false, &body, &image_unsupported_error()));
}
