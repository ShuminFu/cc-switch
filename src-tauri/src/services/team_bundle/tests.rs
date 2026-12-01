//! Tests of the team bundles (TS-03, CL-02..CL-05).
use super::*;
use crate::database::Database;
use serial_test::serial;
use std::sync::Arc;

const V1: &str = include_str!("../team_fixtures/bundle-v1.json");
const V1_SIG: &str = include_str!("../team_fixtures/bundle-v1.json.sig");
const V2: &str = include_str!("../team_fixtures/bundle-v2.json");
const V2_SIG: &str = include_str!("../team_fixtures/bundle-v2.json.sig");
const PUBKEY: &str = include_str!("../team_fixtures/team.key.pub");

fn setup() -> (tempfile::TempDir, AppState) {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    crate::secrets::install_memory_for_tests();
    (home, AppState::new(Arc::new(Database::memory().unwrap())))
}

#[test]
fn signed_bundle_verifies_and_tampering_is_rejected() {
    let b = verify_bundle(V1.as_bytes(), V1_SIG, PUBKEY).unwrap();
    assert_eq!(b.team, "Acme");
    assert_eq!(b.providers.len(), 1);
    let tampered = V1.replace("relay.acme.example", "evil.example");
    let err = verify_bundle(tampered.as_bytes(), V1_SIG, PUBKEY).unwrap_err();
    assert_eq!(err.code(), "team.signature_invalid");
    // A signature for another document does not verify either.
    assert!(verify_bundle(V2.as_bytes(), V1_SIG, PUBKEY).is_err());
}

#[test]
fn bundles_with_secrets_are_rejected() {
    let leaked = V1.replace(
        "\"ANTHROPIC_AUTH_TOKEN\": \"\"",
        "\"ANTHROPIC_AUTH_TOKEN\": \"sk-leaked\"",
    );
    let err = parse_bundle(leaked.as_bytes()).unwrap_err();
    assert_eq!(err.code(), "team.bundle_contains_secret");
}

#[test]
#[serial]
fn subscribe_preview_apply_then_update_with_diff() {
    let (_home, state) = setup();
    let sub = subscribe(
        &state,
        "Acme",
        "https://example.invalid/bundle.json",
        PUBKEY,
    )
    .unwrap();
    let v1 = verify_bundle(V1.as_bytes(), V1_SIG, PUBKEY).unwrap();

    let preview = diff(&state, &sub, &v1).unwrap();
    assert!(preview
        .items
        .iter()
        .all(|i| i.change == BundleChange::Added));
    let provider = preview
        .items
        .iter()
        .find(|i| i.key == "provider:claude/acme-relay")
        .unwrap();
    assert_eq!(provider.required_secrets, vec!["env.ANTHROPIC_AUTH_TOKEN"]);

    // The member enters their own key; it goes to the keychain.
    let selected: Vec<String> = preview.items.iter().map(|i| i.key.clone()).collect();
    let mut secrets = HashMap::new();
    secrets.insert(
        "provider:claude/acme-relay".to_string(),
        HashMap::from([(
            "env.ANTHROPIC_AUTH_TOKEN".to_string(),
            "sk-member-own".to_string(),
        )]),
    );
    let res = apply(&state, &sub.id, &v1, &selected, &secrets, None).unwrap();
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    assert_eq!(res.applied.len(), 4);
    let p = state
        .db
        .get_provider_by_id("acme-relay", "claude")
        .unwrap()
        .unwrap();
    assert_eq!(
        p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        "sk-member-own"
    );
    assert!(state
        .db
        .get_all_mcp_servers()
        .unwrap()
        .contains_key("acme-docs"));

    // Member edits the prompt locally; v2 changes provider + prompt and
    // drops the MCP server.
    let sub = find_sub(&state, &sub.id).unwrap();
    let mut prompt = state.db.get_prompts("claude").unwrap()["acme-style"].clone();
    prompt.content = "My own tweaks".into();
    state.db.save_prompt("claude", &prompt).unwrap();

    let v2 = verify_bundle(V2.as_bytes(), V2_SIG, PUBKEY).unwrap();
    let preview = diff(&state, &sub, &v2).unwrap();
    assert_eq!(preview.previous_version, Some(1));
    let get = |k: &str| preview.items.iter().find(|i| i.key == k).unwrap().clone();
    let prov = get("provider:claude/acme-relay");
    assert_eq!(prov.change, BundleChange::Changed);
    assert!(prov.selected_by_default);
    assert!(prov.required_secrets.is_empty(), "key already set locally");
    assert!(prov.fields.iter().any(|f| f.field == "name"));
    let json = serde_json::to_string(&prov).unwrap();
    assert!(!json.contains("sk-member-own"), "diff never shows keys");
    let pr = get("prompt:claude/acme-style");
    assert!(pr.local_modified && !pr.selected_by_default);
    let mcp = get("mcp:acme-docs");
    assert_eq!(mcp.change, BundleChange::Removed);
    assert_eq!(
        get("skill_repo:acme/skills").change,
        BundleChange::Unchanged
    );

    // Accept the defaults and pin the prompt as a local override.
    let selected: Vec<String> = preview
        .items
        .iter()
        .filter(|i| i.selected_by_default)
        .map(|i| i.key.clone())
        .collect();
    let res = apply(
        &state,
        &sub.id,
        &v2,
        &selected,
        &HashMap::new(),
        Some(vec!["prompt:claude/acme-style".into()]),
    )
    .unwrap();
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let p = state
        .db
        .get_provider_by_id("acme-relay", "claude")
        .unwrap()
        .unwrap();
    assert_eq!(p.name, "Acme Relay (EU)");
    assert_eq!(
        p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        "sk-member-own"
    );
    assert_eq!(
        state.db.get_prompts("claude").unwrap()["acme-style"].content,
        "My own tweaks"
    );
    assert!(!state
        .db
        .get_all_mcp_servers()
        .unwrap()
        .contains_key("acme-docs"));
    let sub = find_sub(&state, &sub.id).unwrap();
    assert_eq!(sub.bundle_version, Some(2));
    assert_eq!(sub.overrides, vec!["prompt:claude/acme-style".to_string()]);
}

