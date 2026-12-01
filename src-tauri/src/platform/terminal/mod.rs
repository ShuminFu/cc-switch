//! The one terminal launcher (REF-14).
//!
//! Every "open a terminal" flow goes through [`launch`]: the provider terminal
//! (`open_provider_terminal`), trusted backend commands
//! (`launch_terminal_running`, e.g. the Hermes dashboard) and session resume
//! (`launch_session_terminal`). A [`LaunchSpec`] says what to run; it is
//! rendered into one launcher script (`sh` on macOS/Linux, a batch file on
//! Windows, see [`script`]) and that script is opened in the chosen
//! [`TerminalKind`], falling back to the platform default terminal when the
//! preferred one fails.
//!
//! Per-platform code only knows how to make a terminal run `sh <script>` (or
//! the batch file): `macos.rs` (AppleScript / `open -na`), `linux.rs` (emulator
//! argv table with PATH fallback) and `windows.rs` (`cmd /C start`). The macOS
//! and Linux modules are also compiled in tests on every Unix host, so their
//! argv / AppleScript builders are unit-tested here even without a macOS SDK.

mod script;
mod shared;

#[cfg(any(target_os = "linux", all(test, unix)))]
mod linux;
#[cfg(any(target_os = "macos", all(test, unix)))]
mod macos;
#[cfg(any(windows, test))]
mod windows;

use std::path::{Path, PathBuf};

pub(crate) use script::is_valid_shell;
pub(crate) use shared::posix_single_quote;

/// Where to open the launcher. Names come from the `preferredTerminal`
/// setting (and the session-resume target); [`TerminalKind::parse`] maps them
/// for the current platform, so a name that only exists elsewhere falls back
/// to this platform's default.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) enum TerminalKind {
    /// macOS Terminal.app
    AppleTerminal,
    ITerm2,
    Ghostty,
    Kitty,
    WezTerm,
    Kaku,
    Alacritty,
    Warp,
    /// A Linux emulator binary, tried first; the known emulators follow as
    /// fallbacks. An empty name means "first available".
    Linux(String),
    Cmd,
    PowerShell,
    Pwsh,
    WindowsTerminal,
    /// User template run through `sh -c`, with `{command}` and `{cwd}`
    /// placeholders (macOS/Linux).
    Custom(String),
}

impl TerminalKind {
    pub(crate) fn platform_default() -> Self {
        if cfg!(target_os = "macos") {
            Self::AppleTerminal
        } else if cfg!(windows) {
            Self::Cmd
        } else {
            Self::Linux(String::new())
        }
    }

    /// Map a terminal name for the current platform. `custom` uses
    /// `custom_template` (not available on Windows).
    pub(crate) fn parse(name: Option<&str>, custom_template: Option<&str>) -> Self {
        let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
            return Self::platform_default();
        };
        if cfg!(windows) {
            return match name.to_ascii_lowercase().as_str() {
                "powershell" => Self::PowerShell,
                "pwsh" => Self::Pwsh,
                "wt" => Self::WindowsTerminal,
                _ => Self::Cmd,
            };
        }
        if name == "custom" {
            return Self::Custom(custom_template.unwrap_or_default().to_string());
        }
        if cfg!(target_os = "macos") {
            match name.to_ascii_lowercase().as_str() {
                "iterm" | "iterm2" => Self::ITerm2,
                "ghostty" => Self::Ghostty,
                "kitty" => Self::Kitty,
                "wezterm" => Self::WezTerm,
                "kaku" => Self::Kaku,
                "alacritty" => Self::Alacritty,
                "warp" => Self::Warp,
                _ => Self::AppleTerminal,
            }
        } else {
            Self::Linux(name.to_string())
        }
    }

    /// The terminal from the `preferredTerminal` setting.
    pub(crate) fn preferred(custom_template: Option<&str>) -> Self {
        Self::parse(
            crate::settings::get_preferred_terminal().as_deref(),
            custom_template,
        )
    }
}

