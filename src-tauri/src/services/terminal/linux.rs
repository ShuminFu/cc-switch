//! Linux terminal launchers (gnome-terminal, konsole, xfce4-terminal, …).

use super::*;
use std::path::Path;

/// Linux: 根据用户首选终端启动
pub(crate) fn launch_linux_terminal(
    config_file: &std::path::Path,
    cwd: Option<&Path>,
) -> Result<(), String> {
    let shell = get_user_shell();
    let exec_line = build_exec_line(&shell, cwd);
    let final_cd_command = build_final_shell_cd_command(&shell, cwd);

    // Create temp script file
    let script_file = launch_temp_dir().join(format!(
        "{LAUNCH_FILE_PREFIX}launcher_{}.sh",
        secure_temp_token()
    ));
    let config_path = config_file.to_string_lossy();
    let provider_command = build_provider_command_line(&shell, &config_path, cwd);

    let script_content = format!(
        r#"#!/usr/bin/env sh
trap 'rm -f "{config_path}" "{script_file}"' EXIT
echo "Using provider-specific claude config:"
echo "{config_path}"
{provider_command}
{final_cd_command}
{exec_line}
"#,
        config_path = config_path,
        script_file = script_file.display(),
        provider_command = provider_command,
        final_cd_command = final_cd_command,
        exec_line = exec_line,
    );

    // SEC-04: created 0700 + O_EXCL in one step.
    write_private_script(&script_file, script_content.as_bytes())
        .map_err(|e| crate::tr!("terminal.writeScriptFailed", e))?;

    let result = spawn_script_in_terminal(&script_file);
    if result.is_err() {
        // Clean up on failure
        let _ = std::fs::remove_file(config_file);
    }
    result
}

/// Linux: run `script_file` with `sh` in the preferred terminal, then in each
/// known terminal emulator until one starts. Removes the script when none does.
pub(crate) fn spawn_script_in_terminal(script_file: &Path) -> Result<(), String> {
    use std::process::Command;

    let preferred = crate::settings::get_preferred_terminal();

    // Default terminal list with their arguments
    let default_terminals = [
        ("gnome-terminal", vec!["--"]),
        ("konsole", vec!["-e"]),
        ("xfce4-terminal", vec!["-e"]),
        ("mate-terminal", vec!["--"]),
        ("lxterminal", vec!["-e"]),
        ("alacritty", vec!["-e"]),
        ("kitty", vec!["-e"]),
        ("ghostty", vec!["-e"]),
    ];

    // Build terminal list: preferred terminal first (if specified), then defaults
    let terminals_to_try: Vec<(&str, Vec<&str>)> = if let Some(ref pref) = preferred {
        // Find the preferred terminal's args from default list
        let pref_args = default_terminals
            .iter()
            .find(|(name, _)| *name == pref.as_str())
            .map(|(_, args)| args.to_vec())
            .unwrap_or_else(|| vec!["-e"]); // Default args for unknown terminals

        let mut list = vec![(pref.as_str(), pref_args)];
        // Add remaining terminals as fallbacks
        for (name, args) in &default_terminals {
            if *name != pref.as_str() {
                list.push((*name, args.to_vec()));
            }
        }
        list
    } else {
        default_terminals
            .iter()
            .map(|(name, args)| (*name, args.to_vec()))
            .collect()
    };

    let mut last_error = crate::tr!("terminal.noneFound");

    for (terminal, args) in terminals_to_try {
        // Check if terminal exists in common paths
        let terminal_exists = ["/usr/bin", "/bin", "/usr/local/bin"]
            .iter()
            .any(|dir| Path::new(&format!("{dir}/{terminal}")).exists())
            || which_command(terminal);

        if terminal_exists {
            let result = Command::new(terminal)
                .args(&args)
                .arg("sh")
                .arg(script_file.to_string_lossy().as_ref())
                .spawn();

            match result {
                Ok(_) => return Ok(()),
                Err(e) => {
                    last_error = crate::tr!("terminal.execFailed", terminal, e);
                }
            }
        }
    }

    // Clean up on failure
    let _ = std::fs::remove_file(script_file);
    Err(last_error)
}

/// Check if a command exists using `which`
pub(crate) fn which_command(cmd: &str) -> bool {
    use std::process::Command;
    Command::new("which")
        .arg(cmd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}
