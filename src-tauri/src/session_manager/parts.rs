//! Structured message parts: text, tool calls with their input and tool
//! results (AG-10).
//!
//! `SessionMessage::content` stays the flat text used by search and older
//! UIs; `parts` carries the tool calls of Claude Code and Codex sessions so
//! the session view can show file edits as diffs and commands with their
//! output. Strings inside tool inputs and outputs are capped at
//! [`MAX_PART_CHARS`] so a huge `Write` cannot blow up the IPC payload or an
//! export.

use serde::Serialize;
use serde_json::Value;

use super::mask::mask_secrets;

/// Longest string kept in a tool input or output.
pub const MAX_PART_CHARS: usize = 20_000;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum MessagePart {
    Text {
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    ToolCall {
        #[cfg_attr(test, ts(optional))]
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        name: String,
        #[cfg_attr(test, ts(type = "unknown"))]
        input: Value,
    },
    #[serde(rename_all = "camelCase")]
    ToolResult {
        #[cfg_attr(test, ts(optional))]
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_use_id: Option<String>,
        output: String,
        is_error: bool,
    },
}

/// Cut `s` to `max` characters with a marker saying how much was dropped.
pub fn cap(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        None => s.to_string(),
        Some((idx, _)) => {
            let dropped = s[idx..].chars().count();
            format!("{}\n… [{dropped} more characters]", &s[..idx])
        }
    }
}

fn cap_value(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(cap(s, MAX_PART_CHARS)),
        Value::Array(items) => Value::Array(items.iter().map(cap_value).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), cap_value(v))).collect())
        }
        other => other.clone(),
    }
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// Parts of a Claude Code `message.content` array. Empty when it holds no
/// tool use or tool result (plain text messages need no parts).
pub fn from_claude_content(content: &Value) -> Vec<MessagePart> {
    let Value::Array(items) = content else {
        return Vec::new();
    };
    let has_tools = items
        .iter()
        .any(|i| matches!(str_field(i, "type"), Some("tool_use") | Some("tool_result")));
    if !has_tools {
        return Vec::new();
    }
    items
        .iter()
        .filter_map(|item| match str_field(item, "type") {
            Some("text") => str_field(item, "text")
                .filter(|t| !t.trim().is_empty())
                .map(|t| MessagePart::Text {
                    text: t.to_string(),
                }),
            Some("tool_use") => Some(MessagePart::ToolCall {
                id: str_field(item, "id").map(str::to_string),
                name: str_field(item, "name").unwrap_or("unknown").to_string(),
                input: item.get("input").map(cap_value).unwrap_or(Value::Null),
            }),
            Some("tool_result") => Some(MessagePart::ToolResult {
                tool_use_id: str_field(item, "tool_use_id").map(str::to_string),
                output: cap(
                    &item
                        .get("content")
                        .map(super::providers::utils::extract_text)
                        .unwrap_or_default(),
                    MAX_PART_CHARS,
                ),
                is_error: item.get("is_error").and_then(Value::as_bool) == Some(true),
            }),
            _ => None,
        })
        .collect()
}

/// A Codex `function_call` / `custom_tool_call` response item.
pub fn codex_call(payload: &Value) -> MessagePart {
    let input = match (payload.get("arguments"), payload.get("input")) {
        // `arguments` is a JSON document in a string.
        (Some(Value::String(args)), _) => serde_json::from_str::<Value>(args)
            .map(|v| cap_value(&v))
            .unwrap_or_else(|_| Value::String(cap(args, MAX_PART_CHARS))),
        (Some(other), _) => cap_value(other),
        // `custom_tool_call` (e.g. apply_patch) carries raw text.
        (None, Some(Value::String(text))) => {
            serde_json::json!({ "input": cap(text, MAX_PART_CHARS) })
        }
        (None, Some(other)) => cap_value(other),
        (None, None) => Value::Null,
    };
    MessagePart::ToolCall {
        id: str_field(payload, "call_id").map(str::to_string),
        name: str_field(payload, "name").unwrap_or("unknown").to_string(),
        input,
    }
}

