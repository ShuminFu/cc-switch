//! Panic Hook 模块
//!
//! 在应用崩溃时捕获 panic 信息并记录到 `<app_config_dir>/crash.log` 文件中（默认 `~/.cc-switch/crash.log`）。
//! 便于用户和开发者诊断闪退问题。

use std::fs::OpenOptions;
use std::io::Write;
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 应用版本号（从 Cargo.toml 读取）
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// crash.log 的大小上限（超过后在写入下一条崩溃记录前轮转为 `crash.log.old`）
const CRASH_LOG_MAX_BYTES: u64 = 2 * 1024 * 1024;

/// 当前会话日志文件名（由 tauri-plugin-log 写入）
pub const LOG_FILE_NAME: &str = "cc-switch.log";

/// 上一次会话日志的保留文件名。
///
/// 注意：该名称不能以 `cc-switch_` 开头——tauri-plugin-log 只会清理
/// `cc-switch_<date>.log` 形式的轮转归档，使用 `cc-switch.prev.log`
/// 可确保它既不被计入 `KeepSome` 的数量，也不会被插件删除。
pub const PREV_LOG_FILE_NAME: &str = "cc-switch.prev.log";

static APP_CONFIG_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn init_app_config_dir(dir: PathBuf) {
    let _ = APP_CONFIG_DIR.set(dir);
}

/// 获取默认应用配置目录（不会 panic）
fn default_app_config_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".cc-switch")
}

/// 获取应用配置目录（优先使用初始化时写入的值；不会 panic）
fn get_app_config_dir() -> PathBuf {
    APP_CONFIG_DIR
        .get()
        .cloned()
        .unwrap_or_else(default_app_config_dir)
}

/// 获取崩溃日志文件路径
fn get_crash_log_path() -> PathBuf {
    get_app_config_dir().join("crash.log")
}

/// 获取日志目录路径
pub fn get_log_dir() -> PathBuf {
    get_app_config_dir().join("logs")
}

/// 启动时保留上一次会话的日志：将 `cc-switch.log` 重命名为 `cc-switch.prev.log`。
///
/// 目标文件已存在时会被替换（`fs::rename` 在 Unix 与 Windows 上都会覆盖目标）。
/// 所有错误都被忽略：若重命名失败（例如 Windows 上文件被杀毒软件占用），
/// 插件会继续向原文件追加，这是可接受的退化行为。
pub fn rotate_previous_log(dir: &Path) {
    let current = dir.join(LOG_FILE_NAME);
    if !current.exists() {
        return;
    }
    let _ = std::fs::rename(&current, dir.join(PREV_LOG_FILE_NAME));
}

/// 若文件大小超过 `max_bytes`，将其重命名为 `<name>.old`（替换已有的 `.old`）。
///
/// 该函数在 panic hook 内运行：必须忽略所有错误、不能 `unwrap`、也不做大块内存分配。
pub(crate) fn rotate_if_oversized(path: &Path, max_bytes: u64) {
    let Ok(metadata) = std::fs::metadata(path) else {
        return;
    };
    if metadata.len() <= max_bytes {
        return;
    }
    let Some(file_name) = path.file_name() else {
        return;
    };
    let mut old_name = file_name.to_os_string();
    old_name.push(".old");
    let _ = std::fs::rename(path, path.with_file_name(old_name));
}

/// 操作系统与 CPU 架构（如 `linux (unix) / x86_64`），供诊断报告使用。
pub(crate) fn os_arch() -> String {
    format!(
        "{} ({}) / {}",
        std::env::consts::OS,
        std::env::consts::FAMILY,
        std::env::consts::ARCH
    )
}

/// 安全获取环境信息（不会 panic）
fn get_system_info() -> String {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let family = std::env::consts::FAMILY;

    // 安全获取当前工作目录
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    // 安全获取当前线程信息
    let thread = std::thread::current();
    let thread_name = thread.name().unwrap_or("unnamed");
    let thread_id = format!("{:?}", thread.id());

    format!(
        "OS: {os} ({family})\n\
         Arch: {arch}\n\
         App Version: {APP_VERSION}\n\
         Working Dir: {cwd}\n\
         Thread: {thread_name} (ID: {thread_id})"
    )
}

