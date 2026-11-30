#![deny(clippy::await_holding_lock)]
// QA-03: new non-test unwrap()/expect() warn (CI clippy runs with -D warnings).
// Modules that already had them carry an explicit allow; the total is tracked
// by scripts/check-rust-unwraps.sh against scripts/rust-unwrap-baseline.txt.
#![warn(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
// Test fixtures write scratch files with std::fs::write; the clippy.toml ban
// (use config::atomic_write) applies to shipped code only.
#![cfg_attr(test, allow(clippy::disallowed_methods))]
mod app_config;
mod app_store;
mod auto_launch;
mod bootstrap;
mod claude_desktop_config;
mod claude_mcp;
mod claude_plugin;
#[allow(clippy::unwrap_used, clippy::expect_used)] // QA-03 baseline (scripts/check-rust-unwraps.sh)
mod codex_config;
mod codex_history_migration;
mod codex_state_db;
mod commands;
mod config;
mod database;
mod deeplink;
mod error;
mod gemini_config;
mod gemini_mcp;
mod grok_config;
pub mod hermes_config;
pub mod i18n;
mod init_status;
mod lightweight;
#[cfg(target_os = "linux")]
mod linux_fix;
mod log_redact;
mod mcp;
mod model_capabilities;
mod openclaw_config;
mod opencode_config;
mod panic_hook;
mod prompt;
mod prompt_files;
mod provider;
mod proxy;
mod secret_store;
mod secret_vault;
mod services;
mod session_manager;
mod settings;
mod store;

mod tray;
mod usage_events;
mod usage_script;

#[cfg(test)]
mod sec06_log_tests;
#[cfg(test)]
pub(crate) mod test_log_capture;

pub use app_config::{AppType, InstalledSkill, McpApps, McpServer, MultiAppConfig, SkillApps};
pub use codex_config::{get_codex_auth_path, get_codex_config_path, write_codex_live_atomic};
pub use commands::open_provider_terminal;
pub use commands::*;
pub use config::{get_claude_mcp_path, get_claude_settings_path, read_json_file};
pub use database::{Database, Profile};
pub use deeplink::{import_provider_from_deeplink, parse_deeplink_url, DeepLinkImportRequest};
pub use error::AppError;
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
    provider::reapply_current_codex_official_live,
    skill::{migrate_skills_to_ssot, ImportSkillSelection},
    ConfigService, EndpointLatency, McpService, PromptService, ProviderService, ProxyService,
    SkillService, SpeedtestService,
};
pub use settings::{update_settings, AppSettings};
pub use store::AppState;
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use std::sync::Arc;
#[cfg(target_os = "macos")]
use tauri::image::Image;
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::RunEvent;
use tauri::{Emitter, Manager};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[allow(clippy::expect_used)] // QA-03 baseline: failing to build the Tauri app is fatal
pub fn run() {
    // 设置 panic hook，在应用崩溃时记录日志到 <app_config_dir>/crash.log（默认 ~/.cc-switch/crash.log）
    panic_hook::setup_panic_hook();

    // FEAT-10: `cc-switch profile apply <name>` runs and exits without a window.
    if let Some(code) = bootstrap::cli::run_if_requested() {
        std::process::exit(code);
    }

    let app = bootstrap::plugins::configure(tauri::Builder::default())
        .setup(bootstrap::setup)
        .invoke_handler(commands::invoke_handler())
        .build(tauri::generate_context!())
        .expect("error while running tauri application");

    app.run(handle_run_event);
}

