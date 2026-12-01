//! FIX-31 / FIX-32 / QA-10: transport-level tests of `send_upstream` against
//! a raw upstream — the same timeout policy on both transports (pooled
//! reqwest and the raw header-case path), and environment proxies on the raw
//! path.

use super::send::{upstream_proxy_for, UpstreamSend};
use super::*;
use crate::database::Database;
use crate::proxy::hyper_client::OriginalHeaderCases;
use crate::proxy::test_upstream::{RawReply, RawUpstream};
use std::collections::HashMap;
use std::time::{Duration, Instant};

fn forwarder(timeouts: TimeoutPolicy) -> RequestForwarder {
    forwarder_on(Arc::new(Database::memory().expect("memory db")), timeouts)
}

fn forwarder_on(db: Arc<Database>, timeouts: TimeoutPolicy) -> RequestForwarder {
    RequestForwarder {
        router: Arc::new(ProviderRouter::new(db.clone())),
        status: Arc::new(RwLock::new(ProxyStatus::default())),
        current_providers: Arc::new(RwLock::new(HashMap::new())),
        gemini_shadow: Arc::new(GeminiShadowStore::new()),
        codex_chat_history: Arc::new(CodexChatHistoryStore::default()),
        failover_manager: Arc::new(FailoverSwitchManager::new(db)),
        app_handle: None,
        current_provider_id_at_start: String::new(),
        session_id: String::new(),
        session_client_provided: false,
        rectifier_config: RectifierConfig::default(),
        optimizer_config: OptimizerConfig::default(),
        copilot_optimizer_config: CopilotOptimizerConfig::default(),
        timeouts,
        max_attempts: 1,
    }
}

/// Which transport a request takes.
#[derive(Clone, Copy, Debug)]
enum Transport {
    Reqwest,
    Raw,
}

const TRANSPORTS: [Transport; 2] = [Transport::Reqwest, Transport::Raw];

async fn send(
    fwd: &RequestForwarder,
    url: &str,
    transport: Transport,
    streaming: bool,
) -> Result<ProxyResponse, ProxyError> {
    let authority = url
        .parse::<http::Uri>()
        .ok()
        .and_then(|u| u.authority().map(|a| a.to_string()))
        .unwrap_or_default();
    let mut headers = http::HeaderMap::new();
    headers.insert(http::header::HOST, authority.parse().unwrap());
    headers.insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/json"),
    );
    let mut extensions = Extensions::new();
    if matches!(transport, Transport::Raw) {
        extensions.insert(OriginalHeaderCases {
            cases: vec![
                ("host".into(), b"Host".to_vec()),
                ("content-type".into(), b"Content-Type".to_vec()),
            ],
        });
    }
    fwd.send_upstream(UpstreamSend {
        method: &http::Method::POST,
        url,
        headers,
        extensions: &extensions,
        body_bytes: b"{}".to_vec(),
        request_is_streaming: streaming,
        preserve_exact_header_case: matches!(transport, Transport::Raw),
    })
    .await
}

const LIMIT: Duration = Duration::from_millis(400);

