#![allow(non_snake_case)]
use crate::error::AppError;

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

mod installations;
mod lifecycle;
mod remote_versions;
mod shell;
mod terminal;
mod tool_paths;
mod versions;
use installations::*;
use lifecycle::*;
use remote_versions::*;
use shell::*;
pub(crate) use terminal::launch_terminal_running;
use terminal::*;
use tool_paths::*;
use versions::*;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// 打开外部链接
#[tauri::command]
#[specta::specta]
pub async fn open_external(app: AppHandle, url: String) -> Result<bool, AppError> {
    let url = normalize_external_url(&url)?;

    app.opener()
        .open_url(&url, None::<String>)
        .map_err(|e| format!("打开链接失败: {e}"))?;

    Ok(true)
}

/// 校验并规范化要在系统浏览器中打开的链接。
///
/// 预设 / 远程数据中的链接会流入这里，只允许 http(s) 与 mailto，避免打开
/// `file://`、`smb://`、`javascript:` 等可能执行本地程序或泄露凭据的协议。
pub(crate) fn normalize_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("链接为空".to_string());
    }
    let candidate = if trimmed.contains("://") || trimmed.starts_with("mailto:") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&candidate).map_err(|e| format!("无效的链接: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => {
            if parsed.host_str().map(str::is_empty).unwrap_or(true) {
                return Err("无效的链接: 缺少主机名".to_string());
            }
            Ok(parsed.to_string())
        }
        "mailto" => Ok(parsed.to_string()),
        other => Err(format!("不允许打开该协议的链接: {other}")),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn copy_text_to_clipboard(text: String) -> Result<bool, AppError> {
    // Use spawn_blocking to avoid blocking the async runtime
    // Clipboard access can block on some platforms and may have thread/loop constraints
    tokio::task::spawn_blocking(move || {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("访问系统剪贴板失败: {e}"))?;
        clipboard
            .set_text(text)
            .map_err(|e| format!("写入系统剪贴板失败: {e}"))?;
        Ok(true)
    })
    .await
    .map_err(|e| format!("剪贴板任务执行失败: {e}"))?
}

/// 检查更新
#[tauri::command]
#[specta::specta]
pub async fn check_for_updates(handle: AppHandle) -> Result<bool, AppError> {
    handle
        .opener()
        .open_url(
            "https://github.com/farion1231/cc-switch/releases/latest",
            None::<String>,
        )
        .map_err(|e| format!("打开更新页面失败: {e}"))?;

    Ok(true)
}

/// 判断是否为便携版（绿色版）运行
#[tauri::command]
#[specta::specta]
pub async fn is_portable_mode() -> Result<bool, AppError> {
    let exe_path = std::env::current_exe().map_err(|e| format!("获取可执行路径失败: {e}"))?;
    if let Some(dir) = exe_path.parent() {
        Ok(dir.join("portable.ini").is_file())
    } else {
        Ok(false)
    }
}

/// 获取应用启动阶段的初始化错误（若有）。
/// 用于前端在早期主动拉取，避免事件订阅竞态导致的提示缺失。
#[tauri::command]
#[specta::specta]
pub async fn get_init_error() -> Result<Option<InitErrorPayload>, AppError> {
    Ok(crate::init_status::get_init_error())
}

/// 获取 JSON→SQLite 迁移结果（若有）。
/// 只返回一次 true，之后返回 false，用于前端显示一次性 Toast 通知。
#[tauri::command]
#[specta::specta]
pub async fn get_migration_result() -> Result<bool, AppError> {
    Ok(crate::init_status::take_migration_success())
}

/// 获取 Skills 自动导入（SSOT）迁移结果（若有）。
/// 只返回一次 Some({count})，之后返回 None，用于前端显示一次性 Toast 通知。
#[tauri::command]
#[specta::specta]
pub async fn get_skills_migration_result() -> Result<Option<SkillsMigrationPayload>, AppError> {
    Ok(crate::init_status::take_skills_migration_result())
}

/// 所有应用支持的功能（REF-10 `Capabilities`）
#[tauri::command]
#[specta::specta]
pub async fn get_app_capabilities(
) -> Result<Vec<crate::app_capabilities::AppCapabilityEntry>, AppError> {
    Ok(crate::app_capabilities::all_app_capabilities())
}

#[derive(serde::Serialize, specta::Type)]
pub struct ToolVersion {
    name: String,
    version: Option<String>,
    latest_version: Option<String>, // 新增字段：最新版本
    error: Option<String>,
    /// 已定位到可执行文件、但 `--version` 报错退出（装了却跑不起来，如 Node 版本不达标）。
    /// 供前端区分"未安装"与"已安装·无法运行"，无需匹配 error 文案反推语义。
    installed_but_broken: bool,
    /// 工具运行环境
    env_type: ToolEnvType,
    /// 当 env_type 为 "wsl" 时，返回该工具绑定的 WSL distro（用于按 distro 探测 shells）
    wsl_distro: Option<String>,
}

