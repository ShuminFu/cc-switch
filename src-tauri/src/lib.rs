pub mod adapters;
mod app_config;
mod app_registry;
mod app_store;
mod auto_launch;
mod claude_desktop_config;
mod claude_mcp;
mod claude_plugin;
pub mod cli;
mod codex_config;
mod codex_history_migration;
mod codex_state_db;
mod commands;
mod config;
#[cfg(test)]
mod config_props;
mod database;
mod deeplink;
mod error;
mod events;
mod features;
mod gemini_config;
mod gemini_mcp;
mod grok_config;
pub mod hermes_config;
mod init_status;
mod lightweight;
#[cfg(target_os = "linux")]
mod linux_fix;
mod main_window;
mod mcp;
mod migrations;
mod model_capabilities;
mod openclaw_config;
mod opencode_config;
mod panic_hook;
mod pi_config;
mod prompt;
mod prompt_files;
mod provider;
mod proxy;
mod release_channel;
mod secrets;
mod services;
mod session_manager;
mod settings;
mod store;
#[cfg(test)]
mod test_support;

mod tray;
mod url_host;
mod usage_events;
mod usage_script;

pub use app_config::{AppType, InstalledSkill, McpApps, McpServer, MultiAppConfig, SkillApps};
pub use codex_config::{
    extract_codex_experimental_bearer_token, get_codex_auth_path, get_codex_config_path,
    read_codex_live_settings, write_codex_live_atomic,
};
pub use commands::open_provider_terminal;
pub use commands::*;
pub use config::{get_claude_mcp_path, get_claude_settings_path, read_json_file};
pub use database::{Database, Profile};
pub use deeplink::{import_provider_from_deeplink, parse_deeplink_url, DeepLinkImportRequest};
pub use error::AppError;
pub use grok_config::get_grok_config_path;
pub use mcp::{
    import_from_claude, import_from_codex, import_from_gemini, import_from_grokbuild,
    remove_server_from_claude, remove_server_from_codex, remove_server_from_gemini,
    remove_server_from_grokbuild, sync_enabled_to_claude, sync_enabled_to_codex,
    sync_enabled_to_gemini, sync_single_server_to_claude, sync_single_server_to_codex,
    sync_single_server_to_gemini, sync_single_server_to_grokbuild,
};
pub use prompt::Prompt;
pub use provider::{Provider, ProviderMeta};
pub use services::{
    profile::{ProfilePayload, ProfileScope, ProfileService},
    project_binding,
    provider::reapply_current_codex_official_live,
    skill::{migrate_skills_to_ssot, ImportSkillSelection},
    ConfigService, EndpointLatency, McpService, PromptService, ProviderService, ProxyService,
    SkillService, SpeedtestService,
};
pub use settings::{update_settings, AppSettings};
pub use store::AppState;
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fmt, sync::Arc};
#[cfg(target_os = "macos")]
use tauri::image::Image;
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::RunEvent;
use tauri::{Emitter, Manager};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};

#[cfg(target_os = "windows")]
fn set_windows_app_user_model_id(app: &tauri::AppHandle) {
    let app_id = app.config().identifier.clone();
    let wide_app_id: Vec<u16> = app_id.encode_utf16().chain(std::iter::once(0)).collect();

    let result = unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide_app_id.as_ptr())
    };

    if result < 0 {
        log::warn!("设置 Windows AppUserModelID 失败: 0x{result:08X}");
    } else {
        log::debug!("Windows AppUserModelID 已设置为 {app_id}");
    }
}

pub(crate) struct RedactedUrl<'a> {
    url: &'a str,
    known_secrets: &'a [String],
}

impl fmt::Display for RedactedUrl<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&redact_url_for_log_with_secrets(
            self.url,
            self.known_secrets,
        ))
    }
}

/// 为日志提供惰性 URL 脱敏包装；只有日志实际输出时才解析和重建 URL。
pub(crate) fn url_for_log(url: &str) -> RedactedUrl<'_> {
    RedactedUrl {
        url,
        known_secrets: &[],
    }
}

/// 为持有确切认证材料的调用方提供优先精确匹配、再启发式兜底的 URL 脱敏。
pub(crate) fn url_for_log_with_secrets<'a>(
    url: &'a str,
    known_secrets: &'a [String],
) -> RedactedUrl<'a> {
    RedactedUrl { url, known_secrets }
}

/// 已知密钥参与子串脱敏的最短长度：过短的值(如 "api")当作子串会误伤无关文本，
/// 所以只对足够长、几乎不可能是普通词的值做替换。
const MIN_KNOWN_SECRET_LEN: usize = 8;

/// 唯一的密钥脱敏原语：把字符串里出现的、我们确切握有的密钥值替换为 [REDACTED]。
/// 不做任何“看起来像密钥”的形状猜测——只隐藏已知值，天然收敛、不误伤正常路径。
pub(crate) fn redact_known_secrets(text: &str, known_secrets: &[String]) -> String {
    redact_known_secrets_with_min_length(text, known_secrets, MIN_KNOWN_SECRET_LEN)
}

/// Exact-value redaction for user-visible error text. Unlike URL logging, a
/// short known credential must still be hidden because the result reaches the
/// UI rather than a diagnostic-only path.
pub(crate) fn redact_known_secrets_strict(text: &str, known_secrets: &[String]) -> String {
    redact_known_secrets_with_min_length(text, known_secrets, 1)
}

fn redact_known_secrets_with_min_length(
    text: &str,
    known_secrets: &[String],
    minimum_chars: usize,
) -> String {
    let mut output = text.to_string();
    for secret in known_secrets {
        if secret.chars().count() >= minimum_chars {
            output = output.replace(secret.as_str(), "[REDACTED]");
        }
    }
    output
}

/// 无 scheme 的裸 authority 形态(如 `user:pass@host/path`)剥掉 userinfo：
/// 仅当 `@` 出现在第一个 `/` 之前时才视为凭据。
fn strip_bare_userinfo(input: &str) -> &str {
    let authority_end = input.find('/').unwrap_or(input.len());
    match input[..authority_end].rfind('@') {
        Some(at) => &input[at + 1..],
        None => input,
    }
}

pub(crate) fn redact_url_for_log(url_str: &str) -> String {
    redact_url_for_log_with_secrets(url_str, &[])
}

/// 为日志脱敏 URL：剥掉 userinfo(user:pass@) 与整个 query/fragment，保留
/// scheme/host/port/path 供诊断(如 base_url 配错路径导致 404)，最后再抹掉已知密钥值。
pub(crate) fn redact_url_for_log_with_secrets(url_str: &str, known_secrets: &[String]) -> String {
    let scheme_relative = url_str.starts_with("//");
    let parsed = if scheme_relative {
        url::Url::parse(&format!("https:{url_str}"))
    } else {
        url::Url::parse(url_str)
    };

    let sanitized = match parsed {
        Ok(mut url) if url.has_host() => {
            let _ = url.set_username("");
            let _ = url.set_password(None);
            url.set_query(None);
            url.set_fragment(None);
            let rendered = url.as_str();
            if scheme_relative {
                rendered
                    .strip_prefix("https:")
                    .unwrap_or(rendered)
                    .to_string()
            } else {
                rendered.to_string()
            }
        }
        _ => {
            // 解析失败(相对路径、含裸 userinfo 的非法 URL 等)：丢掉 query/fragment，
            // 尽力剥掉 userinfo，其余原样保留。
            let without_tail = url_str.split(['?', '#']).next().unwrap_or(url_str);
            strip_bare_userinfo(without_tail).to_string()
        }
    };

    redact_known_secrets(&sanitized, known_secrets)
}

/// 只保留 `scheme://host:port`，丢掉 path/query/userinfo。用于我们手里没有任何
/// 已知密钥可脱敏 path 的场景——凭据可能整个内嵌在 base_url 的 path 里，此时
/// 记录 path 无法保证不泄漏，只能退回到 origin。
pub(crate) fn redact_url_origin_for_log(url_str: &str) -> String {
    let scheme_relative = url_str.starts_with("//");
    let parsed = if scheme_relative {
        url::Url::parse(&format!("https:{url_str}"))
    } else {
        url::Url::parse(url_str)
    };

    match parsed {
        Ok(url) if url.has_host() => {
            let authority = &url[url::Position::BeforeHost..url::Position::AfterPort];
            if scheme_relative {
                format!("//{authority}")
            } else {
                format!("{}://{authority}", url.scheme())
            }
        }
        _ => "[invalid target]".to_string(),
    }
}

fn runtime_log_level_allows(level: log::Level, max_level: log::LevelFilter) -> bool {
    max_level.to_level().is_some_and(|maximum| level <= maximum)
}

/// 统一处理 ccswitch:// 深链接 URL
///
/// - 解析 URL
/// - 向前端发射 `deeplink-import` / `deeplink-error` 事件
/// - 可选：在成功时聚焦主窗口
fn handle_deeplink_url(
    app: &tauri::AppHandle,
    url_str: &str,
    focus_main_window: bool,
    source: &str,
) -> bool {
    if !url_str.starts_with("ccswitch://") {
        return false;
    }

    log::info!(
        "✓ Deep link URL detected from {source}: {}",
        url_for_log(url_str)
    );

    if crate::commands::deeplink_is_duplicate(url_str) {
        log::info!("⊘ Ignoring duplicate delivery of the same deep link from {source}");
        return true;
    }

    // Navigation / action links (open, switch, profile/apply), PRODUCT-20.
    if let Some(parsed) = features::deeplink_nav::parse_action(url_str) {
        match parsed {
            Ok(action) => {
                features::deeplink_nav::stash(app, action);
                if focus_main_window {
                    // CMD-45: restores the taskbar button (Windows) and Dock
                    // icon (macOS) too, and nudges the window on Linux.
                    let _ = main_window::show_main_window(app);
                }
            }
            Err(e) => emit_or_buffer_deeplink(
                app,
                crate::commands::PendingDeepLink::Error {
                    url: redact_url_for_log(url_str),
                    error: e.to_string(),
                },
            ),
        }
        return true;
    }

    match crate::deeplink::parse_deeplink_url(url_str) {
        Ok(request) => {
            log::info!(
                "✓ Successfully parsed deep link: resource={}, app={:?}, name={:?}",
                request.resource,
                request.app,
                request.name
            );

            emit_or_buffer_deeplink(
                app,
                crate::commands::PendingDeepLink::Import {
                    request: Box::new(request),
                },
            );

            if focus_main_window && main_window::show_main_window(app) {
                log::info!("✓ Window shown and focused");
            }
        }
        Err(e) => {
            log::error!("✗ Failed to parse deep link URL: {e}");

            emit_or_buffer_deeplink(
                app,
                crate::commands::PendingDeepLink::Error {
                    url: redact_url_for_log(url_str),
                    error: e.to_string(),
                },
            );
        }
    }

    true
}

/// 前端已就绪时立即发射深链接事件；否则缓存，待前端调用 `deeplink_frontend_ready` 时取走
fn emit_or_buffer_deeplink(app: &tauri::AppHandle, item: crate::commands::PendingDeepLink) {
    use crate::commands::PendingDeepLink;

    match crate::commands::deeplink_deliver(item) {
        Some(PendingDeepLink::Import { request }) => {
            if let Err(e) = app.emit(crate::events::DEEPLINK_IMPORT, &request) {
                log::error!("✗ Failed to emit deeplink-import event: {e}");
            } else {
                log::info!("✓ Emitted deeplink-import event to frontend");
            }
        }
        Some(PendingDeepLink::Error { url, error }) => {
            if let Err(emit_err) = app.emit(
                crate::events::DEEPLINK_ERROR,
                serde_json::json!({ "url": url, "error": error }),
            ) {
                log::error!("✗ Failed to emit deeplink-error event: {emit_err}");
            }
        }
        None => log::info!("⏸ Frontend not ready, deep link buffered until it is listening"),
    }
}

/// 更新托盘菜单的Tauri命令
///
/// 前端在每次 mutation 后都会调用它，经常与后端自己的刷新成串到达；
/// 这里只登记一次去抖重建（菜单内容未变化时不会替换菜单），不在命令线程上
/// 同步读库和构建菜单。返回值表示托盘是否存在（重建请求已登记）。
#[tauri::command]
async fn update_tray_menu(app: tauri::AppHandle) -> Result<bool, String> {
    if app.tray_by_id(tray::TRAY_ID).is_none() {
        return Ok(false);
    }
    tray::request_tray_rebuild(&app, false);
    Ok(true)
}

#[cfg(target_os = "macos")]
fn macos_tray_icon() -> Option<Image<'static>> {
    const ICON_BYTES: &[u8] = include_bytes!("../icons/tray/macos/statusbar_template_3x.png");

    match Image::from_bytes(ICON_BYTES) {
        Ok(icon) => Some(icon),
        Err(err) => {
            log::warn!("Failed to load macOS tray icon: {err}");
            None
        }
    }
}

/// What [`register_logger_with_fallback`] managed to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoggerOutcome {
    FileAndStdout,
    StdoutOnly,
    NoLogger,
}

