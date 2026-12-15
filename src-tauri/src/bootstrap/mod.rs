//! Application bootstrap: every step `run()` and its `setup` hook perform,
//! one module per concern. [`setup`] lists the steps in their required order.

pub(crate) mod background;
pub(crate) mod database;
pub(crate) mod deeplink;
pub(crate) mod dialogs;
pub(crate) mod exit;
pub(crate) mod logging;
pub(crate) mod paths;
pub(crate) mod startup_imports;
pub(crate) mod tray;
pub(crate) mod window;

use tauri::Manager;

use crate::store::AppState;

/// The Tauri `setup` hook. Order matters:
/// - the config dir is frozen before anything reads it (logs, DB, backups);
/// - logging starts right after, at Info, so every later step's messages
///   (the config dir resolution, the updater) reach cc-switch.log;
/// - stale launch files are cleaned and the DB opened only once logging works;
/// - a too-new database stops here, at Info, and leaves the recovery screen up;
/// - startup imports run before the deep-link handler, tray and workers;
/// - `AppState` is managed before anything that reads it from the app;
/// - the cold-start deep link is queued last, after the URL handler exists.
pub(crate) fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();

    let dirs = paths::freeze(app.handle());
    // 日志目录取决于上面冻结的配置目录；之后各步骤的日志都能写入 cc-switch.log
    logging::init(app)?;
    #[cfg(target_os = "windows")]
    window::set_windows_app_user_model_id(app.handle());

    // 注入 AppHandle 给 usage_events，让无 AppHandle 持有的写日志路径也能向前端推送
    // `usage-log-recorded`。放在日志系统初始化之后，确保 init 的日志能正常输出。
    crate::usage_events::init(app.handle().clone());
    paths::log_resolution(&dirs);
    register_updater(app);

    // 清理超过 24 小时的残留 provider 终端启动文件（含 API 密钥）
    std::thread::spawn(crate::commands::cleanup_stale_provider_launch_files);

    let Some(db) = database::init(app) else {
        // 数据库版本过新：只显示恢复界面，不做任何写入
        logging::keep_startup_level("数据库版本过新，恢复界面不读取数据库中的日志配置");
        return Ok(());
    };
    let app_state = AppState::new(db);
    // 设置 AppHandle 用于代理故障转移时的 UI 更新
    app_state.proxy_service.set_app_handle(app.handle().clone());

    startup_imports::run(&app_state);
    // 启动阶段不再无条件保存,避免意外覆盖用户配置。

    deeplink::register_handlers(app);
    tray::build(app, &app_state)?;
    background::start_sync_workers(app, &app_state);
    // 将同一个实例注入到全局状态，避免重复创建导致的不一致
    app.manage(app_state);

    logging::apply_saved_level(app);
    background::manage_services(app);
    background::init_global_proxy_client(app);
    background::spawn_startup_tasks(app.handle().clone());

    window::show_on_startup(app);
    deeplink::take_cold_start_url(app);
    Ok(())
}

/// 注册 Updater 插件（桌面端）
fn register_updater(app: &tauri::App) {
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
    #[cfg(not(desktop))]
    let _ = app;
}
