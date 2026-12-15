// ==================== CCS-223: serialized start/stop and startup restore ====================

use super::*;
use std::time::Duration;

fn seed_codex(db: &Database) {
    let config = r#"model_provider = "rightcode"
model = "gpt-5.4"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#;
    let provider = Provider::with_id(
        "rightcode".to_string(),
        "RightCode".to_string(),
        json!({ "auth": { "OPENAI_API_KEY": "sk-rightcode" }, "config": config }),
        None,
    );
    save_current(db, AppType::Codex, &provider);
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "sk-rightcode" }),
        Some(config),
    )
    .expect("seed codex live");
}

fn codex_live_config_text() -> String {
    std::fs::read_to_string(crate::codex_config::get_codex_config_path()).expect("read codex live")
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bind a free port")
        .local_addr()
        .expect("local addr")
        .port()
}

async fn takeover_flag(db: &Database, app: &str) -> bool {
    db.get_proxy_config_for_app(app).await.unwrap().enabled
}

/// Two takeovers that race on a stopped service must share one server: the
/// second one may not bind the port again or replace the first server.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn concurrent_takeovers_on_a_stopped_service_share_one_server() {
    let (_home, db, service) = takeover_fixture().await;
    let claude_original = seed_claude(&db);
    seed_codex(&db);
    // A fixed port: a second server could not bind it.
    let port = free_port();
    db.set_listen_port(port).await.expect("set listen port");

    for round in 0..4 {
        assert!(!service.is_running().await, "round {round} starts stopped");
        let claude = {
            let service = service.clone();
            tokio::spawn(async move { service.set_takeover_for_app("claude", true).await })
        };
        let codex = {
            let service = service.clone();
            tokio::spawn(async move { service.set_takeover_for_app("codex", true).await })
        };
        claude
            .await
            .expect("join")
            .unwrap_or_else(|e| panic!("round {round}: claude takeover: {e}"));
        codex
            .await
            .expect("join")
            .unwrap_or_else(|e| panic!("round {round}: codex takeover: {e}"));

        let status = service.get_status().await.expect("status");
        assert!(status.running);
        assert_eq!(
            status.port, port,
            "round {round}: the one server is tracked"
        );
        assert_eq!(
            read_claude_live_file()["env"]["ANTHROPIC_BASE_URL"],
            json!(format!("http://127.0.0.1:{port}"))
        );
        assert!(
            codex_live_config_text().contains(&format!("http://127.0.0.1:{port}/v1")),
            "round {round}: codex points at the same server"
        );

        // Turning both off stops the server again for the next round.
        service
            .set_takeover_for_app("claude", false)
            .await
            .expect("disable claude");
        service
            .set_takeover_for_app("codex", false)
            .await
            .expect("disable codex");
        assert_eq!(read_claude_live_file(), claude_original);
    }
    assert!(!service.is_running().await);
}

/// A takeover that started the server and then failed must not leave the
/// listener running when nothing else uses it.
#[tokio::test]
#[serial]
async fn a_failed_takeover_stops_the_server_it_started() {
    let (_home, db, service) = takeover_fixture().await;
    // The provider exists, but Claude's live settings.json does not.
    let provider = Provider::with_id(
        "claude-a".to_string(),
        "Claude A".to_string(),
        json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-claude-real" } }),
        None,
    );
    save_current(&db, AppType::Claude, &provider);

    service
        .set_takeover_for_app("claude", true)
        .await
        .expect_err("no live config to take over");
    assert!(
        !service.is_running().await,
        "the auto-started server is stopped again"
    );
    assert!(!takeover_flag(&db, "claude").await);

    // A server that was already running (the Claude Desktop route) stays up.
    service.start().await.expect("start proxy");
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect_err("still no live config");
    assert!(
        service.is_running().await,
        "a server it did not start is kept"
    );
    service.stop().await.expect("stop proxy");
}

