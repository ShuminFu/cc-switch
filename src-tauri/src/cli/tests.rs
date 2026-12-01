use std::sync::Arc;

use serde_json::Value;
use serial_test::serial;

use super::*;
use crate::database::Database;
use crate::local_api::tests::{seed, start_test_server, RecordingSink, TestHome};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn run_cli(list: &[&str]) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args(list), &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn parses_commands_and_flags() {
    let (cmd, opts) = parse(&args(&["switch", "claude", "My Provider", "--yes"])).unwrap();
    assert_eq!(
        cmd,
        Command::Switch {
            app: "claude".into(),
            provider: "My Provider".into()
        }
    );
    assert!(opts.yes);
    let (cmd, opts) = parse(&args(&["profile", "activate", "X", "--scope=codex", "-q"])).unwrap();
    assert_eq!(
        cmd,
        Command::ProfileActivate {
            profile: "X".into()
        }
    );
    assert_eq!(opts.scope.as_deref(), Some("codex"));
    assert!(opts.quiet);
    assert_eq!(parse(&args(&[])).unwrap().0, Command::Help);
    assert_eq!(
        parse(&args(&["usage", "today", "codex"])).unwrap().0,
        Command::UsageToday {
            app: Some("codex".into())
        }
    );
    assert!(parse(&args(&["switch", "claude"])).is_err());
    assert!(parse(&args(&["--bogus", "list"])).is_err());
    assert!(parse(&args(&["--direct", "--remote", "list"])).is_err());
    assert!(parse(&args(&["frobnicate"])).is_err());
}

#[test]
fn parses_statusline_commands() {
    assert_eq!(
        parse(&args(&["statusline"])).unwrap().0,
        Command::Statusline { action: None }
    );
    assert_eq!(
        parse(&args(&["statusline", "install"])).unwrap().0,
        Command::Statusline {
            action: Some("install".into())
        }
    );
    assert!(parse(&args(&["statusline", "bogus"])).is_err());
}

/// OB-03: with no database the status line still prints a line, exit 0.
#[test]
#[serial]
fn statusline_without_database_prints_a_line() {
    let _home = TestHome::new();
    // (`run_cli(["statusline"])` would read the test runner's stdin.)
    assert_eq!(
        crate::services::statusline::run(r#"{"session_id":"x"}"#),
        "CC Switch"
    );
}

#[test]
fn static_commands_need_no_app() {
    let (code, out, _) = run_cli(&["--version"]);
    assert_eq!(code, exit::OK);
    assert!(out.starts_with("cc-switch-cli "));
    let (code, out, _) = run_cli(&["hook", "zsh"]);
    assert_eq!(code, exit::OK);
    assert!(out.contains("profile activate") && out.contains("--yes"));
    let (code, _, err) = run_cli(&["hook", "tcsh"]);
    assert_eq!(code, exit::USAGE);
    assert!(err.contains("unsupported shell"));
    for shell in ["bash", "zsh", "fish", "pwsh"] {
        let (code, out, _) = run_cli(&["completions", shell]);
        assert_eq!(code, exit::OK, "{shell}");
        assert!(out.contains("cc-switch-cli"), "{shell}");
        assert!(out.contains("__complete providers"), "{shell}");
    }
}

/// The generated completion scripts parse in the real shells (when installed).
#[test]
fn completion_scripts_are_valid_shell() {
    let dir = tempfile::tempdir().unwrap();
    for (shell, check) in [
        ("bash", vec!["-n"]),
        ("zsh", vec!["-n"]),
        ("fish", vec!["--no-execute"]),
    ] {
        if std::process::Command::new(shell)
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("{shell} not available, skipping");
            continue;
        }
        let file = dir.path().join(format!("completion.{shell}"));
        std::fs::write(&file, completions::script(shell).unwrap()).unwrap();
        let out = std::process::Command::new(shell)
            .args(&check)
            .arg(&file)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// PL-04: every CLI call in the launcher scripts (`integrations/`) is a
/// command line the CLI accepts, and the shell scripts parse.
#[test]
fn launcher_scripts_use_valid_cli_commands() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../integrations");
    let mut calls = 0;
    for sub in ["raycast", "alfred", "powertoys"] {
        for entry in std::fs::read_dir(root.join(sub)).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            for line in text.lines() {
                let Some(rest) = line
                    .split_once("\"$CLI\" ")
                    .or_else(|| line.split_once("& $cli "))
                    .or_else(|| line.split_once("quote(cli())} "))
                    .map(|(_, r)| r)
                    .filter(|r| r.starts_with(|c: char| c.is_ascii_alphabetic() || c == '-'))
                else {
                    continue;
                };
                // Stand-ins for shell / PowerShell variables and redirects.
                let words: Vec<String> = rest
                    .split_whitespace()
                    .take_while(|w| {
                        !w.starts_with("2>") && !w.starts_with('|') && !w.starts_with('`')
                    })
                    .map(|w| w.trim_matches(|c| matches!(c, ')' | '(' | '"' | '`' | ';')))
                    .map(|w| {
                        if w.starts_with('$') {
                            "x".to_string()
                        } else {
                            w.to_string()
                        }
                    })
                    .collect();
                parse(&words).unwrap_or_else(|e| panic!("{}: {line}: {e}", path.display()));
                calls += 1;
            }
            if path.extension().is_some_and(|e| e == "sh") && bash_ok() {
                let out = std::process::Command::new("bash")
                    .arg("-n")
                    .arg(&path)
                    .output()
                    .unwrap();
                assert!(out.status.success(), "{}", path.display());
            }
        }
    }
    assert!(calls >= 10, "found {calls} CLI calls");
}