/// Registers the logger with its log-file target; when that fails, retries
/// with stdout only, and when that fails too, carries on without a logger.
/// `register(with_file)` performs one registration attempt.
fn register_logger_with_fallback<E: std::fmt::Display>(
    mut register: impl FnMut(bool) -> Result<(), E>,
) -> LoggerOutcome {
    match register(true) {
        Ok(()) => return LoggerOutcome::FileAndStdout,
        Err(err) => eprintln!("[Log] failed to start the file logger: {err}"),
    }
    match register(false) {
        Ok(()) => LoggerOutcome::StdoutOnly,
        Err(err) => {
            eprintln!("[Log] failed to start the stdout logger: {err}");
            LoggerOutcome::NoLogger
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 启动计时起点：所有 `startup.phase=` 日志的 since_start_ms 以此为基准
    init_status::mark_startup_begin();

    // 设置 panic hook，在应用崩溃时记录日志到 <app_config_dir>/crash.log（默认 ~/.cc-switch/crash.log）
    panic_hook::setup_panic_hook();

    let mut builder = tauri::Builder::default();

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            log::info!("=== Single Instance Callback Triggered ===");
            log::debug!("Args count: {}", args.len());
            for (i, arg) in args.iter().enumerate() {
                log::debug!("  arg[{i}]: {}", url_for_log(arg));
            }

            // 恢复窗口（含轻量模式重建、任务栏按钮 / Dock 图标恢复，CMD-45）
            main_window::show_or_recreate_main_window(app);

            // Check for deep link URL in args (mainly for Windows/Linux command line)
            let mut found_deeplink = false;
            for arg in &args {
                if handle_deeplink_url(app, arg, false, "single_instance args") {
                    found_deeplink = true;
                    break;
                }
            }

            if !found_deeplink {
                log::info!("ℹ No deep link URL found in args (this is expected on macOS when launched via system)");
            }
        }));
    }

    #[cfg(target_os = "windows")]
    {
        let startup_page_handled = AtomicBool::new(false);
        builder = builder.on_page_load(move |webview, payload| {
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Finished
                && payload.url().scheme() != "about"
                && !startup_page_handled.swap(true, Ordering::Relaxed)
                && !crate::settings::get_settings().silent_startup
            {
                let _ = webview.window().show();
                log::info!("主页面加载完成，主窗口已显示");
            }
        });
    }

    let builder = builder
        // 注册 deep-link 插件（处理 macOS AppleEvent 和其他平台的深链接）
        .plugin(tauri_plugin_deep_link::init())
        // 拦截窗口关闭：根据设置决定是否最小化到托盘
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // 数据库版本过新的恢复模式下没有托盘可唤回，关闭即退出，避免应用隐身后台
                let in_db_recovery = crate::init_status::get_init_error()
                    .map(|p| p.kind.as_deref() == Some("db_version_too_new"))
                    .unwrap_or(false);
                if in_db_recovery {
                    api.prevent_close();
                    window.app_handle().exit(0);
                    return;
                }

                let action = main_window::close_action(&crate::settings::get_settings());
                api.prevent_close();
                match action {
                    main_window::CloseAction::HideToTray => {
                        main_window::hide_main_window_to_tray(window);
                    }
                    main_window::CloseAction::Exit => window.app_handle().exit(0),
                }
            }
        })
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(crate::services::notifications::plugin())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(window_state_flags())
                .build(),
        )
        .setup(|app| {
            let setup_phase = init_status::StartupPhase::start("setup_core");
            let _ = rustls::crypto::ring::default_provider().install_default();

            // 预先刷新 Store 覆盖配置，确保后续路径读取正确（日志/数据库等）
            app_store::refresh_app_config_dir_override(app.handle());
            panic_hook::init_app_config_dir(crate::config::get_app_config_dir());

            // 初始化日志（输出到 <app_config_dir>/logs/cc-switch.log）
            {
                use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

                let log_dir = panic_hook::get_log_dir();

                // 确保日志目录存在
                if let Err(e) = std::fs::create_dir_all(&log_dir) {
                    eprintln!("创建日志目录失败: {e}");
                }

                // 日志可能包含敏感上下文：限制目录为 0700、日志文件为 0600（仅 Unix）。
                // 日志跨重启保留（上游 v3.20 起不再在启动时删除），这里只收紧权限。
                #[cfg(unix)]
                {
                    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
                    let log_file_path = log_dir.join("cc-switch.log");
                    let _ = std::fs::set_permissions(
                        &log_dir,
                        std::fs::Permissions::from_mode(0o700),
                    );
                    let _ = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .mode(0o600)
                        .open(&log_file_path);
                    let _ = std::fs::set_permissions(
                        &log_file_path,
                        std::fs::Permissions::from_mode(0o600),
                    );
                }

                let build_logger = |with_file: bool| {
                    let mut targets = vec![Target::new(TargetKind::Stdout)];
                    if with_file {
                        targets.push(Target::new(TargetKind::Folder {
                            path: log_dir.clone(),
                            file_name: Some("cc-switch".into()),
                        }));
                    }
                    tauri_plugin_log::Builder::default()
                        // 底层保留 Trace 能力，便于加载用户配置后动态调高级别。
                        // 插件注册后会立即把全局级别收紧到 Info，避免启动阶段全量 Trace。
                        .level(log::LevelFilter::Trace)
                        // plugin-log 的前端 command 会直达 logger，绕过 log 宏的全局
                        // max_level；在分发层补一次过滤，确保动态总开关同样约束前端日志。
                        .filter(|metadata| {
                            runtime_log_level_allows(metadata.level(), log::max_level())
                        })
                        // 第三方库的 trace/debug 噪音（TLS 握手、HTTP 帧、SQL）
                        // 始终压到 Warn（PERF-42）。
                        .level_for("hyper", log::LevelFilter::Warn)
                        .level_for("hyper_util", log::LevelFilter::Warn)
                        .level_for("h2", log::LevelFilter::Warn)
                        .level_for("rustls", log::LevelFilter::Warn)
                        .level_for("reqwest", log::LevelFilter::Warn)
                        .level_for("tao", log::LevelFilter::Warn)
                        .level_for("wry", log::LevelFilter::Warn)
                        .level_for("tungstenite", log::LevelFilter::Warn)
                        .level_for("tokio_tungstenite", log::LevelFilter::Warn)
                        .level_for("mio", log::LevelFilter::Warn)
                        .level_for("tracing", log::LevelFilter::Warn)
                        .targets(targets)
                        // KeepSome(4) 保留 4 个轮转归档，加上当前文件最多约 100 MiB。
                        // 轮转仅按大小触发；跨重启继续追加，不再丢失上一次运行的日志。
                        .rotation_strategy(RotationStrategy::KeepSome(4))
                        .max_file_size(20 * 1024 * 1024)
                        .timezone_strategy(TimezoneStrategy::UseLocal)
                        .build()
                };
                // A logger that cannot start (e.g. an unwritable log folder)
                // must not abort setup: fall back to stdout, then to no
                // logger at all (CCS-011).
                let outcome = register_logger_with_fallback(|with_file| {
                    app.handle().plugin(build_logger(with_file))
                });
                if outcome != LoggerOutcome::FileAndStdout {
                    eprintln!("[Log] logger started without the log file: {outcome:?}");
                }

                // 用户配置存在数据库中，数据库尚未打开时使用保守的 Info 级别。
                log::set_max_level(log::LevelFilter::Info);
                log::info!("=== CC Switch v{} started ===", env!("CARGO_PKG_VERSION"));
            }

            // 首次读取覆盖路径时 logger 尚未可用；此处重放一次，
            // 让 Store 损坏或路径无效等启动警告能够真正落盘。
            let _ = app_store::refresh_app_config_dir_override(app.handle());

            #[cfg(target_os = "windows")]
            set_windows_app_user_model_id(app.handle());

            // 注册 Updater 插件（桌面端）；放在 logger 之后，确保失败可诊断。
            #[cfg(desktop)]
            {
                if let Err(e) = app
                    .handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())
                {
                    // 若配置不完整（如缺少 pubkey），跳过 Updater 而不中断应用
                    log::warn!("初始化 Updater 插件失败，已跳过：{e}");
                }
            }

            // 注入 AppHandle 给 usage_events，让无 AppHandle 持有的写日志路径
            // 也能向前端推送 `usage-log-recorded`。
            // 放在日志系统初始化之后，确保 init 的日志能正常输出。
            usage_events::init(app.handle().clone());
            setup_phase.finish();

            // 初始化数据库（含 JSON 迁移校验、版本预检、schema 迁移）——
            // 前端的首批命令依赖 AppState，必须在显示窗口之前完成。
            let db_phase = init_status::StartupPhase::start("db_init");
            let app_config_dir = crate::config::get_app_config_dir();
            let db_path = app_config_dir.join("cc-switch.db");
            let json_path = app_config_dir.join("config.json");

            // 检查是否需要从 config.json 迁移到 SQLite
            let has_json = json_path.exists();
            let has_db = db_path.exists();

            // 如果需要迁移，先验证 config.json 是否可以加载（在创建数据库之前）
            // 这样如果加载失败用户选择退出，数据库文件还没被创建，下次可以正常重试
            let migration_config = if !has_db && has_json {
                log::info!("检测到旧版配置文件，验证配置文件...");

                // 循环：支持用户重试加载配置文件
                loop {
                    match crate::app_config::MultiAppConfig::load() {
                        Ok(config) => {
                            log::info!("✓ 配置文件加载成功");
                            break Some(config);
                        }
                        Err(e) => {
                            log::error!("加载旧配置文件失败: {e}");
                            // 弹出系统对话框让用户选择
                            if !show_migration_error_dialog(app.handle(), &e.to_string()) {
                                // 用户选择退出（此时数据库还没创建，下次启动可以重试）
                                log::info!("用户选择退出程序");
                                std::process::exit(1);
                            }
                            // 用户选择重试，继续循环
                            log::info!("用户选择重试加载配置文件");
                        }
                    }
                }
            } else {
                None
            };

            // 现在创建数据库（包含 Schema 迁移）
            //
            // 说明：从 v3.8.* 升级的用户通常会走到这里的 SQLite schema 迁移，
            // 若迁移失败（数据库损坏/权限不足/user_version 过新等），需要给用户明确提示，
            // 否则表现可能只是“应用打不开/闪退”。
            //
            // 预检：数据库版本过新时，必须先于任何 schema 写操作（create_tables 内含
            // DROP/ALTER 等 DDL）进入恢复界面，避免旧应用对读不懂的更新版 DB 落写。
            match crate::database::Database::stored_user_version_exceeds_supported(&db_path) {
                Ok(Some(version)) => {
                    log::warn!("数据库版本过新（v{version}），引导用户在应用内升级应用");
                    crate::init_status::set_init_error(crate::init_status::InitErrorPayload {
                        path: db_path.display().to_string(),
                        error: format!(
                            "数据库版本过新（{version}），当前应用仅支持 {}，请升级应用后再尝试。",
                            crate::database::SCHEMA_VERSION
                        ),
                        kind: Some("db_version_too_new".to_string()),
                        db_version: Some(version),
                        supported_version: Some(crate::database::SCHEMA_VERSION),
                    });
                    // 主窗口默认 visible:false，恢复界面必须强制显示
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                    return Ok(());
                }
                Ok(None) => {}
                Err(e) => {
                    log::warn!("预检数据库版本失败，继续正常初始化流程: {e}");
                }
            }

            let db = loop {
                match crate::database::Database::init() {
                    Ok(db) => break Arc::new(db),
                    Err(e) => {
                        log::error!("Failed to init database: {e}");

                        if !show_database_init_error_dialog(app.handle(), &db_path, &e.to_string())
                        {
                            log::info!("用户选择退出程序");
                            std::process::exit(1);
                        }

                        log::info!("用户选择重试初始化数据库");
                    }
                }
            };

            // 数据库可用后立即应用持久化日志级别，避免后续服务初始化
            // 继续使用启动阶段的 Info 回退。损坏配置显式 fail-closed 到 Info。
            match db.get_log_config() {
                Ok(log_config) => {
                    log::set_max_level(log_config.to_level_filter());
                    log::info!(
                        "已加载日志配置: enabled={}, level={}",
                        log_config.enabled,
                        log_config.level
                    );
                }
                Err(e) => {
                    log::set_max_level(log::LevelFilter::Info);
                    log::warn!("读取日志配置失败，已回退到 info: {e}");
                }
            }

            // 如果有预加载的配置，执行迁移
            let db = match migration_config {
                Some(config) => {
                    log::info!("开始执行数据迁移...");
                    loop {
                        match db.migrate_from_json(&config) {
                            Ok(_) => {
                                log::info!("✓ 配置迁移成功");
                                // 标记迁移成功，供前端显示 Toast
                                crate::init_status::set_migration_success();
                                // 归档旧配置文件（重命名而非删除，便于用户恢复）
                                let archive_path = json_path.with_extension("json.migrated");
                                if let Err(e) = std::fs::rename(&json_path, &archive_path) {
                                    log::warn!("归档旧配置文件失败: {e}");
                                } else {
                                    log::info!("✓ 旧配置已归档为 config.json.migrated");
                                }
                                break db;
                            }
                            Err(e) => {
                                // 迁移是单个事务：失败时数据库为空但已存在。若继续启动，
                                // 以后每次启动都会因数据库已存在而跳过迁移，用户数据看似
                                // 丢失。改为提示重试/退出；退出时删除这次新建的空数据库，
                                // 下次启动重新迁移，config.json 原样保留（CMD-42）。
                                log::error!("配置迁移失败: {e}");
                                if show_migration_error_dialog(app.handle(), &e.to_string()) {
                                    log::info!("用户选择重试配置迁移");
                                    continue;
                                }
                                log::info!("用户选择退出程序，删除未完成迁移的空数据库");
                                drop(db);
                                discard_unmigrated_database(&db_path);
                                std::process::exit(1);
                            }
                        }
                    }
                }
                None => db,
            };

            let app_state = AppState::new(db);

            // 设置 AppHandle 用于代理故障转移时的 UI 更新
            app_state.proxy_service.set_app_handle(app.handle().clone());
            db_phase.finish();

            // 1. Skills 默认仓库 + SSOT 迁移：保留在关键路径上——前端挂载时只查询一次
            //    `get_skills_migration_result`，放到后台会错过迁移结果提示。
            {
                let phase = init_status::StartupPhase::start("skills_migration");
                run_skills_startup_migration(&app_state);
                phase.finish();
            }


            // 启动阶段不再无条件保存,避免意外覆盖用户配置。

            // 注册 deep-link URL 处理器（使用正确的 DeepLinkExt API）
            let deeplink_phase = init_status::StartupPhase::start("deep_link");
            log::info!("=== Registering deep-link URL handler ===");

            // Linux 和 Windows 调试模式需要显式注册
            #[cfg(any(target_os = "linux", all(debug_assertions, windows)))]
            {
                #[cfg(target_os = "linux")]
                {
                    // Use Tauri's path API to get correct path (includes app identifier)
                    // tauri-plugin-deep-link writes to: ~/.local/share/com.ccswitch.desktop/applications/cc-switch-handler.desktop
                    // Only register if .desktop file doesn't exist to avoid overwriting user customizations
                    let should_register = app
                        .path()
                        .data_dir()
                        .map(|d| !d.join("applications/cc-switch-handler.desktop").exists())
                        .unwrap_or(true);

                    if should_register {
                        if let Err(e) = app.deep_link().register_all() {
                            log::error!("✗ Failed to register deep link schemes: {}", e);
                        } else {
                            log::info!("✓ Deep link schemes registered (Linux)");
                        }
                    } else {
                        log::info!("⊘ Deep link handler already exists, skipping registration");
                    }
                }

                #[cfg(all(debug_assertions, windows))]
                {
                    if let Err(e) = app.deep_link().register_all() {
                        log::error!("✗ Failed to register deep link schemes: {}", e);
                    } else {
                        log::info!("✓ Deep link schemes registered (Windows debug)");
                    }
                }
            }

            // 注册 URL 处理回调（所有平台通用）
            app.deep_link().on_open_url({
                let app_handle = app.handle().clone();
                move |event| {
                    log::info!("=== Deep Link Event Received (on_open_url) ===");
                    let urls = event.urls();
                    log::info!("Received {} URL(s)", urls.len());

                    if crate::lightweight::is_lightweight_mode() {
                        main_window::show_or_recreate_main_window(&app_handle);
                    }

                    for (i, url) in urls.iter().enumerate() {
                        let url_str = url.as_str();
                        log::debug!("  URL[{i}]: {}", url_for_log(url_str));

                        if handle_deeplink_url(&app_handle, url_str, true, "on_open_url") {
                            break; // Process only first ccswitch:// URL
                        }
                    }
                }
            });
            log::info!("✓ Deep-link URL handler registered");

            // 冷启动：插件在自身 setup 中已处理启动参数（Windows/Linux）或更早的
            // RunEvent::Opened（macOS），但当时上面的监听尚未注册，需主动补取一次
            match app.deep_link().get_current() {
                Ok(Some(urls)) => {
                    for url in &urls {
                        if handle_deeplink_url(app.handle(), url.as_str(), true, "get_current") {
                            break;
                        }
                    }
                }
                Ok(None) => {}
                Err(e) => log::warn!("读取启动深链接失败: {e}"),
            }
            deeplink_phase.finish();

            // 将同一个实例注入到全局状态，避免重复创建导致的不一致
            let state_phase = init_status::StartupPhase::start("app_state");
            app.manage(app_state);

            // 初始化 SkillService
            let skill_service = SkillService::new();
            app.manage(commands::skill::SkillServiceState(Arc::new(skill_service)));

            // 初始化 CopilotAuthManager
            {
                use crate::proxy::providers::copilot_auth::CopilotAuthManager;
                use commands::CopilotAuthState;
                use tokio::sync::RwLock;

                let app_config_dir = crate::config::get_app_config_dir();
                let copilot_auth_manager = CopilotAuthManager::new(app_config_dir);
                app.manage(CopilotAuthState(Arc::new(RwLock::new(copilot_auth_manager))));
                log::info!("✓ CopilotAuthManager initialized");
            }

            // 初始化 CodexOAuthManager (ChatGPT Plus/Pro 反代)
            {
                use commands::CodexOAuthState;

                let codex_oauth_manager =
                    app.state::<AppState>().codex_oauth_manager.clone();
                app.manage(CodexOAuthState(codex_oauth_manager));
                log::info!("✓ CodexOAuthManager initialized");
            }

            // 初始化 xAI OAuthManager (Grok API 反代)
            {
                use crate::proxy::providers::xai_oauth_auth::XaiOAuthManager;
                use commands::XaiOAuthState;
                use tokio::sync::RwLock;

                let app_config_dir = crate::config::get_app_config_dir();
                let xai_oauth_manager = XaiOAuthManager::new(app_config_dir);
                app.manage(XaiOAuthState(Arc::new(RwLock::new(xai_oauth_manager))));
                log::info!("✓ XaiOAuthManager initialized");
            }

            // 初始化全局出站代理 HTTP 客户端
            {
                let db = &app.state::<AppState>().db;
                let proxy_url = db.get_global_proxy_url().ok().flatten();

                if let Err(e) = crate::proxy::http_client::init(proxy_url.as_deref()) {
                    log::error!(
                        "[GlobalProxy] [GP-005] Failed to initialize with saved config: {e}"
                    );

                    // 清除无效的代理配置
                    if proxy_url.is_some() {
                        log::warn!(
                            "[GlobalProxy] [GP-006] Clearing invalid proxy config from database"
                        );
                        if let Err(clear_err) = db.set_global_proxy_url(None) {
                            log::error!(
                                "[GlobalProxy] [GP-007] Failed to clear invalid config: {clear_err}"
                            );
                        }
                    }

                    // 使用直连模式重新初始化
                    if let Err(fallback_err) = crate::proxy::http_client::init(None) {
                        log::error!(
                            "[GlobalProxy] [GP-008] Failed to initialize direct connection: {fallback_err}"
                        );
                    }
                }
            }
            state_phase.finish();

            // 托盘图标先挂上骨架菜单（不读库），供应商/项目分区由后台初始化完成后的重建补齐
            let tray_phase = init_status::StartupPhase::start("tray_icon");
            let menu = tray::create_startup_tray_menu(app.handle())?;

            // 构建托盘
            let mut tray_builder = TrayIconBuilder::with_id(tray::TRAY_ID)
                .tooltip("CC Switch") // 鼠标悬停提示
                .on_tray_icon_event(|tray, event| match event {
                    // 鼠标悬停/点击到托盘图标时，后台异步刷新用量缓存，
                    // 让用户下一次（或快速打开菜单的那一刻）看到较新的数字。
                    // refresh_all_usage_in_tray 内部有 10 秒防抖。
                    TrayIconEvent::Enter { .. } | TrayIconEvent::Click { .. } => {
                        let app = tray.app_handle().clone();
                        tauri::async_runtime::spawn(async move {
                            crate::tray::refresh_all_usage_in_tray(&app).await;
                        });
                    }
                    _ => log::debug!("unhandled event {event:?}"),
                })
                .menu(&menu)
                .on_menu_event(|app, event| {
                    tray::handle_tray_menu_event(app, &event.id.0);
                })
                .show_menu_on_left_click(true);

            // 使用平台对应的托盘图标（macOS 使用模板图标适配深浅色）
            #[cfg(target_os = "macos")]
            {
                if let Some(icon) = macos_tray_icon() {
                    tray_builder = tray_builder.icon(icon).icon_as_template(true);
                } else if let Some(icon) = app.default_window_icon() {
                    log::warn!("Falling back to default window icon for tray");
                    tray_builder = tray_builder.icon(icon.clone());
                } else {
                    log::warn!("Failed to load macOS tray icon for tray");
                }
            }

            #[cfg(not(target_os = "macos"))]
            {
                if let Some(icon) = app.default_window_icon() {
                    tray_builder = tray_builder.icon(icon.clone());
                } else {
                    log::warn!("Failed to get default window icon for tray");
                }
            }

            let _tray = tray_builder.build(app)?;
            let settings = crate::settings::get_settings();
            // show_in_tray=false 时隐藏托盘图标（CMD-15）
            main_window::apply_tray_visibility(app.handle(), &settings);
            tray_phase.finish();

            // 静默启动：根据设置决定是否显示主窗口
            if let Some(window) = app.get_webview_window("main") {
                // Linux: 禁用 WebKitGTK 硬件加速（防 EGL 白屏），并在窗口首次显示前
                // 同步装饰状态，避免前端加载后再切换导致标题栏闪烁。轻量模式重建
                // 窗口时走同一函数（CMD-37）。
                main_window::apply_window_setup(&window, &settings);
                // 托盘被隐藏时无法从托盘唤回窗口，静默启动退化为正常显示
                if settings.silent_startup && settings.show_in_tray {
                    // 静默启动模式：保持窗口隐藏
                    let _ = window.hide();
                    main_window::hide_from_taskbar(app.handle(), "main");
                    log::info!("静默启动模式：主窗口已隐藏");
                } else {
                    // 正常启动模式：显示窗口
                    #[cfg(not(target_os = "windows"))]
                    let _ = window.show();
                    #[cfg(target_os = "windows")]
                    log::info!("正常启动模式：等待主页面加载完成后显示主窗口");
                    #[cfg(not(target_os = "windows"))]
                    log::info!(
                        "正常启动模式：主窗口已显示 (startup.window_shown since_start_ms={})",
                        init_status::startup_elapsed_ms()
                    );

                    // Linux: 解决首次启动 UI 无响应问题（Tauri #10746 + wry #637）。
                    // 启动时 webview 未获取焦点 + surface 尺寸协商失败，导致点击无效。
                    // 这里做 set_focus + 伪 resize，等价于无视觉版本的"最大化-还原"。
                    #[cfg(target_os = "linux")]
                    {
                        linux_fix::nudge_main_window(window.clone());
                    }
                }
            }

            // 其余初始化（配置导入、同步 worker、完整托盘菜单、崩溃恢复、代理状态恢复、
            // 数据库维护、定时任务）全部转入后台，按阶段发射 `startup-progress`，
            // 完成后发射 `startup-ready`（CMD-09 / PERF-11）。
            log::info!(
                "startup.critical_path_done since_start_ms={}",
                init_status::startup_elapsed_ms()
            );
            {
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    run_background_startup(app_handle).await;
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_providers,
            commands::get_current_provider,
            commands::add_provider,
            commands::update_provider,
            commands::delete_provider,
            commands::remove_provider_from_live_config,
            commands::switch_provider,
            commands::import_default_config,
            commands::get_claude_desktop_status,
            commands::get_claude_desktop_default_routes,
            commands::import_claude_desktop_providers_from_claude,
            commands::ensure_claude_desktop_official_provider,
            commands::ensure_codex_official_provider,
            commands::ensure_grokbuild_official_provider,
            commands::get_claude_config_status,
            commands::get_config_status,
            commands::get_claude_code_config_path,
            commands::get_config_dir,
            commands::get_app_config_dirs,
            commands::get_mcp_sync_skips,
            commands::get_import_candidates,
            commands::scan_external_imports,
            commands::import_external_config,
            commands::preview_live_write,
            commands::validate_provider_settings,
            commands::get_codex_history_backup_usage,
            commands::purge_codex_history_backups,
            commands::open_config_folder,
            commands::pick_directory,
            commands::open_external,
            commands::get_init_error,
            commands::get_startup_warnings,
            commands::get_providers_health,
            commands::get_proxy_overview,
            commands::get_migration_result,
            commands::get_skills_migration_result,
            commands::get_app_config_path,
            commands::open_app_config_folder,
            commands::open_backups_folder,
            commands::get_claude_common_config_snippet,
            commands::set_claude_common_config_snippet,
            commands::get_common_config_snippet,
            commands::set_common_config_snippet,
            commands::update_toml_common_config_snippet,
            commands::extract_common_config_snippet,
            commands::read_live_provider_settings,
            commands::get_settings,
            commands::save_settings,
            commands::patch_settings,
            commands::export_sync_credentials_to_settings_file,
            commands::has_codex_unify_history_backup,
            commands::restore_codex_unified_history,
            commands::get_rectifier_config,
            commands::set_rectifier_config,
            commands::get_optimizer_config,
            commands::set_optimizer_config,
            commands::get_copilot_optimizer_config,
            commands::set_copilot_optimizer_config,
            commands::get_log_config,
            commands::set_log_config,
            commands::restart_app,
            commands::install_update_and_restart,
            commands::check_app_update_available,
            commands::check_app_update,
            commands::check_for_updates,
            commands::is_portable_mode,
            commands::copy_text_to_clipboard,
            commands::get_claude_plugin_status,
            commands::read_claude_plugin_config,
            commands::apply_claude_plugin_config,
            commands::is_claude_plugin_applied,
            commands::apply_claude_onboarding_skip,
            commands::clear_claude_onboarding_skip,
            // Claude MCP management
            commands::get_claude_mcp_status,
            commands::read_claude_mcp_config,
            commands::upsert_claude_mcp_server,
            commands::delete_claude_mcp_server,
            commands::validate_mcp_command,
            commands::test_mcp_server,
            // usage query
            commands::queryProviderUsage,
            commands::testUsageScript,
            // subscription quota
            commands::get_subscription_quota,
            commands::get_codex_oauth_quota,
            commands::get_codex_oauth_models,
            commands::get_xai_oauth_models,
            commands::get_xai_oauth_quota,
            commands::get_coding_plan_quota,
            commands::get_balance,
            // Unified MCP management
            commands::get_mcp_servers,
            commands::upsert_mcp_server,
            commands::delete_mcp_server,
            commands::toggle_mcp_app,
            commands::import_mcp_from_apps,
            // Prompt management
            commands::get_prompts,
            commands::upsert_prompt,
            commands::delete_prompt,
            commands::enable_prompt,
            commands::import_prompt_from_file,
            commands::get_current_prompt_file_content,
            commands::get_pi_prompt_file,
            commands::replace_pi_prompt_file,
            commands::delete_pi_prompt_file,
            commands::list_pi_prompt_templates,
            commands::upsert_pi_prompt_template,
            commands::delete_pi_prompt_template,
            // Pi native provider and session views
            commands::get_pi_current_state,
            commands::update_pi_provider_usage_script,
            commands::get_pi_session_discovery,
            // Profile management (项目配置方案)
            commands::list_profiles,
            commands::create_profile,
            commands::update_profile,
            commands::delete_profile,
            commands::clear_current_profile,
            commands::apply_profile,
            commands::list_project_bindings,
            commands::bind_project_directory,
            commands::unbind_project_directory,
            commands::detect_project,
            commands::apply_project_binding,
            // Fetch OpenAI-compatible and Anthropic model lists. Response data structure:
            // data[].id, data[]?.owned_by. Special: supports Zhipu OpenAI Responses models[].slug.
            commands::fetch_models_for_config,
            commands::get_opencode_models,
            // ours: endpoint speed test + custom endpoint management
            commands::test_api_endpoints,
            commands::get_custom_endpoints,
            commands::add_custom_endpoint,
            commands::remove_custom_endpoint,
            commands::update_endpoint_last_used,
            // app_config_dir override via Store
            commands::get_app_config_dir_override,
            commands::set_app_config_dir_override,
            // provider sort order management
            commands::update_providers_sort_order,
            // theirs: config import/export and dialogs
            commands::export_config_to_file,
            commands::import_config_from_file,
            commands::webdav_test_connection,
            commands::webdav_sync_upload,
            commands::webdav_sync_download,
            commands::webdav_sync_save_settings,
            commands::webdav_sync_fetch_remote_info,
            commands::s3_test_connection,
            commands::s3_sync_upload,
            commands::s3_sync_download,
            commands::s3_sync_save_settings,
            commands::s3_sync_fetch_remote_info,
            commands::sync_encryption_get_status,
            secrets::commands::get_provider_secret_vault_status, secrets::commands::set_provider_secret_vault,
            commands::sync_encryption_set_passphrase,
            commands::sync_encryption_disable,
            commands::save_file_dialog,
            commands::open_file_dialog,
            commands::open_zip_file_dialog,
            commands::create_db_backup,
            commands::list_db_backups,
            commands::restore_db_backup,
            commands::restore_db_backup_with_options,
            commands::list_claude_agents,
            commands::create_claude_agent,
            commands::rename_db_backup,
            commands::delete_db_backup,
            commands::sync_current_providers_live,
            // Deep link import
            commands::deeplink_frontend_ready,
            features::policy::get_managed_policy_status,
            features::deeplink_nav::take_deeplink_action,
            features::log_retention::get_request_log_retention,
            features::log_retention::set_request_log_retention,
            features::log_retention::get_stream_check_retention,
            features::log_retention::set_stream_check_retention,
            features::log_retention::prune_request_logs_now,
            features::session_export::save_session_export,
            features::audit_log::list_audit_events,
            features::audit_log::export_audit_log,
            features::config_history::list_config_history,
            features::config_history::get_provider_history,
            features::config_history::restore_provider_version,
            features::custom_tools::list_custom_tools,
            features::custom_tools::save_custom_tool_profile,
            features::custom_tools::delete_custom_tool_profile,
            features::custom_tools::activate_custom_tool_profile,
            features::custom_tools::import_custom_tool_live,
            features::share_bundle::export_share_bundle,
            features::share_bundle::preview_share_bundle,
            features::share_bundle::apply_share_bundle,
            features::session_cost::get_session_usage,
            features::session_cost::get_usage_by_project,
            features::db_recovery::list_recovery_backups,
            features::db_recovery::restore_backup_for_recovery,
            features::prompt_share::copy_prompt_to_apps,
            commands::merge_deeplink_config,
            commands::import_from_deeplink_unified,
            commands::import_deeplink_bundle,
            commands::discard_pending_deeplink,
            commands::build_deeplink_share_link,
            commands::get_preset_catalog,
            commands::refresh_preset_catalog,
            commands::set_preset_catalog_auto_update,
            update_tray_menu,
            // Environment variable management
            commands::check_env_conflicts,
            commands::delete_env_vars,
            commands::render_provider_env_profile,
            commands::restore_env_backup,
            // Skill management (v3.10.0+ unified)
            commands::get_installed_skills,
            commands::get_skill_backups,
            commands::delete_skill_backup,
            commands::install_skill_unified,
            commands::uninstall_skill_unified,
            commands::restore_skill_backup,
            commands::toggle_skill_app,
            commands::scan_unmanaged_skills,
            commands::import_skills_from_apps,
            commands::discover_available_skills,
            commands::check_skill_updates,
            commands::update_skill,
            commands::migrate_skill_storage,
            commands::search_skills_sh,
            // Skill management (legacy API compatibility)
            commands::get_skills,
            commands::get_skills_for_app,
            commands::install_skill,
            commands::install_skill_for_app,
            commands::uninstall_skill,
            commands::uninstall_skill_for_app,
            commands::get_skill_repos,
            commands::add_skill_repo,
            commands::remove_skill_repo,
            commands::install_skills_from_zip,
            // Auto launch
            commands::set_auto_launch,
            commands::get_auto_launch_status,
            // Proxy server management
            commands::start_proxy_server,
            commands::stop_proxy_server,
            commands::stop_proxy_with_restore,
            commands::get_proxy_takeover_status,
            commands::get_proxy_routing_config,
            commands::set_proxy_routing_config,
            commands::list_recent_proxy_requests,
            commands::export_recent_proxy_requests,
            commands::get_claude_desktop_proxy_dependency,
            commands::set_proxy_takeover_for_app,
            commands::get_proxy_status,
            commands::get_proxy_config,
            commands::update_proxy_config,
            // Global & Per-App Config
            commands::get_global_proxy_config,
            commands::update_global_proxy_config,
            commands::regenerate_proxy_access_token,
            commands::set_proxy_require_local_token,
            commands::get_proxy_config_for_app,
            commands::update_proxy_config_for_app,
            commands::get_default_cost_multiplier,
            commands::set_default_cost_multiplier,
            commands::get_pricing_model_source,
            commands::set_pricing_model_source,
            commands::is_proxy_running,
            commands::is_live_takeover_active,
            commands::switch_proxy_provider,
            // Proxy failover commands
            commands::get_provider_health,
            commands::reset_circuit_breaker,
            commands::get_circuit_breaker_config,
            commands::update_circuit_breaker_config,
            commands::get_circuit_breaker_stats,
            // Failover queue management
            commands::get_failover_queue,
            commands::get_available_providers_for_failover,
            commands::add_to_failover_queue,
            commands::remove_from_failover_queue,
            commands::get_auto_failover_enabled,
            commands::set_auto_failover_enabled,
            // Usage statistics
            commands::get_usage_summary,
            commands::get_usage_summary_by_app,
            commands::get_usage_trends,
            commands::get_provider_stats,
            commands::get_model_stats,
            commands::get_request_logs,
            commands::save_usage_export,
            commands::get_request_detail,
            commands::get_model_pricing,
            commands::update_model_pricing,
            commands::update_model_pricing_batch,
            commands::delete_model_pricing,
            commands::get_models_dev_sync_config,
            commands::save_models_dev_sync_config,
            commands::record_models_dev_sync_result,
            commands::set_model_pricing_metadata,
            commands::get_pricing_fx_rates,
            commands::set_pricing_fx_rates,
            commands::preview_sync_download,
            commands::check_provider_limits,
            commands::get_budget_enforcement,
            commands::set_budget_enforcement,
            // Session usage sync
            commands::sync_session_usage,
            commands::rebuild_codex_usage,
            commands::get_usage_data_sources,
            // Stream health check
            commands::stream_check_provider,
            commands::stream_check_all_providers,
            commands::get_stream_check_config,
            commands::save_stream_check_config,
            // Session manager
            commands::list_sessions,
            commands::scan_sessions_report,
            commands::get_session_index_snapshot,
            commands::search_sessions,
            commands::get_session_messages,
            commands::get_session_messages_page,
            commands::list_session_turns,
            commands::get_session_usage_summaries,
            commands::instrument::get_command_stats,
            commands::delete_session,
            commands::delete_sessions,
            commands::list_session_trash,
            commands::get_session_annotations,
            commands::set_session_annotation,
            commands::restore_session_from_trash,
            commands::launch_session_terminal,
            commands::get_tool_versions,
            commands::run_tool_lifecycle_action,
            commands::probe_tool_installations,
            // Provider terminal
            commands::open_provider_terminal,
            // Universal Provider management
            commands::get_universal_providers,
            commands::get_universal_provider,
            commands::upsert_universal_provider,
            commands::delete_universal_provider,
            commands::sync_universal_provider,
            // OpenCode specific
            commands::import_opencode_providers_from_live,
            commands::get_opencode_live_provider_ids,
            // OpenClaw specific
            commands::import_openclaw_providers_from_live,
            commands::get_openclaw_live_provider_ids,
            commands::get_openclaw_live_provider,
            commands::scan_openclaw_config_health,
            commands::get_openclaw_default_model,
            commands::set_openclaw_default_model,
            commands::get_openclaw_model_catalog,
            commands::set_openclaw_model_catalog,
            commands::get_openclaw_agents_defaults,
            commands::set_openclaw_agents_defaults,
            commands::get_openclaw_env,
            commands::set_openclaw_env,
            commands::get_openclaw_tools,
            commands::set_openclaw_tools,
            // Hermes specific
            commands::import_hermes_providers_from_live,
            commands::get_hermes_live_provider_ids,
            commands::get_hermes_live_provider,
            commands::get_hermes_model_config,
            commands::open_hermes_web_ui,
            commands::launch_hermes_dashboard,
            commands::get_hermes_memory,
            commands::set_hermes_memory,
            commands::get_hermes_memory_limits,
            commands::set_hermes_memory_enabled,
            // Global upstream proxy
            commands::get_global_proxy_url,
            commands::set_global_proxy_url,
            commands::test_proxy_url,
            commands::get_upstream_proxy_status,
            commands::scan_local_proxies,
            // Window theme control
            commands::set_window_theme,
            // Generic managed auth commands
            commands::auth_start_login,
            commands::auth_poll_for_account,
            commands::auth_cancel_login,
            commands::auth_list_accounts,
            commands::auth_get_status,
            commands::auth_remove_account,
            commands::auth_set_default_account,
            commands::auth_logout,
            // Copilot OAuth commands (multi-account support)
            commands::copilot_start_device_flow,
            commands::copilot_poll_for_auth,
            commands::copilot_poll_for_account,
            commands::copilot_list_accounts,
            commands::copilot_remove_account,
            commands::copilot_set_default_account,
            commands::copilot_get_auth_status,
            commands::copilot_logout,
            commands::copilot_is_authenticated,
            commands::copilot_get_models,
            commands::copilot_get_models_for_account,
            commands::copilot_get_usage,
            commands::copilot_get_usage_for_account,
            // OMO commands
            commands::read_omo_local_file,
            commands::get_current_omo_provider_id,
            commands::disable_current_omo,
            commands::read_omo_slim_local_file,
            commands::get_current_omo_slim_provider_id,
            commands::disable_current_omo_slim,
            // Workspace files (OpenClaw)
            commands::read_workspace_file,
            commands::write_workspace_file,
            // Daily memory files (OpenClaw workspace)
            commands::list_daily_memory_files,
            commands::read_daily_memory_file,
            commands::write_daily_memory_file,
            commands::delete_daily_memory_file,
            commands::search_daily_memory_files,
            commands::open_workspace_directory,
            // lightweight mode (for testing or low-resource environments)
            commands::enter_lightweight_mode,
            commands::exit_lightweight_mode,
            commands::is_lightweight_mode,
        ]);

    let app = builder
        .build(tauri::generate_context!())
        .expect("error while running tauri application");

    app.run(|app_handle, event| {
        // 处理退出请求（所有平台）
        if let RunEvent::ExitRequested { api, code, .. } = &event {
            match classify_exit_request(*code) {
                // code 为 None 表示运行时自动触发（如隐藏窗口的 WebView 被回收导致无存活窗口），
                // 此时应仅阻止退出、保持托盘后台运行。
                ExitRequestAction::StayInTray => {
                    log::info!("运行时触发退出请求（无存活窗口），阻止退出以保持托盘后台运行");
                    api.prevent_exit();
                    return;
                }
                // code 为 RESTART_EXIT_CODE：app.restart() / 自更新 relaunch 发起的重启。
                // 这条路径上 prevent_exit() 会被 Tauri 忽略，事件循环必定退出，随后由
                // Tauri 在 RunEvent::Exit 后用新二进制 re-exec（macOS 会按更新后的
                // Info.plist 解析可执行名）。
                //
                // 绝不能复用下面的异步清理任务：该任务在 tokio 线程调 save_window_state，
                // 持有 window-state 插件锁的同时向主线程查询窗口几何；而主线程此刻正在
                // 退出事件循环，并在插件自带的 RunEvent::Exit 钩子里等待同一把锁——双方
                // 互等造成进程永久卡死（更新已安装但应用冻结、不再重启，见 #3998）。
                //
                // 重启路径交还 Tauri 默认流程即可：
                //   - 窗口状态：插件 Exit 钩子在主线程保存（同线程读取窗口几何，无死锁）
                //   - 托盘图标：Tauri 内部 cleanup_before_exit 清理，正常走 Drop
                //   - 代理/Live 配置：无需恢复，重启后新实例立即接管并恢复代理状态
                //   - 100ms 落盘等待：重启前的 DB 写入均为命令驱动、此刻已完成，
                //     与所有 Tauri 应用默认重启路径的行为一致，无需额外等待
                ExitRequestAction::DeferToTauriRestart => {
                    log::info!("收到重启请求 (code={code:?})，交由 Tauri 默认重启流程 re-exec");
                    return;
                }
                // 其它 Some(_)：用户主动调用 app.exit() 退出（如托盘菜单"退出"），
                // 此时执行清理后退出。
                ExitRequestAction::CleanupAndExit => {}
            }

            log::info!("收到用户主动退出请求 (code={code:?})，开始清理...");
            api.prevent_exit();

            let app_handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                let started = std::time::Instant::now();
                save_window_state_before_exit(&app_handle);
                cleanup_before_exit(&app_handle).await;
                // 先于 std::process::exit 显式移除托盘图标。
                // 进程直接退出时 Tauri 运行时不走正常 Drop 流程，
                // 不会向 Windows Shell 发送 NIM_DELETE，导致已退出的进程
                // 注册的图标仍残留在系统托盘（鼠标悬停 Shell 才会重绘发现进程已死）。
                remove_tray_icon_before_exit(&app_handle);
                log::info!(
                    "清理完成，退出应用 (shutdown.total_ms={})",
                    started.elapsed().as_millis()
                );
                // 数据库写入都是同步完成的；只需把日志缓冲刷到磁盘（CMD-36）
                log::logger().flush();

                // 使用 std::process::exit 避免再次触发 ExitRequested
                std::process::exit(0);
            });
            return;
        }

        #[cfg(target_os = "macos")]
        {
            // RunEvent::Opened（ccswitch://...）由 deep-link 插件转发到 on_open_url 统一处理，
            // 这里不再重复解析/发射，避免同一链接被处理两次；只剩 Reopen 需要处理。
            // macOS 在 Dock 图标被点击并重新激活应用时会触发 Reopen 事件，这里手动恢复主窗口
            // （含轻量模式重建与 Dock 图标恢复，CMD-45）。
            if let RunEvent::Reopen { .. } = event {
                main_window::show_or_recreate_main_window(app_handle);
            }
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _ = (app_handle, event);
        }
    });
}

