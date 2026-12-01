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
    let config = db.get_proxy_config().unwrap();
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
    let mut config = db.get_proxy_config().unwrap();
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
    let mut config = db.get_proxy_config().unwrap();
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

/// Regression (found by the interleaving test): a proxy-mode switch that
/// lands just before takeover used to only commit the current provider (no
/// backup yet, live not taken over, so hot_switch wrote nothing). Takeover
/// then backed up the old live file and releasing it restored provider A
/// while B was current. hot_switch now writes the live config of an app the
/// proxy does not own yet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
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
    let mut app_config = db.get_proxy_config_for_app("claude").unwrap();
    app_config.enabled = true;
    app_config.auto_failover_enabled = true;
    app_config.circuit_failure_threshold = 2;
    app_config.circuit_min_requests = 2;
    app_config.circuit_timeout_seconds = 600;
    db.update_proxy_config_for_app(app_config).unwrap();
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

// ─── FIX-29: stream failures reach the breaker ───────────────

fn streaming_body() -> String {
    serde_json::json!({
        "model": "claude-test",
        "max_tokens": 16,
        "stream": true,
        "messages": [{"role": "user", "content": "hi"}]
    })
    .to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn provider_that_drops_every_stream_halfway_opens_its_breaker() {
    use super::circuit_breaker::CircuitState;
    use super::test_upstream::{RawReply, RawUpstream};

    let _home = TestHome::new();
    let a = RawUpstream::spawn(RawReply::HalfStream).await;
    let b = MockUpstream::spawn("b").await;
    let db = db_with_claude_providers(&[a.claude_provider("a"), b.claude_provider("b")]).await;
    let mut app_config = db.get_proxy_config_for_app("claude").unwrap();
    app_config.enabled = true;
    app_config.auto_failover_enabled = true;
    app_config.circuit_failure_threshold = 2;
    app_config.circuit_min_requests = 100;
    app_config.circuit_timeout_seconds = 600;
    db.update_proxy_config_for_app(app_config).unwrap();
    db.add_to_failover_queue("claude", "a").unwrap();
    db.add_to_failover_queue("claude", "b").unwrap();
    let token = token(&db);

    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let client = client();

    for _ in 0..2 {
        let resp = client
            .post(format!("http://127.0.0.1:{}/v1/messages", info.port))
            .header("content-type", "application/json")
            .header("x-api-key", &token)
            .body(streaming_body())
            .send()
            .await
            .unwrap();
        // Headers (and the first event) arrived: the client sees a 200 whose
        // body is then cut off.
        assert_eq!(resp.status().as_u16(), 200);
        let _ = resp.bytes().await;
    }

    // The verdicts are recorded when the streams end.
    let mut state = None;
    for _ in 0..100 {
        state = service
            .get_circuit_breaker_stats("a", "claude")
            .await
            .map(|s| s.state);
        if state == Some(CircuitState::Open) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(state, Some(CircuitState::Open), "two truncated streams");

    let a_hits = a.requests().len();
    let resp = post_messages(&client, info.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from b");
    assert_eq!(a.requests().len(), a_hits, "open circuit skips provider a");
    let b_stats = service
        .get_circuit_breaker_stats("b", "claude")
        .await
        .expect("b was routed");
    assert_eq!(b_stats.state, CircuitState::Closed);

    service.stop().await.expect("stop");
    assert!(service
        .get_circuit_breaker_stats("a", "claude")
        .await
        .is_none());
}

// ─── FIX-32 ───────────────────────────────────────────────────

/// Read one HTTP/1.1 response (Content-Length or chunked) from `stream`.
async fn read_response(stream: &mut tokio::net::TcpStream, buf: &mut Vec<u8>) -> (u16, String) {
    use tokio::io::AsyncReadExt;
    async fn fill(stream: &mut tokio::net::TcpStream, buf: &mut Vec<u8>) {
        let mut chunk = [0u8; 4096];
        let n = stream.read(&mut chunk).await.unwrap();
        assert!(n > 0, "connection closed early");
        buf.extend_from_slice(&chunk[..n]);
    }
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        fill(stream, buf).await;
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
    let status = head[9..12].parse().unwrap();
    let body_end = if let Some(len) = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .map(|v| v.trim().parse::<usize>().unwrap())
    {
        while buf.len() < head_end + len {
            fill(stream, buf).await;
        }
        head_end + len
    } else {
        loop {
            if let Some(pos) = buf[head_end..].windows(5).position(|w| w == b"0\r\n\r\n") {
                break head_end + pos + 5;
            }
            fill(stream, buf).await;
        }
    };
    let body = String::from_utf8_lossy(&buf[head_end..body_end]).into_owned();
    buf.drain(..body_end);
    (status, body)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn requests_on_one_keep_alive_connection_keep_their_own_header_case() {
    use super::test_upstream::{RawReply, RawUpstream};
    use tokio::io::AsyncWriteExt;

    let _home = TestHome::new();
    let upstream = RawUpstream::spawn(RawReply::Json).await;
    let db = db_with_claude_providers(&[upstream.claude_provider("r")]).await;
    let token = token(&db);
    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");

    let body =
        r#"{"model":"claude-test","max_tokens":16,"messages":[{"role":"user","content":"hi"}]}"#;
    let mut conn = tokio::net::TcpStream::connect(("127.0.0.1", info.port))
        .await
        .unwrap();
    let mut buf = Vec::new();
    for version_header in ["Anthropic-Version", "anthropic-version"] {
        let request = format!(
            "POST /v1/messages HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\n\
             X-Api-Key: {token}\r\n{version_header}: 2023-06-01\r\nX-Case-Probe: {version_header}\r\n\
             Content-Length: {}\r\n\r\n{body}",
            info.port,
            body.len()
        );
        conn.write_all(request.as_bytes()).await.unwrap();
        let (status, text) = read_response(&mut conn, &mut buf).await;
        assert_eq!(status, 200, "{text}");
        assert!(text.contains("hello from raw"), "{text}");
    }

    let requests = upstream.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[0]
            .head
            .contains("\r\nAnthropic-Version: 2023-06-01\r\n"),
        "{}",
        requests[0].head
    );
    assert!(
        requests[1]
            .head
            .contains("\r\nanthropic-version: 2023-06-01\r\n"),
        "{}",
        requests[1].head
    );

    service.stop().await.expect("stop");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn malformed_client_json_is_a_bad_request() {
    let _home = TestHome::new();
    let upstream = MockUpstream::spawn("a").await;
    let db = db_with_claude_providers(&[upstream.claude_provider("a")]).await;
    let token = token(&db);
    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");

    for path in ["/v1/messages", "/v1/chat/completions", "/v1/responses"] {
        let resp = client()
            .post(format!("http://127.0.0.1:{}{path}", info.port))
            .header("content-type", "application/json")
            .header("x-api-key", &token)
            .body("{not json")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 400, "{path}");
    }
    assert_eq!(upstream.hit_count(), 0);
    service.stop().await.expect("stop");
}

// ─── PERF-04: database accesses per proxied request ──────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn steady_state_proxying_costs_at_most_one_db_read_per_request() {
    let _home = TestHome::new();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let upstream = MockUpstream::spawn("a").await;
    // On-disk WAL database: usage rows go through the background writer,
    // as in the app.
    let dir = tempfile::tempdir().unwrap();
    let db = std::sync::Arc::new(
        crate::database::Database::init_at(&dir.path().join("cc-switch.db")).unwrap(),
    );
    let mut config = db.get_proxy_config().unwrap();
    config.listen_port = 0;
    db.update_proxy_config(config).unwrap();
    db.save_provider("claude", &upstream.claude_provider("a"))
        .unwrap();
    db.set_current_provider("claude", "a").unwrap();
    // As in the app, the device-local current provider matches (otherwise
    // every request would trigger the "switch to the provider used" path).
    crate::settings::set_current_provider(&crate::app_config::AppType::Claude, Some("a")).unwrap();
    let token = token(&db);
    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let client = client();

    // Warm-up: snapshot, token cache, breaker and connection pools.
    for _ in 0..3 {
        let resp = post_messages(&client, info.port, &token).await.unwrap();
        assert_eq!(response_text(resp).await, "hello from a");
    }
    settle_db_accesses(&db).await;
    db.flush_usage_logs();

    const N: u64 = 20;
    let before = db.access_count();
    let started = std::time::Instant::now();
    for _ in 0..N {
        let resp = post_messages(&client, info.port, &token).await.unwrap();
        assert_eq!(response_text(resp).await, "hello from a");
    }
    // Let the spawned usage-log and health tasks finish.
    settle_db_accesses(&db).await;
    let accesses = db.access_count() - before;
    // Health rows are flushed at most once per second (PERF-07).
    let health_flushes = started.elapsed().as_secs() + 1;
    println!("{accesses} DB accesses for {N} proxied requests (≤ {health_flushes} health flushes)");
    assert!(
        accesses <= N + health_flushes,
        "{accesses} DB accesses for {N} requests"
    );

    service.stop().await.expect("stop");
}

// ─── FEAT-11: spend limits ───────────────────────────────────

/// Price `claude-test` (the mock upstream's model, 3 input + 5 output tokens)
/// at $1 per token, so every request costs $8, and give provider `limited`
/// a daily limit of $5.
fn price_and_limit(db: &crate::database::Database, limited: &mut crate::provider::Provider) {
    db.conn
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million,
                output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million)
             VALUES ('claude-test', 'claude-test', '1000000', '1000000', '0', '0')",
            [],
        )
        .unwrap();
    limited.meta = Some(crate::provider::ProviderMeta {
        limit_daily_usd: Some("5".to_string()),
        ..Default::default()
    });
    db.save_provider("claude", limited).unwrap();
}