fn bash_ok() -> bool {
    std::process::Command::new("bash")
        .arg("--version")
        .output()
        .is_ok()
}

/// The app is closed: the CLI opens the database and uses the services.
#[test]
#[serial]
fn direct_mode_lists_and_switches_on_a_temp_database() {
    let home = TestHome::new();
    {
        let db = Database::init().unwrap();
        seed(&db);
    }
    let (code, out, err) = run_cli(&["--direct", "list", "claude"]);
    assert_eq!(code, exit::OK, "{err}");
    assert!(out.contains("* First  (p1)"), "{out}");
    assert!(out.contains("  Second  (p2)"), "{out}");

    let (code, out, _) = run_cli(&["__complete", "providers", "claude"]);
    assert_eq!(code, exit::OK);
    assert_eq!(out, "First\nSecond\n");

    let (code, out, err) = run_cli(&["--direct", "--yes", "switch", "claude", "Second"]);
    assert_eq!(code, exit::OK, "{err}");
    assert_eq!(out, "Switched claude to Second.\n");
    assert!(err.contains("not running"), "{err}");
    // Written through ProviderService: DB and the live config both changed.
    let db = Database::init().unwrap();
    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some("p2")
    );
    let live =
        std::fs::read_to_string(home.dir.path().join(".claude").join("settings.json")).unwrap();
    assert!(live.contains("https://second.example"), "{live}");

    let (code, out, _) = run_cli(&["--json", "status"]);
    assert_eq!(code, exit::OK);
    let status: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(status["running"], false);

    let (code, _, err) = run_cli(&["--direct", "--yes", "switch", "claude", "Missing"]);
    assert_eq!(code, exit::FAILED);
    assert!(err.contains("Missing"), "{err}");

    let (code, _, err) = run_cli(&["--remote", "list"]);
    assert_eq!(code, exit::UNREACHABLE, "{err}");
}

#[test]
#[serial]
fn without_a_database_the_cli_explains_what_to_do() {
    let _home = TestHome::new();
    let (code, _, err) = run_cli(&["list"]);
    assert_eq!(code, exit::FAILED);
    assert!(err.contains("start CC Switch once"), "{err}");
}

#[test]
#[serial]
fn mutations_need_confirmation_off_a_terminal() {
    if std::io::stdin().is_terminal() {
        eprintln!("stdin is a terminal, skipping");
        return;
    }
    let _home = TestHome::new();
    let (code, _, err) = run_cli(&["switch", "claude", "x"]);
    assert_eq!(code, exit::USAGE);
    assert!(err.contains("--yes"), "{err}");
}

