//! End-to-end proxy tests (INFRA-08).
//!
//! Start the real proxy server on an ephemeral port in front of an in-process
//! mock upstream, send requests through it with a plain HTTP client, and
//! assert on what the client receives and what the upstream saw.

use super::server::ProxyServer;
use super::types::ProxyConfig;
use crate::database::Database;
use crate::provider::Provider;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Upstream {
    seen_headers: Arc<Mutex<Vec<HeaderMap>>>,
    status: Arc<Mutex<u16>>,
}

async fn upstream_messages(
    State(up): State<Upstream>,
    headers: HeaderMap,
    Json(_body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    up.seen_headers.lock().unwrap().push(headers);
    let status = *up.status.lock().unwrap();
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    if status != StatusCode::OK {
        return (
            status,
            Json(json!({"type":"error","error":{"type":"rate_limit_error","message":"slow down"}})),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "id": "msg_e2e",
            "type": "message",
            "role": "assistant",
            "model": "claude-sonnet-4-5",
            "content": [{"type": "text", "text": "hello from upstream"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 3, "output_tokens": 4}
        })),
    )
}

async fn start_upstream(up: Upstream) -> u16 {
    let app = Router::new()
        .route("/v1/messages", post(upstream_messages))
        .with_state(up);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    port
}

async fn start_proxy(upstream_port: u16) -> (ProxyServer, u16) {
    let db = Arc::new(Database::memory().unwrap());
    let provider = Provider::with_id(
        "mock".to_string(),
        "Mock Anthropic".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{upstream_port}"),
                "ANTHROPIC_AUTH_TOKEN": "sk-upstream-secret"
            }
        }),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", "mock").unwrap();

    let config = ProxyConfig {
        listen_port: 0,
        ..ProxyConfig::default()
    };
    let server = ProxyServer::new(config, db, None);
    let info = server.start().await.expect("proxy starts");
    (server, info.port)
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn request_body() -> Value {
    json!({
        "model": "claude-sonnet-4-5",
        "max_tokens": 16,
        "messages": [{"role": "user", "content": "hi"}]
    })
}

#[tokio::test]
async fn forwards_messages_and_replaces_client_credentials() {
    let up = Upstream::default();
    *up.status.lock().unwrap() = 200;
    let upstream_port = start_upstream(up.clone()).await;
    let (server, port) = start_proxy(upstream_port).await;

    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("x-api-key", "PROXY_MANAGED")
        .header("anthropic-version", "2023-06-01")
        .header("x-forwarded-for", "10.9.8.7")
        .header("cookie", "session=secret")
        .json(&request_body())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "hello from upstream");

    {
        let seen = up.seen_headers.lock().unwrap();
        let h = seen.last().expect("upstream was called");
        // client placeholder credential replaced by the provider's key
        let auth = h
            .get("authorization")
            .or_else(|| h.get("x-api-key"))
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert!(auth.contains("sk-upstream-secret"), "auth header: {auth}");
        // PRX-05: client identity / cookies never reach the upstream
        assert!(h.get("x-forwarded-for").is_none());
        assert!(h.get("cookie").is_none());
    }
    server.stop().await.unwrap();
}

#[tokio::test]
async fn rejects_cross_site_browser_requests() {
    let up = Upstream::default();
    *up.status.lock().unwrap() = 200;
    let upstream_port = start_upstream(up.clone()).await;
    let (server, port) = start_proxy(upstream_port).await;

    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("origin", "https://evil.example")
        .json(&request_body())
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        403,
        "SEC-02: cross-site requests are blocked"
    );
    assert!(
        up.seen_headers.lock().unwrap().is_empty(),
        "upstream must not be called"
    );
    server.stop().await.unwrap();
}

#[tokio::test]
async fn malformed_json_is_a_client_error() {
    let up = Upstream::default();
    let upstream_port = start_upstream(up.clone()).await;
    let (server, port) = start_proxy(upstream_port).await;

    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("content-type", "application/json")
        .body("{not json")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 400, "PRX-09: malformed body is 400, not 500");
    server.stop().await.unwrap();
}

#[tokio::test]
async fn upstream_rate_limit_is_passed_through_without_tripping_breaker() {
    let up = Upstream::default();
    *up.status.lock().unwrap() = 429;
    let upstream_port = start_upstream(up.clone()).await;
    let (server, port) = start_proxy(upstream_port).await;

    for _ in 0..6 {
        let resp = client()
            .post(format!("http://127.0.0.1:{port}/v1/messages"))
            .json(&request_body())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 429);
    }
    // PRX-04: after the burst the upstream recovers and is still used
    *up.status.lock().unwrap() = 200;
    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .json(&request_body())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    server.stop().await.unwrap();
}

