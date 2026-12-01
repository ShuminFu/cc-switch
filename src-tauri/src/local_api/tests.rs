use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use serial_test::serial;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::client::{Client, ClientError};
use super::server::{codes, token_matches};
use super::*;
use crate::database::Database;
use crate::provider::Provider;

#[derive(Default)]
pub(crate) struct RecordingSink {
    pub events: Mutex<Vec<(String, Value)>>,
    pub tray_refreshes: Mutex<u32>,
}

impl EventSink for RecordingSink {
    fn emit(&self, event: &str, payload: Value) {
        self.events
            .lock()
            .unwrap()
            .push((event.to_string(), payload));
    }
    fn refresh_tray(&self) {
        *self.tray_refreshes.lock().unwrap() += 1;
    }
}

/// Points the home dir at a temp dir for the test's lifetime.
pub(crate) struct TestHome {
    pub dir: tempfile::TempDir,
}

impl TestHome {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings().unwrap();
        Self { dir }
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        std::env::remove_var("CC_SWITCH_TEST_HOME");
        let _ = crate::settings::reload_settings();
    }
}

/// Two Claude providers, the first one current.
pub(crate) fn seed(db: &Database) {
    for (id, name, url) in [
        ("p1", "First", "https://first.example"),
        ("p2", "Second", "https://second.example"),
    ] {
        let provider = Provider::with_id(
            id.into(),
            name.into(),
            json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": "sk-test" } }),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
    }
    db.set_current_provider("claude", "p1").unwrap();
}

#[test]
fn token_comparison() {
    assert!(token_matches("abc", "abc"));
    assert!(!token_matches("abc", "abd"));
    assert!(!token_matches("abc", "ab"));
    assert!(!token_matches("abc", "abcd"));
    assert!(!token_matches("", ""));
}

#[test]
#[serial]
fn discovery_keeps_the_token_in_the_keychain() {
    let _home = TestHome::new();
    crate::secrets::install_memory_for_tests();
    let path = discovery_path();
    write_discovery(
        &path,
        "/tmp/x.sock",
        "t0ken-0123456789abcdef0123456789abcdef",
    )
    .unwrap();
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(
        !raw.contains("t0ken-0123456789"),
        "plaintext token on disk: {raw}"
    );
    assert!(raw.contains(crate::secrets::REF_PREFIX));
    let d = read_discovery_at(&path).unwrap();
    assert_eq!(d.token, "t0ken-0123456789abcdef0123456789abcdef");
    assert_eq!(d.endpoint, "/tmp/x.sock");
    assert_eq!(d.pid, std::process::id());
    // The next start reuses the token.
    assert_eq!(load_or_create_token(&path), d.token);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

/// Start a server for `state` on a fresh endpoint; returns the endpoint.
pub(crate) async fn start_test_server(
    state: crate::store::AppState,
    sink: Arc<dyn EventSink>,
    token: &str,
    dir: &std::path::Path,
) -> String {
    let endpoint = transport::endpoint_for(dir);
    let listener = transport::Listener::bind(&endpoint).await.unwrap();
    let ctx = ApiContext {
        state,
        events: sink,
    };
    tokio::spawn(server::serve(listener, ctx, Arc::new(token.to_string())));
    endpoint
}

async fn raw_request(endpoint: &str, lines: &[Value]) -> Vec<Value> {
    let stream = transport::connect(endpoint).await.unwrap();
    let (r, mut w) = tokio::io::split(stream);
    for line in lines {
        let mut bytes = serde_json::to_vec(line).unwrap();
        bytes.push(b'\n');
        // The server may already have closed the connection (rejected auth).
        let _ = w.write_all(&bytes).await;
    }
    let _ = w.flush().await;
    let mut reader = BufReader::new(r);
    let mut out = Vec::new();
    let mut buf = String::new();
    while reader.read_line(&mut buf).await.unwrap_or(0) > 0 {
        out.push(serde_json::from_str(buf.trim()).unwrap());
        buf.clear();
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn socket_requires_the_token_and_mutations_emit_ui_events() {
    let home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    seed(&db);
    let state = crate::store::AppState::new(db.clone());
    let sink = Arc::new(RecordingSink::default());
    let token = "secret-token-0123456789abcdef0123";
    let endpoint = start_test_server(state, sink.clone(), token, home.dir.path()).await;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let sock = std::path::Path::new(&endpoint);
        assert_eq!(mode(sock), 0o600, "socket must be user-only");
        assert_eq!(mode(sock.parent().unwrap()), 0o700);
    }

    // Without auth: rejected and disconnected, even for a read.
    let replies = raw_request(
        &endpoint,
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "providers.list", "params": {"app": "claude"}}),
        ],
    )
    .await;
    assert_eq!(replies.len(), 1, "connection closes after the rejection");
    assert_eq!(replies[0]["error"]["code"], codes::UNAUTHORIZED);

    // Wrong token.
    match Client::connect_to(&endpoint, "nope").await {
        Err(ClientError::Unauthorized(_)) => {}
        Err(e) => panic!("expected Unauthorized, got {e}"),
        Ok(_) => panic!("expected Unauthorized, got a client"),
    }

    let mut client = Client::connect_to(&endpoint, token).await.unwrap();
    let list = client
        .call("providers.list", json!({ "app": "claude" }))
        .await
        .unwrap();
    assert_eq!(list["current"], "p1");
    assert_eq!(list["providers"].as_array().unwrap().len(), 2);

    match client.call("providers.delete", json!({})).await {
        Err(ClientError::Rpc { code, .. }) => assert_eq!(code, codes::METHOD_NOT_FOUND),
        other => panic!("unexpected {other:?}", other = other.map(|_| ())),
    }
    match client
        .call(
            "providers.switch",
            json!({ "app": "claude", "provider": "Nope" }),
        )
        .await
    {
        Err(ClientError::Rpc { code, app_code, .. }) => {
            assert_eq!(code, codes::APP_ERROR);
            assert_eq!(app_code.as_deref(), Some("INVALID_INPUT"));
        }
        other => panic!("unexpected {other:?}", other = other.map(|_| ())),
    }

    let switched = client
        .call(
            "providers.switch",
            json!({ "app": "claude", "provider": "second" }),
        )
        .await
        .unwrap();
    assert_eq!(switched["providerId"], "p2");
    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some("p2")
    );

    let events = sink.events.lock().unwrap().clone();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].0, "provider-switched");
    assert_eq!(events[0].1["appType"], "claude");
    assert_eq!(events[0].1["providerId"], "p2");
    assert!(events[0].1.get("proxyEnabled").is_some());
    assert_eq!(*sink.tray_refreshes.lock().unwrap(), 1);

    let status = client.call("proxy.status", json!({})).await.unwrap();
    assert_eq!(status["running"], false);
    assert!(status["takeover"].get("claude").is_some());
    let usage = client.call("usage.today", json!({})).await.unwrap();
    assert_eq!(usage["totalRequests"], 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn profile_activation_emits_profile_events() {
    let home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    seed(&db);
    let state = crate::store::AppState::new(db.clone());
    let profile = crate::services::profile::ProfileService::create(
        &state,
        "Client X",
        crate::services::profile::ProfileScope::Claude,
    )
    .unwrap();
    let sink = Arc::new(RecordingSink::default());
    let endpoint = start_test_server(state, sink.clone(), "tok", home.dir.path()).await;
    let mut client = Client::connect_to(&endpoint, "tok").await.unwrap();
    let res = client
        .call("profiles.activate", json!({ "profile": "client x" }))
        .await
        .unwrap();
    assert_eq!(res["profileId"], profile.id);
    assert_eq!(res["scope"], "claude");
    let names: Vec<String> = sink
        .events
        .lock()
        .unwrap()
        .iter()
        .map(|(e, _)| e.clone())
        .collect();
    assert_eq!(names, vec!["provider-switched", "profile-applied"]);
    let list = client.call("profiles.list", json!({})).await.unwrap();
    assert_eq!(list["current"]["claude"], profile.id.as_str());
}

// ---- EX-05: protocol v2 ----------------------------------------------------

async fn v2_server(db: &Arc<Database>) -> (TestHome, Client, Arc<RecordingSink>) {
    let home = TestHome::new();
    let sink = Arc::new(RecordingSink::default());
    let state = crate::store::AppState::new(db.clone());
    let endpoint = start_test_server(state, sink.clone(), "tok", home.dir.path()).await;
    let client = Client::connect_to(&endpoint, "tok").await.unwrap();
    (home, client, sink)
}

fn app_code(r: Result<Value, ClientError>) -> String {
    match r {
        Err(ClientError::Rpc { app_code, .. }) => app_code.unwrap_or_default(),
        other => panic!(
            "expected an app error, got {other:?}",
            other = other.map(|_| ())
        ),
    }
}

const SECOND: Duration = Duration::from_secs(1);

/// Wait up to `wait` for an event named `name` (others are skipped).
async fn expect_event(client: &mut Client, name: &str, wait: Duration) -> Value {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match client.next_event(left).await.unwrap() {
            Some(ev) if ev["event"] == name => return ev,
            Some(_) => continue,
            None => panic!("no {name} event within {wait:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn app_info_reports_protocol_v2_and_the_method_list() {
    let db = Arc::new(Database::memory().unwrap());
    let (_home, mut client, _) = v2_server(&db).await;
    let info = client.call("app.info", json!({})).await.unwrap();
    assert_eq!(info["protocol"], 2);
    assert_eq!(info["minProtocol"], 1);
    let names: Vec<&str> = info["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), spec::METHODS.len());
    assert!(names.contains(&"mcp.toggle") && names.contains(&"providers.list"));
    assert!(info["events"]
        .as_array()
        .unwrap()
        .contains(&json!("provider-switched")));
}

/// A v1 client: auth + one call, then nothing but silence even while
/// events are published.
async fn v1_client_sees_only_responses(endpoint: &str, db: &Arc<Database>) {
    let stream = transport::connect(endpoint).await.unwrap();
    let (r, mut w) = tokio::io::split(stream);
    for line in [
        json!({"jsonrpc": "2.0", "id": 1, "method": "auth", "params": {"token": "tok"}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "providers.list", "params": {"app": "claude"}}),
    ] {
        let mut bytes = serde_json::to_vec(&line).unwrap();
        bytes.push(b'\n');
        w.write_all(&bytes).await.unwrap();
    }
    w.flush().await.unwrap();
    let mut reader = BufReader::new(r);
    for id in [1, 2] {
        let mut buf = String::new();
        reader.read_line(&mut buf).await.unwrap();
        let reply: Value = serde_json::from_str(buf.trim()).unwrap();
        assert_eq!(reply["id"], id, "{reply}");
    }
    let state = crate::store::AppState::new(db.clone());
    tokio::task::spawn_blocking(move || {
        crate::services::ProviderService::switch(&state, crate::app_config::AppType::Claude, "p1")
    })
    .await
    .unwrap()
    .unwrap();
    let mut buf = String::new();
    let quiet = tokio::time::timeout(Duration::from_millis(400), reader.read_line(&mut buf)).await;
    assert!(quiet.is_err(), "unexpected message to a v1 client: {buf}");
}

/// A subscriber hears about a switch made in the UI (the `switch_provider`
/// command's path) within a second; other connections get no notifications.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn subscribers_receive_ui_switches_within_a_second() {
    let db = Arc::new(Database::memory().unwrap());
    seed(&db);
    let (home, mut client, _) = v2_server(&db).await;
    let sub = client
        .call(
            "events.subscribe",
            json!({ "events": ["provider-switched", "usage-log-recorded"] }),
        )
        .await
        .unwrap();
    assert_eq!(
        sub["subscribed"],
        json!(["provider-switched", "usage-log-recorded"])
    );

    let state = crate::store::AppState::new(db.clone());
    let started = std::time::Instant::now();
    tokio::task::spawn_blocking(move || {
        crate::commands::switch_provider_test_hook(&state, crate::app_config::AppType::Claude, "p2")
    })
    .await
    .unwrap()
    .unwrap();
    let ev = expect_event(&mut client, "provider-switched", SECOND).await;
    assert!(started.elapsed() < SECOND);
    assert_eq!(ev["data"]["appType"], "claude");
    assert_eq!(ev["data"]["providerId"], "p2");
    assert!(ev["ts"].as_i64().unwrap() > 0);

    // Calls still work on a subscribed connection.
    let list = client
        .call("providers.list", json!({ "app": "claude" }))
        .await
        .unwrap();
    assert_eq!(list["current"], "p2");

    // Usage events are coalesced.
    crate::usage_events::notify_log_recorded();
    crate::usage_events::notify_log_recorded();
    expect_event(&mut client, "usage-log-recorded", 2 * SECOND).await;

    // Filtered out: MCP toggles were not asked for.
    events::publish("mcp-toggled", json!({}));
    assert!(client
        .next_event(Duration::from_millis(300))
        .await
        .unwrap()
        .is_none());

    let endpoint = transport::endpoint_for(home.dir.path());
    v1_client_sees_only_responses(&endpoint, &db).await;
    // ... while the subscriber got that switch too.
    let ev = expect_event(&mut client, "provider-switched", SECOND).await;
    assert_eq!(ev["data"]["providerId"], "p1");

    // Unknown event names are rejected; unsubscribe stops notifications.
    assert_eq!(
        app_code(
            client
                .call("events.subscribe", json!({ "events": ["nope"] }))
                .await
        ),
        "INVALID_INPUT"
    );
    client.call("events.unsubscribe", json!({})).await.unwrap();
    events::publish("provider-switched", json!({}));
    assert!(client
        .next_event(Duration::from_millis(300))
        .await
        .unwrap()
        .is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn database_mode_has_no_event_subscriptions() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let ctx = ApiContext {
        state: crate::store::AppState::new(db),
        events: Arc::new(NoEvents),
    };
    match dispatch(&ctx, "events.subscribe", json!({})).await {
        Err(methods::MethodError::App(e)) => assert_eq!(e.code(), "local_api.events_need_app"),
        other => panic!("unexpected {other:?}", other = other.map(|_| ())),
    }
    assert!(matches!(
        dispatch(&ctx, "providers.delete", json!({})).await,
        Err(methods::MethodError::NotFound)
    ));
}

fn mcp_server(id: &str, name: &str) -> crate::app_config::McpServer {
    crate::app_config::McpServer {
        id: id.into(),
        name: name.into(),
        server: json!({
            "type": "stdio",
            "command": "uvx",
            "args": ["mcp-server-fetch"],
            "env": { "FETCH_TOKEN": "sk-mcp-secret-value" }
        }),
        apps: crate::app_config::McpApps::default(),
        description: Some("Fetch pages".into()),
        homepage: None,
        docs: None,
        tags: vec!["web".into()],
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn mcp_list_hides_specs_and_toggle_uses_the_service() {
    let db = Arc::new(Database::memory().unwrap());
    db.save_mcp_server(&mcp_server("fetch", "Fetch")).unwrap();
    let (_home, mut client, _) = v2_server(&db).await;
    client
        .call("events.subscribe", json!({ "events": ["mcp-toggled"] }))
        .await
        .unwrap();

    let list = client.call("mcp.list", json!({})).await.unwrap();
    let text = list.to_string();
    assert!(!text.contains("sk-mcp-secret"), "secret leaked: {text}");
    assert!(!text.contains("uvx"), "spec leaked: {text}");
    let server = &list["servers"][0];
    assert_eq!(server["id"], "fetch");
    assert_eq!(server["transport"], "stdio");
    assert_eq!(server["apps"]["claude"], false);

    let res = client
        .call(
            "mcp.toggle",
            json!({ "server": "fetch", "app": "codex", "enabled": true }),
        )
        .await
        .unwrap();
    assert_eq!(res["serverName"], "Fetch");
    assert!(db.get_all_mcp_servers().unwrap()["fetch"].apps.codex);
    let ev = expect_event(&mut client, "mcp-toggled", SECOND).await;
    assert_eq!(ev["data"]["app"], "codex");
    assert_eq!(ev["data"]["enabled"], true);

    assert_eq!(
        app_code(
            client
                .call(
                    "mcp.toggle",
                    json!({ "server": "nope", "app": "codex", "enabled": true })
                )
                .await
        ),
        "INVALID_INPUT"
    );
    assert_eq!(
        app_code(
            client
                .call("mcp.toggle", json!({ "server": "fetch", "app": "codex" }))
                .await
        ),
        "INVALID_INPUT"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn prompts_list_and_enable() {
    let db = Arc::new(Database::memory().unwrap());
    let (home, mut client, _) = v2_server(&db).await;
    let state = crate::store::AppState::new(db.clone());
    for (id, name) in [("a", "Reviewer"), ("b", "Writer")] {
        crate::services::PromptService::upsert_prompt(
            &state,
            crate::app_config::AppType::Claude,
            id,
            crate::prompt::Prompt {
                id: id.into(),
                name: name.into(),
                content: format!("# {name} prompt body"),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let list = client
        .call("prompts.list", json!({ "app": "claude" }))
        .await
        .unwrap();
    assert_eq!(list["compose"], false);
    assert_eq!(list["prompts"].as_array().unwrap().len(), 2);
    assert!(!list.to_string().contains("prompt body"), "texts stay out");

    let res = client
        .call(
            "prompts.enable",
            json!({ "app": "claude", "prompt": "writer" }),
        )
        .await
        .unwrap();
    assert_eq!(res["promptId"], "b");
    let prompts = db.get_prompts("claude").unwrap();
    assert!(prompts["b"].enabled && !prompts["a"].enabled);
    let file = std::fs::read_to_string(
        crate::prompt_files::prompt_file_path(&crate::app_config::AppType::Claude).unwrap(),
    )
    .unwrap();
    assert!(file.contains("Writer prompt body"), "{file}");
    assert!(
        crate::prompt_files::prompt_file_path(&crate::app_config::AppType::Claude)
            .unwrap()
            .starts_with(home.dir.path())
    );

    client
        .call(
            "prompts.enable",
            json!({ "app": "claude", "prompt": "b", "enabled": false }),
        )
        .await
        .unwrap();
    assert!(!db.get_prompts("claude").unwrap()["b"].enabled);
    assert_eq!(
        app_code(
            client
                .call(
                    "prompts.enable",
                    json!({ "app": "claude", "prompt": "zzz" })
                )
                .await
        ),
        "INVALID_INPUT"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn proxy_start_and_stop() {
    let db = Arc::new(Database::memory().unwrap());
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = 0;
    db.update_proxy_config(config).await.unwrap();
    let (_home, mut client, sink) = v2_server(&db).await;

    let started = client.call("proxy.start", json!({})).await.unwrap();
    assert!(started["port"].as_u64().unwrap() > 0);
    let status = client.call("proxy.status", json!({})).await.unwrap();
    assert_eq!(status["running"], true);
    let stopped = client.call("proxy.stop", json!({})).await.unwrap();
    assert_eq!(stopped["stopped"], true);
    assert_eq!(stopped["restored"], false);
    let status = client.call("proxy.status", json!({})).await.unwrap();
    assert_eq!(status["running"], false);
    assert_eq!(*sink.tray_refreshes.lock().unwrap(), 2);
    assert_eq!(
        app_code(client.call("proxy.stop", json!({ "restore": "yes" })).await),
        "INVALID_INPUT"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn budgets_and_session_cost() {
    let db = Arc::new(Database::memory().unwrap());
    seed(&db);
    let ts = chrono::Local::now().timestamp();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                input_tokens, output_tokens, cache_read_tokens, total_cost_usd,
                latency_ms, status_code, created_at, session_id)
             VALUES ('r1', 'p1', 'claude', 'm', 100, 10, 5, '0.25', 1, 200, {t0}, 'sess-1'),
                    ('r2', 'p2', 'claude', 'm', 200, 20, 0, '0.50', 1, 200, {ts}, 'sess-1'),
                    ('r3', 'p1', 'claude', 'm', 1, 1, 0, '9.00', 1, 200, {ts}, 'other');",
            t0 = ts - 30
        ))
        .unwrap();
    }
    let budget: crate::services::usage_controls::budget::Budget = serde_json::from_value(json!({
        "id": "g", "name": "Daily cap", "scope": "global", "period": "daily",
        "amountUsd": 20.0, "action": "notify"
    }))
    .unwrap();
    crate::services::usage_controls::budget::save_budgets(&db, &[budget]).unwrap();
    let (_home, mut client, _) = v2_server(&db).await;

    let budgets = client.call("budgets.list", json!({})).await.unwrap();
    let b = &budgets["budgets"][0];
    assert_eq!(b["budget"]["name"], "Daily cap");
    assert!((b["spentUsd"].as_f64().unwrap() - 9.75).abs() < 1e-9, "{b}");
    assert_eq!(b["exceeded"], false);

    let cost = client
        .call("sessions.cost", json!({ "sessionId": "sess-1" }))
        .await
        .unwrap();
    assert_eq!(cost["requests"], 2);
    assert_eq!(cost["totalCostUsd"], "0.75");
    assert_eq!(cost["inputTokens"], 300);
    assert_eq!(cost["cacheReadTokens"], 5);
    assert_eq!(cost["providers"], json!(["p1", "p2"]));
    assert_eq!(cost["firstTs"], ts - 30);
    let none = client
        .call("sessions.cost", json!({ "sessionId": "missing" }))
        .await
        .unwrap();
    assert_eq!(none["requests"], 0);
    assert_eq!(none["totalCostUsd"], "0");
    assert_eq!(
        app_code(client.call("sessions.cost", json!({})).await),
        "INVALID_INPUT"
    );
}

/// Budget events reach subscribers through the activity record.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn budget_threshold_events_are_pushed() {
    let db = Arc::new(Database::memory().unwrap());
    let (_home, mut client, _) = v2_server(&db).await;
    client
        .call(
            "events.subscribe",
            json!({ "events": ["budget-threshold"] }),
        )
        .await
        .unwrap();
    crate::services::activity::record(
        &db,
        crate::services::activity::ActivityKind::BudgetThreshold,
        Some("claude"),
        json!({ "budgetId": "g", "budgetName": "Daily cap", "threshold": 80 }),
    );
    let ev = expect_event(&mut client, "budget-threshold", SECOND).await;
    assert_eq!(ev["data"]["budgetName"], "Daily cap");
    assert_eq!(ev["data"]["app"], "claude");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn project_pins_over_the_api() {
    let db = Arc::new(Database::memory().unwrap());
    seed(&db);
    let (home, mut client, _) = v2_server(&db).await;
    let project = home.dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let dir = project.display().to_string();

    let set = client
        .call(
            "pins.set",
            json!({ "dir": dir, "app": "claude", "provider": "Second" }),
        )
        .await
        .unwrap();
    assert_eq!(set["mode"], "file");
    assert_eq!(set["app"], "claude");
    let local =
        std::fs::read_to_string(project.join(".claude").join("settings.local.json")).unwrap();
    assert!(local.contains("https://second.example"), "{local}");

    let list = client
        .call("pins.list", json!({ "dir": dir }))
        .await
        .unwrap();
    assert_eq!(list["pins"][0]["provider"], "Second");
    assert!(
        !list.to_string().contains("sk-test"),
        "no secrets in the result"
    );

    client
        .call("pins.remove", json!({ "dir": dir, "app": "claude" }))
        .await
        .unwrap();
    let list = client
        .call("pins.list", json!({ "dir": dir }))
        .await
        .unwrap();
    assert_eq!(list["pins"], json!([]));
    assert_eq!(
        app_code(
            client
                .call(
                    "pins.set",
                    json!({ "dir": dir, "app": "hermes", "provider": "x" })
                )
                .await
        ),
        "project_pin.unsupported_app"
    );
    // The global current provider never changed.
    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some("p1")
    );
}
