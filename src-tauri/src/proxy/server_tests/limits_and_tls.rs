//! FEAT-11 spend limits and the SEC-09 LAN HTTPS listener against a mock
//! upstream (split out of `server_tests.rs` to keep files under 800 lines).

use super::*;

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

/// SEC-09: at most `MAX_TLS_HANDSHAKES` TLS handshakes run at once on the
/// LAN listener. Connections that never finish their handshake hold their
/// slot only until they go away; one over the cap is closed at once instead
/// of tying up a task for the whole handshake timeout.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn lan_tls_listener_caps_concurrent_handshakes() {
    use crate::proxy::request_guard::MAX_TLS_HANDSHAKES;
    use tokio::io::AsyncReadExt;

    let _home = TestHome::new();
    let upstream = MockUpstream::spawn("a").await;
    let db = db_with_claude_providers(&[upstream.claude_provider("a")]).await;
    crate::proxy::access_token::set_lan_clients_enabled(&db, true).unwrap();
    crate::proxy::lan_tls::set_enabled(&db, true).unwrap();
    let service = ProxyService::new(db.clone());
    service.start().await.expect("start");
    let info = crate::proxy::lan_tls::info(&db, 0).unwrap();
    assert!(info.running && info.port != 0, "{info:?}");

    // Connections that never send a ClientHello: each holds a slot.
    let mut stalled = Vec::new();
    for _ in 0..MAX_TLS_HANDSHAKES {
        stalled.push(
            tokio::net::TcpStream::connect(("127.0.0.1", info.port))
                .await
                .unwrap(),
        );
    }
    // One more is accepted after them (in order) and closed at once.
    let mut extra = tokio::net::TcpStream::connect(("127.0.0.1", info.port))
        .await
        .unwrap();
    let mut buf = [0u8; 1];
    let read = tokio::time::timeout(std::time::Duration::from_secs(5), extra.read(&mut buf))
        .await
        .expect("an over-the-cap connection is closed, not left waiting");
    assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");

    // A stalled client going away frees its slot for a real handshake.
    drop(stalled.pop());
    let cert_pem = std::fs::read(info.cert_path.as_deref().unwrap()).unwrap();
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
    let mut handshake = None;
    for _ in 0..250 {
        let tcp = tokio::net::TcpStream::connect(("127.0.0.1", info.port))
            .await
            .unwrap();
        let name = rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
        match connector.connect(name, tcp).await {
            Ok(tls) => {
                handshake = Some(tls);
                break;
            }
            // The freed slot is not back yet: the server closed this one.
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
        }
    }
    assert!(handshake.is_some(), "a freed slot serves a real handshake");

    drop(stalled);
    service.stop().await.expect("stop");
}
