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

/// crash.log 超过该大小时轮转为 crash.log.old（PLAT-07）。
const MAX_CRASH_LOG_BYTES: u64 = 1024 * 1024;

/// 下次启动时提示"上次崩溃"的标记文件（内容为崩溃摘要）。
fn crash_marker_path() -> PathBuf {
    get_app_config_dir().join("crash.pending")
}

fn rotate_crash_log_if_needed(path: &std::path::Path) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_CRASH_LOG_BYTES) {
        let _ = std::fs::rename(path, path.with_extension("log.old"));
    }
}

/// 读取并清除上次崩溃标记（每次崩溃只提示一次，PLAT-07 / PLAT-F4）。
pub fn take_last_crash() -> Option<String> {
    let marker = crash_marker_path();
    let summary = std::fs::read_to_string(&marker).ok()?;
    let _ = std::fs::remove_file(&marker);
    Some(summary)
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

/// 符号还原锚点（PLAT-07）：`#[no_mangle]` 保证未剥离的构建里有固定的符号名。
/// 崩溃日志记录每一帧相对它的偏移，ASLR 下依然有效：
/// `文件内地址 = nm 查到的锚点地址 + 偏移`，再交给 addr2line / llvm-symbolizer。
#[no_mangle]
#[inline(never)]
pub extern "C" fn cc_switch_crash_anchor() {}

pub(crate) const CRASH_ANCHOR_SYMBOL: &str = "cc_switch_crash_anchor";

/// 当前调用栈各帧相对锚点的偏移（字节，可为负）
pub(crate) fn relative_frame_offsets() -> (usize, Vec<i128>) {
    let anchor = cc_switch_crash_anchor as *const () as usize;
    let mut offsets = Vec::new();
    backtrace::trace(|frame| {
        offsets.push(frame.ip() as usize as i128 - anchor as i128);
        offsets.len() < 128
    });
    (anchor, offsets)
}

fn format_offset(offset: i128) -> String {
    if offset < 0 {
        format!("-0x{:x}", -offset)
    } else {
        format!("+0x{offset:x}")
    }
}

/// 崩溃日志中的符号还原段落；`scripts/symbolicate-crash.py` 解析这一格式。
fn symbolication_section() -> String {
    let (anchor, offsets) = relative_frame_offsets();
    let mut out = format!(
        "anchor: {CRASH_ANCHOR_SYMBOL} = 0x{anchor:x}\nversion: {}\ntarget: {}-{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS,
    );
    for (i, offset) in offsets.iter().enumerate() {
        out.push_str(&format!("frame {i}: {}\n", format_offset(*offset)));
    }
    out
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
        // 发布版剥离了符号：额外记录相对锚点的帧偏移，可用未剥离的同版本构建离线还原（PLAT-07）
        let symbolication = std::panic::catch_unwind(symbolication_section)
            .unwrap_or_else(|_| "unavailable".to_string());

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

{sub_separator}
Symbolication
{sub_separator}
{symbolication}

{separator}
"#
        );

        // 写入文件（追加模式），超过 1 MB 先轮转，避免无限增长
        rotate_crash_log_if_needed(&log_path);
        let _ = std::fs::write(
            crash_marker_path(),
            format!("[{timestamp}] {message}\n{location}"),
        );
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
    fn crash_log_rotates_past_one_megabyte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.log");
        std::fs::write(&path, vec![b'x'; 10]).unwrap();
        rotate_crash_log_if_needed(&path);
        assert!(path.exists(), "small log is kept");

        std::fs::write(&path, vec![b'x'; (MAX_CRASH_LOG_BYTES + 1) as usize]).unwrap();
        rotate_crash_log_if_needed(&path);
        assert!(!path.exists());
        assert!(dir.path().join("crash.log.old").exists());
    }

    #[test]
    #[serial_test::serial]
    fn last_crash_marker_is_reported_once() {
        let dir = tempfile::tempdir().unwrap();
        let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        std::fs::create_dir_all(get_app_config_dir()).unwrap();
        std::fs::write(crash_marker_path(), "boom").unwrap();
        assert_eq!(take_last_crash().as_deref(), Some("boom"));
        assert_eq!(take_last_crash(), None);
        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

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
}

#[cfg(test)]
mod symbolication_tests {
    #[inline(never)]
    fn plat07_marker_frame() -> String {
        let s = super::symbolication_section();
        std::hint::black_box(s)
    }

    #[test]
    fn section_lists_anchor_and_relative_frames() {
        let section = plat07_marker_frame();
        assert!(section.starts_with("anchor: cc_switch_crash_anchor = 0x"));
        let frames = section.lines().filter(|l| l.starts_with("frame ")).count();
        assert!(frames > 3, "{section}");
        assert!(section
            .lines()
            .filter(|l| l.starts_with("frame "))
            .all(|l| l.contains(": +0x") || l.contains(": -0x")));
        // Lets scripts/symbolicate-crash.py be checked end to end against this test binary.
        if let Ok(out) = std::env::var("CC_SWITCH_SYMBOLICATION_OUT") {
            std::fs::write(
                out,
                format!("[CRASH REPORT] test\nMessage: plat07\n{section}"),
            )
            .unwrap();
        }
    }

    #[test]
    fn offsets_are_signed_hex() {
        assert_eq!(super::format_offset(0x10), "+0x10");
        assert_eq!(super::format_offset(-0x10), "-0x10");
    }
}