/// What the launcher runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LaunchCommand {
    /// A program and its arguments; quoted per platform. On macOS/Linux it
    /// runs through the user's interactive shell so the PATH from their rc
    /// files applies.
    Argv(Vec<String>),
    /// A trusted, hard-coded shell line inserted verbatim. Never pass user or
    /// file-derived input here.
    TrustedLine(String),
}

/// What happens once the command exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterCommand {
    /// Stay in an interactive shell in `cwd` (macOS/Linux `exec $SHELL`;
    /// Windows terminals already stay open).
    InteractiveShell,
    /// Print a note and wait for a key, so error output stays visible.
    WaitForKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LaunchSpec {
    /// Short name for the temp script file (sanitised).
    pub label: String,
    /// Working directory for the command.
    pub cwd: Option<PathBuf>,
    /// Lines printed before the command.
    pub banner: Vec<String>,
    pub command: LaunchCommand,
    /// Files removed once the command exits, or when no terminal could start.
    pub cleanup: Vec<PathBuf>,
    pub after: AfterCommand,
}

/// Open `kind` running `spec`. When a preferred terminal fails, the platform
/// default is tried before giving up.
pub(crate) fn launch(kind: &TerminalKind, spec: &LaunchSpec) -> Result<(), String> {
    let script = write_launcher(spec)?;
    let result = launch_script(kind, &script, spec.cwd.as_deref());
    if result.is_err() {
        let _ = std::fs::remove_file(&script);
        for path in &spec.cleanup {
            let _ = std::fs::remove_file(path);
        }
    }
    result
}

fn launch_script(kind: &TerminalKind, script: &Path, cwd: Option<&Path>) -> Result<(), String> {
    #[cfg(unix)]
    if let TerminalKind::Custom(template) = kind {
        return launch_custom(template, script, cwd);
    }

    #[cfg(target_os = "macos")]
    {
        macos::launch_with_fallback(kind, script, cwd)
    }

    #[cfg(target_os = "linux")]
    {
        linux::launch(kind, script, cwd)
    }

    #[cfg(windows)]
    {
        // The batch file changes directory itself.
        let _ = cwd;
        windows::launch_with_fallback(kind, script)
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (kind, script, cwd);
        Err("不支持的操作系统".to_string())
    }
}

fn sanitize_label(label: &str) -> String {
    let clean: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(48)
        .collect();
    if clean.is_empty() {
        "launcher".to_string()
    } else {
        clean
    }
}

