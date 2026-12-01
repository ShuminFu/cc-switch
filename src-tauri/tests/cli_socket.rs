//! CCS-718 acceptance: `cc-switch use X` while the GUI is open updates the
//! GUI within 1 s.
//!
//! The "GUI" here is the app-side socket server (`cli::ipc::serve`) with
//! the same request handler the app installs; its notifier records the
//! `provider-switched` event the app would emit to the webview. The CLI side
//! is the real command-line entry (`cli::parse` + `cli::run`), which finds
//! the running app through the endpoint file.

use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;

use cc_switch_lib::cli::ops::{AsyncRunner, Notifier, Request, StateHandler};
use cc_switch_lib::cli::{ipc, parse, run};
use cc_switch_lib::{AppType, ProfileScope, Provider, ProviderService};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

/// Records what the app would emit to the webview.
struct RecordingNotifier {
    tx: std::sync::Mutex<mpsc::Sender<(String, String, Instant)>>,
}

impl Notifier for RecordingNotifier {
    fn provider_switched(&self, app: &AppType, provider_id: &str, _proxy_enabled: bool) {
        let _ = self.tx.lock().unwrap().send((
            app.as_str().to_string(),
            provider_id.to_string(),
            Instant::now(),
        ));
    }
    fn profile_applied(&self, _profile_id: &str, _scope: ProfileScope) {}
}

fn claude_provider(id: &str, name: &str, url: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        name.to_string(),
        json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}") } }),
        None,
    )
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn cli_use_while_app_is_open_updates_the_app_within_one_second() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    ensure_test_home();

    let state = create_test_state().expect("create test state");
    for p in [
        claude_provider("alpha", "Alpha", "https://alpha.example"),
        claude_provider("beta", "Beta Relay", "https://beta.example"),
    ] {
        state
            .db
            .save_provider(AppType::Claude.as_str(), &p)
            .expect("save provider");
    }
    ProviderService::switch(&state, AppType::Claude, "alpha").expect("initial switch");

    // The running app: socket server + the app's request handler.
    let (tx, rx) = mpsc::channel();
    let runtime = Arc::new(tokio::runtime::Runtime::new().expect("runtime"));
    let handler = Arc::new(StateHandler {
        state: state.shared_handle(),
        notifier: Arc::new(RecordingNotifier {
            tx: std::sync::Mutex::new(tx),
        }),
        runner: AsyncRunner::Tokio(runtime),
    });
    let server = ipc::serve(Arc::new(move |req| handler.handle(req))).expect("serve");

    // `cc-switch use "Beta Relay"` (resolved by name), measured end to end.
    let started = Instant::now();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(
        parse(&args(&["use", "Beta Relay", "--app", "claude"])).expect("parse"),
        &mut out,
        &mut err,
    );
    let (app, provider_id, notified_at) = rx
        .recv_timeout(Duration::from_secs(1))
        .expect("the app was notified within 1 s");
    assert_eq!(code, 0, "stderr: {}", String::from_utf8_lossy(&err));
    assert!(
        notified_at.duration_since(started) < Duration::from_secs(1),
        "GUI update took {:?}",
        notified_at.duration_since(started)
    );
    assert_eq!((app.as_str(), provider_id.as_str()), ("claude", "beta"));
    assert!(String::from_utf8_lossy(&out).contains("Switched claude to Beta Relay (beta)"));

    // The app's state (and the live file) reflect the switch.
    assert_eq!(
        ProviderService::current(&state, AppType::Claude).unwrap(),
        "beta"
    );
    let live: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(cc_switch_lib::get_claude_settings_path()).unwrap(),
    )
    .unwrap();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], "https://beta.example");

    // `list` through the app marks the new current provider.
    let listed = ipc::send(&Request::List {
        app: Some("claude".into()),
    })
    .expect("list via app");
    let current: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["current"] == true)
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(current, vec!["beta"]);

    // Errors from the app reach the CLI with a non-zero exit code.
    let mut err = Vec::new();
    let code = run(
        parse(&args(&["use", "nope"])).unwrap(),
        &mut Vec::new(),
        &mut err,
    );
    assert_eq!(code, 1);
    assert!(String::from_utf8_lossy(&err).contains("No claude provider named 'nope'"));

    // CCS-1023: `cd <dir> && cc-switch export x.sql` writes `<dir>/x.sql`,
    // not a file relative to the app's working directory.
    let shell_dir = tempfile::tempdir().expect("shell dir");
    let previous_cwd = std::env::current_dir().expect("cwd");
    std::env::set_current_dir(shell_dir.path()).expect("cd");
    let parsed = parse(&args(&["export", "x.sql"]));
    std::env::set_current_dir(&previous_cwd).expect("cd back");
    let mut err = Vec::new();
    let code = run(parsed.expect("parse export"), &mut Vec::new(), &mut err);
    assert_eq!(code, 0, "stderr: {}", String::from_utf8_lossy(&err));
    assert!(
        shell_dir.path().join("x.sql").is_file(),
        "export landed in the shell's directory"
    );
    // The app refuses a relative path sent by an older CLI.
    let refused = ipc::send(&Request::Export {
        path: "relative.sql".into(),
    });
    assert!(refused.is_err(), "{refused:?}");

    server.stop();
    assert!(
        !ipc::endpoint_path().exists(),
        "endpoint file removed on exit"
    );
}

