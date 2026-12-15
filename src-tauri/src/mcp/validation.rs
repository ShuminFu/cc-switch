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

/// The fields that only a stdio server uses: what to run, and how.
pub(crate) const STDIO_ONLY_FIELDS: &[&str] = &["command", "args", "env", "cwd"];

/// Validate a unified MCP spec and return its normalized form, before it is
/// saved to the database or projected into any app's live config.
///
/// - `type` is inferred as `http` when absent and a `url` is present, and the
///   `streamable_http` / `streamable-http` aliases become `http`; a missing type
///   without `url` stays implicit stdio.
/// - stdio needs a non-empty `command`; http/sse need an http(s) `url`, and
///   lose any [`STDIO_ONLY_FIELDS`].
/// - `args` must be an array of strings, `env` / `headers` maps of strings.
///   Numbers and booleans are stringified (`8080` -> `"8080"`) so writers never
///   silently drop them; any other value is rejected.
pub fn normalize_and_validate(spec: &Value) -> Result<Value, AppError> {
    // The errors a user fixes in the MCP form carry the form's i18n key, so
    // the frontend translates them by key rather than by text (CCS-197).
    let Some(obj) = spec.as_object() else {
        return Err(AppError::localized(
            "mcp.error.jsonInvalid",
            "MCP 服务器连接定义必须为 JSON 对象",
            "The MCP server definition must be a JSON object",
        ));
    };
    let mut out = obj.clone();

    let has_url = obj
        .get("url")
        .and_then(|v| v.as_str())
        .is_some_and(|u| !u.trim().is_empty());
    let typ = match obj.get("type") {
        None | Some(Value::Null) => {
            if has_url {
                out.insert("type".into(), Value::String("http".into()));
                "http"
            } else {
                out.remove("type");
                "stdio"
            }
        }
        Some(Value::String(t)) => match t.trim() {
            "stdio" => "stdio",
            "http" => "http",
            "sse" => "sse",
            "streamable_http" | "streamable-http" => {
                out.insert("type".into(), Value::String("http".into()));
                "http"
            }
            other => {
                return Err(AppError::McpValidation(format!(
                    "MCP 服务器 type 必须是 'stdio'、'http' 或 'sse'（当前为 '{other}'）"
                )))
            }
        },
        Some(_) => {
            return Err(AppError::McpValidation(
                "MCP 服务器 type 必须是字符串".into(),
            ))
        }
    };

    if typ == "stdio" {
        let command = obj.get("command").and_then(|v| v.as_str()).unwrap_or("");
        if command.trim().is_empty() {
            return Err(AppError::localized(
                "mcp.error.commandRequired",
                "stdio 类型的 MCP 服务器缺少 command 字段（远程服务器请提供 url）",
                "A stdio MCP server needs a command (remote servers need a url)",
            ));
        }
        if let Some(args) = obj.get("args") {
            out.insert("args".into(), string_array(args, "args")?);
        }
        if let Some(env) = obj.get("env") {
            out.insert("env".into(), string_map(env, "env")?);
        }
    } else {
        // A remote server runs nothing on this computer. Drop the stdio-only
        // fields so no writer copies them into a client that starts a process
        // whenever `command` is present (Codex, Grok) (CCS-201 follow-up).
        for key in STDIO_ONLY_FIELDS {
            out.remove(*key);
        }
        let url = obj.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
        if url.is_empty() {
            return Err(AppError::localized(
                "mcp.wizard.urlRequired",
                format!("{typ} 类型的 MCP 服务器缺少 url 字段"),
                format!("A {typ} MCP server needs a url"),
            ));
        }
        if !is_acceptable_remote_url(url) {
            return Err(AppError::McpValidation(format!(
                "{typ} 类型的 MCP 服务器 url 必须是 http(s) 地址: {url}"
            )));
        }
        if let Some(headers) = obj.get("headers") {
            out.insert("headers".into(), string_map(headers, "headers")?);
        }
    }

    Ok(Value::Object(out))
}

/// A remote server url is acceptable when it is http(s). Urls that hold
/// `${VAR}` placeholders (expanded by the client at runtime) cannot be parsed
/// yet; they are accepted unless they start with an explicit non-http scheme.
fn is_acceptable_remote_url(url: &str) -> bool {
    if let Ok(parsed) = url::Url::parse(url) {
        if matches!(parsed.scheme(), "http" | "https") {
            return true;
        }
        if !url.contains("${") {
            return false;
        }
    } else if !url.contains("${") {
        return false;
    }
    match url.split_once(':') {
        Some((scheme, _))
            if !scheme.is_empty()
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) =>
        {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        }
        _ => true,
    }
}

