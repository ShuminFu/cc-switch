//! Unified terminal launching (CCS-206).
//!
//! Every feature that opens a terminal window (provider terminal, tool
//! lifecycle commands, session resume) writes a private launcher script and
//! hands it to a [`TerminalLauncher`]. There is exactly one launcher
//! implementation per terminal application; callers never build terminal
//! command lines themselves.

mod argv;
pub mod provider_launch;
pub mod shell;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

/// What to run in a new terminal window.
#[derive(Debug, Clone)]
pub struct LaunchSpec {
    /// Launcher script: POSIX `sh` script on macOS/Linux, batch file on
    /// Windows. The script is responsible for its own clean-up.
    pub script: PathBuf,
}

pub trait TerminalLauncher: Send + Sync {
    /// Identifier as stored in the `preferredTerminal` setting.
    fn id(&self) -> &'static str;
    /// Whether the terminal appears to be installed.
    fn available(&self) -> bool;
    /// Open a new window/tab running `spec.script`.
    fn launch(&self, spec: &LaunchSpec) -> Result<(), String>;
}

/// Map legacy/alternative ids onto the canonical launcher id.
pub fn canonical_terminal_id(id: &str) -> &str {
    match id {
        "iterm" | "iTerm" => "iterm2",
        "windows-terminal" | "windowsterminal" => "wt",
        "pwsh" => "powershell",
        other => other,
    }
}

// ---------------------------------------------------------------------------
// macOS
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    pub(super) enum MacKind {
        TerminalApp,
        Iterm2,
        Warp,
        Ghostty,
        OpenApp { app: &'static str, e_flag: bool },
    }

    pub(super) struct MacLauncher {
        pub id: &'static str,
        pub kind: MacKind,
    }

    impl TerminalLauncher for MacLauncher {
        fn id(&self) -> &'static str {
            self.id
        }
        fn available(&self) -> bool {
            // `open -a` / AppleScript report a missing app at launch time.
            true
        }
        fn launch(&self, spec: &LaunchSpec) -> Result<(), String> {
            let script = spec.script.as_path();
            match self.kind {
                MacKind::TerminalApp => super::macos::launch_macos_terminal_app(script),
                MacKind::Iterm2 => super::macos::launch_macos_iterm2(script),
                MacKind::Warp => super::macos::launch_macos_warp(script),
                MacKind::Ghostty => super::macos::launch_macos_ghostty(script),
                MacKind::OpenApp { app, e_flag } => {
                    super::macos::launch_macos_open_app(app, script, e_flag)
                }
            }
        }
    }

    pub(super) static LAUNCHERS: &[MacLauncher] = &[
        MacLauncher {
            id: "terminal",
            kind: MacKind::TerminalApp,
        },
        MacLauncher {
            id: "iterm2",
            kind: MacKind::Iterm2,
        },
        MacLauncher {
            id: "warp",
            kind: MacKind::Warp,
        },
        MacLauncher {
            id: "ghostty",
            kind: MacKind::Ghostty,
        },
        MacLauncher {
            id: "alacritty",
            kind: MacKind::OpenApp {
                app: "Alacritty",
                e_flag: true,
            },
        },
        MacLauncher {
            id: "kitty",
            kind: MacKind::OpenApp {
                app: "kitty",
                e_flag: false,
            },
        },
        MacLauncher {
            id: "wezterm",
            kind: MacKind::OpenApp {
                app: "WezTerm",
                e_flag: true,
            },
        },
        MacLauncher {
            id: "kaku",
            kind: MacKind::OpenApp {
                app: "Kaku",
                e_flag: true,
            },
        },
    ];

    /// Only Terminal.app is tried as a fallback: opening several apps would
    /// be surprising.
    pub(super) const DEFAULT_ID: &str = "terminal";
    pub(super) const FALLBACK_IDS: &[&str] = &["terminal"];
}

// ---------------------------------------------------------------------------
// Linux
// ---------------------------------------------------------------------------