#[tokio::test]
async fn stop_closes_idle_keep_alive_connections() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let up = Upstream::default();
    *up.status.lock().unwrap() = 200;
    let upstream_port = start_upstream(up.clone()).await;
    let (server, port) = start_proxy(upstream_port).await;

    // A keep-alive connection that has finished one request and stays idle.
    let mut conn = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    conn.write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    let mut buf = [0u8; 1024];
    let n = conn.read(&mut buf).await.unwrap();
    assert!(n > 0);

    // PRX-17: stop() must not leave the keep-alive connection serving.
    let started = std::time::Instant::now();
    server.stop().await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(5));

    let read = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            match conn.read(&mut buf).await {
                Ok(0) | Err(_) => return true,
                Ok(_) => continue,
            }
        }
    })
    .await;
    assert_eq!(read, Ok(true), "connection should be closed after stop");
}

/// Failover on an upstream 5xx (INFRA-08): with auto-failover on and two
/// queued providers, a 500 from P1 is retried on P2 and the client sees 200.
#[tokio::test]
async fn failover_moves_to_next_provider_on_upstream_5xx() {
    let failing = Upstream::default();
    *failing.status.lock().unwrap() = 500;
    let healthy = Upstream::default();
    *healthy.status.lock().unwrap() = 200;
    let failing_port = start_upstream(failing.clone()).await;
    let healthy_port = start_upstream(healthy.clone()).await;

    let db = Arc::new(Database::memory().unwrap());
    for (id, port) in [("p1", failing_port), ("p2", healthy_port)] {
        let provider = Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{port}"),
                    "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}")
                }
            }),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db.add_to_failover_queue("claude", id).unwrap();
    }
    db.set_current_provider("claude", "p1").unwrap();
    let mut app_config = db.get_proxy_config_for_app("claude").unwrap();
    app_config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(app_config).unwrap();

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..ProxyConfig::default()
        },
        db,
        None,
    );
    let port = server.start().await.expect("proxy starts").port;

    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .json(&request_body())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "hello from upstream");
    assert_eq!(
        failing.seen_headers.lock().unwrap().len(),
        1,
        "P1 tried once"
    );
    assert_eq!(
        healthy.seen_headers.lock().unwrap().len(),
        1,
        "P2 served it"
    );
    server.stop().await.unwrap();
}

/// Usage logging (INFRA-08): a successful non-streaming request writes one
/// `proxy_request_logs` row with the upstream's token counts.
#[tokio::test]
async fn successful_request_writes_usage_row() {
    let up = Upstream::default();
    *up.status.lock().unwrap() = 200;
    let upstream_port = start_upstream(up.clone()).await;

    let db = Arc::new(Database::memory().unwrap());
    let provider = Provider::with_id(
        "mock".to_string(),
        "Mock Anthropic".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{upstream_port}"),
                "ANTHROPIC_AUTH_TOKEN": "sk-upstream-secret"
            }
        }),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", "mock").unwrap();
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            enable_logging: true,
            ..ProxyConfig::default()
        },
        db.clone(),
        None,
    );
    let port = server.start().await.expect("proxy starts").port;

    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .json(&request_body())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Usage is logged asynchronously; poll briefly.
    let mut row: Option<(i64, i64, i64)> = None;
    for _ in 0..50 {
        {
            let conn = db.conn.lock().unwrap();
            row = conn
                .query_row(
                    "SELECT input_tokens, output_tokens, status_code FROM proxy_request_logs
                     WHERE provider_id = 'mock' LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .ok();
        }
        if row.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    }
    assert_eq!(row, Some((3, 4, 200)));
    server.stop().await.unwrap();
}

