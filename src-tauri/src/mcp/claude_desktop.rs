//! Claude Desktop MCP sync (EX-03).
//!
//! Claude Desktop reads local MCP servers from `mcpServers` in
//! `claude_desktop_config.json` (stdio only: `command`, `args`, `env`; remote
//! servers are added as connectors inside the app). CC Switch writes and
//! removes only the entries it manages ([`super::managed`]); every other key
//! of the file, and servers the user added by hand, are kept.

use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::app_config::{McpApps, McpServer, MultiAppConfig};
use crate::error::AppError;

use super::managed;
use super::validation::validate_server_spec;

const APP: &str = "claude-desktop";
const FILE: &str = "claude_desktop_config.json";

/// Claude Desktop's own (non-3P) config directory.
fn config_dir() -> PathBuf {
    let home = crate::config::get_home_dir();
    if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("Claude")
    } else if cfg!(windows) {
        let roaming = if std::env::var_os("CC_SWITCH_TEST_HOME").is_some() {
            None
        } else {
            std::env::var_os("APPDATA").map(PathBuf::from)
        };
        roaming
            .unwrap_or_else(|| home.join("AppData").join("Roaming"))
            .join("Claude")
    } else {
        // Linux builds of Claude Desktop (community packages) use XDG.
        home.join(".config").join("Claude")
    }
}

/// `claude_desktop_config.json` of the current user.
pub fn config_path() -> PathBuf {
    config_dir().join(FILE)
}

/// Claude Desktop is not installed: write nothing, create no directory.
fn installed() -> bool {
    crate::config::overlay_exists(&config_path()) || config_dir().exists()
}

/// Whether Claude Desktop can run this server (stdio only).
pub fn supports(spec: &Value) -> bool {
    spec.get("type")
        .and_then(Value::as_str)
        .is_none_or(|t| t == "stdio")
        && spec.get("command").and_then(Value::as_str).is_some()
}

fn read_doc() -> Result<Map<String, Value>, AppError> {
    let path = config_path();
    if !crate::config::overlay_exists(&path) {
        return Ok(Map::new());
    }
    let text = crate::config::read_to_string_overlaid(&path).map_err(|e| AppError::io(&path, e))?;
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(&text).map_err(|e| AppError::json(&path, e))? {
        Value::Object(m) => Ok(m),
        _ => Err(AppError::Config(format!(
            "{} is not a JSON object",
            path.display()
        ))),
    }
}

fn write_doc(doc: &Map<String, Value>) -> Result<(), AppError> {
    crate::config::write_json_file(&config_path(), doc)
}

/// CC Switch spec → Claude Desktop entry (`command`, `args`, `env`).
fn to_entry(spec: &Value) -> Value {
    let mut out = Map::new();
    for key in ["command", "args", "env"] {
        if let Some(v) = spec.get(key) {
            out.insert(key.to_string(), v.clone());
        }
    }
    Value::Object(out)
}

pub fn sync_single_server_to_claude_desktop(
    _config: &MultiAppConfig,
    id: &str,
    spec: &Value,
) -> Result<(), AppError> {
    if !installed() {
        return Ok(());
    }
    if !supports(spec) {
        // The service rejects enabling such a server; a stale enablement only
        // removes our old entry.
        log::warn!("Claude Desktop runs stdio MCP servers only, skipping '{id}'");
        return remove_server_from_claude_desktop(id);
    }
    let mut doc = read_doc()?;
    let servers = doc
        .entry("mcpServers".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !servers.is_object() {
        *servers = Value::Object(Map::new());
    }
    let entry = to_entry(spec);
    let map = servers.as_object_mut().expect("object");
    if map.get(id) != Some(&entry) {
        map.insert(id.to_string(), entry);
        write_doc(&doc)?;
    }
    managed::set_managed(APP, id, true)
}

pub fn remove_server_from_claude_desktop(id: &str) -> Result<(), AppError> {
    if !managed::is_managed(APP, id) {
        return Ok(());
    }
    if installed() {
        let mut doc = read_doc()?;
        if let Some(map) = doc.get_mut("mcpServers").and_then(Value::as_object_mut) {
            if map.shift_remove(id).is_some() {
                write_doc(&doc)?;
            }
        }
    }
    managed::set_managed(APP, id, false)
}

/// Import stdio servers from `claude_desktop_config.json`. Imported entries
/// count as managed from then on (they are in the MCP list with Claude
/// Desktop enabled, so turning it off removes them).
pub fn import_from_claude_desktop(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    if !installed() {
        return Ok(0);
    }
    let doc = read_doc()?;
    let Some(map) = doc.get("mcpServers").and_then(Value::as_object) else {
        return Ok(0);
    };
    let servers = config.mcp.servers.get_or_insert_with(Default::default);
    let mut changed = 0;
    for (id, entry) in map {
        let mut spec = entry.clone();
        if let Some(obj) = spec.as_object_mut() {
            obj.insert("type".into(), "stdio".into());
        }
        if !supports(&spec) || validate_server_spec(&spec).is_err() {
            log::warn!("skipping Claude Desktop MCP entry '{id}': not a stdio server");
            continue;
        }
        managed::set_managed(APP, id, true)?;
        match servers.get_mut(id) {
            Some(existing) => {
                if !existing.apps.claude_desktop {
                    existing.apps.claude_desktop = true;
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
                            claude_desktop: true,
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
