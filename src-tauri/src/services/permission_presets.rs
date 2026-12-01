//! Permission and sandbox presets for Claude Code and Codex (AG-08).
//!
//! A preset maps to Claude Code `permissions.allow/deny/ask` rules and to
//! Codex `approval_policy` + `sandbox_mode`. Global presets go through the
//! live overlay (ADR-0015), so provider switches keep them; a Claude preset
//! can also be applied to one project's `.claude/settings.local.json`.
//! Removing a preset restores the previous file exactly (a project file that
//! was not edited since gets its original bytes back).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::live_overlay::{
    self, ClaudePresetState, CodexPresetState, PermissionLists, ProjectPresetState,
};
use crate::services::provider::LiveChangePreview;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionPreset {
    pub id: String,
    /// i18n key suffix: `agentConfig.presets.<id>.name` / `.description`.
    pub claude: PermissionLists,
    pub codex_approval_policy: String,
    pub codex_sandbox_mode: String,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPresetInfo {
    pub project_dir: String,
    pub preset_id: String,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetStatus {
    pub presets: Vec<PermissionPreset>,
    #[cfg_attr(test, ts(optional))]
    pub claude_global: Option<String>,
    #[cfg_attr(test, ts(optional))]
    pub codex_global: Option<String>,
    pub projects: Vec<ProjectPresetInfo>,
}

fn rules(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Built-in presets. Rule syntax: Claude Code `Tool` / `Tool(specifier)`;
/// Codex values from its `config.toml` reference.
pub fn builtin_presets() -> Vec<PermissionPreset> {
    vec![
        PermissionPreset {
            id: "read-only-review".into(),
            claude: PermissionLists {
                allow: rules(&[
                    "Read",
                    "Grep",
                    "Glob",
                    "Bash(git diff:*)",
                    "Bash(git log:*)",
                    "Bash(git status)",
                ]),
                deny: rules(&["Edit", "MultiEdit", "Write", "NotebookEdit"]),
                ask: rules(&["Bash", "WebFetch"]),
            },
            codex_approval_policy: "on-request".into(),
            codex_sandbox_mode: "read-only".into(),
        },
        PermissionPreset {
            id: "trusted-repo".into(),
            claude: PermissionLists {
                allow: rules(&[
                    "Read",
                    "Grep",
                    "Glob",
                    "Edit",
                    "MultiEdit",
                    "Write",
                    "Bash(git status)",
                    "Bash(git diff:*)",
                    "Bash(git add:*)",
                    "Bash(git commit:*)",
                ]),
                deny: rules(&["Read(./.env)", "Read(./.env.*)", "Bash(rm -rf:*)"]),
                ask: rules(&["Bash(git push:*)"]),
            },
            codex_approval_policy: "on-request".into(),
            codex_sandbox_mode: "workspace-write".into(),
        },
        PermissionPreset {
            id: "ci".into(),
            claude: PermissionLists {
                allow: rules(&["Read", "Grep", "Glob", "Edit", "MultiEdit", "Write", "Bash"]),
                deny: rules(&[
                    "WebFetch",
                    "Bash(git push:*)",
                    "Bash(curl:*)",
                    "Read(./.env)",
                ]),
                ask: vec![],
            },
            codex_approval_policy: "never".into(),
            codex_sandbox_mode: "workspace-write".into(),
        },
    ]
}

fn preset(id: &str) -> Result<PermissionPreset, AppError> {
    builtin_presets()
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| {
            AppError::localized(
                "permission_presets.unknown",
                format!("未知的权限预设：{id}"),
                format!("Unknown permission preset: {id}"),
            )
        })
}

fn unsupported_app(app: &AppType) -> AppError {
    AppError::localized(
        "permission_presets.unsupported_app",
        format!("{} 不支持权限预设", app.as_str()),
        format!("{} does not support permission presets", app.as_str()),
    )
}

fn codex_project_unsupported() -> AppError {
    AppError::localized(
        "permission_presets.codex_project_unsupported",
        "Codex 没有项目级配置文件，只能全局应用预设",
        "Codex has no per-project config file; apply the preset globally",
    )
}

/// Rules of `entries` already present in a Claude settings document.
fn present_rules(settings: &Value, entries: &PermissionLists) -> PermissionLists {
    let has = |key: &str, rule: &String| {
        settings
            .get("permissions")
            .and_then(|p| p.get(key))
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(rule)))
    };
    PermissionLists {
        allow: entries
            .allow
            .iter()
            .filter(|r| has("allow", r))
            .cloned()
            .collect(),
        deny: entries
            .deny
            .iter()
            .filter(|r| has("deny", r))
            .cloned()
            .collect(),
        ask: entries
            .ask
            .iter()
            .filter(|r| has("ask", r))
            .cloned()
            .collect(),
    }
}

fn read_global_claude_stripped() -> Value {
    let path = crate::config::get_claude_settings_path();
    let mut v: Value = if crate::config::overlay_exists(&path) {
        crate::config::read_json_file(&path).unwrap_or_else(|_| Value::Object(Map::new()))
    } else {
        Value::Object(Map::new())
    };
    live_overlay::strip_claude_current(&mut v);
    v
}

pub fn project_settings_path(project_dir: &Path) -> PathBuf {
    project_dir.join(".claude").join("settings.local.json")
}

