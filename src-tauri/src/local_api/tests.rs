use std::sync::{Arc, Mutex};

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
