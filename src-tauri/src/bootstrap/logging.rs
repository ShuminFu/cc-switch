//! Updater and log plugin setup (REF-06).

use crate::*;

/// The current run's log file (written by `tauri-plugin-log`).
pub(crate) const LOG_FILE_NAME: &str = "cc-switch.log";
/// FEAT-12: the previous run's log, kept for one restart.
pub(crate) const PREV_LOG_FILE_NAME: &str = "cc-switch.prev.log";
/// FEAT-12: size cap of each log file.
pub(crate) const MAX_LOG_FILE_BYTES: u128 = 10 * 1024 * 1024;

/// FEAT-12: move the last run's `cc-switch.log` to `cc-switch.prev.log`
/// (replacing the older one), so a crash's log survives the relaunch.
pub(crate) fn rotate_previous_log(log_dir: &std::path::Path) {
    let current = log_dir.join(LOG_FILE_NAME);
    if !current.exists() {
        return;
    }
    let previous = log_dir.join(PREV_LOG_FILE_NAME);
    let _ = std::fs::remove_file(&previous);
    if let Err(e) = std::fs::rename(&current, &previous) {
        eprintln!("Failed to keep the previous log: {e}");
        let _ = std::fs::remove_file(&current);
    }
}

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

        // FEAT-12: keep the previous run's log (e.g. the one that crashed)
        // as cc-switch.prev.log instead of deleting it.
        rotate_previous_log(&log_dir);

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
                // 启动时把上次的日志改名为 cc-switch.prev.log，达到大小时轮转
                // 注意：KeepSome(n) 内部会做 n-2 运算，n=1 会导致 usize 下溢
                // KeepSome(2) 是最小安全值，表示不保留轮转文件
                .rotation_strategy(RotationStrategy::KeepSome(2))
                // FEAT-12: 10 MB per file (current + previous = 20 MB in all)
                .max_file_size(MAX_LOG_FILE_BYTES)
                .timezone_strategy(TimezoneStrategy::UseLocal)
                .build(),
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FEAT-12 AC: after a crash and relaunch the previous log exists. The
    /// crashed run's log is what is on disk at the next start; startup moves
    /// it aside instead of deleting it, and the run before that is dropped.
    #[test]
    fn previous_log_survives_a_relaunch() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join(LOG_FILE_NAME);
        std::fs::write(&log, "run 1\n").unwrap();
        rotate_previous_log(dir.path()); // start of run 2
        std::fs::write(&log, "run 2 ... main thread panicked\n").unwrap();
        rotate_previous_log(dir.path()); // relaunch after the crash
        let prev = std::fs::read_to_string(dir.path().join(PREV_LOG_FILE_NAME)).unwrap();
        assert!(prev.contains("panicked"), "{prev}");
        assert!(!log.exists(), "the new run starts a fresh log");
        // Nothing to rotate on a first start.
        let empty = tempfile::tempdir().unwrap();
        rotate_previous_log(empty.path());
        assert!(!empty.path().join(PREV_LOG_FILE_NAME).exists());
    }
}
