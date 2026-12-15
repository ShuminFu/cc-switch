//! 子进程辅助：带截止时间的 `output()`，以及 Windows 下隐藏控制台窗口的标志。
//!
//! GUI 进程里调用外部 CLI（`security`、`codex`、工具的 `--version` 与安装脚本等）时，
//! 子进程可能因为授权弹窗、首次运行/更新提示而永远不退出。这里统一提供“超时即杀”的
//! 执行方式：超时会杀掉整个进程树，而不只是直接子进程（CCS-299）。

use std::io::{self, Read};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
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

/// Why [`output_with_deadline`] returned no output.
#[derive(Debug)]
pub enum DeadlineError {
    /// The command could not be started or waited on.
    Io(io::Error),
    /// The deadline passed; the command and everything it started were killed.
    TimedOut,
}

/// Run `cmd` like `Command::output()`, but give up after `timeout`: the
/// process and everything it started (on Unix its whole process group, on
/// Windows its process tree) is killed and [`DeadlineError::TimedOut`] is
/// returned. Output is read only until the deadline as well: when the process
/// exits but something it left running in the background keeps the pipes
/// open, that process group is killed at the deadline and the output read so
/// far is returned.
///
/// stdin is null, so the command never waits for input. This blocks: call it
/// from `spawn_blocking` in async code.
pub fn output_with_deadline(cmd: &mut Command, timeout: Duration) -> Result<Output, DeadlineError> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // A session of its own: the child leads a new process group, so the
        // whole tree can be killed, and has no controlling terminal. In a mere
        // background process group, an interactive shell (`$SHELL -lic`)
        // stops itself with SIGTTIN when the app runs under a terminal
        // (`tauri dev`, a terminal launch, `cargo test`).
        // SAFETY: setsid() is async-signal-safe and touches no Rust state.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(DeadlineError::Io)?;

    let stdout = PipeReader::spawn(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let stderr = PipeReader::spawn(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                kill_process_tree(&mut child);
                let _ = child.wait();
                // Reader threads finish once the killed processes close the pipes.
                return Err(DeadlineError::TimedOut);
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                kill_process_tree(&mut child);
                let _ = child.wait();
                return Err(DeadlineError::Io(e));
            }
        }
    };
    // A background process the child started can hold the pipes open after
    // the child exited, and the caller may hold a lock while it waits: read
    // until the deadline, then kill what is left of the process group.
    if !(stdout.wait_for_eof(deadline) && stderr.wait_for_eof(deadline)) {
        log::warn!("a process left running by a command kept its output open; killing it");
        kill_process_tree(&mut child);
        let grace = Instant::now() + Duration::from_millis(500);
        stdout.wait_for_eof(grace);
        stderr.wait_for_eof(grace);
    }
    Ok(Output {
        status,
        stdout: stdout.take(),
        stderr: stderr.take(),
    })
}

/// Reads a child's pipe on its own thread. The bytes read so far can be taken
/// at any time, so a pipe that never closes cannot block the caller.
struct PipeReader {
    buf: Arc<Mutex<Vec<u8>>>,
    eof: mpsc::Receiver<()>,
}

impl PipeReader {
    fn spawn(pipe: Option<Box<dyn Read + Send>>) -> Self {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (eof_tx, eof) = mpsc::channel();
        let shared = buf.clone();
        thread::spawn(move || {
            if let Some(mut pipe) = pipe {
                let mut chunk = [0u8; 8192];
                loop {
                    match pipe.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => shared
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .extend_from_slice(&chunk[..n]),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
            }
            let _ = eof_tx.send(());
        });
        Self { buf, eof }
    }

    /// Wait until the pipe is closed or `deadline` passes; `true` when closed.
    fn wait_for_eof(&self, deadline: Instant) -> bool {
        let remaining = deadline.saturating_duration_since(Instant::now());
        !matches!(
            self.eof.recv_timeout(remaining),
            Err(RecvTimeoutError::Timeout)
        )
    }

    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.buf.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn kill_process_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        // The child leads its own session and process group (setsid above).
        let _ = Command::new("kill")
            .args(["-9", "--", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(target_os = "windows")]
    {
        let mut taskkill = Command::new("taskkill");
        taskkill.args(["/PID", &child.id().to_string(), "/T", "/F"]);
        let _ = hide_console_window(&mut taskkill)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::test_support::wait_until_gone;

    #[test]
    fn fast_command_returns_output() {
        let out = output_with_deadline(
            Command::new("sh").args(["-c", "printf hello; printf err >&2; exit 3"]),
            Duration::from_secs(5),
        )
        .expect("finished before deadline");
        assert_eq!(out.stdout, b"hello");
        assert_eq!(out.stderr, b"err");
        assert_eq!(out.status.code(), Some(3));
    }

    /// CCS-299: a timed-out command's grandchildren die with it (the npm
    /// `codex` launcher runs the native binary as a child), and the call
    /// returns right after the deadline.
    #[test]
    fn timed_out_command_kills_its_grandchildren_and_returns_promptly() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pids");
        let script = format!("sleep 60 & echo \"$$ $!\" > '{}'; wait", pid_file.display());
        let timeout = Duration::from_millis(500);
        let started = Instant::now();
        let result = output_with_deadline(Command::new("sh").arg("-c").arg(script), timeout);
        let elapsed = started.elapsed();

        assert!(matches!(result, Err(DeadlineError::TimedOut)), "{result:?}");
        assert!(elapsed < timeout + Duration::from_secs(1), "{elapsed:?}");
        let pids = std::fs::read_to_string(&pid_file).unwrap();
        let (shell, grandchild) = pids.trim().split_once(' ').expect("two pids");
        assert!(wait_until_gone(shell), "the command must be killed");
        assert!(
            wait_until_gone(grandchild),
            "the command's sleeping child must be killed"
        );
    }

    /// CCS-261 follow-up: a command that exits while a process it started in
    /// the background still holds its stdout returns at the deadline with its
    /// output, and that process is killed.
    #[test]
    fn background_process_holding_the_output_is_killed_at_the_deadline() {
        let started = Instant::now();
        let output = output_with_deadline(
            Command::new("sh").arg("-c").arg("sleep 60 & echo $!"),
            Duration::from_millis(500),
        )
        .expect("the command itself finished");
        let elapsed = started.elapsed();

        assert!(output.status.success(), "{output:?}");
        assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
        let pid = String::from_utf8_lossy(&output.stdout).trim().to_string();
        assert!(pid.parse::<u32>().is_ok(), "{output:?}");
        assert!(wait_until_gone(&pid), "the background sleep must be killed");
    }

    #[test]
    fn missing_program_is_an_io_error() {
        let result = output_with_deadline(
            &mut Command::new("/nonexistent/definitely-not-a-program"),
            Duration::from_secs(1),
        );
        assert!(matches!(result, Err(DeadlineError::Io(_))), "{result:?}");
    }
}
