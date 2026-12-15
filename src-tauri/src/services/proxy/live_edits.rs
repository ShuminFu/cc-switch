//! CCS-052: keep the edits Claude Code, Codex or the user make to a live file
//! while takeover owns it.
//!
//! The takeover backup is the restore source for the keys takeover owns, but
//! it is a snapshot (or a projection of the current provider). Anything the
//! client wrote into the live file in the meantime (`/plugin install`, hooks,
//! a trusted Codex project, an MCP server) is not in it. These helpers carry
//! such additions from the live file into the config that is about to be
//! written: keys (and array elements) that are in the live file but not in
//! the reference config. Takeover-owned keys and anything holding the
//! takeover placeholder are never carried, so proxy state cannot leak into a
//! restored file. Values the reference config already has always win.

use super::*;

/// `env` keys Claude takeover writes (proxy URL, placeholder tokens, model
/// role aliases). Never carried from a taken-over live file.
fn claude_env_key_is_owned(key: &str) -> bool {
    matches!(
        key,
        "ANTHROPIC_BASE_URL"
            | "ANTHROPIC_AUTH_TOKEN"
            | "ANTHROPIC_API_KEY"
            | "OPENROUTER_API_KEY"
            | "OPENAI_API_KEY"
    ) || CLAUDE_MODEL_OVERRIDE_ENV_KEYS.contains(&key)
}

/// Whether `path` (keys from the root of a Claude settings.json) is owned by
/// takeover.
pub(super) fn claude_path_is_owned(path: &[&str]) -> bool {
    matches!(path, ["env", key] if claude_env_key_is_owned(key))
}

fn holds_takeover_placeholder(value: &Value) -> bool {
    match value {
        Value::String(text) => text == PROXY_TOKEN_PLACEHOLDER,
        Value::Array(items) => items.iter().any(holds_takeover_placeholder),
        Value::Object(map) => map.values().any(holds_takeover_placeholder),
        _ => false,
    }
}

/// Copy into `target` what `live` added relative to `base`: object keys that
/// `base` does not have (recursing into objects both have) and array elements
/// that `base` does not have. A key `target` already holds is never
/// overwritten. Returns whether `target` changed.
pub(super) fn carry_json_additions(
    target: &mut Value,
    live: &Value,
    base: &Value,
    is_owned: &dyn Fn(&[&str]) -> bool,
) -> bool {
    let mut path = Vec::new();
    carry_json_additions_at(target, live, base, is_owned, &mut path)
}

fn carry_json_additions_at<'a>(
    target: &mut Value,
    live: &'a Value,
    base: &Value,
    is_owned: &dyn Fn(&[&str]) -> bool,
    path: &mut Vec<&'a str>,
) -> bool {
    let (Some(live_map), Some(target_map)) = (live.as_object(), target.as_object_mut()) else {
        return false;
    };
    let base_map = base.as_object();
    let mut changed = false;
    for (key, live_value) in live_map {
        path.push(key.as_str());
        if !is_owned(path) {
            match (
                base_map.and_then(|map| map.get(key)),
                target_map.get_mut(key),
            ) {
                (None, None) if !holds_takeover_placeholder(live_value) => {
                    target_map.insert(key.clone(), live_value.clone());
                    changed = true;
                }
                (Some(base_value), Some(target_value)) => {
                    if live_value.is_object() && base_value.is_object() {
                        changed |= carry_json_additions_at(
                            target_value,
                            live_value,
                            base_value,
                            is_owned,
                            path,
                        );
                    } else if let (Some(live_items), Some(base_items), Some(target_items)) = (
                        live_value.as_array(),
                        base_value.as_array(),
                        target_value.as_array_mut(),
                    ) {
                        for item in live_items {
                            if !base_items.contains(item)
                                && !target_items.contains(item)
                                && !holds_takeover_placeholder(item)
                            {
                                target_items.push(item.clone());
                                changed = true;
                            }
                        }
                    }
                }
                // The key existed before and the target dropped it, or the
                // target defines it itself: the target wins.
                _ => {}
            }
        }
        path.pop();
    }
    changed
}

/// Copy into the TOML `target` the entries of `tables` (e.g. `projects`,
/// `mcp_servers`) that `live` has and `target` lacks. Returns `None` when
/// nothing changed (so the caller keeps the target text byte for byte) or
/// when either side does not parse.
pub(super) fn carry_toml_table_entries(
    target: &str,
    live: &str,
    tables: &[&str],
) -> Option<String> {
    let live_doc = live.parse::<toml_edit::DocumentMut>().ok()?;
    let mut target_doc = target.parse::<toml_edit::DocumentMut>().ok()?;
    let mut changed = false;
    for table in tables {
        let Some(live_table) = live_doc.get(table).and_then(|item| item.as_table_like()) else {
            continue;
        };
        match target_doc.get_mut(table) {
            Some(target_item) => {
                let Some(target_table) = target_item.as_table_like_mut() else {
                    continue;
                };
                for (key, item) in live_table.iter() {
                    if target_table.get(key).is_none() && !toml_item_holds_placeholder(item) {
                        target_table.insert(key, item.clone());
                        changed = true;
                    }
                }
            }
            None => {
                let item = live_doc[table].clone();
                if !toml_item_holds_placeholder(&item) {
                    target_doc[table] = item;
                    changed = true;
                }
            }
        }
    }
    changed.then(|| target_doc.to_string())
}

fn toml_item_holds_placeholder(item: &toml_edit::Item) -> bool {
    item.to_string().contains(PROXY_TOKEN_PLACEHOLDER)
}

/// Tables of a TOML live config that clients write to during takeover.
pub(super) const CODEX_CLIENT_TABLES: [&str; 2] = ["projects", "mcp_servers"];
pub(super) const GROK_CLIENT_TABLES: [&str; 1] = ["mcp_servers"];

impl ProxyService {
    /// The config a restore writes: the backup plus what the client added to
    /// the live file during takeover. Falls back to the backup unchanged when
    /// the live file is missing or does not parse. Gemini is restored
    /// verbatim: its live `.env` is not re-projected on a hot switch, so keys
    /// in it can still belong to the previous provider.
    pub(super) fn restore_config_with_live_edits(
        &self,
        app_type: &AppType,
        backup: &Value,
    ) -> Value {
        let mut target = backup.clone();
        match app_type {
            AppType::Claude => {
                if let Ok(live) = self.read_claude_live() {
                    carry_json_additions(&mut target, &live, backup, &claude_path_is_owned);
                }
            }
            AppType::Codex | AppType::GrokBuild => {
                let tables: &[&str] = if matches!(app_type, AppType::Codex) {
                    &CODEX_CLIENT_TABLES
                } else {
                    &GROK_CLIENT_TABLES
                };
                let live = if matches!(app_type, AppType::Codex) {
                    self.read_codex_live()
                } else {
                    self.read_grok_live()
                };
                let live_text = live.ok().and_then(|live| {
                    live.get("config")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
                if let (Some(live_text), Some(target_text)) =
                    (live_text, backup.get("config").and_then(Value::as_str))
                {
                    if let Some(merged) = carry_toml_table_entries(target_text, &live_text, tables)
                    {
                        target["config"] = json!(merged);
                    }
                }
            }
            _ => {}
        }
        target
    }
}