/// 应用事件循环处理（REF-06：从 `run()` 中拆出）
fn handle_run_event(app_handle: &tauri::AppHandle, event: RunEvent) {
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
                flush_pending_db_writes(app_handle);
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
            save_window_state_before_exit(&app_handle);
            cleanup_before_exit(&app_handle).await;
            // 先于 std::process::exit 显式移除托盘图标。
            // 进程直接退出时 Tauri 运行时不走正常 Drop 流程，
            // 不会向 Windows Shell 发送 NIM_DELETE，导致已退出的进程
            // 注册的图标仍残留在系统托盘（鼠标悬停 Shell 才会重绘发现进程已死）。
            remove_tray_icon_before_exit(&app_handle);
            flush_pending_db_writes(&app_handle);
            log::info!("清理完成，退出应用");

            // 短暂等待确保所有 I/O 操作（如数据库写入）刷新到磁盘
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;

            // 使用 std::process::exit 避免再次触发 ExitRequested
            std::process::exit(0);
        });
        return;
    }

    #[cfg(target_os = "macos")]
    {
        match event {
            // macOS 在 Dock 图标被点击并重新激活应用时会触发 Reopen 事件，这里手动恢复主窗口
            RunEvent::Reopen { .. } => {
                if let Some(window) = app_handle.get_webview_window("main") {
                    #[cfg(target_os = "windows")]
                    {
                        let _ = window.set_skip_taskbar(false);
                    }
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                    tray::apply_tray_policy(app_handle, true);
                } else if crate::lightweight::is_lightweight_mode() {
                    if let Err(e) = crate::lightweight::exit_lightweight_mode(app_handle) {
                        log::error!("退出轻量模式重建窗口失败: {e}");
                    }
                }
            }
            // 处理通过自定义 URL 协议触发的打开事件（例如 ccswitch://...）
            RunEvent::Opened { urls } => {
                if let Some(url) = urls.first() {
                    let url_str = url.to_string();
                    log::info!(
                        "RunEvent::Opened with URL: {}",
                        redact_url_for_log(&url_str)
                    );

                    if url_str.starts_with("ccswitch://") {
                        if crate::lightweight::is_lightweight_mode() {
                            if let Err(e) = crate::lightweight::exit_lightweight_mode(app_handle) {
                                log::error!("退出轻量模式重建窗口失败: {e}");
                            }
                        }

                        // 解析并广播深链接事件，复用与 single_instance 相同的逻辑
                        match crate::deeplink::parse_deeplink_url(&url_str) {
                            Ok(request) => {
                                log::info!(
                                        "Successfully parsed deep link from RunEvent::Opened: resource={}, app={:?}",
                                        request.resource,
                                        request.app
                                    );

                                if let Err(e) = app_handle.emit("deeplink-import", &request) {
                                    log::error!(
                                        "Failed to emit deep link event from RunEvent::Opened: {e}"
                                    );
                                }
                            }
                            Err(e) => {
                                log::error!(
                                    "Failed to parse deep link URL from RunEvent::Opened: {e}"
                                );

                                if let Err(emit_err) = app_handle.emit(
                                    "deeplink-error",
                                    serde_json::json!({
                                        "url": url_str,
                                        "error": e.to_string()
                                    }),
                                ) {
                                    log::error!(
                                            "Failed to emit deep link error event from RunEvent::Opened: {emit_err}"
                                        );
                                }
                            }
                        }

                        // 确保主窗口可见
                        if let Some(window) = app_handle.get_webview_window("main") {
                            let _ = window.unminimize();
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app_handle, event);
    }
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
    if let Some(state) = app_handle.try_state::<store::AppState>() {
        let proxy_service = &state.proxy_service;

        // 退出时也需要兜底：代理可能已崩溃/未运行，但 Live 接管残留仍在（占位符/备份）。
        let has_backups = match state.db.has_any_live_backup().await {
            Ok(v) => v,
            Err(e) => {
                log::error!("退出时检查 Live 备份失败: {e}");
                false
            }
        };
        let live_taken_over = proxy_service.detect_takeover_in_live_configs();
        let needs_restore = has_backups || live_taken_over;

        if needs_restore {
            log::info!("检测到接管残留，开始恢复 Live 配置（保留代理状态）...");
            // 使用 keep_state 版本，保留 settings 表中的代理状态
            if let Err(e) = proxy_service.stop_with_restore_keep_state().await {
                log::error!("退出时恢复 Live 配置失败: {e}");
            } else {
                log::info!("已恢复 Live 配置（代理状态已保留，下次启动将自动恢复）");
            }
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

/// PERF-03: commit request logs still queued in the batched writer before the
/// process exits or restarts.
fn flush_pending_db_writes(app_handle: &tauri::AppHandle) {
    if let Some(state) = app_handle.try_state::<store::AppState>() {
        state.db.flush_usage_logs();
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
    flush_pending_db_writes(app_handle);
    remove_tray_icon_before_exit(app_handle);
    destroy_single_instance_lock(app_handle);
    tauri::process::restart(&app_handle.env());
}

#[cfg(test)]
mod tests {
    use super::{classify_exit_request, ExitRequestAction};
    use crate::bootstrap::startup_tasks::enabled_proxy_apps_on_startup;
    use crate::database::Database;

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
