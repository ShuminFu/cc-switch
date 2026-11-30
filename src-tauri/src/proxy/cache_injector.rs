//! Cache 断点注入器
//!
//! 在请求转发前自动注入 cache_control 标记，启用 Prompt Caching。
//!
//! Two callers: the global optimizer (Bedrock and the Codex→Anthropic bridge,
//! [`inject`]) and the per-provider prompt-caching policy of any
//! Anthropic-format upstream (CCS-710, [`apply_provider_policy`]), which
//! chooses the TTL (5 m / 1 h) and where breakpoints go (tools, system, the
//! last N turns). Caller-owned markers are never moved or removed, at most
//! four breakpoints exist in total, and a 1 h marker is only placed before
//! every existing 5 m marker (Anthropic requires longer TTLs first).

use super::types::OptimizerConfig;
use crate::provider::{PromptCachingConfig, Provider};
use serde_json::{json, Value};

/// Where breakpoints go and how long they live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachePolicy {
    /// `ttl: "1h"` instead of the default 5 minutes.
    pub ttl_1h: bool,
    /// Mark the last tool definition.
    pub tools: bool,
    /// Mark the end of the system prompt.
    pub system: bool,
    /// Message breakpoints (0–2): the newest cacheable message, then the
    /// user turn before it.
    pub last_turns: u8,
}

impl Default for CachePolicy {
    /// The optimizer's policy: 5 m, tools + system + two message anchors.
    fn default() -> Self {
        Self {
            ttl_1h: false,
            tools: true,
            system: true,
            last_turns: 2,
        }
    }
}

impl CachePolicy {
    /// The policy of a provider's prompt-caching settings.
    pub fn from_config(config: &PromptCachingConfig) -> Self {
        Self {
            ttl_1h: config.ttl.as_deref() == Some("1h"),
            tools: config.cache_tools,
            system: config.cache_system,
            last_turns: config.cache_last_turns.min(2),
        }
    }
}

/// Applies `provider`'s prompt-caching policy (CCS-710) to a request bound
/// for an Anthropic-format upstream. No-op unless the provider enabled it.
pub fn apply_provider_policy(body: &mut Value, provider: &Provider) {
    let Some(config) = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.prompt_caching.as_ref())
        .filter(|config| config.enabled)
    else {
        return;
    };
    inject_with_policy(body, &CachePolicy::from_config(config));
}

/// 在请求体关键位置注入 cache_control 断点
pub fn inject(body: &mut Value, config: &OptimizerConfig) {
    if !config.enabled || !config.cache_injection {
        return;
    }
    inject_with_policy(body, &CachePolicy::default());
}

/// Position of a block in prompt order: tools, then system, then messages.
type Position = (u8, usize, usize);

/// Earliest caller-owned breakpoint that is not 1 h; a new 1 h marker must
/// come before it.
fn first_short_breakpoint(body: &Value) -> Option<Position> {
    let is_short = |block: &Value| {
        block
            .get("cache_control")
            .is_some_and(|cc| cc.get("ttl").and_then(Value::as_str) != Some("1h"))
    };
    if let Some(i) = body
        .get("tools")
        .and_then(Value::as_array)
        .and_then(|tools| tools.iter().position(is_short))
    {
        return Some((0, 0, i));
    }
    if let Some(i) = body
        .get("system")
        .and_then(Value::as_array)
        .and_then(|system| system.iter().position(is_short))
    {
        return Some((1, 0, i));
    }
    for (m, message) in body
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        if let Some(i) = message
            .get("content")
            .and_then(Value::as_array)
            .and_then(|content| content.iter().position(is_short))
        {
            return Some((2, m, i));
        }
    }
    None
}

/// Builds markers for one injection pass.
struct Marker {
    ttl_1h: bool,
    first_short: Option<Position>,
}

impl Marker {
    fn at(&self, position: Position) -> Value {
        let long = self.ttl_1h && self.first_short.is_none_or(|short| position < short);
        if long {
            json!({"type": "ephemeral", "ttl": "1h"})
        } else {
            make_cache_control()
        }
    }
}

