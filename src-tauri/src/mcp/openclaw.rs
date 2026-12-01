//! OpenClaw MCP 同步和导入模块（FEAT-10）
//!
//! OpenClaw 2026.11 起在 `~/.openclaw/openclaw.json`（JSON5）的 `mcp.servers`
//! 保存 MCP 服务器定义（`openclaw mcp list/set/unset` 管理的同一块配置）。
//!
//! ## 格式差异
//!
//! | CC Switch 统一格式        | OpenClaw `mcp.servers.<name>`          |
//! |--------------------------|-----------------------------------------|
//! | `type: "stdio"`          | 省略 `transport`（默认 stdio）          |
//! | `command` / `args` / `env` / `cwd` | 同名字段                      |
//! | `type: "http"`           | `transport: "streamable-http"`          |
//! | `type: "sse"`            | `transport: "sse"`                      |
//! | `url` / `headers`        | 同名字段                                |
//!
//! OpenClaw 专有字段（`enabled`、超时、`toolFilter`、`codex`、OAuth/TLS 设置）
//! 不在统一结构中建模，同步时保留用户在 OpenClaw 中的取值。

use serde_json::{Map, Value};
use std::collections::HashMap;

use crate::app_config::{McpApps, McpServer, MultiAppConfig};
use crate::error::AppError;
use crate::openclaw_config;

use super::validation::validate_server_spec;

/// OpenClaw 配置目录存在时才同步（与其它应用一致：未安装时不创建文件）
fn should_sync_openclaw_mcp() -> bool {
    openclaw_config::get_openclaw_dir().exists()
}

/// 与传输方式无关、需要保留的 OpenClaw 专有字段
const PRESERVED_FIELDS: &[&str] = &[
    "enabled",
    "connectionTimeoutMs",
    "requestTimeoutMs",
    "supportsParallelToolCalls",
    "toolFilter",
    "codex",
];

/// 仅对远程（HTTP/SSE）服务器有意义的 OpenClaw 专有字段；OpenClaw 拒绝
/// 同时带 `command` 与 HTTP 选项的条目，所以改成 stdio 时不保留它们。
const PRESERVED_REMOTE_FIELDS: &[&str] = &["auth", "oauth", "sslVerify", "clientCert", "clientKey"];

