//! Quoting, PATH lookup and Warp primitives used by the terminal launcher and
//! by other callers that build shell or AppleScript strings (REF-14).

use std::path::{Path, PathBuf};

/// POSIX single-quote a value. Nothing inside single quotes is expanded
/// (`$()`, backticks, variables); an embedded `'` becomes `'"'"'`.
pub(crate) fn posix_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

/// Escape a value for the inside of an AppleScript string literal.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn applescript_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A complete AppleScript string literal, quotes included.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn applescript_string_literal(value: &str) -> String {
    format!("\"{}\"", applescript_escape(value))
}

/// First regular file named `name` on `PATH`, if any.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// `warp://action/new_tab?path=…` for a launcher script.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn warp_new_tab_url(script: &Path) -> String {
    let mut url = url::Url::parse("warp://action/new_tab").expect("static URL parses");
    url.query_pairs_mut()
        .append_pair("path", &script.to_string_lossy());
    url.to_string()
}

/// Body of the self-deleting launcher script Warp opens: it removes itself,
/// then `exec`s `exec_line` (already quoted by the caller).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn warp_launcher_script(exec_line: &str) -> String {
    format!("#!/usr/bin/env sh\n\nrm -- \"$0\"\n\nexec {exec_line}\n")
}

/// Open a new Warp tab that runs `exec_line`.
///
/// Warp's URI scheme opens a file rather than executing it unless the file is
/// executable and has no `.sh` suffix, so the command goes through a
/// self-deleting, mode-0755 launcher script. It is created in `dir` when given
/// (Warp then starts in that directory), otherwise in the system temp dir.
#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn launch_warp_exec(exec_line: &str, dir: Option<&Path>) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    let mut builder = tempfile::Builder::new();
    builder
        .disable_cleanup(true)
        .permissions(std::fs::Permissions::from_mode(0o755));
    let mut script = match dir {
        Some(dir) => builder.tempfile_in(dir),
        None => builder.tempfile(),
    }
    .map_err(|e| format!("Failed to create temporary script file for Warp: {e}"))?;

    script
        .write_all(warp_launcher_script(exec_line).as_bytes())
        .map_err(|e| format!("Failed to write to temporary script file for Warp: {e}"))?;

    let output = std::process::Command::new("open")
        .args(["-a", "Warp", &warp_new_tab_url(script.path())])
        .output()
        .map_err(|e| format!("Failed to launch Warp: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Failed to launch Warp (exit code: {:?}): {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_quote_neutralises_expansion_and_quotes() {
        assert_eq!(posix_single_quote("/tmp/a b"), "'/tmp/a b'");
        assert_eq!(posix_single_quote("$(rm -rf ~)"), "'$(rm -rf ~)'");
        assert_eq!(posix_single_quote("it's"), r#"'it'"'"'s'"#);
    }

    #[test]
    fn single_quote_round_trips_through_sh() {
        let tricky = r#"a'b"c$d`e\f g"#;
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("printf %s {}", posix_single_quote(tricky)))
            .output();
        if let Ok(out) = out {
            assert_eq!(String::from_utf8_lossy(&out.stdout), tricky);
        }
    }

    #[test]
    fn applescript_escaping() {
        assert_eq!(applescript_escape(r#"a\b"c"#), r#"a\\b\"c"#);
        assert_eq!(applescript_string_literal(r#"say "hi""#), r#""say \"hi\"""#);
    }

    #[test]
    fn warp_url_encodes_the_script_path() {
        assert_eq!(
            warp_new_tab_url(Path::new("/tmp/my dir/x")),
            "warp://action/new_tab?path=%2Ftmp%2Fmy+dir%2Fx"
        );
    }

    #[test]
    fn warp_launcher_removes_itself_then_execs() {
        let body = warp_launcher_script("sh '/tmp/x.sh'");
        assert!(body.starts_with("#!/usr/bin/env sh\n"));
        let rm = body.find("rm -- \"$0\"").unwrap();
        let exec = body.find("exec sh '/tmp/x.sh'").unwrap();
        assert!(rm < exec);
    }

    #[test]
    fn find_in_path_finds_sh() {
        if cfg!(unix) {
            assert!(find_in_path("sh").is_some());
            assert!(find_in_path("definitely-not-a-real-binary-xyz").is_none());
        }
    }
}
