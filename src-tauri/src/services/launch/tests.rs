use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use serial_test::serial;

use super::render::*;
use super::runner::{run, RunOutcome};
use super::*;
use crate::database::Database;
use crate::test_support::TestHome;

fn claude_provider(id: &str, url: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}") } }),
        None,
    )
}

fn codex_provider() -> Provider {
    Provider::with_id(
        "relay".into(),
        "Relay".into(),
        json!({
            "auth": { "OPENAI_API_KEY": "sk-codex" },
            "config": "model_provider = \"relay\"\nmodel = \"gpt-5\"\ndisable_response_storage = true\n\n[model_providers.relay]\nname = \"My Relay\"\nbase_url = \"https://relay.example/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n\n[mcp_servers.x]\ncommand = \"x\"\n"
        }),
        None,
    )
}

fn gemini_provider() -> Provider {
    Provider::with_id(
        "g".into(),
        "G".into(),
        json!({ "env": { "GEMINI_API_KEY": "AIza'key%", "GOOGLE_GEMINI_BASE_URL": "https://g.example", "GEMINI_MODEL": "gemini-2.5-pro" } }),
        None,
    )
}

fn grok_provider() -> Provider {
    Provider::with_id(
        "x".into(),
        "X".into(),
        json!({ "config": "[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nmodel = \"grok-4.5\"\nbase_url = \"https://x.example/v1\"\nname = \"X\"\napi_key = \"xai-secret\"\napi_backend = \"responses\"\ncontext_window = 500000\n" }),
        None,
    )
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn claude_plan_uses_a_private_settings_file() {
    let tmp = tempfile::tempdir().unwrap();
    let plan = build_plan(
        &AppType::Claude,
        &claude_provider("b", "https://b.example"),
        &["--resume".into(), "abc".into()],
        tmp.path(),
    )
    .unwrap();
    assert_eq!(plan.program, "claude");
    assert_eq!(plan.args[0], "--settings");
    assert_eq!(&plan.args[2..], ["--resume", "abc"]);
    let file = PathBuf::from(&plan.args[1]);
    assert_eq!(plan.temp_paths, vec![file.clone()]);
    let body: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(body["env"]["ANTHROPIC_BASE_URL"], "https://b.example");
    #[cfg(unix)]
    assert_eq!(mode(&file), 0o600);
    plan.cleanup();
    assert!(!file.exists());
}

#[test]
fn codex_plan_overrides_without_putting_the_key_on_the_command_line() {
    let tmp = tempfile::tempdir().unwrap();
    let plan = build_plan(&AppType::Codex, &codex_provider(), &[], tmp.path()).unwrap();
    assert_eq!(plan.program, "codex");
    let pairs: Vec<&str> = plan
        .args
        .iter()
        .skip(1)
        .step_by(2)
        .map(String::as_str)
        .collect();
    assert!(plan.args.iter().step_by(2).all(|a| a == "-c"));
    assert!(pairs.contains(&"model_provider=relay"));
    assert!(pairs.contains(&"model=gpt-5"));
    assert!(pairs.contains(&"disable_response_storage=true"));
    assert!(pairs.contains(&"model_providers.relay.base_url=https://relay.example/v1"));
    assert!(pairs.contains(&"model_providers.relay.name=My Relay"));
    assert!(pairs.contains(&"model_providers.relay.env_key=CC_SWITCH_CODEX_API_KEY"));
    assert!(pairs.contains(&"model_providers.relay.requires_openai_auth=false"));
    assert!(!pairs.iter().any(|p| p.contains("mcp_servers")));
    assert!(!plan.args.iter().any(|a| a.contains("sk-codex")));
    assert_eq!(
        plan.env,
        vec![(
            "CC_SWITCH_CODEX_API_KEY".to_string(),
            "sk-codex".to_string()
        )]
    );
    assert!(plan.temp_paths.is_empty());
}

#[test]
fn codex_values_that_look_like_other_toml_types_are_quoted() {
    let (args, _) = codex::overrides("model = \"123\"\nname = \"true\"\n", None).unwrap();
    assert!(args.contains(&"model=\"123\"".to_string()));
    assert!(args.contains(&"name=\"true\"".to_string()));
}

#[test]
fn gemini_plan_uses_env_and_api_key_auth() {
    let tmp = tempfile::tempdir().unwrap();
    let plan = build_plan(&AppType::Gemini, &gemini_provider(), &[], tmp.path()).unwrap();
    assert_eq!(plan.program, "gemini");
    assert!(plan.args.is_empty());
    assert!(plan
        .env
        .iter()
        .any(|(k, v)| k == "GOOGLE_GEMINI_BASE_URL" && v == "https://g.example"));
    let (_, sys) = plan
        .env
        .iter()
        .find(|(k, _)| k == "GEMINI_CLI_SYSTEM_SETTINGS_PATH")
        .unwrap();
    let body: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(sys).unwrap()).unwrap();
    assert_eq!(body["security"]["auth"]["selectedType"], "gemini-api-key");
    plan.cleanup();
}

