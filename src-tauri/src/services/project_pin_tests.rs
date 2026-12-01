//! AG-01: per-project pins never touch the user-level config and unpin
//! removes exactly what they added.

use std::sync::Arc;

use serde_json::json;
use serial_test::serial;

use super::*;
use crate::database::Database;
use crate::test_support::TestHome;

fn state() -> AppState {
    AppState::new(Arc::new(Database::memory().unwrap()))
}

fn claude_provider(state: &AppState, id: &str, url: &str, key: &str) {
    state
        .db
        .save_provider(
            "claude",
            &Provider::with_id(
                id.into(),
                format!("Provider {id}"),
                json!({"env": {"ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": key}}),
                None,
            ),
        )
        .unwrap();
}

fn project(home: &TestHome, name: &str) -> PathBuf {
    let p = home.path().join("work").join(name);
    std::fs::create_dir_all(&p).unwrap();
    p.canonicalize().unwrap()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
#[serial]
fn two_projects_pinned_side_by_side_leave_the_global_settings_untouched() {
    let home = TestHome::new();
    let state = state();
    claude_provider(&state, "a", "https://a.example", "sk-a");
    claude_provider(&state, "b", "https://b.example", "sk-b");
    let global = home.path().join(".claude/settings.json");
    std::fs::create_dir_all(global.parent().unwrap()).unwrap();
    let global_bytes =
        br#"{"env":{"ANTHROPIC_BASE_URL":"https://global","ANTHROPIC_MODEL":"glm"}}"#;
    std::fs::write(&global, global_bytes).unwrap();
    let p1 = project(&home, "one");
    let p2 = project(&home, "two");

    // Dry run with captured writes: no write reaches a user-level file.
    let (result, writes) = crate::config::capture_writes(|| {
        pin(&state, p1.to_str().unwrap(), &AppType::Claude, "a")?;
        pin(&state, p2.to_str().unwrap(), &AppType::Claude, "Provider b")
    });
    result.unwrap();
    let written: Vec<PathBuf> = writes.iter().map(|w| w.path.clone()).collect();
    assert!(!written.contains(&global), "{written:?}");
    for w in &written {
        assert!(
            w.starts_with(&p1)
                || w.starts_with(&p2)
                || w.starts_with(crate::config::get_app_config_dir()),
            "unexpected write {}",
            w.display()
        );
    }
    assert!(written.contains(&p1.join(".claude/settings.local.json")));
    assert!(written.contains(&p2.join(".claude/settings.local.json")));

    // For real: each project has its own provider; the global file is
    // byte-for-byte unchanged.
    pin(&state, p1.to_str().unwrap(), &AppType::Claude, "a").unwrap();
    pin(&state, p2.to_str().unwrap(), &AppType::Claude, "Provider b").unwrap();
    let l1 = read_json(&p1.join(".claude/settings.local.json"));
    let l2 = read_json(&p2.join(".claude/settings.local.json"));
    assert_eq!(l1["env"]["ANTHROPIC_BASE_URL"], "https://a.example");
    assert_eq!(l2["env"]["ANTHROPIC_BASE_URL"], "https://b.example");
    assert_eq!(l2["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-b");
    // The user-level model must not leak into the pinned provider.
    assert_eq!(l1["env"]["ANTHROPIC_MODEL"], "");
    assert_eq!(std::fs::read(&global).unwrap(), global_bytes);

    // The project file names the provider, without secrets.
    let toml_text = std::fs::read_to_string(p2.join(PROJECT_FILE)).unwrap();
    assert!(toml_text.contains("[provider]"));
    assert!(toml_text.contains("claude = \"Provider b\""));
    assert!(!toml_text.contains("sk-b"));
    assert_eq!(
        pinned_provider(&p2.join("src"), &AppType::Claude).as_deref(),
        Some("Provider b")
    );
    let listed = list(p1.to_str().unwrap()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].mode, Some(PinMode::File));
}

#[test]
#[serial]
fn unpin_removes_exactly_the_keys_cc_switch_added() {
    let home = TestHome::new();
    let state = state();
    claude_provider(&state, "a", "https://a.example", "sk-a");
    let p = project(&home, "app");
    std::fs::create_dir_all(p.join(".claude")).unwrap();
    let local = p.join(".claude/settings.local.json");
    let before = json!({
        "permissions": {"allow": ["Bash(ls:*)"]},
        "env": {"FOO": "1", "ANTHROPIC_MODEL": "my-model"}
    });
    std::fs::write(&local, serde_json::to_string_pretty(&before).unwrap()).unwrap();
    let toml_before = "profile = \"Client\"\n";
    std::fs::write(p.join(PROJECT_FILE), toml_before).unwrap();

    pin(&state, p.to_str().unwrap(), &AppType::Claude, "a").unwrap();
    let pinned = read_json(&local);
    assert_eq!(pinned["env"]["FOO"], "1");
    assert_eq!(pinned["env"]["ANTHROPIC_MODEL"], "");
    assert_eq!(pinned["permissions"], before["permissions"]);

    unpin(&state, p.to_str().unwrap(), &AppType::Claude).unwrap();
    assert_eq!(read_json(&local), before);
    assert_eq!(
        std::fs::read_to_string(p.join(PROJECT_FILE)).unwrap(),
        toml_before
    );

    // A key the user changed after pinning stays as the user set it.
    pin(&state, p.to_str().unwrap(), &AppType::Claude, "a").unwrap();
    let mut edited = read_json(&local);
    edited["env"]["ANTHROPIC_BASE_URL"] = json!("https://mine.example");
    std::fs::write(&local, edited.to_string()).unwrap();
    unpin(&state, p.to_str().unwrap(), &AppType::Claude).unwrap();
    let after = read_json(&local);
    assert_eq!(after["env"]["ANTHROPIC_BASE_URL"], "https://mine.example");
    assert!(after["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
    assert_eq!(after["env"]["ANTHROPIC_MODEL"], "my-model");
}

#[test]
#[serial]
fn gemini_pin_uses_project_env_and_unpin_deletes_created_files() {
    let home = TestHome::new();
    let state = state();
    state
        .db
        .save_provider(
            "gemini",
            &Provider::with_id(
                "g".into(),
                "Gem".into(),
                json!({"env": {"GEMINI_API_KEY": "AIza-test", "GOOGLE_GEMINI_BASE_URL": "https://g.example"}}),
                None,
            ),
        )
        .unwrap();
    let p = project(&home, "gem");
    let out = pin(&state, p.to_str().unwrap(), &AppType::Gemini, "Gem").unwrap();
    assert_eq!(out.mode, PinMode::File);
    let env = std::fs::read_to_string(p.join(".gemini/.env")).unwrap();
    assert!(env.contains("GEMINI_API_KEY=\"AIza-test\""));
    assert_eq!(
        read_json(&p.join(".gemini/settings.json"))["security"]["auth"]["selectedType"],
        "gemini-api-key"
    );
    unpin(&state, p.to_str().unwrap(), &AppType::Gemini).unwrap();
    assert!(!p.join(".gemini/.env").exists());
    assert!(!p.join(".gemini/settings.json").exists());
    assert!(!p.join(PROJECT_FILE).exists(), "created by the pin");
}

#[test]
#[serial]
fn with_the_proxy_on_the_pin_is_a_routing_rule() {
    let home = TestHome::new();
    let state = state();
    claude_provider(&state, "a", "https://a.example", "sk-a");
    let mut cfg = futures::executor::block_on(state.db.get_proxy_config_for_app("claude")).unwrap();
    cfg.enabled = true;
    futures::executor::block_on(state.db.update_proxy_config_for_app(cfg)).unwrap();
    let p = project(&home, "proxied");
    let out = pin(&state, p.to_str().unwrap(), &AppType::Claude, "a").unwrap();
    assert_eq!(out.mode, PinMode::Route);
    assert!(!p.join(".claude/settings.local.json").exists());
    let rules = routing::list_rules(&state.db, "claude").unwrap();
    assert_eq!(rules.len(), 2);
    assert!(rules.iter().all(|r| r.target_provider_id == "a"));
    let facts = |cwd: &'static str| routing::RequestFacts {
        cwd: Some(cwd),
        ..routing::RequestFacts::from_body("m", &Value::Null, chrono::NaiveTime::MIN)
    };
    let dir = Box::leak(p.display().to_string().into_boxed_str());
    let sub = Box::leak(format!("{dir}/src").into_boxed_str());
    assert!(routing::first_match(&rules, &facts(dir)).is_some());
    assert!(routing::first_match(&rules, &facts(sub)).is_some());
    assert!(routing::first_match(&rules, &facts("/elsewhere")).is_none());
    unpin(&state, p.to_str().unwrap(), &AppType::Claude).unwrap();
    assert!(routing::list_rules(&state.db, "claude").unwrap().is_empty());
}

#[test]
#[serial]
fn codex_pin_exposes_a_profile_and_unpin_hides_it() {
    let home = TestHome::new();
    let state = state();
    state
        .db
        .save_provider(
            "codex",
            &Provider::with_id(
                "relay".into(),
                "Relay".into(),
                json!({
                    "auth": {"OPENAI_API_KEY": "sk-r"},
                    "config": "model_provider = \"relay\"\nmodel = \"gpt-5\"\n\n[model_providers.relay]\nname = \"Relay\"\nbase_url = \"https://r.example/v1\"\n"
                }),
                None,
            ),
        )
        .unwrap();
    let p = project(&home, "cx");
    let out = pin(&state, p.to_str().unwrap(), &AppType::Codex, "Relay").unwrap();
    assert_eq!(out.mode, PinMode::Profile);
    assert!(out.hint.unwrap().contains("--profile cc-relay"));
    assert!(crate::services::codex_profiles::list(&state)
        .unwrap()
        .iter()
        .any(|e| e.exposed));
    unpin(&state, p.to_str().unwrap(), &AppType::Codex).unwrap();
    assert!(!crate::services::codex_profiles::list(&state)
        .unwrap()
        .iter()
        .any(|e| e.exposed));
}

#[test]
#[serial]
fn tracked_or_unignored_secret_files_are_warned_about() {
    let home = TestHome::new();
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("git not available, skipping");
        return;
    }
    let state = state();
    claude_provider(&state, "a", "https://a.example", "sk-a");
    let p = project(&home, "repo");
    let ok = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&p)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let out = pin(&state, p.to_str().unwrap(), &AppType::Claude, "a").unwrap();
    assert!(
        out.warnings.iter().any(|w| w.contains("not ignored")),
        "{:?}",
        out.warnings
    );
    std::fs::write(p.join(".gitignore"), ".claude/settings.local.json\n").unwrap();
    let out = pin(&state, p.to_str().unwrap(), &AppType::Claude, "a").unwrap();
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
}