#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod exec_launcher {
    use super::*;

    /// A terminal started as `<binary> <args...> sh <script>`.
    pub(crate) struct ExecLauncher {
        pub id: &'static str,
        pub binary: &'static str,
        pub args: &'static [&'static str],
    }

    impl ExecLauncher {
        pub(crate) fn command_args(&self, script: &Path) -> Vec<String> {
            let mut args: Vec<String> = self.args.iter().map(|a| a.to_string()).collect();
            args.push("sh".to_string());
            args.push(script.to_string_lossy().into_owned());
            args
        }
    }

    impl TerminalLauncher for ExecLauncher {
        fn id(&self) -> &'static str {
            self.id
        }
        fn available(&self) -> bool {
            binary_on_path(self.binary)
        }
        fn launch(&self, spec: &LaunchSpec) -> Result<(), String> {
            std::process::Command::new(self.binary)
                .args(self.command_args(&spec.script))
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("执行 {} 失败: {e}", self.binary))
        }
    }

    pub(crate) fn binary_on_path(binary: &str) -> bool {
        if let Some(paths) = std::env::var_os("PATH") {
            if std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file()) {
                return true;
            }
        }
        ["/usr/bin", "/bin", "/usr/local/bin"]
            .iter()
            .any(|dir| Path::new(dir).join(binary).is_file())
    }

    pub(crate) static LINUX_LAUNCHERS: &[ExecLauncher] = &[
        ExecLauncher {
            id: "gnome-terminal",
            binary: "gnome-terminal",
            args: &["--"],
        },
        ExecLauncher {
            id: "konsole",
            binary: "konsole",
            args: &["-e"],
        },
        ExecLauncher {
            id: "xfce4-terminal",
            binary: "xfce4-terminal",
            args: &["-x"],
        },
        ExecLauncher {
            id: "mate-terminal",
            binary: "mate-terminal",
            args: &["--"],
        },
        ExecLauncher {
            id: "lxterminal",
            binary: "lxterminal",
            args: &["-e"],
        },
        ExecLauncher {
            id: "alacritty",
            binary: "alacritty",
            args: &["-e"],
        },
        ExecLauncher {
            id: "kitty",
            binary: "kitty",
            args: &["-e"],
        },
        ExecLauncher {
            id: "ghostty",
            binary: "ghostty",
            args: &["-e"],
        },
        ExecLauncher {
            id: "wezterm",
            binary: "wezterm",
            args: &["start", "--"],
        },
    ];
}

#[cfg(target_os = "linux")]
mod platform {
    pub(super) use super::exec_launcher::LINUX_LAUNCHERS as LAUNCHERS;

    pub(super) const DEFAULT_ID: &str = "gnome-terminal";
    /// Every known terminal is tried, in order, if the preferred one fails.
    pub(super) const FALLBACK_IDS: &[&str] = &[
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "mate-terminal",
        "lxterminal",
        "alacritty",
        "kitty",
        "ghostty",
        "wezterm",
    ];
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

#[cfg(any(target_os = "windows", test))]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
mod windows_launcher {
    use super::*;

    pub(crate) enum WinKind {
        Cmd,
        PowerShell,
        WindowsTerminal,
    }

    pub(crate) struct WinLauncher {
        pub id: &'static str,
        pub kind: WinKind,
    }

    impl WinLauncher {
        /// Arguments passed to `cmd /C start` for this terminal.
        pub(crate) fn start_args(&self, script: &Path) -> Vec<String> {
            let bat = script.to_string_lossy().into_owned();
            match self.kind {
                WinKind::Cmd => vec!["cmd".into(), "/K".into(), bat],
                WinKind::PowerShell => vec![
                    "powershell".into(),
                    "-NoExit".into(),
                    "-Command".into(),
                    format!("& '{}'", bat.replace('\'', "''")),
                ],
                WinKind::WindowsTerminal => vec!["wt".into(), "cmd".into(), "/K".into(), bat],
            }
        }

        fn label(&self) -> &'static str {
            match self.kind {
                WinKind::Cmd => "cmd",
                WinKind::PowerShell => "PowerShell",
                WinKind::WindowsTerminal => "Windows Terminal",
            }
        }
    }

