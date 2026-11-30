//! Helpers for running short-lived external commands safely.

use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Hide the console window that would otherwise flash on Windows.
pub fn hide_console_window(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Run `cmd` to completion, killing it if it takes longer than `timeout`.
///
/// stdout/stderr are drained on background threads so a chatty child cannot
/// deadlock on a full pipe. Returns `ErrorKind::TimedOut` on timeout.
pub fn output_with_timeout(cmd: &mut Command, timeout: Duration) -> std::io::Result<Output> {
    hide_console_window(cmd);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stdout.as_mut() {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stderr.as_mut() {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("command timed out after {}s", timeout.as_secs_f32()),
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    };

    Ok(Output {
        status,
        stdout: out_handle.join().unwrap_or_default(),
        stderr: err_handle.join().unwrap_or_default(),
    })
}

/// SR-07: isolated child processes for test runs (minimal env, temp cwd,
/// whole-tree kill). PL-12 (MCP server test runs) is the first caller.
#[allow(dead_code)]
pub mod isolated {
    use super::*;
    use std::ffi::OsString;
    use std::process::{Child, ExitStatus};

    // ---------------------------------------------------------------------------
    // SR-07: isolated test processes (MCP server test runs, PL-12).
    // ---------------------------------------------------------------------------

    /// Environment variables an isolated child may inherit. Everything else
    /// (provider keys such as `ANTHROPIC_API_KEY`, proxy credentials, cloud
    /// tokens...) is dropped.
    const INHERITED_ENV: &[&str] = &[
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TERM",
        "TZ",
        "TMPDIR",
        "TEMP",
        "TMP",
        // Windows essentials.
        "SYSTEMROOT",
        "SYSTEMDRIVE",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
    ];

    /// The variables of `vars` an isolated child gets: [`INHERITED_ENV`] only
    /// (case-insensitive, as on Windows), and never one whose name looks secret.
    pub fn minimal_env<I>(vars: I) -> Vec<(OsString, OsString)>
    where
        I: IntoIterator<Item = (OsString, OsString)>,
    {
        vars.into_iter()
            .filter(|(k, _)| {
                let name = k.to_string_lossy().to_ascii_uppercase();
                INHERITED_ENV.contains(&name.as_str()) && !crate::secrets::is_secret_key(&name)
            })
            .collect()
    }

    /// How to run an isolated child.
    #[derive(Debug, Clone)]
    pub struct IsolatedOptions {
        /// Kill the whole process tree after this long.
        pub timeout: Duration,
        /// Variables set explicitly for this run (e.g. an MCP server's own `env`
        /// block). They are the only way a secret reaches the child.
        pub env: Vec<(OsString, OsString)>,
        /// Cap on captured stdout / stderr bytes each.
        pub max_output: usize,
    }

    impl Default for IsolatedOptions {
        fn default() -> Self {
            Self {
                timeout: Duration::from_secs(30),
                env: Vec::new(),
                max_output: 1024 * 1024,
            }
        }
    }

    /// Result of [`run_isolated`].
    #[derive(Debug)]
    pub struct IsolatedOutput {
        /// `None` when the run was killed on timeout.
        pub status: Option<ExitStatus>,
        pub stdout: Vec<u8>,
        pub stderr: Vec<u8>,
        pub timed_out: bool,
    }

    /// A child running in its own process group (Unix) or job object (Windows),
    /// with a minimal environment and a private temporary working directory.
    /// Dropping it kills the whole tree and removes the directory.
    pub struct IsolatedChild {
        child: Child,
        #[cfg(windows)]
        job: Option<windows_job::Job>,
        cwd: Option<tempfile::TempDir>,
    }

    impl IsolatedChild {
        /// Spawn `cmd` isolated. The command's own env and cwd are replaced.
        pub fn spawn(cmd: &mut Command, opts: &IsolatedOptions) -> std::io::Result<Self> {
            let cwd = tempfile::Builder::new().prefix("ccs-run-").tempdir()?;
            cmd.env_clear()
                .envs(minimal_env(std::env::vars_os()))
                .envs(opts.env.iter().map(|(k, v)| (k, v)))
                .current_dir(cwd.path());
            hide_console_window(cmd);
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                // New process group whose id is the child's pid.
                cmd.process_group(0);
            }
            let child = cmd.spawn()?;
            #[cfg(windows)]
            let job = match windows_job::Job::assign(&child) {
                Ok(job) => Some(job),
                Err(e) => {
                    log::warn!(
                        "[process] job object unavailable, only the direct child is killed: {e}"
                    );
                    None
                }
            };
            Ok(Self {
                child,
                #[cfg(windows)]
                job,
                cwd: Some(cwd),
            })
        }

        pub fn id(&self) -> u32 {
            self.child.id()
        }

        /// The private working directory.
        pub fn cwd(&self) -> Option<&std::path::Path> {
            self.cwd.as_ref().map(|d| d.path())
        }

        /// The underlying child (stdin/stdout pipes for stdio MCP servers).
        pub fn child_mut(&mut self) -> &mut Child {
            &mut self.child
        }

        /// Kill the child and everything it started, then reap the child.
        pub fn kill_tree(&mut self) {
            #[cfg(unix)]
            {
                let pgid = self.child.id() as libc::pid_t;
                // SAFETY: plain syscall on a process group we created.
                unsafe {
                    libc::killpg(pgid, libc::SIGKILL);
                }
            }
            #[cfg(windows)]
            if let Some(job) = &self.job {
                job.terminate();
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }

        /// Wait for the child, killing the tree after `timeout`. Returns `None`
        /// on timeout. Grandchildren left behind by a child that exited normally
        /// are killed too.
        pub fn wait_timeout(&mut self, timeout: Duration) -> std::io::Result<Option<ExitStatus>> {
            let deadline = Instant::now() + timeout;
            loop {
                if let Some(status) = self.child.try_wait()? {
                    self.kill_tree();
                    return Ok(Some(status));
                }
                if Instant::now() >= deadline {
                    self.kill_tree();
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    impl Drop for IsolatedChild {
        fn drop(&mut self) {
            self.kill_tree();
            if let Some(dir) = self.cwd.take() {
                let _ = dir.close();
            }
        }
    }

    fn drain<R: Read + Send + 'static>(
        stream: Option<R>,
        limit: usize,
    ) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut s) = stream {
                let mut chunk = [0u8; 8192];
                loop {
                    match s.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let room = limit.saturating_sub(buf.len());
                            buf.extend_from_slice(&chunk[..n.min(room)]);
                        }
                    }
                }
            }
            buf
        })
    }

    /// Run `cmd` isolated (see [`IsolatedChild`]) and collect its output. On
    /// timeout the whole process tree is killed and `timed_out` is set.
    pub fn run_isolated(
        cmd: &mut Command,
        opts: &IsolatedOptions,
    ) -> std::io::Result<IsolatedOutput> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = IsolatedChild::spawn(cmd, opts)?;
        let out = drain(child.child_mut().stdout.take(), opts.max_output);
        let err = drain(child.child_mut().stderr.take(), opts.max_output);
        let status = child.wait_timeout(opts.timeout)?;
        drop(child);
        Ok(IsolatedOutput {
            timed_out: status.is_none(),
            status,
            stdout: out.join().unwrap_or_default(),
            stderr: err.join().unwrap_or_default(),
        })
    }

    #[cfg(windows)]
    mod windows_job {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };

        /// A job object that kills its processes when closed.
        pub struct Job(HANDLE);

        // SAFETY: a job handle can be used from any thread.
        unsafe impl Send for Job {}
        unsafe impl Sync for Job {}

        impl Job {
            pub fn assign(child: &std::process::Child) -> std::io::Result<Self> {
                // SAFETY: documented Win32 calls with valid arguments; every
                // failure path closes the handle.
                unsafe {
                    let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                    if job.is_null() {
                        return Err(std::io::Error::last_os_error());
                    }
                    let job = Job(job);
                    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                    if SetInformationJobObject(
                        job.0,
                        JobObjectExtendedLimitInformation,
                        &info as *const _ as *const _,
                        std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                    ) == 0
                    {
                        return Err(std::io::Error::last_os_error());
                    }
                    if AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) == 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(job)
                }
            }

            pub fn terminate(&self) {
                // SAFETY: valid job handle owned by self.
                unsafe {
                    TerminateJobObject(self.0, 1);
                }
            }
        }

        impl Drop for Job {
            fn drop(&mut self) {
                // SAFETY: closing our own handle; KILL_ON_JOB_CLOSE ends the tree.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::isolated::*;
    use super::*;

    #[test]
    fn returns_output_for_fast_command() {
        let out = output_with_timeout(
            Command::new("sh").args(["-c", "echo hi"]),
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hi");
    }

    #[test]
    fn kills_hung_command() {
        let started = Instant::now();
        let err = output_with_timeout(
            Command::new("sh").args(["-c", "sleep 30"]),
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// Whether `pid` is still running (a zombie counts as gone).
    fn alive(pid: i32) -> bool {
        // SAFETY: signal 0 only checks for existence.
        if unsafe { libc::kill(pid, 0) } != 0 {
            return false;
        }
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(stat) => !stat
                .rsplit(')')
                .next()
                .is_some_and(|rest| rest.trim_start().starts_with('Z')),
            // No procfs (macOS): kill(0) succeeded, so it exists.
            Err(_) => true,
        }
    }

    #[test]
    fn forking_server_is_fully_cleaned_up_on_timeout() {
        let marker = tempfile::tempdir().unwrap();
        let pids = marker.path().join("pids");
        // A "server" that forks two long-lived children (one of them forks
        // again) and then hangs.
        let script = format!(
            "sleep 60 & echo $! >> '{p}'; (sleep 60 & echo $! >> '{p}'; wait) & echo $! >> '{p}'; wait",
            p = pids.display()
        );
        let started = Instant::now();
        let out = run_isolated(
            Command::new("sh").args(["-c", &script]),
            &IsolatedOptions {
                timeout: Duration::from_millis(700),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(out.timed_out);
        assert!(out.status.is_none());
        assert!(started.elapsed() < Duration::from_secs(10));

        let pids: Vec<i32> = std::fs::read_to_string(&pids)
            .unwrap()
            .lines()
            .filter_map(|l| l.trim().parse().ok())
            .collect();
        assert_eq!(pids.len(), 3, "{pids:?}");
        let deadline = Instant::now() + Duration::from_secs(5);
        while pids.iter().any(|p| alive(*p)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let survivors: Vec<_> = pids.iter().filter(|p| alive(**p)).collect();
        assert!(survivors.is_empty(), "left running: {survivors:?}");
    }

    #[test]
    fn grandchildren_of_an_exited_child_are_killed() {
        let marker = tempfile::tempdir().unwrap();
        let pid_file = marker.path().join("pid");
        let script = format!("sleep 60 & echo $! > '{}'", pid_file.display());
        let out = run_isolated(
            Command::new("sh").args(["-c", &script]),
            &IsolatedOptions {
                timeout: Duration::from_secs(10),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!out.timed_out);
        let pid: i32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while alive(pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!alive(pid));
    }

    #[test]
    fn child_gets_minimal_env_and_private_temp_cwd() {
        // A provider key in the parent's environment must not leak.
        std::env::set_var("CCS_SR07_TEST_OPENAI_API_KEY", "sk-should-not-leak");
        let out = run_isolated(
            Command::new("sh").args(["-c", "env; echo CWD=$(pwd)"]),
            &IsolatedOptions {
                env: vec![("MCP_EXPLICIT".into(), "yes".into())],
                ..Default::default()
            },
        )
        .unwrap();
        std::env::remove_var("CCS_SR07_TEST_OPENAI_API_KEY");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(out.status.unwrap().success());
        assert!(!text.contains("sk-should-not-leak"), "{text}");
        assert!(text.contains("MCP_EXPLICIT=yes"));
        assert!(text.lines().any(|l| l.starts_with("PATH=")));
        let cwd = text
            .lines()
            .find_map(|l| l.strip_prefix("CWD="))
            .unwrap()
            .to_string();
        assert!(cwd.contains("ccs-run-"), "{cwd}");
        assert!(
            !std::path::Path::new(&cwd).exists(),
            "temp cwd is removed afterwards"
        );
    }

    #[test]
    fn minimal_env_drops_secrets_and_unknown_vars() {
        let env = minimal_env(vec![
            ("PATH".into(), "/bin".into()),
            ("ANTHROPIC_AUTH_TOKEN".into(), "x".into()),
            ("OPENAI_API_KEY".into(), "x".into()),
            ("AWS_SECRET_ACCESS_KEY".into(), "x".into()),
            ("RANDOM_VAR".into(), "x".into()),
        ]);
        assert_eq!(env, vec![("PATH".into(), "/bin".into())]);
    }

    #[test]
    fn output_is_capped() {
        let out = run_isolated(
            Command::new("sh").args(["-c", "yes | head -c 100000"]),
            &IsolatedOptions {
                max_output: 1000,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(out.stdout.len(), 1000);
    }
}
