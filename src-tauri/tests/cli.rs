//! PL-01: the real `cc-switch-cli` binary against a temp database.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::process::{Command, Output};

use cc_switch_lib::{Database, Provider};
use serde_json::{json, Value};

fn cli(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cc-switch-cli"))
        .args(args)
        .env("CC_SWITCH_TEST_HOME", home)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .output()
        .expect("run cc-switch-cli")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn cli_binary_works_on_a_temp_database() {
    let home = tempfile::tempdir().unwrap();
    // Create the database the app would have created, in the temp home.
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    {
        let db = Database::init().expect("init db");
        for (id, name) in [("a", "Alpha"), ("b", "Beta")] {
            let p = Provider::with_id(
                id.into(),
                name.into(),
                json!({ "env": { "ANTHROPIC_BASE_URL": format!("https://{id}.example"), "ANTHROPIC_AUTH_TOKEN": "sk" } }),
                None,
            );
            db.save_provider("claude", &p).unwrap();
        }
        db.set_current_provider("claude", "a").unwrap();
    }

    let out = cli(home.path(), &["--json", "list", "claude"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let list: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(list[0]["current"], "a");

    // Not a terminal and no --yes: refused, nothing changes.
    let out = cli(home.path(), &["switch", "claude", "Beta"]);
    assert_eq!(out.status.code(), Some(2));

    let out = cli(home.path(), &["--yes", "switch", "claude", "Beta"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdout(&out), "Switched claude to Beta.\n");
    let live = std::fs::read_to_string(home.path().join(".claude/settings.json")).unwrap();
    assert!(live.contains("https://b.example"));

    let out = cli(home.path(), &["--remote", "status"]);
    assert_eq!(out.status.code(), Some(3), "app is not running");

    for shell in ["bash", "zsh", "fish", "pwsh"] {
        let out = cli(home.path(), &["completions", shell]);
        assert!(out.status.success(), "{shell}");
        let out = cli(home.path(), &["hook", shell]);
        assert!(stdout(&out).contains("--yes"), "{shell}");
    }

    // Nothing was written outside the temp home's CC Switch / Claude dirs.
    let mut top: Vec<String> = std::fs::read_dir(home.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    top.sort();
    assert_eq!(top, vec![".cc-switch", ".claude"]);
}