/// Start an upstream with a single custom `/v1/messages` handler.
async fn start_custom_upstream<H, T>(handler: H) -> u16
where
    H: axum::handler::Handler<T, ()> + Clone + Send + Sync + 'static,
    T: 'static,
{
    let app = Router::new().route("/v1/messages", post(handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    port
}

#[tokio::test]
async fn streams_sse_responses_through_unchanged() {
    let upstream_port = start_custom_upstream(|| async {
        let body = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_s\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-sonnet-4-5\",\"content\":[],\"usage\":{\"input_tokens\":3,\"output_tokens\":0}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"streamed\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
        (
            [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
            body,
        )
    })
    .await;
    let (server, port) = start_proxy(upstream_port).await;

    let mut body = request_body();
    body["stream"] = json!(true);
    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream")));
    let text = resp.text().await.unwrap();
    assert!(text.contains("\"text\":\"streamed\""), "body: {text}");
    assert!(text.contains("message_stop"));
    server.stop().await.unwrap();
}

#[tokio::test]
async fn rate_limit_headers_reach_the_client() {
    let upstream_port = start_custom_upstream(|| async {
        (
            StatusCode::TOO_MANY_REQUESTS,
            [("retry-after", "7"), ("x-request-id", "req_e2e")],
            Json(json!({"type":"error","error":{"type":"rate_limit_error","message":"slow down"}})),
        )
    })
    .await;
    let (server, port) = start_proxy(upstream_port).await;

    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .json(&request_body())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 429);
    // PRX-04: allowlisted upstream headers are forwarded to the client
    assert_eq!(
        resp.headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("7")
    );
    server.stop().await.unwrap();
}

#[tokio::test]
async fn health_endpoint_reports_ok() {
    let upstream_port = start_upstream(Upstream::default()).await;
    let (server, port) = start_proxy(upstream_port).await;
    let resp = client()
        .get(format!("http://127.0.0.1:{port}/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    server.stop().await.unwrap();
}

#[tokio::test]
async fn unknown_routes_return_not_found() {
    let upstream_port = start_upstream(Upstream::default()).await;
    let (server, port) = start_proxy(upstream_port).await;
    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/definitely-not-a-route"))
        .json(&request_body())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 404);
    server.stop().await.unwrap();
}

async fn start_proxy_with(app: &str, provider: Provider) -> (ProxyServer, u16) {
    let db = Arc::new(Database::memory().unwrap());
    let id = provider.id.clone();
    db.save_provider(app, &provider).unwrap();
    db.set_current_provider(app, &id).unwrap();
    let config = ProxyConfig {
        listen_port: 0,
        ..ProxyConfig::default()
    };
    let server = ProxyServer::new(config, db, None);
    let info = server.start().await.expect("proxy starts");
    (server, info.port)
}

#[tokio::test]
async fn codex_responses_requests_reach_the_responses_upstream() {
    let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let seen_up = seen.clone();
    let app = Router::new().route(
        "/v1/responses",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let seen = seen_up.clone();
            async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                seen.lock().unwrap().push((auth, body));
                Json(json!({
                    "id": "resp_e2e",
                    "object": "response",
                    "model": "gpt-5",
                    "status": "completed",
                    "output": [{
                        "type": "message", "id": "msg_1", "role": "assistant",
                        "content": [{"type": "output_text", "text": "hi from responses"}]
                    }],
                    "usage": {"input_tokens": 5, "output_tokens": 3, "total_tokens": 8}
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let provider = Provider::with_id(
        "codex-mock".to_string(),
        "Codex Mock".to_string(),
        json!({
            "auth": {"OPENAI_API_KEY": "sk-codex-upstream"},
            "config": format!(
                "model_provider = \"mock\"\nmodel = \"gpt-5\"\n\n[model_providers.mock]\nname = \"mock\"\nbase_url = \"http://127.0.0.1:{upstream_port}/v1\"\nwire_api = \"responses\"\n"
            )
        }),
        None,
    );
    let (server, port) = start_proxy_with("codex", provider).await;

    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/responses"))
        .header("authorization", "Bearer client-placeholder")
        .json(&json!({"model": "gpt-5", "input": "hi"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["id"], "resp_e2e");

    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "upstream called once");
        assert_eq!(
            seen[0].0, "Bearer sk-codex-upstream",
            "provider key replaces the client's"
        );
    }
    server.stop().await.unwrap();
}

#[tokio::test]
async fn gemini_generate_content_is_forwarded_with_the_provider_key() {
    let seen = Arc::new(Mutex::new(Vec::<(String, Option<String>)>::new()));
    let seen_up = seen.clone();
    let app = Router::new().fallback(move |uri: axum::http::Uri, headers: HeaderMap| {
        let seen = seen_up.clone();
        async move {
            let key = headers
                .get("x-goog-api-key")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            seen.lock().unwrap().push((uri.to_string(), key));
            Json(json!({
                "candidates": [{
                    "content": {"role": "model", "parts": [{"text": "hi from gemini"}]},
                    "finishReason": "STOP"
                }],
                "usageMetadata": {"promptTokenCount": 2, "candidatesTokenCount": 3, "totalTokenCount": 5},
                "modelVersion": "gemini-2.5-pro"
            }))
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let provider = Provider::with_id(
        "gemini-mock".to_string(),
        "Gemini Mock".to_string(),
        json!({
            "env": {
                "GEMINI_API_KEY": "gm-upstream-key",
                "GOOGLE_GEMINI_BASE_URL": format!("http://127.0.0.1:{upstream_port}")
            }
        }),
        None,
    );
    let (server, port) = start_proxy_with("gemini", provider).await;

    let resp = client()
        .post(format!(
            "http://127.0.0.1:{port}/v1beta/models/gemini-2.5-pro:generateContent"
        ))
        .header("x-goog-api-key", "client-placeholder")
        .json(&json!({"contents": [{"role": "user", "parts": [{"text": "hi"}]}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(
        body["candidates"][0]["content"]["parts"][0]["text"],
        "hi from gemini"
    );

    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].0.contains("generateContent"), "path: {}", seen[0].0);
        let key_in_query = seen[0].0.contains("key=gm-upstream-key");
        assert!(
            seen[0].1.as_deref() == Some("gm-upstream-key") || key_in_query,
            "upstream key missing: {:?}",
            seen[0]
        );
    }
    server.stop().await.unwrap();
}

/// FEAT-08: with the round-robin strategy two healthy providers share the load,
/// and a conversation (client session id) stays on the provider it started on.
#[tokio::test]
async fn round_robin_spreads_requests_and_keeps_sessions_sticky() {
    let a = Upstream::default();
    *a.status.lock().unwrap() = 200;
    let b = Upstream::default();
    *b.status.lock().unwrap() = 200;
    let a_port = start_upstream(a.clone()).await;
    let b_port = start_upstream(b.clone()).await;

    let db = Arc::new(Database::memory().unwrap());
    for (id, port) in [("pa", a_port), ("pb", b_port)] {
        let provider = Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{port}"),
                    "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}")
                }
            }),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db.add_to_failover_queue("claude", id).unwrap();
    }
    db.set_current_provider("claude", "pa").unwrap();
    let mut app_config = db.get_proxy_config_for_app("claude").unwrap();
    app_config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(app_config).unwrap();
    db.set_setting(
        &super::provider_router::routing_strategy_setting_key("claude"),
        "round_robin",
    )
    .unwrap();

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..ProxyConfig::default()
        },
        db,
        None,
    );
    let port = server.start().await.expect("proxy starts").port;

    for _ in 0..4 {
        let resp = client()
            .post(format!("http://127.0.0.1:{port}/v1/messages"))
            .json(&request_body())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
    }
    let (hits_a, hits_b) = (
        a.seen_headers.lock().unwrap().len(),
        b.seen_headers.lock().unwrap().len(),
    );
    assert_eq!((hits_a, hits_b), (2, 2), "round robin alternates");

    // 同一会话（metadata.user_id 携带 session）固定在一个供应商上
    let mut sticky = request_body();
    sticky["metadata"] =
        json!({"user_id": "user_x_account__session_11111111-2222-3333-4444-555555555555"});
    for _ in 0..3 {
        let resp = client()
            .post(format!("http://127.0.0.1:{port}/v1/messages"))
            .json(&sticky)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
    }
    let after_a = a.seen_headers.lock().unwrap().len() - hits_a;
    let after_b = b.seen_headers.lock().unwrap().len() - hits_b;
    assert!(
        (after_a, after_b) == (3, 0) || (after_a, after_b) == (0, 3),
        "session stays on one provider: a={after_a} b={after_b}"
    );
    server.stop().await.unwrap();
}

/// INFRA-08: Claude client → OpenAI Chat upstream, with a tool call in both
/// directions. The Anthropic `tools` must reach the upstream as OpenAI
/// functions, and the upstream `tool_calls` must come back as a `tool_use`
/// block with `stop_reason: tool_use`.
#[tokio::test]
async fn claude_to_openai_chat_round_trips_tool_calls() {
    let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let seen_up = seen.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let seen = seen_up.clone();
            async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                seen.lock().unwrap().push((auth, body));
                Json(json!({
                    "id": "chatcmpl-e2e",
                    "object": "chat.completion",
                    "model": "gpt-4o",
                    "choices": [{
                        "index": 0,
                        "message": {
                            "role": "assistant",
                            "content": null,
                            "tool_calls": [{
                                "id": "call_1",
                                "type": "function",
                                "function": {
                                    "name": "get_weather",
                                    "arguments": "{\"city\":\"Tokyo\"}"
                                }
                            }]
                        },
                        "finish_reason": "tool_calls"
                    }],
                    "usage": {"prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18}
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let provider = Provider::with_id(
        "chat-mock".to_string(),
        "OpenAI Chat Mock".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{upstream_port}"),
                "ANTHROPIC_AUTH_TOKEN": "sk-chat-upstream"
            },
            "api_format": "openai_chat"
        }),
        None,
    );
    let (server, port) = start_proxy_with("claude", provider).await;

    let resp = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("x-api-key", "client-placeholder")
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "claude-sonnet-4-5",
            "max_tokens": 64,
            "tools": [{
                "name": "get_weather",
                "description": "Weather by city",
                "input_schema": {
                    "type": "object",
                    "properties": {"city": {"type": "string"}},
                    "required": ["city"]
                }
            }],
            "messages": [{"role": "user", "content": "weather in Tokyo?"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["stop_reason"], "tool_use", "body: {body}");
    let tool_use = body["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["type"] == "tool_use")
        .unwrap_or_else(|| panic!("no tool_use block: {body}"));
    assert_eq!(tool_use["name"], "get_weather");
    assert_eq!(tool_use["input"], json!({"city": "Tokyo"}));

    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "upstream called once");
        assert_eq!(seen[0].0, "Bearer sk-chat-upstream");
        let upstream_body = &seen[0].1;
        assert_eq!(upstream_body["tools"][0]["type"], "function");
        assert_eq!(upstream_body["tools"][0]["function"]["name"], "get_weather");
        assert!(
            upstream_body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["role"] == "user"),
            "user message forwarded: {upstream_body}"
        );
    }
    server.stop().await.unwrap();
}

/// INFRA-08: circuit breaker lifecycle through the real server. A failing P1
/// trips its breaker (threshold 1) and is skipped while open; once its
/// timeout passes the breaker goes half-open, lets a probe through, and a
/// recovered P1 serves traffic again.
#[tokio::test]
async fn breaker_opens_skips_and_recovers_through_half_open() {
    let primary = Upstream::default();
    *primary.status.lock().unwrap() = 500;
    let backup = Upstream::default();
    *backup.status.lock().unwrap() = 200;
    let primary_port = start_upstream(primary.clone()).await;
    let backup_port = start_upstream(backup.clone()).await;

    let db = Arc::new(Database::memory().unwrap());
    for (id, port) in [("p1", primary_port), ("p2", backup_port)] {
        let provider = Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{port}"),
                    "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}")
                }
            }),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db.add_to_failover_queue("claude", id).unwrap();
    }
    db.set_current_provider("claude", "p1").unwrap();
    let mut app_config = db.get_proxy_config_for_app("claude").unwrap();
    app_config.auto_failover_enabled = true;
    app_config.circuit_failure_threshold = 1;
    app_config.circuit_success_threshold = 1;
    app_config.circuit_timeout_seconds = 1;
    db.update_proxy_config_for_app(app_config).unwrap();

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..ProxyConfig::default()
        },
        db,
        None,
    );
    let port = server.start().await.expect("proxy starts").port;
    let send = || async {
        client()
            .post(format!("http://127.0.0.1:{port}/v1/messages"))
            .json(&request_body())
            .send()
            .await
            .unwrap()
            .status()
    };
    let hits = |up: &Upstream| up.seen_headers.lock().unwrap().len();

    // 1) P1 fails → breaker opens, P2 serves
    assert_eq!(send().await, 200);
    assert_eq!((hits(&primary), hits(&backup)), (1, 1));

    // 2) breaker open → P1 is skipped
    assert_eq!(send().await, 200);
    assert_eq!(
        (hits(&primary), hits(&backup)),
        (1, 2),
        "open breaker skips P1"
    );

    // 3) P1 recovers; after the timeout the half-open probe goes to P1
    *primary.status.lock().unwrap() = 200;
    tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
    assert_eq!(send().await, 200);
    assert_eq!(
        (hits(&primary), hits(&backup)),
        (2, 2),
        "half-open probe reaches P1"
    );

    // 4) probe succeeded (success threshold 1) → breaker closed, P1 keeps serving
    assert_eq!(send().await, 200);
    assert_eq!((hits(&primary), hits(&backup)), (3, 2));

    server.stop().await.unwrap();
}

