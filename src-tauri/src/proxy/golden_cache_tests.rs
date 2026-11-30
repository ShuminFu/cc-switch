//! Golden tests for injected `cache_control` breakpoints (CCS-710).
//!
//! One representative Claude Code-style request goes through each prompt
//! caching policy; the result must equal the committed snapshot in
//! `src/proxy/golden/cache_control_*.json`.

use super::cache_injector::{apply_provider_policy, inject_with_policy, CachePolicy};
use super::golden_tests::assert_golden;
use crate::provider::{PromptCachingConfig, Provider, ProviderMeta};
use serde_json::{json, Value};

fn request() -> Value {
    json!({
        "model": "test-model",
        "max_tokens": 1024,
        "system": "You are a coding assistant.",
        "tools": [
            {"name": "read_file", "description": "Read a file", "input_schema": {"type": "object"}},
            {"name": "write_file", "description": "Write a file", "input_schema": {"type": "object"}}
        ],
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "Fix the failing test."}]},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "Look at the test first.", "signature": "sig"},
                {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "a.rs"}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "fn a() {}"}
            ]},
            {"role": "assistant", "content": [{"type": "text", "text": "Found it."}]},
            {"role": "user", "content": [{"type": "text", "text": "Go ahead."}]}
        ]
    })
}

fn injected(policy: CachePolicy) -> Value {
    let mut body = request();
    inject_with_policy(&mut body, &policy);
    body
}

#[test]
fn default_policy_marks_tools_system_and_two_turns() {
    assert_golden("cache_control_default", &injected(CachePolicy::default()));
}

#[test]
fn one_hour_ttl() {
    assert_golden(
        "cache_control_1h",
        &injected(CachePolicy {
            ttl_1h: true,
            ..CachePolicy::default()
        }),
    );
}

#[test]
fn system_and_tools_only() {
    assert_golden(
        "cache_control_system_tools_only",
        &injected(CachePolicy {
            last_turns: 0,
            ..CachePolicy::default()
        }),
    );
}

#[test]
fn last_turn_only() {
    assert_golden(
        "cache_control_last_turn_only",
        &injected(CachePolicy {
            tools: false,
            system: false,
            last_turns: 1,
            ..CachePolicy::default()
        }),
    );
}

#[test]
fn one_hour_markers_never_follow_a_caller_five_minute_marker() {
    let mut body = request();
    // The caller already cached the first user turn for 5 minutes.
    body["messages"][0]["content"][0]["cache_control"] = json!({"type": "ephemeral"});
    inject_with_policy(
        &mut body,
        &CachePolicy {
            ttl_1h: true,
            ..CachePolicy::default()
        },
    );
    // Tools and system precede the caller's marker: 1 h. The latest turn
    // follows it: 5 m (Anthropic rejects a longer TTL after a shorter one).
    assert_eq!(body["tools"][1]["cache_control"]["ttl"], "1h");
    assert_eq!(body["system"][0]["cache_control"]["ttl"], "1h");
    assert_eq!(
        body["messages"][4]["content"][0]["cache_control"],
        json!({"type": "ephemeral"})
    );
    assert_golden("cache_control_1h_after_caller_5m", &body);
}

fn provider(config: Option<PromptCachingConfig>) -> Provider {
    let mut provider = Provider::with_id("p".into(), "P".into(), json!({}), None);
    provider.meta = Some(ProviderMeta {
        prompt_caching: config,
        ..Default::default()
    });
    provider
}

#[test]
fn provider_policy_is_opt_in_and_follows_the_config() {
    let mut body = request();
    apply_provider_policy(&mut body, &provider(None));
    assert_eq!(body, request(), "no config: untouched");

    apply_provider_policy(
        &mut body,
        &provider(Some(PromptCachingConfig {
            enabled: false,
            ..Default::default()
        })),
    );
    assert_eq!(body, request(), "disabled: untouched");

    apply_provider_policy(
        &mut body,
        &provider(Some(PromptCachingConfig {
            enabled: true,
            ttl: Some("1h".into()),
            cache_system: true,
            cache_tools: true,
            cache_last_turns: 2,
        })),
    );
    assert_eq!(
        body,
        injected(CachePolicy {
            ttl_1h: true,
            ..CachePolicy::default()
        })
    );
}

#[test]
fn config_round_trips_with_defaults() {
    let config: PromptCachingConfig = serde_json::from_value(json!({"enabled": true})).unwrap();
    assert_eq!(
        config,
        PromptCachingConfig {
            enabled: true,
            ..Default::default()
        }
    );
    assert!(config.cache_system && config.cache_tools);
    assert_eq!(config.cache_last_turns, 2);
    let policy = CachePolicy::from_config(&PromptCachingConfig {
        cache_last_turns: 9,
        ..config
    });
    assert_eq!(policy.last_turns, 2, "clamped to the breakpoint budget");
}