// ============================================================
// 应用退出清理
// ============================================================

/// 应用退出前的清理工作
///
/// 在应用退出前检查代理服务器状态，如果正在运行则停止代理并恢复 Live 配置。
/// 确保 Claude Code/Codex/Gemini 的配置不会处于损坏状态。
/// 使用 stop_with_restore_keep_state 保留 settings 表中的代理状态，下次启动时自动恢复。
pub async fn cleanup_before_exit(app_handle: &tauri::AppHandle) {
    // 代理停止/Live 恢复卡住时不能让退出永远挂起（CMD-36）
    if tokio::time::timeout(
        SHUTDOWN_CLEANUP_TIMEOUT,
        cleanup_before_exit_inner(app_handle),
    )
    .await
    .is_err()
    {
        log::error!(
            "退出清理超过 {} 秒仍未完成，放弃等待继续退出",
            SHUTDOWN_CLEANUP_TIMEOUT.as_secs()
        );
        if let Some(state) = app_handle.try_state::<store::AppState>() {
            flush_usage_writes_on_exit(&state.db);
        }
    }
}

/// Upper bound for the proxy stop + live restore done before exiting.
const SHUTDOWN_CLEANUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);

async fn cleanup_before_exit_inner(app_handle: &tauri::AppHandle) {
    if let Some(state) = app_handle.try_state::<store::AppState>() {
        let proxy_service = &state.proxy_service;

        if restore_takeover_on_exit(&state.db, proxy_service).await {
            flush_usage_writes_on_exit(&state.db);
            return;
        }

        // 非接管模式：代理在运行则仅停止代理
        if proxy_service.is_running().await {
            log::info!("检测到代理服务器正在运行，开始停止...");
            if let Err(e) = proxy_service.stop().await {
                log::error!("退出时停止代理失败: {e}");
            }
            log::info!("代理服务器清理完成");
        }
        flush_usage_writes_on_exit(&state.db);
    }
}

