//! Start a CLI once with a chosen provider, without switching (AG-02, ADR-0015).
//!
//! A [`LaunchPlan`] is the program, its arguments, extra environment and the
//! temporary files that carry the provider for one run:
//!
//! | App | How the provider reaches the CLI |
//! |---|---|
//! | Claude Code | a private temp settings file passed with `--settings` (env block) |
//! | Codex | `-c key=value` overrides of the active `model_providers` entry; the key in `CC_SWITCH_CODEX_API_KEY` (`env_key`) |
//! | Gemini CLI | provider env vars; API-key auth through a temp system-settings file (`GEMINI_CLI_SYSTEM_SETTINGS_PATH`) |
//! | Grok Build | a temp config dir (`GROK_HOME`) whose `config.toml` is the provider's; other entries link to `~/.grok` |
//!
//! The live configs are never written. The same plan feeds `cc-switch-cli run`
//! ([`runner`]), the provider terminal (AG-03, [`render`]) and session resume
//! with a provider (AG-09).

mod codex;
pub mod render;
pub mod runner;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::store::AppState;

/// Prefixes of temp files/dirs created for a launch (swept after an hour by
/// `cleanup_stale_launch_files` when a run was killed before cleaning up).
pub const TEMP_PREFIXES: &[&str] = &["claude_", "cc_switch_gemini_", "cc_switch_grok_"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub app: AppType,
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Removed after the CLI exits.
    pub temp_paths: Vec<PathBuf>,
}

impl LaunchPlan {
    /// Delete the temp files (best effort).
    pub fn cleanup(&self) {
        for path in &self.temp_paths {
            let result = if path.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            };
            if let Err(e) = result {
                if e.kind() != std::io::ErrorKind::NotFound {
                    log::warn!("could not remove {}: {e}", path.display());
                }
            }
        }
    }
}

/// Apps a provider can be launched with unswitched.
pub fn supports_app(app: &AppType) -> bool {
    matches!(
        app,
        AppType::Claude | AppType::Codex | AppType::Gemini | AppType::GrokBuild
    )
}

/// The CLI program of an app.
pub fn program_for(app: &AppType) -> Option<&'static str> {
    match app {
        AppType::Claude => Some("claude"),
        AppType::Codex => Some("codex"),
        AppType::Gemini => Some("gemini"),
        AppType::GrokBuild => Some("grok"),
        _ => None,
    }
}

pub fn unsupported(app: &AppType) -> AppError {
    AppError::localized(
        "launch.unsupported_app",
        format!("{} 不支持不切换供应商直接启动", app.as_str()),
        format!(
            "{} cannot be started with a provider without switching",
            app.as_str()
        ),
    )
}

fn provider_not_found(app: &AppType, name: &str) -> AppError {
    AppError::localized(
        "launch.provider_not_found",
        format!("{} 没有名为「{name}」的供应商", app.as_str()),
        format!("No {} provider named '{name}'", app.as_str()),
    )
}

/// Find a provider by id, then exact name, then case-insensitive name, and
/// return it with the app's common-config snippet applied.
pub fn resolve_provider(
    state: &AppState,
    app: &AppType,
    id_or_name: &str,
) -> Result<Provider, AppError> {
    let providers = state.db.get_all_providers(app.as_str())?;
    let wanted = id_or_name.trim();
    let provider = providers
        .get(wanted)
        .or_else(|| providers.values().find(|p| p.name == wanted))
        .or_else(|| {
            providers
                .values()
                .find(|p| p.name.eq_ignore_ascii_case(wanted))
        })
        .cloned()
        .ok_or_else(|| provider_not_found(app, wanted))?;
    let mut effective = provider.clone();
    effective.settings_config =
        crate::services::provider::build_effective_settings_with_common_config(
            state.db.as_ref(),
            app,
            &provider,
        )?;
    Ok(effective)
}