// ============================================================================
// FEAT-09: per-provider passthrough for OpenCode / OpenClaw / Hermes
// ============================================================================

/// What an additive-app upstream saw: (path+query, headers, body).
type SeenRequests = Arc<Mutex<Vec<(String, HeaderMap, Value)>>>;

/// Start an upstream that records every request (any method, any path) and
/// answers with `respond(path)`.
async fn start_recording_upstream(
    respond: fn(&str) -> axum::response::Response,
) -> (u16, SeenRequests) {
    use axum::response::IntoResponse;
    let seen: SeenRequests = Arc::default();
    let seen_up = seen.clone();
    let app = Router::new().fallback(move |req: axum::extract::Request| {
        let seen = seen_up.clone();
        async move {
            let path = req
                .uri()
                .path_and_query()
                .map(|pq| pq.as_str().to_string())
                .unwrap_or_default();
            let headers = req.headers().clone();
            let bytes = axum::body::to_bytes(req.into_body(), usize::MAX)
                .await
                .unwrap_or_default();
            let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            seen.lock().unwrap().push((path.clone(), headers, body));
            respond(&path).into_response()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (port, seen)
}

async fn start_additive_proxy(app: &str, provider: Provider) -> (ProxyServer, u16, Arc<Database>) {
    let db = Arc::new(Database::memory().unwrap());
    db.save_provider(app, &provider).unwrap();
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            enable_logging: true,
            ..ProxyConfig::default()
        },
        db.clone(),
        None,
    );
    let port = server.start().await.expect("proxy starts").port;
    (server, port, db)
}

/// Poll `proxy_request_logs` for the token-bearing row the batch writer records
/// asynchronously (body-less calls such as GET /models log a zero-token row).
async fn wait_usage_row(db: &Database, provider_id: &str) -> Option<(String, i64, i64)> {
    for _ in 0..75 {
        let row = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT app_type, input_tokens, output_tokens FROM proxy_request_logs
                 WHERE provider_id = ?1 AND output_tokens > 0 LIMIT 1",
                [provider_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok()
        };
        if row.is_some() {
            return row;
        }
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    }
    None
}

fn openai_chat_reply(_path: &str) -> axum::response::Response {
    use axum::response::IntoResponse;
    Json(json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "model": "deepseek-chat",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "hi"}, "finish_reason": "stop"}],
        "usage": {
            "prompt_tokens": 50,
            "completion_tokens": 7,
            "prompt_tokens_details": {"cached_tokens": 20}
        }
    }))
    .into_response()
}