/// Exit-time restore of takeover residue. Returns whether a restore ran.
///
/// CCS-066: the restore is skipped only when another process (a headless
/// proxy) holds the writer lock and this GUI's proxy is not running: then
/// the takeover is that process's. A takeover the GUI made itself while
/// running without the lock (Continue in the startup dialog, or a lock file
/// that cannot be created) is still restored (review B11).
pub(crate) async fn restore_takeover_on_exit(
    db: &database::Database,
    proxy_service: &services::ProxyService,
) -> bool {
    // 退出时也需要兜底：代理可能已崩溃/未运行，但 Live 接管残留仍在（占位符/备份）。
    let has_backups = match db.has_any_live_backup().await {
        Ok(v) => v,
        Err(e) => {
            log::error!("退出时检查 Live 备份失败: {e}");
            false
        }
    };
    let live_taken_over = proxy_service.detect_takeover_in_live_configs();
    if !(has_backups || live_taken_over) {
        return false;
    }
    let ours = crate::cli::gui_holds_writer_lock()
        || proxy_service.is_running().await
        || !crate::cli::writer_lock_owned_elsewhere();
    if !ours {
        log::info!("Takeover belongs to the process holding the writer lock; leaving it in place");
        return false;
    }
    log::info!("检测到接管残留，开始恢复 Live 配置（保留代理状态）...");
    // 使用 keep_state 版本，保留 settings 表中的代理状态
    if let Err(e) = proxy_service.stop_with_restore_keep_state().await {
        log::error!("退出时恢复 Live 配置失败: {e}");
    } else {
        log::info!("已恢复 Live 配置（代理状态已保留，下次启动将自动恢复）");
    }
    true
}

/// 退出前等待使用量写线程把已入队的请求日志写入数据库（有超时上限）。
fn flush_usage_writes_on_exit(db: &database::Database) {
    if let Err(e) = db.flush_usage_writes() {
        log::warn!("退出时写入剩余使用量日志失败: {e}");
    }
}

/// 主动从系统托盘移除托盘图标。
///
/// `std::process::exit` 会绕过 Tauri 运行时，触发不了 `TrayIcon::drop()`，
/// 也就不会向 Windows Shell 发 `NIM_DELETE`。结果是进程退出后托盘里
/// 仍保留一个死图标的缓存占位（Shell 不会主动重绘，需要鼠标悬停才刷新）。
///
/// 通过 `set_visible(false)` 走 `WM_USER_HIDE_TRAYICON` 消息路径，
/// 触发 tray-icon 内部的 `remove_tray_icon` → `Shell_NotifyIconW(NIM_DELETE)`，
/// 在进程结束前干净地把图标摘掉。其它平台 `set_visible(false)` 也是
/// 正常的隐藏/移除语义，作为跨平台兜底也安全。
pub(crate) fn remove_tray_icon_before_exit(app_handle: &tauri::AppHandle) {
    if let Some(tray) = app_handle.tray_by_id(tray::TRAY_ID) {
        if let Err(e) = tray.set_visible(false) {
            log::warn!("退出时移除托盘图标失败: {e}");
        } else {
            log::info!("已显式从系统托盘移除图标");
        }
    }
}

// ============================================================
// 启动时恢复代理状态
// ============================================================