/// Write the launcher to a fresh, randomly named, owner-only temp file.
fn write_launcher(spec: &LaunchSpec) -> Result<PathBuf, String> {
    use std::io::Write;

    let body = if cfg!(windows) {
        script::render_batch(spec)
    } else {
        script::render_posix(spec, &script::get_user_shell())
    };

    let prefix = format!("cc_switch_{}_", sanitize_label(&spec.label));
    let mut builder = tempfile::Builder::new();
    builder
        .prefix(&prefix)
        .suffix(if cfg!(windows) { ".bat" } else { ".sh" })
        .disable_cleanup(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let mut file = builder
        .tempfile()
        .map_err(|e| format!("写入启动脚本失败: {e}"))?;
    file.write_all(body.as_bytes())
        .and_then(|()| file.flush())
        .map_err(|e| format!("写入启动脚本失败: {e}"))?;
    Ok(file.path().to_path_buf())
}

/// Shell metacharacters refused in values substituted into a custom template.
pub(crate) fn contains_shell_metachar(value: &str) -> bool {
    value.chars().any(|c| {
        matches!(
            c,
            '`' | '$' | ';' | '&' | '|' | '<' | '>' | '\n' | '\r' | '"' | '\'' | '\\' | '\0'
        )
    })
}

/// The command line a custom template runs: `{command}` becomes
/// `sh <launcher>` and `{cwd}` the working directory. The template is run
/// through `sh -c` and may quote placeholders itself, so values cannot be
/// escaped uniformly; values with shell metacharacters are refused instead.
#[cfg_attr(windows, allow(dead_code))]
fn custom_command_line(
    template: &str,
    script: &Path,
    cwd: Option<&Path>,
) -> Result<String, String> {
    if template.trim().is_empty() {
        return Err("Custom terminal command template is empty".to_string());
    }
    let script = script.to_string_lossy();
    let dir = cwd
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    if contains_shell_metachar(&script)
        || script.contains(char::is_whitespace)
        || contains_shell_metachar(&dir)
    {
        return Err(
            "Refusing to launch: command or directory contains shell metacharacters".to_string(),
        );
    }
    Ok(template
        .replace("{command}", &format!("sh {script}"))
        .replace("{cwd}", &dir))
}

#[cfg(unix)]
fn launch_custom(template: &str, script: &Path, cwd: Option<&Path>) -> Result<(), String> {
    let line = custom_command_line(template, script, cwd)?;
    let status = std::process::Command::new("sh")
        .arg("-c")
        .arg(&line)
        .status()
        .map_err(|e| format!("Failed to execute custom terminal launcher: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("Custom terminal execution returned error code".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_maps_names_for_this_platform() {
        assert_eq!(
            TerminalKind::parse(None, None),
            TerminalKind::platform_default()
        );
        assert_eq!(
            TerminalKind::parse(Some("  "), None),
            TerminalKind::platform_default()
        );
        if cfg!(target_os = "macos") {
            assert_eq!(
                TerminalKind::parse(Some("iterm"), None),
                TerminalKind::ITerm2
            );
            assert_eq!(
                TerminalKind::parse(Some("iTerm"), None),
                TerminalKind::ITerm2
            );
            assert_eq!(
                TerminalKind::parse(Some("iterm2"), None),
                TerminalKind::ITerm2
            );
            assert_eq!(
                TerminalKind::parse(Some("nope"), None),
                TerminalKind::AppleTerminal
            );
        } else if cfg!(windows) {
            assert_eq!(
                TerminalKind::parse(Some("wt"), None),
                TerminalKind::WindowsTerminal
            );
            assert_eq!(
                TerminalKind::parse(Some("custom"), Some("x")),
                TerminalKind::Cmd
            );
        } else {
            assert_eq!(
                TerminalKind::parse(Some("kitty"), None),
                TerminalKind::Linux("kitty".into())
            );
        }
        if !cfg!(windows) {
            assert_eq!(
                TerminalKind::parse(Some("custom"), Some("foot {command}")),
                TerminalKind::Custom("foot {command}".into())
            );
        }
    }

    #[test]
    fn custom_template_substitutes_launcher_and_refuses_metachars() {
        let script = Path::new("/tmp/cc_switch_x_abc.sh");
        assert_eq!(
            custom_command_line(
                "foot -D {cwd} {command}",
                script,
                Some(Path::new("/tmp/p q"))
            )
            .unwrap(),
            "foot -D /tmp/p q sh /tmp/cc_switch_x_abc.sh"
        );
        assert!(custom_command_line("  ", script, None).is_err());
        assert!(
            custom_command_line("x {cwd}", script, Some(Path::new("/tmp/$(rm -rf ~)"))).is_err()
        );
        assert!(custom_command_line("x {command}", Path::new("/tmp/a;b.sh"), None).is_err());
    }

    #[test]
    fn launcher_file_is_private_and_named_after_label() {
        let spec = LaunchSpec {
            label: "../evil label".into(),
            cwd: None,
            banner: vec![],
            command: LaunchCommand::TrustedLine("true".into()),
            cleanup: vec![],
            after: AfterCommand::WaitForKey,
        };
        let path = write_launcher(&spec).expect("write launcher");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("cc_switch_evillabel_"), "{name}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        std::fs::remove_file(path).unwrap();
    }
}
