//! Logging: the tauri-plugin-log setup and the log level saved in the database.

use std::path::Path;

use tauri::Manager;

use crate::error::AppError;
use crate::proxy::types::LogConfig;
use crate::store::AppState;

/// 本次会话的日志文件名（不含扩展名）：<app_config_dir>/logs/cc-switch.log
const LOG_FILE_STEM: &str = "cc-switch";
/// 上一次会话的日志。tauri-plugin-log 只清理 `cc-switch_<日期>.log` 形式的轮转文件，不会删除它。
const PREVIOUS_LOG_FILE_NAME: &str = "cc-switch.prev.log";
/// 读到数据库中的日志配置之前（或读取失败、提前结束启动时）使用的级别
const STARTUP_LEVEL: log::LevelFilter = log::LevelFilter::Info;

/// 初始化日志：本次会话写入 <app_config_dir>/logs/cc-switch.log，上一次会话的日志
/// 保留为 cc-switch.prev.log。级别保持为 Info，直到 [`apply_saved_level`] 读到数据库中的配置。
pub(crate) fn init(app: &tauri::App) -> tauri::Result<()> {
    use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

    let log_dir = crate::panic_hook::get_log_dir();

    // 确保日志目录存在
    if let Err(e) = std::fs::create_dir_all(&log_dir) {
        eprintln!("创建日志目录失败: {e}");
    }

    // 启动时保留上一次会话的日志（崩溃或异常后重启时的排查依据），本次会话从空文件开始
    let kept_previous = keep_previous_log(&log_dir);

    app.handle().plugin(
        tauri_plugin_log::Builder::default()
            // 构建为 Trace，允许后续通过 log::set_max_level() 调整到任意级别
            .level(log::LevelFilter::Trace)
            .targets([
                Target::new(TargetKind::Stdout),
                Target::new(TargetKind::Folder {
                    path: log_dir,
                    file_name: Some(LOG_FILE_STEM.into()),
                }),
            ])
            // 单文件模式：启动时上一次的日志改名为 cc-switch.prev.log，达到大小时轮转
            // 注意：KeepSome(n) 内部会做 n-2 运算，n=1 会导致 usize 下溢
            // KeepSome(2) 是最小安全值，表示不保留轮转文件
            .rotation_strategy(RotationStrategy::KeepSome(2))
            // 单文件大小限制 1GB
            .max_file_size(1024 * 1024 * 1024)
            .timezone_strategy(TimezoneStrategy::UseLocal)
            .build(),
    )?;
    // 插件把全局级别设为 Trace；读到数据库中的配置之前保持 Info
    log::set_max_level(STARTUP_LEVEL);

    if let Err(e) = kept_previous {
        log::warn!("保留上一次会话的日志失败，本次日志追加到原文件: {e}");
    }
    Ok(())
}

/// 把上一次会话的 cc-switch.log 改名为 cc-switch.prev.log（替换更早的一份）。
/// 首次启动没有旧日志，视为成功。
fn keep_previous_log(log_dir: &Path) -> std::io::Result<()> {
    let current = log_dir.join(format!("{LOG_FILE_STEM}.log"));
    match std::fs::rename(&current, log_dir.join(PREVIOUS_LOG_FILE_NAME)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// 从数据库加载日志配置并应用；配置读取失败时使用默认配置（Info）并记录原因
pub(crate) fn apply_saved_level(app: &tauri::App) {
    let db = &app.state::<AppState>().db;
    let log_config = config_or_default(db.get_log_config());
    log::set_max_level(log_config.to_level_filter());
    log::info!(
        "已加载日志配置: enabled={}, level={}",
        log_config.enabled,
        log_config.level
    );
}

/// 启动提前结束（不会读取数据库中的日志配置）时，明确保持 Info 级别并记录原因
pub(crate) fn keep_startup_level(reason: &str) {
    log::set_max_level(STARTUP_LEVEL);
    log::info!("日志级别保持为 {STARTUP_LEVEL}: {reason}");
}

/// 保存的日志配置；读取失败时记录原因并改用默认配置
fn config_or_default(saved: Result<LogConfig, AppError>) -> LogConfig {
    saved.unwrap_or_else(|e| {
        let fallback = LogConfig::default();
        log::warn!(
            "读取日志配置失败，改用默认级别 {}: {e}",
            fallback.to_level_filter()
        );
        fallback
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;

    fn launch(log_dir: &Path, session: &str) {
        keep_previous_log(log_dir).expect("keep the previous log");
        // tauri-plugin-log 在启动时以追加方式打开 cc-switch.log
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join(format!("{LOG_FILE_STEM}.log")))
            .expect("open the session log");
        std::io::Write::write_all(&mut file, session.as_bytes()).expect("write the session log");
    }

    fn read(log_dir: &Path, name: &str) -> String {
        std::fs::read_to_string(log_dir.join(name)).expect("read log")
    }

    #[test]
    fn a_relaunch_keeps_the_previous_session_log() {
        let dir = tempfile::tempdir().expect("tempdir");
        let log_dir = dir.path();

        launch(log_dir, "first session");
        assert!(!log_dir.join(PREVIOUS_LOG_FILE_NAME).exists());

        launch(log_dir, "second session");
        assert_eq!(read(log_dir, "cc-switch.log"), "second session");
        assert_eq!(read(log_dir, PREVIOUS_LOG_FILE_NAME), "first session");

        launch(log_dir, "third session");
        assert_eq!(read(log_dir, "cc-switch.log"), "third session");
        assert_eq!(read(log_dir, PREVIOUS_LOG_FILE_NAME), "second session");
        assert_eq!(std::fs::read_dir(log_dir).expect("list logs").count(), 2);
    }

    #[test]
    fn the_previous_log_is_not_a_name_the_plugin_prunes() {
        // RotatingFile::remove_old_files 只删除 `<stem>_<date>.log`
        let rest = PREVIOUS_LOG_FILE_NAME
            .strip_prefix(LOG_FILE_STEM)
            .expect("same stem");
        assert!(!rest.starts_with('_'), "{PREVIOUS_LOG_FILE_NAME}");
    }

    #[test]
    fn an_unreadable_log_config_falls_back_to_info() {
        let db = Database::memory().expect("memory db");
        assert_eq!(
            config_or_default(db.get_log_config()).to_level_filter(),
            log::LevelFilter::Info
        );

        db.set_setting("log_config", "{not json")
            .expect("store a corrupt row");
        assert!(db.get_log_config().is_err());
        assert_eq!(
            config_or_default(db.get_log_config()).to_level_filter(),
            log::LevelFilter::Info
        );

        db.set_log_config(&LogConfig {
            enabled: true,
            level: "debug".into(),
        })
        .expect("save a config");
        assert_eq!(
            config_or_default(db.get_log_config()).to_level_filter(),
            log::LevelFilter::Debug
        );
    }
}
