//! Claude Code hooks manager (AG-05).
//!
//! Managed hooks live in the live overlay (`live_overlay`, ADR-0015): enabled
//! ones are written into the `hooks` block of `~/.claude/settings.json` and
//! re-added after every provider switch or proxy takeover; disabling a hook
//! removes exactly its entry. Hooks written by hand stay untouched and are
//! listed as "unmanaged" so they can be adopted.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::AppError;
use crate::services::live_overlay::{self, ManagedHook};

/// Hook events Claude Code documents (settings `hooks`).
pub const HOOK_EVENTS: &[&str] = &[
    "PreToolUse",
    "PostToolUse",
    "Notification",
    "UserPromptSubmit",
    "Stop",
    "SubagentStop",
    "PreCompact",
    "SessionStart",
    "SessionEnd",
];

/// Events whose hooks take a tool `matcher`.
pub fn event_uses_matcher(event: &str) -> bool {
    matches!(event, "PreToolUse" | "PostToolUse")
}

/// A hook found in the live file that CC Switch does not manage.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveHook {
    pub event: String,
    #[cfg_attr(test, ts(optional))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    pub command: String,
    #[cfg_attr(test, ts(optional, type = "number"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HooksOverview {
    pub events: Vec<String>,
    pub managed: Vec<ManagedHook>,
    pub unmanaged: Vec<LiveHook>,
    pub settings_path: String,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookRunResult {
    #[cfg_attr(test, ts(optional))]
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    #[cfg_attr(test, ts(type = "number"))]
    pub duration_ms: u64,
    /// Exit code 2 blocks the tool call / prompt in Claude Code.
    pub blocking: bool,
}

fn read_live() -> Value {
    let path = crate::config::get_claude_settings_path();
    if !crate::config::overlay_exists(&path) {
        return json!({});
    }
    crate::config::read_json_file(&path).unwrap_or_else(|_| json!({}))
}

pub fn overview() -> HooksOverview {
    let state = live_overlay::load();
    let live = read_live();
    let unmanaged = live_overlay::claude_list_hooks(&live)
        .into_iter()
        .filter(|(event, matcher, command, _)| {
            !state.claude_hooks.iter().any(|h| {
                &h.event == event
                    && h.matcher.as_deref() == matcher.as_deref()
                    && &h.command == command
            })
        })
        .map(|(event, matcher, command, timeout)| LiveHook {
            event,
            matcher,
            command,
            timeout,
        })
        .collect();
    HooksOverview {
        events: HOOK_EVENTS.iter().map(|e| e.to_string()).collect(),
        managed: state.claude_hooks,
        unmanaged,
        settings_path: crate::config::get_claude_settings_path()
            .display()
            .to_string(),
    }
}

fn invalid(msg: &str) -> AppError {
    AppError::localized(
        "claude_hooks.invalid",
        format!("Hook 配置无效：{msg}"),
        format!("Invalid hook: {msg}"),
    )
}

fn normalize(mut hook: ManagedHook) -> Result<ManagedHook, AppError> {
    hook.event = hook.event.trim().to_string();
    hook.command = hook.command.trim().to_string();
    hook.matcher = hook
        .matcher
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty());
    if !HOOK_EVENTS.contains(&hook.event.as_str()) {
        return Err(invalid(&format!("unknown event {}", hook.event)));
    }
    if hook.command.is_empty() {
        return Err(invalid("command is empty"));
    }
    if !event_uses_matcher(&hook.event) {
        hook.matcher = None;
    }
    if hook.id.trim().is_empty() {
        hook.id = uuid::Uuid::new_v4().to_string();
    }
    Ok(hook)
}

/// Add or replace a managed hook (by id) and update the live file.
pub fn upsert(hook: ManagedHook) -> Result<ManagedHook, AppError> {
    let hook = normalize(hook)?;
    let saved = hook.clone();
    live_overlay::update(|s| {
        if s.claude_hooks.iter().any(|h| {
            h.id != hook.id
                && h.event == hook.event
                && h.matcher == hook.matcher
                && h.command == hook.command
        }) {
            return Err(invalid("the same hook already exists"));
        }
        match s.claude_hooks.iter_mut().find(|h| h.id == hook.id) {
            Some(existing) => *existing = hook,
            None => s.claude_hooks.push(hook),
        }
        Ok(())
    })?;
    Ok(saved)
}

