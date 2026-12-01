use super::argv::*;
use super::provider_launch::*;
use super::shell::*;
use super::*;
use std::path::Path;

#[test]
fn canonical_ids_map_legacy_aliases() {
    assert_eq!(canonical_terminal_id("iterm"), "iterm2");
    assert_eq!(canonical_terminal_id("iTerm"), "iterm2");
    assert_eq!(canonical_terminal_id("windows-terminal"), "wt");
    assert_eq!(canonical_terminal_id("konsole"), "konsole");
}

#[test]
fn launch_order_starts_with_preference_and_dedupes_fallbacks() {
    let all: Vec<&str> = launchers().iter().map(|l| l.id()).collect();
    let mut sorted = all.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), all.len(), "launcher ids must be unique");

    if let Some(last) = all.last() {
        let order = launch_order(Some(last));
        assert_eq!(order.first(), Some(last));
        let mut dedup = order.clone();
        dedup.sort_unstable();
        dedup.dedup();
        assert_eq!(dedup.len(), order.len());
    }
    // Unknown preference falls back to the platform defaults only.
    let order = launch_order(Some("definitely-not-a-terminal"));
    assert!(!order.contains(&"definitely-not-a-terminal"));
}

#[cfg(target_os = "linux")]
#[test]
fn linux_launchers_cover_common_terminals() {
    let ids: Vec<&str> = launchers().iter().map(|l| l.id()).collect();
    for expected in [
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "alacritty",
        "kitty",
    ] {
        assert!(ids.contains(&expected), "{expected} missing");
    }
}

#[test]
fn exec_launcher_passes_script_as_separate_argument() {
    let launcher = exec_launcher::ExecLauncher {
        id: "gnome-terminal",
        binary: "gnome-terminal",
        args: &["--"],
    };
    assert_eq!(
        launcher.command_args(Path::new("/tmp/a b/launch.sh")),
        vec!["--", "sh", "/tmp/a b/launch.sh"]
    );
    let xfce = exec_launcher::ExecLauncher {
        id: "xfce4-terminal",
        binary: "xfce4-terminal",
        args: &["-x"],
    };
    assert_eq!(
        xfce.command_args(Path::new("/tmp/s.sh")),
        vec!["-x", "sh", "/tmp/s.sh"]
    );
}

#[test]
fn windows_launchers_quote_script_for_powershell() {
    use windows_launcher::{WinKind, WinLauncher};
    let ps = WinLauncher {
        id: "powershell",
        kind: WinKind::PowerShell,
    };
    assert_eq!(
        ps.start_args(Path::new(r"C:\Users\o'neil\run.bat")),
        vec![
            "powershell",
            "-NoExit",
            "-Command",
            r"& 'C:\Users\o''neil\run.bat'"
        ]
    );
    let wt = WinLauncher {
        id: "wt",
        kind: WinKind::WindowsTerminal,
    };
    assert_eq!(
        wt.start_args(Path::new(r"C:\t\run.bat")),
        vec!["wt", "cmd", "/K", r"C:\t\run.bat"]
    );
}

#[test]
fn unix_script_cleans_up_itself_and_extra_files() {
    let script = build_unix_script(
        Path::new("/tmp/x/launch.sh"),
        "echo hi\n",
        &[Path::new("/tmp/x/it's.json")],
    );
    assert!(script.starts_with("#!/usr/bin/env sh\n"));
    assert!(script.contains("rm -f -- '/tmp/x/launch.sh' '/tmp/x/it'\"'\"'s.json'"));
    assert!(script.contains("trap cc_switch_cleanup EXIT"));
    assert!(script.ends_with("echo hi\n"));
}

#[test]
fn batch_script_uses_crlf_and_deletes_cleanup_files() {
    let script = build_batch_script("echo a\necho b", &[Path::new(r"C:\t\cfg%1.json")]);
    assert!(script.starts_with("@echo off\r\necho a\r\necho b\r\n"));
    assert!(script.contains("del \"C:\\t\\cfg%%1.json\" >nul 2>&1\r\n"));
    assert!(script.ends_with("del \"%~f0\" >nul 2>&1\r\n"));
}

