//! Cache 断点注入器
//!
//! 在请求转发前自动注入 cache_control 标记，启用 Bedrock Prompt Caching

use super::types::OptimizerConfig;
use serde_json::{json, Value};

/// 在请求体关键位置注入 cache_control 断点
pub fn inject(body: &mut Value, config: &OptimizerConfig) {
    if !config.enabled || !config.cache_injection {
        return;
    }

    let scan = scan_existing(body);
    let existing = scan.count;
    // TTL 必须单调不增（1h 断点不能出现在 5m 断点之后）：位于调用方最后一个
    // 1h 断点之前的注入断点也使用 1h（PRX-18）。
    let cc_for = |pos: BpPos| -> Value {
        match scan.last_1h {
            Some(last) if pos < last => json!({"type": "ephemeral", "ttl": "1h"}),
            _ => make_cache_control(),
        }
    };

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

    let mut injected = Vec::new();

    // (a) tools 末尾
    if budget > 0 {
        if let Some(tools) = body.get_mut("tools").and_then(|t| t.as_array_mut()) {
            let idx = tools.len().saturating_sub(1);
            if let Some(last) = tools.last_mut() {
                if last.get("cache_control").is_none() {
                    if let Some(o) = last.as_object_mut() {
                        o.insert("cache_control".to_string(), cc_for((0, idx, 0)));
                    }
                    budget -= 1;
                    injected.push("tools");
                }
            }
        }
    }

    // (b) system 末尾
    if budget > 0 {
        // 字符串 system → 转为数组
        if let Some(text) = body
            .get("system")
            .and_then(|s| s.as_str())
            .map(str::to_string)
        {
            body["system"] = json!([{"type": "text", "text": text}]);
        }

        if let Some(system) = body.get_mut("system").and_then(|s| s.as_array_mut()) {
            let idx = system.len().saturating_sub(1);
            if let Some(last) = system.last_mut() {
                if last.get("cache_control").is_none() {
                    if let Some(o) = last.as_object_mut() {
                        o.insert("cache_control".to_string(), cc_for((1, idx, 0)));
                    }
                    budget -= 1;
                    injected.push("system");
                }
            }
        }
    }

    // (c) 最后一条可缓存消息的最后一个非 thinking block。工具循环通常以
    // user/tool_result 结束；只标 assistant 会让最新稳定前缀无法命中缓存。
    if budget > 0 {
        if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
            for (i, message) in messages.iter_mut().enumerate().rev() {
                if inject_message_breakpoint(message, |j| cc_for((2, i, j))) {
                    budget -= 1;
                    injected.push("msgs-latest");
                    break;
                }
            }

            // (d) A second, older user anchor helps long tool-result turns where
            // the stable prefix falls outside Anthropic's 20-block lookback from
            // the newest breakpoint. Keep this best-effort and inside the 4-BP cap.
            if budget > 0 && messages.len() >= 4 {
                let mut user_count = 0;
                for (i, message) in messages.iter_mut().enumerate().rev() {
                    if message.get("role").and_then(Value::as_str) != Some("user") {
                        continue;
                    }
                    user_count += 1;
                    if user_count == 2 {
                        if inject_message_breakpoint(message, |j| cc_for((2, i, j))) {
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
        if scan.last_1h.is_some() {
            "1h-prefix"
        } else {
            "5m"
        },
    );
}

fn inject_message_breakpoint(message: &mut Value, cc_for: impl Fn(usize) -> Value) -> bool {
    let Some(content) = message.get_mut("content").and_then(Value::as_array_mut) else {
        return false;
    };
    let Some((j, block)) = content.iter_mut().enumerate().rev().find(|(_, block)| {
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
    object.insert("cache_control".to_string(), cc_for(j));
    true
}

fn make_cache_control() -> Value {
    json!({"type": "ephemeral"})
}

/// 断点在请求中的位置：(区段, 外层索引, 内层索引)。tools=0, system=1, messages=2。
/// Anthropic 按 tools → system → messages 的顺序处理缓存前缀。
type BpPos = (u8, usize, usize);

/// 已有断点的统计：总数（含 `tool_result.content[]` 等嵌套块，PRX-18）
/// 以及最后一个 1h TTL 断点的位置。
struct ExistingBreakpoints {
    count: usize,
    last_1h: Option<BpPos>,
}

#[cfg(test)]
fn count_existing(body: &Value) -> usize {
    scan_existing(body).count
}

fn scan_existing(body: &Value) -> ExistingBreakpoints {
    let mut out = ExistingBreakpoints {
        count: 0,
        last_1h: None,
    };
    let record = |value: &Value, pos: BpPos, out: &mut ExistingBreakpoints| {
        visit_cache_controls(value, &mut |cc| {
            out.count += 1;
            if cc.get("ttl").and_then(Value::as_str) == Some("1h")
                && out.last_1h.is_none_or(|p| p < pos)
            {
                out.last_1h = Some(pos);
            }
        });
    };

    if let Some(tools) = body.get("tools").and_then(|t| t.as_array()) {
        for (i, tool) in tools.iter().enumerate() {
            record(tool, (0, i, 0), &mut out);
        }
    }
    if let Some(system) = body.get("system").and_then(|s| s.as_array()) {
        for (i, block) in system.iter().enumerate() {
            record(block, (1, i, 0), &mut out);
        }
    }
    if let Some(messages) = body.get("messages").and_then(|m| m.as_array()) {
        for (i, msg) in messages.iter().enumerate() {
            if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                for (j, block) in content.iter().enumerate() {
                    record(block, (2, i, j), &mut out);
                }
            }
        }
    }
    out
}

/// 递归访问块内所有 `cache_control` 值（块自身及嵌套的 `content[]`）。
/// 不进入 `input` 等用户数据字段，避免把工具参数里的同名键误计。
fn visit_cache_controls(value: &Value, f: &mut dyn FnMut(&Value)) {
    let Some(obj) = value.as_object() else {
        return;
    };
    if let Some(cc) = obj.get("cache_control") {
        f(cc);
    }
    if let Some(children) = obj.get("content").and_then(Value::as_array) {
        for child in children {
            visit_cache_controls(child, f);
        }
    }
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

    #[test]
    fn caller_1h_breakpoint_upgrades_earlier_injected_ttl() {
        let mut body = json!({
            "tools": [{"name": "t"}],
            "system": [{"type": "text", "text": "sys"}],
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": "q", "cache_control": {"type": "ephemeral", "ttl": "1h"}}
                ]}
            ]
        });

        inject(&mut body, &default_config());

        assert_eq!(body["tools"][0]["cache_control"]["ttl"], "1h");
        assert_eq!(body["system"][0]["cache_control"]["ttl"], "1h");
    }

    #[test]
    fn breakpoints_after_last_1h_keep_default_ttl() {
        let mut body = json!({
            "system": [{"type": "text", "text": "sys", "cache_control": {"type": "ephemeral", "ttl": "1h"}}],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "q"}]}
            ]
        });

        inject(&mut body, &default_config());

        let cc = &body["messages"][0]["content"][0]["cache_control"];
        assert_eq!(cc["type"], "ephemeral");
        assert!(cc.get("ttl").is_none());
    }

    #[test]
    fn nested_tool_result_breakpoints_count_toward_limit() {
        let marked = json!({"type": "text", "text": "x", "cache_control": {"type": "ephemeral"}});
        let body = json!({
            "messages": [
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "a", "content": [marked.clone(), marked.clone()]},
                    {"type": "tool_result", "tool_use_id": "b", "content": [marked.clone(), marked]}
                ]}
            ]
        });
        assert_eq!(count_existing(&body), 4);

        let mut body = body;
        let before = body.clone();
        inject(&mut body, &default_config());
        assert_eq!(body, before, "budget exhausted by nested breakpoints");
    }
}
