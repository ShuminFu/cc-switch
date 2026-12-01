//! App bootstrap (REF-06), split out of `lib.rs::run()`:
//!
//! - `plugins`: Tauri plugins, single-instance and close-to-tray handling;
//! - `logging`: updater and log plugin;
//! - `db_init`: database open / migration with the recovery dialogs;
//! - `state`: `AppState` and the managed services;
//! - `tray`, `deeplink`, `window`: UI wiring;
//! - `startup_tasks`: crash recovery, proxy restore and background timers;
//! - `cli`: `cc-switch profile apply` (FEAT-10), handled before any window.
//!
//! The invoke handler is assembled from per-domain lists in
//! `commands::invoke_handler`.

pub(crate) mod cli;
pub(crate) mod db_init;
pub(crate) mod deeplink;
pub(crate) mod logging;
pub(crate) mod plugins;
pub(crate) mod startup_tasks;
pub(crate) mod state;
pub(crate) mod tray;
pub(crate) mod window;

/// The `tauri::Builder::setup` hook.
pub(crate) fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();

    // 预先刷新 Store 覆盖配置，确保后续路径读取正确（日志/数据库等）
    crate::app_store::refresh_app_config_dir_override(app.handle());
    crate::panic_hook::init_app_config_dir(crate::config::get_app_config_dir());
    #[cfg(target_os = "windows")]
    window::set_windows_app_user_model_id(app.handle());

    logging::init(app)?;

    // 注入 AppHandle 给 usage_events，让无 AppHandle 持有的写日志路径
    // 也能向前端推送 `usage-log-recorded`。
    // 放在日志系统初始化之后，确保 init 的日志能正常输出。
    crate::usage_events::init(app.handle().clone());

    // 数据库版本过新时进入恢复界面，后续初始化全部跳过
    let Some(db) = db_init::init_database(app) else {
        return Ok(());
    };

    let app_state = state::create_app_state(app, db);
    deeplink::register_deep_link_handlers(app);
    tray::build_tray(app, &app_state)?;
    state::manage_app_state(app, app_state);

    // 异常退出恢复 + 代理状态自动恢复
    startup_tasks::spawn_startup_proxy_recovery(app.handle().clone());
    // FIX-37: SIGTERM / SIGHUP / SIGINT restore live configs before exiting.
    crate::shutdown::spawn_signal_handler(app.handle().clone());

    // FEAT-10: refresh when `cc-switch profile apply` runs from a shell hook.
    crate::services::profile_signal::spawn_watcher(app.handle().clone());

    window::prepare_main_window(app);
    Ok(())
}