/// With the app running, the CLI goes through the local API: the UI gets
/// its events and nothing touches the database directly.
#[test]
#[serial]
fn running_app_is_driven_over_the_local_api() {
    let home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    seed(&db);
    let sink = Arc::new(RecordingSink::default());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let token = "cli-token-0123456789abcdef0123456789";
    let endpoint = rt.block_on(start_test_server(
        crate::store::AppState::new(db.clone()),
        sink.clone(),
        token,
        home.dir.path(),
    ));
    crate::local_api::write_discovery_for(&endpoint, token).unwrap();

    let (code, out, err) = run_cli(&["--json", "status"]);
    assert_eq!(code, exit::OK, "{err}");
    let status: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(status["running"], true);

    let (code, out, err) = run_cli(&["--yes", "switch", "claude", "p2"]);
    assert_eq!(code, exit::OK, "{err}");
    assert_eq!(out, "Switched claude to Second.\n");
    assert!(err.is_empty(), "{err}");
    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some("p2")
    );
    assert_eq!(sink.events.lock().unwrap()[0].0, "provider-switched");
    // No database file was created: the CLI never opened one.
    assert!(!home
        .dir
        .path()
        .join(".cc-switch")
        .join("cc-switch.db")
        .exists());
    drop(rt);
}

#[test]
fn parses_run_with_passthrough_arguments() {
    let (cmd, opts) = parse(&args(&[
        "-q", "run", "--app", "codex", "-p", "My Relay", "--", "resume", "--last",
    ]))
    .unwrap();
    assert!(opts.quiet);
    assert_eq!(
        cmd,
        Command::Run {
            app: "codex".into(),
            provider: "My Relay".into(),
            cwd: None,
            args: vec!["resume".into(), "--last".into()],
        }
    );
    let (cmd, _) = parse(&args(&["run", "--provider=Second"])).unwrap();
    assert_eq!(
        cmd,
        Command::Run {
            app: "claude".into(),
            provider: "Second".into(),
            cwd: None,
            args: vec![],
        }
    );
    // CLI flags that look like ours after the first CLI word go to the CLI.
    let (cmd, _) = parse(&args(&["run", "-p", "X", "chat", "--json"])).unwrap();
    assert!(matches!(cmd, Command::Run { args, .. } if args == vec!["chat", "--json"]));
    assert!(parse(&args(&["run"])).is_err());
    assert!(parse(&args(&["run", "--app", "opencode", "-p", "x"])).is_err());
    assert!(parse(&args(&["run", "--app", "nope", "-p", "x"])).is_err());
}

/// AG-01: without `--provider`, `run` uses the pin in `.cc-switch.toml`.
#[test]
fn run_without_provider_uses_the_project_pin() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(".cc-switch.toml"),
        "[provider]\ncodex = \"Relay\"\n",
    )
    .unwrap();
    let sub = dir.path().join("src");
    std::fs::create_dir_all(&sub).unwrap();
    let cwd = sub.to_string_lossy().to_string();
    let (cmd, _) = parse(&args(&["run", "--app", "codex", "--cwd", &cwd])).unwrap();
    assert!(matches!(cmd, Command::Run { provider, .. } if provider == "Relay"));
    assert!(parse(&args(&["run", "--app", "claude", "--cwd", &cwd])).is_err());
}

/// AG-02: `run` starts the CLI with the provider and leaves the live config.
#[cfg(unix)]
#[test]
#[serial]
fn run_starts_the_cli_without_switching() {
    use std::os::unix::fs::PermissionsExt;
    let home = TestHome::new();
    {
        let db = Database::init().unwrap();
        seed(&db);
    }
    // The current provider is live.
    let (code, _, err) = run_cli(&["--direct", "--yes", "switch", "claude", "First"]);
    assert_eq!(code, exit::OK, "{err}");
    let live_path = home.dir.path().join(".claude").join("settings.json");
    let live_before = std::fs::read(&live_path).unwrap();

    let bin = home.dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = home.dir.path().join("cli.log");
    let fake = bin.join("claude");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\ncat \"$2\" >> '{}'\nexit 42\n",
            log.display(),
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let old_path = std::env::var_os("PATH");
    let mut paths = vec![bin.clone()];
    paths.extend(std::env::split_paths(
        old_path.as_deref().unwrap_or_default(),
    ));
    std::env::set_var("PATH", std::env::join_paths(paths).unwrap());

    let (code, _, err) = run_cli(&["run", "-p", "Second", "--", "-p", "hello"]);
    match old_path {
        Some(p) => std::env::set_var("PATH", p),
        None => std::env::remove_var("PATH"),
    }
    assert_eq!(code, 42, "exit code passes through: {err}");
    assert!(err.contains("live config unchanged"), "{err}");
    let recorded = std::fs::read_to_string(&log).unwrap();
    assert!(recorded.starts_with("--settings\n"), "{recorded}");
    assert!(recorded.contains("-p\nhello\n"), "{recorded}");
    assert!(recorded.contains("https://second.example"), "{recorded}");
    let settings_file = recorded.lines().nth(1).unwrap();
    assert!(
        !std::path::Path::new(settings_file).exists(),
        "temp settings removed"
    );
    assert_eq!(std::fs::read(&live_path).unwrap(), live_before);
    let db = Database::init().unwrap();
    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some("p1")
    );

    let (code, _, err) = run_cli(&["run", "-p", "Missing"]);
    assert_eq!(code, exit::FAILED);
    assert!(err.contains("Missing"), "{err}");
}

