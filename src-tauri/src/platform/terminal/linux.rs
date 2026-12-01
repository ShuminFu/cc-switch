//! Linux: run `sh <launcher>` in the preferred emulator, then in the first
//! known emulator found on PATH. Arguments go as argv, never through a shell.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::Path;
use std::process::Command;

use super::shared::find_in_path;
use super::TerminalKind;

/// Known emulators and the flag that makes them execute the remaining argv.
pub(super) const LINUX_TERMINALS: &[(&str, &[&str])] = &[
    ("x-terminal-emulator", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("xfce4-terminal", &["-x"]),
    ("mate-terminal", &["-x"]),
    ("lxterminal", &["-e"]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("wezterm", &["start", "--"]),
    ("ghostty", &["-e"]),
    ("foot", &[]),
    ("tilix", &["-e"]),
    ("xterm", &["-e"]),
];

/// Emulators to try, preferred first. An unknown preferred name gets `-e`.
pub(super) fn candidates(preferred: &str) -> Vec<(String, Vec<String>)> {
    let to_owned = |(name, prefix): &(&str, &[&str])| {
        (
            name.to_string(),
            prefix.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )
    };
    let mut order = Vec::new();
    if !preferred.is_empty() {
        match LINUX_TERMINALS.iter().find(|(name, _)| *name == preferred) {
            Some(found) => order.push(to_owned(found)),
            None => order.push((preferred.to_string(), vec!["-e".to_string()])),
        }
    }
    order.extend(
        LINUX_TERMINALS
            .iter()
            .filter(|(name, _)| *name != preferred)
            .map(to_owned),
    );
    order
}

/// `<terminal> <prefix…> sh <script>`.
pub(super) fn terminal_argv(terminal: &str, prefix: &[String], script: &Path) -> Vec<String> {
    let mut argv = vec![terminal.to_string()];
    argv.extend(prefix.iter().cloned());
    argv.extend(["sh".to_string(), script.to_string_lossy().into_owned()]);
    argv
}

fn exists(terminal: &str) -> bool {
    find_in_path(terminal).is_some()
        || ["/usr/bin", "/bin", "/usr/local/bin"]
            .iter()
            .any(|dir| Path::new(dir).join(terminal).is_file())
}

pub(super) fn launch(kind: &TerminalKind, script: &Path, cwd: Option<&Path>) -> Result<(), String> {
    let preferred = match kind {
        TerminalKind::Linux(name) => name.as_str(),
        _ => "",
    };
    let mut last_error = "No supported terminal emulator found".to_string();
    for (terminal, prefix) in candidates(preferred) {
        if !exists(&terminal) {
            continue;
        }
        let argv = terminal_argv(&terminal, &prefix, script);
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        if let Some(dir) = cwd.filter(|d| d.is_dir()) {
            cmd.current_dir(dir);
        }
        match cmd.spawn() {
            Ok(_) => return Ok(()),
            Err(e) => last_error = format!("Failed to launch {terminal}: {e}"),
        }
    }
    Err(last_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferred_terminal_comes_first_without_duplicates() {
        let order = candidates("kitty");
        assert_eq!(order[0], ("kitty".to_string(), vec![]));
        assert_eq!(order.iter().filter(|(n, _)| n == "kitty").count(), 1);
        assert_eq!(order.len(), LINUX_TERMINALS.len());

        let order = candidates("my-term");
        assert_eq!(order[0], ("my-term".to_string(), vec!["-e".to_string()]));
        assert_eq!(order.len(), LINUX_TERMINALS.len() + 1);

        assert_eq!(candidates("")[0].0, "x-terminal-emulator");
    }

    #[test]
    fn argv_passes_the_launcher_as_one_argument() {
        let argv = terminal_argv(
            "gnome-terminal",
            &["--".to_string()],
            Path::new("/tmp/my dir/x.sh"),
        );
        assert_eq!(argv, ["gnome-terminal", "--", "sh", "/tmp/my dir/x.sh"]);
    }
}
