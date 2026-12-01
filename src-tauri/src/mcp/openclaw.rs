//! OpenClaw MCP sync (EX-03).
//!
//! Servers go to `mcp.servers.<id>` in `~/.openclaw/openclaw.json` (JSON5,
//! edited in place through `openclaw_config`, so comments and other sections
//! are kept). Entry shape (assumption, see the user manual 3.1): stdio
//! `{command, args, env, cwd}`, remote `{url, headers, transport}` with
//! `transport` `"streamable-http"` or `"sse"`. Only entries CC Switch manages
//! ([`super::managed`]) are ever removed.

use serde_json::{Map, Value};

use crate::app_config::{McpApps, McpServer, MultiAppConfig};
use crate::error::AppError;

use super::managed;
use super::validation::validate_server_spec;

const APP: &str = "openclaw";

/// OpenClaw is not set up: write nothing, create no directory.
fn installed() -> bool {
    let path = crate::openclaw_config::get_openclaw_config_path();
    crate::config::overlay_exists(&path) || crate::openclaw_config::get_openclaw_dir().exists()
}

fn copy(from: &Value, to: &mut Map<String, Value>, keys: &[&str]) {
    for key in keys {
        if let Some(v) = from.get(*key) {
            to.insert((*key).to_string(), v.clone());
        }
    }
}

/// CC Switch spec → OpenClaw entry.
pub fn to_entry(spec: &Value) -> Value {
    let mut out = Map::new();
    match spec.get("type").and_then(Value::as_str).unwrap_or("stdio") {
        "stdio" => copy(spec, &mut out, &["command", "args", "env", "cwd"]),
        kind => {
            copy(spec, &mut out, &["url", "headers"]);
            let transport = if kind == "sse" {
                "sse"
            } else {
                "streamable-http"
            };
            out.insert("transport".into(), transport.into());
        }
    }
    Value::Object(out)
}

/// OpenClaw entry → CC Switch spec (`None` if unrecognised).
pub fn from_entry(entry: &Value) -> Option<Value> {
    let mut out = Map::new();
    if entry.get("command").and_then(Value::as_str).is_some() {
        out.insert("type".into(), "stdio".into());
        copy(entry, &mut out, &["command", "args", "env", "cwd"]);
    } else if entry.get("url").and_then(Value::as_str).is_some() {
        let sse = entry.get("transport").and_then(Value::as_str) == Some("sse")
            || entry.get("type").and_then(Value::as_str) == Some("sse");
        out.insert("type".into(), if sse { "sse" } else { "http" }.into());
        copy(entry, &mut out, &["url", "headers"]);
    } else {
        return None;
    }
    let spec = Value::Object(out);
    validate_server_spec(&spec).ok().map(|_| spec)
}

pub fn sync_single_server_to_openclaw(
    _config: &MultiAppConfig,
    id: &str,
    spec: &Value,
) -> Result<(), AppError> {
    if !installed() {
        return Ok(());
    }
    let mut servers = crate::openclaw_config::get_mcp_servers()?;
    let entry = to_entry(spec);
    if servers.get(id) != Some(&entry) {
        servers.insert(id.to_string(), entry);
        crate::openclaw_config::set_mcp_servers(servers)?;
    }
    managed::set_managed(APP, id, true)
}

pub fn remove_server_from_openclaw(id: &str) -> Result<(), AppError> {
    if !managed::is_managed(APP, id) {
        return Ok(());
    }
    if installed() {
        let mut servers = crate::openclaw_config::get_mcp_servers()?;
        if servers.shift_remove(id).is_some() {
            crate::openclaw_config::set_mcp_servers(servers)?;
        }
    }
    managed::set_managed(APP, id, false)
}

/// Import `mcp.servers`; imported entries count as managed from then on.
pub fn import_from_openclaw(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    if !installed() {
        return Ok(0);
    }
    let entries = crate::openclaw_config::get_mcp_servers()?;
    let servers = config.mcp.servers.get_or_insert_with(Default::default);
    let mut changed = 0;
    for (id, entry) in &entries {
        let Some(spec) = from_entry(entry) else {
            log::warn!("skipping OpenClaw MCP entry '{id}': unrecognised shape");
            continue;
        };
        managed::set_managed(APP, id, true)?;
        match servers.get_mut(id) {
            Some(existing) => {
                if !existing.apps.openclaw {
                    existing.apps.openclaw = true;
                    changed += 1;
                }
            }
            None => {
                servers.insert(
                    id.clone(),
                    McpServer {
                        id: id.clone(),
                        name: id.clone(),
                        server: spec,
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
            }
        }
    }
    Ok(changed)
}