/// 工具运行环境（REF-02：枚举替代字符串，前端得到精确联合类型）
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
#[allow(dead_code)] // 每个平台只构造其中一部分变体
pub enum ToolEnvType {
    Windows,
    Wsl,
    Macos,
    Linux,
    Unknown,
}

const VALID_TOOLS: [&str; 7] = [
    "claude", "codex", "gemini", "grok", "opencode", "openclaw", "hermes",
];

#[derive(Debug, Clone, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WslShellPreferenceInput {
    #[serde(default)]
    pub wsl_shell: Option<String>,
    #[serde(default)]
    pub wsl_shell_flag: Option<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn get_tool_versions(
    tools: Option<Vec<String>>,
    wsl_shell_by_tool: Option<HashMap<String, WslShellPreferenceInput>>,
) -> Result<Vec<ToolVersion>, AppError> {
    let requested: Vec<&str> = if let Some(tools) = tools.as_ref() {
        let set: std::collections::HashSet<&str> = tools.iter().map(|s| s.as_str()).collect();
        VALID_TOOLS
            .iter()
            .copied()
            .filter(|t| set.contains(t))
            .collect()
    } else {
        VALID_TOOLS.to_vec()
    };
    // 各工具的探测（本地进程 + 远端版本查询）互不依赖：并发执行，
    // 总耗时从“所有工具之和”降为“最慢的一个”（PLAT-09）
    let futures = requested.into_iter().map(|tool| {
        let pref = wsl_shell_by_tool.as_ref().and_then(|m| m.get(tool));
        let tool_wsl_shell = pref.and_then(|p| p.wsl_shell.as_deref());
        let tool_wsl_shell_flag = pref.and_then(|p| p.wsl_shell_flag.as_deref());
        get_single_tool_version_impl(tool, tool_wsl_shell, tool_wsl_shell_flag)
    });
    let results = futures::future::join_all(futures).await;

    Ok(results)
}

#[tauri::command]
#[specta::specta]
pub async fn run_tool_lifecycle_action(
    app: AppHandle,
    tools: Vec<String>,
    action: String,
    wsl_shell_by_tool: Option<HashMap<String, WslShellPreferenceInput>>,
) -> Result<(), AppError> {
    let action = ToolLifecycleAction::from_str(&action)?;
    let requested = normalize_requested_tools(&tools);
    if requested.is_empty() {
        return Err(AppError::from("No supported tools selected".to_string()));
    }

    let label = match action {
        ToolLifecycleAction::Install => "tool_install",
        ToolLifecycleAction::Update => "tool_update",
    };

    // build 阶段含锚定探测（对每个工具跑 `--version` 定位命令行实际命中那处），
    // 与执行一并放进 blocking 线程，避免阻塞 async runtime。
    // 实时输出与取消（PLAT-10）：逐行推送 `tool-lifecycle-log`，取消命令置位后杀进程
    lifecycle::reset_cancel();
    let emitter = app.clone();
    let tool_label = requested.join(",");
    lifecycle::set_line_sink(Some(std::sync::Arc::new(move |line: &str, is_stderr| {
        use tauri::Emitter;
        let _ = emitter.emit(
            "tool-lifecycle-log",
            serde_json::json!({ "tools": tool_label, "line": line, "stderr": is_stderr }),
        );
    })));
    let result = tokio::task::spawn_blocking(move || {
        let command_line =
            build_tool_lifecycle_command(&requested, action, wsl_shell_by_tool.as_ref())?;
        run_tool_lifecycle_silently(&command_line, label)
    })
    .await
    .map_err(|e| format!("tool lifecycle task join error: {e}"));
    lifecycle::set_line_sink(None);
    (result?).map_err(AppError::from)
}

/// 取消正在进行的工具安装 / 升级（PLAT-10）
#[tauri::command]
#[specta::specta]
pub async fn cancel_tool_lifecycle_action() -> Result<(), AppError> {
    lifecycle::request_cancel();
    Ok(())
}

/// 一次"探测工具安装分布"的结果：枚举到的所有安装 + 各项衍生判定。同时服务两条
/// 路径——诊断展示（`is_conflict`）与升级确认（`needs_confirmation`/`command`/`anchored`）。
/// 字段保持 snake_case（与 `ToolInstallation` 一致），前端按同名读取。
#[derive(Debug, serde::Serialize, specta::Type)]
pub struct ToolInstallationReport {
    tool: String,
    /// 该工具枚举到的所有安装。
    installs: Vec<ToolInstallation>,
    /// 严阈值：≥2 且(版本分歧或运行态混合)。诊断按钮/自动补诊据此展示冲突。
    is_conflict: bool,
    /// 宽阈值：≥2 处。升级确认据此弹窗（升级只动一处，任何多处都该让用户知情）。
    needs_confirmation: bool,
    /// 锚定后将执行的升级命令（仅展示；真正执行时后端会重新生成，不信任前端回传）。
    command: String,
    /// 是否成功锚定到某处具体安装。false = 退到裸 fallback 命令（无法确定命令行实际
    /// 命中哪处，或该处无同级 npm）；前端据此给出"默认入口无法确定"的诚实文案。
    anchored: bool,
}

