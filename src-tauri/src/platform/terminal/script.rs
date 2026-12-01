//! Rendering of the launcher script every terminal runs (POSIX `sh` on
//! macOS/Linux, a cmd batch file on Windows), plus the user-shell helpers the
//! POSIX script uses to load the user's PATH from a GUI-launched terminal.
//!
//! Everything here is pure string building, compiled and tested on every
//! platform.

use std::path::Path;

use super::shared::posix_single_quote;
use super::{AfterCommand, LaunchCommand, LaunchSpec};

/// Validate that the given shell name is one of the allowed shells.
pub(crate) fn is_valid_shell(shell: &str) -> bool {
    matches!(
        shell.rsplit('/').next().unwrap_or(shell),
        "sh" | "bash" | "zsh" | "fish" | "dash"
    )
}

pub(crate) fn fallback_user_shell() -> &'static str {
    if cfg!(target_os = "macos") {
        "/bin/zsh"
    } else {
        "/bin/bash"
    }
}

pub(crate) fn valid_user_shell_path(shell: &str) -> bool {
    if shell.is_empty()
        || !shell.starts_with('/')
        || !is_valid_shell(shell)
        || shell.chars().any(char::is_control)
    {
        return false;
    }

    let path = Path::new(shell);
    path.is_file() && is_executable_file(path)
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.metadata()
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

/// 获取用户默认 shell 的完整路径；异常或被污染的 SHELL 回退到平台默认值。
pub(crate) fn get_user_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| valid_user_shell_path(shell))
        .unwrap_or_else(|| fallback_user_shell().to_string())
}

/// 构建 exec 行：引号保护 shell 路径，交还用户 shell 让其按默认规则加载 rc 配置。
pub(crate) fn build_exec_line(shell: &str, cwd: Option<&Path>) -> String {
    let quoted_shell = posix_single_quote(shell);

    match shell.rsplit('/').next().unwrap_or(shell) {
        "zsh" => cwd
            .map(|dir| {
                let command = format!(
                    "cd {} || exit 1; exec {} -i",
                    posix_single_quote(&dir.to_string_lossy()),
                    quoted_shell
                );
                format!("exec {} -lc {}", quoted_shell, posix_single_quote(&command))
            })
            .unwrap_or_else(|| format!("exec {quoted_shell} -l")),
        _ => format!("exec {quoted_shell}"),
    }
}

/// Run `command` (already shell-safe) through the user's shell in interactive
/// mode, so a GUI-launched terminal still sees the user's PATH.
pub(crate) fn user_shell_command_line(shell: &str, command: &str, cwd: Option<&Path>) -> String {
    let command = cwd
        .map(|dir| {
            format!(
                "cd {} && {}",
                posix_single_quote(&dir.to_string_lossy()),
                command
            )
        })
        .unwrap_or_else(|| command.to_string());

    format!(
        "{} {} {}",
        posix_single_quote(shell),
        user_shell_flag(shell),
        posix_single_quote(&command)
    )
}

fn user_shell_flag(shell: &str) -> &'static str {
    match shell.rsplit('/').next().unwrap_or(shell) {
        "dash" | "sh" => "-c",
        "zsh" => "-lic",
        _ => "-ic",
    }
}

pub(crate) fn build_final_shell_cd_command(shell: &str, cwd: Option<&Path>) -> String {
    if matches!(shell.rsplit('/').next().unwrap_or(shell), "zsh") {
        return String::new();
    }

    cwd.map(|dir| {
        format!(
            "cd {} || exit 1\n",
            posix_single_quote(&dir.to_string_lossy())
        )
    })
    .unwrap_or_default()
}

/// POSIX word for one argv entry: bare when it only holds characters no shell
/// treats specially, single-quoted otherwise.
fn posix_word(arg: &str) -> String {
    let bare = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_./:=@%+,-".contains(c));
    if bare {
        arg.to_string()
    } else {
        posix_single_quote(arg)
    }
}