// FIX-28 AC: a HalfOpen probe whose forward future is dropped (the client
// went away) must not wedge the breaker — the next request can probe.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_a_forward_mid_probe_lets_the_next_request_probe() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let stall = RawUpstream::spawn(RawReply::StallHeaders).await;
    let db = Arc::new(Database::memory().expect("memory db"));
    db.update_circuit_breaker_config(&crate::proxy::CircuitBreakerConfig {
        failure_threshold: 1,
        timeout_seconds: 0,
        ..Default::default()
    })
    .await
    .unwrap();
    let fwd = Arc::new(forwarder_on(db, TimeoutPolicy::default()));
    let router = fwd.router.clone();
    router
        .record_result("a", "claude", None, false, Some("down".into()))
        .await
        .unwrap();

    let providers = Arc::new(vec![stall.claude_provider("a"), stall.claude_provider("b")]);
    let probe = {
        let fwd = fwd.clone();
        tokio::spawn(async move {
            let mut headers = http::HeaderMap::new();
            headers.insert(
                http::header::CONTENT_TYPE,
                http::HeaderValue::from_static("application/json"),
            );
            let _ = fwd
                .forward_with_retry(
                    &AppType::Claude,
                    http::Method::POST,
                    "/v1/messages",
                    serde_json::json!({"model": "m", "messages": []}),
                    headers,
                    Extensions::new(),
                    providers,
                )
                .await;
        })
    };
    for _ in 0..200 {
        if !stall.requests().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(stall.requests().len(), 1, "the probe reached provider a");
    assert!(
        !router.allow_provider_request("a", "claude").await.allowed,
        "a's single probe slot is taken while the probe runs"
    );

    probe.abort();
    let _ = probe.await;

    let next = router.allow_provider_request("a", "claude").await;
    assert!(next.allowed, "the next request can probe");
    assert!(next.permit.is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn first_byte_timeout_applies_on_both_transports() {
    let upstream = RawUpstream::spawn(RawReply::StallHeaders).await;
    let url = format!("{}/v1/messages", upstream.base_url());
    let fwd = forwarder(TimeoutPolicy {
        first_byte: Some(LIMIT),
        idle: None,
        total: None,
    });
    for transport in TRANSPORTS {
        let started = Instant::now();
        let err = match send(&fwd, &url, transport, true).await {
            Ok(_) => panic!("{transport:?}: headers never arrive"),
            Err(e) => e,
        };
        assert!(
            matches!(err, ProxyError::Timeout(_)),
            "{transport:?}: {err:?}"
        );
        let elapsed = started.elapsed();
        assert!(
            elapsed >= LIMIT && elapsed < LIMIT * 4,
            "{transport:?}: {elapsed:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn idle_timeout_applies_on_both_transports() {
    let upstream = RawUpstream::spawn(RawReply::StallAfterFirstChunk).await;
    let url = format!("{}/v1/messages", upstream.base_url());
    // `_streaming_idle_timeout` used to be dropped by the forwarder.
    let fwd = forwarder(TimeoutPolicy {
        first_byte: Some(Duration::from_secs(5)),
        idle: Some(LIMIT),
        total: None,
    });
    for transport in TRANSPORTS {
        let response = send(&fwd, &url, transport, true)
            .await
            .unwrap_or_else(|e| panic!("{transport:?}: {e}"));
        let mut stream = Box::pin(response.bytes_stream());
        let first = stream.next().await.expect("first chunk").expect("ok");
        assert_eq!(&first[..], b"first", "{transport:?}");
        let started = Instant::now();
        let err = stream
            .next()
            .await
            .expect("an error, not the end")
            .expect_err("idle timeout");
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut, "{transport:?}");
        let elapsed = started.elapsed();
        assert!(
            elapsed >= LIMIT && elapsed < LIMIT * 4,
            "{transport:?}: {elapsed:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn total_timeout_covers_headers_and_body_on_both_transports() {
    // Headers at once, then one byte every 200 ms for 2 s.
    let upstream = RawUpstream::spawn(RawReply::SlowBody(200)).await;
    let url = format!("{}/v1/messages", upstream.base_url());
    let total = Duration::from_millis(700);
    let fwd = forwarder(TimeoutPolicy {
        first_byte: None,
        idle: None,
        total: Some(total),
    });
    for transport in TRANSPORTS {
        let started = Instant::now();
        let err = match send(&fwd, &url, transport, false).await {
            Ok(_) => panic!("{transport:?}: the body takes 2 s"),
            Err(e) => e,
        };
        assert!(
            matches!(err, ProxyError::Timeout(_)),
            "{transport:?}: {err:?}"
        );
        let elapsed = started.elapsed();
        assert!(
            elapsed >= total && elapsed < total * 2,
            "{transport:?}: {elapsed:?}"
        );
    }

    // Within the limit, the body is delivered (buffered) on both transports.
    let fast = RawUpstream::spawn(RawReply::SlowBody(1)).await;
    let url = format!("{}/v1/messages", fast.base_url());
    for transport in TRANSPORTS {
        let response = send(&fwd, &url, transport, false).await.unwrap();
        assert_eq!(response.bytes().await.unwrap().len(), 10, "{transport:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connection_errors_are_retryable_forward_failures() {
    // Nothing listens on this port.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let url = format!("http://127.0.0.1:{port}/v1/messages");
    let fwd = forwarder(TimeoutPolicy::default());
    for transport in TRANSPORTS {
        let err = match send(&fwd, &url, transport, false).await {
            Ok(_) => panic!("{transport:?}: nothing listens"),
            Err(e) => e,
        };
        assert!(
            matches!(err, ProxyError::ForwardFailed(_)),
            "{transport:?}: {err:?}"
        );
    }
    let err = match send(&fwd, "not a url", Transport::Raw, false).await {
        Ok(_) => panic!("invalid URL"),
        Err(e) => e,
    };
    assert!(matches!(err, ProxyError::ForwardFailed(_)), "{err:?}");
}

/// A minimal HTTP CONNECT proxy: records each CONNECT target and tunnels
/// every connection to `upstream`, whatever the target.
async fn spawn_connect_proxy(
    upstream: std::net::SocketAddr,
) -> (std::net::SocketAddr, Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let targets: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let seen = targets.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut client, _)) = listener.accept().await else {
                return;
            };
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut byte = [0u8; 1];
                    if client.read_exact(&mut byte).await.is_err() {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let target = head
                    .strip_prefix("CONNECT ")
                    .and_then(|rest| rest.split_whitespace().next())
                    .unwrap_or("")
                    .to_string();
                seen.lock().unwrap().push(target);
                let Ok(mut server) = tokio::net::TcpStream::connect(upstream).await else {
                    return;
                };
                if client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await
                    .is_err()
                {
                    return;
                }
                let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
            });
        }
    });
    (addr, targets)
}

fn set_test_proxy_env(vars: Option<&[(&str, String)]>) {
    crate::proxy::http_client::TEST_PROXY_ENV.with(|env| {
        *env.borrow_mut() = vars.map(|vars| {
            vars.iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect()
        });
    });
}

// FIX-32: the raw (header-case-preserving) path ignored HTTPS_PROXY /
// HTTP_PROXY / NO_PROXY and connected directly. This test was run first
// against the unfixed transport and failed with a DNS error for
// `upstream.invalid` (the request bypassed the proxy); it passes once the raw
// path resolves the environment's proxy like reqwest does.
//
// The proxy variables are injected for this (single) test thread instead of
// the process environment, which other tests share.
#[tokio::test(flavor = "current_thread")]
async fn raw_path_uses_the_environment_proxy() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let upstream = RawUpstream::spawn(RawReply::Json).await;
    let (proxy_addr, targets) = spawn_connect_proxy(upstream.addr).await;
    let url = "http://upstream.invalid:8080/v1/messages";

    set_test_proxy_env(Some(&[("http_proxy", format!("http://{proxy_addr}"))]));
    assert_eq!(
        upstream_proxy_for(url),
        Some(format!("http://{proxy_addr}"))
    );
    let response = send(
        &forwarder(TimeoutPolicy::default()),
        url,
        Transport::Raw,
        false,
    )
    .await;

    // NO_PROXY exempts the host again.
    set_test_proxy_env(Some(&[
        ("http_proxy", format!("http://{proxy_addr}")),
        ("NO_PROXY", "example.com,.invalid".to_string()),
    ]));
    assert_eq!(upstream_proxy_for(url), None);
    set_test_proxy_env(None);

    let response = response.expect("request through the CONNECT proxy");
    assert_eq!(response.status(), http::StatusCode::OK);
    assert_eq!(
        targets.lock().unwrap().as_slice(),
        ["upstream.invalid:8080".to_string()]
    );
    let requests = upstream.requests();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]
            .head
            .contains("\r\nHost: upstream.invalid:8080\r\n"),
        "{}",
        requests[0].head
    );
}
