//! Test backfill for DAO modules without coverage (CCS-132):
//! failover, mcp, prompts, settings, skills, stream_check,
//! universal_providers. Each area: happy path + the top error paths.
//!
//! Database failures are simulated by dropping the backing table, which is
//! what a corrupt or half-migrated database looks like to the DAO.

use serde_json::json;

use super::Database;
use crate::app_config::{InstalledSkill, McpServer, SkillApps};
use crate::prompt::Prompt;
use crate::provider::{Provider, UniversalProvider};
use crate::services::skill::SkillRepo;
use crate::services::stream_check::{StreamCheckConfig, StreamCheckResult};

fn db() -> Database {
    Database::memory().expect("memory db")
}

fn drop_table(db: &Database, table: &str) {
    db.conn
        .lock()
        .unwrap()
        .execute_batch(&format!("DROP TABLE {table}"))
        .unwrap();
}

fn provider(id: &str, name: &str) -> Provider {
    serde_json::from_value(json!({
        "id": id,
        "name": name,
        "settingsConfig": {"env": {}},
    }))
    .expect("provider")
}

// ─── failover ────────────────────────────────────────────────

#[test]
fn failover_queue_add_list_remove_clear() {
    let db = db();
    db.save_provider("claude", &provider("a", "A")).unwrap();
    db.save_provider("claude", &provider("b", "B")).unwrap();

    db.add_to_failover_queue("claude", "b").unwrap();
    assert!(db.is_in_failover_queue("claude", "b").unwrap());
    let queue = db.get_failover_queue("claude").unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].provider_id, "b");
    assert_eq!(db.get_failover_providers("claude").unwrap().len(), 1);
    let available: Vec<String> = db
        .get_available_providers_for_failover("claude")
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(available, vec!["a"]);

    db.remove_from_failover_queue("claude", "b").unwrap();
    assert!(!db.is_in_failover_queue("claude", "b").unwrap());
    db.add_to_failover_queue("claude", "a").unwrap();
    db.clear_failover_queue("claude").unwrap();
    assert!(db.get_failover_queue("claude").unwrap().is_empty());
}

#[test]
fn failover_unknown_provider_or_app_is_a_noop() {
    let db = db();
    db.save_provider("claude", &provider("a", "A")).unwrap();
    // Unknown id / wrong app type: nothing is queued, no error.
    db.add_to_failover_queue("claude", "missing").unwrap();
    db.add_to_failover_queue("codex", "a").unwrap();
    assert!(db.get_failover_queue("claude").unwrap().is_empty());
    assert!(!db.is_in_failover_queue("claude", "missing").unwrap());
}

#[test]
fn failover_reports_database_errors() {
    let db = db();
    drop_table(&db, "providers");
    assert!(db.get_failover_queue("claude").is_err());
    assert!(db.add_to_failover_queue("claude", "a").is_err());
    assert!(db.clear_failover_queue("claude").is_err());
}

// ─── mcp ─────────────────────────────────────────────────────

fn mcp(id: &str) -> McpServer {
    serde_json::from_value(json!({
        "id": id,
        "name": format!("Server {id}"),
        "server": {"type": "stdio", "command": "npx", "args": ["-y", id]},
        "apps": {"claude": true, "codex": false, "gemini": false},
        "tags": ["t1"],
    }))
    .expect("mcp server")
}

#[test]
fn mcp_save_update_list_delete() {
    let db = db();
    db.save_mcp_server(&mcp("one")).unwrap();
    let mut two = mcp("two");
    db.save_mcp_server(&two).unwrap();
    two.name = "Renamed".into();
    db.save_mcp_server(&two).unwrap();

    let all = db.get_all_mcp_servers().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all["two"].name, "Renamed");
    assert_eq!(all["one"].server["command"], "npx");
    assert_eq!(all["one"].tags, vec!["t1"]);

    db.delete_mcp_server("one").unwrap();
    assert!(!db.get_all_mcp_servers().unwrap().contains_key("one"));
    // Deleting a missing server is not an error.
    db.delete_mcp_server("missing").unwrap();
}