/// Wait (bounded, QA-12) until the provider's logged spend reaches its limit.
async fn wait_for_limit(db: &crate::database::Database, provider: &crate::provider::Provider) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if db
            .provider_limit_reached(provider, "claude")
            .unwrap()
            .is_some()
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("spend of {} never reached its limit", provider.id);
}

/// FEAT-11 AC: with failover on, the request after the limit goes to the
/// next provider.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn request_after_spend_limit_fails_over() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let b = MockUpstream::spawn("b").await;
    let mut provider_a = a.claude_provider("a");
    let db = db_with_claude_providers(&[provider_a.clone(), b.claude_provider("b")]).await;
    price_and_limit(&db, &mut provider_a);
    let mut app_config = db.get_proxy_config_for_app("claude").unwrap();
    app_config.enabled = true;
    app_config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(app_config).unwrap();
    db.add_to_failover_queue("claude", "a").unwrap();
    db.add_to_failover_queue("claude", "b").unwrap();
    let token = token(&db);
    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let client = client();

    let resp = post_messages(&client, info.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from a");
    wait_for_limit(&db, &provider_a).await;

    let resp = post_messages(&client, info.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from b");
    assert_eq!(a.hit_count(), 1, "the provider over its limit is skipped");

    service.stop().await.expect("stop");
}

/// FEAT-11 AC: a single provider over its limit gets a 429 with a clear
/// message, without reaching the upstream.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn request_after_spend_limit_is_refused_with_429() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let mut provider_a = a.claude_provider("a");
    let db = db_with_claude_providers(&[provider_a.clone()]).await;
    price_and_limit(&db, &mut provider_a);
    let mut app_config = db.get_proxy_config_for_app("claude").unwrap();
    app_config.enabled = true;
    db.update_proxy_config_for_app(app_config).unwrap();
    crate::settings::set_current_provider(&crate::app_config::AppType::Claude, Some("a")).unwrap();
    let token = token(&db);
    let service = ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let client = client();

    let resp = post_messages(&client, info.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from a");
    wait_for_limit(&db, &provider_a).await;

    let resp = post_messages(&client, info.port, &token).await.unwrap();
    assert_eq!(resp.status().as_u16(), 429);
    let body = resp.text().await.unwrap();
    let expected = crate::tr!(
        "proxyError.dailyLimitReached",
        provider = provider_a.name,
        spent = "8.00",
        limit = "5.00"
    );
    assert!(body.contains(&expected), "{body}");
    assert_eq!(
        a.hit_count(),
        1,
        "the refused request never reached upstream"
    );

    service.stop().await.expect("stop");
}

// ─── SEC-09: LAN HTTPS listener ──────────────────────────────

/// SEC-09: with LAN clients and TLS on, the proxy serves HTTPS with the
/// stored self-signed certificate; a client trusting only that certificate
/// (pinning it) gets through, and the shown fingerprint is the served one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn lan_tls_listener_serves_https_with_the_pinned_certificate() {
    let _home = TestHome::new();
    let upstream = MockUpstream::spawn("a").await;
    let db = db_with_claude_providers(&[upstream.claude_provider("a")]).await;
    crate::settings::set_current_provider(&crate::app_config::AppType::Claude, Some("a")).unwrap();
    crate::proxy::access_token::set_lan_clients_enabled(&db, true).unwrap();
    crate::proxy::lan_tls::set_enabled(&db, true).unwrap();
    let token = token(&db);
    let service = ProxyService::new(db.clone());
    service.start().await.expect("start");

    let info = crate::proxy::lan_tls::info(&db, 0).unwrap();
    assert!(info.running && info.port != 0, "{info:?}");
    let cert_pem = std::fs::read(info.cert_path.as_deref().unwrap()).unwrap();
    let client = reqwest::Client::builder()
        .no_proxy()
        .tls_built_in_root_certs(false)
        .add_root_certificate(reqwest::Certificate::from_pem(&cert_pem).unwrap())
        .build()
        .unwrap();
    let resp = client
        .post(format!("https://127.0.0.1:{}/v1/messages", info.port))
        .header("content-type", "application/json")
        .header("x-api-key", &token)
        .header("anthropic-version", "2023-06-01")
        .body(r#"{"model":"claude-test","max_tokens":16,"messages":[{"role":"user","content":"hi"}]}"#)
        .send()
        .await
        .expect("HTTPS request");
    assert_eq!(response_text(resp).await, "hello from a");

    // The fingerprint shown in the UI is the SHA-256 of the served certificate.
    let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(
        rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates({
            use rustls::pki_types::pem::PemObject;
            let mut roots = rustls::RootCertStore::empty();
            roots
                .add(rustls::pki_types::CertificateDer::from_pem_slice(&cert_pem).unwrap())
                .unwrap();
            roots
        })
        .with_no_client_auth(),
    ));
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", info.port))
        .await
        .unwrap();
    let tls = connector
        .connect(
            rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap(),
            tcp,
        )
        .await
        .expect("TLS handshake");
    let served = tls.get_ref().1.peer_certificates().unwrap()[0].clone();
    use sha2::Digest;
    let fingerprint = sha2::Sha256::digest(served.as_ref())
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    assert_eq!(Some(fingerprint), info.cert_sha256);

    service.stop().await.expect("stop");
    assert!(!crate::proxy::lan_tls::info(&db, 0).unwrap().running);
}

/// Wait until background DB work (usage logs, health flushes) goes quiet:
/// the access counter is unchanged for 300 ms, bounded by 5 s (QA-12).
async fn settle_db_accesses(db: &crate::database::Database) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut last = db.access_count();
    let mut quiet = 0;
    while quiet < 6 && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let now = db.access_count();
        if now == last {
            quiet += 1;
        } else {
            quiet = 0;
            last = now;
        }
    }
}