/// Skills 默认仓库初始化 + 旧版 Skills 到 SSOT 的一次性迁移。
fn run_skills_startup_migration(app_state: &AppState) {
    // 1. 初始化默认 Skills 仓库（已有内置检查：表非空则跳过）
    match app_state.db.init_default_skill_repos() {
        Ok(count) if count > 0 => {
            log::info!("✓ Initialized {count} default skill repositories");
        }
        Ok(_) => {} // 表非空，静默跳过
        Err(e) => log::warn!("✗ Failed to initialize default skill repos: {e}"),
    }

    // 1.1. Skills 统一管理迁移：当数据库迁移到 v3 结构后，自动从各应用目录导入到 SSOT
    // 触发条件由 schema 迁移设置 settings.skills_ssot_migration_pending = true 控制。
    match app_state.db.get_setting("skills_ssot_migration_pending") {
        Ok(Some(flag)) if flag == "true" || flag == "1" => {
            // 安全保护：如果用户已经有 v3 结构的 Skills 数据，就不要自动清空重建。
            let has_existing = app_state
                .db
                .get_all_installed_skills()
                .map(|skills| !skills.is_empty())
                .unwrap_or(false);

            if has_existing {
                log::info!(
                    "Detected skills_ssot_migration_pending but skills table not empty; skipping auto import."
                );
                let _ = app_state
                    .db
                    .set_setting("skills_ssot_migration_pending", "false");
            } else {
                match crate::services::skill::migrate_skills_to_ssot(&app_state.db) {
                    Ok(count) => {
                        log::info!("✓ Auto imported {count} skill(s) into SSOT");
                        if count > 0 {
                            crate::init_status::set_skills_migration_result(count);
                        }
                        let _ = app_state
                            .db
                            .set_setting("skills_ssot_migration_pending", "false");
                    }
                    Err(e) => {
                        log::warn!("✗ Failed to auto import legacy skills to SSOT: {e}");
                        crate::init_status::set_skills_migration_error(e.to_string());
                        // 保留 pending 标志，方便下次启动重试
                    }
                }
            }
        }
        Ok(_) => {} // 未开启迁移标志，静默跳过
        Err(e) => log::warn!("✗ Failed to read skills migration flag: {e}"),
    }
}

/// 启动期的配置导入（在后台阻塞线程上执行）。
///
/// 返回 (是否有供应商/MCP/提示词数据变化, 各阶段耗时)。顺序与重构前完全一致：
/// 先导入 live 配置再 seed 官方预设，然后 additive 应用同步、OMO、MCP、提示词。
fn run_startup_imports(
    app: &tauri::AppHandle,
    app_state: &AppState,
) -> (bool, Vec<init_status::StartupPhaseTiming>) {
    let mut changed = false;
    let mut timings = Vec::new();
    let mut phase = init_status::StartupPhase::start("provider_import");

    // 1.5. 自动导入 live 配置 + seed 官方预设供应商（Claude / Codex / Gemini）
    //
    // 先 import 后 seed 是有意为之：先把用户手动配置的 settings.json / auth.json / .env
    // 落成 "default" provider 设为 current，再追加官方预设（is_current=false）。
    // 这样用户切到官方预设时，回填机制会保护原 live 配置不丢失。
    //
    // 捕获首次运行快照：所有全新装用户都会看到欢迎弹窗介绍 CC Switch 的工作方式。
    // 读失败时默认不弹，宁可漏弹也不要因为故障打扰用户。
    let first_run_already_confirmed = crate::settings::get_settings()
        .first_run_notice_confirmed
        .unwrap_or(false);
    let fresh_install_at_startup = app_state.db.is_providers_empty().unwrap_or(false);

    for app_type in app_registry::all_app_types().filter(|t| !t.is_additive_mode()) {
        if !crate::services::provider::should_import_default_config_on_startup(app_state, &app_type)
            .unwrap_or(false)
        {
            log::debug!(
                "○ {} already has providers; live import skipped",
                app_type.as_str()
            );
            continue;
        }

        match crate::services::provider::import_default_config(app_state, app_type.clone()) {
            Ok(true) => {
                changed = true;
                log::info!(
                    "✓ Imported live config for {} as default provider",
                    app_type.as_str()
                )
            }
            Ok(false) => log::debug!(
                "○ {} already has providers; live import skipped",
                app_type.as_str()
            ),
            Err(e) => log::debug!("○ No live config to import for {}: {e}", app_type.as_str()),
        }
    }

    match app_state.db.init_default_official_providers() {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Seeded {count} official provider(s)");
        }
        Ok(_) => {}
        Err(e) => log::warn!("✗ Failed to seed official providers: {e}"),
    }

    {
        let db_for_codex_history_migration = app_state.db.clone();
        tauri::async_runtime::spawn_blocking(move || {
            // Repair a Codex switch interrupted between the auth.json and
            // config.toml writes before anything reads them. Only when no
            // other process holds the writer lock: its switch may still be
            // in progress (review B11). `startup_takeover_recovery` retries
            // once the GUI owns the lock.
            if !crate::cli::writer_lock_owned_elsewhere() {
                recover_codex_live_journal_at_startup();
            }

            // one-shot data migrations (CFG-10): registry, Codex-active gate
            crate::migrations::run_pending(&db_for_codex_history_migration);

            // Refresh the Codex CLI model template cache (up to a 5 s probe)
            // so later switches never wait on it.
            refresh_codex_cli_template_at_startup();
        });
    }

    // 老用户 / 已确认的路径由 `fresh_install_at_startup` 自行拦截，这里不做写入。
    // 字段只由前端在用户点击"我知道了"时 save_settings 回写，语义是"用户显式确认过"。
    if !first_run_already_confirmed && fresh_install_at_startup {
        log::info!("✓ First-run welcome notice pending");
    }

    timings.push(emit_startup_progress(app, phase.finish()));
    phase = init_status::StartupPhase::start("additive_import");

    // 1.6. 自动同步累加模式应用（OpenCode / OpenClaw / Hermes / Pi）的原生 providers 到数据库
    //
    // additive 模式的 import 函数按 id 幂等——
    // 新 id 执行导入，已有 id 则更新 settings 和 display name，所以每次
    // 启动都跑是安全的：既保证新装用户开箱可见 live 中的供应商，也让外部
    // 修改的 live 文件能在重启后同步到数据库（与之前依赖前端"导入当前配置"
    // 按钮手动触发不同）。
    //
    // 底层 read_*_config 在文件不存在时返回默认空配置，因此新装且无
    // live 文件的用户走 Ok(0) 路径，不会产生错误日志噪音。
    match crate::services::provider::import_opencode_providers_from_live(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Synced {count} OpenCode provider(s) from live config");
        }
        Ok(_) => log::debug!("○ No OpenCode provider changes from live config"),
        Err(e) => log::warn!("✗ Failed to import OpenCode providers: {e}"),
    }
    match crate::services::provider::import_openclaw_providers_from_live(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Synced {count} OpenClaw provider(s) from live config");
        }
        Ok(_) => log::debug!("○ No OpenClaw provider changes from live config"),
        Err(e) => log::warn!("✗ Failed to import OpenClaw providers: {e}"),
    }
    match crate::services::provider::import_hermes_providers_from_live(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Synced {count} Hermes provider(s) from live config");
        }
        Ok(_) => log::debug!("○ No Hermes provider changes from live config"),
        Err(e) => log::warn!("✗ Failed to import Hermes providers: {e}"),
    }
    match crate::services::provider::import_pi_providers_from_live(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Synced {count} Pi provider(s) from native config");
        }
        Ok(_) => log::debug!("○ No Pi provider changes from native config"),
        Err(e) => log::warn!("✗ Failed to import Pi providers: {e}"),
    }

    timings.push(emit_startup_progress(app, phase.finish()));
    phase = init_status::StartupPhase::start("omo_import");

    // 2. OMO 配置导入（当数据库中无 OMO provider 时，从本地文件导入）
    {
        let has_omo = app_state
            .db
            .get_all_providers("opencode")
            .map(|providers| {
                providers
                    .values()
                    .any(|p| p.category.as_deref() == Some("omo"))
            })
            .unwrap_or(false);
        if !has_omo {
            match crate::services::OmoService::import_from_local(
                app_state,
                &crate::services::omo::STANDARD,
            ) {
                Ok(provider) => {
                    changed = true;
                    log::info!(
                        "✓ Imported OMO config from local as provider '{}'",
                        provider.name
                    );
                }
                Err(AppError::OmoConfigNotFound) => {
                    log::debug!("○ No OMO config to import");
                }
                Err(e) => {
                    log::warn!("✗ Failed to import OMO config from local: {e}");
                }
            }
        }
    }

    // 2.3 OMO Slim config import (when no omo-slim provider in DB, import from local)
    {
        let has_omo_slim = app_state
            .db
            .get_all_providers("opencode")
            .map(|providers| {
                providers
                    .values()
                    .any(|p| p.category.as_deref() == Some("omo-slim"))
            })
            .unwrap_or(false);
        if !has_omo_slim {
            match crate::services::OmoService::import_from_local(
                app_state,
                &crate::services::omo::SLIM,
            ) {
                Ok(provider) => {
                    changed = true;
                    log::info!(
                        "✓ Imported OMO Slim config from local as provider '{}'",
                        provider.name
                    );
                }
                Err(AppError::OmoConfigNotFound) => {
                    log::debug!("○ No OMO Slim config to import");
                }
                Err(e) => {
                    log::warn!("✗ Failed to import OMO Slim config from local: {e}");
                }
            }
        }
    }

    timings.push(emit_startup_progress(app, phase.finish()));
    phase = init_status::StartupPhase::start("mcp_import");

    // 3. 导入 MCP 服务器配置：表空时完整导入；之后每次启动也做一次增量导入，
    // 让用户直接在应用里添加的服务器（`claude mcp add`、手改 config.toml）
    // 在下一次投影前成为 DB 行，而不是被当作"已禁用"删除（CFG-40）。
    if import_live_mcp_servers(app_state) {
        changed = true;
    }

    timings.push(emit_startup_progress(app, phase.finish()));
    phase = init_status::StartupPhase::start("prompt_import");

    // 4. 导入提示词文件（表空时触发）
    if app_state.db.is_prompts_table_empty().unwrap_or(false) {
        log::info!("Prompts table empty, importing from live configurations...");

        // Claude Desktop 没有提示词文件，其余应用都参与首次导入
        for app_type in app_registry::all_app_types()
            .filter(|t| *t != crate::app_config::AppType::ClaudeDesktop)
        {
            match crate::services::prompt::PromptService::import_from_file_on_first_launch(
                app_state,
                app_type.clone(),
            ) {
                Ok(count) if count > 0 => {
                    changed = true;
                    log::info!("✓ Imported {count} prompt(s) for {}", app_type.as_str());
                }
                Ok(_) => log::debug!("○ No prompt file found for {}", app_type.as_str()),
                Err(e) => log::warn!("✗ Failed to import prompt for {}: {e}", app_type.as_str()),
            }
        }
    }

    timings.push(emit_startup_progress(app, phase.finish()));
    (changed, timings)
}

/// 发射一次启动进度事件（前端未监听时无副作用），返回原计时以便汇总。
/// Restore Codex live files from an interrupted switch; runs off the main thread.
/// Import MCP servers from every app's live config (CFG-40).
///
/// On first launch (empty table) this is the initial import. On later
/// launches it picks up servers that were added directly in an app since the
/// last run: an unknown id becomes a new row enabled for that app, a known id
/// gets that app's flag switched on. Without this, projection would treat a
/// hand-added entry whose id exists in the DB but is disabled for that app as
/// one cc-switch owns and delete it on the next sync. Returns whether the DB
/// changed.
fn import_live_mcp_servers(app_state: &AppState) -> bool {
    let first_run = app_state.db.is_mcp_table_empty().unwrap_or(false);
    let mut changed = false;
    if first_run {
        log::info!("MCP table empty, importing from live configurations...");
    }

    match crate::services::mcp::McpService::import_from_claude(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Imported {count} MCP server(s) from Claude");
        }
        Ok(_) => log::debug!("○ No Claude MCP servers found to import"),
        Err(e) => log::warn!("✗ Failed to import Claude MCP: {e}"),
    }

    match crate::services::mcp::McpService::import_from_codex(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Imported {count} MCP server(s) from Codex");
        }
        Ok(_) => log::debug!("○ No Codex MCP servers found to import"),
        Err(e) => log::warn!("✗ Failed to import Codex MCP: {e}"),
    }

    match crate::services::mcp::McpService::import_from_gemini(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Imported {count} MCP server(s) from Gemini");
        }
        Ok(_) => log::debug!("○ No Gemini MCP servers found to import"),
        Err(e) => log::warn!("✗ Failed to import Gemini MCP: {e}"),
    }

    match crate::services::mcp::McpService::import_from_grokbuild(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Imported {count} MCP server(s) from Grok Build");
        }
        Ok(_) => log::debug!("○ No Grok Build MCP servers found to import"),
        Err(e) => log::warn!("✗ Failed to import Grok Build MCP: {e}"),
    }

    match crate::services::mcp::McpService::import_from_opencode(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Imported {count} MCP server(s) from OpenCode");
        }
        Ok(_) => log::debug!("○ No OpenCode MCP servers found to import"),
        Err(e) => log::warn!("✗ Failed to import OpenCode MCP: {e}"),
    }

    match crate::services::mcp::McpService::import_from_hermes(app_state) {
        Ok(count) if count > 0 => {
            changed = true;
            log::info!("✓ Imported {count} MCP server(s) from Hermes");
        }
        Ok(_) => log::debug!("○ No Hermes MCP servers found to import"),
        Err(e) => log::warn!("✗ Failed to import Hermes MCP: {e}"),
    }
    changed
}

pub(crate) fn recover_codex_live_journal_at_startup() {
    match crate::codex_config::recover_codex_live_journal() {
        Ok(true) => log::warn!("Codex live files restored from an interrupted switch journal"),
        Ok(false) => {}
        Err(e) => log::warn!("Codex live journal recovery failed: {e}"),
    }
}

/// Refresh the cached Codex CLI model template; runs off the main thread.
fn refresh_codex_cli_template_at_startup() {
    match crate::codex_config::refresh_codex_cli_template_cache() {
        Ok(true) => log::debug!("Codex CLI model template cache refreshed"),
        Ok(false) => log::debug!("Codex CLI not available; template cache unchanged"),
        Err(e) => log::debug!("Codex CLI template cache refresh failed: {e}"),
    }
}

fn emit_startup_progress(
    app: &tauri::AppHandle,
    timing: init_status::StartupPhaseTiming,
) -> init_status::StartupPhaseTiming {
    if let Err(e) = app.emit(init_status::STARTUP_PROGRESS_EVENT, &timing) {
        log::debug!("发射 {} 事件失败: {e}", init_status::STARTUP_PROGRESS_EVENT);
    }
    timing
}