/// 设置 panic hook，捕获崩溃信息并写入日志文件
///
/// 在应用启动时调用此函数，确保任何 panic 都会被记录。
/// 日志格式包含：
/// - 时间戳
/// - 应用版本和系统信息
/// - Panic 信息
/// - 发生位置（文件:行号）
/// - Backtrace（完整调用栈）
pub fn setup_panic_hook() {
    // 不再全局设置环境变量来启用 backtrace：下方使用 `Backtrace::force_capture()`，
    // 无论环境变量如何都会捕获调用栈，且不会影响子进程或 anyhow::Error 的捕获开销。
    let default_hook = panic::take_hook();

    panic::set_hook(Box::new(move |panic_info| {
        let log_path = get_crash_log_path();

        // 确保目录存在
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        // 构建崩溃信息（使用 catch_unwind 保护时间格式化，避免嵌套 panic）
        let timestamp = std::panic::catch_unwind(|| {
            chrono::Local::now()
                .format("%Y-%m-%d %H:%M:%S%.3f")
                .to_string()
        })
        .unwrap_or_else(|_| {
            // chrono panic 时回退到 unix timestamp
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| format!("unix:{}.{:03}", d.as_secs(), d.subsec_millis()))
                .unwrap_or_else(|_| "unknown".to_string())
        });

        // 获取系统信息
        let system_info = std::panic::catch_unwind(get_system_info)
            .unwrap_or_else(|_| "Failed to get system info".to_string());

        // 获取 panic 消息（尝试多种方式提取）
        let message = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            // 尝试使用 Display trait
            format!("{panic_info}")
        };

        // 获取位置信息
        let location = if let Some(loc) = panic_info.location() {
            format!(
                "File: {}\n         Line: {}\n         Column: {}",
                loc.file(),
                loc.line(),
                loc.column()
            )
        } else {
            "Unknown location".to_string()
        };

        // 捕获 backtrace（完整调用栈）
        let backtrace = std::backtrace::Backtrace::force_capture();
        let backtrace_str = format!("{backtrace}");

        // 格式化日志条目
        let separator = "=".repeat(80);
        let sub_separator = "-".repeat(40);
        let crash_entry = format!(
            r#"
{separator}
[CRASH REPORT] {timestamp}
{separator}

{sub_separator}
System Information
{sub_separator}
{system_info}

{sub_separator}
Error Details
{sub_separator}
Message: {message}

Location: {location}

{sub_separator}
Stack Trace (Backtrace)
{sub_separator}
{backtrace_str}

{separator}
"#
        );

        // 写入前限制 crash.log 大小：超过上限时轮转为 crash.log.old
        rotate_if_oversized(&log_path, CRASH_LOG_MAX_BYTES);

        // 写入文件（追加模式）
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = file.write_all(crash_entry.as_bytes());
            let _ = file.flush();

            // 记录日志文件位置到 stderr
            eprintln!("\n[CC-Switch] Crash log saved to: {}", log_path.display());
        }

        // 同时输出到 stderr（便于开发调试）
        eprintln!("{crash_entry}");

        // 调用默认 hook
        default_hook(panic_info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crash_log_path() {
        let path = get_crash_log_path();
        assert!(path.ends_with("crash.log"));
        assert!(path.to_string_lossy().contains(".cc-switch"));
    }

    #[test]
    fn test_system_info() {
        let info = get_system_info();
        assert!(info.contains("OS:"));
        assert!(info.contains("Arch:"));
        assert!(info.contains("App Version:"));
    }

    #[test]
    fn rotate_previous_log_moves_existing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(LOG_FILE_NAME), "last session").expect("write log");

        rotate_previous_log(dir.path());

        assert!(!dir.path().join(LOG_FILE_NAME).exists());
        let prev = std::fs::read_to_string(dir.path().join(PREV_LOG_FILE_NAME)).expect("prev log");
        assert_eq!(prev, "last session");
    }

    #[test]
    fn rotate_previous_log_replaces_older_prev() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(PREV_LOG_FILE_NAME), "two sessions ago").expect("write");
        std::fs::write(dir.path().join(LOG_FILE_NAME), "last session").expect("write");

        rotate_previous_log(dir.path());

        let prev = std::fs::read_to_string(dir.path().join(PREV_LOG_FILE_NAME)).expect("prev log");
        assert_eq!(prev, "last session");
        assert!(!dir.path().join(LOG_FILE_NAME).exists());
    }

    #[test]
    fn rotate_previous_log_noop_when_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(PREV_LOG_FILE_NAME), "kept").expect("write");

        rotate_previous_log(dir.path());

        let prev = std::fs::read_to_string(dir.path().join(PREV_LOG_FILE_NAME)).expect("prev log");
        assert_eq!(prev, "kept");
        assert!(!dir.path().join(LOG_FILE_NAME).exists());

        // A directory that does not exist must not panic either.
        rotate_previous_log(&dir.path().join("missing"));
    }

    #[test]
    fn prev_log_name_is_not_pruned_by_log_plugin() {
        // tauri-plugin-log prunes only `<file_name>_<date>.log` archives.
        assert!(!PREV_LOG_FILE_NAME.starts_with("cc-switch_"));
    }

    #[test]
    fn rotate_if_oversized_moves_large_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("crash.log");
        std::fs::write(dir.path().join("crash.log.old"), "older").expect("write");
        std::fs::write(&path, vec![b'x'; 11]).expect("write");

        rotate_if_oversized(&path, 10);

        assert!(!path.exists());
        let old = std::fs::read(dir.path().join("crash.log.old")).expect("old file");
        assert_eq!(old.len(), 11);
    }

    #[test]
    fn rotate_if_oversized_keeps_small_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("crash.log");
        std::fs::write(&path, vec![b'x'; 10]).expect("write");

        rotate_if_oversized(&path, 10);

        assert_eq!(std::fs::read(&path).expect("file").len(), 10);
        assert!(!dir.path().join("crash.log.old").exists());
    }

    #[test]
    fn rotate_if_oversized_ignores_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("crash.log");

        rotate_if_oversized(&path, 0);

        assert!(!path.exists());
        assert!(!dir.path().join("crash.log.old").exists());
    }
}
