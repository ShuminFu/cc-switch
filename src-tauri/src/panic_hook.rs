//! Panic Hook 模块
//!
//! 在应用崩溃时捕获 panic 信息并记录到 `<app_config_dir>/crash.log` 文件中（默认 `~/.cc-switch/crash.log`）。
//! 便于用户和开发者诊断闪退问题。

use std::fs::OpenOptions;
use std::io::Write;
use std::panic;
use std::path::PathBuf;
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
fn get_crash_log_path() -> PathBuf {
    get_app_config_dir().join("crash.log")
}

/// 获取日志目录路径
pub fn get_log_dir() -> PathBuf {
    get_app_config_dir().join("logs")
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
        // SEC-14: panic messages often embed request data (`unwrap` on a
        // response, formatted configs); strip secrets before writing them.
        let message = redact_panic_message(&message);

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

        // SEC-14: owner-only file keeping only the newest entries.
        let written = std::panic::catch_unwind(|| append_crash_entry(&log_path, &crash_entry));
        if matches!(written, Ok(Ok(()))) {
            // 记录日志文件位置到 stderr
            eprintln!("\n[CC-Switch] Crash log saved to: {}", log_path.display());
        }

        // 同时输出到 stderr（便于开发调试）
        eprintln!("{crash_entry}");

        // 调用默认 hook
        default_hook(panic_info);
    }));
}

/// SEC-14: crash.log keeps at most this many entries...
pub(crate) const MAX_CRASH_ENTRIES: usize = 5;
/// ...and at most this many bytes.
pub(crate) const MAX_CRASH_LOG_BYTES: usize = 1024 * 1024;

/// Line that starts every crash entry (see the entry format above).
const ENTRY_HEADER: &str = "[CRASH REPORT]";

/// Split crash.log text into entries (each starting at its separator line).
pub(crate) fn split_crash_entries(text: &str) -> Vec<String> {
    let separator = "=".repeat(80);
    let marker = format!("\n{separator}\n{ENTRY_HEADER}");
    let mut starts: Vec<usize> = text.match_indices(&marker).map(|(i, _)| i).collect();
    if starts.is_empty() {
        return if text.trim().is_empty() {
            Vec::new()
        } else {
            vec![text.to_string()]
        };
    }
    if starts[0] != 0 {
        starts.insert(0, 0);
    }
    starts
        .iter()
        .enumerate()
        .map(|(i, &start)| {
            let end = starts.get(i + 1).copied().unwrap_or(text.len());
            text[start..end].to_string()
        })
        .filter(|e| !e.trim().is_empty())
        .collect()
}

/// Append `entry` to the crash log at `path`, keeping the newest
/// [`MAX_CRASH_ENTRIES`] entries within [`MAX_CRASH_LOG_BYTES`]; the file is
/// rewritten owner-only (0600 on Unix).
pub(crate) fn append_crash_entry(path: &std::path::Path, entry: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let existing = std::fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let mut entries = split_crash_entries(&existing);
    let mut entry = entry.to_string();
    if entry.len() > MAX_CRASH_LOG_BYTES {
        let mut cut = MAX_CRASH_LOG_BYTES;
        while !entry.is_char_boundary(cut) {
            cut -= 1;
        }
        entry.truncate(cut);
    }
    entries.push(entry);
    let keep_from = entries.len().saturating_sub(MAX_CRASH_ENTRIES);
    let mut entries = entries.split_off(keep_from);
    while entries.len() > 1 && entries.iter().map(String::len).sum::<usize>() > MAX_CRASH_LOG_BYTES
    {
        entries.remove(0);
    }
    let text = entries.concat();

    let tmp = path.with_extension("log.tmp");
    {
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.flush()?;
    }
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// SEC-14: the panic message as written to crash.log, secrets removed.
pub(crate) fn redact_panic_message(message: &str) -> String {
    std::panic::catch_unwind(|| crate::log_redact::redact_secrets(message))
        .unwrap_or_else(|_| "[panic message withheld]".to_string())
}

/// Path of crash.log (for the diagnostics bundle).
pub(crate) fn crash_log_path() -> PathBuf {
    get_crash_log_path()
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

    fn entry(n: usize, body: &str) -> String {
        let sep = "=".repeat(80);
        format!("\n{sep}\n{ENTRY_HEADER} #{n}\n{sep}\n{body}\n{sep}\n")
    }

    /// SEC-14: crash.log is owner-only and keeps only the newest 5 entries.
    #[test]
    fn crash_log_is_private_and_keeps_last_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.log");
        for n in 0..8 {
            append_crash_entry(&path, &entry(n, "boom")).unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let entries = split_crash_entries(&text);
        assert_eq!(entries.len(), MAX_CRASH_ENTRIES);
        assert!(entries[0].contains("#3") && entries[4].contains("#7"));
        assert!(!text.contains("#2\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    /// SEC-14: the file never exceeds 1 MB, however large the entries.
    #[test]
    fn crash_log_is_capped_in_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.log");
        let big = "b".repeat(400 * 1024);
        for n in 0..4 {
            append_crash_entry(&path, &entry(n, &big)).unwrap();
        }
        assert!(std::fs::metadata(&path).unwrap().len() as usize <= MAX_CRASH_LOG_BYTES);
        let huge = "h".repeat(3 * 1024 * 1024);
        append_crash_entry(&path, &entry(9, &huge)).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() as usize <= MAX_CRASH_LOG_BYTES);
    }

    /// SEC-14: panic messages are redacted before they reach crash.log.
    #[test]
    fn panic_messages_are_redacted() {
        let msg =
            "called unwrap on Err: Authorization: Bearer sk-ant-api03-SECRETsecretSECRET0123456789";
        let redacted = redact_panic_message(msg);
        assert!(
            !redacted.contains("SECRETsecretSECRET0123456789"),
            "{redacted}"
        );
    }
}
