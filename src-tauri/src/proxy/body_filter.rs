//! 请求体过滤模块
//!
//! 过滤不应透传到上游的私有参数，防止内部信息泄露。
//!
//! ## 过滤规则
//! - 以 `_` 开头的字段被视为私有参数，会在嵌套对象和数组中递归过滤
//! - JSON Schema 的 properties / patternProperties / definitions / $defs 名称
//!   是用户定义的字段名，不按私有参数过滤
//! - 以下位置承载用户 / 工具数据，其内部任何字段都原样保留：
//!   - `type` 为 `tool_use` / `server_tool_use` / `mcp_tool_use` 的块的 `input`
//!   - Gemini `functionCall.args` 与 `functionResponse.response`
//!   - JSON Schema 关键字 `default` / `examples` / `const` / `enum` 的值
//!
//! ## 使用场景
//! - `_internal_id`: 内部追踪 ID
//! - `_debug_mode`: 调试标记
//! - `_session_token`: 会话令牌
//! - `_client_version`: 客户端版本

use serde_json::{Map, Value};

/// 当前对象所处的过滤上下文
#[derive(Clone, Copy)]
enum Ctx {
    /// 普通对象：移除 `_` 前缀字段
    Normal,
    /// 普通对象，但指定键的值是不透明的用户数据（如 `functionCall.args`）
    NormalWithOpaque(&'static str),
    /// JSON Schema 名称映射：键是用户定义的字段名，全部保留
    SchemaNameMap,
    /// 用户 / 工具数据：整棵子树原样保留
    Opaque,
}

/// 原地过滤私有参数（以 `_` 开头的字段）
///
/// 单次遍历完成，工具调用参数、Schema 取值等用户数据保持原样。
///
/// # Example
/// ```ignore
/// let mut body = json!({
///     "model": "claude-3",
///     "_internal_id": "abc123",
///     "messages": [{"role": "user", "content": "hello", "_token": "secret"}]
/// });
/// strip_private_keys(&mut body);
/// // body 中不包含 _internal_id 和 _token
/// ```
pub fn strip_private_keys(value: &mut Value) {
    // 仅在 debug 日志开启时收集被移除的键名，避免热路径上的额外分配
    let mut removed = log::log_enabled!(log::Level::Debug).then(Vec::new);
    strip_value(value, Ctx::Normal, &mut removed);
    if let Some(removed) = removed.filter(|keys| !keys.is_empty()) {
        log::debug!("[BodyFilter] 过滤私有参数: {removed:?}");
    }
}

#[cfg(test)]
pub fn filter_private_params(mut body: Value) -> Value {
    strip_private_keys(&mut body);
    body
}

fn strip_value(value: &mut Value, ctx: Ctx, removed: &mut Option<Vec<String>>) {
    if matches!(ctx, Ctx::Opaque) {
        return;
    }
    match value {
        Value::Object(map) => strip_object(map, ctx, removed),
        // 数组元素沿用数组所在位置的上下文
        Value::Array(items) => {
            for item in items {
                strip_value(item, ctx, removed);
            }
        }
        _ => {}
    }
}

fn strip_object(map: &mut Map<String, Value>, ctx: Ctx, removed: &mut Option<Vec<String>>) {
    let opaque_key = match ctx {
        Ctx::Opaque => return,
        Ctx::SchemaNameMap => {
            // 键是字段名而非关键字，因此不按关键字推导子上下文
            for (key, child) in map.iter_mut() {
                let child_ctx = if is_schema_name_map_key(key) {
                    Ctx::SchemaNameMap
                } else {
                    Ctx::Normal
                };
                strip_value(child, child_ctx, removed);
            }
            return;
        }
        Ctx::NormalWithOpaque(key) => Some(key),
        Ctx::Normal => is_tool_use_block(map).then_some("input"),
    };

    map.retain(|key, child| {
        if key.starts_with('_') {
            if let Some(removed) = removed.as_mut() {
                removed.push(key.clone());
            }
            return false;
        }
        let child_ctx = if opaque_key == Some(key.as_str()) {
            Ctx::Opaque
        } else {
            child_ctx_for_key(key)
        };
        strip_value(child, child_ctx, removed);
        true
    });
}

fn child_ctx_for_key(key: &str) -> Ctx {
    match key {
        "properties" | "patternProperties" | "definitions" | "$defs" => Ctx::SchemaNameMap,
        "default" | "examples" | "const" | "enum" => Ctx::Opaque,
        "functionCall" | "function_call" => Ctx::NormalWithOpaque("args"),
        "functionResponse" | "function_response" => Ctx::NormalWithOpaque("response"),
        _ => Ctx::Normal,
    }
}

fn is_schema_name_map_key(key: &str) -> bool {
    matches!(child_ctx_for_key(key), Ctx::SchemaNameMap)
}

fn is_tool_use_block(map: &Map<String, Value>) -> bool {
    matches!(
        map.get("type").and_then(Value::as_str),
        Some("tool_use" | "server_tool_use" | "mcp_tool_use")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_filter_top_level_private_params() {
        let input = json!({
            "model": "claude-3",
            "_internal_id": "abc123",
            "_debug": true,
            "max_tokens": 1024
        });

        let output = filter_private_params(input);

        assert!(output.get("model").is_some());
        assert!(output.get("max_tokens").is_some());
        assert!(output.get("_internal_id").is_none());
        assert!(output.get("_debug").is_none());
    }

    #[test]
    fn test_filter_nested_private_params() {
        let input = json!({
            "model": "claude-3",
            "messages": [
                {
                    "role": "user",
                    "content": "hello",
                    "_session_token": "secret"
                }
            ],
            "metadata": {
                "user_id": "user-1",
                "_tracking_id": "track-1"
            }
        });

        let output = filter_private_params(input);

        // 顶级字段保留
        assert!(output.get("model").is_some());
        assert!(output.get("messages").is_some());
        assert!(output.get("metadata").is_some());

        // messages 数组中的私有参数被过滤
        let messages = output.get("messages").unwrap().as_array().unwrap();
        assert!(messages[0].get("role").is_some());
        assert!(messages[0].get("content").is_some());
        assert!(messages[0].get("_session_token").is_none());

        // metadata 对象中的私有参数被过滤
        let metadata = output.get("metadata").unwrap();
        assert!(metadata.get("user_id").is_some());
        assert!(metadata.get("_tracking_id").is_none());
    }

    #[test]
    fn test_filter_deeply_nested() {
        let input = json!({
            "level1": {
                "level2": {
                    "level3": {
                        "keep": "value",
                        "_remove": "secret"
                    }
                }
            }
        });

        let output = filter_private_params(input);

        let level3 = output
            .get("level1")
            .unwrap()
            .get("level2")
            .unwrap()
            .get("level3")
            .unwrap();

        assert!(level3.get("keep").is_some());
        assert!(level3.get("_remove").is_none());
    }

    #[test]
    fn test_filter_array_of_objects() {
        let input = json!({
            "items": [
                {"id": 1, "_secret": "a"},
                {"id": 2, "_secret": "b"},
                {"id": 3, "_secret": "c"}
            ]
        });

        let output = filter_private_params(input);
        let items = output.get("items").unwrap().as_array().unwrap();

        for item in items {
            assert!(item.get("id").is_some());
            assert!(item.get("_secret").is_none());
        }
    }

    #[test]
    fn test_no_private_params() {
        let input = json!({
            "model": "claude-3",
            "messages": [{"role": "user", "content": "hello"}]
        });

        let output = filter_private_params(input.clone());

        // 无私有参数时，输出应与输入相同
        assert_eq!(input, output);
    }

    #[test]
    fn test_empty_object() {
        let input = json!({});
        let output = filter_private_params(input);
        assert_eq!(output, json!({}));
    }

    #[test]
    fn test_primitive_values() {
        // 原始值不应被修改
        assert_eq!(filter_private_params(json!(42)), json!(42));
        assert_eq!(filter_private_params(json!("string")), json!("string"));
        assert_eq!(filter_private_params(json!(true)), json!(true));
        assert_eq!(filter_private_params(json!(null)), json!(null));
    }

    #[test]
    fn test_preserves_tool_use_input() {
        let input = json!({
            "_metadata": {"trace": "drop"},
            "messages": [
                {
                    "role": "assistant",
                    "_ts": 1,
                    "content": [
                        {
                            "type": "tool_use",
                            "id": "toolu_1",
                            "name": "mongo_find",
                            "_cache_hint": "drop",
                            "input": {"_id": "65f0", "filter": {"_links": [{"_rel": "self"}]}}
                        },
                        {
                            "type": "server_tool_use",
                            "id": "srvtoolu_1",
                            "name": "web_search",
                            "input": {"_query": "rust"}
                        },
                        {
                            "type": "mcp_tool_use",
                            "id": "mcptoolu_1",
                            "name": "lookup",
                            "server_name": "db",
                            "input": {"_id": "a1"}
                        }
                    ]
                }
            ]
        });

        let output = filter_private_params(input);
        let message = &output["messages"][0];
        let blocks = message["content"].as_array().unwrap();

        assert!(output.get("_metadata").is_none());
        assert!(message.get("_ts").is_none());
        assert!(blocks[0].get("_cache_hint").is_none());
        assert_eq!(
            blocks[0]["input"],
            json!({"_id": "65f0", "filter": {"_links": [{"_rel": "self"}]}})
        );
        assert_eq!(blocks[1]["input"], json!({"_query": "rust"}));
        assert_eq!(blocks[2]["input"], json!({"_id": "a1"}));
    }

    #[test]
    fn test_input_outside_tool_use_is_still_filtered() {
        let input = json!({
            "content": [
                {"type": "text", "text": "hi", "input": {"_secret": "drop", "keep": 1}},
                {"input": {"_secret": "drop"}}
            ]
        });

        let output = filter_private_params(input);

        assert_eq!(output["content"][0]["input"], json!({"keep": 1}));
        assert_eq!(output["content"][1]["input"], json!({}));
    }

    #[test]
    fn test_preserves_gemini_function_call_args_and_response() {
        let input = json!({
            "contents": [
                {
                    "role": "model",
                    "_ts": 1,
                    "parts": [
                        {
                            "_thought_hint": "drop",
                            "functionCall": {
                                "name": "mongo_find",
                                "_private": "drop",
                                "args": {"_id": "65f0", "nested": {"_x": 1}}
                            }
                        }
                    ]
                },
                {
                    "role": "user",
                    "parts": [
                        {
                            "functionResponse": {
                                "name": "mongo_find",
                                "response": {"_links": {"self": "/a"}, "items": [{"_id": 1}]}
                            }
                        }
                    ]
                }
            ]
        });

        let output = filter_private_params(input);
        let call_part = &output["contents"][0]["parts"][0];
        let response_part = &output["contents"][1]["parts"][0];

        assert!(output["contents"][0].get("_ts").is_none());
        assert!(call_part.get("_thought_hint").is_none());
        assert!(call_part["functionCall"].get("_private").is_none());
        assert_eq!(
            call_part["functionCall"]["args"],
            json!({"_id": "65f0", "nested": {"_x": 1}})
        );
        assert_eq!(
            response_part["functionResponse"]["response"],
            json!({"_links": {"self": "/a"}, "items": [{"_id": 1}]})
        );
    }

    #[test]
    fn test_preserves_json_schema_keyword_values() {
        let input = json!({
            "tools": [
                {
                    "name": "lookup",
                    "input_schema": {
                        "type": "object",
                        "_private_schema_note": "drop",
                        "default": {"_id": "x"},
                        "examples": [{"_id": "y"}],
                        "properties": {
                            "filter": {
                                "type": "object",
                                "_note": "drop",
                                "const": {"_links": []},
                                "enum": [{"_id": 1}, {"_id": 2}]
                            },
                            "default": {"type": "string", "_note": "drop"}
                        }
                    }
                }
            ]
        });

        let output = filter_private_params(input);
        let schema = &output["tools"][0]["input_schema"];
        let filter = &schema["properties"]["filter"];

        assert!(schema.get("_private_schema_note").is_none());
        assert_eq!(schema["default"], json!({"_id": "x"}));
        assert_eq!(schema["examples"], json!([{"_id": "y"}]));
        assert!(filter.get("_note").is_none());
        assert_eq!(filter["const"], json!({"_links": []}));
        assert_eq!(filter["enum"], json!([{"_id": 1}, {"_id": 2}]));
        // 名为 default 的属性是字段名而非关键字，其 Schema 仍按普通对象过滤
        assert_eq!(schema["properties"]["default"], json!({"type": "string"}));
    }

    #[test]
    fn test_preserves_json_schema_property_names_with_underscore() {
        let input = json!({
            "tools": [
                {
                    "name": "lookup",
                    "input_schema": {
                        "type": "object",
                        "properties": {
                            "_id": {"type": "string", "_internal_note": "remove"},
                            "_meta": {"type": "object"}
                        },
                        "_private_schema_note": "remove"
                    }
                }
            ]
        });

        let output = filter_private_params(input);
        let schema = &output["tools"][0]["input_schema"];

        assert!(schema["properties"].get("_id").is_some());
        assert!(schema["properties"].get("_meta").is_some());
        assert!(schema["properties"]["_id"].get("_internal_note").is_none());
        assert!(schema.get("_private_schema_note").is_none());
    }

    #[test]
    fn test_strip_private_keys_in_place() {
        let mut body = json!({
            "model": "claude-3",
            "_internal_id": "abc123",
            "metadata": {"user_id": "u", "_tracking_id": "t"}
        });

        strip_private_keys(&mut body);

        assert_eq!(
            body,
            json!({"model": "claude-3", "metadata": {"user_id": "u"}})
        );
    }
}