#[test]
#[serial]
fn grok_plan_points_grok_home_at_an_overlay() {
    let home = TestHome::new();
    let real = home.path().join(".grok");
    std::fs::create_dir_all(real.join("sessions")).unwrap();
    std::fs::write(
        real.join("config.toml"),
        "[mcp_servers.fs]\ncommand = \"fs\"\n",
    )
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let plan = build_plan(&AppType::GrokBuild, &grok_provider(), &[], tmp.path()).unwrap();
    assert_eq!(plan.program, "grok");
    let (_, dir) = plan.env.iter().find(|(k, _)| k == "GROK_HOME").unwrap();
    let dir = PathBuf::from(dir);
    let config = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(config.contains("https://x.example/v1"));
    assert!(config.contains("[mcp_servers.fs]"));
    #[cfg(unix)]
    assert!(dir.join("sessions").is_dir(), "sessions are shared");
    plan.cleanup();
    assert!(!dir.exists());
    assert!(
        real.join("sessions").is_dir(),
        "cleanup never follows links"
    );
}

#[test]
fn other_apps_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let err = build_plan(&AppType::OpenCode, &grok_provider(), &[], tmp.path()).unwrap_err();
    assert_eq!(err.code(), "launch.unsupported_app");
}

// ---- AG-03: generated terminal command lines, per app and OS --------------

fn sample_plan(app: AppType) -> LaunchPlan {
    type Sample<'a> = (&'a str, Vec<&'a str>, Vec<(&'a str, &'a str)>, Vec<&'a str>);
    let (program, args, env, temp): Sample = match app {
        AppType::Claude => (
            "claude",
            vec!["--settings", "/tmp/claude_b_x Y.json"],
            vec![],
            vec!["/tmp/claude_b_x Y.json"],
        ),
        AppType::Codex => (
            "codex",
            vec![
                "-c",
                "model_providers.relay.name=My Relay",
                "-c",
                "model=gpt-5",
            ],
            vec![("CC_SWITCH_CODEX_API_KEY", "sk-it's%PATH%")],
            vec![],
        ),
        AppType::Gemini => (
            "gemini",
            vec![],
            vec![
                ("GEMINI_API_KEY", "AIza'k"),
                (
                    "GEMINI_CLI_SYSTEM_SETTINGS_PATH",
                    "/tmp/cc_switch_gemini_1.json",
                ),
            ],
            vec!["/tmp/cc_switch_gemini_1.json"],
        ),
        AppType::GrokBuild => (
            "grok",
            vec!["--resume", "s1"],
            vec![("GROK_HOME", "/tmp/cc_switch_grok_1")],
            vec!["/tmp/cc_switch_grok_1"],
        ),
        _ => unreachable!(),
    };
    LaunchPlan {
        app,
        program: program.into(),
        args: args.into_iter().map(String::from).collect(),
        env: env
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        temp_paths: temp.into_iter().map(PathBuf::from).collect(),
    }
}

fn zsh_wrap(cmd: &str) -> String {
    format!("'/bin/zsh' -lic {}", sh_quote(cmd))
}

fn bash_wrap(cmd: &str) -> String {
    format!("'/bin/bash' -ic {}", sh_quote(cmd))
}

#[test]
fn macos_claude_command_line() {
    assert_eq!(
        posix_lines(&sample_plan(AppType::Claude), zsh_wrap),
        r#"'/bin/zsh' -lic ''"'"'claude'"'"' '"'"'--settings'"'"' '"'"'/tmp/claude_b_x Y.json'"'"''
"#
    );
}

#[test]
fn macos_codex_command_line() {
    assert_eq!(
        posix_lines(&sample_plan(AppType::Codex), zsh_wrap),
        r#"export CC_SWITCH_CODEX_API_KEY='sk-it'"'"'s%PATH%'
'/bin/zsh' -lic ''"'"'codex'"'"' '"'"'-c'"'"' '"'"'model_providers.relay.name=My Relay'"'"' '"'"'-c'"'"' '"'"'model=gpt-5'"'"''
unset CC_SWITCH_CODEX_API_KEY
"#
    );
}