#[test]
fn cli_falls_back_to_the_database_when_no_app_is_running() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    ensure_test_home();

    {
        let state = create_test_state().expect("create test state");
        for p in [
            claude_provider("alpha", "Alpha", "https://alpha.example"),
            claude_provider("beta", "Beta", "https://beta.example"),
        ] {
            state
                .db
                .save_provider(AppType::Claude.as_str(), &p)
                .expect("save provider");
        }
        ProviderService::switch(&state, AppType::Claude, "alpha").expect("initial switch");
    }
    assert!(!ipc::endpoint_path().exists());

    let mut out = Vec::new();
    let code = run(
        parse(&args(&["use", "beta"])).unwrap(),
        &mut out,
        &mut Vec::new(),
    );
    assert_eq!(code, 0);

    let mut out = Vec::new();
    let code = run(
        parse(&args(&["list", "--app", "claude", "--json"])).unwrap(),
        &mut out,
        &mut Vec::new(),
    );
    assert_eq!(code, 0);
    let rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let beta = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "beta")
        .unwrap();
    assert_eq!(beta["current"], true);

    // Export works without the app as well.
    let target = ensure_test_home().join("cli-export.sql");
    let code = run(
        parse(&args(&["export", target.to_str().unwrap()])).unwrap(),
        &mut Vec::new(),
        &mut Vec::new(),
    );
    assert_eq!(code, 0);
    assert!(std::fs::read_to_string(&target)
        .unwrap()
        .contains("CC Switch SQLite"));
}

/// Masks what changes between runs (temp home, ids, times, sizes) so the
/// output can be compared with a golden file.
fn normalize(text: &str, home: &std::path::Path) -> String {
    let text = text.replace(&home.display().to_string(), "<HOME>");
    let rules = [
        (r"\b\d{13}-[0-9a-f]{8}\b", "<ENTRY>"),
        (r"\b[0-9a-f]{32}\b", "<GROUP>"),
        (r"db_backup_\d{8}_\d{6}(_\d+)?", "db_backup_<STAMP>"),
        (
            r"\d{4}-\d\d-\d\d[ T]\d\d:\d\d:\d\d(\.\d+)?(Z|[+-]\d\d:\d\d)?",
            "<TIME>",
        ),
        (r"\b\d+ bytes\b", "<N> bytes"),
    ];
    let mut out = text;
    for (pattern, replacement) in rules {
        out = regex::Regex::new(pattern)
            .unwrap()
            .replace_all(&out, replacement)
            .into_owned();
    }
    out
}