/// Injects breakpoints according to `policy`.
pub fn inject_with_policy(body: &mut Value, policy: &CachePolicy) {
    let existing = count_existing(body);

    if existing > 4 {
        // Existing markers are caller-owned. Do not silently delete or reorder
        // them; surface the invalid/unsupported total and leave validation to
        // the upstream provider.
        log::warn!(
            "[OPT] cache: existing breakpoint count {existing} exceeds the supported total of 4; preserving caller input"
        );
    }

    let mut budget = 4_usize.saturating_sub(existing);
    if budget == 0 {
        log::info!("[OPT] cache: no-op(existing={existing})");
        return;
    }

    let marker = Marker {
        ttl_1h: policy.ttl_1h,
        first_short: first_short_breakpoint(body),
    };
    let mut injected = Vec::new();

    // (a) tools 末尾
    if budget > 0 && policy.tools {
        if let Some(tools) = body.get_mut("tools").and_then(|t| t.as_array_mut()) {
            let index = tools.len().saturating_sub(1);
            if let Some(last) = tools.last_mut() {
                if last.get("cache_control").is_none() {
                    if let Some(o) = last.as_object_mut() {
                        o.insert("cache_control".to_string(), marker.at((0, 0, index)));
                    }
                    budget -= 1;
                    injected.push("tools");
                }
            }
        }
    }

    // (b) system 末尾
    if budget > 0 && policy.system {
        // 字符串 system → 转为数组（空字符串不转换：Anthropic 拒绝在空文本块上设置 cache_control）
        if let Some(text) = body
            .get("system")
            .and_then(|s| s.as_str())
            .filter(|t| !t.trim().is_empty())
            .map(str::to_string)
        {
            body["system"] = json!([{"type": "text", "text": text}]);
        }

        if let Some(system) = body.get_mut("system").and_then(|s| s.as_array_mut()) {
            let index = system.len().saturating_sub(1);
            if let Some(last) = system.last_mut() {
                let is_empty_text = last.get("type").and_then(|t| t.as_str()) == Some("text")
                    && last
                        .get("text")
                        .and_then(|t| t.as_str())
                        .is_none_or(|t| t.trim().is_empty());
                if last.get("cache_control").is_none() && !is_empty_text {
                    if let Some(o) = last.as_object_mut() {
                        o.insert("cache_control".to_string(), marker.at((1, 0, index)));
                    }
                    budget -= 1;
                    injected.push("system");
                }
            }
        }
    }

    // (c) 最后一条可缓存消息的最后一个非 thinking block。工具循环通常以
    // user/tool_result 结束；只标 assistant 会让最新稳定前缀无法命中缓存。
    if budget > 0 && policy.last_turns > 0 {
        if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
            for (m, message) in messages.iter_mut().enumerate().rev() {
                if inject_message_breakpoint(message, m, &marker) {
                    budget -= 1;
                    injected.push("msgs-latest");
                    break;
                }
            }

            // (d) A second, older user anchor helps long tool-result turns where
            // the stable prefix falls outside Anthropic's 20-block lookback from
            // the newest breakpoint. Keep this best-effort and inside the 4-BP cap.
            if budget > 0 && policy.last_turns > 1 && messages.len() >= 4 {
                let mut user_count = 0;
                for (m, message) in messages.iter_mut().enumerate().rev() {
                    if message.get("role").and_then(Value::as_str) != Some("user") {
                        continue;
                    }
                    user_count += 1;
                    if user_count == 2 {
                        if inject_message_breakpoint(message, m, &marker) {
                            injected.push("msgs-prior-user");
                        }
                        break;
                    }
                }
            }
        }
    }

    log::info!(
        "[OPT] cache: {}bp({},{},pre={existing})",
        injected.len(),
        injected.join("+"),
        if policy.ttl_1h { "1h" } else { "5m" },
    );
}

fn inject_message_breakpoint(message: &mut Value, index: usize, marker: &Marker) -> bool {
    let Some(content) = message.get_mut("content").and_then(Value::as_array_mut) else {
        return false;
    };
    let Some((block_index, block)) = content.iter_mut().enumerate().rev().find(|(_, block)| {
        !matches!(
            block.get("type").and_then(Value::as_str),
            Some("thinking" | "redacted_thinking")
        )
    }) else {
        return false;
    };
    if block.get("cache_control").is_some() {
        return false;
    }
    let Some(object) = block.as_object_mut() else {
        return false;
    };
    object.insert(
        "cache_control".to_string(),
        marker.at((2, index, block_index)),
    );
    true
}

fn make_cache_control() -> Value {
    json!({"type": "ephemeral"})
}

