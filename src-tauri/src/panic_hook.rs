//! Panic Hook 模块
//!
//! 在应用崩溃时捕获 panic 信息并记录到 `<app_config_dir>/crash.log` 文件中（默认 `~/.cc-switch/crash.log`）。
//! 便于用户和开发者诊断闪退问题。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

/// 应用版本号（从 Cargo.toml 读取）
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const CRASH_LOG_MAX_SIZE: u64 = 5 * 1024 * 1024;
const CRASH_LOG_ARCHIVES_TO_KEEP: usize = 2;

static APP_CONFIG_DIR: OnceLock<PathBuf> = OnceLock::new();
static CRASH_LOG_LOCK: Mutex<()> = Mutex::new(());

pub fn init_app_config_dir(dir: PathBuf) {
    let _ = APP_CONFIG_DIR.set(dir);
}

/// 获取默认应用配置目录（不会 panic）
fn default_app_config_dir() -> PathBuf {
    crate::config::get_home_dir().join(".cc-switch")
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

fn rotated_crash_log_path(path: &Path, index: usize) -> PathBuf {
    let mut rotated = path.as_os_str().to_os_string();
    rotated.push(format!(".{index}"));
    PathBuf::from(rotated)
}

/// Rotate `path` when appending `incoming` more bytes would make it larger
/// than `max_size`, so crash.log never exceeds the cap (CCS-095).
fn rotate_crash_log_if_needed_with_limit(
    path: &Path,
    incoming: u64,
    max_size: u64,
    archives_to_keep: usize,
) -> std::io::Result<()> {
    let size = match fs::metadata(path) {
        Ok(metadata) => metadata.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if size == 0 || size.saturating_add(incoming) <= max_size {
        return Ok(());
    }
    if archives_to_keep == 0 {
        // No archives wanted: start over instead of growing past the cap.
        return fs::remove_file(path);
    }

    for index in (1..=archives_to_keep).rev() {
        let source = if index == 1 {
            path.to_path_buf()
        } else {
            rotated_crash_log_path(path, index - 1)
        };
        if !source.exists() {
            continue;
        }

        let destination = rotated_crash_log_path(path, index);
        if destination.exists() {
            fs::remove_file(&destination)?;
        }
        fs::rename(source, destination)?;
    }

    Ok(())
}

/// Cut `entry` to at most `max_size` bytes (on a char boundary), so even a
/// single huge report cannot push crash.log past the cap.
fn cap_crash_entry(entry: &str, max_size: u64) -> &str {
    let max = usize::try_from(max_size).unwrap_or(usize::MAX);
    if entry.len() <= max {
        return entry;
    }
    let mut end = max;
    while end > 0 && !entry.is_char_boundary(end) {
        end -= 1;
    }
    &entry[..end]
}

/// Append one report to crash.log, rotating first so the file stays within
/// `max_size` bytes.
fn append_crash_entry_with_limit(
    path: &Path,
    entry: &str,
    max_size: u64,
    archives_to_keep: usize,
) -> std::io::Result<()> {
    let entry = cap_crash_entry(entry, max_size);
    rotate_crash_log_if_needed_with_limit(path, entry.len() as u64, max_size, archives_to_keep)?;
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(entry.as_bytes())?;
    file.flush()
}

fn append_crash_entry(path: &Path, entry: &str) -> std::io::Result<()> {
    append_crash_entry_with_limit(path, entry, CRASH_LOG_MAX_SIZE, CRASH_LOG_ARCHIVES_TO_KEEP)
}

/// Longest panic message copied into cc-switch.log; the full text is in
/// crash.log.
const PANIC_LOG_MESSAGE_MAX_CHARS: usize = 500;

/// The ERROR line written to cc-switch.log for a panic (CCS-095), so the app
/// log shows where and in which thread it happened next to the surrounding
/// log lines.
fn panic_log_line(thread_name: &str, location: &str, message: &str, crash_log: &Path) -> String {
    let mut short: String = message.chars().take(PANIC_LOG_MESSAGE_MAX_CHARS).collect();
    if short.len() < message.len() {
        short.push('…');
    }
    format!(
        "[PANIC] thread '{thread_name}' panicked at {location}: {short} (backtrace in {})",
        crash_log.display()
    )
}

/// How long the panic hook waits for the app logger before it moves on.
///
/// Normally the logging thread finishes in well under a millisecond and the
/// hook returns as soon as it does, so this bound only matters when the logger
/// cannot make progress, i.e. the panic started inside the logger while it
/// held its lock. It is kept well above scheduler noise on a loaded machine so
/// a slow but healthy logger still gets the line written before the process
/// may exit (review B29).
const PANIC_LOG_TIMEOUT: Duration = Duration::from_secs(5);

thread_local! {
    /// Set while this thread runs the panic hook or is the hook's logging
    /// thread, so a panic raised from inside the logger never calls the
    /// logger again on the same thread.
    static IN_PANIC_LOG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Write `line` to the app log without risking a hang on the panicking
/// thread. The logger (fern via tauri-plugin-log) holds a std Mutex while it
/// formats a record; if the panic started inside the logger, logging again
/// on this thread would lock that Mutex a second time and deadlock. The line
/// is therefore written from a short-lived thread, and the hook waits at most
/// `timeout` for it (review B27, CCS-095). The caller skips this when the
/// hook is re-entered on a thread that is already logging a panic.
fn log_panic_line_bounded(line: String, timeout: Duration) -> bool {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("panic-log".into())
        .spawn(move || {
            IN_PANIC_LOG.with(|flag| flag.set(true));
            log::error!("{line}");
            let _ = tx.send(());
        });
    if spawned.is_err() {
        return false;
    }
    rx.recv_timeout(timeout).is_ok()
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
    // The backtrace is captured with `Backtrace::force_capture`, which ignores
    // RUST_BACKTRACE. The variable is deliberately not set: it would be
    // inherited by every process the app spawns (Claude/Codex CLIs,
    // terminals, installers) and make them print backtraces (CCS-095).
    let default_hook = panic::take_hook();

    panic::set_hook(Box::new(move |panic_info| {
        // A panic inside the hook's own logging thread, or a nested panic
        // while this thread is already in the hook, skips the app logger.
        let reentered = IN_PANIC_LOG.with(|flag| flag.replace(true));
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

        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed").to_string();
        let short_location = panic_info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown location".to_string());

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
[PANIC] {timestamp} in thread '{thread_name}'
A panic in a background thread or task may not have closed the app.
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

        // 将 size check、轮转和追加合成同一个临界区，避免多线程同时 panic
        // 时两个 hook 竞争 rename 而丢失归档。
        let crash_log_guard = CRASH_LOG_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let saved = append_crash_entry(&log_path, &crash_entry).is_ok();
        drop(crash_log_guard);

        // A marker in cc-switch.log, after crash.log is safely written.
        if !reentered {
            log_panic_line_bounded(
                panic_log_line(&thread_name, &short_location, &message, &log_path),
                PANIC_LOG_TIMEOUT,
            );
        }

        if saved {
            eprintln!("\n[CC-Switch] Crash log saved to: {}", log_path.display());
        }

        // 同时输出到 stderr（便于开发调试）
        eprintln!("{crash_entry}");

        // 调用默认 hook
        default_hook(panic_info);
        if !reentered {
            IN_PANIC_LOG.with(|flag| flag.set(false));
        }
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
    fn crash_log_rotation_keeps_bounded_archives() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.log");

        fs::write(&path, b"first").unwrap();
        rotate_crash_log_if_needed_with_limit(&path, 0, 4, 2).unwrap();
        assert!(!path.exists());
        assert_eq!(
            fs::read(rotated_crash_log_path(&path, 1)).unwrap(),
            b"first"
        );

        fs::write(&path, b"second").unwrap();
        rotate_crash_log_if_needed_with_limit(&path, 0, 4, 2).unwrap();
        assert_eq!(
            fs::read(rotated_crash_log_path(&path, 1)).unwrap(),
            b"second"
        );
        assert_eq!(
            fs::read(rotated_crash_log_path(&path, 2)).unwrap(),
            b"first"
        );

        fs::write(&path, b"third").unwrap();
        rotate_crash_log_if_needed_with_limit(&path, 0, 4, 2).unwrap();
        assert_eq!(
            fs::read(rotated_crash_log_path(&path, 1)).unwrap(),
            b"third"
        );
        assert_eq!(
            fs::read(rotated_crash_log_path(&path, 2)).unwrap(),
            b"second"
        );
        assert!(!rotated_crash_log_path(&path, 3).exists());
    }

    #[test]
    fn crash_log_never_exceeds_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.log");
        let max = 100;
        let entry = "x".repeat(30);
        for _ in 0..20 {
            append_crash_entry_with_limit(&path, &entry, max, 2).unwrap();
            assert!(fs::metadata(&path).unwrap().len() <= max);
        }
        // Three entries fit (90 bytes); the fourth starts a new file.
        assert_eq!(fs::metadata(&path).unwrap().len() % 30, 0);
        assert!(rotated_crash_log_path(&path, 1).exists());
        assert!(
            fs::metadata(rotated_crash_log_path(&path, 1))
                .unwrap()
                .len()
                <= max
        );
        assert!(!rotated_crash_log_path(&path, 3).exists());

        // A single report larger than the cap is cut to it.
        let huge = "é".repeat(200); // 400 bytes
        append_crash_entry_with_limit(&path, &huge, max, 2).unwrap();
        let len = fs::metadata(&path).unwrap().len();
        assert!(len <= max, "len {len}");
        assert!(fs::read_to_string(&path).is_ok(), "cut on a char boundary");
    }

    #[test]
    fn panic_log_line_names_thread_and_location() {
        let line = panic_log_line(
            "tokio-runtime-worker",
            "src/proxy/server.rs:10:5",
            "boom",
            Path::new("/tmp/crash.log"),
        );
        assert!(line.starts_with(
            "[PANIC] thread 'tokio-runtime-worker' panicked at src/proxy/server.rs:10:5: boom"
        ));
        assert!(line.contains("crash.log"));
        let long = panic_log_line("t", "l", &"m".repeat(2000), Path::new("c"));
        assert!(long.chars().count() < 700);
    }

    const PROBE_ENV: &str = "CC_SWITCH_PANIC_HOOK_PROBE_DIR";
    /// Milliseconds the probe child's logger sleeps per record, to stand in
    /// for a slow logger on a loaded machine.
    const PROBE_LOG_DELAY_ENV: &str = "CC_SWITCH_PANIC_HOOK_PROBE_LOG_DELAY_MS";

    /// Runs only in a child process started by `panic_hook_end_to_end`: the
    /// panic hook and logger are process-global, so they are installed in a
    /// separate process instead of the shared test binary.
    #[test]
    fn panic_hook_probe_child() {
        let Some(dir) = std::env::var_os(PROBE_ENV).map(PathBuf::from) else {
            return;
        };
        struct Capture(Mutex<Vec<String>>, Duration);
        impl log::Log for Capture {
            fn enabled(&self, _: &log::Metadata) -> bool {
                true
            }
            fn log(&self, record: &log::Record) {
                std::thread::sleep(self.1);
                self.0
                    .lock()
                    .unwrap()
                    .push(format!("{} {}", record.level(), record.args()));
            }
            fn flush(&self) {}
        }
        static CAPTURE: OnceLock<Capture> = OnceLock::new();
        let delay = std::env::var(PROBE_LOG_DELAY_ENV)
            .ok()
            .and_then(|ms| ms.parse().ok())
            .map(Duration::from_millis)
            .unwrap_or_default();
        let capture = CAPTURE.get_or_init(|| Capture(Mutex::new(Vec::new()), delay));
        log::set_logger(capture).unwrap();
        log::set_max_level(log::LevelFilter::Info);

        init_app_config_dir(dir.clone());
        setup_panic_hook();
        let joined = std::thread::Builder::new()
            .name("probe-worker".into())
            .spawn(|| panic!("probe panic"))
            .unwrap()
            .join();
        assert!(joined.is_err());

        let records = capture.0.lock().unwrap().join("\n");
        let env = match std::env::var_os("RUST_BACKTRACE") {
            Some(value) => format!("set:{}", value.to_string_lossy()),
            None => "unset".to_string(),
        };
        fs::write(dir.join("probe.txt"), format!("{env}\n{records}")).unwrap();
    }

    /// Run `panic_hook_probe_child` in a child process and return its
    /// RUST_BACKTRACE state, the log records it captured, and the temp dir.
    fn run_panic_hook_probe(log_delay_ms: u64) -> (String, String, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "panic_hook::tests::panic_hook_probe_child",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(PROBE_ENV, dir.path())
            .env(PROBE_LOG_DELAY_ENV, log_delay_ms.to_string())
            .env_remove("RUST_BACKTRACE")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());

        let probe = fs::read_to_string(dir.path().join("probe.txt")).unwrap();
        let (env, records) = probe.split_once('\n').unwrap();
        (env.to_string(), records.to_string(), dir)
    }

    fn has_probe_panic_line(records: &str) -> bool {
        records.lines().any(|line| {
            line.starts_with("ERROR [PANIC] thread 'probe-worker' panicked at")
                && line.contains("probe panic")
        })
    }

    #[test]
    fn panic_hook_end_to_end() {
        let (env, records, dir) = run_panic_hook_probe(0);
        // Children the app spawns would inherit an app-set RUST_BACKTRACE.
        assert_eq!(env, "unset");
        assert!(has_probe_panic_line(&records), "{records}");

        let crash = fs::read_to_string(dir.path().join("crash.log")).unwrap();
        assert!(crash.contains("[PANIC] "), "{crash}");
        assert!(crash.contains("in thread 'probe-worker'"));
        assert!(crash.contains("Message: probe panic"));
        assert!(!crash.contains("[CRASH REPORT]"));
    }

    /// A healthy logger that takes longer than scheduler noise (a loaded CI
    /// runner) still gets the app-log line written before the hook returns
    /// (review B29).
    #[test]
    fn panic_hook_waits_for_a_slow_logger() {
        let (_, records, _dir) = run_panic_hook_probe(1500);
        assert!(has_probe_panic_line(&records), "{records}");
    }

    const DEADLOCK_PROBE_ENV: &str = "CC_SWITCH_PANIC_HOOK_DEADLOCK_PROBE_DIR";

    /// Child of `panic_hook_survives_a_panic_inside_the_logger`: a log
    /// argument's Display impl panics while the logger holds its Mutex, as
    /// fern does while it formats a record.
    #[test]
    fn panic_hook_logger_deadlock_probe_child() {
        let Some(dir) = std::env::var_os(DEADLOCK_PROBE_ENV).map(PathBuf::from) else {
            return;
        };
        struct LockingLogger(Mutex<Vec<String>>);
        impl log::Log for LockingLogger {
            fn enabled(&self, _: &log::Metadata) -> bool {
                true
            }
            fn log(&self, record: &log::Record) {
                let mut lines = self.0.lock().unwrap_or_else(|p| p.into_inner());
                // Formats while the lock is held.
                lines.push(format!("{} {}", record.level(), record.args()));
            }
            fn flush(&self) {}
        }
        struct Bomb;
        impl std::fmt::Display for Bomb {
            fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                panic!("display bomb")
            }
        }
        static LOGGER: OnceLock<LockingLogger> = OnceLock::new();
        let logger = LOGGER.get_or_init(|| LockingLogger(Mutex::new(Vec::new())));
        log::set_logger(logger).unwrap();
        log::set_max_level(log::LevelFilter::Info);

        init_app_config_dir(dir.clone());
        setup_panic_hook();
        let joined = std::thread::Builder::new()
            .name("bomb-worker".into())
            .spawn(|| log::error!("value: {}", Bomb))
            .unwrap()
            .join();
        assert!(joined.is_err());
        fs::write(dir.join("survived.txt"), b"ok").unwrap();
    }

    #[test]
    fn panic_hook_survives_a_panic_inside_the_logger() {
        let dir = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "panic_hook::tests::panic_hook_logger_deadlock_probe_child",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(DEADLOCK_PROBE_ENV, dir.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let status = status.expect("the child hung in the panic hook");
        assert!(status.success(), "{status:?}");
        assert!(dir.path().join("survived.txt").exists());
        let crash = fs::read_to_string(dir.path().join("crash.log")).unwrap();
        assert!(crash.contains("Message: display bomb"), "{crash}");
    }
}