/// A Codex `function_call_output` / `custom_tool_call_output` item. The
/// output is a string, sometimes a JSON document `{output, metadata}`.
pub fn codex_output(payload: &Value) -> MessagePart {
    let raw = match payload.get("output") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    let (output, exit_code) = match serde_json::from_str::<Value>(&raw) {
        Ok(Value::Object(map)) if map.contains_key("output") => (
            map.get("output")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            map.get("metadata")
                .and_then(|m| m.get("exit_code"))
                .and_then(Value::as_i64),
        ),
        _ => (raw, None),
    };
    MessagePart::ToolResult {
        tool_use_id: str_field(payload, "call_id").map(str::to_string),
        output: cap(&output, MAX_PART_CHARS),
        is_error: exit_code.is_some_and(|c| c != 0),
    }
}

fn mask_value(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(mask_secrets(s).into_owned()),
        Value::Array(items) => Value::Array(items.iter().map(mask_value).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), mask_value(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The part with credentials replaced by `••••` (same patterns as the text).
pub fn masked(part: &MessagePart) -> MessagePart {
    match part {
        MessagePart::Text { text } => MessagePart::Text {
            text: mask_secrets(text).into_owned(),
        },
        MessagePart::ToolCall { id, name, input } => MessagePart::ToolCall {
            id: id.clone(),
            name: name.clone(),
            input: mask_value(input),
        },
        MessagePart::ToolResult {
            tool_use_id,
            output,
            is_error,
        } => MessagePart::ToolResult {
            tool_use_id: tool_use_id.clone(),
            output: mask_secrets(output).into_owned(),
            is_error: *is_error,
        },
    }
}

/// Shell command of a Bash / shell tool call.
pub fn command_of(name: &str, input: &Value) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    if !matches!(
        lower.as_str(),
        "bash" | "shell" | "shell_command" | "exec_command" | "local_shell"
    ) {
        return None;
    }
    if let Some(cmd) = str_field(input, "command").or_else(|| str_field(input, "cmd")) {
        return Some(cmd.to_string());
    }
    let argv: Vec<&str> = input
        .get("command")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    // `["bash", "-lc", "<script>"]` → the script.
    match argv.as_slice() {
        [sh, flag, script] if sh.ends_with("sh") && flag.starts_with('-') => {
            Some(script.to_string())
        }
        _ => Some(argv.join(" ")),
    }
}

fn hunk(out: &mut String, old: &str, new: &str) {
    let a: Vec<&str> = if old.is_empty() {
        Vec::new()
    } else {
        old.lines().collect()
    };
    let b: Vec<&str> = new.lines().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    out.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        if a.is_empty() { 0 } else { 1 },
        a.len(),
        if b.is_empty() { 0 } else { 1 },
        b.len()
    ));
    for l in &a[..prefix] {
        out.push_str(&format!(" {l}\n"));
    }
    for l in &a[prefix..a.len() - suffix] {
        out.push_str(&format!("-{l}\n"));
    }
    for l in &b[prefix..b.len() - suffix] {
        out.push_str(&format!("+{l}\n"));
    }
    for l in &a[a.len() - suffix..] {
        out.push_str(&format!(" {l}\n"));
    }
}

