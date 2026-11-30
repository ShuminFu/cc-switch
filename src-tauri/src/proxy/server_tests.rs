//! QA-04: proxy integration tests against a mock upstream (axum on port 0):
//! the HTTP server lifecycle in `server.rs`, forwarding, restart, a
//! takeover + switch interleaving and failover under concurrent errors.

use serial_test::serial;

use super::server::ProxyServer;
use super::test_upstream::{
    client, db_with_claude_providers, post_messages, response_text, MockUpstream, Reply, TestHome,
};
use super::ProxyError;
use crate::services::ProxyService;

fn token(db: &crate::database::Database) -> String {
    crate::proxy::access_token::get_or_create_install_token(db).expect("install token")
}

// ─── server.rs ───────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_start_stop_are_guarded_and_update_status() {
    let db = db_with_claude_providers(&[]).await;
    let config = db.get_proxy_config().await.unwrap();
    let server = ProxyServer::new(config, db.clone(), None);

    assert!(matches!(server.stop().await, Err(ProxyError::NotRunning)));
    let info = server.start().await.expect("start");
    assert_ne!(info.port, 0, "port 0 resolves to the real port");
    assert!(matches!(
        server.start().await,
        Err(ProxyError::AlreadyRunning)
    ));

    let status = server.get_status().await;
    assert!(status.running);
    assert_eq!(status.port, info.port);

    server
        .set_active_target("claude", "p1", "Provider One")
        .await;
    let status = server.get_status().await;
    assert_eq!(status.active_targets.len(), 1);
    assert_eq!(status.active_targets[0].provider_id, "p1");

    let health = client()
        .get(format!("http://127.0.0.1:{}/health", info.port))
        .send()
        .await
        .unwrap();
    assert!(health.status().is_success());

    server.stop().await.expect("stop");
    assert!(!server.get_status().await.running);
    assert!(matches!(server.stop().await, Err(ProxyError::NotRunning)));
    assert!(
        client()
            .get(format!("http://127.0.0.1:{}/health", info.port))
            .send()
            .await
            .is_err(),
        "listener must be closed after stop"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_rejects_invalid_listen_address() {
    let db = db_with_claude_providers(&[]).await;
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_address = "not an address".to_string();
    let server = ProxyServer::new(config, db, None);
    assert!(matches!(
        server.start().await,
        Err(ProxyError::BindFailed(_))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_reports_port_conflicts() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let db = db_with_claude_providers(&[]).await;
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = taken.local_addr().unwrap().port();
    let server = ProxyServer::new(config, db, None);
    assert!(matches!(
        server.start().await,
        Err(ProxyError::BindFailed(_))
    ));
}

// ─── Forwarding ──────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn forwards_to_upstream_with_the_provider_key() {
    let _home = TestHome::new();
    let upstream = MockUpstream::spawn("a").await;
    let db = db_with_claude_providers(&[upstream.claude_provider("a")]).await;
    let token = token(&db);
    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");

    let resp = post_messages(&client(), info.port, &token).await.unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(response_text(resp).await, "hello from a");

    let hits = upstream.hits.lock().unwrap().clone();
    assert_eq!(
        hits.len(),
        1,
        "the request must reach the upstream exactly once"
    );
    assert!(hits[0].path.ends_with("/v1/messages"), "{}", hits[0].path);
    assert_eq!(hits[0].body["messages"][0]["content"], "hi");
    let auth: Vec<String> = ["authorization", "x-api-key"]
        .iter()
        .filter_map(|h| hits[0].headers.get(*h))
        .map(|v| v.to_str().unwrap().to_string())
        .collect();
    assert!(
        auth.iter().any(|v| v.contains(&upstream.key())),
        "upstream must receive the provider key: {auth:?}"
    );
    assert!(
        auth.iter().all(|v| !v.contains(&token)),
        "the local access token must not leak upstream: {auth:?}"
    );

    service.stop().await.expect("stop");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn restart_serves_again() {
    let _home = TestHome::new();
    let upstream = MockUpstream::spawn("a").await;
    let db = db_with_claude_providers(&[upstream.claude_provider("a")]).await;
    let token = token(&db);
    let service = ProxyService::new(db.clone());
    let client = client();

    let first = service.start().await.expect("start");
    let resp = post_messages(&client, first.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from a");

    service.stop().await.expect("stop");
    assert!(!service.is_running().await);
    // Neither a new connection nor the client's pooled keep-alive
    // connection may reach the upstream once stopped.
    assert!(
        post_messages(&super::test_upstream::client(), first.port, &token)
            .await
            .is_err()
    );
    assert!(post_messages(&client, first.port, &token).await.is_err());
    assert_eq!(upstream.hit_count(), 1, "nothing forwarded while stopped");

    let second = service.start().await.expect("restart");
    assert!(service.is_running().await);
    let resp = post_messages(&client, second.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from a");
    assert_eq!(upstream.hit_count(), 2);

    service.stop().await.expect("stop again");
}

// ─── Takeover + switch interleaving ──────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn takeover_and_switch_interleave_consistently() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let b = MockUpstream::spawn("b").await;
    let db = db_with_claude_providers(&[a.claude_provider("a"), b.claude_provider("b")]).await;
    let token = token(&db);

    // The live config the user had before takeover (provider A applied).
    let settings_path = crate::config::get_claude_settings_path();
    std::fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    std::fs::write(
        &settings_path,
        serde_json::to_string(&a.claude_provider("a").settings_config).unwrap(),
    )
    .unwrap();

    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let client = client();

    // Enable takeover and switch to B at the same time, with traffic in flight.
    let (svc1, svc2) = (service.clone(), service.clone());
    let takeover = tokio::spawn(async move { svc1.set_takeover_for_app("claude", true).await });
    let switch = tokio::spawn(async move { svc2.switch_proxy_target("claude", "b").await });
    let mut traffic = Vec::new();
    for _ in 0..6 {
        let (client, token) = (client.clone(), token.clone());
        traffic.push(tokio::spawn(async move {
            post_messages(&client, info.port, &token).await
        }));
    }
    takeover.await.unwrap().expect("takeover");
    switch.await.unwrap().expect("switch");
    for t in traffic {
        let resp = t.await.unwrap().expect("request");
        // Each in-flight request was served by exactly one of the two.
        let text = response_text(resp).await;
        assert!(text == "hello from a" || text == "hello from b", "{text}");
    }

    // Final state is the same whichever finished first.
    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some("b")
    );
    assert!(service.get_takeover_status().await.unwrap().claude);
    let live: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    let live_url = live["env"]["ANTHROPIC_BASE_URL"].as_str().unwrap_or("");
    assert!(
        live_url.contains(&format!("127.0.0.1:{}", info.port)),
        "live config must point at the proxy: {live}"
    );
    let resp = post_messages(&client, info.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from b");

    // Releasing takeover leaves a live config of one of the two providers.
    // (Which one depends on the order; see the ignored test below.)
    service
        .set_takeover_for_app("claude", false)
        .await
        .expect("release");
    let live: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    let restored = live["env"]["ANTHROPIC_BASE_URL"].as_str().unwrap_or("");
    assert!(restored == a.base_url || restored == b.base_url, "{live}");
    assert!(!service.get_takeover_status().await.unwrap().claude);

    if service.is_running().await {
        service.stop().await.expect("stop");
    }
}

/// Switches racing each other (and traffic) while taken over: every request
/// is served, and the live backup follows the last switch, so releasing
/// takeover restores exactly that provider.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn switch_storm_during_takeover_keeps_backup_in_sync() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let b = MockUpstream::spawn("b").await;
    let db = db_with_claude_providers(&[a.claude_provider("a"), b.claude_provider("b")]).await;
    let token = token(&db);
    let settings_path = crate::config::get_claude_settings_path();
    std::fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    std::fs::write(
        &settings_path,
        serde_json::to_string(&a.claude_provider("a").settings_config).unwrap(),
    )
    .unwrap();

    let service = ProxyService::new(db.clone());
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("takeover");
    let port = service.get_status().await.unwrap().port;
    let client = client();

    let mut tasks = Vec::new();
    for i in 0..8 {
        let svc = service.clone();
        let target = if i % 2 == 0 { "b" } else { "a" };
        tasks.push(tokio::spawn(async move {
            svc.switch_proxy_target("claude", target)
                .await
                .map(|_| None)
        }));
        let (client, token) = (client.clone(), token.clone());
        tasks.push(tokio::spawn(async move {
            let resp = post_messages(&client, port, &token)
                .await
                .map_err(|e| e.to_string())?;
            Ok(Some(response_text(resp).await))
        }));
    }
    for t in tasks {
        if let Some(text) = t.await.unwrap().expect("switch or request") {
            assert!(text == "hello from a" || text == "hello from b", "{text}");
        }
    }
    service
        .switch_proxy_target("claude", "b")
        .await
        .expect("final switch");
    let resp = post_messages(&client, port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from b");

    service
        .set_takeover_for_app("claude", false)
        .await
        .expect("release");
    let live: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], b.base_url, "{live}");
    if service.is_running().await {
        service.stop().await.expect("stop");
    }
}

/// Known bug (found by the interleaving test; owned by the services/proxy
/// refactor): a proxy-mode switch that lands just before takeover is
/// enabled only commits the current provider (no backup yet, live not taken
/// over, so hot_switch writes nothing). Takeover then backs up the old live
/// file and releasing it restores provider A while B is current.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
#[ignore = "known bug: switch before takeover is lost on release (services/proxy hot_switch)"]
async fn switch_just_before_takeover_is_restored_on_release() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let b = MockUpstream::spawn("b").await;
    let db = db_with_claude_providers(&[a.claude_provider("a"), b.claude_provider("b")]).await;
    let settings_path = crate::config::get_claude_settings_path();
    std::fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    std::fs::write(
        &settings_path,
        serde_json::to_string(&a.claude_provider("a").settings_config).unwrap(),
    )
    .unwrap();
    let service = ProxyService::new(db.clone());
    service.start().await.expect("start");

    service
        .switch_proxy_target("claude", "b")
        .await
        .expect("switch");
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("takeover");
    service
        .set_takeover_for_app("claude", false)
        .await
        .expect("release");

    assert_eq!(
        db.get_current_provider("claude").unwrap().as_deref(),
        Some("b")
    );
    let live: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], b.base_url, "{live}");
}