/// The launcher script for macOS/Linux. It is always run as `sh <file>`, so
/// `"$0"` is the file itself: it deletes itself first (sh keeps the open file),
/// removes `cleanup` files when the command exits (also via `trap` for early
/// exits, since `exec` would skip an EXIT trap), then either hands over to the
/// user's interactive shell or waits for Enter.
pub(crate) fn render_posix(spec: &LaunchSpec, shell: &str) -> String {
    let cwd = spec.cwd.as_deref();
    let mut out = String::from("#!/usr/bin/env sh\nrm -f -- \"$0\"\n");

    let cleanup = spec
        .cleanup
        .iter()
        .map(|p| posix_single_quote(&p.to_string_lossy()))
        .collect::<Vec<_>>();
    if !cleanup.is_empty() {
        out.push_str(&format!(
            "cc_switch_cleanup() {{ rm -f -- {}; }}\ntrap cc_switch_cleanup EXIT\n",
            cleanup.join(" ")
        ));
    }

    for line in &spec.banner {
        if line.is_empty() {
            out.push_str("echo \"\"\n");
        } else {
            out.push_str(&format!("printf '%s\\n' {}\n", posix_single_quote(line)));
        }
    }

    match &spec.command {
        LaunchCommand::Argv(argv) => {
            let words = argv.iter().map(|a| posix_word(a)).collect::<Vec<_>>();
            out.push_str(&user_shell_command_line(shell, &words.join(" "), cwd));
            out.push('\n');
        }
        LaunchCommand::TrustedLine(line) => {
            if let Some(dir) = cwd {
                out.push_str(&format!(
                    "cd {} || exit 1\n",
                    posix_single_quote(&dir.to_string_lossy())
                ));
            }
            out.push_str(line);
            out.push('\n');
        }
    }

    if !cleanup.is_empty() {
        out.push_str("cc_switch_cleanup\ntrap - EXIT\n");
    }

    match spec.after {
        AfterCommand::InteractiveShell => {
            out.push_str(&build_final_shell_cd_command(shell, cwd));
            out.push_str(&build_exec_line(shell, cwd));
            out.push('\n');
        }
        AfterCommand::WaitForKey => {
            out.push_str(
                "echo \"\"\necho \"[cc-switch] Command exited. Press Enter to close.\"\nread -r _\n",
            );
        }
    }
    out
}

pub(crate) fn is_windows_unc_path(path: &str) -> bool {
    path.starts_with(r"\\")
}

pub(crate) fn escape_windows_batch_value(value: &str) -> String {
    value
        .replace('^', "^^")
        .replace('%', "%%")
        .replace('&', "^&")
        .replace('|', "^|")
        .replace('<', "^<")
        .replace('>', "^>")
        .replace('(', "^(")
        .replace(')', "^)")
}

pub(crate) fn build_windows_cwd_command_str(path: &str) -> String {
    let escaped = escape_windows_batch_value(path);

    if is_windows_unc_path(path) {
        // `cmd.exe` cannot make a UNC path current via `cd`; `pushd` maps it first.
        format!("pushd \"{escaped}\" || exit /b 1\r\n")
    } else {
        format!("cd /d \"{escaped}\" || exit /b 1\r\n")
    }
}

/// Batch word for one argv entry: bare when safe, otherwise double-quoted.
/// Inside quotes cmd only expands `%`, so that is the one thing escaped there.
fn batch_word(arg: &str) -> String {
    let bare = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_./:\\=@+,-".contains(c));
    if bare {
        arg.to_string()
    } else {
        format!("\"{}\"", arg.replace('%', "%%"))
    }
}