fn env_strings(settings: &Value) -> Vec<(String, String)> {
    settings
        .get("env")
        .and_then(Value::as_object)
        .map(|env| {
            env.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn private_temp_file(
    temp_dir: &Path,
    prefix: &str,
    suffix: &str,
    contents: &[u8],
) -> Result<PathBuf, AppError> {
    use std::io::Write;
    // O_EXCL + 0600 on unix: a planted symlink cannot redirect the write.
    let mut file = tempfile::Builder::new()
        .prefix(prefix)
        .suffix(suffix)
        .tempfile_in(temp_dir)
        .map_err(|e| AppError::io(temp_dir, e))?;
    file.write_all(contents)
        .map_err(|e| AppError::io(file.path(), e))?;
    let (_file, path) = file.keep().map_err(|e| AppError::Message(e.to_string()))?;
    Ok(path)
}

fn safe_component(raw: &str) -> String {
    let s: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if s.is_empty() {
        "provider".into()
    } else {
        s
    }
}

/// Build the plan for `provider` (effective settings) with the CLI's own
/// `extra_args` appended. Temp files are created in `temp_dir`.
pub fn build_plan(
    app: &AppType,
    provider: &Provider,
    extra_args: &[String],
    temp_dir: &Path,
) -> Result<LaunchPlan, AppError> {
    let program = program_for(app).ok_or_else(|| unsupported(app))?;
    let settings = &provider.settings_config;
    let mut plan = LaunchPlan {
        app: app.clone(),
        program: program.to_string(),
        args: Vec::new(),
        env: Vec::new(),
        temp_paths: Vec::new(),
    };
    match app {
        AppType::Claude => {
            let mut env = Map::new();
            for (k, v) in env_strings(settings) {
                env.insert(k, Value::String(v));
            }
            let body = serde_json::to_vec_pretty(&json!({ "env": env }))
                .map_err(|e| AppError::JsonSerialize { source: e })?;
            let prefix = format!("claude_{}_", safe_component(&provider.id));
            let path = private_temp_file(temp_dir, &prefix, ".json", &body)?;
            plan.args = vec!["--settings".into(), path.display().to_string()];
            plan.temp_paths.push(path);
        }
        AppType::Codex => {
            let config = settings
                .get("config")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let api_key = settings
                .get("auth")
                .and_then(crate::codex_config::extract_codex_auth_api_key);
            let (args, env) = codex::overrides(config, api_key.as_deref())?;
            plan.args = args;
            plan.env = env;
        }
        AppType::Gemini => {
            plan.env = env_strings(settings);
            let has_key = plan.env.iter().any(|(k, v)| {
                matches!(k.as_str(), "GEMINI_API_KEY" | "GOOGLE_API_KEY") && !v.trim().is_empty()
            });
            if has_key {
                let system = gemini_system_settings();
                let body = serde_json::to_vec_pretty(&system)
                    .map_err(|e| AppError::JsonSerialize { source: e })?;
                let path = private_temp_file(temp_dir, "cc_switch_gemini_", ".json", &body)?;
                plan.env.push((
                    "GEMINI_CLI_SYSTEM_SETTINGS_PATH".into(),
                    path.display().to_string(),
                ));
                plan.temp_paths.push(path);
            }
        }
        AppType::GrokBuild => {
            let config = settings
                .get("config")
                .and_then(Value::as_str)
                .unwrap_or_default();
            crate::grok_config::validate_config_toml(config)?;
            let dir = grok_overlay(temp_dir, config)?;
            plan.env
                .push(("GROK_HOME".into(), dir.display().to_string()));
            plan.temp_paths.push(dir);
        }
        _ => return Err(unsupported(app)),
    }
    plan.args.extend(extra_args.iter().cloned());
    Ok(plan)
}

/// Gemini CLI system settings (highest precedence) with API-key auth. An
/// existing system settings file is kept as the base so admin policy stays.
fn gemini_system_settings() -> Value {
    let existing = std::env::var_os("GEMINI_CLI_SYSTEM_SETTINGS_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(default_gemini_system_settings_path);
    let mut v: Value = std::fs::read_to_string(&existing)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    v["security"] = match v.get("security").cloned() {
        Some(Value::Object(mut sec)) => {
            let mut auth = sec
                .get("auth")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            auth.insert("selectedType".into(), json!("gemini-api-key"));
            sec.insert("auth".into(), Value::Object(auth));
            Value::Object(sec)
        }
        _ => json!({ "auth": { "selectedType": "gemini-api-key" } }),
    };
    v
}

fn default_gemini_system_settings_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        PathBuf::from("/Library/Application Support/GeminiCli/settings.json")
    } else if cfg!(windows) {
        PathBuf::from(r"C:\ProgramData\gemini-cli\settings.json")
    } else {
        PathBuf::from("/etc/gemini-cli/settings.json")
    }
}

/// Temp Grok Build home: the provider's `config.toml` (plus the MCP servers
/// of the live config) and, on unix, links to every other entry of the real
/// config dir so sessions and history are shared.
fn grok_overlay(temp_dir: &Path, provider_config: &str) -> Result<PathBuf, AppError> {
    let dir = tempfile::Builder::new()
        .prefix("cc_switch_grok_")
        .tempdir_in(temp_dir)
        .map_err(|e| AppError::io(temp_dir, e))?
        .keep();
    let real = crate::grok_config::get_grok_config_dir();
    let mut config = provider_config.to_string();
    if let Ok(live) = std::fs::read_to_string(real.join("config.toml")) {
        config = codex::copy_mcp_tables(&live, &config);
    }
    if let Err(e) = crate::config::atomic_write(&dir.join("config.toml"), config.as_bytes()) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    #[cfg(unix)]
    if let Ok(entries) = std::fs::read_dir(&real) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == "config.toml" {
                continue;
            }
            let _ = std::os::unix::fs::symlink(entry.path(), dir.join(&name));
        }
    }
    Ok(dir)
}

/// Split a stored resume command (`codex resume <id>`) into program + args.
pub fn split_command(command: &str) -> Vec<String> {
    command.split_whitespace().map(str::to_string).collect()
}

/// AG-09: plan that resumes a session with `provider_id` instead of the
/// globally active provider. `resume_command` is the session's own command.
pub fn resume_plan(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
    resume_command: &str,
    temp_dir: &Path,
) -> Result<LaunchPlan, AppError> {
    let parts = split_command(resume_command);
    let expected = program_for(app).ok_or_else(|| unsupported(app))?;
    match parts.first() {
        Some(p) if p == expected => {}
        _ => {
            return Err(AppError::localized(
                "launch.resume_command_mismatch",
                format!("恢复命令不是 {expected} 命令"),
                format!("The resume command does not start {expected}"),
            ))
        }
    }
    let provider = resolve_provider(state, app, provider_id)?;
    build_plan(app, &provider, &parts[1..], temp_dir)
}

/// AG-09: build the resume plan and hand it to `launch` (a terminal in the
/// app, a stub in tests). Temp files are removed when `launch` fails.
pub fn resume_with_provider(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
    resume_command: &str,
    cwd: Option<&Path>,
    temp_dir: &Path,
    launch: impl FnOnce(&LaunchPlan, Option<&Path>) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let plan = resume_plan(state, app, provider_id, resume_command, temp_dir)?;
    launch(&plan, cwd).inspect_err(|_| plan.cleanup())
}