#[test]
fn macos_gemini_and_grok_command_lines() {
    assert_eq!(
        posix_lines(&sample_plan(AppType::Gemini), zsh_wrap),
        r#"export GEMINI_API_KEY='AIza'"'"'k'
export GEMINI_CLI_SYSTEM_SETTINGS_PATH='/tmp/cc_switch_gemini_1.json'
'/bin/zsh' -lic ''"'"'gemini'"'"''
unset GEMINI_API_KEY GEMINI_CLI_SYSTEM_SETTINGS_PATH
"#
    );
    assert_eq!(
        posix_lines(&sample_plan(AppType::GrokBuild), zsh_wrap),
        r#"export GROK_HOME='/tmp/cc_switch_grok_1'
'/bin/zsh' -lic ''"'"'grok'"'"' '"'"'--resume'"'"' '"'"'s1'"'"''
unset GROK_HOME
"#
    );
}

#[test]
fn linux_command_lines_for_all_four_apps() {
    for app in [
        AppType::Claude,
        AppType::Codex,
        AppType::Gemini,
        AppType::GrokBuild,
    ] {
        let plan = sample_plan(app.clone());
        let script = posix_lines(&plan, bash_wrap);
        let call = script
            .lines()
            .find(|l| l.starts_with("'/bin/bash'"))
            .expect("call line");
        // The wrapped command is one single-quoted word that sh turns back
        // into the exact argv.
        let inner = call.trim_start_matches("'/bin/bash' -ic ");
        let words = sh_words(inner);
        assert_eq!(words.len(), 1, "{app:?}: {call}");
        assert_eq!(
            sh_words(&words[0]),
            std::iter::once(plan.program.clone())
                .chain(plan.args.clone())
                .collect::<Vec<_>>()
        );
        assert!(!call.contains(&format!("{}=", "CC_SWITCH_CODEX_API_KEY")));
        let cleanup = posix_cleanup(&plan, Path::new("/tmp/cc_switch_launcher_1.sh"));
        assert!(cleanup.starts_with("rm -rf "));
        assert!(cleanup.ends_with("'/tmp/cc_switch_launcher_1.sh'"));
        assert_eq!(
            plan.program,
            program_for(&app).unwrap(),
            "terminal starts the app's own CLI"
        );
    }
}

/// Minimal POSIX word splitter for single/double quotes (test oracle).
fn sh_words(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                for d in chars.by_ref() {
                    if d == '\'' {
                        break;
                    }
                    cur.push(d);
                }
            }
            '"' => {
                in_word = true;
                for d in chars.by_ref() {
                    if d == '"' {
                        break;
                    }
                    cur.push(d);
                }
            }
            ' ' | '\n' if in_word => {
                words.push(std::mem::take(&mut cur));
                in_word = false;
            }
            ' ' | '\n' => {}
            _ => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    words
}

#[test]
fn windows_command_lines_for_all_four_apps() {
    assert_eq!(
        windows_lines(&sample_plan(AppType::Claude)),
        "call claude --settings \"/tmp/claude_b_x Y.json\"\r\ndel \"/tmp/claude_b_x Y.json\" >nul 2>&1\r\n"
    );
    assert_eq!(
        windows_lines(&sample_plan(AppType::Codex)),
        "set \"CC_SWITCH_CODEX_API_KEY=sk-it's%%PATH%%\"\r\ncall codex -c \"model_providers.relay.name=My Relay\" -c \"model=gpt-5\"\r\nset \"CC_SWITCH_CODEX_API_KEY=\"\r\n"
    );
    assert_eq!(
        windows_lines(&sample_plan(AppType::Gemini)),
        "set \"GEMINI_API_KEY=AIza'k\"\r\nset \"GEMINI_CLI_SYSTEM_SETTINGS_PATH=/tmp/cc_switch_gemini_1.json\"\r\ncall gemini\r\nset \"GEMINI_API_KEY=\"\r\nset \"GEMINI_CLI_SYSTEM_SETTINGS_PATH=\"\r\ndel \"/tmp/cc_switch_gemini_1.json\" >nul 2>&1\r\n"
    );
    assert_eq!(
        windows_lines(&sample_plan(AppType::GrokBuild)),
        "set \"GROK_HOME=/tmp/cc_switch_grok_1\"\r\ncall grok --resume s1\r\nset \"GROK_HOME=\"\r\nrmdir /s /q \"/tmp/cc_switch_grok_1\" >nul 2>&1\r\n"
    );
}

