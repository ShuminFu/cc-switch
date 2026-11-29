//! MCP 服务器配置验证模块

use serde_json::Value;

use crate::error::AppError;

/// 规范化 MCP 服务器定义（MCP-05/07）：
/// - `streamable-http` / `streamableHttp` / `streamable_http` 归一为 `http`
/// - 缺省 type 且只有 url 时推断为 `http`（`/sse` 结尾推断为 `sse`）
pub fn normalize_server_spec(spec: &mut Value) {
    let Some(obj) = spec.as_object_mut() else {
        return;
    };
    let current = obj.get("type").and_then(|v| v.as_str()).map(str::to_string);
    let normalized = match current.as_deref() {
        Some(t)
            if t.eq_ignore_ascii_case("streamable-http")
                || t.eq_ignore_ascii_case("streamablehttp")
                || t.eq_ignore_ascii_case("streamable_http") =>
        {
            Some("http".to_string())
        }
        None if obj.contains_key("url") && !obj.contains_key("command") => {
            let url = obj.get("url").and_then(|v| v.as_str()).unwrap_or("");
            Some(infer_remote_type(url).to_string())
        }
        _ => None,
    };
    if let Some(t) = normalized {
        obj.insert("type".into(), Value::String(t));
    }
}

/// 远程 MCP 服务器的传输类型推断：URL 以 `/sse` 结尾视为旧版 SSE，其余为 Streamable HTTP
pub fn infer_remote_type(url: &str) -> &'static str {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    if path.to_ascii_lowercase().ends_with("/sse") {
        "sse"
    } else {
        "http"
    }
}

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
    if is_http || is_sse {
        let url = spec
            .get("url")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(AppError::McpValidation(
                "远程 MCP 服务器的 url 必须以 http:// 或 https:// 开头".into(),
            ));
        }
    }
    if let Some(args) = spec.get("args") {
        let ok = args
            .as_array()
            .is_some_and(|a| a.iter().all(|v| v.is_string()));
        if !ok {
            return Err(AppError::McpValidation("args 必须为字符串数组".into()));
        }
    }
    for field in ["env", "headers"] {
        if let Some(map) = spec.get(field) {
            let ok = map
                .as_object()
                .is_some_and(|m| m.values().all(|v| v.is_string()));
            if !ok {
                return Err(AppError::McpValidation(format!(
                    "{field} 必须为字符串到字符串的映射"
                )));
            }
        }
    }
    Ok(())
}

/// 校验服务器 ID：非空、不含控制字符
pub fn validate_server_id(id: &str) -> Result<(), AppError> {
    if id.trim().is_empty() {
        return Err(AppError::McpValidation("MCP 服务器 ID 不能为空".into()));
    }
    if id.chars().any(|c| c.is_control()) {
        return Err(AppError::McpValidation(
            "MCP 服务器 ID 不能包含控制字符".into(),
        ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_streamable_http_aliases_and_infers_remote_type() {
        for alias in ["streamable-http", "streamableHttp", "streamable_http"] {
            let mut v = json!({"type": alias, "url": "https://x/mcp"});
            normalize_server_spec(&mut v);
            assert_eq!(v["type"], "http");
        }
        let mut v = json!({"url": "https://x/mcp"});
        normalize_server_spec(&mut v);
        assert_eq!(v["type"], "http");
        let mut v = json!({"url": "https://x/sse/"});
        normalize_server_spec(&mut v);
        assert_eq!(v["type"], "sse");
    }

    #[test]
    fn rejects_malformed_specs() {
        assert!(validate_server_spec(&json!({"command": "npx", "args": "oops"})).is_err());
        assert!(validate_server_spec(&json!({"command": "npx", "env": {"A": 1}})).is_err());
        assert!(validate_server_spec(&json!({"type": "http", "url": "ftp://x"})).is_err());
        assert!(validate_server_spec(
            &json!({"type": "http", "url": "https://x", "headers": {"A": "b"}})
        )
        .is_ok());
        assert!(validate_server_id("").is_err());
        assert!(validate_server_id("a\nb").is_err());
        assert!(validate_server_id("my-server").is_ok());
    }
}
