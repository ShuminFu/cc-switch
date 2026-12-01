//! Managed hooks and permission entries in Claude Code `settings.json`.
//!
//! Claude Code reads hooks as
//! `hooks.<Event>[] = { matcher?, hooks: [{ type: "command", command, timeout? }] }`
//! and permissions as `permissions.{allow,deny,ask}[]`. JSON has no comments,
//! so managed entries are recognised by value: a hook by (event, matcher,
//! command), a permission rule by its text.

use serde_json::{json, Map, Value};

use super::{ManagedHook, OverlayState, PermissionLists};

fn matcher_of(group: &Value) -> Option<&str> {
    group
        .get("matcher")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
}

fn same_matcher(group: &Value, matcher: Option<&str>) -> bool {
    matcher_of(group) == matcher.filter(|m| !m.is_empty())
}

fn is_hook_command(entry: &Value, command: &str) -> bool {
    entry.get("command").and_then(Value::as_str) == Some(command)
}

fn hook_entry(hook: &ManagedHook) -> Value {
    let mut entry = Map::new();
    entry.insert("type".into(), json!("command"));
    entry.insert("command".into(), json!(hook.command));
    if let Some(timeout) = hook.timeout {
        entry.insert("timeout".into(), json!(timeout));
    }
    Value::Object(entry)
}

fn apply_hook(root: &mut Map<String, Value>, hook: &ManagedHook) {
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(hooks) = hooks.as_object_mut() else {
        log::warn!("Claude settings `hooks` is not an object; managed hook skipped");
        return;
    };
    let groups = hooks
        .entry(hook.event.clone())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(groups) = groups.as_array_mut() else {
        return;
    };
    let matcher = hook.matcher.as_deref();
    let idx = match groups.iter().position(|g| same_matcher(g, matcher)) {
        Some(i) => i,
        None => {
            let mut group = Map::new();
            if let Some(m) = matcher.filter(|m| !m.is_empty()) {
                group.insert("matcher".into(), json!(m));
            }
            group.insert("hooks".into(), Value::Array(Vec::new()));
            groups.push(Value::Object(group));
            groups.len() - 1
        }
    };
    let Some(entries) = groups[idx].as_object_mut().and_then(|g| {
        g.entry("hooks")
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
    }) else {
        return;
    };
    if !entries.iter().any(|e| is_hook_command(e, &hook.command)) {
        entries.push(hook_entry(hook));
    }
}

fn strip_hook(root: &mut Map<String, Value>, hook: &ManagedHook) {
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
        return;
    };
    if let Some(groups) = hooks.get_mut(&hook.event).and_then(Value::as_array_mut) {
        for group in groups.iter_mut() {
            if !same_matcher(group, hook.matcher.as_deref()) {
                continue;
            }
            if let Some(entries) = group.get_mut("hooks").and_then(Value::as_array_mut) {
                entries.retain(|e| !is_hook_command(e, &hook.command));
            }
        }
        groups.retain(|g| {
            g.get("hooks")
                .and_then(Value::as_array)
                .is_none_or(|e| !e.is_empty())
        });
        if groups.is_empty() {
            hooks.remove(&hook.event);
        }
    }
    if hooks.is_empty() {
        root.remove("hooks");
    }
}

/// Add permission rules that are not in the file yet.
pub(crate) fn add_permissions(root: &mut Map<String, Value>, entries: &PermissionLists) {
    if entries.is_empty() {
        return;
    }
    let perms = root
        .entry("permissions")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(perms) = perms.as_object_mut() else {
        log::warn!("Claude settings `permissions` is not an object; preset skipped");
        return;
    };
    for (key, list) in entries.lists() {
        if list.is_empty() {
            continue;
        }
        let Some(arr) = perms
            .entry(key)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
        else {
            continue;
        };
        for rule in list {
            if !arr.iter().any(|v| v.as_str() == Some(rule)) {
                arr.push(json!(rule));
            }
        }
    }
}

/// Remove preset rules except those that were there before; lists and the
/// `permissions` object left empty are removed.
pub(crate) fn remove_permissions(
    root: &mut Map<String, Value>,
    entries: &PermissionLists,
    keep: &PermissionLists,
) {
    let Some(perms) = root.get_mut("permissions").and_then(Value::as_object_mut) else {
        return;
    };
    for ((key, list), (_, kept)) in entries.lists().into_iter().zip(keep.lists()) {
        if let Some(arr) = perms.get_mut(key).and_then(Value::as_array_mut) {
            arr.retain(|v| {
                v.as_str()
                    .is_none_or(|r| !list.iter().any(|x| x == r) || kept.iter().any(|x| x == r))
            });
            if arr.is_empty() && !list.is_empty() {
                perms.remove(key);
            }
        }
    }
    if perms.is_empty() {
        root.remove("permissions");
    }
}

/// Add the overlay's enabled hooks and the global permission preset.
pub fn apply_claude(settings: &mut Value, state: &OverlayState) {
    let Some(root) = settings.as_object_mut() else {
        return;
    };
    for hook in state.claude_hooks.iter().filter(|h| h.enabled) {
        apply_hook(root, hook);
    }
    if let Some(preset) = &state.claude_preset {
        add_permissions(root, &preset.entries);
    }
    if let Some(line) = &state.claude_status_line {
        root.insert(
            "statusLine".into(),
            json!({ "type": "command", "command": line.command, "padding": 0 }),
        );
    }
}

/// Remove every managed hook (enabled or not) and the preset's rules.
pub fn strip_claude(settings: &mut Value, state: &OverlayState) {
    let Some(root) = settings.as_object_mut() else {
        return;
    };
    for hook in &state.claude_hooks {
        strip_hook(root, hook);
    }
    if let Some(preset) = &state.claude_preset {
        remove_permissions(root, &preset.entries, &preset.preexisting);
    }
    if let Some(line) = &state.claude_status_line {
        let ours = root
            .get("statusLine")
            .and_then(|v| v.get("command"))
            .and_then(Value::as_str)
            == Some(line.command.as_str());
        if ours {
            match &line.previous {
                Some(previous) => {
                    root.insert("statusLine".into(), previous.clone());
                }
                None => {
                    root.remove("statusLine");
                }
            }
        }
    }
}

/// Hooks in a settings document as flat entries (event, matcher, command,
/// timeout), in file order.
pub fn list_hooks(settings: &Value) -> Vec<(String, Option<String>, String, Option<u64>)> {
    let mut out = Vec::new();
    let Some(hooks) = settings.get("hooks").and_then(Value::as_object) else {
        return out;
    };
    for (event, groups) in hooks {
        for group in groups.as_array().into_iter().flatten() {
            let matcher = matcher_of(group).map(str::to_string);
            for entry in group
                .get("hooks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(command) = entry.get("command").and_then(Value::as_str) {
                    out.push((
                        event.clone(),
                        matcher.clone(),
                        command.to_string(),
                        entry.get("timeout").and_then(Value::as_u64),
                    ));
                }
            }
        }
    }
    out
}