pub fn set_enabled(id: &str, enabled: bool) -> Result<(), AppError> {
    live_overlay::update(|s| {
        let hook = s
            .claude_hooks
            .iter_mut()
            .find(|h| h.id == id)
            .ok_or_else(|| invalid(&format!("no hook {id}")))?;
        hook.enabled = enabled;
        Ok(())
    })
}

pub fn delete(id: &str) -> Result<(), AppError> {
    live_overlay::update(|s| {
        s.claude_hooks.retain(|h| h.id != id);
        Ok(())
    })
}

/// Adopt a hand-written hook: it stays in the live file and becomes managed.
pub fn adopt(hook: LiveHook) -> Result<ManagedHook, AppError> {
    upsert(ManagedHook {
        id: String::new(),
        event: hook.event,
        matcher: hook.matcher,
        command: hook.command,
        timeout: hook.timeout,
        description: None,
        enabled: true,
    })
}

/// The JSON Claude Code sends on stdin for `event` (documented fields; the
/// tool input is an example).
pub fn sample_payload(event: &str, matcher: Option<&str>) -> Value {
    let tool = matcher
        .and_then(|m| m.split('|').next())
        .filter(|m| !m.is_empty() && *m != "*")
        .unwrap_or("Bash");
    let mut payload = json!({
        "session_id": "cc-switch-test",
        "transcript_path": "/tmp/cc-switch-test.jsonl",
        "cwd": std::env::temp_dir().display().to_string(),
        "hook_event_name": event,
    });
    let obj = payload.as_object_mut().expect("object");
    match event {
        "PreToolUse" | "PostToolUse" => {
            obj.insert("tool_name".into(), json!(tool));
            obj.insert("tool_input".into(), json!({ "command": "echo hello" }));
            if event == "PostToolUse" {
                obj.insert("tool_response".into(), json!({ "stdout": "hello" }));
            }
        }
        "UserPromptSubmit" => {
            obj.insert("prompt".into(), json!("Say hello"));
        }
        "Notification" => {
            obj.insert("message".into(), json!("Claude needs your permission"));
        }
        "Stop" | "SubagentStop" => {
            obj.insert("stop_hook_active".into(), json!(false));
        }
        "PreCompact" => {
            obj.insert("trigger".into(), json!("manual"));
        }
        "SessionStart" => {
            obj.insert("source".into(), json!("startup"));
        }
        "SessionEnd" => {
            obj.insert("reason".into(), json!("exit"));
        }
        _ => {}
    }
    payload
}

/// Run a hook command once with a sample payload on stdin, isolated
/// (`process_util::isolated`: minimal env, temp cwd, tree killed on timeout).
pub fn test_run(
    event: &str,
    matcher: Option<&str>,
    command: &str,
    timeout_secs: Option<u64>,
) -> Result<HookRunResult, AppError> {
    use crate::process_util::isolated::{IsolatedChild, IsolatedOptions};
    use std::process::{Command, Stdio};

    if command.trim().is_empty() {
        return Err(invalid("command is empty"));
    }
    let payload = sample_payload(event, matcher).to_string();
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(command);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(command);
        c
    };
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let timeout = Duration::from_secs(timeout_secs.unwrap_or(10).clamp(1, 60));
    let opts = IsolatedOptions {
        timeout,
        ..Default::default()
    };
    let started = Instant::now();
    let mut child = IsolatedChild::spawn(&mut cmd, &opts).map_err(|e| {
        AppError::localized(
            "claude_hooks.spawn_failed",
            format!("无法运行 Hook 命令：{e}"),
            format!("Cannot run the hook command: {e}"),
        )
    })?;
    if let Some(mut stdin) = child.child_mut().stdin.take() {
        let _ = stdin.write_all(payload.as_bytes());
    }
    let stdout = child.child_mut().stdout.take();
    let stderr = child.child_mut().stderr.take();
    let read_all = |s: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut s) = s {
                let _ = (&mut s).take(64 * 1024).read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out = read_all(stdout.map(|s| Box::new(s) as Box<dyn std::io::Read + Send>));
    let err = read_all(stderr.map(|s| Box::new(s) as Box<dyn std::io::Read + Send>));
    let status = child
        .wait_timeout(timeout)
        .map_err(|e| AppError::Message(e.to_string()))?;
    drop(child);
    let exit_code = status.and_then(|s| s.code());
    Ok(HookRunResult {
        exit_code,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
        timed_out: status.is_none(),
        duration_ms: started.elapsed().as_millis() as u64,
        blocking: exit_code == Some(2),
    })
}

#[cfg(test)]
#[path = "claude_hooks_tests.rs"]
mod tests;
