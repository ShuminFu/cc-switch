//! Misc commands (REF-05): `app_info` (links, clipboard, update check, portable
//! mode, init/migration results, theme, health check), `tool_versions`,
//! `tool_lifecycle` (install/update incl. WSL) and `tool_installations`
//! (discovery / conflict diagnosis). Terminal launching lives in
//! `services::terminal`; this file keeps the provider-terminal command.

#![allow(non_snake_case)]

use crate::app_config::AppType;
use crate::init_status::{InitErrorPayload, SkillsMigrationPayload};
use crate::services::ProviderService;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tauri::AppHandle;
use tauri::State;
use tauri_plugin_opener::OpenerExt;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

mod app_info;
mod tool_installations;
mod tool_lifecycle;
mod tool_versions;

pub(crate) use crate::services::terminal::launch_terminal_running;
pub use app_info::*;
pub use tool_installations::*;
pub use tool_lifecycle::*;
pub use tool_versions::*;
// Terminal helpers shared by the sibling modules above (and their tests).
use crate::services::terminal::*;

mod install_commands;
pub use install_commands::*;

/// 打开指定提供商的终端
///
/// 根据提供商配置的环境变量启动一个带有该提供商特定设置的终端
/// 无需检查是否为当前激活的提供商，任何提供商都可以打开终端
#[allow(non_snake_case)]
#[tauri::command]
pub async fn open_provider_terminal(
    app_handle: tauri::AppHandle,
    state: State<'_, crate::store::AppState>,
    app: String,
    #[allow(non_snake_case)] providerId: String,
    cwd: Option<String>,
) -> Result<bool, String> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    let launch_cwd = resolve_launch_cwd(cwd)?;

    // FEAT-10：工作目录命中目录规则时，先应用对应项目（与恢复会话一致）
    if let Some(dir) = launch_cwd.as_deref() {
        let dir = dir.to_string_lossy();
        if let Err(e) =
            crate::commands::apply_directory_profile_and_notify(&app_handle, &dir, &app).await
        {
            log::warn!("[Profile] 按目录规则应用项目失败（继续打开终端）: {e}");
        }
    }

    // 获取提供商配置
    let providers = ProviderService::list(state.inner(), app_type.clone())
        .map_err(|e| crate::tr!("provider.listFailed", e))?;

    let provider = providers
        .get(&providerId)
        .ok_or_else(|| crate::tr!("provider.notFoundById", providerId))?;

    // 从提供商配置中提取环境变量
    let config = &provider.settings_config;
    let env_vars = extract_env_vars_from_config(config, &app_type);

    // 根据平台启动终端，传入提供商ID用于生成唯一的配置文件名
    launch_terminal_with_env(env_vars, &providerId, launch_cwd.as_deref())
        .map_err(|e| crate::tr!("terminal.launchFailed", e))?;

    Ok(true)
}

/// 从提供商配置中提取环境变量
fn extract_env_vars_from_config(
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

fn resolve_launch_cwd(cwd: Option<String>) -> Result<Option<PathBuf>, String> {
    let Some(raw_path) = cwd.filter(|value| !value.trim().is_empty()) else {
        return Ok(None);
    };

    if raw_path.contains('\n') || raw_path.contains('\r') {
        return Err(crate::tr!("misc.dirPathHasNewline"));
    }

    let path = Path::new(&raw_path);
    if !path.exists() {
        return Err(crate::tr!("misc.dirNotFound", raw_path));
    }

    let resolved =
        std::fs::canonicalize(path).map_err(|e| crate::tr!("misc.resolveDirFailed", e))?;
    if !resolved.is_dir() {
        return Err(crate::tr!("misc.notAFolder", resolved = resolved.display()));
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

#[cfg(test)]
mod tests;

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        open_external,
        get_init_error,
        get_migration_result,
        get_skills_migration_result,
        run_health_check,
        get_health_report_text,
        fix_secret_file_permissions,
        check_for_updates,
        is_portable_mode,
        copy_text_to_clipboard,
        get_tool_versions,
        run_tool_lifecycle_action,
        probe_tool_installations,
        get_one_click_install_commands,
        open_provider_terminal,
        set_window_theme,
    ]
}