/// OpenCode `@ai-sdk/openai-compatible` provider: the request reaches the real
/// base URL + rest with `Authorization: Bearer <real key>`, the body is
/// unchanged, and usage is recorded under app_type `opencode` with fresh input.
#[tokio::test]
async fn opencode_provider_route_forwards_to_the_real_upstream() {
    let (upstream_port, seen) = start_recording_upstream(openai_chat_reply).await;
    let provider = Provider::with_id(
        "deepseek".to_string(),
        "DeepSeek".to_string(),
        json!({
            "npm": "@ai-sdk/openai-compatible",
            "options": {
                "baseURL": format!("http://127.0.0.1:{upstream_port}/v1"),
                "apiKey": "sk-opencode-real"
            }
        }),
        None,
    );
    let (server, port, db) = start_additive_proxy("opencode", provider).await;

    let request = json!({
        "model": "deepseek-chat",
        "messages": [{"role": "user", "content": "hi"}],
        "temperature": 0.5
    });
    let resp = client()
        .post(format!(
            "http://127.0.0.1:{port}/opencode/p/deepseek/chat/completions?trace=1"
        ))
        .header("authorization", "Bearer PROXY_MANAGED")
        .header("cookie", "secret=1")
        .json(&request)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["choices"][0]["message"]["content"], "hi");

    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        let (path, headers, body) = &seen[0];
        assert_eq!(path, "/v1/chat/completions?trace=1");
        assert_eq!(
            headers.get("authorization").and_then(|v| v.to_str().ok()),
            Some("Bearer sk-opencode-real")
        );
        assert!(headers.get("cookie").is_none(), "private headers stripped");
        assert_eq!(body, &request, "request body forwarded unchanged");
    }

    // 50 prompt tokens incl. 20 cached → 30 fresh input tokens
    let row = wait_usage_row(&db, "deepseek").await;
    assert_eq!(row, Some(("opencode".to_string(), 30, 7)));
    server.stop().await.unwrap();
}