fn validate_project_dir(dir: &str) -> Result<PathBuf, AppError> {
    let path = PathBuf::from(dir.trim());
    if dir.trim().is_empty() || !path.is_dir() {
        return Err(AppError::localized(
            "permission_presets.project_missing",
            format!("项目目录不存在：{dir}"),
            format!("Project folder not found: {dir}"),
        ));
    }
    Ok(std::fs::canonicalize(&path).unwrap_or(path))
}

pub fn status() -> PresetStatus {
    let state = live_overlay::load();
    PresetStatus {
        presets: builtin_presets(),
        claude_global: state.claude_preset.map(|p| p.preset_id),
        codex_global: state.codex_preset.map(|p| p.preset_id),
        projects: state
            .project_presets
            .into_iter()
            .map(|p| ProjectPresetInfo {
                project_dir: p.project_dir,
                preset_id: p.preset_id,
            })
            .collect(),
    }
}

fn read_text(path: &Path) -> Option<String> {
    crate::config::overlay_exists(path)
        .then(|| crate::config::read_to_string_overlaid(path).ok())
        .flatten()
}

fn remove_project(dir: &Path, record: &ProjectPresetState) -> Result<(), AppError> {
    let path = project_settings_path(dir);
    let current = read_text(&path);
    let untouched = current.as_deref().is_some_and(|c| {
        crate::config::own_writes::fingerprint(c.as_bytes()) == record.written_fingerprint
    });
    if untouched {
        return match &record.original {
            Some(original) => crate::config::atomic_write(&path, original.as_bytes()),
            None => crate::config::delete_file(&path),
        };
    }
    // Edited since: remove only the preset's rules.
    let Some(current) = current else {
        return Ok(());
    };
    let mut v: Value = serde_json::from_str(&current).map_err(|e| AppError::json(&path, e))?;
    if let Some(root) = v.as_object_mut() {
        live_overlay::claude_remove_permissions(root, &record.entries, &record.preexisting);
    }
    crate::config::write_json_file(&path, &v)
}

fn apply_project(dir: &Path, preset: &PermissionPreset) -> Result<ProjectPresetState, AppError> {
    let path = project_settings_path(dir);
    let original = read_text(&path);
    let mut v: Value = match &original {
        Some(text) if !text.trim().is_empty() => {
            serde_json::from_str(text).map_err(|e| AppError::json(&path, e))?
        }
        _ => Value::Object(Map::new()),
    };
    let preexisting = present_rules(&v, &preset.claude);
    if let Some(root) = v.as_object_mut() {
        live_overlay::claude_add_permissions(root, &preset.claude);
    }
    let text =
        serde_json::to_string_pretty(&v).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::write_text_file(&path, &text)?;
    Ok(ProjectPresetState {
        project_dir: dir.display().to_string(),
        preset_id: preset.id.clone(),
        entries: preset.claude.clone(),
        preexisting,
        original,
        written_fingerprint: crate::config::own_writes::fingerprint(text.as_bytes()),
    })
}

/// Apply `preset_id` (or remove the current preset when `None`) for `app`,
/// globally or for `project_dir` (Claude Code only).
pub fn set(
    app: &AppType,
    preset_id: Option<&str>,
    project_dir: Option<&str>,
) -> Result<(), AppError> {
    let preset = preset_id.map(preset).transpose()?;
    match (app, project_dir) {
        (AppType::Claude, Some(dir)) => {
            let dir = validate_project_dir(dir)?;
            let key = dir.display().to_string();
            let mut state = live_overlay::load();
            crate::config::apply_staged(
                || {
                    if let Some(pos) = state
                        .project_presets
                        .iter()
                        .position(|p| p.project_dir == key)
                    {
                        let record = state.project_presets.remove(pos);
                        remove_project(&dir, &record)?;
                    }
                    if let Some(preset) = &preset {
                        let record = apply_project(&dir, preset)?;
                        state.project_presets.push(record);
                    }
                    live_overlay::save(&state)
                },
                |_| {},
            )
        }
        (AppType::Claude, None) => {
            let current = read_global_claude_stripped();
            live_overlay::update(|s| {
                s.claude_preset = preset.as_ref().map(|p| ClaudePresetState {
                    preset_id: p.id.clone(),
                    entries: p.claude.clone(),
                    preexisting: present_rules(&current, &p.claude),
                });
                Ok(())
            })
        }
        (AppType::Codex, None) => live_overlay::update(|s| {
            s.codex_preset = preset.as_ref().map(|p| CodexPresetState {
                preset_id: p.id.clone(),
                approval_policy: p.codex_approval_policy.clone(),
                sandbox_mode: p.codex_sandbox_mode.clone(),
            });
            Ok(())
        }),
        (AppType::Codex, Some(_)) => Err(codex_project_unsupported()),
        _ => Err(unsupported_app(app)),
    }
}

/// What [`set`] would write, as a masked per-file diff (UX-07).
pub fn preview(
    app: &AppType,
    preset_id: Option<&str>,
    project_dir: Option<&str>,
) -> Result<LiveChangePreview, AppError> {
    let (result, writes) = crate::config::capture_writes(|| set(app, preset_id, project_dir));
    result?;
    let state_file = live_overlay::state_path();
    let writes = writes
        .into_iter()
        .filter(|w| w.path != state_file)
        .collect();
    Ok(LiveChangePreview {
        app: app.as_str().to_string(),
        provider_id: preset_id.unwrap_or_default().to_string(),
        proxy_managed: false,
        files: crate::services::provider::preview::changes_from_capture(writes),
    })
}

#[cfg(test)]
#[path = "permission_presets_tests.rs"]
mod tests;
