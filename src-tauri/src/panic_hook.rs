//! Panic Hook 模块
//!
//! 在应用崩溃时捕获 panic 信息并记录到 `<app_config_dir>/crash.log` 文件中（默认 `~/.cc-switch/crash.log`）。
//! 便于用户和开发者诊断闪退问题。

use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 应用版本号（从 Cargo.toml 读取）
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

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
pub fn get_crash_log_path() -> PathBuf {
    get_app_config_dir().join("crash.log")
}

/// 获取日志目录路径
pub fn get_log_dir() -> PathBuf {
    get_app_config_dir().join("logs")
}

/// File name stem of the app log (`cc-switch.log`).
pub const LOG_FILE_STEM: &str = "cc-switch";
/// The previous session's log, kept across one restart (CCS-1045).
pub const PREVIOUS_LOG_FILE: &str = "cc-switch.prev.log";
/// Size cap of each log file; the active log rotates at this size.
pub const LOG_FILE_MAX_BYTES: u64 = 10 * 1024 * 1024;
/// Size cap of `crash.log` (CCS-1046); the oldest reports are dropped first.
pub const CRASH_LOG_MAX_BYTES: usize = 1024 * 1024;

const CRASH_SEPARATOR_LEN: usize = 80;
const CRASH_ENTRY_MARKER: &str = "[CRASH REPORT]";

/// Prepares the log directory for a new session (CCS-1045): the last
/// session's `cc-switch.log` becomes `cc-switch.prev.log` (replacing the one
/// before), cut to its newest [`LOG_FILE_MAX_BYTES`] if a build without the
/// cap wrote it, and dated archives beyond the newest one are removed.
pub fn keep_previous_session_log(log_dir: &Path) -> io::Result<()> {
    keep_previous_session_log_capped(log_dir, LOG_FILE_MAX_BYTES)
}

fn keep_previous_session_log_capped(log_dir: &Path, cap: u64) -> io::Result<()> {
    let active = log_dir.join(format!("{LOG_FILE_STEM}.log"));
    let previous = log_dir.join(PREVIOUS_LOG_FILE);
    if active.exists() {
        if previous.exists() {
            fs::remove_file(&previous)?;
        }
        fs::rename(&active, &previous)?;
        keep_tail(&previous, cap)?;
    }

    let archive_prefix = format!("{LOG_FILE_STEM}_");
    let mut archives: Vec<PathBuf> = fs::read_dir(log_dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&archive_prefix) && n.ends_with(".log"))
        })
        .collect();
    // Archive names carry a sortable timestamp; keep the newest.
    archives.sort();
    archives.pop();
    for archive in archives {
        fs::remove_file(archive)?;
    }
    Ok(())
}

/// Cuts `path` to its last `cap` bytes.
fn keep_tail(path: &Path, cap: u64) -> io::Result<()> {
    let len = fs::metadata(path)?.len();
    if len <= cap {
        return Ok(());
    }
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(len - cap))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    drop(file);
    fs::write(path, tail)
}

