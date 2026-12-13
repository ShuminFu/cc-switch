//! MCP 服务器配置验证模块

use serde_json::Value;

use crate::error::AppError;

/// 基础校验：允许 stdio/http/sse；或省略 type（视为 stdio）。对应必填字段存在
pub fn validate_server_spec(spec: &Value) -> Result<(), AppError> {
    if !spec.is_object() {
        return Err(AppError::McpValidation(
            "MCP 服务器连接定义必须为 JSON 对象".into(),
        ));
    }
    let t_opt = spec.get("type").and_then(|x| x.as_str());
    // 支持三种：stdio/http/sse；若缺省 type 则按 stdio 处理（与社区常见 .mcp.json 一致）
    let is_stdio = t_opt.map(|t| t == "stdio").unwrap_or(true);
    let is_http = t_opt.map(|t| t == "http").unwrap_or(false);
    let is_sse = t_opt.map(|t| t == "sse").unwrap_or(false);

    if !(is_stdio || is_http || is_sse) {
        return Err(AppError::McpValidation(
            "MCP 服务器 type 必须是 'stdio'、'http' 或 'sse'（或省略表示 stdio）".into(),
        ));
    }

    if is_stdio {
        let cmd = spec.get("command").and_then(|x| x.as_str()).unwrap_or("");
        if cmd.trim().is_empty() {
            return Err(AppError::McpValidation(
                "stdio 类型的 MCP 服务器缺少 command 字段".into(),
            ));
        }
    }
    if is_http {
        let url = spec.get("url").and_then(|x| x.as_str()).unwrap_or("");
        if url.trim().is_empty() {
            return Err(AppError::McpValidation(
                "http 类型的 MCP 服务器缺少 url 字段".into(),
            ));
        }
    }
    if is_sse {
        let url = spec.get("url").and_then(|x| x.as_str()).unwrap_or("");
        if url.trim().is_empty() {
            return Err(AppError::McpValidation(
                "sse 类型的 MCP 服务器缺少 url 字段".into(),
            ));
        }
    }
    Ok(())
}

/// 从 MCP 条目中提取服务器规范
pub fn extract_server_spec(entry: &Value) -> Result<Value, AppError> {
    let obj = entry
        .as_object()
        .ok_or_else(|| AppError::McpValidation("MCP 服务器条目必须为 JSON 对象".into()))?;
    let server = obj
        .get("server")
        .ok_or_else(|| AppError::McpValidation("MCP 服务器条目缺少 server 字段".into()))?;

    if !server.is_object() {
        return Err(AppError::McpValidation(
            "MCP 服务器 server 字段必须为 JSON 对象".into(),
        ));
    }

    Ok(server.clone())
}

/// Reduce an MCP spec (in any app's flavour) to the fields that decide what the
/// server actually is, so that two definitions can be compared for equality:
///
/// - the transport type is defaulted (`httpUrl` or a bare `url` mean http,
///   `streamable_http` is http, otherwise stdio);
/// - Gemini's `httpUrl` is mapped to `url`;
/// - a Windows `cmd /c <command> ...` wrapper is unwrapped;
/// - UI/app-specific fields (enabled, timeouts, names, ...) and empty
///   `args`/`env`/`headers`/`cwd` are dropped.
pub fn normalize_spec(spec: &Value) -> Value {
    use serde_json::{json, Map};

    let Some(obj) = spec.as_object() else {
        return spec.clone();
    };
    let url = obj
        .get("url")
        .or_else(|| obj.get("httpUrl"))
        .and_then(|v| v.as_str());
    let typ = match obj.get("type").and_then(|v| v.as_str()) {
        Some("streamable_http" | "streamable-http") => "http",
        Some(t) => t,
        None if obj.contains_key("httpUrl") => "http",
        None if url.is_some() => "http",
        None => "stdio",
    };

    let non_empty_obj = |key: &str| {
        obj.get(key)
            .and_then(|v| v.as_object())
            .filter(|m| !m.is_empty())
            .map(|m| Value::Object(m.clone()))
    };

    let mut out = Map::new();
    out.insert("type".into(), json!(typ));
    if typ == "stdio" {
        let mut command = obj
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut args: Vec<Value> = obj
            .get("args")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let is_cmd = matches!(command.to_ascii_lowercase().as_str(), "cmd" | "cmd.exe");
        let has_c = args
            .first()
            .and_then(|v| v.as_str())
            .is_some_and(|a| a.eq_ignore_ascii_case("/c"));
        if is_cmd && has_c && args.len() >= 2 {
            if let Some(inner) = args[1].as_str() {
                command = inner.to_string();
                args.drain(..2);
            }
        }
        out.insert("command".into(), json!(command));
        if !args.is_empty() {
            out.insert("args".into(), Value::Array(args));
        }
        if let Some(env) = non_empty_obj("env") {
            out.insert("env".into(), env);
        }
        if let Some(cwd) = obj
            .get("cwd")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            out.insert("cwd".into(), json!(cwd));
        }
    } else {
        out.insert("url".into(), json!(url.unwrap_or("")));
        if let Some(headers) = non_empty_obj("headers").or_else(|| non_empty_obj("http_headers")) {
            out.insert("headers".into(), headers);
        }
    }
    Value::Object(out)
}

/// Whether two specs describe the same server once normalized.
pub fn specs_equivalent(a: &Value, b: &Value) -> bool {
    normalize_spec(a) == normalize_spec(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn equivalent_specs_across_app_flavours() {
        // Claude http vs Gemini (read back as type http) vs bare url.
        assert!(specs_equivalent(
            &json!({ "type": "http", "url": "https://h/mcp" }),
            &json!({ "httpUrl": "https://h/mcp", "timeout": 300000 })
        ));
        assert!(specs_equivalent(
            &json!({ "type": "http", "url": "https://h/mcp", "headers": {} }),
            &json!({ "url": "https://h/mcp", "enabled": true })
        ));
        // Windows cmd /c wrapper and implicit stdio.
        assert!(specs_equivalent(
            &json!({ "type": "stdio", "command": "cmd", "args": ["/c", "npx", "-y", "srv"] }),
            &json!({ "command": "npx", "args": ["-y", "srv"], "env": {} })
        ));
    }

    #[test]
    fn different_specs_are_detected() {
        assert!(!specs_equivalent(
            &json!({ "command": "npx", "args": ["fs", "/work/a"] }),
            &json!({ "command": "npx", "args": ["fs", "/work/b"] })
        ));
        assert!(!specs_equivalent(
            &json!({ "command": "docker", "args": ["run", "gh"] }),
            &json!({ "type": "http", "url": "https://gh/mcp" })
        ));
        assert!(!specs_equivalent(
            &json!({ "type": "sse", "url": "https://h/sse" }),
            &json!({ "type": "http", "url": "https://h/sse" })
        ));
        assert!(!specs_equivalent(
            &json!({ "command": "x", "env": { "TOKEN": "a" } }),
            &json!({ "command": "x", "env": { "TOKEN": "b" } })
        ));
    }
}