/// OpenClaw 的 env / headers 值可以是字符串、数字或布尔；统一结构只用字符串
fn string_map(value: Option<&Value>) -> Option<Value> {
    let obj = value?.as_object()?;
    if obj.is_empty() {
        return None;
    }
    let mut out = Map::new();
    for (k, v) in obj {
        let s = match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => continue,
        };
        out.insert(k.clone(), Value::String(s));
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

fn non_blank_str(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// CC Switch 统一格式 → OpenClaw `mcp.servers` 条目
pub fn convert_to_openclaw_format(spec: &Value) -> Result<Value, AppError> {
    let obj = spec
        .as_object()
        .ok_or_else(|| AppError::McpValidation("MCP spec must be a JSON object".into()))?;
    let typ = obj.get("type").and_then(Value::as_str).unwrap_or("stdio");
    let mut out = Map::new();
    match typ {
        "stdio" => {
            let command = non_blank_str(obj, "command").ok_or_else(|| {
                AppError::McpValidation("stdio MCP server requires a command".into())
            })?;
            out.insert("command".into(), Value::String(command));
            if let Some(args) = obj.get("args").and_then(Value::as_array) {
                if !args.is_empty() {
                    out.insert("args".into(), Value::Array(args.clone()));
                }
            }
            if let Some(env) = string_map(obj.get("env")) {
                out.insert("env".into(), env);
            }
            if let Some(cwd) = non_blank_str(obj, "cwd") {
                out.insert("cwd".into(), Value::String(cwd));
            }
        }
        "http" | "sse" => {
            let url = non_blank_str(obj, "url").ok_or_else(|| {
                AppError::McpValidation(format!("{typ} MCP server requires a url"))
            })?;
            out.insert("url".into(), Value::String(url));
            let transport = if typ == "sse" {
                "sse"
            } else {
                "streamable-http"
            };
            out.insert("transport".into(), Value::String(transport.into()));
            if let Some(headers) = string_map(obj.get("headers")) {
                out.insert("headers".into(), headers);
            }
        }
        other => {
            return Err(AppError::McpValidation(format!(
                "Unknown MCP type: {other}"
            )))
        }
    }
    Ok(Value::Object(out))
}

/// OpenClaw `mcp.servers` 条目 → CC Switch 统一格式
///
/// 也接受 OpenClaw 自己会迁移的旧写法：`type: "http"|"sse"` 别名与
/// `workingDirectory`。
pub fn convert_from_openclaw_format(spec: &Value) -> Result<Value, AppError> {
    let obj = spec
        .as_object()
        .ok_or_else(|| AppError::McpValidation("OpenClaw MCP spec must be a JSON object".into()))?;
    let mut out = Map::new();
    if let Some(command) = non_blank_str(obj, "command") {
        out.insert("type".into(), Value::String("stdio".into()));
        out.insert("command".into(), Value::String(command));
        if let Some(args) = obj.get("args").and_then(Value::as_array) {
            if !args.is_empty() {
                out.insert("args".into(), Value::Array(args.clone()));
            }
        }
        if let Some(env) = string_map(obj.get("env")) {
            out.insert("env".into(), env);
        }
        if let Some(cwd) =
            non_blank_str(obj, "cwd").or_else(|| non_blank_str(obj, "workingDirectory"))
        {
            out.insert("cwd".into(), Value::String(cwd));
        }
    } else if let Some(url) = non_blank_str(obj, "url") {
        let transport = non_blank_str(obj, "transport")
            .or_else(|| non_blank_str(obj, "type"))
            .map(|t| t.to_ascii_lowercase());
        let typ = match transport.as_deref() {
            Some("sse") => "sse",
            Some("streamable-http") | Some("http") => "http",
            None => "http",
            Some(other) => {
                return Err(AppError::McpValidation(format!(
                    "Unknown OpenClaw MCP transport: {other}"
                )))
            }
        };
        out.insert("type".into(), Value::String(typ.into()));
        out.insert("url".into(), Value::String(url));
        if let Some(headers) = string_map(obj.get("headers")) {
            out.insert("headers".into(), headers);
        }
    } else {
        return Err(AppError::McpValidation(
            "OpenClaw MCP server needs a command or a url".into(),
        ));
    }
    Ok(Value::Object(out))
}

/// 核心字段以 CC Switch 为准；OpenClaw 专有字段保留现值
pub(crate) fn merge_openclaw_mcp_entry(existing: &Value, mut incoming: Value) -> Value {
    if let (Some(existing_obj), Some(incoming_obj)) =
        (existing.as_object(), incoming.as_object_mut())
    {
        let is_remote = incoming_obj.contains_key("url");
        let remote_fields: &[&str] = if is_remote {
            PRESERVED_REMOTE_FIELDS
        } else {
            &[]
        };
        for field in PRESERVED_FIELDS.iter().chain(remote_fields) {
            if let Some(val) = existing_obj.get(*field) {
                incoming_obj.insert((*field).to_string(), val.clone());
            }
        }
    }
    incoming
}

/// 同步单个服务器到 OpenClaw
pub fn sync_single_server_to_openclaw(
    _config: &MultiAppConfig,
    id: &str,
    server_spec: &Value,
) -> Result<(), AppError> {
    project_servers_to_openclaw(&[(id, server_spec)], &[])
}

/// 一次读写完成整批投影：`upserts` 写入（保留 OpenClaw 专有字段），`removes`
/// 删除，未托管条目不动；内容无变化时不写文件。
pub fn project_servers_to_openclaw(
    upserts: &[(&str, &Value)],
    removes: &[&str],
) -> Result<(), AppError> {
    if !should_sync_openclaw_mcp() {
        return Ok(());
    }
    let mut converted = Vec::with_capacity(upserts.len());
    for (id, spec) in upserts {
        converted.push((*id, convert_to_openclaw_format(spec)?));
    }
    openclaw_config::update_mcp_servers(|servers| {
        for id in removes {
            servers.remove(*id);
        }
        for (id, spec) in converted {
            let merged = match servers.get(id) {
                Some(existing) => merge_openclaw_mcp_entry(existing, spec),
                None => spec,
            };
            servers.insert(id.to_string(), merged);
        }
    })
}

/// 从 OpenClaw 移除单个服务器
pub fn remove_server_from_openclaw(id: &str) -> Result<(), AppError> {
    project_servers_to_openclaw(&[], &[id])
}

/// 从 OpenClaw `mcp.servers` 导入到统一结构
///
/// 已存在的服务器只打开 OpenClaw 开关，不覆盖其它字段。
pub fn import_from_openclaw(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    if !openclaw_config::get_openclaw_config_path().exists() {
        return Ok(0);
    }
    let map = openclaw_config::get_mcp_servers()?;
    if map.is_empty() {
        return Ok(0);
    }
    let servers = config.mcp.servers.get_or_insert_with(HashMap::new);
    let mut changed = 0;
    let mut errors = Vec::new();

    for (id, spec) in map {
        let unified = match convert_from_openclaw_format(&spec) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("Skip invalid OpenClaw MCP server '{id}': {e}");
                errors.push(format!("{id}: {e}"));
                continue;
            }
        };
        if let Err(e) = validate_server_spec(&unified) {
            log::warn!("Skip invalid MCP server '{id}' after conversion: {e}");
            errors.push(format!("{id}: {e}"));
            continue;
        }
        if let Some(existing) = servers.get_mut(&id) {
            if !existing.apps.openclaw {
                existing.apps.openclaw = true;
                changed += 1;
                log::info!("MCP server '{id}' enabled for OpenClaw");
            }
        } else {
            servers.insert(
                id.clone(),
                McpServer {
                    id: id.clone(),
                    name: id.clone(),
                    server: unified,
                    apps: McpApps {
                        openclaw: true,
                        ..Default::default()
                    },
                    description: None,
                    homepage: None,
                    docs: None,
                    tags: Vec::new(),
                },
            );
            changed += 1;
            log::info!("Imported new MCP server '{id}' from OpenClaw");
        }
    }

    if !errors.is_empty() {
        log::warn!(
            "OpenClaw MCP import completed with {} failures: {:?}",
            errors.len(),
            errors
        );
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stdio_round_trips() {
        let unified = json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", "@modelcontextprotocol/server-filesystem", "/tmp"],
            "env": {"API_KEY": "x"},
            "cwd": "/work"
        });
        let oc = convert_to_openclaw_format(&unified).unwrap();
        assert_eq!(
            oc,
            json!({
                "command": "npx",
                "args": ["-y", "@modelcontextprotocol/server-filesystem", "/tmp"],
                "env": {"API_KEY": "x"},
                "cwd": "/work"
            })
        );
        assert_eq!(convert_from_openclaw_format(&oc).unwrap(), unified);
    }

    #[test]
    fn remote_round_trips_with_transport() {
        for (typ, transport) in [("http", "streamable-http"), ("sse", "sse")] {
            let unified = json!({
                "type": typ,
                "url": "https://example.com/mcp",
                "headers": {"Authorization": "Bearer t"}
            });
            let oc = convert_to_openclaw_format(&unified).unwrap();
            assert_eq!(oc["transport"], transport);
            assert!(oc.get("type").is_none(), "OpenClaw's schema has no `type`");
            assert_eq!(convert_from_openclaw_format(&oc).unwrap(), unified);
        }
    }

    #[test]
    fn import_accepts_openclaw_aliases_and_value_types() {
        let spec = json!({
            "url": "https://example.com/sse",
            "type": "SSE",
            "headers": {"X-Retry": 3, "X-Debug": true}
        });
        let unified = convert_from_openclaw_format(&spec).unwrap();
        assert_eq!(unified["type"], "sse");
        assert_eq!(unified["headers"]["X-Retry"], "3");
        assert_eq!(unified["headers"]["X-Debug"], "true");

        // url without transport defaults to streamable HTTP
        let unified = convert_from_openclaw_format(&json!({"url": "https://e.com/x"})).unwrap();
        assert_eq!(unified["type"], "http");

        let unified =
            convert_from_openclaw_format(&json!({"command": "srv", "workingDirectory": "/w"}))
                .unwrap();
        assert_eq!(unified["cwd"], "/w");

        assert!(convert_from_openclaw_format(&json!({"enabled": true})).is_err());
        assert!(convert_from_openclaw_format(
            &json!({"url": "https://e.com", "transport": "grpc"})
        )
        .is_err());
    }

    #[test]
    fn merge_keeps_openclaw_only_fields() {
        let existing = json!({
            "url": "https://old",
            "transport": "sse",
            "enabled": false,
            "requestTimeoutMs": 20000,
            "toolFilter": {"include": ["search_*"]},
            "auth": "oauth",
            "sslVerify": false
        });
        let remote = merge_openclaw_mcp_entry(
            &existing,
            json!({"url": "https://new", "transport": "streamable-http"}),
        );
        assert_eq!(remote["url"], "https://new");
        assert_eq!(remote["transport"], "streamable-http");
        assert_eq!(remote["enabled"], false);
        assert_eq!(remote["requestTimeoutMs"], 20000);
        assert_eq!(remote["toolFilter"]["include"][0], "search_*");
        assert_eq!(remote["auth"], "oauth");
        assert_eq!(remote["sslVerify"], false);

        // Switching to stdio drops HTTP-only options (OpenClaw rejects the mix)
        let stdio = merge_openclaw_mcp_entry(&existing, json!({"command": "srv"}));
        assert_eq!(stdio["enabled"], false);
        assert!(stdio.get("auth").is_none());
        assert!(stdio.get("sslVerify").is_none());
        assert!(stdio.get("url").is_none());
    }
}