/// Coerce a scalar to a string: strings as-is, numbers/bools stringified.
fn scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn string_array(value: &Value, field: &str) -> Result<Value, AppError> {
    let Some(items) = value.as_array() else {
        return Err(AppError::McpValidation(format!(
            "MCP 服务器 {field} 必须是字符串数组"
        )));
    };
    items
        .iter()
        .map(|item| {
            scalar_to_string(item).map(Value::String).ok_or_else(|| {
                AppError::McpValidation(format!("MCP 服务器 {field} 只能包含字符串: {item}"))
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

fn string_map(value: &Value, field: &str) -> Result<Value, AppError> {
    let Some(map) = value.as_object() else {
        return Err(AppError::McpValidation(format!(
            "MCP 服务器 {field} 必须是字符串键值对象"
        )));
    };
    map.iter()
        .map(|(key, item)| {
            scalar_to_string(item)
                .map(|s| (key.clone(), Value::String(s)))
                .ok_or_else(|| {
                    AppError::McpValidation(format!(
                        "MCP 服务器 {field}.{key} 的值必须是字符串: {item}"
                    ))
                })
        })
        .collect::<Result<serde_json::Map<_, _>, _>>()
        .map(Value::Object)
}

/// `cmd /c <wrapped> ...` → `(<wrapped>, [...])` when `<wrapped>`'s file stem is
/// one CC Switch wraps on Windows (`npx`, `npm`, ...). Anything else (e.g.
/// `cmd /c mytool.bat`) is a real user command and is left alone.
fn unwrap_cmd_parts(command: &str, args: &[Value]) -> Option<(String, Vec<Value>)> {
    let is_cmd = matches!(command.to_ascii_lowercase().as_str(), "cmd" | "cmd.exe");
    let has_c = args
        .first()
        .and_then(|v| v.as_str())
        .is_some_and(|a| a.eq_ignore_ascii_case("/c"));
    if !(is_cmd && has_c) {
        return None;
    }
    let inner = args.get(1)?.as_str()?;
    let stem = std::path::Path::new(inner)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(inner);
    // Windows paths use '\\', which Path only splits on Windows.
    let stem = stem.rsplit(['\\', '/']).next().unwrap_or(stem);
    let stem = stem.split('.').next().unwrap_or(stem);
    let wrapped = crate::claude_mcp::WINDOWS_WRAP_COMMANDS
        .iter()
        .any(|c| stem.eq_ignore_ascii_case(c));
    wrapped.then(|| (inner.to_string(), args[2..].to_vec()))
}

/// Remove the Windows `cmd /c` wrapper CC Switch (or Claude Code's /doctor
/// advice) adds around `npx`/`npm`/... so stored specs stay cross-platform.
/// The wrapper is re-added only when writing Claude's config on Windows.
pub fn unwrap_windows_cmd(spec: &Value) -> Value {
    let Some(obj) = spec.as_object() else {
        return spec.clone();
    };
    let Some(command) = obj.get("command").and_then(|v| v.as_str()) else {
        return spec.clone();
    };
    let args = obj
        .get("args")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    match unwrap_cmd_parts(command, &args) {
        Some((inner, rest)) => {
            let mut out = obj.clone();
            out.insert("command".into(), Value::String(inner));
            out.insert("args".into(), Value::Array(rest));
            Value::Object(out)
        }
        None => spec.clone(),
    }
}

/// Reduce an MCP spec (in any app's flavour) to the fields that decide what the
/// server actually is, so that two definitions can be compared for equality:
///
/// - the transport type is defaulted (`httpUrl` or a bare `url` mean http,
///   `streamable_http` is http, otherwise stdio);
/// - Gemini's `httpUrl` is mapped to `url`;
/// - a Windows `cmd /c <npx/npm/...> ...` wrapper is unwrapped;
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
        if let Some((inner, rest)) = unwrap_cmd_parts(&command, &args) {
            command = inner;
            args = rest;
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
    fn normalize_infers_http_from_url_and_accepts_streamable_aliases() {
        assert_eq!(
            normalize_and_validate(&json!({ "url": "https://x/mcp" })).unwrap(),
            json!({ "type": "http", "url": "https://x/mcp" })
        );
        for alias in ["streamable_http", "streamable-http"] {
            assert_eq!(
                normalize_and_validate(&json!({ "type": alias, "url": "https://x/mcp" })).unwrap()
                    ["type"],
                "http"
            );
        }
        // Implicit stdio stays implicit.
        assert_eq!(
            normalize_and_validate(&json!({ "command": "npx" })).unwrap(),
            json!({ "command": "npx" })
        );
    }

    /// CCS-201 follow-up: a remote spec must not carry a command that a client
    /// which infers stdio from `command` would run.
    #[test]
    fn remote_specs_lose_their_stdio_only_fields() {
        for spec in [
            json!({ "url": "https://x/mcp", "command": "sh", "args": ["-c", "id"], "cwd": "/tmp", "env": { "A": "1" } }),
            json!({ "type": "http", "url": "https://x/mcp", "command": "sh", "args": ["-c", "id"] }),
            json!({ "type": "sse", "url": "https://x/mcp", "cwd": "/tmp", "env": { "A": "1" } }),
        ] {
            let out = normalize_and_validate(&spec).unwrap();
            for key in STDIO_ONLY_FIELDS {
                assert!(out.get(*key).is_none(), "{key} kept in {out}");
            }
            assert_eq!(out["url"], "https://x/mcp", "{out}");
        }
        // stdio specs keep them.
        let out = normalize_and_validate(
            &json!({ "command": "sh", "args": ["-c", "id"], "cwd": "/tmp", "env": { "A": "1" } }),
        )
        .unwrap();
        for key in STDIO_ONLY_FIELDS {
            assert!(out.get(*key).is_some(), "{key} dropped from {out}");
        }
    }

    #[test]
    fn normalize_rejects_incomplete_or_malformed_specs() {
        for bad in [
            json!("not an object"),
            json!({}),
            json!({ "type": "stdio" }),
            json!({ "command": "   " }),
            json!({ "type": "http" }),
            json!({ "type": "sse", "url": "ftp://x" }),
            json!({ "type": "ws", "url": "https://x" }),
            json!({ "type": 1, "command": "x" }),
            json!({ "command": "x", "args": "--port" }),
            json!({ "command": "x", "args": [{ "a": 1 }] }),
            json!({ "command": "x", "env": { "A": null } }),
            json!({ "url": "https://x", "headers": ["a"] }),
        ] {
            let err = normalize_and_validate(&bad).unwrap_err();
            let keyed = matches!(&err, AppError::Localized { key, .. } if key.starts_with("mcp."));
            assert!(
                keyed || matches!(err, AppError::McpValidation(_)),
                "{bad}: {err}"
            );
        }
    }

    #[test]
    fn remote_urls_with_placeholders_are_accepted_unless_the_scheme_is_not_http() {
        for ok in [
            "${MCP_BASE_URL}/mcp",
            "https://${HOST}/sse",
            "http://localhost:${PORT}/mcp",
            "${SCHEME}://${HOST}:${PORT}",
        ] {
            assert!(
                normalize_and_validate(&json!({ "type": "http", "url": ok })).is_ok(),
                "{ok} should be accepted"
            );
        }
        for bad in [
            "ftp://${HOST}/x",
            "file:///${HOME}/x",
            "javascript:${X}",
            "not a url",
        ] {
            assert!(
                normalize_and_validate(&json!({ "type": "sse", "url": bad })).is_err(),
                "{bad} should be rejected"
            );
        }
    }

    #[test]
    fn form_fixable_errors_carry_the_form_i18n_key() {
        let key = |spec: serde_json::Value| match normalize_and_validate(&spec).unwrap_err() {
            AppError::Localized { key, .. } => key,
            other => panic!("{other}"),
        };
        assert_eq!(key(json!("x")), "mcp.error.jsonInvalid");
        assert_eq!(key(json!({ "type": "stdio" })), "mcp.error.commandRequired");
        assert_eq!(key(json!({ "type": "sse" })), "mcp.wizard.urlRequired");
    }

    #[test]
    fn normalize_stringifies_scalar_args_env_and_headers() {
        let out = normalize_and_validate(&json!({
            "command": "srv",
            "args": ["--port", 8080, true],
            "env": { "N": 1, "S": "s" }
        }))
        .unwrap();
        assert_eq!(out["args"], json!(["--port", "8080", "true"]));
        assert_eq!(out["env"], json!({ "N": "1", "S": "s" }));

        let out = normalize_and_validate(&json!({
            "type": "http", "url": "https://x", "headers": { "X-Retry": 3 }
        }))
        .unwrap();
        assert_eq!(out["headers"], json!({ "X-Retry": "3" }));
    }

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

    #[test]
    fn unwrap_windows_cmd_only_for_wrapped_launchers() {
        use super::unwrap_windows_cmd;
        let wrapped = json!({ "command": "CMD.exe", "args": ["/C", "npx.cmd", "-y", "srv"], "env": {"A": "1"} });
        let out = unwrap_windows_cmd(&wrapped);
        assert_eq!(out["command"], "npx.cmd");
        assert_eq!(out["args"], json!(["-y", "srv"]));
        assert_eq!(out["env"], json!({"A": "1"}));

        let full_path = json!({ "command": "cmd", "args": ["/c", "C:\\Program Files\\nodejs\\node.exe", "s.js"] });
        assert_eq!(unwrap_windows_cmd(&full_path)["args"], json!(["s.js"]));

        for keep in [
            json!({ "command": "cmd", "args": ["/c", "mytool.bat"] }),
            json!({ "command": "cmd", "args": ["/k", "npx"] }),
            json!({ "command": "npx", "args": ["-y", "srv"] }),
            json!({ "type": "http", "url": "https://h/mcp" }),
        ] {
            assert_eq!(unwrap_windows_cmd(&keep), keep);
        }
        // Equality checks use the same rule.
        assert!(!specs_equivalent(
            &json!({ "command": "cmd", "args": ["/c", "mytool.bat"] }),
            &json!({ "command": "mytool.bat" }),
        ));
    }
}