fn anthropic_sse_reply(_path: &str) -> axum::response::Response {
    use axum::response::IntoResponse;
    let body = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_h\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-sonnet-4-5\",\"content\":[],\"usage\":{\"input_tokens\":3,\"output_tokens\":0}}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hermes streamed\"}}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );
    (
        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
        body,
    )
        .into_response()
}

/// Hermes `anthropic_messages` provider: x-api-key carries the real key, the
/// client's anthropic-version / anthropic-beta pass through untouched (no
/// Claude Code beta injected), SSE streams back, and usage is recorded.
#[tokio::test]
async fn hermes_anthropic_provider_streams_with_x_api_key() {
    let (upstream_port, seen) = start_recording_upstream(anthropic_sse_reply).await;
    let provider = Provider::with_id(
        "relay one".to_string(),
        "relay one".to_string(),
        json!({
            "name": "relay one",
            "base_url": format!("http://127.0.0.1:{upstream_port}"),
            "api_key": "hermes-real-key",
            "api_mode": "anthropic_messages"
        }),
        None,
    );
    let (server, port, db) = start_additive_proxy("hermes", provider).await;

    let mut body = request_body();
    body["stream"] = json!(true);
    let resp = client()
        .post(format!(
            "http://127.0.0.1:{port}/hermes/p/relay%20one/v1/messages"
        ))
        .header("x-api-key", "PROXY_MANAGED")
        .header("anthropic-version", "2023-06-01")
        .header("anthropic-beta", "interleaved-thinking-2025-05-14")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream")));
    let text = resp.text().await.unwrap();
    assert!(text.contains("hermes streamed"), "body: {text}");
    assert!(text.contains("message_stop"));

    {
        let seen = seen.lock().unwrap();
        let (path, headers, _) = seen.last().expect("upstream was called");
        assert_eq!(path, "/v1/messages");
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
        assert_eq!(header("x-api-key"), Some("hermes-real-key"));
        assert!(headers.get("authorization").is_none());
        assert_eq!(header("anthropic-version"), Some("2023-06-01"));
        assert_eq!(
            header("anthropic-beta"),
            Some("interleaved-thinking-2025-05-14")
        );
    }

    let row = wait_usage_row(&db, "relay one").await;
    assert_eq!(row, Some(("hermes".to_string(), 3, 2)));
    server.stop().await.unwrap();
}