fn count_existing(body: &Value) -> usize {
    let mut count = 0;

    if let Some(tools) = body.get("tools").and_then(|t| t.as_array()) {
        count += tools
            .iter()
            .filter(|t| t.get("cache_control").is_some())
            .count();
    }

    if let Some(system) = body.get("system").and_then(|s| s.as_array()) {
        count += system
            .iter()
            .filter(|b| b.get("cache_control").is_some())
            .count();
    }

    if let Some(messages) = body.get("messages").and_then(|m| m.as_array()) {
        for msg in messages {
            if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                count += content
                    .iter()
                    .filter(|b| b.get("cache_control").is_some())
                    .count();
            }
        }
    }

    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn default_config() -> OptimizerConfig {
        OptimizerConfig {
            enabled: true,
            thinking_optimizer: true,
            cache_injection: true,
        }
    }

    #[test]
    fn empty_system_text_is_never_marked() {
        let mut body = json!({
            "model": "test",
            "system": "",
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
        });
        inject(&mut body, &default_config());
        assert_eq!(
            body["system"],
            json!(""),
            "empty string system must stay untouched"
        );

        let mut body = json!({
            "model": "test",
            "system": [{"type": "text", "text": "  "}],
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
        });
        inject(&mut body, &default_config());
        assert!(body["system"][0].get("cache_control").is_none());
    }

    #[test]
    fn test_empty_body_no_injection() {
        let mut body = json!({"model": "test", "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]});
        inject(&mut body, &default_config());
        assert!(body["messages"][0]["content"][0]
            .get("cache_control")
            .is_some());
    }

    #[test]
    fn test_inject_three_breakpoints() {
        let mut body = json!({
            "model": "test",
            "tools": [{"name": "tool1"}, {"name": "tool2"}],
            "system": [{"type": "text", "text": "sys prompt"}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "hi"}]},
                {"role": "assistant", "content": [
                    {"type": "text", "text": "hello"}
                ]}
            ]
        });

        inject(&mut body, &default_config());

        // tools last element
        assert!(body["tools"][1].get("cache_control").is_some());
        assert!(body["tools"][1]["cache_control"].get("ttl").is_none());
        // system last element
        assert!(body["system"][0].get("cache_control").is_some());
        // assistant last non-thinking block
        assert!(body["messages"][1]["content"][0]
            .get("cache_control")
            .is_some());
    }

    #[test]
    fn test_long_history_uses_fourth_prior_user_breakpoint() {
        let mut body = json!({
            "model":"test",
            "tools":[{"name":"tool1"}],
            "system":[{"type":"text","text":"sys"}],
            "messages":[
                {"role":"user","content":[{"type":"text","text":"first"}]},
                {"role":"assistant","content":[{"type":"text","text":"answer"}]},
                {"role":"user","content":[{"type":"tool_result","tool_use_id":"c1","content":"result"}]},
                {"role":"assistant","content":[{"type":"text","text":"latest"}]}
            ]
        });

        inject(&mut body, &default_config());
        assert_eq!(count_existing(&body), 4);
        assert!(body["messages"][0]["content"][0]
            .get("cache_control")
            .is_some());
        assert!(body["messages"][3]["content"][0]
            .get("cache_control")
            .is_some());
    }

    #[test]
    fn test_existing_four_breakpoints_preserve_caller_ttl() {
        let mut body = json!({
            "model": "test",
            "tools": [
                {"name": "t1", "cache_control": {"type": "ephemeral", "ttl": "1h"}},
                {"name": "t2", "cache_control": {"type": "ephemeral", "ttl": "1h"}}
            ],
            "system": [
                {"type": "text", "text": "sys", "cache_control": {"type": "ephemeral", "ttl": "1h"}}
            ],
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "text", "text": "ok", "cache_control": {"type": "ephemeral", "ttl": "1h"}}
                ]}
            ]
        });

        inject(&mut body, &default_config());

        // Existing markers are caller-owned; only newly injected markers are fixed to 5m.
        assert_eq!(body["tools"][0]["cache_control"]["ttl"], "1h");
        assert_eq!(body["tools"][1]["cache_control"]["ttl"], "1h");
        assert_eq!(body["system"][0]["cache_control"]["ttl"], "1h");
        assert_eq!(
            body["messages"][0]["content"][0]["cache_control"]["ttl"],
            "1h"
        );
    }

    #[test]
    fn test_existing_two_injects_two_more() {
        let mut body = json!({
            "model": "test",
            "tools": [
                {"name": "t1", "cache_control": {"type": "ephemeral"}},
                {"name": "t2", "cache_control": {"type": "ephemeral"}}
            ],
            "system": [{"type": "text", "text": "sys"}],
            "messages": [
                {"role": "assistant", "content": [{"type": "text", "text": "ok"}]}
            ]
        });

        inject(&mut body, &default_config());

        // budget = 4 - 2 = 2, inject system + msgs
        assert!(body["system"][0].get("cache_control").is_some());
        assert!(body["messages"][0]["content"][0]
            .get("cache_control")
            .is_some());
    }

    #[test]
    fn test_more_than_four_existing_breakpoints_are_preserved() {
        let mut body = json!({
            "model": "test",
            "tools": [
                {"name": "t1", "cache_control": {"type": "ephemeral"}},
                {"name": "t2", "cache_control": {"type": "ephemeral"}}
            ],
            "system": [
                {"type": "text", "text": "s1", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": "s2", "cache_control": {"type": "ephemeral"}}
            ],
            "messages": [{"role": "user", "content": [
                {"type": "text", "text": "m1", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": "m2"}
            ]}]
        });

        inject(&mut body, &default_config());

        assert_eq!(count_existing(&body), 5);
        assert!(body["messages"][0]["content"][1]
            .get("cache_control")
            .is_none());
    }

    #[test]
    fn test_system_string_converted_to_array() {
        let mut body = json!({
            "model": "test",
            "system": "You are a helpful assistant",
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
        });

        inject(&mut body, &default_config());

        assert!(body["system"].is_array());
        let sys = body["system"].as_array().unwrap();
        assert_eq!(sys.len(), 1);
        assert_eq!(sys[0]["type"], "text");
        assert_eq!(sys[0]["text"], "You are a helpful assistant");
        assert!(sys[0].get("cache_control").is_some());
    }

    #[test]
    fn test_standard_five_minute_cache_control_omits_ttl() {
        let mut body = json!({
            "model": "test",
            "tools": [{"name": "tool1"}],
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
        });

        inject(&mut body, &default_config());

        let cc = &body["tools"][0]["cache_control"];
        assert_eq!(cc["type"], "ephemeral");
        assert!(cc.get("ttl").is_none() || cc["ttl"].is_null());
    }

    #[test]
    fn test_disabled_no_change() {
        let config = OptimizerConfig {
            cache_injection: false,
            ..default_config()
        };
        let mut body = json!({
            "model": "test",
            "tools": [{"name": "tool1"}],
            "system": [{"type": "text", "text": "sys"}],
            "messages": [{"role": "assistant", "content": [{"type": "text", "text": "ok"}]}]
        });
        let original = body.clone();

        inject(&mut body, &config);

        assert_eq!(body, original);
    }

    #[test]
    fn test_optimizer_disabled_no_change() {
        let config = OptimizerConfig {
            enabled: false,
            cache_injection: true,
            ..default_config()
        };
        let mut body = json!({
            "model":"test",
            "tools":[{"name":"tool1"}],
            "messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]
        });
        let original = body.clone();

        inject(&mut body, &config);
        assert_eq!(body, original);
    }

    #[test]
    fn test_skip_thinking_blocks_in_assistant() {
        let mut body = json!({
            "model": "test",
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "hmm"},
                    {"type": "text", "text": "result"},
                    {"type": "redacted_thinking", "data": "xxx"}
                ]}
            ]
        });

        inject(&mut body, &default_config());

        // Should inject on "text" block (last non-thinking), not on thinking/redacted_thinking
        assert!(body["messages"][0]["content"][1]
            .get("cache_control")
            .is_some());
        assert!(body["messages"][0]["content"][0]
            .get("cache_control")
            .is_none());
        assert!(body["messages"][0]["content"][2]
            .get("cache_control")
            .is_none());
    }

    #[test]
    fn test_injects_latest_tool_result_instead_of_older_assistant() {
        let mut body = json!({
            "messages": [
                {"role": "assistant", "content": [{"type": "tool_use", "id": "call_1", "name": "Read", "input": {}}]},
                {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "call_1", "content": "done"}]}
            ]
        });

        inject(&mut body, &default_config());

        assert!(body["messages"][0]["content"][0]
            .get("cache_control")
            .is_none());
        assert!(body["messages"][1]["content"][0]
            .get("cache_control")
            .is_some());
    }
}