/// Total size of the `.log` files in `log_dir`.
pub fn log_dir_size(log_dir: &Path) -> u64 {
    fs::read_dir(log_dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().ends_with(".log"))
                .filter_map(|e| e.metadata().ok())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

/// Appends `entry` to the crash log at `path`, dropping the oldest reports
/// so the file stays within `cap` bytes (CCS-1046). A single report larger
/// than the cap is truncated.
pub fn append_crash_entry(path: &Path, entry: &str, cap: usize) -> io::Result<()> {
    let mut combined = match fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    combined.push_str(entry);
    if combined.len() > cap {
        let boundary = format!(
            "\n{}\n{CRASH_ENTRY_MARKER}",
            "=".repeat(CRASH_SEPARATOR_LEN)
        );
        let mut start = 0;
        while combined.len() - start > cap {
            match combined[start + 1..].find(&boundary) {
                Some(next) => start += next + 1,
                None => break,
            }
        }
        combined.drain(..start);
        if combined.len() > cap {
            let mut end = cap.saturating_sub(16);
            while !combined.is_char_boundary(end) {
                end -= 1;
            }
            combined.truncate(end);
            combined.push_str("\n[truncated]\n");
        }
    }
    fs::write(path, combined)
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
    // 启用 backtrace（确保 release 模式也能捕获）
    if std::env::var("RUST_BACKTRACE").is_err() {
        std::env::set_var("RUST_BACKTRACE", "1");
    }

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
        let separator = "=".repeat(CRASH_SEPARATOR_LEN);
        let sub_separator = "-".repeat(40);
        let crash_entry = format!(
            r#"
{separator}
{CRASH_ENTRY_MARKER} {timestamp}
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

        // Append, keeping the file within its cap (CCS-1046).
        let written = std::panic::catch_unwind(|| {
            append_crash_entry(&log_path, &crash_entry, CRASH_LOG_MAX_BYTES)
        });
        if matches!(written, Ok(Ok(()))) {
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

    /// Log files that can exist at once: the active log, the previous
    /// session's log and the two dated archives `tauri-plugin-log` keeps
    /// with `RotationStrategy::KeepSome(2)`.
    const MAX_LOG_FILES: u64 = 4;

    fn write_log(dir: &Path, name: &str, bytes: usize, fill: u8) {
        fs::write(dir.join(name), vec![fill; bytes]).unwrap();
    }

    #[test]
    fn previous_session_log_survives_a_restart_and_total_size_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let cap = 1024;
        let active = format!("{LOG_FILE_STEM}.log");

        // Launch 1 writes its log; launch 2 starts.
        fs::write(dir.path().join(&active), "session one\n").unwrap();
        keep_previous_session_log_capped(dir.path(), cap).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join(PREVIOUS_LOG_FILE)).unwrap(),
            "session one\n"
        );
        assert!(!dir.path().join(&active).exists());

        // Launch 2 wrote more than the cap (an old build) and rotated three
        // times; launch 3 starts.
        write_log(dir.path(), &active, 3 * cap as usize, b'b');
        for stamp in [
            "2026-01-01_10-00-00",
            "2026-01-02_10-00-00",
            "2026-01-03_10-00-00",
        ] {
            write_log(
                dir.path(),
                &format!("{LOG_FILE_STEM}_{stamp}.log"),
                cap as usize,
                b'a',
            );
        }
        keep_previous_session_log_capped(dir.path(), cap).unwrap();

        let previous = fs::read(dir.path().join(PREVIOUS_LOG_FILE)).unwrap();
        assert_eq!(
            previous.len() as u64,
            cap,
            "previous log keeps its newest bytes"
        );
        assert!(
            previous.iter().all(|b| *b == b'b'),
            "session two replaced session one"
        );
        assert!(dir
            .path()
            .join(format!("{LOG_FILE_STEM}_2026-01-03_10-00-00.log"))
            .exists());
        assert!(!dir
            .path()
            .join(format!("{LOG_FILE_STEM}_2026-01-01_10-00-00.log"))
            .exists());
        // Launch 3's plugin adds the active log and at most one more archive.
        write_log(dir.path(), &active, cap as usize, b'c');
        write_log(
            dir.path(),
            &format!("{LOG_FILE_STEM}_2026-01-04_10-00-00.log"),
            cap as usize,
            b'c',
        );
        assert!(log_dir_size(dir.path()) <= MAX_LOG_FILES * cap);
    }

    #[test]
    fn crash_log_drops_oldest_reports_beyond_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.log");
        let entry = |n: usize| {
            format!(
                "\n{sep}\n{CRASH_ENTRY_MARKER} report-{n}\n{sep}\n{body}\n",
                sep = "=".repeat(CRASH_SEPARATOR_LEN),
                body = "x".repeat(300)
            )
        };
        let cap = 1200;
        for n in 0..10 {
            append_crash_entry(&path, &entry(n), cap).unwrap();
            assert!(fs::metadata(&path).unwrap().len() as usize <= cap);
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("report-9"), "newest report kept");
        assert!(!text.contains("report-0"), "oldest report dropped");
        assert!(text.starts_with(&format!("\n{}", "=".repeat(CRASH_SEPARATOR_LEN))));

        // One oversized report is truncated, not dropped.
        let oversized = entry(10).replace(&"x".repeat(300), &"y".repeat(5000));
        append_crash_entry(&path, &oversized, cap).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.len() <= cap);
        assert!(text.contains("report-10") && text.ends_with("[truncated]\n"));
    }

    const CRASH_CHILD_ENV: &str = "CC_SWITCH_CRASH_CHILD_DIR";

    #[inline(never)]
    fn deliberate_crash_for_symbol_check() {
        panic!("deliberate crash for the symbol check");
    }

    /// Runs only as the child process of
    /// `crash_report_backtrace_has_symbol_names`.
    #[test]
    #[ignore = "child process of crash_report_backtrace_has_symbol_names"]
    fn crash_report_child_process() {
        let Some(dir) = std::env::var_os(CRASH_CHILD_ENV) else {
            return;
        };
        init_app_config_dir(PathBuf::from(dir));
        setup_panic_hook();
        deliberate_crash_for_symbol_check();
    }

    /// CCS-1046: the crash report names the panicking function. The nightly
    /// workflow runs this with `cargo test --release`, i.e. with the release
    /// profile's `strip` setting.
    #[test]
    fn crash_report_backtrace_has_symbol_names() {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "panic_hook::tests::crash_report_child_process",
                "--exact",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CRASH_CHILD_ENV, dir.path())
            .env("RUST_BACKTRACE", "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(!status.success(), "the child panics");
        let report = fs::read_to_string(dir.path().join("crash.log")).unwrap();
        assert!(report.contains("deliberate crash for the symbol check"));
        assert!(
            report.contains("deliberate_crash_for_symbol_check"),
            "backtrace has no symbol names:\n{report}"
        );
    }
}