    impl TerminalLauncher for WinLauncher {
        fn id(&self) -> &'static str {
            self.id
        }
        fn available(&self) -> bool {
            true
        }
        #[cfg(target_os = "windows")]
        fn launch(&self, spec: &LaunchSpec) -> Result<(), String> {
            let args = self.start_args(&spec.script);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            run_windows_start_command(&args, self.label())
        }
        #[cfg(not(target_os = "windows"))]
        fn launch(&self, _spec: &LaunchSpec) -> Result<(), String> {
            Err(format!("{} is only available on Windows", self.label()))
        }
    }

    /// Windows: run `cmd /C start <args>` with common error handling.
    #[cfg(target_os = "windows")]
    pub(crate) fn run_windows_start_command(
        args: &[&str],
        terminal_name: &str,
    ) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        use std::process::Stdio;

        // No pipes: `start` hands its inherited handles to the new terminal,
        // which keeps them open for as long as the window lives (`cmd /K`,
        // `powershell -NoExit`), so waiting for pipe EOF (`.output()`) would
        // block the caller until the user closes the window.
        let status = Command::new("cmd")
            .args(super::argv::windows_start_argv(args))
            .creation_flags(crate::services::tool_lifecycle::CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("启动 {} 失败: {e}", terminal_name))?;

        if !status.success() {
            return Err(format!(
                "{} 启动失败 (exit code: {:?})",
                terminal_name,
                status.code()
            ));
        }

        Ok(())
    }

    pub(crate) static WINDOWS_LAUNCHERS: &[WinLauncher] = &[
        WinLauncher {
            id: "cmd",
            kind: WinKind::Cmd,
        },
        WinLauncher {
            id: "powershell",
            kind: WinKind::PowerShell,
        },
        WinLauncher {
            id: "wt",
            kind: WinKind::WindowsTerminal,
        },
    ];
}

#[cfg(target_os = "windows")]
mod platform {
    pub(super) use super::windows_launcher::WINDOWS_LAUNCHERS as LAUNCHERS;

    pub(super) const DEFAULT_ID: &str = "cmd";
    pub(super) const FALLBACK_IDS: &[&str] = &["cmd"];
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    use super::*;
    pub(super) static LAUNCHERS: &[NoLauncher] = &[];
    pub(super) const DEFAULT_ID: &str = "";
    pub(super) const FALLBACK_IDS: &[&str] = &[];
    pub(super) struct NoLauncher;
    impl TerminalLauncher for NoLauncher {
        fn id(&self) -> &'static str {
            ""
        }
        fn available(&self) -> bool {
            false
        }
        fn launch(&self, _spec: &LaunchSpec) -> Result<(), String> {
            Err("不支持的操作系统".to_string())
        }
    }
}

/// All terminal launchers known on this platform.
#[cfg_attr(not(test), allow(dead_code))]
pub fn launchers() -> Vec<&'static dyn TerminalLauncher> {
    platform::LAUNCHERS
        .iter()
        .map(|l| l as &dyn TerminalLauncher)
        .collect()
}

fn find_launcher(id: &str) -> Option<&'static dyn TerminalLauncher> {
    let id = canonical_terminal_id(id);
    platform::LAUNCHERS
        .iter()
        .find(|l| l.id() == id)
        .map(|l| l as &dyn TerminalLauncher)
}

/// Order in which launchers are tried for a given preference.
pub fn launch_order(preferred: Option<&str>) -> Vec<&'static str> {
    let preferred = preferred
        .map(canonical_terminal_id)
        .filter(|id| !id.is_empty())
        .unwrap_or(platform::DEFAULT_ID);
    let mut order = Vec::new();
    if let Some(launcher) = find_launcher(preferred) {
        order.push(launcher.id());
    }
    for id in platform::FALLBACK_IDS {
        if !order.contains(id) {
            order.push(id);
        }
    }
    order
}

/// Launch `spec` in the preferred terminal, falling back to the platform
/// defaults. When nothing could be launched the script is removed.
pub fn launch(preferred: Option<&str>, spec: &LaunchSpec) -> Result<(), String> {
    let mut last_error = String::from("未找到可用的终端");
    for id in launch_order(preferred) {
        let Some(launcher) = find_launcher(id) else {
            continue;
        };
        if !launcher.available() {
            continue;
        }
        match launcher.launch(spec) {
            Ok(()) => return Ok(()),
            Err(e) => {
                log::warn!("终端 {id} 启动失败: {e}");
                last_error = e;
            }
        }
    }
    let _ = std::fs::remove_file(&spec.script);
    Err(last_error)
}

/// Launch in the terminal configured in the global settings.
pub fn launch_with_preferred(spec: &LaunchSpec) -> Result<(), String> {
    let preferred = crate::settings::get_preferred_terminal();
    launch(preferred.as_deref(), spec)
}