/// Unified diff of an `Edit` / `MultiEdit` / `Write` call, or the patch text
/// of Codex `apply_patch`.
pub fn diff_of(name: &str, input: &Value) -> Option<String> {
    let path = str_field(input, "file_path")
        .or_else(|| str_field(input, "path"))
        .unwrap_or("file");
    match name {
        "Edit" => {
            let mut out = format!("--- a/{path}\n+++ b/{path}\n");
            hunk(
                &mut out,
                str_field(input, "old_string")?,
                str_field(input, "new_string")?,
            );
            Some(out)
        }
        "MultiEdit" => {
            let mut out = format!("--- a/{path}\n+++ b/{path}\n");
            for e in input.get("edits").and_then(Value::as_array)? {
                hunk(
                    &mut out,
                    str_field(e, "old_string").unwrap_or_default(),
                    str_field(e, "new_string").unwrap_or_default(),
                );
            }
            Some(out)
        }
        "Write" => {
            let mut out = format!("--- /dev/null\n+++ b/{path}\n");
            hunk(&mut out, "", str_field(input, "content")?);
            Some(out)
        }
        "apply_patch" => str_field(input, "input")
            .or_else(|| str_field(input, "patch"))
            .map(str::to_string),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_content_becomes_parts_only_with_tools() {
        assert!(from_claude_content(&json!([{"type": "text", "text": "hi"}])).is_empty());
        let parts = from_claude_content(&json!([
            {"type": "text", "text": "Editing"},
            {"type": "tool_use", "id": "t1", "name": "Edit",
             "input": {"file_path": "/a.rs", "old_string": "a", "new_string": "b"}},
        ]));
        assert_eq!(parts.len(), 2);
        assert!(matches!(&parts[1], MessagePart::ToolCall { name, .. } if name == "Edit"));
        let result = from_claude_content(&json!([
            {"type": "tool_result", "tool_use_id": "t1", "content": "ok", "is_error": true}
        ]));
        assert_eq!(
            result,
            vec![MessagePart::ToolResult {
                tool_use_id: Some("t1".into()),
                output: "ok".into(),
                is_error: true
            }]
        );
    }

    #[test]
    fn codex_calls_and_outputs() {
        let call = codex_call(&json!({
            "type": "function_call", "name": "shell", "call_id": "c1",
            "arguments": "{\"command\":[\"bash\",\"-lc\",\"cargo test\"]}"
        }));
        let MessagePart::ToolCall { name, input, id } = &call else {
            panic!("{call:?}")
        };
        assert_eq!(id.as_deref(), Some("c1"));
        assert_eq!(command_of(name, input).as_deref(), Some("cargo test"));
        let out = codex_output(&json!({
            "type": "function_call_output", "call_id": "c1",
            "output": "{\"output\":\"failed\",\"metadata\":{\"exit_code\":101}}"
        }));
        assert_eq!(
            out,
            MessagePart::ToolResult {
                tool_use_id: Some("c1".into()),
                output: "failed".into(),
                is_error: true
            }
        );
        let patch = codex_call(&json!({
            "type": "custom_tool_call", "name": "apply_patch", "call_id": "c2",
            "input": "*** Begin Patch\n*** End Patch"
        }));
        let MessagePart::ToolCall { name, input, .. } = &patch else {
            panic!()
        };
        assert!(diff_of(name, input).unwrap().starts_with("*** Begin Patch"));
    }

    #[test]
    fn edit_and_write_diffs() {
        let d = diff_of(
            "Edit",
            &json!({"file_path": "src/a.rs", "old_string": "fn a() {\n    1\n}", "new_string": "fn a() {\n    2\n}"}),
        )
        .unwrap();
        assert_eq!(
            d,
            "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,3 @@\n fn a() {\n-    1\n+    2\n }\n"
        );
        let w = diff_of("Write", &json!({"file_path": "n.txt", "content": "x\ny"})).unwrap();
        assert_eq!(w, "--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,2 @@\n+x\n+y\n");
    }

    #[test]
    fn long_strings_are_capped_and_secrets_masked() {
        let long = "a".repeat(MAX_PART_CHARS + 5);
        let parts = from_claude_content(&json!([
            {"type": "tool_use", "id": "t", "name": "Write", "input": {"file_path": "f", "content": long}}
        ]));
        let MessagePart::ToolCall { input, .. } = &parts[0] else {
            panic!()
        };
        assert!(input["content"]
            .as_str()
            .unwrap()
            .ends_with("[5 more characters]"));
        let m = masked(&MessagePart::ToolCall {
            id: None,
            name: "Bash".into(),
            input: json!({"command": "export OPENAI_API_KEY=sk-proj-abcdefghijkl"}),
        });
        let MessagePart::ToolCall { input, .. } = m else {
            panic!()
        };
        assert!(!input["command"].as_str().unwrap().contains("abcdefghijkl"));
    }
}