/// 窗口显示之后的后台启动流程。
///
/// 顺序与重构前保持一致：配置导入 → 同步 worker → 完整托盘菜单 → 崩溃恢复 →
/// 通用配置片段 → 代理状态恢复 → 数据库维护（备份/清理/rollup/vacuum）→ 定时任务。
/// 导入必须早于崩溃恢复（与旧版同序），文件/数据库重活都放在阻塞线程池上。
async fn run_background_startup(app_handle: tauri::AppHandle) {
    let mut timings: Vec<init_status::StartupPhaseTiming> = Vec::new();

    // 1. 配置导入
    let import_handle = app_handle.clone();
    match tauri::async_runtime::spawn_blocking(move || {
        let state = import_handle.state::<AppState>();
        run_startup_imports(&import_handle, state.inner())
    })
    .await
    {
        Ok((changed, mut import_timings)) => {
            timings.append(&mut import_timings);
            if changed {
                // 窗口可能已在导入完成前加载了供应商列表：复用前端已有的
                // `universal-provider-synced` 监听让它刷新供应商缓存。
                if let Err(e) = app_handle.emit(crate::events::UNIVERSAL_PROVIDER_SYNCED, ()) {
                    log::debug!("发射 universal-provider-synced 事件失败: {e}");
                }
            }
        }
        Err(e) => log::error!("启动期配置导入任务失败: {e}"),
    }

    // CCS-043: launcher files left by terminals closed mid-session.
    let _ =
        tauri::async_runtime::spawn_blocking(crate::services::cli_tools::sweep_private_launch_dir)
            .await;

    // CCS-033: move vault entries of provider ids with special characters to
    // the injective reference format (a no-op once done).
    {
        let db = app_handle.state::<AppState>().db.clone();
        match tauri::async_runtime::spawn_blocking(move || {
            // CCS-046: give a database with vault entries its own keychain
            // namespace (copies the legacy entries once).
            match crate::secrets::provider_vault_admin::ensure_namespace(&db, false) {
                Ok(Some(n)) => log::info!(
                    "[Vault] Moved this database's vault to its own keychain namespace ({n} entries copied)"
                ),
                Ok(None) => {}
                Err(e) => log::warn!("[Vault] Keychain namespace migration postponed: {e}"),
            }
            crate::secrets::provider_vault_admin::rekey_legacy_refs(&db)
        })
        .await
        {
            Ok(Ok(0)) => {}
            Ok(Ok(n)) => log::info!(
                "[Vault] Moved the keychain entries of {n} provider(s) to the new reference format"
            ),
            Ok(Err(e)) => log::warn!("[Vault] Re-keying legacy vault references failed: {e}"),
            Err(e) => log::warn!("[Vault] Re-keying task failed: {e}"),
        }
    }

    // 2. 自动同步 worker：放在导入之后启动，与旧版一致——启动期导入产生的
    //    数据库写入不会触发一次多余的云端同步。
    {
        let state = app_handle.state::<AppState>();
        crate::services::webdav_auto_sync::start_worker(state.db.clone(), app_handle.clone());
        crate::services::s3_auto_sync::start_worker(state.db.clone(), app_handle.clone());
    }

    // 3. 完整托盘菜单（替换启动时的骨架菜单）
    {
        let phase = init_status::StartupPhase::start("tray_menu");
        let tray_handle = app_handle.clone();
        if let Err(e) = tauri::async_runtime::spawn_blocking(move || {
            tray::rebuild_tray_menu_for_startup(&tray_handle);
        })
        .await
        {
            log::error!("启动期托盘菜单构建失败: {e}");
        }
        timings.push(emit_startup_progress(&app_handle, phase.finish()));
    }

    let state = app_handle.state::<AppState>();

    // 4. 异常退出恢复 + 代理状态自动恢复
    // CCS-066: only the writer-lock holder repairs or takes over live configs.
    let holds_writer_lock = confirm_writer_lock_on_startup(&app_handle).await;
    {
        let phase = init_status::StartupPhase::start("proxy_recovery");

        let may_take_over =
            startup_takeover_recovery(&state.db, &state.proxy_service, holds_writer_lock).await;

        // 必须排在 auto-extract 之前：先把历史泄漏进 Gemini 共享片段的凭据
        // 清干净，否则紧接着的提取会基于被污染的 live 再写一遍。
        if let Err(e) =
            crate::services::provider::ProviderService::scrub_leaked_gemini_common_config(&state)
                .await
        {
            log::warn!("清理 Gemini 通用配置泄漏凭据失败: {e}");
        }

        if may_take_over {
            initialize_common_config_snippets(&state);

            // 检查 settings 表中的代理状态，自动恢复代理服务
            restore_proxy_state_on_startup(&app_handle, &state).await;
        }
        timings.push(emit_startup_progress(&app_handle, phase.finish()));
    }

    // 5. Periodic backup check (on startup)：包含日志清理 / rollup+prune / incremental_vacuum
    {
        let phase = init_status::StartupPhase::start("db_maintenance");
        let db = state.db.clone();
        match tauri::async_runtime::spawn_blocking(move || db.periodic_backup_if_needed()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => log::warn!("Periodic backup failed on startup: {e}"),
            Err(e) => log::warn!("Periodic backup task failed on startup: {e}"),
        }
        timings.push(emit_startup_progress(&app_handle, phase.finish()));
    }

    // 6. 开机自启：设置为开启时幂等地重新注册当前可执行文件路径，应用被移动 /
    //    AppImage 改名后登录项仍指向正确位置（CMD-47）。
    if crate::settings::get_settings().launch_on_startup {
        let _ = tauri::async_runtime::spawn_blocking(reconcile_auto_launch).await;
    }

    let total_ms = init_status::startup_elapsed_ms();
    log::info!("startup.ready since_start_ms={total_ms}");
    if let Err(e) = app_handle.emit(
        init_status::STARTUP_READY_EVENT,
        init_status::StartupReadyPayload {
            total_ms,
            phases: timings,
        },
    ) {
        log::debug!("发射 {} 事件失败: {e}", init_status::STARTUP_READY_EVENT);
    }

    // Periodic maintenance: once per 24 wall-clock hours. Poll hourly and compare
    // SystemTime, because tokio's monotonic clock pauses during suspend and a
    // 24 h `interval` would follow awake time only (PERF-43).
    let db_for_timer = state.db.clone();
    tauri::async_runtime::spawn(async move {
        let mut last_run = std::time::SystemTime::now(); // just ran above
        let mut interval = tokio::time::interval(MAINTENANCE_POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await; // skip immediate first tick
        loop {
            interval.tick().await;
            let now = std::time::SystemTime::now();
            if !maintenance_due(last_run, now) {
                continue;
            }
            last_run = now;
            let db = db_for_timer.clone();
            match tauri::async_runtime::spawn_blocking(move || db.periodic_backup_if_needed()).await
            {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::warn!("Periodic maintenance timer failed: {e}"),
                Err(e) => log::warn!("Periodic maintenance task failed: {e}"),
            }
        }
    });

    // Session log usage sync: 启动时同步一次，之后每 60 秒检查
    let db_for_session_sync = state.db.clone();
    tauri::async_runtime::spawn(async move {
        const SESSION_SYNC_INTERVAL_SECS: u64 = 60;

        async fn run_session_sync(db: std::sync::Arc<crate::database::Database>, backfill: bool) {
            // 手动扫描模式下跳过定时扫描；backfill 轮（启动首轮）仍进入，
            // 费用回填只修补数据库既有行（含代理记账行），不读会话文件
            if !backfill && !crate::settings::get_settings().session_auto_sync_enabled {
                return;
            }
            // 单飞（SESS-08）：定时轮在手动同步或上一轮未结束时直接跳过；
            // 启动首轮（含费用回填）仍排队等待
            let mutex = crate::services::session_usage::session_sync_mutex();
            let _guard = if backfill {
                mutex.lock().await
            } else {
                match mutex.try_lock() {
                    Ok(guard) => guard,
                    Err(_) => return,
                }
            };
            // 文件扫描与 SQLite 写入是阻塞操作：放到 blocking 线程池，不占用 async worker
            let task = tauri::async_runtime::spawn_blocking(move || {
                // 回填与同步产生的 usage 事件合并为一次通知
                let _batch = crate::usage_events::begin_batch();
                if backfill {
                    if let Err(error) = db.backfill_missing_usage_costs() {
                        log::warn!("Usage cost startup backfill failed: {error}");
                    }
                }
                if !crate::settings::get_settings().session_auto_sync_enabled {
                    return crate::services::session_usage::SessionSyncResult::default();
                }
                crate::services::session_usage::sync_all_unlocked(&db)
            });
            match task.await {
                Ok(result) if !result.errors.is_empty() => {
                    log::warn!(
                        "Session usage sync completed with {} error(s)",
                        result.errors.len()
                    );
                }
                Ok(_) => {}
                Err(error) => log::warn!("Session usage blocking task failed: {error}"),
            }
        }

        // 首次同步（含费用回填）
        run_session_sync(db_for_session_sync.clone(), true).await;

        // 定期同步
        let mut interval =
            tokio::time::interval(std::time::Duration::from_secs(SESSION_SYNC_INTERVAL_SECS));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await; // skip immediate first tick
        loop {
            interval.tick().await;
            run_session_sync(db_for_session_sync.clone(), false).await;
        }
    });
}

/// 启动时根据 proxy_config 表中的代理状态自动恢复代理服务
///
/// 检查 `proxy_config.enabled` 字段，如果有任一应用的状态为 `true`，
/// 则自动启动代理服务并接管对应应用的 Live 配置。
/// 应用列表来自 适配器注册表（`app_registry::takeover_app_types`），不再手写（CMD-18）。
async fn enabled_proxy_apps_on_startup(db: &database::Database) -> Vec<String> {
    let mut apps = Vec::new();
    for app_type in crate::app_registry::takeover_app_types() {
        if db
            .get_proxy_config_for_app(app_type.as_str())
            .await
            .is_ok_and(|config| config.enabled)
        {
            apps.push(app_type.as_str().to_string());
        }
    }
    apps
}

/// Startup repair of takeover residue (CCS-066). Without the writer lock
/// (`holds_writer_lock == false`) another process, typically a running
/// headless proxy, owns the takeover: its live files and backups are left
/// untouched and `false` is returned, so the caller also skips restoring
/// takeover. Otherwise a crash leftover (backups or placeholders in the live
/// files) is restored and `true` is returned.
pub(crate) async fn startup_takeover_recovery(
    db: &database::Database,
    proxy_service: &services::ProxyService,
    holds_writer_lock: bool,
) -> bool {
    if !holds_writer_lock {
        log::warn!(
            "CC Switch runs without the writer lock: skipping live-config recovery and takeover restore"
        );
        return false;
    }
    // A Codex journal skipped by the import phase (the lock was still held
    // elsewhere then) is repaired now that this process owns the live files.
    recover_codex_live_journal_at_startup();
    // 检查是否有 Live 备份（表示上次异常退出时可能处于接管状态）
    let has_backups = match db.has_any_live_backup().await {
        Ok(v) => v,
        Err(e) => {
            log::error!("检查 Live 备份失败: {e}");
            false
        }
    };
    // 检查 Live 配置是否仍处于被接管状态（包含占位符）
    let live_taken_over = proxy_service.detect_takeover_in_live_configs();

    if has_backups || live_taken_over {
        log::warn!("检测到上次异常退出（存在接管残留），正在恢复 Live 配置...");
        if let Err(e) = proxy_service.recover_from_crash().await {
            log::error!("恢复 Live 配置失败: {e}");
        } else {
            log::info!("Live 配置已恢复");
        }
    }
    true
}

/// Make sure the GUI holds the writer lock before it touches live configs
/// (CCS-066). Waits for the short retry (an old instance still exiting);
/// if the lock is still held elsewhere, asks the user to quit or continue
/// without it. Returns whether the GUI holds the lock.
async fn confirm_writer_lock_on_startup(app: &tauri::AppHandle) -> bool {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if crate::cli::wait_for_gui_writer_lock(std::time::Duration::from_secs(25)) {
            return true;
        }
        let dir = crate::cli::gui_lock_dir();
        let holder = match crate::cli::resolve_gui_writer_lock(&dir) {
            crate::cli::GuiLockState::Held => return true,
            crate::cli::GuiLockState::NoOwner(e) => {
                // No other process owns anything: act as the owner, or the
                // live configs would never be repaired (review B11).
                log::warn!("Writer lock unavailable ({e}); no other process holds it");
                return true;
            }
            crate::cli::GuiLockState::HeldElsewhere(held) => held,
        };
        let texts = writer_lock_dialog_texts(&startup_dialog_language(), Some(&holder));
        let continue_anyway = app
            .dialog()
            .message(&texts.message)
            .title(texts.title)
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                texts.retry.to_string(),
                texts.exit.to_string(),
            ))
            .blocking_show();
        if continue_anyway {
            // Raced with the holder exiting while the dialog was open.
            return crate::cli::gui_holds_writer_lock()
                || !crate::cli::writer_lock_owned_elsewhere_in(&dir);
        }
        log::info!("User chose to quit: the CC Switch database is in use by another process");
        app.exit(0);
        false
    })
    .await
    .unwrap_or(false)
}

/// Texts of the "database in use" startup dialog (CCS-066). `retry` is the
/// continue button, `exit` quits.
fn writer_lock_dialog_texts(
    language: &str,
    holder: Option<&crate::cli::lock::LockHeld>,
) -> StartupDialogTexts {
    use crate::cli::lock::LockOwner;
    let owner = holder.and_then(|h| h.owner());
    let pid = holder
        .and_then(|h| h.holder.as_ref())
        .map(|h| h.pid.to_string())
        .unwrap_or_else(|| "?".to_string());
    let headless = owner == Some(LockOwner::HeadlessProxy);
    match language {
        "zh" => StartupDialogTexts {
            title: "CC Switch 数据正在被使用",
            message: format!(
                "{}（pid {pid}）正在使用 CC Switch 数据库。\n\n\
                继续使用时，桌面应用不会恢复或接管 CLI 配置，退出时也不会还原它们。{}\n\n\
                点击「继续」以此模式打开，点击「退出」关闭程序。",
                if headless { "无界面代理（ccs proxy start）" } else { "另一个 CC Switch 进程" },
                if headless { "\n可先运行 `ccs proxy stop` 停止它；停止后桌面应用会自动接手。" } else { "" }
            ),
            retry: "继续",
            exit: "退出",
        },
        "zh-TW" => StartupDialogTexts {
            title: "CC Switch 資料正在被使用",
            message: format!(
                "{}（pid {pid}）正在使用 CC Switch 資料庫。\n\n\
                繼續使用時，桌面應用不會還原或接管 CLI 設定，結束時也不會還原它們。{}\n\n\
                點擊「繼續」以此模式開啟，點擊「退出」關閉程式。",
                if headless { "無介面代理（ccs proxy start）" } else { "另一個 CC Switch 程序" },
                if headless { "\n可先執行 `ccs proxy stop` 停止它；停止後桌面應用會自動接手。" } else { "" }
            ),
            retry: "繼續",
            exit: "退出",
        },
        "ja" => StartupDialogTexts {
            title: "CC Switch のデータは使用中です",
            message: format!(
                "{}（pid {pid}）が CC Switch のデータベースを使用しています。\n\n\
                続行すると、デスクトップアプリは CLI 設定の復元や引き継ぎを行わず、終了時にも元に戻しません。{}\n\n\
                「続行」でこのモードのまま開き、「終了」でプログラムを閉じます。",
                if headless { "ヘッドレスプロキシ（ccs proxy start）" } else { "別の CC Switch プロセス" },
                if headless { "\n`ccs proxy stop` で停止すると、デスクトップアプリが自動的に引き継ぎます。" } else { "" }
            ),
            retry: "続行",
            exit: "終了",
        },
        _ => StartupDialogTexts {
            title: "CC Switch data is in use",
            message: format!(
                "{} (pid {pid}) is using the CC Switch database.\n\n\
                If you continue, the desktop app will not restore or take over CLI configs, and will not restore them when it exits.{}\n\n\
                Click 'Continue' to open it this way, or 'Exit' to close the program.",
                if headless { "A headless proxy (ccs proxy start)" } else { "Another CC Switch process" },
                if headless { "\nRun `ccs proxy stop` to stop it; the desktop app then takes over automatically." } else { "" }
            ),
            retry: "Continue",
            exit: "Exit",
        },
    }
}

/// Delay before the single retry of a failed startup takeover restore.
const PROXY_RESTORE_RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(2);

async fn restore_proxy_state_on_startup(app: &tauri::AppHandle, state: &store::AppState) {
    restore_proxy_takeovers(state, PROXY_RESTORE_RETRY_DELAY, |app_type, e| {
        // 不再静默：通知前端并记录启动告警，托盘同步真实状态（CMD-46）
        init_status::push_startup_warning(init_status::StartupWarning {
            kind: "proxy_restore_failed".to_string(),
            app_type: Some(app_type.to_string()),
            path: None,
            message: e.to_string(),
        });
        if let Err(emit_err) = app.emit(
            crate::events::PROXY_RESTORE_FAILED,
            serde_json::json!({ "appType": app_type, "error": e.to_string() }),
        ) {
            log::debug!("发射 proxy-restore-failed 事件失败: {emit_err}");
        }
        tray::request_tray_rebuild(app, false);
    })
    .await;
}

