//! Team bundles, phase 3: signing in the app (CL-05), policies (CL-02) and
//! the background update check (CL-03).

use std::sync::Arc;

use serde_json::json;
use serial_test::serial;

use super::updates::{check_all, evaluate, CheckOutcome};
use super::*;
use crate::database::Database;
use crate::services::usage_controls::budget::{self, Budget};

const PASS: &str = "team-passphrase";
const V1: &str = include_str!("../team_fixtures/bundle-v1.json");
const V1_SIG: &str = include_str!("../team_fixtures/bundle-v1.json.sig");
const PUBKEY: &str = include_str!("../team_fixtures/team.key.pub");

fn setup() -> (tempfile::TempDir, AppState) {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    crate::secrets::install_memory_for_tests();
    (home, AppState::new(Arc::new(Database::memory().unwrap())))
}

fn b64_decode(s: &str) -> String {
    use base64::Engine;
    String::from_utf8(
        base64::engine::general_purpose::STANDARD
            .decode(s.trim())
            .unwrap(),
    )
    .unwrap()
}

// ─── CL-05 ───────────────────────────────────────────────────

#[test]
#[serial]
fn bundle_signed_in_the_app_verifies_with_catalog_verify_and_minisign() {
    let (home, state) = setup();
    assert!(signing::key_info().is_none());
    let err = signing::generate("short", false).unwrap_err();
    assert_eq!(err.code(), "team.signing_passphrase_too_short");
    let key = signing::generate(PASS, false).unwrap();
    assert_eq!(key.key_id.len(), 16);
    assert_eq!(signing::key_info(), Some(key.clone()));
    let err = signing::generate(PASS, false).unwrap_err();
    assert_eq!(err.code(), "team.signing_key_exists");

    // The secret stays in the keychain, encrypted with the passphrase.
    let stored =
        std::fs::read_to_string(home.path().join(".cc-switch/team-signing-key.json")).unwrap();
    assert!(stored.contains(crate::secrets::REF_PREFIX), "{stored}");
    let pub_file = b64_decode(&key.public_key);
    assert!(pub_file.starts_with("untrusted comment: minisign public key "));
    assert!(pub_file.contains(&key.public_key_line));

    let text = export_bundle(&state, "Acme", 3, None).unwrap();
    let path = home.path().join("acme bundle.json");
    let sig_path = signing::write_signed(&path, &text, PASS).unwrap();
    assert_eq!(sig_path, home.path().join("acme bundle.json.sig"));
    let sig = std::fs::read_to_string(&sig_path).unwrap();
    crate::services::catalog::verify(text.as_bytes(), &sig, &key.public_key).unwrap();
    assert_eq!(
        verify_bundle(text.as_bytes(), &sig, &key.public_key)
            .unwrap()
            .bundle_version,
        3
    );
    let sig_file = b64_decode(&sig);
    assert!(sig_file.contains("trusted comment: timestamp:"));
    assert!(sig_file.contains("\tfile:acme bundle.json"));
    // Tampering is detected; a wrong passphrase cannot sign.
    assert!(crate::services::catalog::verify(b"{}", &sig, &key.public_key).is_err());
    let err = signing::sign(b"x", "wrong-passphrase", "x").unwrap_err();
    assert_eq!(err.code(), "team.signing_passphrase_wrong");

    // Members fetch it like any bundle.
    let sub = subscribe(&state, "Acme", &path.to_string_lossy(), &key.public_key).unwrap();
    let fetched = tauri::async_runtime::block_on(fetch_bundle(&sub)).unwrap();
    assert_eq!(fetched.team, "Acme");

    // The minisign CLI accepts the same files (when it is installed).
    if let Ok(out) = std::process::Command::new("minisign").arg("-v").output() {
        if out.status.success() {
            let dir = home.path();
            std::fs::write(dir.join("team.pub"), &pub_file).unwrap();
            std::fs::write(dir.join("bundle.minisig"), &sig_file).unwrap();
            let status = std::process::Command::new("minisign")
                .args(["-V", "-p"])
                .arg(dir.join("team.pub"))
                .arg("-m")
                .arg(&path)
                .arg("-x")
                .arg(dir.join("bundle.minisig"))
                .status()
                .unwrap();
            assert!(status.success(), "minisign -V rejected the signature");
        }
    }

    // A hand-edited bundle (e.g. with a policy) can be signed in place.
    let edited = text.replace("\"bundleVersion\": 3", "\"bundleVersion\": 4");
    std::fs::write(&path, &edited).unwrap();
    signing::sign_file(&path, PASS).unwrap();
    let sig = std::fs::read_to_string(&sig_path).unwrap();
    assert_eq!(
        verify_bundle(edited.as_bytes(), &sig, &key.public_key)
            .unwrap()
            .bundle_version,
        4
    );

    // Replacing the key changes it; deleting removes it.
    let other = signing::generate(PASS, true).unwrap();
    assert_ne!(other.public_key, key.public_key);
    signing::delete().unwrap();
    assert!(signing::key_info().is_none());
    assert_eq!(
        signing::sign(b"x", PASS, "x").unwrap_err().code(),
        "team.signing_key_missing"
    );
}

