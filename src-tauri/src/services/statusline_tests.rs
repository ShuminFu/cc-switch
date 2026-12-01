//! OB-03 status-line tests.

use std::sync::Arc;

use serde_json::json;
use serial_test::serial;

use super::*;
use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, write_json_file};
use crate::database::Database;
use crate::provider::Provider;
use crate::services::ProviderService;
use crate::store::AppState;
use crate::test_support::TestHome;

fn seed(db: &Database) {
    let ts = Local::now().timestamp();
    let conn = db.conn.lock().unwrap();
    conn.execute_batch(&format!(
        "INSERT INTO providers (id, app_type, name, settings_config, is_current)
           VALUES ('p1', 'claude', 'Relay One', '{{}}', 1), ('p2', 'claude', 'Relay Two', '{{}}', 0);
         INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
            total_cost_usd, latency_ms, status_code, created_at, session_id)
         VALUES ('a', 'p2', 'claude', 'm', '0.25', 1, 200, {t1}, 'sess-1'),
                ('b', 'p2', 'claude', 'm', '0.50', 1, 200, {ts}, 'sess-1'),
                ('c', 'p1', 'claude', 'm', '2.00', 1, 200, {ts}, 'other');",
        t1 = ts - 60
    ))
    .unwrap();
    let budgets = json!([
        { "id": "g", "name": "Daily cap", "scope": "global", "period": "daily",
          "amountUsd": 10.0, "action": "notify" },
        { "id": "s", "name": "Per session", "scope": "session", "period": "daily",
          "amountUsd": 1.0, "action": "block" }
    ]);
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)",
        rusqlite::params![budget::BUDGETS_KEY, budgets.to_string()],
    )
    .unwrap();
}

#[test]
fn parses_claude_code_status_json() {
    let input = StatusInput::parse(
        r#"{"session_id":"abc","cwd":"/x","model":{"id":"claude-opus"},
            "cost":{"total_cost_usd":0.1234,"total_duration_ms":5}}"#,
    );
    assert_eq!(input.session_id.as_deref(), Some("abc"));
    assert_eq!(input.claude_cost_usd, Some(0.1234));
    assert_eq!(StatusInput::parse("not json"), StatusInput::default());
}

#[test]
fn shows_session_provider_cost_today_and_nearest_budget() {
    let db = Database::memory().unwrap();
    seed(&db);
    let conn = db.conn.lock().unwrap();
    let input = StatusInput {
        session_id: Some("sess-1".into()),
        claude_cost_usd: Some(9.0),
    };
    let line = compute(&conn, &input, None, &Local::now());
    // The provider that served the session, not the current one.
    assert_eq!(line.provider.as_deref(), Some("Relay Two"));
    assert_eq!(line.session_cost_usd, Some(0.75));
    assert!(!line.session_cost_estimated);
    assert!((line.today_usd.unwrap() - 2.75).abs() < 1e-9);
    // Session budget 75% beats the daily cap at 27.5%.
    let (name, percent, ..) = line.budget.clone().unwrap();
    assert_eq!(name, "Per session");
    assert!((percent - 75.0).abs() < 1e-6);
    assert_eq!(
        line.render(),
        "Relay Two · session $0.75 · today $2.75 · Per session 75% ($0.75/$1.00)"
    );
}

#[test]
fn unknown_session_falls_back_to_current_provider_and_claude_estimate() {
    let db = Database::memory().unwrap();
    seed(&db);
    let conn = db.conn.lock().unwrap();
    let input = StatusInput {
        session_id: Some("new".into()),
        claude_cost_usd: Some(0.5),
    };
    let line = compute(&conn, &input, None, &Local::now());
    assert_eq!(line.provider.as_deref(), Some("Relay One"));
    assert!(line.render().contains("session ~$0.50"));
    // The device setting wins over the database flag.
    let line = compute(&conn, &input, Some("p2".into()), &Local::now());
    assert_eq!(line.provider.as_deref(), Some("Relay Two"));
}

