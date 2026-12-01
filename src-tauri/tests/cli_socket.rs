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
