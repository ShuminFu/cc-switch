//! The one Warp launcher (REF-05), shared by the provider terminal
//! (`commands::misc`) and session resume (`session_manager`).
//!
//! Warp has no "run this command" CLI; it opens `warp://action/new_tab?path=…`
//! and executes `path` when it is an executable file without a `.sh`
//! extension (a `.sh` would be opened as a document). So we write a tiny
//! self-deleting wrapper script that `exec`s the real command.

/// The `warp://action/new_tab` URL that runs `script_path` in a new tab.
pub(crate) fn warp_new_tab_url(script_path: &str) -> String {
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("path", script_path)
        .finish();
    format!("warp://action/new_tab?{query}")
}

/// Body of the self-deleting wrapper that `exec`s `exec_command`.
pub(crate) fn warp_wrapper_script(exec_command: &str) -> String {
    format!("#!/usr/bin/env sh\n\nrm -- \"$0\"\n\nexec {exec_command}\n")
}

/// Open a new Warp tab running `exec_command`.
///
/// The wrapper is created in `script_dir` when given (Warp starts the tab in
/// the script's directory, which session resume relies on), otherwise in the
/// private launch temp dir. It is owner-only (0700) and removes itself first
/// thing; if Warp fails to start, it is removed here.
#[cfg(unix)]
pub(crate) fn launch_warp(
    exec_command: &str,
    script_dir: Option<&std::path::Path>,
) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    let dir = script_dir
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(super::launch_temp_dir);
    let mut script_file = tempfile::Builder::new()
        .prefix(super::LAUNCH_FILE_PREFIX)
        .disable_cleanup(true)
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempfile_in(&dir)
        .map_err(|e| format!("Failed to create temporary script file for launching Warp: {e}"))?;
    script_file
        .write_all(warp_wrapper_script(exec_command).as_bytes())
        .map_err(|e| format!("Failed to write to temporary script file for Warp: {e}"))?;
    let script_path = script_file.path().to_path_buf();
    drop(script_file);

    let output = Command::new("open")
        .args([
            "-a",
            "Warp",
            &warp_new_tab_url(&script_path.to_string_lossy()),
        ])
        .output();
    let result = match output {
        Err(e) => Err(crate::tr!("terminal.warpLaunchFailed", e)),
        Ok(output) if !output.status.success() => Err(crate::tr!(
            "terminal.warpExitFailed",
            code = format!("{:?}", output.status.code()),
            stderr = super::decode_command_output(&output.stderr)
        )),
        Ok(_) => Ok(()),
    };
    if result.is_err() {
        let _ = std::fs::remove_file(&script_path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warp_url_carries_the_script_path() {
        let url = warp_new_tab_url("/tmp/dir with space/cc_switch_x");
        assert_eq!(
            url,
            "warp://action/new_tab?path=%2Ftmp%2Fdir+with+space%2Fcc_switch_x"
        );
    }

    #[test]
    fn wrapper_removes_itself_then_execs() {
        let script = warp_wrapper_script("claude --resume abc");
        assert!(script.starts_with("#!/usr/bin/env sh\n"));
        let rm = script.find("rm -- \"$0\"").unwrap();
        let exec = script.find("exec claude --resume abc").unwrap();
        assert!(rm < exec);
    }
}