#[test]
fn mcp_reports_database_errors() {
    let db = db();
    drop_table(&db, "mcp_servers");
    assert!(db.get_all_mcp_servers().is_err());
    assert!(db.save_mcp_server(&mcp("x")).is_err());
}

// ─── prompts ─────────────────────────────────────────────────

fn prompt(id: &str, enabled: bool) -> Prompt {
    Prompt {
        id: id.into(),
        name: format!("Prompt {id}"),
        content: "# rules".into(),
        description: Some("d".into()),
        enabled,
        created_at: Some(1),
        updated_at: Some(2),
    }
}

#[test]
fn prompts_are_scoped_per_app() {
    let db = db();
    db.save_prompt("claude", &prompt("p1", true)).unwrap();
    db.save_prompt("codex", &prompt("p1", false)).unwrap();
    let claude = db.get_prompts("claude").unwrap();
    assert!(claude["p1"].enabled);
    assert!(!db.get_prompts("codex").unwrap()["p1"].enabled);

    db.delete_prompt("claude", "p1").unwrap();
    assert!(db.get_prompts("claude").unwrap().is_empty());
    assert_eq!(db.get_prompts("codex").unwrap().len(), 1);
    // Missing prompt delete is a no-op.
    db.delete_prompt("claude", "p1").unwrap();
}

#[test]
fn prompts_report_database_errors() {
    let db = db();
    drop_table(&db, "prompts");
    assert!(db.get_prompts("claude").is_err());
    assert!(db.save_prompt("claude", &prompt("p", true)).is_err());
    assert!(db.delete_prompt("claude", "p").is_err());
}

// ─── settings ────────────────────────────────────────────────

#[test]
fn settings_round_trip_and_flags() {
    let db = db();
    assert_eq!(db.get_setting("k").unwrap(), None);
    db.set_setting("k", "v").unwrap();
    db.set_setting("k", "v2").unwrap();
    assert_eq!(db.get_setting("k").unwrap().as_deref(), Some("v2"));

    db.set_setting("flag", "true").unwrap();
    assert!(db.get_bool_flag("flag").unwrap());
    assert!(!db.get_bool_flag("unset-flag").unwrap());

    db.set_global_proxy_url(Some("http://127.0.0.1:7890"))
        .unwrap();
    assert_eq!(
        db.get_global_proxy_url().unwrap().as_deref(),
        Some("http://127.0.0.1:7890")
    );
    db.set_global_proxy_url(None).unwrap();
    assert_eq!(db.get_global_proxy_url().unwrap(), None);
}

#[test]
fn settings_corrupt_json_config_is_reported() {
    let db = db();
    // A corrupt stored JSON config surfaces as an error instead of being
    // silently replaced by defaults.
    db.set_setting("stream_check_config", "{not json").unwrap();
    assert!(db.get_stream_check_config().is_err());
}

#[test]
fn settings_report_database_errors() {
    let db = db();
    drop_table(&db, "settings");
    assert!(db.get_setting("k").is_err());
    assert!(db.set_setting("k", "v").is_err());
}

// ─── skills ──────────────────────────────────────────────────

fn skill(id: &str) -> InstalledSkill {
    serde_json::from_value(json!({
        "id": id,
        "name": "Skill",
        "directory": id.replace(['/', ':'], "-"),
        "repoOwner": "owner",
        "repoName": "repo",
        "repoBranch": "main",
        "apps": {"claude": true},
        "installedAt": 1_700_000_000,
    }))
    .expect("skill")
}

#[test]
fn skills_crud_and_apps() {
    let db = db();
    db.save_skill(&skill("owner/repo:a")).unwrap();
    db.save_skill(&skill("owner/repo:b")).unwrap();
    assert_eq!(db.get_all_installed_skills().unwrap().len(), 2);

    let apps = SkillApps {
        codex: true,
        ..Default::default()
    };
    assert!(db.update_skill_apps("owner/repo:a", &apps).unwrap());
    let a = db.get_installed_skill("owner/repo:a").unwrap().unwrap();
    assert!(a.apps.codex && !a.apps.claude);

    assert!(db.delete_skill("owner/repo:b").unwrap());
    assert!(!db.delete_skill("owner/repo:b").unwrap());
    assert!(!db.update_skill_apps("missing", &apps).unwrap());
    assert!(db.get_installed_skill("missing").unwrap().is_none());

    db.clear_skills().unwrap();
    assert!(db.get_all_installed_skills().unwrap().is_empty());
}

