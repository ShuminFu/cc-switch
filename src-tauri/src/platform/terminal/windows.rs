//! Windows: open the launcher batch file through `cmd /C start …` in cmd,
//! PowerShell, pwsh or Windows Terminal, falling back to cmd.

#![cfg_attr(not(windows), allow(dead_code))]

use std::path::Path;

use super::TerminalKind;

/// Arguments after `cmd /C start` for `kind`. The first one is never quoted,
/// so `start` does not take the batch path for a window title.
pub(super) fn start_args(kind: &TerminalKind, bat: &Path) -> (Vec<String>, &'static str) {
    let bat = bat.to_string_lossy().into_owned();
    match kind {
        TerminalKind::PowerShell | TerminalKind::Pwsh => {
            let (exe, label) = if *kind == TerminalKind::Pwsh {
                ("pwsh", "PowerShell 7")
            } else {
                ("powershell", "PowerShell")
            };
            (
                vec![
                    exe.to_string(),
                    "-NoExit".to_string(),
                    "-Command".to_string(),
                    format!("& '{}'", bat.replace('\'', "''")),
                ],
                label,
            )
        }
        TerminalKind::WindowsTerminal => (
            vec!["wt".to_string(), "cmd".to_string(), "/K".to_string(), bat],
            "Windows Terminal",
        ),
        _ => (vec!["cmd".to_string(), "/K".to_string(), bat], "cmd"),
    }
}

#[cfg(windows)]
fn run_start(kind: &TerminalKind, bat: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let (args, label) = start_args(kind, bat);
    let output = std::process::Command::new("cmd")
        .args(["/C", "start"])
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("启动 {label} 失败: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{label} 启动失败 (exit code: {:?}): {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn launch_with_fallback(kind: &TerminalKind, bat: &Path) -> Result<(), String> {
    let result = run_start(kind, bat);
    if result.is_err() && *kind != TerminalKind::Cmd {
        log::warn!(
            "首选终端 {kind:?} 启动失败，回退到 cmd: {:?}",
            result.as_ref().err()
        );
        return run_start(&TerminalKind::Cmd, bat);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_args_per_terminal() {
        let bat = Path::new(r"C:\Temp\cc_switch_x.bat");
        assert_eq!(
            start_args(&TerminalKind::Cmd, bat).0,
            ["cmd", "/K", r"C:\Temp\cc_switch_x.bat"]
        );
        assert_eq!(
            start_args(&TerminalKind::WindowsTerminal, bat).0,
            ["wt", "cmd", "/K", r"C:\Temp\cc_switch_x.bat"]
        );
        assert_eq!(
            start_args(&TerminalKind::Pwsh, Path::new(r"C:\it's\x.bat")).0,
            ["pwsh", "-NoExit", "-Command", r"& 'C:\it''s\x.bat'"]
        );
        assert_eq!(
            start_args(&TerminalKind::PowerShell, bat).0[0],
            "powershell"
        );
    }
}