#[test]
fn empty_database_still_renders_a_line() {
    let db = Database::memory().unwrap();
    let conn = db.conn.lock().unwrap();
    let line = compute(&conn, &StatusInput::default(), None, &Local::now());
    assert_eq!(line.render(), "CC Switch · today $0.00");
}

#[test]
fn read_only_connection_reads_a_file_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cc-switch.db");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);")
            .unwrap();
    }
    let conn = open_read_only(&path).unwrap();
    let x: i64 = conn.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
    assert_eq!(x, 1);
    assert!(conn.execute("INSERT INTO t VALUES (2)", []).is_err());
}

#[test]
fn command_quotes_paths_with_spaces() {
    assert_eq!(command_for("cc-switch-cli"), "cc-switch-cli statusline");
    if !cfg!(windows) {
        assert_eq!(
            command_for("/opt/cc switch/cli"),
            "'/opt/cc switch/cli' statusline"
        );
    }
}

fn live_text() -> String {
    std::fs::read_to_string(get_claude_settings_path()).unwrap()
}

fn live_status_command() -> Option<String> {
    let v: Value = serde_json::from_str(&live_text()).ok()?;
    v.get("statusLine")?
        .get("command")?
        .as_str()
        .map(str::to_string)
}

/// OB-03 acceptance: installing and removing round-trips `settings.json`,
/// restoring the user's own `statusLine`.
#[test]
#[serial]
fn install_and_remove_round_trip_settings_json() {
    let _home = TestHome::new();
    let original = json!({
        "env": { "ANTHROPIC_BASE_URL": "https://a.example" },
        "statusLine": { "type": "command", "command": "my-own-line" },
        "model": "opus"
    });
    write_json_file(&get_claude_settings_path(), &original).unwrap();
    let original_text = live_text();

    let info = install("cc-switch-cli statusline").unwrap();
    assert!(info.installed);
    assert_eq!(
        live_status_command().as_deref(),
        Some("cc-switch-cli statusline")
    );
    let v: Value = serde_json::from_str(&live_text()).unwrap();
    assert_eq!(v["statusLine"]["type"], "command");
    assert_eq!(v["model"], "opus");
    // Installing again (e.g. a new CLI path) keeps the original previous value.
    install("/usr/local/bin/cc-switch-cli statusline").unwrap();

    let info = uninstall().unwrap();
    assert!(!info.installed);
    assert_eq!(live_text(), original_text);
}

#[test]
#[serial]
fn install_without_a_previous_status_line_removes_cleanly() {
    let _home = TestHome::new();
    let original = json!({ "env": { "X": "1" } });
    write_json_file(&get_claude_settings_path(), &original).unwrap();
    let original_text = live_text();
    install("cc-switch-cli statusline").unwrap();
    assert!(live_status_command().is_some());
    uninstall().unwrap();
    assert_eq!(live_text(), original_text);
}

fn provider(id: &str, url: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": format!("tok-{id}") } }),
        None,
    )
}

/// The status line survives provider switches and never leaks into a
/// provider snapshot (ADR-0015).
#[test]
#[serial]
fn status_line_survives_provider_switches() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().expect("db"));
    let state = AppState::new(db.clone());
    db.save_provider("claude", &provider("a", "https://a.example"))
        .unwrap();
    db.save_provider("claude", &provider("b", "https://b.example"))
        .unwrap();
    ProviderService::switch(&state, AppType::Claude, "a").expect("switch to a");
    install("cc-switch-cli statusline").unwrap();
    assert!(live_status_command().is_some());

    ProviderService::switch(&state, AppType::Claude, "b").expect("switch to b");
    assert_eq!(
        live_status_command().as_deref(),
        Some("cc-switch-cli statusline")
    );
    let stored_a = db.get_all_providers("claude").unwrap()["a"].clone();
    assert!(
        !stored_a.settings_config.to_string().contains("statusline"),
        "status line leaked into the provider backfill"
    );
    uninstall().unwrap();
    assert!(live_status_command().is_none());
    ProviderService::switch(&state, AppType::Claude, "a").expect("switch back");
    assert!(live_status_command().is_none());
}