/// Re-take over every app whose `enabled` flag is set, retrying once after
/// `retry_delay`. A failure is reported through `on_failure` and keeps the
/// flag (B1-08 / CCS-072): the user's intent survives a busy port or a locked
/// file, and the next start tries again. A failed enable leaves the live file
/// pointing at the provider (it rolls back), so the CLI keeps working.
async fn restore_proxy_takeovers(
    state: &store::AppState,
    retry_delay: std::time::Duration,
    mut on_failure: impl FnMut(&str, &services::proxy::TakeoverError),
) {
    // 收集需要恢复接管的应用列表（从 proxy_config.enabled 读取）
    let apps_to_restore = enabled_proxy_apps_on_startup(&state.db).await;

    if apps_to_restore.is_empty() {
        log::debug!("启动时无需恢复代理状态");
        return;
    }

    log::info!("检测到上次代理状态需要恢复，应用列表: {apps_to_restore:?}");

    // 逐个恢复接管状态
    for app_type in apps_to_restore {
        let app_type = app_type.as_str();
        let mut result = state
            .proxy_service
            .set_takeover_for_app(app_type, true)
            .await;
        if let Err(e) = &result {
            // 端口占用、Live 文件被锁、数据库忙等多为瞬时故障：稍后重试一次（CMD-46）
            log::warn!("恢复 {app_type} 的代理接管失败，稍后重试: {e}");
            tokio::time::sleep(retry_delay).await;
            result = state
                .proxy_service
                .set_takeover_for_app(app_type, true)
                .await;
        }
        match result {
            Ok(()) => {
                log::info!("✓ 已恢复 {app_type} 的代理接管状态");
            }
            Err(e) => {
                log::error!(
                    "✗ 恢复 {app_type} 的代理接管状态失败（保留接管设置，下次启动重试）: {e}"
                );
                on_failure(app_type, &e);
            }
        }
    }
}

fn initialize_common_config_snippets(state: &store::AppState) {
    // Auto-extract common config snippets from clean live files when snippet is missing.
    // This must run before proxy takeover is restored on startup, otherwise we'd read
    // proxy-placeholder configs instead of the user's actual live settings.
    for app_type in app_registry::all_app_types() {
        // CCS-063: no snippet for apps without common config (OpenCode,
        // OpenClaw, Hermes, ...): their live file holds every credential.
        if adapters::adapter_for(&app_type)
            .capabilities()
            .common_config
            == adapters::CommonConfigShape::None
        {
            continue;
        }
        if !state
            .db
            .should_auto_extract_config_snippet(app_type.as_str())
            .unwrap_or(false)
        {
            continue;
        }

        let settings = match crate::services::provider::ProviderService::read_live_settings(
            app_type.clone(),
        ) {
            Ok(s) => s,
            Err(_) => continue,
        };

        match crate::services::provider::ProviderService::extract_common_config_snippet_from_settings(
            app_type.clone(),
            &settings,
        ) {
            Ok(snippet) if !snippet.is_empty() && snippet != "{}" => {
                match state.db.set_config_snippet(app_type.as_str(), Some(snippet)) {
                    Ok(()) => {
                        let _ = state.db.set_config_snippet_cleared(app_type.as_str(), false);
                        log::info!(
                            "✓ Auto-extracted common config snippet for {}",
                            app_type.as_str()
                        );
                    }
                    Err(e) => log::warn!(
                        "✗ Failed to save config snippet for {}: {e}",
                        app_type.as_str()
                    ),
                }
            }
            Ok(_) => log::debug!(
                "○ Live config for {} has no extractable common fields",
                app_type.as_str()
            ),
            Err(e) => log::warn!(
                "✗ Failed to extract config snippet for {}: {e}",
                app_type.as_str()
            ),
        }
    }

    let should_run_legacy_migration = state
        .db
        .is_legacy_common_config_migrated()
        .map(|done| !done)
        .unwrap_or(true);

    if should_run_legacy_migration {
        for app_type in [
            crate::app_config::AppType::Claude,
            crate::app_config::AppType::Codex,
            crate::app_config::AppType::Gemini,
        ] {
            if let Err(e) = crate::services::provider::ProviderService::migrate_legacy_common_config_usage_if_needed(
                state,
                app_type.clone(),
            ) {
                log::warn!(
                    "✗ Failed to migrate legacy common-config usage for {}: {e}",
                    app_type.as_str()
                );
            }
        }

        if let Err(e) = state.db.set_legacy_common_config_migrated(true) {
            log::warn!("✗ Failed to persist legacy common-config migration flag: {e}");
        }
    }
}

// ============================================================
// 迁移错误对话框辅助函数
// ============================================================

/// Texts of a startup error dialog in one language.
#[derive(Debug, PartialEq, Eq)]
struct StartupDialogTexts {
    title: &'static str,
    message: String,
    retry: &'static str,
    exit: &'static str,
}

/// The startup dialogs follow the tray's language source (`settings.language`
/// → system locale via `sys_locale`, CMD-17) and support all four UI
/// languages.
fn startup_dialog_language() -> String {
    normalize_dialog_language(&tray::backend_language()).to_string()
}

fn normalize_dialog_language(language: &str) -> &'static str {
    match language {
        "zh-TW" => "zh-TW",
        "ja" => "ja",
        other if other.starts_with("zh") => "zh",
        _ => "en",
    }
}

fn retry_exit_labels(language: &str) -> (&'static str, &'static str) {
    match language {
        "zh" => ("重试", "退出"),
        "zh-TW" => ("重試", "退出"),
        "ja" => ("再試行", "終了"),
        _ => ("Retry", "Exit"),
    }
}

fn migration_error_texts(language: &str, error: &str) -> StartupDialogTexts {
    let (retry, exit) = retry_exit_labels(language);
    let (title, message) = match language {
        "zh" => (
            "配置迁移失败",
            format!(
                "从旧版本迁移配置时发生错误：\n\n{error}\n\n\
                您的数据尚未丢失，旧配置文件仍然保留。\n\
                建议回退到旧版本 CC Switch 以保护数据。\n\n\
                点击「重试」重新尝试迁移\n\
                点击「退出」关闭程序（可回退版本后重新打开）"
            ),
        ),
        "zh-TW" => (
            "設定遷移失敗",
            format!(
                "從舊版本遷移設定時發生錯誤：\n\n{error}\n\n\
                您的資料尚未遺失，舊設定檔仍然保留。\n\
                建議回退到舊版本 CC Switch 以保護資料。\n\n\
                點擊「重試」重新嘗試遷移\n\
                點擊「退出」關閉程式（可回退版本後重新開啟）"
            ),
        ),
        "ja" => (
            "設定の移行に失敗しました",
            format!(
                "旧バージョンからの設定移行中にエラーが発生しました：\n\n{error}\n\n\
                データは失われていません。旧設定ファイルはそのまま残っています。\n\
                データ保護のため、旧バージョンの CC Switch に戻すことを検討してください。\n\n\
                「再試行」をクリックすると移行を再試行します\n\
                「終了」をクリックするとプログラムを閉じます"
            ),
        ),
        _ => (
            "Migration Failed",
            format!(
                "An error occurred while migrating configuration:\n\n{error}\n\n\
                Your data is NOT lost - the old config file is still preserved.\n\
                Consider rolling back to an older CC Switch version.\n\n\
                Click 'Retry' to attempt migration again\n\
                Click 'Exit' to close the program"
            ),
        ),
    };
    StartupDialogTexts {
        title,
        message,
        retry,
        exit,
    }
}

fn database_init_error_texts(
    language: &str,
    db_path: &std::path::Path,
    error: &str,
) -> StartupDialogTexts {
    let (retry, exit) = retry_exit_labels(language);
    let db = db_path.display();
    let (title, message) = match language {
        "zh" => (
            "数据库初始化失败",
            format!(
                "初始化数据库或迁移数据库结构时发生错误：\n\n{error}\n\n\
                数据库文件路径：\n{db}\n\n\
                您的数据尚未丢失，应用不会自动删除数据库文件。\n\
                常见原因包括：数据库版本过新、文件损坏、权限不足、磁盘空间不足等。\n\n\
                建议：\n\
                1) 先备份整个配置目录（包含 cc-switch.db）\n\
                2) 如果提示“数据库版本过新”，请升级到更新版本\n\
                3) 如果刚升级出现异常，可回退旧版本导出/备份后再升级\n\n\
                点击「重试」重新尝试初始化\n\
                点击「退出」关闭程序"
            ),
        ),
        "zh-TW" => (
            "資料庫初始化失敗",
            format!(
                "初始化資料庫或遷移資料庫結構時發生錯誤：\n\n{error}\n\n\
                資料庫檔案路徑：\n{db}\n\n\
                您的資料尚未遺失，應用程式不會自動刪除資料庫檔案。\n\
                常見原因包括：資料庫版本過新、檔案損毀、權限不足、磁碟空間不足等。\n\n\
                建議：\n\
                1) 先備份整個設定目錄（包含 cc-switch.db）\n\
                2) 如果提示「資料庫版本過新」，請升級到更新版本\n\
                3) 如果剛升級後出現異常，可回退舊版本匯出/備份後再升級\n\n\
                點擊「重試」重新嘗試初始化\n\
                點擊「退出」關閉程式"
            ),
        ),
        "ja" => (
            "データベースの初期化に失敗しました",
            format!(
                "データベースの初期化またはスキーマ移行中にエラーが発生しました：\n\n{error}\n\n\
                データベースファイルのパス：\n{db}\n\n\
                データは失われていません。アプリがデータベースファイルを自動的に削除することはありません。\n\
                主な原因：データベースのバージョンが新しすぎる、ファイルの破損、権限不足、ディスク容量不足など。\n\n\
                対処方法：\n\
                1) まず設定ディレクトリ全体（cc-switch.db を含む）をバックアップしてください\n\
                2) 「データベースのバージョンが新しすぎる」と表示された場合は CC Switch を更新してください\n\
                3) 更新直後に発生した場合は、旧バージョンに戻してエクスポート/バックアップしてから再度更新してください\n\n\
                「再試行」をクリックすると初期化を再試行します\n\
                「終了」をクリックするとプログラムを閉じます"
            ),
        ),
        _ => (
            "Database Initialization Failed",
            format!(
                "An error occurred while initializing or migrating the database:\n\n{error}\n\n\
                Database file path:\n{db}\n\n\
                Your data is NOT lost - the app will not delete the database automatically.\n\
                Common causes include: newer database version, corrupted file, permission issues, or low disk space.\n\n\
                Suggestions:\n\
                1) Back up the entire config directory (including cc-switch.db)\n\
                2) If you see “database version is newer”, please upgrade CC Switch\n\
                3) If this happened right after upgrading, consider rolling back to export/backup then upgrade again\n\n\
                Click 'Retry' to attempt initialization again\n\
                Click 'Exit' to close the program"
            ),
        ),
    };
    StartupDialogTexts {
        title,
        message,
        retry,
        exit,
    }
}

/// Show a blocking Retry/Exit error dialog; `true` means Retry.
fn show_retry_exit_dialog(app: &tauri::AppHandle, texts: StartupDialogTexts) -> bool {
    // OkCancelCustom: 第一个按钮（重试）返回 true，第二个按钮（退出）返回 false
    app.dialog()
        .message(&texts.message)
        .title(texts.title)
        .kind(MessageDialogKind::Error)
        .buttons(MessageDialogButtons::OkCancelCustom(
            texts.retry.to_string(),
            texts.exit.to_string(),
        ))
        .blocking_show()
}

/// 显示迁移错误对话框
/// 返回 true 表示用户选择重试，false 表示用户选择退出
fn show_migration_error_dialog(app: &tauri::AppHandle, error: &str) -> bool {
    show_retry_exit_dialog(
        app,
        migration_error_texts(&startup_dialog_language(), error),
    )
}

/// 显示数据库初始化/Schema 迁移失败对话框
/// 返回 true 表示用户选择重试，false 表示用户选择退出
fn show_database_init_error_dialog(
    app: &tauri::AppHandle,
    db_path: &std::path::Path,
    error: &str,
) -> bool {
    show_retry_exit_dialog(
        app,
        database_init_error_texts(&startup_dialog_language(), db_path, error),
    )
}

// ============================================================
// 日志 / 维护 / 迁移辅助函数
// ============================================================

/// How often the daily maintenance timer checks the wall clock.
const MAINTENANCE_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);
/// Wall-clock interval between maintenance passes.
const MAINTENANCE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Whether the daily maintenance is due, by wall-clock time (PERF-43). A clock
/// set backwards counts as due so the schedule cannot stall.
fn maintenance_due(last_run: std::time::SystemTime, now: std::time::SystemTime) -> bool {
    match now.duration_since(last_run) {
        Ok(elapsed) => elapsed >= MAINTENANCE_INTERVAL,
        Err(_) => true,
    }
}

/// Remove a database created for a JSON migration that failed, so the next
/// launch runs the migration again (CMD-42). `config.json` is never touched.
fn discard_unmigrated_database(db_path: &std::path::Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let path = std::path::PathBuf::from(format!("{}{suffix}", db_path.display()));
        if path.exists() {
            if let Err(e) = std::fs::remove_file(&path) {
                log::warn!("删除未完成迁移的数据库文件失败 {}: {e}", path.display());
            }
        }
    }
}

/// Re-register the login item for the current executable path (CMD-47).
fn reconcile_auto_launch() {
    match crate::auto_launch::is_auto_launch_enabled() {
        Ok(false) => log::warn!("设置为开机自启，但系统中未注册登录项，重新注册"),
        Ok(true) => {}
        Err(e) => log::debug!("读取开机自启状态失败: {e}"),
    }
    if let Err(e) = crate::auto_launch::enable_auto_launch() {
        log::warn!("重新注册开机自启失败: {e}");
    }
}

// ============================================================
// 退出请求分类
// ============================================================

/// `RunEvent::ExitRequested` 的三类来源，处理方式必须区分。
///
/// 关键约束：重启请求（`code == RESTART_EXIT_CODE`）上 `prevent_exit()` 会被
/// Tauri 静默忽略（见 `ExitRequestApi::prevent_exit` 文档），事件循环必定继续
/// 退出并触发各插件的 `RunEvent::Exit` 钩子；任何与之并发的自定义清理任务都
/// 可能与插件退出钩子争用同一状态而死锁。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExitRequestAction {
    /// `code` 为 `None`：运行时自动触发（如隐藏窗口的 WebView 被回收导致无存活
    /// 窗口），阻止退出、保持托盘后台运行。
    StayInTray,
    /// `code` 为 `RESTART_EXIT_CODE`：`app.restart()` / 自更新 relaunch 发起的
    /// 重启，不拦截、不做自定义清理，交还 Tauri 默认 re-exec 流程。
    DeferToTauriRestart,
    /// 其它 `Some(_)`：用户主动退出（托盘「退出」等），执行完整异步清理后结束进程。
    CleanupAndExit,
}

fn classify_exit_request(code: Option<i32>) -> ExitRequestAction {
    match code {
        None => ExitRequestAction::StayInTray,
        Some(tauri::RESTART_EXIT_CODE) => ExitRequestAction::DeferToTauriRestart,
        Some(_) => ExitRequestAction::CleanupAndExit,
    }
}

// ============================================================
// 在应用主动退出前显式持久化窗口状态
// ============================================================

fn window_state_flags() -> StateFlags {
    StateFlags::POSITION | StateFlags::SIZE | StateFlags::MAXIMIZED
}