// ---- QA-05 / EX-05 ---------------------------------------------------------

/// The generated CLI reference, `--help`, the parser and the completions
/// all follow `cli::spec`.
#[test]
fn cli_reference_matches_the_spec() {
    crate::local_api::spec_tests::check_generated_block(
        "docs/reference/cli.md",
        &spec::render_markdown(),
    );
    let help = spec::usage();
    let mut first_words = Vec::new();
    for c in spec::COMMANDS {
        assert!(help.contains(c.usage), "--help lacks {}", c.usage);
        let (cmd, _) = parse(&args(c.example)).unwrap_or_else(|e| panic!("{}: {e}", c.usage));
        assert_ne!(cmd, Command::Help, "{}", c.usage);
        assert_eq!(
            c.example[0],
            c.usage.split(' ').next().unwrap(),
            "example of {}",
            c.usage
        );
        let word = c.usage.split(' ').next().unwrap();
        if !first_words.contains(&word) {
            first_words.push(word);
        }
    }
    first_words.push("help");
    let mut completed: Vec<&str> = completions::COMMANDS.split(' ').collect();
    completed.sort_unstable();
    first_words.sort_unstable();
    assert_eq!(completed, first_words, "completions::COMMANDS");
    for o in spec::OPTIONS {
        let long = o
            .flag
            .split([' ', ','])
            .find(|w| w.starts_with("--"))
            .unwrap();
        assert!(help.contains(long));
        for shell in ["bash", "zsh", "fish", "pwsh"] {
            let script = completions::script(shell).unwrap();
            let name = long.trim_start_matches("--");
            assert!(
                script.contains(long) || script.contains(&format!("-l {name}")),
                "{shell} completion lacks {long}"
            );
        }
    }
}

#[test]
fn parses_v2_commands() {
    let p = |list: &[&str]| parse(&args(list)).unwrap();
    assert_eq!(p(&["proxy", "start"]).0, Command::ProxyStart);
    let (cmd, opts) = p(&["proxy", "stop", "--restore"]);
    assert_eq!(cmd, Command::ProxyStop);
    assert!(opts.restore);
    assert_eq!(
        p(&["mcp", "disable", "fetch", "codex"]).0,
        Command::McpToggle {
            server: "fetch".into(),
            app: "codex".into(),
            enabled: false
        }
    );
    assert_eq!(
        p(&["prompts", "enable", "claude", "Writer"]).0,
        Command::PromptsToggle {
            app: "claude".into(),
            prompt: "Writer".into(),
            enabled: true
        }
    );
    let (cmd, opts) = p(&["pin", "set", "claude", "Kimi", "--dir=/x"]);
    assert_eq!(
        cmd,
        Command::PinSet {
            app: "claude".into(),
            provider: "Kimi".into()
        }
    );
    assert_eq!(opts.dir.as_deref(), Some("/x"));
    let (cmd, opts) = p(&["events", "provider-switched", "--count", "2"]);
    assert_eq!(
        cmd,
        Command::Events {
            names: vec!["provider-switched".into()]
        }
    );
    assert_eq!(opts.count, Some(2));
    assert!(parse(&args(&["events", "--count", "x"])).is_err());
    assert!(parse(&args(&["mcp", "enable", "fetch"])).is_err());
    assert!(parse(&args(&["proxy", "restart"])).is_err());
    assert!(parse(&args(&["pin", "set", "claude"])).is_err());
    assert!(Command::ProxyStop.is_mutation() && !Command::McpList.is_mutation());
}

