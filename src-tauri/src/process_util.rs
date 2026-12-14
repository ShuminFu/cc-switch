//! 子进程辅助：带截止时间的 `output()`，以及 Windows 下隐藏控制台窗口的标志。
//!
//! GUI 进程里调用外部 CLI（`security`、`codex` 等）时，子进程可能因为
//! 授权弹窗、首次运行/更新提示而永远不退出。这里统一提供“超时即杀”的执行方式。

// 目前仅 macOS 钥匙串读取在用，其他平台上的调用方随后接入。
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::io::{self, Read};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Windows `CREATE_NO_WINDOW`：GUI 子系统应用启动控制台程序时不弹出黑框。
#[cfg(target_os = "windows")]
pub const CREATE_NO_WINDOW: u32 = 0x08000000;

/// 在 Windows 上为命令设置 `CREATE_NO_WINDOW`，其他平台不做任何事。
pub fn hide_console_window(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// 运行命令并收集输出；超过 `timeout` 仍未退出时杀掉子进程并返回 `Ok(None)`。
///
/// stdin 固定为 null（避免子进程等待交互输入），stdout/stderr 由后台线程读取，
/// 防止管道写满导致死锁。这是阻塞调用：在 async 上下文中请放进 `spawn_blocking`。
pub fn output_with_deadline(mut cmd: Command, timeout: Duration) -> io::Result<Option<Output>> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;

    let stdout_reader = child.stdout.take().map(spawn_reader);
    let stderr_reader = child.stderr.take().map(spawn_reader);

    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            let stdout = stdout_reader
                .map(|h| h.join().unwrap_or_default())
                .unwrap_or_default();
            let stderr = stderr_reader
                .map(|h| h.join().unwrap_or_default())
                .unwrap_or_default();
            return Ok(Some(Output {
                status,
                stdout,
                stderr,
            }));
        }
        let now = Instant::now();
        if now >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            // 读线程不 join：若孙进程仍持有管道，join 会再次阻塞。
            return Ok(None);
        }
        thread::sleep((deadline - now).min(Duration::from_millis(20)));
    }
}

fn spawn_reader<R: Read + Send + 'static>(mut source: R) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = source.read_to_end(&mut buf);
        buf
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn fast_command_returns_output() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "printf hello; printf err >&2; exit 3"]);
        let out = output_with_deadline(cmd, Duration::from_secs(5))
            .expect("spawn")
            .expect("finished before deadline");
        assert_eq!(out.stdout, b"hello");
        assert_eq!(out.stderr, b"err");
        assert_eq!(out.status.code(), Some(3));
    }

    #[test]
    fn slow_command_is_killed_at_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let mut cmd = Command::new("sh");
        cmd.args([
            "-c",
            &format!("echo $$ > '{}'; exec sleep 10", pid_file.display()),
        ]);
        let started = Instant::now();
        let out = output_with_deadline(cmd, Duration::from_millis(300)).expect("spawn");
        assert!(out.is_none(), "slow command must time out");
        assert!(started.elapsed() < Duration::from_secs(3));

        let pid = std::fs::read_to_string(&pid_file).unwrap();
        let alive = Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(!alive, "timed-out child must be killed and reaped");
    }

    #[test]
    fn missing_program_is_an_io_error() {
        let cmd = Command::new("/nonexistent/definitely-not-a-program");
        assert!(output_with_deadline(cmd, Duration::from_secs(1)).is_err());
    }
}