/// Compares `actual` with `tests/golden/cli/<name>.txt`; with
/// `CC_SWITCH_UPDATE_GOLDEN=1` the file is (re)written instead.
fn assert_golden(name: &str, actual: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden/cli")
        .join(format!("{name}.txt"));
    if std::env::var_os("CC_SWITCH_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e} (run with CC_SWITCH_UPDATE_GOLDEN=1)",
            path.display()
        )
    });
    assert_eq!(
        actual.replace("\r\n", "\n"),
        expected.replace("\r\n", "\n"),
        "golden output {name} changed"
    );
}

/// Runs one command line through the CLI entry; returns its exit code and
/// its normalized stdout and stderr.
fn cli(command: &[&str], home: &std::path::Path) -> (i32, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(parse(&args(command)).expect("parse"), &mut out, &mut err);
    let mut text = format!("$ cc-switch {}\n", command.join(" "));
    text.push_str(&String::from_utf8_lossy(&out));
    if !err.is_empty() {
        text.push_str("[stderr]\n");
        text.push_str(&String::from_utf8_lossy(&err));
    }
    text.push_str(&format!("[exit {code}]\n"));
    (code, normalize(&text, home))
}

/// CCS-1301: a golden-output test per command of the CLI parity set, run
/// against the running app (requests over the local socket, the same
/// services as the GUI), plus `--json` for each. CCS-1302: `env` (what the
/// shell hook runs on `cd`) switches to the bound provider before any
/// session starts.
#[test]
fn cli_parity_commands_golden_output() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let _ = std::fs::remove_dir_all(home.join("proj"));

    let state = create_test_state().expect("create test state");
    for p in [
        claude_provider("alpha", "Alpha", "https://alpha.example"),
        claude_provider("beta", "Beta Relay", "https://beta.example"),
    ] {
        state
            .db
            .save_provider(AppType::Claude.as_str(), &p)
            .expect("save provider");
    }
    ProviderService::switch(&state, AppType::Claude, "alpha").expect("initial switch");
    state
        .db
        .save_mcp_server(&cc_switch_lib::McpServer {
            id: "imported".into(),
            name: "Imported Server".into(),
            server: json!({ "type": "stdio", "command": "echo" }),
            apps: Default::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: vec!["deeplink-unapproved".into()],
        })
        .expect("save mcp server");

    let (tx, _rx) = mpsc::channel();
    let runtime = Arc::new(tokio::runtime::Runtime::new().expect("runtime"));
    let handler = Arc::new(StateHandler {
        state: state.shared_handle(),
        notifier: Arc::new(RecordingNotifier {
            tx: std::sync::Mutex::new(tx),
        }),
        runner: AsyncRunner::Tokio(runtime),
    });
    let server = ipc::serve(Arc::new(move |req| handler.handle(req))).expect("serve");

    let project = home.join("proj");
    std::fs::create_dir_all(project.join("sub")).unwrap();
    let project_arg = project.display().to_string();
    let sub_arg = project.join("sub").display().to_string();
    let settings = cc_switch_lib::get_claude_settings_path();
    let live_before = std::fs::read(&settings).unwrap();

    // use --dry-run: the redacted preview, nothing written.
    let (code, text) = cli(&["use", "beta", "--dry-run"], home);
    assert_eq!(code, 0, "{text}");
    assert!(!text.contains("sk-beta"), "keys are masked: {text}");
    assert_eq!(std::fs::read(&settings).unwrap(), live_before);
    assert_golden("use-dry-run", &text);

    // use, then history and revert.
    let (code, _) = cli(&["use", "beta"], home);
    assert_eq!(code, 0);
    let (code, text) = cli(&["history", "--app", "claude"], home);
    assert_eq!(code, 0, "{text}");
    assert_golden("history", &text);
    let latest = ipc::send(&Request::History {
        app: Some("claude".into()),
    })
    .unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (code, text) = cli(&["revert", &latest], home);
    assert_eq!(code, 0, "{text}");
    assert_golden("revert", &text);
    assert_eq!(
        ProviderService::current(&state, AppType::Claude).unwrap(),
        "alpha"
    );
    assert_eq!(std::fs::read(&settings).unwrap(), live_before);

    // bind + env (the shell hook's call after `cd`).
    let (code, text) = cli(
        &[
            "bind",
            &project_arg,
            "--provider",
            "Beta Relay",
            "--mode",
            "auto",
        ],
        home,
    );
    assert_eq!(code, 0, "{text}");
    assert_golden("bind", &text);
    let (code, text) = cli(&["env", "--cwd", &sub_arg, "--shell", "bash"], home);
    assert_eq!(code, 0, "{text}");
    assert_golden("env", &text);
    // CCS-1302 AC: the first session in the bound directory uses the bound
    // provider: the live settings already point at it.
    assert_eq!(
        ProviderService::current(&state, AppType::Claude).unwrap(),
        "beta"
    );
    let live: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], "https://beta.example");
    // Outside the bound directory nothing is exported.
    let home_arg = home.display().to_string();
    let (_, text) = cli(&["env", "--cwd", &home_arg, "--shell", "zsh"], home);
    assert!(text.contains("unset CC_SWITCH_PROJECT_PROVIDERS"), "{text}");

    // sync: no remote configured.
    let (code, text) = cli(&["sync", "status"], home);
    assert_eq!(code, 0, "{text}");
    assert_golden("sync-status", &text);
    let (code, text) = cli(&["sync", "push"], home);
    assert_eq!(code, 1, "{text}");
    assert_golden("sync-push-unconfigured", &text);
    let (code, text) = cli(&["sync", "pull"], home);
    assert_eq!(code, 1, "{text}");
    assert_golden("sync-pull-unconfigured", &text);

    // backup now / list.
    let (code, text) = cli(&["backup", "now"], home);
    assert_eq!(code, 0, "{text}");
    assert_golden("backup-now", &text);
    let (code, text) = cli(&["backup", "list"], home);
    assert_eq!(code, 0, "{text}");
    assert_golden("backup-list", &text);

    // mcp health: the unapproved server is not run.
    let (code, text) = cli(&["mcp", "health"], home);
    assert_eq!(code, 0, "{text}");
    assert_golden("mcp-health", &text);

    // Every command also has machine-readable output.
    for command in [
        vec!["use", "alpha", "--dry-run"],
        vec!["history"],
        vec!["sync", "status"],
        vec!["backup", "list"],
        vec!["mcp", "health"],
        vec!["env", "--cwd", sub_arg.as_str()],
    ] {
        let mut full = command.clone();
        full.push("--json");
        let mut out = Vec::new();
        let code = run(parse(&args(&full)).unwrap(), &mut out, &mut Vec::new());
        assert_eq!(code, 0, "{full:?}");
        serde_json::from_slice::<serde_json::Value>(&out)
            .unwrap_or_else(|e| panic!("{full:?}: {e}"));
    }

    server.stop();
}