/// The launcher batch file for Windows. It runs in `cmd /K` (or PowerShell
/// with `-NoExit`), so the window stays open; `WaitForKey` adds a `pause`.
/// The file deletes itself at the end.
pub(crate) fn render_batch(spec: &LaunchSpec) -> String {
    let mut out = String::from("@echo off\r\n");
    if let Some(dir) = spec.cwd.as_deref() {
        out.push_str(&build_windows_cwd_command_str(&dir.to_string_lossy()));
    }
    for line in &spec.banner {
        if line.is_empty() {
            out.push_str("echo.\r\n");
        } else {
            out.push_str(&format!("echo {}\r\n", escape_windows_batch_value(line)));
        }
    }
    match &spec.command {
        LaunchCommand::Argv(argv) => {
            let words = argv.iter().map(|a| batch_word(a)).collect::<Vec<_>>();
            out.push_str(&words.join(" "));
        }
        LaunchCommand::TrustedLine(line) => out.push_str(line),
    }
    out.push_str("\r\n");
    for path in &spec.cleanup {
        out.push_str(&format!(
            "del \"{}\" >nul 2>&1\r\n",
            path.to_string_lossy().replace('%', "%%")
        ));
    }
    if spec.after == AfterCommand::WaitForKey {
        out.push_str(
            "echo.\r\necho [cc-switch] Command exited. Press any key to close.\r\npause >nul\r\n",
        );
    }
    out.push_str("del \"%~f0\" >nul 2>&1\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn spec(command: LaunchCommand, after: AfterCommand) -> LaunchSpec {
        LaunchSpec {
            label: "test".into(),
            cwd: Some(PathBuf::from("/tmp/my project")),
            banner: vec!["Using config:".into(), "/tmp/a b.json".into()],
            command,
            cleanup: vec![PathBuf::from("/tmp/a b.json")],
            after,
        }
    }

    #[cfg(unix)]
    fn set_test_executable(path: &Path, executable: bool) {
        use std::os::unix::fs::PermissionsExt;

        let mode = if executable { 0o755 } else { 0o644 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .expect("fixture permissions should be set");
    }

    #[test]
    fn test_is_valid_shell() {
        assert!(is_valid_shell("bash"));
        assert!(is_valid_shell("/bin/zsh"));
        assert!(!is_valid_shell("powershell"));
        assert!(!is_valid_shell(""));
    }

    #[test]
    fn test_build_exec_line() {
        assert_eq!(build_exec_line("/bin/zsh", None), "exec '/bin/zsh' -l");
        assert_eq!(build_exec_line("/bin/bash", None), "exec '/bin/bash'");
        assert_eq!(
            build_exec_line("/opt/homebrew dir/bin/fish", None),
            "exec '/opt/homebrew dir/bin/fish'"
        );
        assert_eq!(build_exec_line("/bin/sh", None), "exec '/bin/sh'");
        assert_eq!(
            build_exec_line("/tmp/shell'quote/zsh", None),
            "exec '/tmp/shell'\"'\"'quote/zsh' -l"
        );
        assert_eq!(
            build_exec_line("/bin/zsh", Some(Path::new("/tmp/project"))),
            r#"exec '/bin/zsh' -lc 'cd '"'"'/tmp/project'"'"' || exit 1; exec '"'"'/bin/zsh'"'"' -i'"#
        );
    }

    #[test]
    fn test_user_shell_command_line_uses_user_shell_environment() {
        let claude = "claude --settings '/tmp/claude config.json'";
        assert_eq!(
            user_shell_command_line("/bin/zsh", claude, None),
            "'/bin/zsh' -lic 'claude --settings '\"'\"'/tmp/claude config.json'\"'\"''"
        );
        assert_eq!(
            user_shell_command_line("/bin/bash", claude, Some(Path::new("/tmp/project"))),
            r#"'/bin/bash' -ic 'cd '"'"'/tmp/project'"'"' && claude --settings '"'"'/tmp/claude config.json'"'"''"#
        );
        assert_eq!(
            user_shell_command_line("/bin/sh", claude, Some(Path::new("/tmp/project O'Brien"))),
            r#"'/bin/sh' -c 'cd '"'"'/tmp/project O'"'"'"'"'"'"'"'"'Brien'"'"' && claude --settings '"'"'/tmp/claude config.json'"'"''"#
        );
    }

    #[test]
    fn test_build_final_shell_cd_command() {
        assert_eq!(build_final_shell_cd_command("/bin/zsh", None), "");
        assert_eq!(
            build_final_shell_cd_command("/bin/zsh", Some(Path::new("/tmp/project"))),
            ""
        );
        assert_eq!(
            build_final_shell_cd_command("/bin/bash", Some(Path::new("/tmp/project O'Brien"))),
            "cd '/tmp/project O'\"'\"'Brien' || exit 1\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_get_user_shell_fallback() {
        let shell = get_user_shell();
        assert!(valid_user_shell_path(&shell));
        let basename = shell.rsplit('/').next().unwrap_or("sh");
        assert!(["sh", "bash", "zsh", "fish", "dash"].contains(&basename));
    }

    #[cfg(unix)]
    #[test]
    fn test_valid_user_shell_path() {
        let temp = tempfile::tempdir().expect("temp dir should be created");
        let executable_zsh = temp.path().join("zsh");
        std::fs::write(&executable_zsh, "#!/usr/bin/env sh\n").unwrap();
        set_test_executable(&executable_zsh, true);

        let executable_fish_dir = temp.path().join("homebrew dir/bin");
        std::fs::create_dir_all(&executable_fish_dir).unwrap();
        let executable_fish = executable_fish_dir.join("fish");
        std::fs::write(&executable_fish, "#!/usr/bin/env sh\n").unwrap();
        set_test_executable(&executable_fish, true);

        let non_executable_bash = temp.path().join("bash");
        std::fs::write(&non_executable_bash, "#!/usr/bin/env sh\n").unwrap();
        set_test_executable(&non_executable_bash, false);

        assert!(valid_user_shell_path(&executable_zsh.to_string_lossy()));
        assert!(valid_user_shell_path(&executable_fish.to_string_lossy()));
        assert!(!valid_user_shell_path(""));
        assert!(!valid_user_shell_path("zsh"));
        assert!(!valid_user_shell_path(
            &temp.path().join("missing/zsh").to_string_lossy()
        ));
        assert!(!valid_user_shell_path(
            &non_executable_bash.to_string_lossy()
        ));
        assert!(!valid_user_shell_path(
            &temp.path().join("zsh; rm -rf /").to_string_lossy()
        ));
        assert!(!valid_user_shell_path(&format!(
            "{}\n/bin/bash",
            executable_zsh.to_string_lossy()
        )));
        assert!(!valid_user_shell_path("/usr/bin/powershell"));
    }

    #[test]
    fn posix_script_runs_argv_in_user_shell_then_cleans_up_before_exec() {
        let body = render_posix(
            &spec(
                LaunchCommand::Argv(vec![
                    "claude".into(),
                    "--settings".into(),
                    "/tmp/a b.json".into(),
                ]),
                AfterCommand::InteractiveShell,
            ),
            "/bin/bash",
        );
        assert!(body.starts_with("#!/usr/bin/env sh\nrm -f -- \"$0\"\n"));
        assert!(body.contains("trap cc_switch_cleanup EXIT\n"));
        assert!(body.contains("printf '%s\\n' '/tmp/a b.json'\n"));
        let run = body
            .find(r#"'/bin/bash' -ic 'cd '"'"'/tmp/my project'"'"' && claude --settings '"'"'/tmp/a b.json'"'"''"#)
            .expect("command runs through the user shell with cd");
        let cleanup = body.find("cc_switch_cleanup\ntrap - EXIT\n").unwrap();
        let exec = body.find("exec '/bin/bash'").unwrap();
        assert!(run < cleanup && cleanup < exec, "{body}");
        assert!(body.contains("cd '/tmp/my project' || exit 1\nexec '/bin/bash'\n"));
    }

    #[test]
    fn posix_script_for_trusted_line_waits_for_enter() {
        let mut s = spec(
            LaunchCommand::TrustedLine("hermes dashboard".into()),
            AfterCommand::WaitForKey,
        );
        s.cwd = None;
        s.cleanup.clear();
        let body = render_posix(&s, "/bin/zsh");
        assert!(!body.contains("trap"));
        assert!(body.contains("\nhermes dashboard\n"));
        assert!(body.ends_with("read -r _\n"));
    }

    #[test]
    fn posix_script_is_valid_sh() {
        let body = render_posix(
            &spec(
                LaunchCommand::Argv(vec!["echo".into(), "it's $HOME".into()]),
                AfterCommand::WaitForKey,
            ),
            "/bin/sh",
        );
        if let Ok(out) = std::process::Command::new("sh")
            .args(["-n", "-c", &body])
            .output()
        {
            assert!(out.status.success(), "{body}");
        }
    }

    #[test]
    fn batch_script_quotes_args_and_deletes_files() {
        let mut s = spec(
            LaunchCommand::Argv(vec![
                "claude".into(),
                "--settings".into(),
                r"C:\Temp\claude_x.json".into(),
                "100% sure".into(),
            ]),
            AfterCommand::InteractiveShell,
        );
        s.cwd = Some(PathBuf::from(r"C:\work\repo"));
        s.cleanup = vec![PathBuf::from(r"C:\Temp\claude_x.json")];
        let body = render_batch(&s);
        assert!(body.starts_with("@echo off\r\ncd /d \"C:\\work\\repo\" || exit /b 1\r\n"));
        assert!(body.contains("\r\nclaude --settings C:\\Temp\\claude_x.json \"100%% sure\"\r\n"));
        assert!(body.contains("del \"C:\\Temp\\claude_x.json\" >nul 2>&1\r\n"));
        assert!(!body.contains("pause"));
        assert!(body.ends_with("del \"%~f0\" >nul 2>&1\r\n"));
    }

    #[test]
    fn batch_script_waits_for_key() {
        let mut s = spec(
            LaunchCommand::TrustedLine("hermes dashboard".into()),
            AfterCommand::WaitForKey,
        );
        s.cwd = None;
        let body = render_batch(&s);
        assert!(body.contains("pause >nul\r\n"));
    }

    #[test]
    fn build_windows_cwd_command_str_uses_cd_for_drive_paths() {
        let command = build_windows_cwd_command_str(r"C:\work\repo");
        assert_eq!(command, "cd /d \"C:\\work\\repo\" || exit /b 1\r\n");
    }

    #[test]
    fn build_windows_cwd_command_str_uses_pushd_for_unc_paths() {
        let command = build_windows_cwd_command_str(r"\\wsl$\Ubuntu\home\coder\repo");
        assert_eq!(
            command,
            "pushd \"\\\\wsl$\\Ubuntu\\home\\coder\\repo\" || exit /b 1\r\n"
        );
    }

    #[test]
    fn build_windows_cwd_command_str_escapes_batch_metacharacters() {
        let command = build_windows_cwd_command_str(r"\\server\share\100%&(test)");
        assert_eq!(
            command,
            "pushd \"\\\\server\\share\\100%%^&^(test^)\" || exit /b 1\r\n"
        );
    }
}
