//! Updater and log plugin setup (REF-06).

use crate::*;

/// Register the updater (desktop) and the single-file log plugin.
pub(crate) fn init(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    // 注册 Updater 插件（桌面端）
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
    // 初始化日志（单文件输出到 <app_config_dir>/logs/cc-switch.log）
    {
        use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

        let log_dir = panic_hook::get_log_dir();

        // 确保日志目录存在
        if let Err(e) = std::fs::create_dir_all(&log_dir) {
            eprintln!("创建日志目录失败: {e}");
        }

        // 启动时删除旧日志文件，实现单文件覆盖效果
        let log_file_path = log_dir.join("cc-switch.log");
        let _ = std::fs::remove_file(&log_file_path);

        app.handle().plugin(
            tauri_plugin_log::Builder::default()
                // 初始化为 Trace，允许后续通过 log::set_max_level() 动态调整级别
                .level(log::LevelFilter::Trace)
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::Folder {
                        path: log_dir,
                        file_name: Some("cc-switch".into()),
                    }),
                ])
                // 单文件模式：启动时删除旧文件，达到大小时轮转
                // 注意：KeepSome(n) 内部会做 n-2 运算，n=1 会导致 usize 下溢
                // KeepSome(2) 是最小安全值，表示不保留轮转文件
                .rotation_strategy(RotationStrategy::KeepSome(2))
                // 单文件大小限制 1GB
                .max_file_size(1024 * 1024 * 1024)
                .timezone_strategy(TimezoneStrategy::UseLocal)
                .build(),
        )?;
    }

    Ok(())
}
