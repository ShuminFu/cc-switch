//! Launch a terminal with a provider-specific Claude configuration.

use crate::app_config::AppType;
use std::path::{Path, PathBuf};

/// Environment variables of a provider's `env` block (Claude, Gemini).
///
/// Codex keeps its key and base URL in `auth` / TOML instead; it is
/// launched with a generated `CODEX_HOME` (see [`prepare_codex_home`]).
pub(crate) fn extract_env_vars_from_config(config: &serde_json::Value) -> Vec<(String, String)> {
    config
        .get("env")
        .and_then(|v| v.as_object())
        .map(|env| {
            env.iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// What a provider terminal runs (CCS-1024): the CLI of the app, the
/// provider's environment and the temporary files carrying its config.
#[derive(Debug, Default)]
pub(crate) struct LaunchPlan {
    /// Name of the tool (`claude`, `codex`, `gemini`).
    pub tool: &'static str,
    /// Arguments after the tool name (unquoted).
    pub args: Vec<String>,
    /// Exported for the tool only.
    pub env: Vec<(String, String)>,
    /// Removed once the tool exits.
    pub temp_files: Vec<PathBuf>,
    pub temp_dirs: Vec<PathBuf>,
}

impl LaunchPlan {
    pub(crate) fn cleanup(&self) {
        for file in &self.temp_files {
            let _ = std::fs::remove_file(file);
        }
        for dir in &self.temp_dirs {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Environment variable names that are safe to write into a launcher script.
pub(crate) fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Writes a private `CODEX_HOME` (0700 directory, 0600 files) holding the
/// provider's `config.toml` and `auth.json`, so `codex` uses the provider's
/// base URL, `model_provider` and key without touching `~/.codex`. Returns
/// the directory and the provider's key.
pub(crate) fn prepare_codex_home(
    config: &serde_json::Value,
    provider_id: &str,
) -> Result<(PathBuf, Option<String>), String> {
    let config_text = config
        .get("config")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let auth = config.get("auth");
    let api_key = crate::codex_config::extract_codex_api_key(auth, Some(config_text));
    let auth_doc = match auth {
        Some(serde_json::Value::Object(map)) if !map.is_empty() => {
            serde_json::Value::Object(map.clone())
        }
        _ => serde_json::json!({ "OPENAI_API_KEY": api_key }),
    };

    let dir = tempfile::Builder::new()
        .prefix(&format!(
            "cc-switch-codex_{}_",
            crate::temp_files::sanitize_component(provider_id)
        ))
        .rand_bytes(12)
        .tempdir_in(crate::temp_files::launch_dir()?)
        .map_err(|e| format!("创建 CODEX_HOME 失败: {e}"))?
        .keep();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("设置 CODEX_HOME 权限失败: {e}"));
        }
    }
    let write = |name: &str, bytes: &[u8]| {
        crate::config::atomic_write_with_mode(&dir.join(name), bytes, 0o600)
            .map_err(|e| format!("写入 {name} 失败: {e}"))
    };
    let result = serde_json::to_vec_pretty(&auth_doc)
        .map_err(|e| format!("序列化 auth.json 失败: {e}"))
        .and_then(|auth_json| {
            write("config.toml", config_text.as_bytes())?;
            write("auth.json", &auth_json)
        });
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok((dir, api_key))
}

/// The launch plan of a provider of `app_type`.
pub(crate) fn plan_launch(
    app_type: &AppType,
    config: &serde_json::Value,
    provider_id: &str,
) -> Result<LaunchPlan, String> {
    use crate::services::provider::adapters::{adapter_for, TerminalLaunch};
    match adapter_for(app_type).terminal_launch() {
        Some(TerminalLaunch::ClaudeSettingsFile) => {
            let config_file = crate::temp_files::create_private_file(
                &format!(
                    "claude_{}_",
                    crate::temp_files::sanitize_component(provider_id)
                ),
                ".json",
            )?;
            if let Err(e) = write_claude_config(&config_file, &extract_env_vars_from_config(config))
            {
                let _ = std::fs::remove_file(&config_file);
                return Err(e);
            }
            Ok(LaunchPlan {
                tool: "claude",
                args: vec![
                    "--settings".to_string(),
                    config_file.to_string_lossy().into_owned(),
                ],
                temp_files: vec![config_file],
                ..Default::default()
            })
        }
        Some(TerminalLaunch::CodexHome) => {
            let (home, api_key) = prepare_codex_home(config, provider_id)?;
            let mut env = vec![(
                "CODEX_HOME".to_string(),
                home.to_string_lossy().into_owned(),
            )];
            if let Some(key) = api_key {
                // Configs with `env_key = "OPENAI_API_KEY"` read it from here.
                env.push(("OPENAI_API_KEY".to_string(), key));
            }
            Ok(LaunchPlan {
                tool: "codex",
                env,
                temp_dirs: vec![home],
                ..Default::default()
            })
        }
        Some(TerminalLaunch::GeminiEnv) => Ok(LaunchPlan {
            tool: "gemini",
            env: extract_env_vars_from_config(config)
                .into_iter()
                .filter(|(k, _)| valid_env_name(k))
                .collect(),
            ..Default::default()
        }),
        None => Err(format!(
            "Opening a terminal with a provider is not supported for {}",
            app_type.as_str()
        )),
    }
}

pub(crate) fn resolve_launch_cwd(cwd: Option<String>) -> Result<Option<PathBuf>, String> {
    let Some(raw_path) = cwd.filter(|value| !value.trim().is_empty()) else {
        return Ok(None);
    };

    if raw_path.contains('\n') || raw_path.contains('\r') {
        return Err("目录路径包含非法换行符".to_string());
    }

    let path = Path::new(&raw_path);
    if !path.exists() {
        return Err(format!("目录不存在: {raw_path}"));
    }

    let resolved = std::fs::canonicalize(path).map_err(|e| format!("解析目录失败: {e}"))?;
    if !resolved.is_dir() {
        return Err(format!("选择的路径不是文件夹: {}", resolved.display()));
    }

    // Strip Windows extended-length prefix that canonicalize produces,
    // as it can break batch scripts and other shell commands.
    // Special-case \\?\UNC\server\share -> \\server\share for network/WSL paths.
    #[cfg(target_os = "windows")]
    let resolved = {
        let s = resolved.to_string_lossy();
        if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
            PathBuf::from(format!(r"\\{unc}"))
        } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
            PathBuf::from(stripped)
        } else {
            resolved
        }
    };

    Ok(Some(resolved))
}

/// 写入 claude 配置文件
pub(crate) fn write_claude_config(
    config_file: &std::path::Path,
    env_vars: &[(String, String)],
) -> Result<(), String> {
    let mut config_obj = serde_json::Map::new();
    let mut env_obj = serde_json::Map::new();

    for (key, value) in env_vars {
        env_obj.insert(key.clone(), serde_json::Value::String(value.clone()));
    }

    config_obj.insert("env".to_string(), serde_json::Value::Object(env_obj));

    let config_json =
        serde_json::to_string_pretty(&config_obj).map_err(|e| format!("序列化配置失败: {e}"))?;

    std::fs::write(config_file, config_json).map_err(|e| format!("写入配置文件失败: {e}"))
}

/// Opens the user's terminal running the app's CLI with a provider's
/// configuration (CCS-1024).
pub(crate) fn launch_provider_terminal(
    app_type: &AppType,
    config: &serde_json::Value,
    provider_id: &str,
    cwd: Option<&Path>,
) -> Result<(), String> {
    let plan = plan_launch(app_type, config, provider_id)?;
    let result = launch_plan(&plan, cwd);
    if result.is_err() {
        plan.cleanup();
    }
    result
}

/// Private env file the launcher sources and deletes at once, so keys never
/// sit in the script itself.
#[cfg(not(windows))]
fn write_env_file(plan: &LaunchPlan) -> Result<Option<PathBuf>, String> {
    use super::shell::shell_single_quote;
    let lines: String = plan
        .env
        .iter()
        .filter(|(k, _)| valid_env_name(k))
        .map(|(k, v)| format!("{k}={}\n", shell_single_quote(v)))
        .collect();
    if lines.is_empty() {
        return Ok(None);
    }
    let file = crate::temp_files::create_private_file(&format!("{}_env_", plan.tool), ".sh")?;
    if let Err(e) = std::fs::write(&file, lines) {
        let _ = std::fs::remove_file(&file);
        return Err(format!("写入环境变量文件失败: {e}"));
    }
    Ok(Some(file))
}

#[cfg(not(windows))]
fn launch_plan(plan: &LaunchPlan, cwd: Option<&Path>) -> Result<(), String> {
    let env_file = write_env_file(plan)?;
    let body = provider_script_body(plan, env_file.as_deref(), cwd);
    let mut cleanup: Vec<&Path> = plan.temp_files.iter().map(PathBuf::as_path).collect();
    cleanup.extend(env_file.as_deref());
    let result = super::write_launcher_script("launcher", &body, &cleanup)
        .and_then(|spec| super::launch_with_preferred(&spec));
    if result.is_err() {
        if let Some(file) = &env_file {
            let _ = std::fs::remove_file(file);
        }
    }
    result
}

#[cfg(windows)]
fn launch_plan(plan: &LaunchPlan, cwd: Option<&Path>) -> Result<(), String> {
    let body = provider_script_body(plan, cwd)?;
    let cleanup: Vec<&Path> = plan.temp_files.iter().map(PathBuf::as_path).collect();
    super::write_launcher_script("launcher", &body, &cleanup)
        .and_then(|spec| super::launch_with_preferred(&spec))
}

/// POSIX launcher body: load the environment, run the tool through the
/// user's shell, remove the provider's temp files, hand over to the shell.
#[cfg(not(windows))]
pub(crate) fn provider_script_body(
    plan: &LaunchPlan,
    env_file: Option<&Path>,
    cwd: Option<&Path>,
) -> String {
    use super::shell::{
        build_exec_line, build_final_shell_cd_command, build_tool_command_line, get_user_shell,
        shell_single_quote,
    };
    let shell = get_user_shell();
    let quote = |p: &Path| shell_single_quote(&p.to_string_lossy());
    let mut command = plan.tool.to_string();
    for arg in &plan.args {
        command.push(' ');
        command.push_str(&shell_single_quote(arg));
    }
    let mut body = format!(
        "echo {}\n",
        shell_single_quote(&format!("Using provider-specific {} config", plan.tool))
    );
    if let Some(file) = env_file {
        body.push_str(&format!(
            "set -a\n. {f}\nset +a\nrm -f -- {f}\n",
            f = quote(file)
        ));
    }
    body.push_str(&build_tool_command_line(&shell, &command, cwd));
    body.push('\n');
    let removals: Vec<String> = plan
        .temp_files
        .iter()
        .chain(plan.temp_dirs.iter())
        .map(|p| quote(p))
        .collect();
    if !removals.is_empty() {
        body.push_str(&format!("rm -rf -- {}\n", removals.join(" ")));
    }
    let names: Vec<&str> = plan
        .env
        .iter()
        .map(|(k, _)| k.as_str())
        .filter(|k| valid_env_name(k))
        .collect();
    if !names.is_empty() {
        body.push_str(&format!("unset {}\n", names.join(" ")));
    }
    body.push_str(&build_final_shell_cd_command(&shell, cwd));
    body.push_str(&build_exec_line(&shell, cwd));
    body
}

/// `set "NAME=value"` line of a batch file (quoted, so only `%` is special).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn batch_set_line(name: &str, value: &str) -> Result<String, String> {
    if !valid_env_name(name) || value.contains(['"', '\r', '\n']) {
        return Err(format!("Unsupported environment variable {name}"));
    }
    Ok(format!("set \"{name}={}\"", value.replace('%', "%%")))
}

#[cfg(windows)]
fn provider_script_body(plan: &LaunchPlan, cwd: Option<&Path>) -> Result<String, String> {
    use super::shell::{build_windows_cwd_command, escape_windows_batch_value};
    let mut body = format!(
        "{}echo Using provider-specific {} config\n",
        build_windows_cwd_command(cwd),
        plan.tool
    );
    for (name, value) in &plan.env {
        body.push_str(&batch_set_line(name, value)?);
        body.push('\n');
    }
    // `call`: the CLIs are .cmd shims; without it the script would not come
    // back to remove the provider's files.
    let mut command = format!("call {}", plan.tool);
    for arg in &plan.args {
        command.push_str(&format!(" \"{}\"", escape_windows_batch_value(arg)));
    }
    body.push_str(&command);
    body.push('\n');
    for dir in &plan.temp_dirs {
        body.push_str(&format!(
            "rmdir /s /q \"{}\" >nul 2>&1\n",
            escape_windows_batch_value(&dir.to_string_lossy())
        ));
    }
    Ok(body)
}