#[test]
fn windows_arg_quoting_escapes_percent_and_quotes() {
    assert_eq!(cmd_quote_arg("plain"), "plain");
    assert_eq!(cmd_quote_arg("a b"), "\"a b\"");
    assert_eq!(cmd_quote_arg("50%"), "\"50%%%%\"");
    assert_eq!(cmd_quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
    assert_eq!(cmd_quote_arg("a&b"), "\"a&b\"");
    assert_eq!(cmd_quote_arg(""), "\"\"");
}

// ---- AG-02: run, exit codes, signals, cleanup -----------------------------

#[cfg(unix)]
struct FakeCli {
    _dir: tempfile::TempDir,
    old_path: Option<std::ffi::OsString>,
    log: PathBuf,
}

#[cfg(unix)]
impl FakeCli {
    /// Put a fake `program` first on PATH; it records its argv and the
    /// content of `--settings` into a log, then runs `body`.
    fn install(program: &str, body: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log.txt");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{log}'\nif [ \"$1\" = --settings ]; then cat \"$2\" >> '{log}'; fi\nprintf 'KEY=%s\\n' \"$CC_SWITCH_CODEX_API_KEY\" >> '{log}'\n{body}\n",
            log = log.display()
        );
        let path = dir.path().join(program);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let old_path = std::env::var_os("PATH");
        let mut paths = vec![dir.path().to_path_buf()];
        if let Some(p) = &old_path {
            paths.extend(std::env::split_paths(p));
        }
        std::env::set_var("PATH", std::env::join_paths(paths).unwrap());
        Self {
            _dir: dir,
            old_path,
            log,
        }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

#[cfg(unix)]
impl Drop for FakeCli {
    fn drop(&mut self) {
        match &self.old_path {
            Some(p) => std::env::set_var("PATH", p),
            None => std::env::remove_var("PATH"),
        }
    }
}

#[cfg(unix)]
fn seed_live_configs() -> Vec<(PathBuf, Vec<u8>)> {
    let claude = crate::config::get_claude_settings_path();
    crate::config::write_json_file(
        &claude,
        &json!({ "env": { "ANTHROPIC_BASE_URL": "https://a.example", "ANTHROPIC_AUTH_TOKEN": "sk-a" } }),
    )
    .unwrap();
    let codex = crate::codex_config::get_codex_config_path();
    std::fs::create_dir_all(codex.parent().unwrap()).unwrap();
    std::fs::write(&codex, "model_provider = \"a\"\n").unwrap();
    [claude, codex]
        .into_iter()
        .map(|p| {
            let bytes = std::fs::read(&p).unwrap();
            (p, bytes)
        })
        .collect()
}

#[cfg(unix)]
fn assert_unchanged(files: &[(PathBuf, Vec<u8>)]) {
    for (path, bytes) in files {
        assert_eq!(
            &std::fs::read(path).unwrap(),
            bytes,
            "{} changed",
            path.display()
        );
    }
}

#[cfg(unix)]
#[test]
#[serial]
fn run_passes_the_exit_code_and_leaves_live_configs_alone() {
    let _home = TestHome::new();
    let live = seed_live_configs();
    let fake = FakeCli::install("claude", "exit 7");
    let tmp = tempfile::tempdir().unwrap();
    let plan = build_plan(
        &AppType::Claude,
        &claude_provider("b", "https://b.example"),
        &["-p".into(), "hi there".into()],
        tmp.path(),
    )
    .unwrap();
    let ((outcome, temp), writes) = crate::config::capture_writes(|| {
        let outcome = run(&plan, None).unwrap();
        (outcome, plan.temp_paths.clone())
    });
    assert_eq!(outcome, RunOutcome::Exited(7));
    assert!(
        writes.is_empty(),
        "run must not write any config: {writes:?}"
    );
    assert_unchanged(&live);
    assert!(temp.iter().all(|p| !p.exists()), "temp files removed");
    let log = fake.log();
    assert!(log.contains("--settings"));
    assert!(log.contains("hi there"));
    assert!(
        log.contains("https://b.example"),
        "the CLI saw provider B: {log}"
    );

    // Codex: the key reaches the CLI through the environment only.
    drop(fake);
    let fake = FakeCli::install("codex", "exit 0");
    let plan = build_plan(&AppType::Codex, &codex_provider(), &[], tmp.path()).unwrap();
    assert_eq!(run(&plan, None).unwrap(), RunOutcome::Exited(0));
    assert!(fake.log().contains("KEY=sk-codex"));
    assert!(fake
        .log()
        .contains("model_providers.relay.base_url=https://relay.example/v1"));
    assert_unchanged(&live);
}

#[cfg(unix)]
#[test]
#[serial]
fn interrupt_kills_the_cli_and_still_cleans_up() {
    let _home = TestHome::new();
    let _fake = FakeCli::install("claude", "kill -INT $$; sleep 1");
    let tmp = tempfile::tempdir().unwrap();
    let plan = build_plan(
        &AppType::Claude,
        &claude_provider("b", "https://b"),
        &[],
        tmp.path(),
    )
    .unwrap();
    let outcome = run(&plan, None).unwrap();
    assert_eq!(outcome, RunOutcome::Signaled(libc::SIGINT));
    assert_eq!(outcome.exit_code(), 130);
    assert!(plan.temp_paths.iter().all(|p| !p.exists()));
}

#[cfg(unix)]
#[test]
#[serial]
fn ctrl_c_on_the_runner_waits_for_the_cli() {
    let _home = TestHome::new();
    // The terminal delivers Ctrl-C to the whole foreground group: here the
    // runner gets it; it must survive, wait for the CLI and clean up.
    let _fake = FakeCli::install("claude", "kill -INT $PPID; sleep 0.2; exit 3");
    let tmp = tempfile::tempdir().unwrap();
    let plan = build_plan(
        &AppType::Claude,
        &claude_provider("b", "https://b"),
        &[],
        tmp.path(),
    )
    .unwrap();
    assert_eq!(run(&plan, None).unwrap(), RunOutcome::Exited(3));
    assert_eq!(runner::signals::last(), libc::SIGINT);
    assert!(plan.temp_paths.iter().all(|p| !p.exists()));
}

#[cfg(unix)]
#[test]
#[serial]
fn sigterm_is_forwarded_to_the_cli() {
    let _home = TestHome::new();
    let _fake = FakeCli::install("claude", "kill -TERM $PPID; exec sleep 5");
    let tmp = tempfile::tempdir().unwrap();
    let plan = build_plan(
        &AppType::Claude,
        &claude_provider("b", "https://b"),
        &[],
        tmp.path(),
    )
    .unwrap();
    let started = std::time::Instant::now();
    assert_eq!(
        run(&plan, None).unwrap(),
        RunOutcome::Signaled(libc::SIGTERM)
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(4));
    assert!(plan.temp_paths.iter().all(|p| !p.exists()));
}

#[test]
#[serial]
fn missing_cli_is_a_coded_error_and_cleans_up() {
    let _home = TestHome::new();
    let tmp = tempfile::tempdir().unwrap();
    let mut plan = build_plan(
        &AppType::Claude,
        &claude_provider("b", "https://b"),
        &[],
        tmp.path(),
    )
    .unwrap();
    plan.program = "cc-switch-no-such-cli".into();
    let err = run(&plan, None).unwrap_err();
    assert_eq!(err.code(), "launch.cli_not_found");
    assert!(plan.temp_paths.iter().all(|p| !p.exists()));
}

// ---- AG-09: resume with another provider ---------------------------------

#[test]
#[serial]
fn resume_with_provider_b_keeps_live_on_provider_a() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let state = AppState::new(db.clone());
    db.save_provider("claude", &claude_provider("a", "https://a.example"))
        .unwrap();
    db.save_provider("claude", &claude_provider("b", "https://b.example"))
        .unwrap();
    crate::services::ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let live_path = crate::config::get_claude_settings_path();
    let before = std::fs::read(&live_path).unwrap();

    let tmp = tempfile::tempdir().unwrap();
    let mut launched = None;
    resume_with_provider(
        &state,
        &AppType::Claude,
        "b",
        "claude --resume 1234-abcd",
        Some(tmp.path()),
        tmp.path(),
        |plan, cwd| {
            launched = Some((plan.clone(), cwd.map(Path::to_path_buf)));
            Ok(())
        },
    )
    .expect("resume");
    let (plan, cwd) = launched.expect("runner called");
    assert_eq!(cwd.as_deref(), Some(tmp.path()));
    assert_eq!(plan.program, "claude");
    assert_eq!(&plan.args[2..], ["--resume", "1234-abcd"]);
    let settings = std::fs::read_to_string(&plan.args[1]).unwrap();
    assert!(settings.contains("https://b.example"));
    assert_eq!(
        std::fs::read(&live_path).unwrap(),
        before,
        "live stays on A"
    );
    assert_eq!(
        crate::settings::get_current_provider(&AppType::Claude).as_deref(),
        Some("a")
    );
    plan.cleanup();

    let err = resume_with_provider(
        &state,
        &AppType::Claude,
        "b",
        "codex resume 1",
        None,
        tmp.path(),
        |_, _| Ok(()),
    )
    .unwrap_err();
    assert_eq!(err.code(), "launch.resume_command_mismatch");
}
