//! Run a [`LaunchPlan`] in the foreground (`cc-switch-cli run`, AG-02).
//!
//! The CLI inherits the terminal. While it runs, this process ignores the
//! terminal's interrupt (Ctrl-C / Ctrl-\ reach the CLI directly through the
//! foreground process group, or the console on Windows) and forwards
//! `SIGTERM` / `SIGHUP` to it, so it always gets to delete the temp files.
//! The exit code is passed through; a CLI killed by a signal is reported as
//! [`RunOutcome::Signaled`] so the caller can re-raise it.

use std::path::PathBuf;
use std::process::Command;

use super::LaunchPlan;
use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Exited(i32),
    /// Unix: the CLI was terminated by this signal.
    #[cfg_attr(not(unix), allow(dead_code))]
    Signaled(i32),
}

impl RunOutcome {
    /// Shell convention for the process exit code.
    pub fn exit_code(self) -> i32 {
        match self {
            Self::Exited(code) => code,
            Self::Signaled(sig) => 128 + sig,
        }
    }
}

/// Find `program` on `PATH`. Windows also tries `PATHEXT` (npm installs CLIs
/// as `.cmd` shims, which `Command` does not find by bare name).
pub fn resolve_program(program: &str) -> PathBuf {
    if program.contains(['/', '\\']) {
        return PathBuf::from(program);
    }
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_ascii_lowercase())
            .collect()
    } else {
        vec![String::new()]
    };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for ext in &exts {
                let candidate = dir.join(format!("{program}{ext}"));
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from(program)
}

fn not_found(program: &str, e: std::io::Error) -> AppError {
    AppError::localized(
        "launch.cli_not_found",
        format!("无法启动 {program}：{e}"),
        format!("Cannot start {program}: {e}"),
    )
}

/// Run the plan with `cwd` (or the current directory), wait for it and
/// delete its temp files.
pub fn run(plan: &LaunchPlan, cwd: Option<&std::path::Path>) -> Result<RunOutcome, AppError> {
    let mut cmd = Command::new(resolve_program(&plan.program));
    cmd.args(&plan.args);
    for (k, v) in &plan.env {
        cmd.env(k, v);
    }
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let guard = signals::install();
    let result = cmd.spawn();
    let mut child = match result {
        Ok(child) => child,
        Err(e) => {
            drop(guard);
            plan.cleanup();
            return Err(not_found(&plan.program, e));
        }
    };
    signals::set_child(child.id());
    let status = child.wait();
    signals::set_child(0);
    drop(guard);
    plan.cleanup();
    let status = status.map_err(|e| AppError::Message(e.to_string()))?;
    Ok(outcome(status))
}

#[cfg(unix)]
fn outcome(status: std::process::ExitStatus) -> RunOutcome {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(code), _) => RunOutcome::Exited(code),
        (None, Some(sig)) => RunOutcome::Signaled(sig),
        _ => RunOutcome::Exited(1),
    }
}

#[cfg(not(unix))]
fn outcome(status: std::process::ExitStatus) -> RunOutcome {
    RunOutcome::Exited(status.code().unwrap_or(1))
}

/// Re-raise `sig` on this process after cleanup (unix), so the shell sees the
/// same termination as with the CLI itself. Returns only when that fails.
pub fn reraise(sig: i32) {
    #[cfg(unix)]
    // SAFETY: resetting a disposition and raising a signal on ourselves.
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
    #[cfg(not(unix))]
    let _ = sig;
}

#[cfg(unix)]
pub(crate) mod signals {
    use std::sync::atomic::{AtomicI32, Ordering};

    static CHILD: AtomicI32 = AtomicI32::new(0);
    static LAST: AtomicI32 = AtomicI32::new(0);
    const HANDLED: [libc::c_int; 4] = [libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGHUP];

    extern "C" fn on_signal(sig: libc::c_int) {
        LAST.store(sig, Ordering::SeqCst);
        // The terminal already sends SIGINT / SIGQUIT to the CLI (same
        // foreground process group); forwarding them would double them.
        if sig == libc::SIGTERM || sig == libc::SIGHUP {
            let pid = CHILD.load(Ordering::SeqCst);
            if pid > 0 {
                // SAFETY: kill(2) is async-signal-safe.
                unsafe {
                    libc::kill(pid, sig);
                }
            }
        }
    }

    pub struct Guard {
        old: Vec<(libc::c_int, libc::sigaction)>,
    }

    /// Install the handlers; the previous ones come back on drop. Handlers
    /// (unlike ignored signals) are reset in the child by `exec`.
    pub fn install() -> Guard {
        LAST.store(0, Ordering::SeqCst);
        let mut old = Vec::new();
        for sig in HANDLED {
            // SAFETY: plain sigaction(2) with a handler that only touches atomics
            // and calls kill(2).
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_signal as *const () as usize;
                action.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                let mut previous: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(sig, &action, &mut previous) == 0 {
                    old.push((sig, previous));
                }
            }
        }
        Guard { old }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            for (sig, previous) in &self.old {
                // SAFETY: restoring the action saved by `install`.
                unsafe {
                    libc::sigaction(*sig, previous, std::ptr::null_mut());
                }
            }
        }
    }

    pub fn set_child(pid: u32) {
        CHILD.store(pid as i32, Ordering::SeqCst);
    }

    /// The last signal this process received while a guard was installed.
    #[allow(dead_code)]
    pub fn last() -> i32 {
        LAST.load(Ordering::SeqCst)
    }
}

#[cfg(windows)]
pub(crate) mod signals {
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

    pub struct Guard;

    /// Ignore Ctrl-C / Ctrl-Break in this process while the CLI (attached to
    /// the same console) handles them.
    pub fn install() -> Guard {
        // SAFETY: a NULL handler with TRUE makes this process ignore Ctrl-C.
        unsafe {
            SetConsoleCtrlHandler(None, 1);
        }
        Guard
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: restores the default Ctrl-C processing.
            unsafe {
                SetConsoleCtrlHandler(None, 0);
            }
        }
    }

    pub fn set_child(_pid: u32) {}

    #[allow(dead_code)]
    pub fn last() -> i32 {
        0
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) mod signals {
    pub struct Guard;
    pub fn install() -> Guard {
        Guard
    }
    pub fn set_child(_pid: u32) {}
    #[allow(dead_code)]
    pub fn last() -> i32 {
        0
    }
}
