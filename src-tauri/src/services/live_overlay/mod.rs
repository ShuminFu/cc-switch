//! CC Switch-owned parts of the Claude Code and Codex live configs that are
//! not provider settings (ADR-0015): Claude Code hooks (AG-05), permission
//! presets (AG-08), Codex `[profiles.cc-*]` (AG-04) and the CC Switch
//! status line (OB-03).
//!
//! Provider switches and proxy takeover rewrite `~/.claude/settings.json` and
//! `~/.codex/config.toml` from provider data. To keep the managed parts across
//! every rewrite, the live writers call [`finalize_claude`] /
//! [`finalize_codex`] (strip, then re-apply the current overlay) and the live
//! readers call [`strip_claude`] / [`strip_codex`], so managed entries never
//! leak into provider snapshots, common-config snippets or takeover backups.
//!
//! The overlay state is a small JSON file next to the database
//! (`live-overlay.json`), read on every live write. It is device-local: it
//! describes this machine's live files.

mod claude;
mod codex;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;

pub(crate) use claude::{
    add_permissions as claude_add_permissions, remove_permissions as claude_remove_permissions,
};
pub use claude::{apply_claude, list_hooks as claude_list_hooks, strip_claude};
pub use codex::{apply_codex, strip_codex, CODEX_PRESET_MARKER};

/// One Claude Code hook command managed by CC Switch (AG-05).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedHook {
    pub id: String,
    /// Claude Code hook event (`PreToolUse`, `PostToolUse`, `Stop`, ...).
    pub event: String,
    /// Tool matcher (`Bash`, `Edit|Write`, ...); `None` for events without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub matcher: Option<String>,
    pub command: String,
    /// Seconds; Claude Code's default applies when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub timeout: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub description: Option<String>,
    pub enabled: bool,
}

/// Claude `permissions` lists (AG-08).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionLists {
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
    #[serde(default)]
    pub ask: Vec<String>,
}

impl PermissionLists {
    pub fn lists(&self) -> [(&'static str, &Vec<String>); 3] {
        [
            ("allow", &self.allow),
            ("deny", &self.deny),
            ("ask", &self.ask),
        ]
    }

    pub fn is_empty(&self) -> bool {
        self.allow.is_empty() && self.deny.is_empty() && self.ask.is_empty()
    }
}

/// A permission preset applied to the global Claude Code settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudePresetState {
    pub preset_id: String,
    pub entries: PermissionLists,
    /// Entries that were already in the live file when the preset was
    /// applied: removing the preset keeps them.
    #[serde(default)]
    pub preexisting: PermissionLists,
}

/// A permission preset applied to the global Codex `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexPresetState {
    pub preset_id: String,
    pub approval_policy: String,
    pub sandbox_mode: String,
}

/// A provider exposed as `codex --profile <name>` (AG-04).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexProfileState {
    pub provider_id: String,
    /// `cc-<slug>`; also the `[model_providers.<name>]` id.
    pub name: String,
    /// Body of `[profiles.<name>]` (TOML).
    pub profile_toml: String,
    /// Body of `[model_providers.<name>]` (TOML); `None` for built-in providers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_toml: Option<String>,
    /// Environment variable holding the API key (`None`: Codex login).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_key: Option<String>,
}

/// A preset applied to a project's `.claude/settings.local.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPresetState {
    pub project_dir: String,
    pub preset_id: String,
    pub entries: PermissionLists,
    #[serde(default)]
    pub preexisting: PermissionLists,
    /// File content before the preset (`None`: the file did not exist).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    /// Fingerprint of what CC Switch wrote; when the file still matches,
    /// removing the preset restores `original` byte for byte.
    #[serde(default)]
    pub written_fingerprint: u64,
}

/// The Claude Code `statusLine` installed by CC Switch (OB-03).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusLineState {
    /// The status-line command (`cc-switch-cli statusline`).
    pub command: String,
    /// The user's own `statusLine` when ours was installed; restored on
    /// removal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayState {
    #[serde(default)]
    pub claude_hooks: Vec<ManagedHook>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_preset: Option<ClaudePresetState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_preset: Option<CodexPresetState>,
    #[serde(default)]
    pub codex_profiles: Vec<CodexProfileState>,
    #[serde(default)]
    pub project_presets: Vec<ProjectPresetState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_status_line: Option<StatusLineState>,
}

pub const STATE_FILE: &str = "live-overlay.json";

