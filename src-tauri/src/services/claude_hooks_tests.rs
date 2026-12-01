use std::sync::Arc;

use serde_json::{json, Value};
use serial_test::serial;

use super::*;
use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file, write_json_file};
use crate::database::Database;
use crate::provider::Provider;
use crate::services::ProviderService;
use crate::store::AppState;
use crate::test_support::TestHome;

fn live() -> Value {
    read_json_file(&get_claude_settings_path()).expect("read live")
}

fn live_commands() -> Vec<String> {
    crate::services::live_overlay::claude_list_hooks(&live())
        .into_iter()
        .map(|(_, _, c, _)| c)
        .collect()
}

fn provider(id: &str, url: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": format!("tok-{id}") } }),
        None,
    )
}

fn new_hook(command: &str) -> ManagedHook {
    ManagedHook {
        id: String::new(),
        event: "PreToolUse".into(),
        matcher: Some("Bash".into()),
        command: command.into(),
        timeout: Some(5),
        description: None,
        enabled: true,
    }
}

#[tokio::test]
#[serial]
async fn hooks_survive_provider_switches_and_proxy_takeover() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().expect("db"));
    let state = AppState::new(db.clone());
    db.save_provider("claude", &provider("a", "https://a.example"))
        .unwrap();
    db.save_provider("claude", &provider("b", "https://b.example"))
        .unwrap();
    ProviderService::switch(&state, AppType::Claude, "a").expect("switch to a");

    // A hand-written hook next to the managed one.
    let mut v = live();
    v["hooks"] =
        json!({ "Stop": [ { "hooks": [ { "type": "command", "command": "user-stop" } ] } ] });
    write_json_file(&get_claude_settings_path(), &v).unwrap();

    let managed = upsert(new_hook("ccs-guard")).expect("add hook");
    assert!(live_commands().contains(&"ccs-guard".to_string()));
    let ov = overview();
    assert_eq!(ov.managed.len(), 1);
    assert_eq!(ov.unmanaged.len(), 1);
    assert_eq!(ov.unmanaged[0].command, "user-stop");

    // Switch away and back: the managed hook is re-added, never backfilled
    // into the provider snapshot.
    ProviderService::switch(&state, AppType::Claude, "b").expect("switch to b");
    assert!(live_commands().contains(&"ccs-guard".to_string()));
    let stored_a = db.get_all_providers("claude").unwrap()["a"].clone();
    assert!(
        !stored_a.settings_config.to_string().contains("ccs-guard"),
        "managed hook leaked into the provider backfill"
    );
    ProviderService::switch(&state, AppType::Claude, "a").expect("switch back");
    assert_eq!(
        live_commands()
            .iter()
            .filter(|c| c.as_str() == "ccs-guard")
            .count(),
        1
    );

    // Proxy takeover and restore.
    let proxy = &state.proxy_service;
    proxy
        .backup_live_config_strict(&AppType::Claude)
        .await
        .expect("backup");
    let backup = db.get_live_backup("claude").await.unwrap().unwrap();
    assert!(!backup.original_config.contains("ccs-guard"));
    proxy
        .takeover_live_config_strict(&AppType::Claude)
        .await
        .expect("takeover");
    assert!(live_commands().contains(&"ccs-guard".to_string()));

    // Disabled while taken over: the restore must not bring it back.
    set_enabled(&managed.id, false).expect("disable");
    assert!(!live_commands().contains(&"ccs-guard".to_string()));
    proxy
        .restore_live_config_for_app_inner(&AppType::Claude)
        .await
        .expect("restore");
    assert!(!live_commands().contains(&"ccs-guard".to_string()));
    set_enabled(&managed.id, true).expect("enable");
    assert!(live_commands().contains(&"ccs-guard".to_string()));
}

#[test]
#[serial]
fn disabling_removes_exactly_the_hook_and_enabling_restores_it() {
    let _home = TestHome::new();
    let original = json!({
        "env": { "X": "1" },
        "hooks": { "PreToolUse": [ { "matcher": "Bash", "hooks": [ { "type": "command", "command": "mine" } ] } ] }
    });
    write_json_file(&get_claude_settings_path(), &original).unwrap();
    let original_text = std::fs::read_to_string(get_claude_settings_path()).unwrap();

    let hook = upsert(new_hook("ccs-guard")).expect("add");
    assert_eq!(live_commands(), vec!["mine", "ccs-guard"]);
    set_enabled(&hook.id, false).expect("disable");
    assert_eq!(
        std::fs::read_to_string(get_claude_settings_path()).unwrap(),
        original_text
    );
    set_enabled(&hook.id, true).expect("enable");
    assert_eq!(live_commands(), vec!["mine", "ccs-guard"]);
    delete(&hook.id).expect("delete");
    assert_eq!(
        std::fs::read_to_string(get_claude_settings_path()).unwrap(),
        original_text
    );
}

#[test]
#[serial]
fn adopting_a_hand_written_hook_keeps_the_file() {
    let _home = TestHome::new();
    let original = json!({
        "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "say done" } ] } ] }
    });
    write_json_file(&get_claude_settings_path(), &original).unwrap();
    let before = std::fs::read_to_string(get_claude_settings_path()).unwrap();
    let ov = overview();
    let adopted = adopt(ov.unmanaged[0].clone()).expect("adopt");
    assert_eq!(adopted.event, "Stop");
    assert_eq!(adopted.matcher, None);
    assert_eq!(
        std::fs::read_to_string(get_claude_settings_path()).unwrap(),
        before
    );
    assert!(overview().unmanaged.is_empty());
}

#[test]
fn validation_rejects_unknown_events_and_empty_commands() {
    let mut h = new_hook("x");
    h.event = "Nope".into();
    assert_eq!(normalize(h).unwrap_err().code(), "claude_hooks.invalid");
    assert!(normalize(new_hook("  ")).is_err());
    let mut stop = new_hook("x");
    stop.event = "Stop".into();
    assert_eq!(normalize(stop).unwrap().matcher, None);
}

#[cfg(unix)]
#[test]
fn test_run_feeds_the_sample_payload_on_stdin() {
    let result = test_run(
        "PreToolUse",
        Some("Bash"),
        "read line; echo \"$line\" | grep -q '\"tool_name\":\"Bash\"' && echo ok; exit 2",
        Some(5),
    )
    .expect("run");
    assert_eq!(result.exit_code, Some(2));
    assert!(result.blocking);
    assert_eq!(result.stdout.trim(), "ok");
    assert!(!result.timed_out);
}