#[test]
fn skill_repos_crud() {
    let db = db();
    let before = db.get_skill_repos().unwrap().len();
    let repo = SkillRepo {
        owner: "me".into(),
        name: "skills".into(),
        branch: "main".into(),
        enabled: true,
    };
    db.save_skill_repo(&repo).unwrap();
    assert_eq!(db.get_skill_repos().unwrap().len(), before + 1);
    db.delete_skill_repo("me", "skills").unwrap();
    assert_eq!(db.get_skill_repos().unwrap().len(), before);
}

#[test]
fn skills_report_database_errors() {
    let db = db();
    drop_table(&db, "skills");
    assert!(db.get_all_installed_skills().is_err());
    assert!(db.save_skill(&skill("x/y:z")).is_err());
    drop_table(&db, "skill_repos");
    assert!(db.get_skill_repos().is_err());
}

// ─── stream_check ────────────────────────────────────────────

fn check_result(tested_at: i64) -> StreamCheckResult {
    serde_json::from_value(json!({
        "status": "operational",
        "success": true,
        "message": "ok",
        "responseTimeMs": 120,
        "httpStatus": 200,
        "modelUsed": "",
        "testedAt": tested_at,
        "retryCount": 0,
    }))
    .expect("check result")
}

#[test]
fn stream_check_logs_and_config() {
    let db = db();
    let now = chrono::Utc::now().timestamp();
    db.save_stream_check_log("p", "P", "claude", &check_result(now))
        .unwrap();
    db.save_stream_check_log("p", "P", "claude", &check_result(now - 40 * 86400))
        .unwrap();
    assert_eq!(db.cleanup_old_stream_check_logs(30).unwrap(), 1);

    let config = StreamCheckConfig {
        timeout_secs: 3,
        max_retries: 1,
        degraded_threshold_ms: 900,
    };
    db.save_stream_check_config(&config).unwrap();
    let loaded = db.get_stream_check_config().unwrap();
    assert_eq!(loaded.timeout_secs, 3);
    assert_eq!(loaded.degraded_threshold_ms, 900);
}

#[test]
fn stream_check_defaults_and_errors() {
    let db = db();
    let default = StreamCheckConfig::default();
    assert_eq!(
        db.get_stream_check_config().unwrap().timeout_secs,
        default.timeout_secs
    );
    drop_table(&db, "stream_check_logs");
    assert!(db
        .save_stream_check_log("p", "P", "claude", &check_result(0))
        .is_err());
    assert!(db.cleanup_old_stream_check_logs(1).is_err());
}

// ─── universal providers ─────────────────────────────────────

fn universal(id: &str) -> UniversalProvider {
    serde_json::from_value(json!({
        "id": id,
        "name": "Relay",
        "providerType": "newapi",
        "apps": {"claude": true, "codex": true, "gemini": false},
        "baseUrl": "https://relay.example",
        "apiKey": "sk-test",
    }))
    .expect("universal provider")
}

#[test]
fn universal_providers_crud() {
    let db = db();
    db.save_universal_provider(&universal("u1")).unwrap();
    let mut u = universal("u1");
    u.name = "Renamed".into();
    db.save_universal_provider(&u).unwrap();
    assert_eq!(db.get_all_universal_providers().unwrap().len(), 1);
    assert_eq!(
        db.get_universal_provider("u1").unwrap().unwrap().name,
        "Renamed"
    );
    assert!(db.delete_universal_provider("u1").unwrap());
    assert!(!db.delete_universal_provider("u1").unwrap());
    assert!(db.get_universal_provider("u1").unwrap().is_none());
}

#[test]
fn universal_providers_report_storage_errors() {
    let db = db();
    // Stored as JSON in the settings table.
    db.set_setting("universal_providers", "{corrupt").unwrap();
    assert!(db.get_all_universal_providers().is_err());
    drop_table(&db, "settings");
    assert!(db.get_all_universal_providers().is_err());
    assert!(db.save_universal_provider(&universal("u2")).is_err());
}
