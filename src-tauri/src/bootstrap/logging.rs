//! 日志初始化（REF-15：自 `lib.rs::run()` 的 setup 闭包拆出）。

use crate::panic_hook;
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

/// 单文件输出到 `<app_config_dir>/logs/cc-switch.log`；上一次运行的日志保留为
/// `cc-switch.prev.log`。数据库里的日志级别稍后才应用，在此之前默认 Info。
pub(crate) fn init_logging(app: &tauri::AppHandle) -> tauri::Result<()> {
    let log_dir = panic_hook::get_log_dir();

    // 确保日志目录存在
    if let Err(e) = std::fs::create_dir_all(&log_dir) {
        eprintln!("创建日志目录失败: {e}");
    }

    // 启动时把上一次运行的日志保留为 cc-switch.prev.log（而不是删除），
    // 这样崩溃后重启仍能查看导致崩溃的那次运行的日志（PLAT-06）
    let log_file_path = log_dir.join("cc-switch.log");
    if log_file_path.exists() {
        let _ = std::fs::rename(&log_file_path, log_dir.join("cc-switch.prev.log"));
    }

    app.plugin(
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
            // 达到大小时轮转，保留少量历史文件
            // 注意：KeepSome(n) 内部会做 n-2 运算，n=1 会导致 usize 下溢
            .rotation_strategy(RotationStrategy::KeepSome(3))
            // 单文件 10MB：避免日志目录无限膨胀到 GB 级（PLAT-06）
            .max_file_size(10 * 1024 * 1024)
            .timezone_strategy(TimezoneStrategy::UseLocal)
            .build(),
    )?;
    // 数据库中的日志级别配置稍后才会应用；在此之前默认 Info，避免启动阶段输出 Trace 级噪音
    log::set_max_level(log::LevelFilter::Info);
    Ok(())
}