#[cfg(unix)]
#[test]
fn resume_script_body_quotes_cwd_and_keeps_shell_open() {
    let body = build_resume_script_body("claude --resume abc", Some("/tmp/it's here"));
    assert!(body.starts_with("cd '/tmp/it'\"'\"'s here' || exit 1\nclaude --resume abc\n"));
    assert!(body.contains("exec "));
}

#[cfg(unix)]
#[test]
fn launcher_script_is_private_and_executable() {
    use std::os::unix::fs::PermissionsExt;
    let spec = write_launcher_script("unit test", "true", &[]).expect("script");
    let mode = std::fs::metadata(&spec.script)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o700);
    let _ = std::fs::remove_file(&spec.script);
}

#[cfg(unix)]
fn set_test_executable(path: &Path, executable: bool) {
    use std::os::unix::fs::PermissionsExt;

    let mode = if executable { 0o755 } else { 0o644 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .expect("fixture permissions should be set");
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
fn test_build_provider_command_line_uses_user_shell_environment() {
    assert_eq!(
        build_provider_command_line("/bin/zsh", "/tmp/claude config.json", None),
        "'/bin/zsh' -lic 'claude --settings '\"'\"'/tmp/claude config.json'\"'\"''"
    );
    assert_eq!(
        build_provider_command_line(
            "/bin/bash",
            "/tmp/claude config.json",
            Some(Path::new("/tmp/project"))
        ),
        r#"'/bin/bash' -ic 'cd '"'"'/tmp/project'"'"' && claude --settings '"'"'/tmp/claude config.json'"'"''"#
    );
    assert_eq!(
        build_provider_command_line(
            "/bin/sh",
            "/tmp/claude config.json",
            Some(Path::new("/tmp/project O'Brien"))
        ),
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
    // $SHELL 未设置时应按平台 fallback
    // 此测试验证 fallback 逻辑，但不验证环境变量值（取决于运行环境）
    let shell = get_user_shell();
    // 至少应返回一个合法的绝对路径
    assert!(valid_user_shell_path(&shell));
    // basename 应为合法 shell 名
    let basename = shell.rsplit('/').next().unwrap_or("sh");
    assert!(["sh", "bash", "zsh", "fish", "dash"].contains(&basename));
}

#[cfg(unix)]
#[test]
fn test_valid_user_shell_path() {
    let temp = tempfile::tempdir().expect("temp dir should be created");
    let executable_zsh = temp.path().join("zsh");
    std::fs::write(&executable_zsh, "#!/usr/bin/env sh\n")
        .expect("shell fixture should be written");
    set_test_executable(&executable_zsh, true);

    let executable_fish_dir = temp.path().join("homebrew dir/bin");
    std::fs::create_dir_all(&executable_fish_dir)
        .expect("shell fixture directory should be created");
    let executable_fish = executable_fish_dir.join("fish");
    std::fs::write(&executable_fish, "#!/usr/bin/env sh\n")
        .expect("shell fixture should be written");
    set_test_executable(&executable_fish, true);

    let non_executable_bash = temp.path().join("bash");
    std::fs::write(&non_executable_bash, "#!/usr/bin/env sh\n")
        .expect("shell fixture should be written");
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
fn resolve_launch_cwd_accepts_existing_directory() {
    let resolved = resolve_launch_cwd(Some(std::env::temp_dir().to_string_lossy().into_owned()))
        .expect("temp dir should resolve")
        .expect("temp dir should be present");

    assert!(resolved.is_dir());
}

#[test]
fn resolve_launch_cwd_rejects_missing_directory() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock should be after epoch")
        .as_nanos();
    let missing = std::env::temp_dir().join(format!("cc-switch-missing-{unique}"));

    let error = resolve_launch_cwd(Some(missing.to_string_lossy().into_owned()))
        .expect_err("missing directory should fail");

    assert!(error.contains("目录不存在"));
}

#[test]
fn iterm2_applescript_cold_start_avoids_current_window_before_one_exists() {
    let script = build_macos_iterm2_applescript(Path::new("/tmp/cc_switch_launcher.sh"));

    let cold_start_branch = script
        .split("else\n        activate")
        .nth(1)
        .expect("cold start branch should be present")
        .split("    end if\n    tell current session")
        .next()
        .expect("cold start branch should end before writing command");

    assert!(cold_start_branch.contains("repeat while (count of windows) = 0"));
    assert!(cold_start_branch.contains("create window with default profile"));
    assert!(!cold_start_branch.contains("tell current window"));
    assert!(!cold_start_branch.contains("create tab with default profile"));
}

#[test]
fn iterm2_applescript_keeps_new_tab_behavior_for_existing_windows() {
    let script = build_macos_iterm2_applescript(Path::new("/tmp/cc_switch_launcher.sh"));

    let running_branch = script
        .split("if was_running then")
        .nth(1)
        .expect("already-running branch should be present")
        .split("else\n        activate")
        .next()
        .expect("already-running branch should end before cold start branch");

    assert!(running_branch.contains("if (count of windows) = 0 then"));
    assert!(running_branch.contains("create window with default profile"));
    assert!(running_branch.contains("create tab with default profile"));
}

/// Terminal `activate` creates a default empty window on cold start; `launch` does not.
#[test]
fn terminal_applescript_cold_start_uses_launch_before_do_script() {
    let script = build_macos_terminal_applescript(Path::new("/tmp/cc_switch_launcher.sh"));

    assert!(
        script.contains(r#"set was_running to application "Terminal" is running"#),
        "missing was_running detection:\n{script}"
    );
    // Cold launches avoid `activate` until after `do script`, so no default empty window is created first.
    assert!(
        script
            .contains("else\n        launch\n        do script launcher_script\n        activate"),
        "cold start should launch before activating:\n{script}"
    );
    // Already-running launches should create a fresh session.
    assert!(
        script
            .contains("if was_running then\n        activate\n        do script launcher_script\n"),
        "already-running branch should use bare do script:\n{script}"
    );
    assert!(
        script.contains(r#"set launcher_script to "exec sh '/tmp/cc_switch_launcher.sh'""#),
        "Terminal should replace the auto-created shell:\n{script}"
    );
}

/// Restored windows should not receive the launcher command.
#[test]
fn terminal_applescript_does_not_hijack_restored_windows() {
    let script = build_macos_terminal_applescript(Path::new("/tmp/cc_switch_launcher.sh"));
    assert!(
        !script.contains(" in window 1"),
        "should not inject into an existing/restored Terminal window:\n{script}"
    );
    assert!(
        !script.contains("count of windows"),
        "should not infer restored-window safety from window count:\n{script}"
    );
}

/// Ghostty cold starts use `initial-command`; warm starts use the scripting dictionary.
#[test]
fn ghostty_applescript_cold_start_uses_initial_command() {
    let script = build_macos_ghostty_applescript(Path::new("/tmp/cc_switch_launcher.sh"));

    // Warm launches execute through the AppleScript command property, not `open -na ... -e`.
    assert!(
        script.contains(r#"set launcher_command to "sh '/tmp/cc_switch_launcher.sh'""#),
        "missing launcher_command:\n{script}"
    );
    assert!(script.contains("if was_running then"));
    assert!(script.contains("new window with configuration {command:launcher_command}"));
    assert!(
        !script.contains(" --args -e"),
        "should not execute through open -na -e:\n{script}"
    );
    // Cold launches make Ghostty's first default surface execute the launcher.
    assert!(script.contains(r#"set was_running to application "Ghostty" is running"#));
    assert!(
        script.contains(
            r#"do shell script "open -na Ghostty --args --quit-after-last-window-closed=true " & quoted form of ("--initial-command=" & launcher_command)"#
        ),
        "cold start should use initial-command:\n{script}"
    );
    assert!(
        !script.contains("--initial-window=false"),
        "should not rely on initial-window=false:\n{script}"
    );
    assert!(
        !script.contains("delay 0.5"),
        "should not rely on a fixed delay:\n{script}"
    );
    assert!(
        !script.contains("old_ids"),
        "should not track default windows for closing:\n{script}"
    );
    assert!(
        !script.contains("close window"),
        "should not close a default window:\n{script}"
    );
}

#[test]
fn dash_c_command_wraps_script_path_inside_quoted_arg() {
    // The script path must stay inside the `-c` string, not as a bare argv.
    let s = build_macos_dash_c_command(Path::new("/tmp/cc_switch_launcher_1.sh"));
    assert_eq!(s, "exec sh '/tmp/cc_switch_launcher_1.sh'");

    // Spaces and single quotes must stay shell-safe too.
    let s2 = build_macos_dash_c_command(Path::new("/Users/me/it's dir/x.sh"));
    assert_eq!(s2, r#"exec sh '/Users/me/it'"'"'s dir/x.sh'"#);
}

/// AppleScript launchers need both shell-path quoting and AppleScript string quoting.
#[test]
fn applescript_builders_safely_quote_special_paths() {
    // First shell-quote the path, then wrap the whole command as an AppleScript string.
    let expected = r#""sh '/Users/me/it'\"'\"'s dir/x.sh'""#;
    let p = Path::new("/Users/me/it's dir/x.sh");
    assert_eq!(applescript_launcher_command(p), expected);
    assert_eq!(
        applescript_exec_launcher_command(p),
        r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#
    );
    assert!(
        build_macos_terminal_applescript(p)
            .contains(r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#),
        "Terminal did not quote safely"
    );
    assert!(
        build_macos_iterm2_applescript(p).contains(r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#),
        "iTerm2 did not quote safely"
    );
    assert!(
        build_macos_ghostty_applescript(p).contains(expected),
        "Ghostty did not keep the non-exec launcher"
    );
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

// ─── exact argv per launcher (CCS-206 command-construction matrix) ──────

#[test]
fn linux_launcher_argv_matrix() {
    let script = Path::new("/tmp/cc switch/launch.sh");
    let expected: &[(&str, &str, &[&str])] = &[
        (
            "gnome-terminal",
            "gnome-terminal",
            &["--", "sh", "/tmp/cc switch/launch.sh"],
        ),
        (
            "konsole",
            "konsole",
            &["-e", "sh", "/tmp/cc switch/launch.sh"],
        ),
        (
            "xfce4-terminal",
            "xfce4-terminal",
            &["-x", "sh", "/tmp/cc switch/launch.sh"],
        ),
        (
            "mate-terminal",
            "mate-terminal",
            &["--", "sh", "/tmp/cc switch/launch.sh"],
        ),
        (
            "lxterminal",
            "lxterminal",
            &["-e", "sh", "/tmp/cc switch/launch.sh"],
        ),
        (
            "alacritty",
            "alacritty",
            &["-e", "sh", "/tmp/cc switch/launch.sh"],
        ),
        ("kitty", "kitty", &["-e", "sh", "/tmp/cc switch/launch.sh"]),
        (
            "ghostty",
            "ghostty",
            &["-e", "sh", "/tmp/cc switch/launch.sh"],
        ),
        (
            "wezterm",
            "wezterm",
            &["start", "--", "sh", "/tmp/cc switch/launch.sh"],
        ),
    ];
    let launchers = exec_launcher::LINUX_LAUNCHERS;
    assert_eq!(launchers.len(), expected.len());
    for (launcher, (id, binary, argv)) in launchers.iter().zip(expected) {
        assert_eq!(launcher.id, *id);
        assert_eq!(launcher.binary, *binary);
        assert_eq!(launcher.command_args(script), *argv, "{id}");
    }
}

#[test]
fn windows_launcher_argv_matrix() {
    use windows_launcher::WINDOWS_LAUNCHERS;
    let bat = Path::new(r"C:\Users\me\AppData\Local\Temp\resume_1.bat");
    let bat_s = r"C:\Users\me\AppData\Local\Temp\resume_1.bat";
    let expected: &[(&str, Vec<String>)] = &[
        ("cmd", vec!["cmd".into(), "/K".into(), bat_s.into()]),
        (
            "powershell",
            vec![
                "powershell".into(),
                "-NoExit".into(),
                "-Command".into(),
                format!("& '{bat_s}'"),
            ],
        ),
        (
            "wt",
            vec!["wt".into(), "cmd".into(), "/K".into(), bat_s.into()],
        ),
    ];
    assert_eq!(WINDOWS_LAUNCHERS.len(), expected.len());
    for (launcher, (id, argv)) in WINDOWS_LAUNCHERS.iter().zip(expected) {
        assert_eq!(launcher.id, *id);
        assert_eq!(&launcher.start_args(bat), argv, "{id}");
    }
    // What actually runs: cmd /C start <args...>
    let args = WINDOWS_LAUNCHERS[2].start_args(bat);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    assert_eq!(
        windows_start_argv(&args),
        vec!["/C", "start", "wt", "cmd", "/K", bat_s]
    );
}

#[test]
fn macos_open_app_argv_matrix() {
    let script = Path::new("/tmp/cc switch/launch.sh");
    let dash_c = "exec sh '/tmp/cc switch/launch.sh'";
    for (app, e_flag) in [
        ("Alacritty", true),
        ("kitty", false),
        ("WezTerm", true),
        ("Kaku", true),
        ("Ghostty", true),
    ] {
        let mut expected = vec!["-na", app, "--args"];
        if e_flag {
            expected.push("-e");
        }
        expected.extend(["sh", "-c", dash_c]);
        assert_eq!(macos_open_app_args(app, script, e_flag), expected, "{app}");
    }
}

#[test]
fn macos_warp_trampoline_and_url() {
    let script = Path::new("/tmp/it's/launch.sh");
    let trampoline = warp_trampoline_script(script);
    assert!(trampoline.starts_with("#!/usr/bin/env sh\n"));
    assert!(trampoline.contains("rm -- \"$0\""));
    assert!(trampoline.contains("exec sh '/tmp/it'\"'\"'s/launch.sh'"));
    assert_eq!(
        warp_new_tab_url(Path::new("/tmp/a b/t")),
        "warp://action/new_tab?path=%2Ftmp%2Fa+b%2Ft"
    );
}

#[test]
fn macos_applescript_launchers_exec_the_quoted_script() {
    let script = Path::new("/tmp/a\"b/launch.sh");
    for applescript in [
        build_macos_terminal_applescript(script),
        build_macos_iterm2_applescript(script),
    ] {
        // AppleScript literal wrapping `exec sh '<path>'`, with `"` escaped.
        assert!(
            applescript.contains("\"exec sh '/tmp/a\\\"b/launch.sh'\""),
            "{applescript}"
        );
    }
    assert!(build_macos_ghostty_applescript(script).contains("\"sh '/tmp/a\\\"b/launch.sh'\""));
}

/// Real-launch check for the Linux terminals installed on this machine:
/// each launcher must actually open a window that runs our script.
/// Needs an X server: `xvfb-run -a dbus-run-session -- cargo test --lib
/// real_linux_terminals -- --ignored --nocapture`.
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn real_linux_terminals_run_the_launch_script() {
    let mut tried = Vec::new();
    let mut failures = Vec::new();
    for launcher in launchers() {
        if !launcher.available() {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        // A path with spaces and shell metacharacters must reach the script
        // verbatim (no word splitting, no command substitution).
        let tricky = dir.path().join("work dir $(touch pwned)");
        std::fs::create_dir_all(&tricky).unwrap();
        let marker = tricky.join("ran");
        let script = dir.path().join("launch.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf ok > '{}'\nsleep 1\n",
                marker.display().to_string().replace('\'', "'\\''")
            ),
        )
        .unwrap();
        let spec = LaunchSpec {
            script: script.clone(),
        };
        let id = launcher.id();
        tried.push(id);
        if let Err(e) = launcher.launch(&spec) {
            failures.push(format!("{id}: launch failed: {e}"));
            continue;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !marker.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !marker.exists() {
            failures.push(format!("{id}: script did not run within 20s"));
        }
        assert!(
            !dir.path().join("pwned").exists(),
            "{id}: shell expansion happened"
        );
        println!("{id}: {}", if marker.exists() { "ok" } else { "FAILED" });
    }
    assert!(!tried.is_empty(), "no Linux terminal installed");
    assert!(failures.is_empty(), "{failures:?}");
}

/// Real-launch check on Windows: cmd and PowerShell (and Windows Terminal
/// when installed) must open a window that runs our batch script.
/// Run: `cargo test --lib real_windows_terminals -- --ignored --nocapture`.
#[cfg(target_os = "windows")]
#[test]
#[ignore]
fn real_windows_terminals_run_the_launch_script() {
    let mut failures = Vec::new();
    let mut tried = Vec::new();
    for launcher in launchers() {
        let id = launcher.id();
        if id == "wt"
            && std::process::Command::new("where")
                .arg("wt")
                .output()
                .map(|o| !o.status.success())
                .unwrap_or(true)
        {
            println!("wt: not installed, skipped");
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let tricky = dir.path().join("work dir & echo pwned");
        std::fs::create_dir_all(&tricky).unwrap();
        let marker = tricky.join("ran.txt");
        let script = dir.path().join("launch.bat");
        std::fs::write(
            &script,
            format!("@echo off\r\necho ok> \"{}\"\r\n", marker.display()),
        )
        .unwrap();
        tried.push(id);
        // The window stays open (cmd /K, powershell -NoExit) exactly like a
        // real session; launch() must still return promptly.
        let (tx, rx) = std::sync::mpsc::channel();
        let launch_script = script.clone();
        std::thread::spawn(move || {
            let _ = tx.send(launcher.launch(&LaunchSpec {
                script: launch_script,
            }));
        });
        let launched = rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap_or_else(|_| Err("launch() did not return within 30s".to_string()));
        if let Err(e) = launched {
            failures.push(format!("{id}: launch failed: {e}"));
            continue;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !marker.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        if !marker.exists() {
            failures.push(format!("{id}: script did not run within 30s"));
        }
        println!("{id}: {}", if marker.exists() { "ok" } else { "FAILED" });
    }
    assert!(tried.contains(&"cmd"), "cmd launcher missing");
    assert!(failures.is_empty(), "{failures:?}");
}

/// Real-launch check on macOS for Terminal.app plus any other supported
/// terminal app that is installed. Run: `cargo test --lib
/// real_macos_terminals -- --ignored --nocapture`.
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn real_macos_terminals_run_the_launch_script() {
    let installed = |app: &str| {
        [
            "/Applications",
            "/System/Applications/Utilities",
            "/Applications/Utilities",
        ]
        .iter()
        .any(|d| Path::new(d).join(format!("{app}.app")).exists())
    };
    let app_for = |id: &str| match id {
        "terminal" => "Terminal",
        "iterm2" => "iTerm",
        "warp" => "Warp",
        "ghostty" => "Ghostty",
        "alacritty" => "Alacritty",
        "kitty" => "kitty",
        "wezterm" => "WezTerm",
        "kaku" => "Kaku",
        _ => "",
    };
    let mut failures = Vec::new();
    let mut tried = Vec::new();
    for launcher in launchers() {
        let id = launcher.id();
        if !installed(app_for(id)) {
            println!("{id}: not installed, skipped");
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let tricky = dir.path().join("work dir $(touch pwned)");
        std::fs::create_dir_all(&tricky).unwrap();
        let marker = tricky.join("ran");
        let script = dir.path().join("launch.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf ok > '{}'\n",
                marker.display().to_string().replace('\'', "'\\''")
            ),
        )
        .unwrap();
        tried.push(id);
        if let Err(e) = launcher.launch(&LaunchSpec { script }) {
            failures.push(format!("{id}: launch failed: {e}"));
            continue;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !marker.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        if !marker.exists() {
            failures.push(format!("{id}: script did not run within 30s"));
        }
        assert!(
            !dir.path().join("pwned").exists(),
            "{id}: shell expansion happened"
        );
        println!("{id}: {}", if marker.exists() { "ok" } else { "FAILED" });
    }
    assert!(tried.contains(&"terminal"), "Terminal.app not found");
    assert!(failures.is_empty(), "{failures:?}");
}

/// CCS-1024: a Codex provider runs with a generated `CODEX_HOME` that holds
/// its base URL and key.
#[test]
fn codex_launch_plan_writes_a_private_codex_home() {
    let config = serde_json::json!({
        "auth": { "OPENAI_API_KEY": "sk-codex-launch-test-1234" },
        "config": "model_provider = \"relay\"\nmodel = \"gpt-5\"\n\n[model_providers.relay]\nname = \"relay\"\nbase_url = \"https://relay.example/v1\"\nwire_api = \"responses\"\n"
    });
    let plan = plan_launch(&crate::app_config::AppType::Codex, &config, "relay/1").unwrap();
    assert_eq!(plan.tool, "codex");
    let home = plan.temp_dirs[0].clone();
    let env: std::collections::HashMap<_, _> = plan.env.iter().cloned().collect();
    assert_eq!(env["CODEX_HOME"], home.to_string_lossy());
    assert_eq!(env["OPENAI_API_KEY"], "sk-codex-launch-test-1234");
    let toml = std::fs::read_to_string(home.join("config.toml")).unwrap();
    assert!(toml.contains("base_url = \"https://relay.example/v1\""));
    assert!(toml.contains("model_provider = \"relay\""));
    let auth = std::fs::read_to_string(home.join("auth.json")).unwrap();
    assert!(auth.contains("sk-codex-launch-test-1234"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&home), 0o700);
        assert_eq!(mode(&home.join("auth.json")), 0o600);
        assert_eq!(mode(&home.join("config.toml")), 0o600);

        // The launcher removes the directory once codex exits.
        let body = provider_script_body(&plan, None, None);
        assert!(body.contains("codex"), "{body}");
        assert!(
            body.contains(&format!("rm -rf -- '{}'", home.display())),
            "{body}"
        );
        assert!(body.contains("unset CODEX_HOME OPENAI_API_KEY"), "{body}");
        assert!(
            !body.contains("sk-codex-launch-test-1234"),
            "no key in the script"
        );
    }
    plan.cleanup();
    assert!(!home.exists());
}

/// CCS-1024: a Codex provider whose key lives only in the TOML still gets it.
#[test]
fn codex_launch_plan_reads_a_bearer_token_from_toml() {
    let config = serde_json::json!({
        "config": "model_provider = \"r\"\n[model_providers.r]\nbase_url = \"https://r.example\"\nexperimental_bearer_token = \"tok-in-toml-5678\"\n"
    });
    let plan = plan_launch(&crate::app_config::AppType::Codex, &config, "r").unwrap();
    let auth = std::fs::read_to_string(plan.temp_dirs[0].join("auth.json")).unwrap();
    assert!(auth.contains("tok-in-toml-5678"));
    plan.cleanup();
}

/// CCS-1024: Gemini exports its env block (key and base URL once each).
#[test]
fn gemini_launch_plan_exports_the_env_block() {
    let config = serde_json::json!({
        "env": {
            "GEMINI_API_KEY": "AIza-test",
            "GOOGLE_GEMINI_BASE_URL": "https://g.example",
            "bad name; rm -rf /": "x"
        },
        "config": {}
    });
    let plan = plan_launch(&crate::app_config::AppType::Gemini, &config, "g").unwrap();
    assert_eq!(plan.tool, "gemini");
    let names: Vec<&str> = plan.env.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names, vec!["GEMINI_API_KEY", "GOOGLE_GEMINI_BASE_URL"]);
    assert!(plan.temp_dirs.is_empty() && plan.temp_files.is_empty());
}

#[test]
fn claude_env_vars_are_not_duplicated() {
    let config = serde_json::json!({
        "env": { "ANTHROPIC_BASE_URL": "https://a.example", "ANTHROPIC_AUTH_TOKEN": "sk-x" }
    });
    assert_eq!(extract_env_vars_from_config(&config).len(), 2);
}

#[test]
fn batch_set_lines_escape_percent_and_reject_quotes() {
    assert_eq!(batch_set_line("K", "a%b&c").unwrap(), "set \"K=a%%b&c\"");
    assert!(batch_set_line("K", "a\"b").is_err());
    assert!(batch_set_line("1K", "v").is_err());
}