pub fn state_path() -> PathBuf {
    crate::config::get_app_config_dir().join(STATE_FILE)
}

/// Current overlay state; a missing or unreadable file is an empty overlay.
pub fn load() -> OverlayState {
    let path = state_path();
    if !crate::config::overlay_exists(&path) {
        return OverlayState::default();
    }
    match crate::config::read_to_string_overlaid(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            log::warn!("ignoring invalid {}: {e}", path.display());
            OverlayState::default()
        }),
        Err(e) => {
            log::warn!("cannot read {}: {e}", path.display());
            OverlayState::default()
        }
    }
}

pub fn save(state: &OverlayState) -> Result<(), AppError> {
    let path = state_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let text =
        serde_json::to_string_pretty(state).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write(&path, text.as_bytes())
}

/// Claude settings about to be written: managed parts replaced by the
/// current overlay.
pub fn finalize_claude(settings: &Value) -> Value {
    let state = load();
    let mut out = settings.clone();
    strip_claude(&mut out, &state);
    apply_claude(&mut out, &state);
    out
}

/// Claude settings read from the live file without the managed parts.
pub fn strip_claude_current(settings: &mut Value) {
    strip_claude(settings, &load());
}

/// Codex `config.toml` text about to be written, with the current overlay.
pub fn finalize_codex(text: &str) -> String {
    let state = load();
    if state == OverlayState::default() && !text.contains(CODEX_PRESET_MARKER) {
        return text.to_string();
    }
    let stripped = strip_codex(text, &state);
    apply_codex(&stripped, &state)
}

/// Codex `config.toml` text read from the live file without the overlay.
pub fn strip_codex_current(text: &str) -> String {
    let state = load();
    if state == OverlayState::default() && !text.contains(CODEX_PRESET_MARKER) {
        return text.to_string();
    }
    strip_codex(text, &state)
}

/// Rewrite the live Claude settings from `old` overlay to `new` overlay.
/// Nothing is created when the file is missing and `new` adds nothing.
pub fn reproject_claude(old: &OverlayState, new: &OverlayState) -> Result<(), AppError> {
    let path = crate::config::get_claude_settings_path();
    let exists = crate::config::overlay_exists(&path);
    let mut settings: Value = if exists {
        crate::config::read_json_file(&path)?
    } else {
        Value::Object(Default::default())
    };
    if !settings.is_object() {
        return Err(AppError::Config(format!(
            "{} must contain a JSON object",
            path.display()
        )));
    }
    let before = settings.clone();
    strip_claude(&mut settings, old);
    apply_claude(&mut settings, new);
    if settings == before {
        return Ok(());
    }
    if !exists && settings.as_object().is_some_and(|o| o.is_empty()) {
        return Ok(());
    }
    crate::config::write_json_file(&path, &settings)
}

/// Rewrite the live Codex `config.toml` from `old` overlay to `new` overlay.
pub fn reproject_codex(old: &OverlayState, new: &OverlayState) -> Result<(), AppError> {
    let path = crate::codex_config::get_codex_config_path();
    let exists = crate::config::overlay_exists(&path);
    let text = if exists {
        crate::config::read_to_string_overlaid(&path).map_err(|e| AppError::io(&path, e))?
    } else {
        String::new()
    };
    let next = apply_codex(&strip_codex(&text, old), new);
    if next == text || (!exists && next.trim().is_empty()) {
        return Ok(());
    }
    crate::config::write_text_file(&path, &next)
}

/// Change the overlay and re-project both live files in one staged apply.
pub fn update(f: impl FnOnce(&mut OverlayState) -> Result<(), AppError>) -> Result<(), AppError> {
    let old = load();
    let mut new = old.clone();
    f(&mut new)?;
    if new == old {
        return Ok(());
    }
    crate::config::apply_staged(
        || {
            save(&new)?;
            if claude_parts_differ(&old, &new) {
                reproject_claude(&old, &new)?;
            }
            if codex_parts_differ(&old, &new) {
                reproject_codex(&old, &new)?;
            }
            Ok(())
        },
        |_| {},
    )
}

fn claude_parts_differ(a: &OverlayState, b: &OverlayState) -> bool {
    a.claude_hooks != b.claude_hooks
        || a.claude_preset != b.claude_preset
        || a.claude_status_line != b.claude_status_line
}

fn codex_parts_differ(a: &OverlayState, b: &OverlayState) -> bool {
    a.codex_preset != b.codex_preset || a.codex_profiles != b.codex_profiles
}
