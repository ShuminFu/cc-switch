//! Proxy start / stop, HTTP guard and lifecycle concurrency.

use super::*;

/// QA-04 / SEC-03：通过真实 HTTP 请求验证代理守卫
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn proxy_guard_rejects_browser_style_requests_over_http() {
    let db = std::sync::Arc::new(crate::database::Database::memory().expect("memory db"));
    let mut config = db.get_proxy_config().await.expect("proxy config");
    config.listen_port = 0;
    db.update_proxy_config(config).await.expect("update config");
    let service = super::ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let base = format!("http://127.0.0.1:{}", info.port);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // CLI 风格请求正常通过守卫
    let ok = client.get(format!("{base}/health")).send().await.unwrap();
    assert!(ok.status().is_success(), "health: {}", ok.status());

    // DNS rebinding：外部 Host
    let rebinding = client
        .get(format!("{base}/health"))
        .header("Host", "evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(rebinding.status().as_u16(), 403);

    // 跨站网页
    let cross = client
        .post(format!("{base}/v1/messages"))
        .header("Origin", "https://evil.example")
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(cross.status().as_u16(), 403);

    // CSRF 简单请求
    let simple = client
        .post(format!("{base}/v1/messages"))
        .header("Content-Type", "text/plain")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(simple.status().as_u16(), 415);

    service.stop().await.expect("stop");
}

/// FEAT-03 over real HTTP: every route except `/health` needs the access
/// token, presented the way each client sends its API key.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn proxy_requires_access_token_over_http() {
    let db = std::sync::Arc::new(crate::database::Database::memory().expect("memory db"));
    let mut config = db.get_proxy_config().await.expect("proxy config");
    config.listen_port = 0;
    db.update_proxy_config(config).await.expect("update config");
    let token = crate::proxy::access_token::get_or_create_install_token(&db).expect("token");
    let client_token = crate::proxy::access_token::create_client_token(&db, "Laptop")
        .expect("client token")
        .token;
    let service = super::ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let base = format!("http://127.0.0.1:{}", info.port);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = |path: &str| {
        client
            .post(format!("{base}{path}"))
            .header("Content-Type", "application/json")
            .body("{}")
    };

    // Liveness stays open.
    let health = client.get(format!("{base}/health")).send().await.unwrap();
    assert!(health.status().is_success());

    // No token, the old fixed placeholder, or a random key: 401.
    for req in [
        post("/v1/messages"),
        post("/v1/messages").header("x-api-key", "PROXY_MANAGED"),
        post("/v1/responses").header("Authorization", "Bearer sk-not-ours"),
        client.get(format!("{base}/status")),
    ] {
        let resp = req.send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 401);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["error"]["type"], "authentication_error");
    }

    // With the token (any client location) the guard lets the request through;
    // whatever happens next (no provider configured) is not a 401.
    for req in [
        post("/v1/messages").header("x-api-key", &token),
        post("/v1/messages").header("Authorization", format!("Bearer {token}")),
        post("/v1/responses")
            .header("Authorization", "Bearer chatgpt-oauth")
            .header("x-cc-switch-token", &token),
        post(&format!(
            "/v1beta/models/gemini-pro:generateContent?key={token}"
        )),
        post("/v1/messages").header("x-cc-switch-token", &client_token),
        client
            .get(format!("{base}/status"))
            .header("x-cc-switch-token", &token),
    ] {
        let status = req.send().await.unwrap().status().as_u16();
        assert_ne!(status, 401);
        assert_ne!(status, 403);
    }

    // A revoked client token stops working immediately.
    let id = crate::proxy::access_token::list_client_tokens(&db).unwrap()[0]
        .id
        .clone();
    crate::proxy::access_token::revoke_client_token(&db, &id).unwrap();
    let revoked = post("/v1/messages")
        .header("x-cc-switch-token", &client_token)
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status().as_u16(), 401);

    service.stop().await.expect("stop");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_starts_create_a_single_server() {
    let db = std::sync::Arc::new(crate::database::Database::memory().expect("memory db"));
    let mut config = db.get_proxy_config().await.expect("proxy config");
    config.listen_port = 0;
    db.update_proxy_config(config).await.expect("update config");
    let service = super::ProxyService::new(db.clone());

    let mut handles = Vec::new();
    for _ in 0..10 {
        let svc = service.clone();
        handles.push(tokio::spawn(async move { svc.start().await }));
    }
    let mut ports = std::collections::HashSet::new();
    for h in handles {
        let info = h.await.expect("join").expect("start");
        ports.insert(info.port);
    }
    assert_eq!(
        ports.len(),
        1,
        "all starts must report the same server: {ports:?}"
    );
    assert!(service.is_running().await);
    service.stop().await.expect("stop");
    assert!(!service.is_running().await);
}