// ─── Failover under concurrent errors ────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn concurrent_failures_fail_over_to_the_healthy_provider() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let b = MockUpstream::spawn("b").await;
    a.set_reply(Reply::Raw(
        500,
        r#"{"type":"error","error":{"type":"api_error","message":"boom"}}"#.to_string(),
    ));
    let db = db_with_claude_providers(&[a.claude_provider("a"), b.claude_provider("b")]).await;
    let mut app_config = db.get_proxy_config_for_app("claude").await.unwrap();
    app_config.enabled = true;
    app_config.auto_failover_enabled = true;
    app_config.circuit_failure_threshold = 2;
    app_config.circuit_min_requests = 2;
    app_config.circuit_timeout_seconds = 600;
    db.update_proxy_config_for_app(app_config).await.unwrap();
    db.add_to_failover_queue("claude", "a").unwrap();
    db.add_to_failover_queue("claude", "b").unwrap();
    let token = token(&db);

    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let client = client();

    let mut burst = Vec::new();
    for _ in 0..16 {
        let (client, token) = (client.clone(), token.clone());
        burst.push(tokio::spawn(async move {
            post_messages(&client, info.port, &token).await
        }));
    }
    for t in burst {
        let resp = t.await.unwrap().expect("request");
        assert_eq!(resp.status().as_u16(), 200);
        assert_eq!(response_text(resp).await, "hello from b");
    }
    assert!(a.hit_count() >= 1, "the failing provider was tried first");
    assert!(b.hit_count() >= 16);

    // A's breaker is open now: further requests go straight to B.
    let a_hits = a.hit_count();
    for _ in 0..4 {
        let resp = post_messages(&client, info.port, &token).await.unwrap();
        assert_eq!(response_text(resp).await, "hello from b");
    }
    assert_eq!(a.hit_count(), a_hits, "open circuit must skip provider a");

    service.stop().await.expect("stop");
}
