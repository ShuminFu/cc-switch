use serde_json::json;

use super::*;

fn hook(id: &str, event: &str, matcher: Option<&str>, command: &str) -> ManagedHook {
    ManagedHook {
        id: id.into(),
        event: event.into(),
        matcher: matcher.map(str::to_string),
        command: command.into(),
        timeout: None,
        description: None,
        enabled: true,
    }
}

#[test]
fn claude_hooks_apply_then_strip_is_identity() {
    let original = json!({
        "env": { "ANTHROPIC_BASE_URL": "https://a.example" },
        "hooks": {
            "PreToolUse": [
                { "matcher": "Bash", "hooks": [{ "type": "command", "command": "user-check" }] }
            ]
        }
    });
    let state = OverlayState {
        claude_hooks: vec![
            hook("h1", "PreToolUse", Some("Bash"), "ccs-guard"),
            hook("h2", "Stop", None, "notify-send done"),
        ],
        ..Default::default()
    };
    let mut v = original.clone();
    apply_claude(&mut v, &state);
    let bash = &v["hooks"]["PreToolUse"][0]["hooks"];
    assert_eq!(bash.as_array().unwrap().len(), 2);
    assert_eq!(
        v["hooks"]["Stop"][0]["hooks"][0]["command"],
        "notify-send done"
    );
    assert!(v["hooks"]["Stop"][0].get("matcher").is_none());

    // Idempotent.
    let once = v.clone();
    apply_claude(&mut v, &state);
    assert_eq!(v, once);

    strip_claude(&mut v, &state);
    assert_eq!(v, original);
    assert_eq!(
        serde_json::to_string_pretty(&v).unwrap(),
        serde_json::to_string_pretty(&original).unwrap()
    );
}

#[test]
fn disabled_hook_is_not_applied_but_still_stripped() {
    let mut h = hook("h1", "PostToolUse", Some("Edit|Write"), "fmt");
    h.enabled = false;
    let state = OverlayState {
        claude_hooks: vec![h.clone()],
        ..Default::default()
    };
    let mut v = json!({});
    apply_claude(&mut v, &state);
    assert_eq!(v, json!({}));

    let mut live = json!({});
    h.enabled = true;
    apply_claude(
        &mut live,
        &OverlayState {
            claude_hooks: vec![h],
            ..Default::default()
        },
    );
    assert!(live.get("hooks").is_some());
    strip_claude(&mut live, &state);
    assert_eq!(live, json!({}));
}

#[test]
fn claude_permissions_keep_preexisting_rules() {
    let original = json!({ "permissions": { "allow": ["Read"] }, "model": "x" });
    let state = OverlayState {
        claude_preset: Some(ClaudePresetState {
            preset_id: "p".into(),
            entries: PermissionLists {
                allow: vec!["Read".into(), "Grep".into()],
                deny: vec!["Edit".into()],
                ask: vec![],
            },
            preexisting: PermissionLists {
                allow: vec!["Read".into()],
                ..Default::default()
            },
        }),
        ..Default::default()
    };
    let mut v = original.clone();
    apply_claude(&mut v, &state);
    assert_eq!(v["permissions"]["allow"], json!(["Read", "Grep"]));
    assert_eq!(v["permissions"]["deny"], json!(["Edit"]));
    strip_claude(&mut v, &state);
    assert_eq!(
        serde_json::to_string_pretty(&v).unwrap(),
        serde_json::to_string_pretty(&original).unwrap()
    );
}

const CODEX_FIXTURE: &str = r#"model_provider = "custom"
model = "gpt-5"
approval_policy = "never" # mine

[model_providers.custom]
name = "Custom"
base_url = "https://custom.example/v1"
wire_api = "responses"

[profiles.work]
model = "o3"
model_provider = "custom"
"#;

fn codex_state() -> OverlayState {
    OverlayState {
        codex_preset: Some(CodexPresetState {
            preset_id: "read-only-review".into(),
            approval_policy: "on-request".into(),
            sandbox_mode: "read-only".into(),
        }),
        codex_profiles: vec![CodexProfileState {
            provider_id: "b".into(),
            name: "cc-b".into(),
            profile_toml: "model_provider = \"cc-b\"\nmodel = \"b-model\"\n".into(),
            provider_toml: Some(
                "name = \"B\"\nbase_url = \"https://b.example/v1\"\nenv_key = \"CC_SWITCH_B_API_KEY\"\n"
                    .into(),
            ),
            env_key: Some("CC_SWITCH_B_API_KEY".into()),
        }],
        ..Default::default()
    }
}

#[test]
fn codex_overlay_round_trips_exactly() {
    let state = codex_state();
    let applied = apply_codex(CODEX_FIXTURE, &state);
    let doc: toml::Table = toml::from_str(&applied).expect("valid toml");
    assert_eq!(doc["model_provider"].as_str(), Some("custom"));
    assert_eq!(doc["approval_policy"].as_str(), Some("on-request"));
    assert_eq!(doc["sandbox_mode"].as_str(), Some("read-only"));
    assert_eq!(
        doc["profiles"]["cc-b"]["model_provider"].as_str(),
        Some("cc-b")
    );
    assert_eq!(
        doc["model_providers"]["cc-b"]["base_url"].as_str(),
        Some("https://b.example/v1")
    );
    assert!(doc["profiles"].get("work").is_some());

    // Idempotent through finalize-style strip + apply.
    let again = apply_codex(&strip_codex(&applied, &state), &state);
    assert_eq!(again, applied);

    assert_eq!(strip_codex(&applied, &state), CODEX_FIXTURE);
}

#[test]
fn codex_overlay_on_empty_config_strips_to_empty() {
    let state = codex_state();
    let applied = apply_codex("", &state);
    assert!(applied.contains("[profiles.cc-b]"));
    assert_eq!(strip_codex(&applied, &state), "");
}

#[test]
fn codex_strip_leaves_unknown_profiles() {
    let state = codex_state();
    assert_eq!(strip_codex(CODEX_FIXTURE, &state), CODEX_FIXTURE);
}

#[test]
fn list_hooks_flattens_groups() {
    let v = json!({ "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "a", "timeout": 5 } ] } ] } });
    assert_eq!(
        claude::list_hooks(&v),
        vec![("Stop".to_string(), None, "a".to_string(), Some(5))]
    );
}