#[tokio::test]
#[serial]
async fn start_with_takeover_ephemeral_port_writes_actual_live_url() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());

    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": "provider-key",
                "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
            }
        }),
        None,
    );
    db.save_provider("claude", &provider)
        .expect("save provider");
    db.set_current_provider("claude", "p1")
        .expect("set db current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
        .expect("set local current provider");
    service
        .write_claude_live(&json!({
            "env": {
                "ANTHROPIC_API_KEY": "live-key",
                "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
            }
        }))
        .expect("seed claude live config");

    let info = service
        .start_with_takeover()
        .await
        .expect("start proxy with takeover");
    assert_ne!(info.port, 0, "OS should assign a concrete port");

    let stored_config = db.get_proxy_config().await.expect("read proxy config");
    assert_eq!(
        stored_config.listen_port, info.port,
        "resolved dynamic port should be persisted for DB-only proxy URL paths"
    );

    let live = service.read_claude_live().expect("read taken-over live");
    let base_url = live
        .get("env")
        .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
        .and_then(|value| value.as_str())
        .expect("taken-over base url");
    assert_eq!(base_url, format!("http://127.0.0.1:{}", info.port));
    assert!(
        !base_url.contains(":0"),
        "takeover must never write an unresolved :0 port"
    );

    service
        .stop_with_restore()
        .await
        .expect("stop proxy and restore live config");
}

/// FIX-05: `block_on_runtime` works from every kind of calling thread the
/// sync entry points are reached from.
#[test]
fn block_on_runtime_without_a_runtime() {
    assert_eq!(crate::services::proxy::block_on_runtime(async { 1 + 1 }), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn block_on_runtime_inside_a_current_thread_runtime() {
    let value = crate::services::proxy::block_on_runtime(async {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        7
    });
    assert_eq!(value, 7);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn block_on_runtime_on_a_worker_and_a_blocking_thread() {
    let on_worker = crate::services::proxy::block_on_runtime(async {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        3
    });
    assert_eq!(on_worker, 3);
    let on_blocking = tokio::task::spawn_blocking(|| {
        crate::services::proxy::block_on_runtime(async {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            4
        })
    })
    .await
    .expect("join");
    assert_eq!(on_blocking, 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn disable_takeover_for_app_sync_runs_from_a_blocking_thread() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let original = json!({"env": {"GEMINI_API_KEY": "real-key"}});
    db.save_live_backup("gemini", &original.to_string())
        .await
        .expect("seed backup");
    service
        .write_gemini_live(&json!({"env": {"GEMINI_API_KEY": LEGACY_TOKEN}}))
        .expect("seed taken-over live");
    let mut config = db.get_proxy_config_for_app("gemini").await.expect("config");
    config.enabled = true;
    db.update_proxy_config_for_app(config)
        .await
        .expect("enable");

    let worker = service.clone();
    tokio::task::spawn_blocking(move || worker.disable_takeover_for_app_sync(&AppType::Gemini))
        .await
        .expect("join")
        .expect("disable takeover");

    assert_eq!(service.read_gemini_live().expect("live"), original);
    assert!(db
        .get_live_backup("gemini")
        .await
        .expect("backup")
        .is_none());
    assert!(
        !db.get_proxy_config_for_app("gemini")
            .await
            .expect("config")
            .enabled
    );
}

// ─── QA-10: lifecycle.rs error paths ─────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lifecycle_error_paths_when_stopped_or_port_taken() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let db = Arc::new(Database::memory().expect("init db"));
    let mut config = db.get_proxy_config().await.unwrap();
    config.listen_port = taken.local_addr().unwrap().port();
    db.update_proxy_config(config).await.unwrap();
    let service = ProxyService::new(db.clone());

    // Stopping a stopped proxy is an error; breaker queries are harmless.
    assert!(service.stop().await.is_err());
    assert!(service
        .reset_provider_circuit_breaker("p", "claude")
        .await
        .is_ok());
    assert!(service
        .get_circuit_breaker_stats("p", "claude")
        .await
        .is_none());

    // A port in use: start fails and nothing is left running.
    assert!(service.start().await.is_err());
    assert!(!service.is_running().await);
    assert!(!service.get_status().await.unwrap().running);
}