/// 当前应用的退出路径会拦截 `ExitRequested` 并最终直接 `std::process::exit(0)`，
/// 这里需要在真正结束进程前手动落盘，避免 window-state 插件的默认退出钩子被绕过。
pub fn save_window_state_before_exit(app_handle: &tauri::AppHandle) {
    if let Err(err) = app_handle.save_window_state(window_state_flags()) {
        log::error!("退出前保存窗口状态失败: {err}");
    } else {
        log::info!("已在退出前保存窗口状态");
    }
}

/// 主动释放 single-instance 锁。
///
/// macOS single-instance 使用 `/tmp/{identifier}.sock`。我们有若干路径会直接
/// `std::process::exit(0)`，不会触发插件挂在 `RunEvent::Exit` 上的清理钩子。
/// 重启前主动 destroy 可以避免新进程误连旧 listener 后自行退出。
pub fn destroy_single_instance_lock(app_handle: &tauri::AppHandle) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    tauri_plugin_single_instance::destroy(app_handle);
}

/// 清理托盘图标、释放 single-instance 锁后重启当前应用。
///
/// 直接走 `tauri::process::restart`（spawn 新进程 + `exit(0)`），不经过事件
/// 循环退出，因此 Tauri 内部的 `cleanup_before_exit` 和各插件的
/// `RunEvent::Exit` 钩子都不会执行。需要的清理由调用方与本函数显式补偿：
/// 窗口状态、代理/Live 恢复（调用方）；托盘图标、single-instance 锁（本函数）。
///
/// 有意不调 `AppHandle::cleanup_before_exit()`：它会在调用线程上 Drop 托盘
/// 图标，而 macOS 的 NSStatusItem 操作要求主线程；`set_visible(false)` 走
/// `run_item_main_thread` 代理，跨线程安全（见 `remove_tray_icon_before_exit`）。
pub fn restart_process(app_handle: &tauri::AppHandle) -> ! {
    remove_tray_icon_before_exit(app_handle);
    destroy_single_instance_lock(app_handle);
    tauri::process::restart(&app_handle.env());
}

#[cfg(test)]
mod tests {
    use super::writer_lock_dialog_texts;
    use super::{
        classify_exit_request, discard_unmigrated_database, enabled_proxy_apps_on_startup,
        maintenance_due, redact_url_for_log, redact_url_for_log_with_secrets,
        redact_url_origin_for_log, restore_proxy_takeovers, runtime_log_level_allows,
        ExitRequestAction, MAINTENANCE_INTERVAL,
    };
    use super::{database_init_error_texts, migration_error_texts, normalize_dialog_language};
    use super::{register_logger_with_fallback, LoggerOutcome};
    use crate::database::Database;
    use std::time::{Duration, SystemTime};

    /// CCS-066: the "database in use" dialog names a headless proxy and how
    /// to stop it, in every startup-dialog language.
    #[test]
    fn writer_lock_dialog_names_the_headless_proxy() {
        use crate::cli::lock::{LockHeld, LockHolder, LockOwner};
        let held = LockHeld {
            lock_path: std::path::PathBuf::from("/x/cc-switch.lock"),
            holder: Some(LockHolder {
                owner: LockOwner::HeadlessProxy,
                pid: 4242,
                started_at: String::new(),
            }),
        };
        for language in ["en", "zh", "zh-TW", "ja"] {
            let texts = writer_lock_dialog_texts(language, Some(&held));
            assert!(texts.message.contains("4242"), "{language}");
            assert!(texts.message.contains("ccs proxy stop"), "{language}");
            assert_ne!(texts.retry, texts.exit);
        }
        let unknown = writer_lock_dialog_texts("en", None);
        assert!(unknown.message.contains("Another CC Switch process"));
        assert!(!unknown.message.contains("ccs proxy stop"));
    }

    /// CCS-011: a logger that cannot start must not abort app setup. The file
    /// target is tried first, then stdout only, then no logger at all.
    #[test]
    fn logger_registration_falls_back_instead_of_failing() {
        let mut attempts = Vec::new();
        let outcome = register_logger_with_fallback(|with_file| {
            attempts.push(with_file);
            Ok::<(), String>(())
        });
        assert_eq!(outcome, LoggerOutcome::FileAndStdout);
        assert_eq!(attempts, vec![true]);

        let mut attempts = Vec::new();
        let outcome = register_logger_with_fallback(|with_file| {
            attempts.push(with_file);
            if with_file {
                Err("log folder not writable".to_string())
            } else {
                Ok(())
            }
        });
        assert_eq!(outcome, LoggerOutcome::StdoutOnly);
        assert_eq!(attempts, vec![true, false]);

        let outcome =
            register_logger_with_fallback(|_| Err::<(), _>("logger already set".to_string()));
        assert_eq!(outcome, LoggerOutcome::NoLogger);
    }

    /// Startup dialogs exist in every UI language (CMD-17).
    #[test]
    fn startup_dialogs_cover_all_ui_languages() {
        let db = std::path::Path::new("/tmp/cc-switch.db");
        let ja = migration_error_texts("ja", "boom");
        assert_eq!(ja.title, "設定の移行に失敗しました");
        assert_eq!((ja.retry, ja.exit), ("再試行", "終了"));
        assert!(ja.message.contains("boom"));
        let tw = database_init_error_texts("zh-TW", db, "boom");
        assert_eq!(tw.title, "資料庫初始化失敗");
        assert_eq!(tw.retry, "重試");
        assert!(tw.message.contains("/tmp/cc-switch.db"));
        assert_eq!(migration_error_texts("zh", "e").title, "配置迁移失败");
        assert_eq!(
            database_init_error_texts("en", db, "e").title,
            "Database Initialization Failed"
        );
        assert_eq!(normalize_dialog_language("zh-CN"), "zh");
        assert_eq!(normalize_dialog_language("de"), "en");
        assert_eq!(normalize_dialog_language("zh-TW"), "zh-TW");
    }

    /// CCS-072 / B1-08: a startup takeover restore that fails (the port is
    /// taken) keeps the takeover intent and reports the app.
    #[tokio::test]
    async fn failed_startup_takeover_restore_keeps_the_flag_and_reports_the_app() {
        let _home = crate::test_support::isolated_home();
        let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
        let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut proxy_config = db.get_proxy_config().await.unwrap();
        proxy_config.listen_address = "127.0.0.1".to_string();
        proxy_config.listen_port = busy.local_addr().unwrap().port();
        db.update_proxy_config(proxy_config).await.unwrap();
        db.set_app_takeover_flag("claude", true).await.unwrap();
        let state = crate::store::AppState::new(db.clone());

        let mut failed = Vec::new();
        restore_proxy_takeovers(
            &state,
            std::time::Duration::from_millis(10),
            |app, error| failed.push((app.to_string(), error.to_string())),
        )
        .await;

        assert_eq!(failed.len(), 1, "{failed:?}");
        assert_eq!(failed[0].0, "claude");
        assert!(db.get_proxy_config_for_app("claude").await.unwrap().enabled);
        assert!(!state.proxy_service.is_running().await);
        assert!(db.get_live_backup("claude").await.unwrap().is_none());
        drop(busy);
    }

    /// CCS-063: a fresh start with credentials in opencode.json / openclaw.json
    /// creates no snippet row for those apps.
    #[test]
    fn ccs063_startup_extracts_no_snippet_for_apps_without_common_config() {
        let _home = crate::test_support::isolated_home();
        let opencode = crate::opencode_config::get_opencode_config_path();
        std::fs::create_dir_all(opencode.parent().unwrap()).unwrap();
        std::fs::write(
            &opencode,
            r#"{"provider":{"x":{"npm":"@ai-sdk/openai-compatible","options":{"apiKey":"sk-leak","baseURL":"https://x.example"}}},"theme":"dark"}"#,
        )
        .unwrap();
        let openclaw = crate::openclaw_config::get_openclaw_config_path();
        std::fs::create_dir_all(openclaw.parent().unwrap()).unwrap();
        std::fs::write(
            &openclaw,
            r#"{"models":{"providers":{"x":{"apiKey":"sk-leak","baseUrl":"https://x.example"}}}}"#,
        )
        .unwrap();
        let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());

        super::initialize_common_config_snippets(&state);

        assert_eq!(db.get_config_snippet("opencode").unwrap(), None);
        assert_eq!(db.get_config_snippet("openclaw").unwrap(), None);
    }

    #[test]
    fn hand_added_mcp_entry_survives_the_next_projection() {
        // CFG-40: X is in the DB for Claude only; the user then adds X to
        // Codex by hand. The startup import must adopt it before a sync.
        let home = crate::test_support::isolated_home();
        let codex_dir = home.path().join(".codex");
        std::fs::create_dir_all(&codex_dir).unwrap();
        std::fs::write(
            codex_dir.join("config.toml"),
            "[mcp_servers.ctx7]\ncommand = \"npx\"\nargs = [\"-y\", \"ctx7\"]\n",
        )
        .unwrap();
        let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        db.save_mcp_server(&crate::app_config::McpServer {
            id: "ctx7".to_string(),
            name: "ctx7".to_string(),
            server: serde_json::json!({"type": "stdio", "command": "npx", "args": ["-y", "ctx7"]}),
            apps: crate::app_config::McpApps {
                claude: true,
                ..Default::default()
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .unwrap();

        crate::import_live_mcp_servers(&state);
        assert!(db.get_all_mcp_servers().unwrap()["ctx7"].apps.codex);

        // A second launch with unchanged live configs writes nothing: the
        // row's sync_rev stays put, so startup does not trigger a sync upload.
        let rev = || -> i64 {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT sync_rev FROM mcp_servers WHERE id = 'ctx7'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        };
        let before = rev();
        assert!(!crate::import_live_mcp_servers(&state));
        assert_eq!(
            rev(),
            before,
            "an unchanged startup import must not rewrite rows"
        );

        crate::services::mcp::McpService::sync_enabled_for_app(
            &state,
            &crate::app_config::AppType::Codex,
        )
        .unwrap();
        let text = std::fs::read_to_string(codex_dir.join("config.toml")).unwrap();
        assert!(text.contains("[mcp_servers.ctx7]"), "{text}");

        // A server cc-switch projected and the user then disabled is still removed.
        let mut server = db.get_all_mcp_servers().unwrap()["ctx7"].clone();
        server.apps.codex = false;
        db.save_mcp_server(&server).unwrap();
        crate::services::mcp::McpService::sync_enabled_for_app(
            &state,
            &crate::app_config::AppType::Codex,
        )
        .unwrap();
        let text = std::fs::read_to_string(codex_dir.join("config.toml")).unwrap();
        assert!(!text.contains("ctx7"), "{text}");
    }

    #[test]
    fn maintenance_follows_wall_clock_time() {
        let last = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert!(!maintenance_due(last, last + Duration::from_secs(3600)));
        assert!(maintenance_due(last, last + MAINTENANCE_INTERVAL));
        // e.g. the laptop slept through the night: due on the next hourly poll
        assert!(maintenance_due(last, last + MAINTENANCE_INTERVAL * 2));
        // clock moved backwards
        assert!(maintenance_due(last, last - Duration::from_secs(10)));
    }

    #[test]
    fn failed_migration_database_is_removed_so_the_next_launch_retries() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("cc-switch.db");
        std::fs::write(&db, "x").unwrap();
        std::fs::write(dir.path().join("cc-switch.db-wal"), "x").unwrap();
        std::fs::write(dir.path().join("config.json"), "{}").unwrap();
        discard_unmigrated_database(&db);
        assert!(!db.exists());
        assert!(!dir.path().join("cc-switch.db-wal").exists());
        assert!(dir.path().join("config.json").exists());
    }

    #[test]
    fn log_url_redaction_strips_credentials_and_query_keeps_path() {
        // userinfo 与整个 query 剥离，path 保留用于诊断 base_url 配错。
        assert_eq!(
            redact_url_for_log(
                "https://user:secret@example.com:8443/v1/models?key=top-secret&alt=sse"
            ),
            "https://example.com:8443/v1/models"
        );
        // scheme-relative 保持形态，userinfo 去掉。
        assert_eq!(
            redact_url_for_log("//user:sk-secret@gw.example.com/v1"),
            "//gw.example.com/v1"
        );
        // 无 scheme 的裸 userinfo。
        assert_eq!(
            redact_url_for_log("user:sk-secret@gw.example.com/v1"),
            "gw.example.com/v1"
        );
        // 无法解析为绝对 URL 时：丢 query，其余原样保留。
        assert_eq!(redact_url_for_log("not-a-url?token=secret"), "not-a-url");
        // 不再对 path 段做“看起来像密钥”的形状猜测，正常路径完整保留。
        assert_eq!(
            redact_url_for_log("https://host.example/v1/models/gemini-2.5-pro"),
            "https://host.example/v1/models/gemini-2.5-pro"
        );
    }

    #[test]
    fn log_url_redaction_replaces_known_secret_values() {
        // 精确匹配已知密钥值：无论它出现在 path 还是别处都被抹掉。
        let secrets = vec!["k-9f3a7c2b1e".to_string()];
        assert_eq!(
            redact_url_for_log_with_secrets("https://gw.example.com/k-9f3a7c2b1e/v1", &secrets),
            "https://gw.example.com/[REDACTED]/v1"
        );
        // 过短(<8)的已知值不参与子串脱敏，避免误伤 /v1/ 之类的正常路径。
        let short_secrets = vec!["api".to_string()];
        assert_eq!(
            redact_url_for_log_with_secrets("https://api.example.com/v1", &short_secrets),
            "https://api.example.com/v1"
        );
    }

    #[test]
    fn log_url_origin_drops_path_for_credential_in_path() {
        // 没有已知密钥可脱敏时，凭据可能整个内嵌在 path，只记 origin。
        assert_eq!(
            redact_url_origin_for_log("https://gw.example.com/k-9f3a7c2b1e/v1"),
            "https://gw.example.com"
        );
        assert_eq!(
            redact_url_origin_for_log("https://user:pass@gw.example.com:8443/secret/v1"),
            "https://gw.example.com:8443"
        );
        assert_eq!(
            redact_url_origin_for_log("//gw.example.com/secret/v1"),
            "//gw.example.com"
        );
    }

    #[test]
    fn runtime_log_filter_honors_dynamic_max_level() {
        assert!(!runtime_log_level_allows(
            log::Level::Error,
            log::LevelFilter::Off
        ));
        assert!(runtime_log_level_allows(
            log::Level::Error,
            log::LevelFilter::Info
        ));
        assert!(runtime_log_level_allows(
            log::Level::Info,
            log::LevelFilter::Info
        ));
        assert!(!runtime_log_level_allows(
            log::Level::Debug,
            log::LevelFilter::Info
        ));
    }

    #[test]
    fn no_code_keeps_app_alive_in_tray() {
        assert_eq!(classify_exit_request(None), ExitRequestAction::StayInTray);
    }

    #[test]
    fn restart_exit_code_defers_to_tauri_default_restart() {
        assert_eq!(
            classify_exit_request(Some(tauri::RESTART_EXIT_CODE)),
            ExitRequestAction::DeferToTauriRestart
        );
    }

    #[test]
    fn user_exit_codes_run_cleanup_then_exit() {
        assert_eq!(
            classify_exit_request(Some(0)),
            ExitRequestAction::CleanupAndExit
        );
        assert_eq!(
            classify_exit_request(Some(1)),
            ExitRequestAction::CleanupAndExit
        );
    }

    #[tokio::test]
    async fn startup_restore_includes_enabled_grokbuild_route() {
        let db = Database::memory().expect("initialize database");
        let mut config = db
            .get_proxy_config_for_app("grokbuild")
            .await
            .expect("read Grok Build proxy config");
        config.enabled = true;
        db.update_proxy_config_for_app(config)
            .await
            .expect("enable Grok Build proxy config");

        let apps = enabled_proxy_apps_on_startup(&db).await;

        assert_eq!(apps, vec!["grokbuild"]);
    }
}
