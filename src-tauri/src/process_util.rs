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

/// How long a finished command's output is still read when something it left
/// running in the background keeps the pipes open (never past the deadline).
const OUTPUT_GRACE_AFTER_EXIT: Duration = Duration::from_secs(2);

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
/// Windows its job object, or the process tree `taskkill /T` finds when the
/// process could not join a job) is killed and [`DeadlineError::TimedOut`] is
/// returned. When the process exits but something it left running in the
/// background keeps the pipes open, the output is read for
/// [`OUTPUT_GRACE_AFTER_EXIT`] more (at most until the deadline), then what is
/// left is killed and the output read so far is returned.
///
/// stdin is null, so the command never waits for input. This blocks: call it
/// from `spawn_blocking` in async code.
pub fn output_with_deadline(cmd: &mut Command, timeout: Duration) -> Result<Output, DeadlineError> {
    output_with_deadline_and_grace(cmd, timeout, OUTPUT_GRACE_AFTER_EXIT)
}

/// [`output_with_deadline`] with the grace after exit as a parameter, so a test
/// can have the deadline end the wait and still give the command seconds to
/// start.
fn output_with_deadline_and_grace(
    cmd: &mut Command,
    timeout: Duration,
    grace: Duration,
) -> Result<Output, DeadlineError> {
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
    let tree = ProcessTree::new(&child);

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
                tree.kill(&mut child);
                let _ = child.wait();
                // Reader threads finish once the killed processes close the pipes.
                return Err(DeadlineError::TimedOut);
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                tree.kill(&mut child);
                let _ = child.wait();
                return Err(DeadlineError::Io(e));
            }
        }
    };
    // A background process the child started can hold the pipes open after
    // the child exited, and the caller may hold a lock while it waits: read
    // for a short grace only, then kill what is left.
    let read_until = deadline.min(Instant::now() + grace);
    if !(stdout.wait_for_eof(read_until) && stderr.wait_for_eof(read_until)) {
        log::warn!("a process left running by a command kept its output open; killing it");
        tree.kill_leftovers();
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

/// The child and everything it starts, killable together: on Unix the process
/// group the child leads (`setsid` above), on Windows a job object or, when the
/// child could not join one, the process tree `taskkill /T` finds while the
/// child runs.
struct ProcessTree {
    /// The child's PID, which is also its process group ID on Unix.
    pid: u32,
    #[cfg(windows)]
    job: Option<job::Job>,
}

impl ProcessTree {
    fn new(child: &Child) -> Self {
        Self {
            pid: child.id(),
            #[cfg(windows)]
            job: job::Job::adopt(child),
        }
    }

    /// Kill the child and everything it started. The child has not been
    /// reaped yet, so its PID (and on Unix its process group ID) is still its.
    fn kill(&self, child: &mut Child) {
        #[cfg(unix)]
        {
            // SAFETY: kill(2) on the child's own process group.
            unsafe { libc::kill(-(self.pid as libc::pid_t), libc::SIGKILL) };
        }
        #[cfg(windows)]
        {
            match &self.job {
                // Everything the child started after it joined the job. A
                // process it started in the moment between `spawn` and
                // `AssignProcessToJobObject` is not in the job and survives;
                // that gap is accepted. No tree walk on top: `taskkill /T`
                // finds descendants by their recorded parent PID, which
                // Windows reuses, so it can kill an unrelated process whose
                // dead parent had a recycled PID (CCS-299 follow-up).
                Some(job) => job.terminate(),
                None => taskkill_tree(self.pid),
            }
        }
        let _ = child.kill();
    }

    /// Kill what the child left running after it exited and was reaped.
    fn kill_leftovers(&self) {
        #[cfg(unix)]
        {
            // The group ID is the reaped child's PID. A group with members
            // left keeps that number taken, but once its last member exits the
            // system may hand the number out again, so signal only while a
            // group of that ID still exists. A process that moved to a group of
            // its own (a daemon) is not reached, and the output reader threads
            // then end only when it closes the pipes.
            let pgid = -(self.pid as libc::pid_t);
            // SAFETY: kill(2); signal 0 only checks that the group exists.
            unsafe {
                if libc::kill(pgid, 0) == 0 {
                    libc::kill(pgid, libc::SIGKILL);
                }
            }
        }
        #[cfg(windows)]
        {
            // The job holds exactly what the child started. Without one there
            // is nothing safe to do: `taskkill /T` walks the tree from a
            // running root only, so what the child left behind keeps running
            // and the output reader threads end only when it exits.
            if let Some(job) = &self.job {
                job.terminate();
            }
        }
    }
}

/// How long a timeout waits for `taskkill` before it goes on without it.
#[cfg(windows)]
const TASKKILL_WAIT: Duration = Duration::from_secs(3);

/// `taskkill /T /F` on `pid`, for a child that is in no job. The wait for it
/// is bounded: a slow taskkill on a loaded machine must not hold up the
/// caller, which may hold the switch or sync lock.
#[cfg(windows)]
fn taskkill_tree(pid: u32) {
    let mut taskkill = Command::new("taskkill");
    taskkill.args(["/PID", &pid.to_string(), "/T", "/F"]);
    run_with_bounded_wait(hide_console_window(&mut taskkill), TASKKILL_WAIT);
}

/// Run `cmd` without input or output and wait at most `limit` for it; if it
/// is still running then, kill it and go on. `true` when it exited in time.
#[cfg(any(windows, test))]
fn run_with_bounded_wait(cmd: &mut Command, limit: Duration) -> bool {
    let spawned = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => {
            log::warn!("{:?} could not start: {e}", cmd.get_program());
            return false;
        }
    };
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            Ok(None) | Err(_) => break,
        }
    }
    log::warn!(
        "{:?} did not finish within {limit:?}; going on without it",
        cmd.get_program()
    );
    let _ = child.kill();
    // Reaped on Unix, where only the tests run this; SIGKILL ends it at once.
    // On Windows nothing waits: the handle is just closed.
    #[cfg(unix)]
    let _ = child.wait();
    false
}

