//! Launch a terminal with a provider-specific Claude configuration.

use crate::app_config::AppType;
use std::path::{Path, PathBuf};

/// 从提供商配置中提取环境变量
pub(crate) fn extract_env_vars_from_config(
    config: &serde_json::Value,
    app_type: &AppType,
) -> Vec<(String, String)> {
    let mut env_vars = Vec::new();

    let Some(obj) = config.as_object() else {
        return env_vars;
    };

    // 处理 env 字段（Claude/Gemini 通用）
    if let Some(env) = obj.get("env").and_then(|v| v.as_object()) {
        for (key, value) in env {
            if let Some(str_val) = value.as_str() {
                env_vars.push((key.clone(), str_val.to_string()));
            }
        }

        // 处理 base_url: 根据应用类型添加对应的环境变量
        let base_url_key = match app_type {
            AppType::Claude | AppType::ClaudeDesktop => Some("ANTHROPIC_BASE_URL"),
            AppType::Gemini => Some("GOOGLE_GEMINI_BASE_URL"),
            _ => None,
        };

        if let Some(key) = base_url_key {
            if let Some(url_str) = env.get(key).and_then(|v| v.as_str()) {
                env_vars.push((key.to_string(), url_str.to_string()));
            }
        }
    }

    // Codex 使用 auth 字段转换为 OPENAI_API_KEY
    if *app_type == AppType::Codex {
        if let Some(auth) = obj.get("auth").and_then(|v| v.as_str()) {
            env_vars.push(("OPENAI_API_KEY".to_string(), auth.to_string()));
        }
    }

    // Gemini 使用 api_key 字段转换为 GEMINI_API_KEY
    if *app_type == AppType::Gemini {
        if let Some(api_key) = obj.get("api_key").and_then(|v| v.as_str()) {
            env_vars.push(("GEMINI_API_KEY".to_string(), api_key.to_string()));
        }
    }

    env_vars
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

/// 创建临时配置文件并在用户首选终端中启动 claude
/// 使用 --settings 参数传入提供商特定的 API 配置
pub(crate) fn launch_terminal_with_env(
    env_vars: Vec<(String, String)>,
    provider_id: &str,
    cwd: Option<&Path>,
) -> Result<(), String> {
    let config_file = crate::temp_files::create_private_file(
        &format!(
            "claude_{}_",
            crate::temp_files::sanitize_component(provider_id)
        ),
        ".json",
    )?;

    // 创建并写入配置文件
    write_claude_config(&config_file, &env_vars)?;

    let body = provider_script_body(&config_file, cwd);
    let result = super::write_launcher_script("launcher", &body, &[config_file.as_path()])
        .and_then(|spec| super::launch_with_preferred(&spec));
    if result.is_err() {
        let _ = std::fs::remove_file(&config_file);
    }
    result
}

#[cfg(not(windows))]
fn provider_script_body(config_file: &Path, cwd: Option<&Path>) -> String {
    use super::shell::{
        build_exec_line, build_final_shell_cd_command, build_provider_command_line, get_user_shell,
        shell_single_quote,
    };
    let shell = get_user_shell();
    let config_path = config_file.to_string_lossy();
    format!(
        "echo \"Using provider-specific claude config:\"\necho {quoted}\n{provider_command}\n{final_cd}\n{exec_line}",
        quoted = shell_single_quote(&config_path),
        provider_command = build_provider_command_line(&shell, &config_path, cwd),
        final_cd = build_final_shell_cd_command(&shell, cwd),
        exec_line = build_exec_line(&shell, cwd),
    )
}

#[cfg(windows)]
fn provider_script_body(config_file: &Path, cwd: Option<&Path>) -> String {
    use super::shell::{build_windows_cwd_command, escape_windows_batch_value};
    let config_path = escape_windows_batch_value(&config_file.to_string_lossy());
    format!(
        "{cwd_command}echo Using provider-specific claude config:\necho {config_path}\nclaude --settings \"{config_path}\"",
        cwd_command = build_windows_cwd_command(cwd),
    )
}