fn responses_or_models_reply(path: &str) -> axum::response::Response {
    use axum::response::IntoResponse;
    if path.starts_with("/v1/models") {
        return Json(json!({"object": "list", "data": [{"id": "m1"}]})).into_response();
    }
    Json(json!({
        "id": "resp_claw",
        "object": "response",
        "model": "gpt-5",
        "status": "completed",
        "output": [],
        "usage": {"input_tokens": 9, "output_tokens": 4, "total_tokens": 13}
    }))
    .into_response()
}

/// OpenClaw `openai-responses` provider and a GET without a body: both reach the
/// provider's upstream with its Bearer key.
#[tokio::test]
async fn openclaw_provider_route_forwards_any_method() {
    let (upstream_port, seen) = start_recording_upstream(responses_or_models_reply).await;
    let provider = Provider::with_id(
        "claw".to_string(),
        "Claw".to_string(),
        json!({
            "baseUrl": format!("http://127.0.0.1:{upstream_port}/v1"),
            "apiKey": "sk-claw-real",
            "api": "openai-responses",
            "models": [{"id": "m1"}]
        }),
        None,
    );
    let (server, port, db) = start_additive_proxy("openclaw", provider).await;

    let models = client()
        .get(format!("http://127.0.0.1:{port}/openclaw/p/claw/models"))
        .header("authorization", "Bearer PROXY_MANAGED")
        .send()
        .await
        .unwrap();
    assert_eq!(models.status(), 200);
    let resp = client()
        .post(format!("http://127.0.0.1:{port}/openclaw/p/claw/responses"))
        .header("authorization", "Bearer PROXY_MANAGED")
        .json(&json!({"model": "gpt-5", "input": "hi"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    {
        let seen = seen.lock().unwrap();
        let paths: Vec<&str> = seen.iter().map(|(p, _, _)| p.as_str()).collect();
        assert_eq!(paths, vec!["/v1/models", "/v1/responses"]);
        for (_, headers, _) in seen.iter() {
            assert_eq!(
                headers.get("authorization").and_then(|v| v.to_str().ok()),
                Some("Bearer sk-claw-real")
            );
        }
    }
    let row = wait_usage_row(&db, "claw").await;
    assert_eq!(row, Some(("openclaw".to_string(), 9, 4)));
    server.stop().await.unwrap();
}

fn empty_ok_reply(_path: &str) -> axum::response::Response {
    use axum::response::IntoResponse;
    StatusCode::OK.into_response()
}

/// An unknown provider key is a clear 404 and never reaches any upstream.
#[tokio::test]
async fn unknown_additive_provider_key_is_not_found() {
    let (upstream_port, seen) = start_recording_upstream(empty_ok_reply).await;
    let provider = Provider::with_id(
        "known".to_string(),
        "Known".to_string(),
        json!({
            "npm": "@ai-sdk/openai-compatible",
            "options": {
                "baseURL": format!("http://127.0.0.1:{upstream_port}/v1"),
                "apiKey": "sk"
            }
        }),
        None,
    );
    let (server, port, _db) = start_additive_proxy("opencode", provider).await;

    let resp = client()
        .post(format!(
            "http://127.0.0.1:{port}/opencode/p/missing/chat/completions"
        ))
        .json(&json!({"model": "m", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 404);
    let body: Value = resp.json().await.unwrap();
    let message = body["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("missing"), "error body: {body}");
    assert_eq!(body["error"]["type"], "not_found_error");
    // Provider keys are scoped by app: the same key under hermes is unknown.
    let resp = client()
        .post(format!(
            "http://127.0.0.1:{port}/hermes/p/known/v1/messages"
        ))
        .json(&request_body())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 404);
    assert!(
        seen.lock().unwrap().is_empty(),
        "upstream must not be called"
    );
    server.stop().await.unwrap();
}

/// REF-04 acceptance benchmark: 50 concurrent streaming requests through the
/// proxy against the same requests sent straight to the mock upstream, with UI
/// style DB reads running during the load. Run with
/// `cargo test --release --lib proxy_overhead_benchmark -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "benchmark; prints numbers instead of asserting on timing"]
async fn proxy_overhead_benchmark() {
    use futures::StreamExt;
    use std::time::{Duration, Instant};

    let upstream_port = start_custom_upstream(|| async {
        let chunks: Vec<Result<String, std::io::Error>> = (0..20)
            .map(|i| {
                Ok(format!(
                    "event: content_block_delta\ndata: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"t{i}\"}}}}\n\n"
                ))
            })
            .collect();
        let stream = futures::stream::iter(chunks).then(|chunk| async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            chunk
        });
        (
            [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
            axum::body::Body::from_stream(stream),
        )
    })
    .await;

    let db = Arc::new(Database::memory().unwrap());
    let provider = Provider::with_id(
        "mock".to_string(),
        "Mock Anthropic".to_string(),
        json!({"env": {
            "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{upstream_port}"),
            "ANTHROPIC_AUTH_TOKEN": "sk-upstream-secret"
        }}),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", "mock").unwrap();
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..ProxyConfig::default()
        },
        db.clone(),
        None,
    );
    let port = server.start().await.expect("proxy starts").port;

    async fn run_batch(url: String) -> Vec<Duration> {
        let client = client();
        let mut body = request_body();
        body["stream"] = json!(true);
        let tasks: Vec<_> = (0..50)
            .map(|_| {
                let client = client.clone();
                let url = url.clone();
                let body = body.clone();
                tokio::spawn(async move {
                    let start = Instant::now();
                    let resp = client.post(url).json(&body).send().await.unwrap();
                    assert_eq!(resp.status(), 200);
                    let _ = resp.bytes().await.unwrap();
                    start.elapsed()
                })
            })
            .collect();
        let mut out = Vec::new();
        for t in tasks {
            out.push(t.await.unwrap());
        }
        out.sort();
        out
    }
    fn p95(v: &[Duration]) -> Duration {
        v[(v.len() * 95 / 100).min(v.len() - 1)]
    }

    let direct_url = format!("http://127.0.0.1:{upstream_port}/v1/messages");
    let proxy_url = format!("http://127.0.0.1:{port}/v1/messages");
    // Warm up both paths.
    run_batch(direct_url.clone()).await;
    run_batch(proxy_url.clone()).await;

    let ui_db = db.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ui_stop = stop.clone();
    let ui = tokio::task::spawn_blocking(move || {
        let mut samples = Vec::new();
        while !ui_stop.load(std::sync::atomic::Ordering::Relaxed) {
            let start = Instant::now();
            let _ = ui_db.get_all_providers("claude").unwrap();
            let _ = ui_db.get_proxy_config_for_app("claude").unwrap();
            let _ = ui_db.get_failover_queue("claude").unwrap();
            samples.push(start.elapsed());
            std::thread::sleep(Duration::from_millis(2));
        }
        samples.sort();
        samples
    });

    // One batch pair is noisy (client, proxy and upstream share this
    // runtime's 4 workers, and the machine may be busy): run several
    // alternating rounds and report the median added p95.
    // Process CPU time (user + system) from /proc, to tell the proxy's own
    // work apart from scheduling delay on a busy machine. Linux only.
    fn process_cpu() -> Option<Duration> {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        let fields: Vec<&str> = stat.rsplit_once(") ")?.1.split(' ').collect();
        let ticks: u64 =
            fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
        // USER_HZ is 100 on every Linux target we build for.
        Some(Duration::from_millis(ticks * 10))
    }
    const ROUNDS: usize = 7;
    let mut rounds = Vec::with_capacity(ROUNDS);
    let (mut cpu_direct, mut cpu_proxied) = (Duration::ZERO, Duration::ZERO);
    for _ in 0..ROUNDS {
        let t0 = process_cpu();
        let direct = run_batch(direct_url.clone()).await;
        let t1 = process_cpu();
        let proxied = run_batch(proxy_url.clone()).await;
        let t2 = process_cpu();
        if let (Some(t0), Some(t1), Some(t2)) = (t0, t1, t2) {
            cpu_direct += t1.saturating_sub(t0);
            cpu_proxied += t2.saturating_sub(t1);
        }
        rounds.push((p95(&direct), p95(&proxied)));
    }
    let requests = (ROUNDS * 50) as u32;
    println!(
        "REF-04 bench CPU: direct {:?}/request, proxied {:?}/request, proxy adds {:?}/request (UI-read thread included in both)",
        cpu_direct / requests,
        cpu_proxied / requests,
        cpu_proxied.saturating_sub(cpu_direct) / requests
    );
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let ui = ui.await.unwrap();

    let mut added: Vec<Duration> = rounds
        .iter()
        .map(|(direct, proxied)| proxied.saturating_sub(*direct))
        .collect();
    added.sort();
    let (direct, proxied) = rounds[ROUNDS / 2];
    println!(
        "REF-04 bench: median added p95 {:?} over {ROUNDS} rounds (min {:?}, max {:?}; per round {:?}); \
         e.g. direct p95 {direct:?}, proxied p95 {proxied:?}; UI reads p95 {:?} max {:?} over {} samples",
        added[ROUNDS / 2],
        added[0],
        added[ROUNDS - 1],
        rounds
            .iter()
            .map(|(d, p)| p.saturating_sub(*d))
            .collect::<Vec<_>>(),
        p95(&ui),
        ui.last().copied().unwrap_or_default(),
        ui.len()
    );
    server.stop().await.unwrap();
}