/// Create a private launcher script with the given body.
///
/// On Unix the script is a POSIX `sh` script that deletes itself on exit; on
/// Windows it is a batch file that deletes itself after running.
pub fn write_launcher_script(
    prefix: &str,
    body: &str,
    cleanup: &[&Path],
) -> Result<LaunchSpec, String> {
    let safe_prefix = format!("{}_", crate::temp_files::sanitize_component(prefix));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = crate::temp_files::create_private_file(&safe_prefix, ".sh")?;
        let content = build_unix_script(&script, body, cleanup);
        std::fs::write(&script, content).map_err(|e| format!("写入启动脚本失败: {e}"))?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("设置脚本权限失败: {e}"))?;
        Ok(LaunchSpec { script })
    }

    #[cfg(windows)]
    {
        let script = crate::temp_files::create_private_file(&safe_prefix, ".bat")?;
        let content = build_batch_script(body, cleanup);
        std::fs::write(&script, content).map_err(|e| format!("写入批处理文件失败: {e}"))?;
        Ok(LaunchSpec { script })
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = (safe_prefix, body, cleanup);
        Err("不支持的操作系统".to_string())
    }
}

#[cfg_attr(windows, allow(dead_code))]
/// POSIX launcher script: removes itself (and `cleanup` files) on exit, then
/// runs `body`.
pub fn build_unix_script(script: &Path, body: &str, cleanup: &[&Path]) -> String {
    let files = std::iter::once(script)
        .chain(cleanup.iter().copied())
        .map(|p| shell::shell_single_quote(&p.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "#!/usr/bin/env sh\ncc_switch_cleanup() {{ rm -f -- {files}; }}\ntrap cc_switch_cleanup EXIT\n{}\n",
        body.trim_end()
    )
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Batch launcher script: runs `body`, deletes `cleanup` files, then itself.
pub fn build_batch_script(body: &str, cleanup: &[&Path]) -> String {
    let body = body.trim_end().replace("\r\n", "\n").replace('\n', "\r\n");
    let mut out = format!("@echo off\r\n{body}\r\n");
    for path in cleanup {
        out.push_str(&format!(
            "del \"{}\" >nul 2>&1\r\n",
            shell::escape_windows_batch_value(&path.to_string_lossy())
        ));
    }
    out.push_str("del \"%~f0\" >nul 2>&1\r\n");
    out
}

/// Script body that changes into `cwd` (if any) and runs `command`, then
/// leaves an interactive shell open so the user can keep working.
pub fn build_resume_script_body(command: &str, cwd: Option<&str>) -> String {
    #[cfg(windows)]
    {
        let cd = cwd
            .filter(|dir| !dir.trim().is_empty())
            .map(shell::build_windows_cwd_command_str)
            .unwrap_or_default();
        format!("{cd}{command}")
    }
    #[cfg(not(windows))]
    {
        let cd = cwd
            .filter(|dir| !dir.trim().is_empty())
            .map(|dir| format!("cd {} || exit 1\n", shell::shell_single_quote(dir)))
            .unwrap_or_default();
        let user_shell = shell::get_user_shell();
        format!(
            "{cd}{command}\n{}",
            shell::build_exec_line(&user_shell, None)
        )
    }
}

/// Run a backend-built, trusted command line in a new terminal window and keep
/// the window open afterwards so diagnostics stay visible.
///
/// **Security**: `command_line` is spliced verbatim into a shell/batch script;
/// callers must only pass trusted, backend-constructed strings.
pub(crate) fn launch_terminal_running(command_line: &str, label: &str) -> Result<(), String> {
    #[cfg(windows)]
    let body = format!(
        "echo [cc-switch] Starting: {label}\r\necho.\r\n{command_line}\r\necho.\r\necho [cc-switch] Command exited. Press any key to close.\r\npause >nul"
    );
    #[cfg(not(windows))]
    let body = format!(
        "echo \"[cc-switch] Starting: {label}\"\necho \"\"\n{command_line}\necho \"\"\necho \"[cc-switch] Command exited. Press Enter to close.\"\nread -r _"
    );
    let spec = write_launcher_script(label, &body, &[])?;
    launch_with_preferred(&spec)
}
