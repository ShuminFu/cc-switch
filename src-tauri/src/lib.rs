mod app_config;
mod app_store;
mod auto_launch;
mod bootstrap;
mod claude_desktop_config;
mod claude_mcp;
mod claude_plugin;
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
mod init_status;
mod jsonc_document;
mod lightweight;
#[cfg(target_os = "linux")]
mod linux_fix;
mod mcp;
mod model_capabilities;
mod openclaw_config;
mod opencode_config;
mod panic_hook;
mod process_util;
mod prompt;
mod prompt_files;
mod provider;
mod provider_defaults;
mod proxy;
mod services;
mod session_manager;
mod settings;
mod store;
mod terminal_launcher;
#[cfg(test)]
pub(crate) mod test_support;

mod tray;
mod url_redact;
mod usage_events;
mod usage_script;

pub use app_config::{AppType, InstalledSkill, McpApps, McpServer, MultiAppConfig, SkillApps};
pub use codex_config::{get_codex_auth_path, get_codex_config_path, write_codex_live_atomic};
pub use commands::open_provider_terminal;
pub use commands::*;
pub use config::{get_claude_mcp_path, get_claude_settings_path, read_json_file};
pub use database::{Database, Profile};
pub use deeplink::{
    import_mcp_from_deeplink, import_mcp_from_deeplink_with_consent, import_prompt_from_deeplink,
    import_provider_from_deeplink, parse_deeplink_url, preview_mcp_deeplink, DeepLinkImportRequest,
    DeepLinkMcpConsent,
};
pub use error::AppError;
pub use mcp::{
    import_from_claude, import_from_codex, import_from_gemini, import_from_grokbuild,
    remove_server_from_claude, remove_server_from_codex, remove_server_from_gemini,
    remove_server_from_grokbuild, sync_single_server_to_claude, sync_single_server_to_codex,
    sync_single_server_to_gemini, sync_single_server_to_grokbuild,
};
pub use prompt::Prompt;
pub use provider::{Provider, ProviderMeta};
pub use services::{
    profile::{ProfilePayload, ProfileScope, ProfileService, NO_ACTIVE_PROMPT},
    provider::{reapply_current_codex_official_live, SwitchWarning},
    skill::{migrate_skills_to_ssot, ImportSkillSelection, SkillStorageLocation},
    ConfigService, EndpointLatency, McpService, PromptService, ProviderService, ProxyService,
    SkillService, SpeedtestService,
};
pub use settings::{update_settings, AppSettings};
pub use store::AppState;

#[cfg(target_os = "windows")]
pub(crate) use bootstrap::exit::remove_tray_icon_before_exit;
pub use bootstrap::exit::{
    cleanup_before_exit, destroy_single_instance_lock, restart_process,
    save_window_state_before_exit,
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 设置 panic hook，在应用崩溃时记录日志到 <app_config_dir>/crash.log（默认 ~/.cc-switch/crash.log）
    panic_hook::setup_panic_hook();
    #[cfg(feature = "test-hooks")]
    panic_hook::panic_if_requested();

    let mut builder = tauri::Builder::default();

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(
            bootstrap::deeplink::on_second_instance,
        ));
    }

    let builder = builder
        // 注册 deep-link 插件（处理 macOS AppleEvent 和其他平台的深链接）
        .plugin(tauri_plugin_deep_link::init())
        // 深链接请求队列：所有来源先入队，前端挂载后用 take_pending_deeplinks 拉取
        .manage(crate::deeplink::PendingDeeplinks::default())
        // 拦截窗口关闭：根据设置决定是否最小化到托盘
        .on_window_event(bootstrap::window::on_window_event)
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(bootstrap::window::window_state_flags())
                .build(),
        )
        .setup(bootstrap::setup)
        .invoke_handler(commands::registry::invoke_handler());

    let app = builder
        .build(tauri::generate_context!())
        .expect("error while running tauri application");

    app.run(bootstrap::exit::on_run_event);
}