/// A port that is still taken at launch keeps every takeover flag (the next
/// launch tries again) and tells the UI, after one retry.
#[tokio::test]
#[serial]
async fn startup_restore_keeps_flags_and_reports_when_the_port_is_taken() {
    let (_home, db, service) = takeover_fixture().await;
    let claude_original = seed_claude(&db);
    seed_codex(&db);
    let codex_original = codex_live_config_text();
    db.set_takeover_enabled("claude", true).unwrap();
    db.set_takeover_enabled("codex", true).unwrap();
    let blocker = std::net::TcpListener::bind("127.0.0.1:0").expect("hold a port");
    let port = blocker.local_addr().unwrap().port();
    db.set_listen_port(port).await.expect("set listen port");

    let failures = service
        .restore_takeover_with_retry_delay(&["claude", "codex"], Duration::from_millis(20))
        .await;

    assert!(!service.is_running().await);
    assert!(takeover_flag(&db, "claude").await, "claude flag kept");
    assert!(takeover_flag(&db, "codex").await, "codex flag kept");
    assert_eq!(read_claude_live_file(), claude_original, "live left alone");
    assert_eq!(codex_live_config_text(), codex_original, "live left alone");

    assert_eq!(
        failures
            .iter()
            .map(|f| f.app_type.as_str())
            .collect::<Vec<_>>(),
        ["claude", "codex"]
    );
    assert!(failures.iter().all(|f| f.enabled_kept));
    let events = service.emitted_events();
    assert_eq!(
        events.len(),
        1,
        "one event for the whole launch: {events:?}"
    );
    assert_eq!(events[0].0, EVENT_TAKEOVER_RESTORE_FAILED);
    let reported = events[0].1["failures"].as_array().expect("failures");
    assert_eq!(reported.len(), 2);
    for failure in reported {
        assert_eq!(failure["enabledKept"], json!(true));
        assert!(
            failure["error"]
                .as_str()
                .is_some_and(|e| e.contains("启动代理服务器失败")),
            "{failure}"
        );
    }
    drop(blocker);
}

/// The retry after the delay succeeds once the old instance lets the port go.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn startup_restore_retries_once_after_the_port_is_released() {
    let (_home, db, service) = takeover_fixture().await;
    seed_claude(&db);
    db.set_takeover_enabled("claude", true).unwrap();
    let blocker = std::net::TcpListener::bind("127.0.0.1:0").expect("hold a port");
    let port = blocker.local_addr().unwrap().port();
    db.set_listen_port(port).await.expect("set listen port");
    let release = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(blocker);
    });

    let failures = service
        .restore_takeover_with_retry_delay(&["claude"], Duration::from_millis(500))
        .await;
    release.await.expect("join");

    assert!(failures.is_empty(), "{failures:?}");
    assert!(service.emitted_events().is_empty());
    assert_eq!(service.get_status().await.unwrap().port, port);
    assert_eq!(
        read_claude_live_file()["env"]["ANTHROPIC_BASE_URL"],
        json!(format!("http://127.0.0.1:{port}"))
    );
    assert!(takeover_flag(&db, "claude").await);
    service.stop_with_restore().await.expect("stop");
}

/// An app whose own live config is missing has its flag cleared (retrying it
/// every launch cannot help); the others are restored, and the UI is told.
#[tokio::test]
#[serial]
async fn startup_restore_clears_only_the_app_whose_config_fails() {
    let (_home, db, service) = takeover_fixture().await;
    seed_codex(&db);
    let provider = Provider::with_id(
        "claude-a".to_string(),
        "Claude A".to_string(),
        json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-claude-real" } }),
        None,
    );
    save_current(&db, AppType::Claude, &provider);
    db.set_takeover_enabled("claude", true).unwrap();
    db.set_takeover_enabled("codex", true).unwrap();

    let failures = service
        .restore_takeover_with_retry_delay(&["claude", "codex"], Duration::from_millis(20))
        .await;

    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].app_type, "claude");
    assert!(!failures[0].enabled_kept);
    assert!(!takeover_flag(&db, "claude").await, "claude flag cleared");
    assert!(takeover_flag(&db, "codex").await, "codex restored");
    assert!(service.is_running().await);
    assert!(
        codex_live_config_text().contains(&running_codex_base_url(&service).await),
        "codex is taken over"
    );
    let events = service.emitted_events();
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].1["failures"],
        json!([{ "appType": "claude", "error": failures[0].error, "enabledKept": false }])
    );
    service.stop_with_restore().await.expect("stop");
}

/// CCS-223 follow-up: a profile apply decides the proxy is unused and stops it
/// later. The stop still happens when nothing uses the proxy, but a takeover
/// enabled in between keeps its server.
#[tokio::test]
#[serial]
async fn a_stop_decided_before_a_takeover_keeps_its_server() {
    let (_home, db, service) = takeover_fixture().await;
    seed_codex(&db);
    db.set_listen_port(free_port())
        .await
        .expect("set listen port");

    service.start().await.expect("start");
    assert!(service.stop_unless_taken_over().await.expect("stop"));
    assert!(!service.is_running().await, "an unused proxy is stopped");

    // The apply decided "unused" while the proxy ran without takeovers...
    service.start().await.expect("start again");
    assert!(!db.is_live_takeover_active_sync());
    // ...and Codex was taken over before the stop ran.
    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("codex takeover");

    assert!(!service.stop_unless_taken_over().await.expect("stop"));
    assert!(service.is_running().await, "the takeover keeps its server");
    assert!(takeover_flag(&db, "codex").await);
    assert!(codex_live_config_text().contains("127.0.0.1"));

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable codex");
}