/// Every v2 command against the running app (local API).
#[test]
#[serial]
fn v2_commands_drive_the_running_app() {
    let home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    seed(&db);
    db.save_mcp_server(&crate::app_config::McpServer {
        id: "fetch".into(),
        name: "Fetch".into(),
        server: serde_json::json!({ "command": "uvx", "env": { "K": "sk-hidden" } }),
        apps: crate::app_config::McpApps::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    })
    .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let mut config = db.get_proxy_config().await.unwrap();
        config.listen_port = 0;
        db.update_proxy_config(config).await.unwrap();
    });
    let state = crate::store::AppState::new(db.clone());
    crate::services::PromptService::upsert_prompt(
        &state,
        crate::app_config::AppType::Claude,
        "w",
        crate::prompt::Prompt {
            id: "w".into(),
            name: "Writer".into(),
            content: "write".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let token = "cli-token-0123456789abcdef0123456789";
    let endpoint = rt.block_on(start_test_server(
        state,
        Arc::new(RecordingSink::default()),
        token,
        home.dir.path(),
    ));
    crate::local_api::write_discovery_for(&endpoint, token).unwrap();

    let ok = |list: &[&str]| {
        let (code, out, err) = run_cli(list);
        assert_eq!(code, exit::OK, "{list:?}: {err}");
        out
    };
    let out = ok(&["mcp", "list"]);
    assert_eq!(out, "Fetch  (fetch, stdio): off\n");
    assert!(!ok(&["--json", "mcp", "list"]).contains("sk-hidden"));
    assert_eq!(
        ok(&["--yes", "mcp", "enable", "fetch", "codex"]),
        "Enabled MCP server Fetch for codex.\n"
    );
    assert!(db.get_all_mcp_servers().unwrap()["fetch"].apps.codex);
    assert_eq!(
        ok(&["prompts", "list", "claude"]),
        "claude:\n    Writer  (w)\n"
    );
    assert_eq!(
        ok(&["-y", "prompts", "enable", "claude", "writer"]),
        "Enabled claude prompt Writer.\n"
    );
    assert_eq!(ok(&["budgets"]), "no budgets\n");
    assert!(ok(&["session", "cost", "s1"]).starts_with("session s1: 0 requests, $0,"));
    assert!(ok(&["--yes", "proxy", "start"]).starts_with("proxy: running on "));
    assert_eq!(ok(&["--yes", "proxy", "stop"]), "proxy: stopped\n");

    let project = home.dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let dir = project.display().to_string();
    let out = ok(&["--yes", "pin", "set", "claude", "Second", "--dir", &dir]);
    assert!(out.starts_with("Pinned claude to Second in "), "{out}");
    assert_eq!(
        ok(&["pin", "list", "--dir", &dir]),
        "claude: Second  (file)\n"
    );
    ok(&["--yes", "pin", "remove", "claude", "--dir", &dir]);
    assert!(ok(&["pin", "list", "--dir", &dir]).starts_with("no pins in "));

    // `events`: a switch made elsewhere shows up, then the CLI exits.
    let db2 = db.clone();
    let switcher = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let state = crate::store::AppState::new(db2);
        crate::services::ProviderService::switch(&state, crate::app_config::AppType::Claude, "p2")
            .unwrap();
    });
    let (code, out, err) = run_cli(&["--json", "events", "provider-switched", "--count", "1"]);
    switcher.join().unwrap();
    assert_eq!(code, exit::OK, "{err}");
    let ev: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(ev["event"], "provider-switched");
    assert_eq!(ev["data"]["providerId"], "p2");
    let (code, _, err) = run_cli(&["events", "bogus", "--count", "1"]);
    assert_eq!(code, exit::FAILED);
    assert!(err.contains("unknown event"), "{err}");
    drop(rt);
}

/// `events` needs the app; the other v2 commands also work on the database.
#[test]
#[serial]
fn v2_commands_in_database_mode() {
    let _home = TestHome::new();
    {
        let db = Database::init().unwrap();
        seed(&db);
    }
    let (code, out, err) = run_cli(&["--direct", "budgets"]);
    assert_eq!(code, exit::OK, "{err}");
    assert_eq!(out, "no budgets\n");
    let (code, out, _) = run_cli(&["--direct", "mcp", "list"]);
    assert_eq!(code, exit::OK);
    assert_eq!(out, "no MCP servers\n");
    let (code, _, err) = run_cli(&["--direct", "events"]);
    assert_eq!(code, exit::UNREACHABLE);
    assert!(err.contains("running CC Switch"), "{err}");
}