#[test]
#[serial]
fn export_strips_secrets_and_round_trips() {
    let (_home, state) = setup();
    state
        .db
        .save_provider("claude", &{
            let mut p = Provider::with_id(
                "p".into(),
                "P".into(),
                serde_json::json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-admin", "ANTHROPIC_BASE_URL": "https://x"}}),
                None,
            );
            // RT-07: neither the CA bundle nor its path leave the machine.
            let ca = _home.path().join("corp-ca.pem");
            std::fs::write(&ca, "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n")
                .unwrap();
            p.meta = Some(crate::provider::ProviderMeta {
                ca_bundle: Some(ca.to_string_lossy().to_string()),
                outbound_proxy: Some("http://corp-proxy:3128".into()),
                ..Default::default()
            });
            p
        })
        .unwrap();
    // EX-01: MCP secrets (kept in the keychain) never reach a bundle.
    let mcp = McpServer {
        id: "gh".into(),
        name: "GitHub".into(),
        server: serde_json::json!({"command": "npx", "args": ["gh-mcp"],
            "env": {"GITHUB_PERSONAL_ACCESS_TOKEN": "ghp_adminSECRET", "LOG": "1"}}),
        apps: Default::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    };
    state.db.save_mcp_server(&mcp).unwrap();
    let text = export_bundle(&state, "Acme", 7, None).unwrap();
    assert!(!text.contains("sk-admin"));
    assert!(!text.contains("ghp_adminSECRET"));
    assert!(!text.contains(crate::secrets::REF_PREFIX));
    let bundle = parse_bundle(text.as_bytes()).unwrap();
    assert_eq!(bundle.mcp_servers[0].server["env"]["LOG"], "1");
    // Applying the bundle keeps the member's own token.
    apply_item(&state, &Item::Mcp(bundle.mcp_servers[0].clone()), None).unwrap();
    assert_eq!(
        state.db.get_all_mcp_servers().unwrap()["gh"].server["env"]["GITHUB_PERSONAL_ACCESS_TOKEN"],
        "ghp_adminSECRET"
    );
    assert!(!text.contains("BEGIN CERTIFICATE"));
    assert!(!text.contains("corp-ca.pem"));
    let parsed = parse_bundle(text.as_bytes()).unwrap();
    assert_eq!(parsed.bundle_version, 7);
    assert_eq!(
        parsed.providers[0].settings_config["env"]["ANTHROPIC_BASE_URL"],
        "https://x"
    );
}

/// AG-06 / AG-07: agents and commands travel in bundles and sync records.
#[test]
#[serial]
fn agents_and_commands_are_bundle_items_and_sync_records() {
    let (home, state) = setup();
    let agent = crate::services::library::upsert(
        &state.db,
        LibraryKind::Agent,
        LibraryItem {
            id: "rev".into(),
            name: "reviewer".into(),
            content: "---\ndescription: Reviews\n---\nBe careful.\n".into(),
            apps: Vec::new(),
            created_at: None,
            updated_at: None,
        },
    )
    .unwrap();
    crate::services::library::set_enabled(
        &state.db,
        LibraryKind::Agent,
        &agent.id,
        &AppType::Claude,
        true,
    )
    .unwrap();
    let records = sync_records::local_records(&state.db).unwrap();
    assert!(records.contains_key("agent:rev"), "{:?}", records.keys());

    let text = export_bundle(&state, "Acme", 1, None).unwrap();
    let bundle = parse_bundle(text.as_bytes()).unwrap();
    assert_eq!(bundle.agents.len(), 1);
    assert_eq!(bundle.agents[0].apps, vec!["claude".to_string()]);
    assert!(bundle.commands.is_empty());

    // A member without the agent gets the row and the file.
    crate::services::library::delete(&state.db, LibraryKind::Agent, "rev").unwrap();
    let file = home.path().join(".claude/agents/reviewer.md");
    assert!(!file.exists());
    apply_item(&state, &Item::Agent(bundle.agents[0].clone()), None).unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "---\ndescription: Reviews\n---\nBe careful.\n"
    );
    remove_item(&state, "agent:rev").unwrap();
    assert!(!file.exists());
}