/// CCS-1302: the bash hook calls `cc-switch env --cwd <dir>` when the
/// directory changes (once per directory) and evaluates its output.
#[cfg(unix)]
#[test]
fn bash_hook_calls_env_after_cd() {
    use std::os::unix::fs::PermissionsExt;
    if std::process::Command::new("bash")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("bash not available; skipped");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = dir.path().join("calls.log");
    let stub = bin.join("cc-switch");
    std::fs::write(
        &stub,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\necho \"export CC_SWITCH_PROJECT_PROVIDERS='claude=beta'\"\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let hook = cc_switch_lib::cli::hook::script("bash").unwrap();
    let script = format!(
        "{hook}\ncd '{p}'\neval \"$PROMPT_COMMAND\"\neval \"$PROMPT_COMMAND\"\necho \"value=$CC_SWITCH_PROJECT_PROVIDERS\"\n",
        p = project.display()
    );
    let output = std::process::Command::new("bash")
        .arg("--norc")
        .arg("--noprofile")
        .arg("-c")
        .arg(&script)
        .env(
            "PATH",
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("value=claude=beta"), "{stdout}");
    let calls = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        calls.lines().collect::<Vec<_>>(),
        vec![format!("env --cwd {} --shell bash", project.display())],
        "one call per directory change"
    );
}