#[cfg(windows)]
mod job {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Child;

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject,
    };

    /// An unnamed job object holding a child process and every process it
    /// starts afterwards (they inherit the job). Closing the handle does not
    /// kill them: only [`Job::terminate`] does.
    ///
    /// The job does not allow breakaway (no `JOB_OBJECT_LIMIT_BREAKAWAY_OK`):
    /// the deadline is there for commands that hang, and nothing they start
    /// may outlive it. That is stricter than Unix, where a daemon that leaves
    /// the process group survives. A program asking for
    /// `CREATE_BREAKAWAY_FROM_JOB` gets `ERROR_ACCESS_DENIED` from
    /// `CreateProcess`, as under any job that does not allow breakaway, so
    /// programs do not count on it (Node's libuv leaves the flag out of its
    /// detached spawns for that reason); the version probes and CLI helpers
    /// run here have no reason to start anything that lasts.
    pub(super) struct Job(OwnedHandle);

    impl Job {
        /// `None` when no job could be created or the child could not join it.
        /// A process the child started before it joined is not in the job.
        pub(super) fn adopt(child: &Child) -> Option<Self> {
            // SAFETY: default security attributes and no name.
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                log::warn!(
                    "CreateJobObjectW failed: {}",
                    std::io::Error::last_os_error()
                );
                return None;
            }
            // SAFETY: `raw` is a valid job handle that nothing else owns.
            let job = unsafe { OwnedHandle::from_raw_handle(raw) };
            // SAFETY: both handles are valid for the duration of the call.
            let joined =
                unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) };
            if joined == 0 {
                log::warn!(
                    "AssignProcessToJobObject failed: {}",
                    std::io::Error::last_os_error()
                );
                return None;
            }
            Some(Self(job))
        }

        /// Kill every process in the job.
        pub(super) fn terminate(&self) {
            // SAFETY: the handle stays valid while `self` lives.
            if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
                log::warn!(
                    "TerminateJobObject failed: {}",
                    std::io::Error::last_os_error()
                );
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::test_support::{wait_until_gone, SHELL_START_DEADLINE};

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
        // Time for a busy machine to start the shell, so the file is written
        // before the deadline kills it.
        let timeout = SHELL_START_DEADLINE;
        let started = Instant::now();
        let result = output_with_deadline(Command::new("sh").arg("-c").arg(script), timeout);
        let elapsed = started.elapsed();

        assert!(matches!(result, Err(DeadlineError::TimedOut)), "{result:?}");
        // At the deadline, long before the sleep holding the output would end.
        assert!(elapsed < timeout + Duration::from_secs(10), "{elapsed:?}");
        let pids = std::fs::read_to_string(&pid_file).unwrap_or_else(|e| {
            panic!("the shell did not write its pids within the {timeout:?} deadline ({e})")
        });
        let (shell, grandchild) = pids
            .trim()
            .split_once(' ')
            .unwrap_or_else(|| panic!("two pids expected: {pids:?}"));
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
        let timeout = SHELL_START_DEADLINE;
        let started = Instant::now();
        // The grace outlasts the sleep, so only the deadline can end the wait;
        // the shell has until the deadline to start and exit.
        let output = output_with_deadline_and_grace(
            Command::new("sh").arg("-c").arg("sleep 60 & echo $!"),
            timeout,
            Duration::from_secs(120),
        )
        .expect("the command itself finished");
        let elapsed = started.elapsed();

        assert!(output.status.success(), "{output:?}");
        assert!(elapsed < timeout + Duration::from_secs(10), "{elapsed:?}");
        let pid = String::from_utf8_lossy(&output.stdout).trim().to_string();
        assert!(pid.parse::<u32>().is_ok(), "{output:?}");
        assert!(wait_until_gone(&pid), "the background sleep must be killed");
    }

    /// CCS-261/299 follow-up: once the command has exited, a background
    /// process holding its output delays the call by the short grace only,
    /// not until a long deadline, and is killed.
    #[test]
    fn exited_command_returns_after_a_short_grace_despite_a_long_timeout() {
        let started = Instant::now();
        let output = output_with_deadline(
            Command::new("sh").arg("-c").arg("sleep 60 & echo $!"),
            Duration::from_secs(30),
        )
        .expect("the command itself finished");
        let elapsed = started.elapsed();

        assert!(output.status.success(), "{output:?}");
        // The grace plus time for a busy machine, far below the deadline.
        assert!(
            elapsed < OUTPUT_GRACE_AFTER_EXIT + Duration::from_secs(10),
            "{elapsed:?}"
        );
        let pid = String::from_utf8_lossy(&output.stdout).trim().to_string();
        assert!(pid.parse::<u32>().is_ok(), "{output:?}");
        assert!(wait_until_gone(&pid), "the background sleep must be killed");
    }

    /// CCS-299 follow-up: the helper that runs `taskkill` on a Windows timeout
    /// waits for a command that finishes, but kills one that outlasts its
    /// limit and returns, so a hanging helper cannot hold up the caller.
    #[test]
    fn bounded_wait_kills_a_command_that_outlasts_its_limit() {
        assert!(run_with_bounded_wait(
            Command::new("sh").args(["-c", "exit 0"]),
            SHELL_START_DEADLINE
        ));

        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let script = format!("echo $$ > '{}'; exec sleep 60", pid_file.display());
        // Time for a busy machine to start the shell, so the file is written
        // before the limit kills it.
        let limit = SHELL_START_DEADLINE;
        let started = Instant::now();
        let finished = run_with_bounded_wait(Command::new("sh").arg("-c").arg(script), limit);
        let elapsed = started.elapsed();

        assert!(!finished, "the sleep cannot finish within {limit:?}");
        assert!(elapsed < limit + Duration::from_secs(10), "{elapsed:?}");
        let pid = std::fs::read_to_string(&pid_file).unwrap_or_else(|e| {
            panic!("the shell did not write its pid within the {limit:?} limit ({e})")
        });
        assert!(wait_until_gone(pid.trim()), "the command must be killed");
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

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use std::os::windows::process::CommandExt as _;
    use std::path::Path;

    /// Set for the copy of this test binary that [`output_holder`] runs as.
    const HOLDER: &str = "CC_SWITCH_TEST_OUTPUT_HOLDER";
    /// A file that copy also writes its PID to, when set.
    const HOLDER_PID_FILE: &str = "CC_SWITCH_TEST_HOLDER_PID_FILE";

    /// Not a test of its own: with [`HOLDER`] set, a process that prints its
    /// PID (and writes it to [`HOLDER_PID_FILE`]) and keeps the output handles
    /// it inherited open. Otherwise it does nothing.
    #[test]
    fn output_holder() {
        if std::env::var_os(HOLDER).is_some() {
            let pid = std::process::id();
            println!("holder-pid={pid}");
            if let Some(path) = std::env::var_os(HOLDER_PID_FILE) {
                std::fs::write(path, pid.to_string()).expect("write the holder PID");
            }
            thread::sleep(Duration::from_secs(60));
        }
    }

    /// `cmd` running a copy of this binary as [`output_holder`]: with
    /// `start /B` in the background, so `cmd` exits at once, or else in the
    /// foreground, so `cmd` waits for it.
    fn holder_command(background: bool) -> Command {
        let exe = std::env::current_exe().expect("test binary path");
        let holder = format!(
            "\"{}\" --exact process_util::windows_tests::output_holder --nocapture",
            exe.display()
        );
        let line = if background {
            format!("start \"\" /B {holder} & echo started")
        } else {
            holder
        };
        let mut cmd = Command::new("cmd");
        cmd.raw_arg(format!("/D /S /C \"{line}\"")).env(HOLDER, "1");
        cmd
    }

    /// The PID the holder wrote to `path`, once it is there in full.
    fn read_pid(path: &Path) -> Option<u32> {
        std::fs::read_to_string(path).ok()?.trim().parse().ok()
    }

    /// Whether `tasklist` lists a process with this PID.
    fn is_running(pid: u32) -> bool {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .expect("run tasklist");
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }

    /// Waits up to 10 s until `tasklist` no longer lists `pid`.
    fn wait_until_gone(pid: u32) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while is_running(pid) {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(100));
        }
        true
    }

    /// The Windows side of the Unix test of the same name: `cmd` waits for a
    /// copy of this binary that outlives the deadline. The call returns at the
    /// deadline, and ending the job kills the copy (CCS-299 follow-up).
    #[test]
    fn timed_out_command_kills_its_grandchildren_and_returns_promptly() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("holder-pid");
        // Time for a busy machine to start `cmd` and the copy, so the PID is
        // written before the deadline kills them.
        let timeout = Duration::from_secs(10);
        let started = Instant::now();
        let result = output_with_deadline(
            holder_command(false).env(HOLDER_PID_FILE, &pid_file),
            timeout,
        );
        let elapsed = started.elapsed();

        assert!(matches!(result, Err(DeadlineError::TimedOut)), "{result:?}");
        // At the deadline, long before the copy's sleep would end.
        assert!(elapsed < timeout + Duration::from_secs(10), "{elapsed:?}");
        let pid = read_pid(&pid_file)
            .unwrap_or_else(|| panic!("the holder wrote no PID within the {timeout:?} deadline"));
        assert!(wait_until_gone(pid), "the command's child must be killed");
    }

    /// When the child could not join a job, a timeout falls back to
    /// `taskkill /T`, whose wait is bounded, and that still kills the tree.
    #[test]
    fn without_a_job_a_timeout_kills_the_tree_with_taskkill() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("holder-pid");
        let mut child = holder_command(false)
            .env(HOLDER_PID_FILE, &pid_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start cmd");
        let tree = ProcessTree {
            pid: child.id(),
            job: None,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        let pid = loop {
            if let Some(pid) = read_pid(&pid_file) {
                break pid;
            }
            if Instant::now() >= deadline {
                tree.kill(&mut child);
                panic!("the holder wrote no PID within 10 s");
            }
            thread::sleep(Duration::from_millis(50));
        };

        let started = Instant::now();
        tree.kill(&mut child);
        let _ = child.wait();
        let elapsed = started.elapsed();

        assert!(
            elapsed < TASKKILL_WAIT + Duration::from_secs(5),
            "{elapsed:?}"
        );
        assert!(
            wait_until_gone(pid),
            "taskkill /T must kill the command's child"
        );
    }

    /// `start /B` leaves a copy of this binary running with the command's
    /// output handles after `cmd` exits. The call returns after the grace
    /// rather than at the deadline, and the job object kills that process
    /// (CCS-299 follow-up). The grace gives the copy time to start and print
    /// its PID.
    #[test]
    fn exited_command_returns_after_a_short_grace_despite_a_long_timeout() {
        assert!(
            is_running(std::process::id()),
            "tasklist must list this test"
        );
        let grace = Duration::from_secs(10);
        let started = Instant::now();
        let output = output_with_deadline_and_grace(
            &mut holder_command(true),
            Duration::from_secs(60),
            grace,
        )
        .expect("cmd itself finished");
        let elapsed = started.elapsed();

        assert!(output.status.success(), "{output:?}");
        // The grace plus time for a busy machine, well below the deadline.
        assert!(elapsed < grace + Duration::from_secs(10), "{elapsed:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let pid = stdout
            .lines()
            .find_map(|line| line.trim().strip_prefix("holder-pid=")?.parse::<u32>().ok())
            .unwrap_or_else(|| panic!("the holder printed no PID: {stdout:?}"));
        assert!(
            wait_until_gone(pid),
            "the process left holding the output must be killed"
        );
    }
}