// ─── CL-02 ───────────────────────────────────────────────────

fn team_budget() -> Budget {
    serde_json::from_value(json!({
        "id": "team-monthly",
        "name": "Team monthly cap",
        "scope": "global",
        "period": "monthly",
        "amountUsd": 200.0,
        "action": "notify",
    }))
    .unwrap()
}

fn rule() -> crate::proxy::routing::RoutingRule {
    serde_json::from_value(json!({
        "id": "team-long",
        "name": "Long context to relay",
        "targetProviderId": "acme-relay",
        "conditions": { "minBodyBytes": 200000 },
    }))
    .unwrap()
}

fn policy_bundle() -> String {
    let mut v: serde_json::Value = serde_json::from_str(V1).unwrap();
    v["bundleVersion"] = json!(5);
    v["policy"] = json!({
        "allowedBaseUrls": ["https://*.acme.example*"],
        "budgets": [team_budget()],
        "routingRules": { "claude": [rule()] },
        "proxy": { "listenPort": 15800 },
    });
    serde_json::to_string_pretty(&v).unwrap()
}

#[tokio::test]
#[serial]
async fn policy_locks_budgets_in_ui_and_local_api_until_unsubscribed() {
    let (home, state) = setup();
    let key = signing::generate(PASS, false).unwrap();
    let path = home.path().join("bundle.json");
    signing::write_signed(&path, &policy_bundle(), PASS).unwrap();
    let sub = subscribe(&state, "Acme", &path.to_string_lossy(), &key.public_key).unwrap();
    let bundle = fetch_bundle(&sub).await.unwrap();
    let preview = diff(&state, &sub, &bundle).unwrap();
    assert_eq!(preview.policy.as_ref().unwrap().budgets.len(), 1);

    // A member's own budget and a provider outside the allowed URLs.
    let mut own = team_budget();
    own.id = "mine".into();
    own.name = "Mine".into();
    budget::save_budgets(&state.db, &[own.clone()]).unwrap();
    crate::services::sync_records::tests::add_provider(&state.db, "claude", "other", "Other", "sk");

    let keys: Vec<String> = preview.items.iter().map(|i| i.key.clone()).collect();
    let res = apply(&state, &sub.id, &bundle, &keys, &HashMap::new(), None).unwrap();
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let budgets = budget::list_budgets(&state.db);
    assert_eq!(budgets.len(), 2);
    assert_eq!(
        crate::proxy::routing::list_rules(&state.db, "claude").unwrap()[0].id,
        "team-long"
    );
    let locks = policy::locks(&state.db);
    assert_eq!(locks.budget_ids, vec!["team-monthly".to_string()]);
    assert_eq!(locks.proxy_fields, vec!["listenPort".to_string()]);

    // UI path (save_budgets): editing or deleting the team budget fails...
    let mut edited = budgets.clone();
    edited
        .iter_mut()
        .find(|b| b.id == "team-monthly")
        .unwrap()
        .amount_usd = 1e6;
    assert_eq!(
        budget::save_budgets(&state.db, &edited).unwrap_err().code(),
        "team.policy_locked"
    );
    let without: Vec<Budget> = budgets
        .iter()
        .filter(|b| b.id != "team-monthly")
        .cloned()
        .collect();
    assert_eq!(
        budget::save_budgets(&state.db, &without)
            .unwrap_err()
            .code(),
        "team.policy_locked"
    );
    // ...while the member's own budgets stay editable.
    let mut mine = budgets.clone();
    mine.iter_mut().find(|b| b.id == "mine").unwrap().amount_usd = 5.0;
    budget::save_budgets(&state.db, &mine).unwrap();

    // Local API: same rule.
    let ctx = crate::local_api::ApiContext {
        state: state.clone(),
        events: Arc::new(crate::local_api::NoEvents),
    };
    let listed = crate::local_api::dispatch(&ctx, "budgets.list", json!({}))
        .await
        .unwrap();
    let team = listed["budgets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["budget"]["id"] == "team-monthly")
        .unwrap();
    assert_eq!(team["lockedByTeam"], true);
    let err = crate::local_api::dispatch(&ctx, "budgets.save", json!({ "budgets": without }))
        .await
        .err()
        .unwrap();
    match err {
        crate::local_api::methods::MethodError::App(e) => {
            assert_eq!(e.code(), "team.policy_locked")
        }
        other => panic!("{other:?}"),
    }

    // Locked routing rules and proxy settings.
    let err = crate::proxy::routing::save_rules(&state.db, "claude", &[]).unwrap_err();
    assert_eq!(err.code(), "team.policy_locked");
    let mut global = state.db.get_global_proxy_config().await.unwrap();
    global.listen_port = 15801;
    assert_eq!(
        policy::check_global_proxy(&state.db, &global)
            .unwrap_err()
            .code(),
        "team.policy_locked"
    );

    // Violations are reported, not fixed.
    let violations = policy::violations(&state.db).await.unwrap();
    assert!(
        violations
            .iter()
            .any(|v| v.kind == "base_url" && v.item == "claude/other"),
        "{violations:?}"
    );
    assert!(!violations.iter().any(|v| v.item == "claude/acme-relay"));
    assert!(violations
        .iter()
        .any(|v| v.kind == "proxy" && v.item == "listenPort"));
    assert!(
        crate::proxy::routing::list_rules(&state.db, "claude")
            .unwrap()
            .len()
            == 1
    );

    // Unsubscribing unlocks; the items stay as local ones.
    unsubscribe(&state, &sub.id).unwrap();
    assert_eq!(policy::locks(&state.db), policy::PolicyLocks::default());
    budget::save_budgets(&state.db, &without).unwrap();
    crate::local_api::dispatch(&ctx, "budgets.save", json!({ "budgets": [] }))
        .await
        .unwrap();
    assert!(budget::list_budgets(&state.db).is_empty());
    crate::proxy::routing::save_rules(&state.db, "claude", &[]).unwrap();
    assert!(policy::violations(&state.db).await.unwrap().is_empty());
}

#[test]
fn policy_is_validated_and_base_urls_are_found() {
    let mut v: serde_json::Value = serde_json::from_str(V1).unwrap();
    v["policy"] = json!({ "routingRules": { "not-an-app": [] } });
    let err = parse_bundle(v.to_string().as_bytes()).unwrap_err();
    assert_eq!(err.code(), "team.bundle_invalid");
    let urls = policy::provider_base_urls(&json!({
        "env": { "ANTHROPIC_BASE_URL": "https://a.example" },
        "config": "model = \"x\"\nbase_url = \"https://codex.example/v1\"\n",
        "options": { "baseURL": "https://b.example" },
    }));
    assert_eq!(urls.len(), 3, "{urls:?}");
    assert!(policy::url_allowed(
        &["https://*.example".into()],
        "https://a.example"
    ));
    assert!(!policy::url_allowed(
        &["https://*.corp".into()],
        "https://a.example"
    ));
    assert!(policy::url_allowed(&[], "anything"));
}

// ─── CL-03 ───────────────────────────────────────────────────

fn activity_kinds(db: &Database) -> Vec<String> {
    db.list_activity(100)
        .unwrap()
        .into_iter()
        .map(|e| e.kind)
        .collect()
}

#[tokio::test]
#[serial]
async fn background_check_reports_updates_and_bad_signatures_but_not_network_errors() {
    let (home, state) = setup();
    let dir = home.path().join("published");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bundle.json");
    std::fs::write(&path, V1).unwrap();
    std::fs::write(dir.join("bundle.json.sig"), V1_SIG).unwrap();
    let sub = subscribe(&state, "Acme", &path.to_string_lossy(), PUBKEY).unwrap();

    // A newer signed version: one activity event, nothing applied.
    let out = check_all(&state.db).await;
    assert_eq!(
        out,
        vec![(sub.id.clone(), CheckOutcome::UpdateAvailable(1))]
    );
    let s = find_sub(&state, &sub.id).unwrap();
    assert_eq!(s.available_version, Some(1));
    assert!(s.last_checked_at.is_some());
    assert_eq!(s.bundle_version, None, "nothing is applied automatically");
    assert!(state
        .db
        .get_provider_by_id("acme-relay", "claude")
        .unwrap()
        .is_none());
    check_all(&state.db).await;
    assert_eq!(activity_kinds(&state.db), vec!["team_bundle_update"]);

    // Network error: the last result stays, nothing is recorded.
    let s = find_sub(&state, &sub.id).unwrap();
    let out = evaluate(&state.db, &s, Err(AppError::Message("offline".into()))).unwrap();
    assert_eq!(out, CheckOutcome::Unreachable);
    assert_eq!(find_sub(&state, &sub.id).unwrap(), s);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(check_all(&state.db).await[0].1, CheckOutcome::Unreachable);
    assert_eq!(find_sub(&state, &sub.id).unwrap(), s);
    assert_eq!(activity_kinds(&state.db).len(), 1);

    // An invalid signature records a warning (once) and keeps the result.
    std::fs::write(&path, V1.replace("relay.acme.example", "evil.example")).unwrap();
    assert_eq!(check_all(&state.db).await[0].1, CheckOutcome::Invalid);
    assert_eq!(check_all(&state.db).await[0].1, CheckOutcome::Invalid);
    let kinds = activity_kinds(&state.db);
    assert_eq!(
        kinds.iter().filter(|k| *k == "team_bundle_invalid").count(),
        1,
        "{kinds:?}"
    );
    assert_eq!(
        find_sub(&state, &sub.id).unwrap().available_version,
        Some(1)
    );

    // Once applied, the same version is up to date.
    std::fs::write(&path, V1).unwrap();
    let v1 = fetch_bundle(&sub).await.unwrap();
    let keys: Vec<String> = diff(&state, &sub, &v1)
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.key)
        .collect();
    apply(&state, &sub.id, &v1, &keys, &HashMap::new(), None).unwrap();
    assert_eq!(find_sub(&state, &sub.id).unwrap().available_version, None);
    assert_eq!(check_all(&state.db).await[0].1, CheckOutcome::UpToDate);
}