/// 探测各工具的安装分布：枚举所有安装、标记冲突、生成锚定升级命令。只读、无副作用。
/// 诊断按钮、升级前确认、升级后补诊共用此命令，各取所需字段——避免对同一份枚举结果
/// 散落多套下游判定。
#[tauri::command]
#[specta::specta]
pub async fn probe_tool_installations(
    tools: Vec<String>,
) -> Result<Vec<ToolInstallationReport>, AppError> {
    let requested = normalize_requested_tools(&tools);
    if requested.is_empty() {
        return Err(AppError::from("No supported tools selected".to_string()));
    }
    (tokio::task::spawn_blocking(move || {
        requested
            .into_iter()
            .map(|tool| {
                let installs = enumerate_tool_installations(tool);
                let (command, needs_confirmation, anchored) = plan_command_for(tool, &installs);
                let is_conflict = is_conflicting(&installs);
                ToolInstallationReport {
                    tool: tool.to_string(),
                    installs,
                    is_conflict,
                    needs_confirmation,
                    command,
                    anchored,
                }
            })
            .collect()
    })
    .await
    .map_err(|e| format!("probe task join error: {e}")))
    .map_err(AppError::from)
}

/// 打开指定提供商的终端
///
/// 根据提供商配置的环境变量启动一个带有该提供商特定设置的终端
/// 无需检查是否为当前激活的提供商，任何提供商都可以打开终端
#[allow(non_snake_case)]
#[tauri::command]
#[specta::specta]
pub async fn open_provider_terminal(
    state: State<'_, crate::store::AppState>,
    app: String,
    #[allow(non_snake_case)] providerId: String,
    cwd: Option<String>,
) -> Result<bool, AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    let launch_cwd = resolve_launch_cwd(cwd)?;

    // 获取提供商配置
    let providers = ProviderService::list(state.inner(), app_type.clone())
        .map_err(|e| format!("获取提供商列表失败: {e}"))?;

    let provider = providers
        .get(&providerId)
        .ok_or_else(|| format!("提供商 {providerId} 不存在"))?;

    // 从提供商配置中提取环境变量
    let config = &provider.settings_config;
    let env_vars = extract_env_vars_from_config(config, &app_type);

    // 根据平台启动终端，传入提供商ID用于生成唯一的配置文件名
    launch_terminal_with_env(env_vars, &providerId, launch_cwd.as_deref())
        .map_err(|e| format!("启动终端失败: {e}"))?;

    Ok(true)
}

/// 设置窗口主题（Windows/macOS 标题栏颜色）
/// theme: "dark" | "light" | "system"
#[tauri::command]
#[specta::specta]
pub async fn set_window_theme(window: tauri::Window, theme: String) -> Result<(), AppError> {
    use tauri::Theme;

    let tauri_theme = match theme.as_str() {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None, // system default
    };

    (window.set_theme(tauri_theme).map_err(|e| e.to_string())).map_err(AppError::from)
}

#[cfg(test)]
mod tests;

/// 上次运行是否崩溃：返回崩溃摘要并清除标记，每次崩溃只提示一次（PLAT-07）
#[tauri::command]
#[specta::specta]
pub async fn take_last_crash() -> Result<Option<String>, AppError> {
    // 摘要可能含 panic 消息中的密钥：脱敏后再交给前端（PLAT-F4）
    Ok(crate::panic_hook::take_last_crash().map(|s| crate::services::doctor::redact_text(&s)))
}

#[cfg(all(test, unix))]
mod lifecycle_timeout_tests {
    use super::output_with_timeout;
    use std::process::Command;
    use std::time::{Duration, Instant};

    #[test]
    #[serial_test::serial]
    fn collects_output_of_fast_commands() {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg("echo out; echo err 1>&2");
        let out = output_with_timeout(cmd, Duration::from_secs(10)).unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "out");
        assert_eq!(String::from_utf8_lossy(&out.stderr).trim(), "err");
    }

    #[test]
    #[serial_test::serial]
    fn kills_hung_commands_at_the_timeout() {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg("sleep 30");
        let started = Instant::now();
        let err = output_with_timeout(cmd, Duration::from_millis(400)).unwrap_err();
        assert!(err.contains("超时"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
