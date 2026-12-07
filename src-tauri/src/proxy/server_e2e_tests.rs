//! 服务器级端到端回环测试
//!
//! 通过 TCP 驱动真实的 `ProxyServer`（手写 hyper accept 循环 + 请求头大小写捕获、
//! axum 路由、handler 前置处理、forwarder、响应处理与 usage 记账），
//! 上游由 127.0.0.1 上的模拟服务承担，客户端显式禁用系统代理，全程不出本机。

use super::forwarder::tests::loopback_tests::{
    json_response, route, spawn_mock_upstream, MockResponse,
};
use super::server::ProxyServer;
use super::types::ProxyConfig;
use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::{Provider, ProviderMeta};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};
use serial_test::serial;
use std::env;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;

struct TempHome {
    _dir: TempDir,
    original_home: Option<String>,
    original_userprofile: Option<String>,
    original_test_home: Option<String>,
}

impl TempHome {
    fn new() -> Self {
        let dir = TempDir::new().expect("failed to create temp home");
        let original_home = env::var("HOME").ok();
        let original_userprofile = env::var("USERPROFILE").ok();
        let original_test_home = env::var("CC_SWITCH_TEST_HOME").ok();

        env::set_var("HOME", dir.path());
        env::set_var("USERPROFILE", dir.path());
        env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings().expect("reload settings");

        Self {
            _dir: dir,
            original_home,
            original_userprofile,
            original_test_home,
        }
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        for (key, value) in [
            ("HOME", &self.original_home),
            ("USERPROFILE", &self.original_userprofile),
            ("CC_SWITCH_TEST_HOME", &self.original_test_home),
        ] {
            match value {
                Some(value) => env::set_var(key, value),
                None => env::remove_var(key),
            }
        }
    }
}

/// 让共享 reqwest 客户端（Gemini 等非保留大小写路径使用）对回环地址直连，
/// 即使开发机设置了 HTTP(S)_PROXY 也不会把请求发往外部代理。
fn ensure_loopback_bypasses_system_proxy() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        for key in ["NO_PROXY", "no_proxy"] {
            let value = match env::var(key) {
                Ok(existing) if !existing.trim().is_empty() => {
                    format!("127.0.0.1,localhost,{existing}")
                }
                _ => "127.0.0.1,localhost".to_string(),
            };
            env::set_var(key, value);
        }
        // 共享客户端在构建时快照代理环境变量，这里按“直连 + 系统代理”重建一次。
        crate::proxy::http_client::apply_proxy(None).expect("rebuild shared http client");
    });
}

/// 在 127.0.0.1 的随机端口上启动真实代理服务器（开启 usage 记录）。
async fn start_test_proxy(db: Arc<Database>) -> (ProxyServer, u16) {
    assert!(
        crate::proxy::http_client::get_current_proxy_url().is_none(),
        "server e2e tests must not route through a global upstream proxy"
    );
    ensure_loopback_bypasses_system_proxy();
    // 共享 hyper 客户端即使只发 http:// 也会构建 rustls connector，需要进程级 provider。
    let _ = rustls::crypto::ring::default_provider().install_default();

    let config = ProxyConfig {
        listen_address: "127.0.0.1".to_string(),
        listen_port: 0,
        enable_logging: true,
        ..ProxyConfig::default()
    };
    let server = ProxyServer::new(config, db, None);
    let info = server.start().await.expect("start proxy server");
    (server, info.port)
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("build test client")
}

fn claude_provider(id: &str, base_url: &str, token: &str, sort_index: usize) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        format!("Provider {id}"),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": base_url,
                "ANTHROPIC_AUTH_TOKEN": token,
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "upstream-sonnet"
            }
        }),
        None,
    );
    provider.sort_index = Some(sort_index);
    provider
}

/// 保存 provider，并同时在数据库与本地 settings 中设为当前供应商
/// （RequestContext 读 settings，select_providers 读 effective current provider）。
fn install_current_provider(db: &Database, app_type: AppType, provider: &Provider) {
    db.save_provider(app_type.as_str(), provider)
        .expect("save provider");
    db.set_current_provider(app_type.as_str(), &provider.id)
        .expect("set db current provider");
    crate::settings::set_current_provider(&app_type, Some(&provider.id))
        .expect("set settings current provider");
}

/// 按给定顺序把已保存的 provider 放入故障转移队列，并开启自动故障转移。
async fn enable_failover_queue(db: &Database, app_type: AppType, provider_ids: &[&str]) {
    for provider_id in provider_ids {
        db.add_to_failover_queue(app_type.as_str(), provider_id)
            .expect("add to failover queue");
    }
    let mut config = db
        .get_proxy_config_for_app(app_type.as_str())
        .await
        .expect("read app proxy config");
    config.auto_failover_enabled = true;
    config.max_retries = 1;
    db.update_proxy_config_for_app(config)
        .await
        .expect("enable failover");
}

#[derive(Debug)]
struct UsageRow {
    provider_id: String,
    app_type: String,
    model: String,
    request_model: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    first_token_ms: Option<i64>,
    is_streaming: bool,
    status_code: i64,
    error_message: Option<String>,
}

fn usage_rows(db: &Database) -> Vec<UsageRow> {
    let conn = db.conn.lock().expect("lock database connection");
    let mut stmt = conn
        .prepare(
            "SELECT provider_id, app_type, model, request_model, input_tokens, output_tokens,
                    first_token_ms, is_streaming, status_code, error_message
             FROM proxy_request_logs ORDER BY created_at",
        )
        .expect("prepare usage query");
    stmt.query_map([], |row| {
        Ok(UsageRow {
            provider_id: row.get(0)?,
            app_type: row.get(1)?,
            model: row.get(2)?,
            request_model: row.get(3)?,
            input_tokens: row.get(4)?,
            output_tokens: row.get(5)?,
            first_token_ms: row.get(6)?,
            is_streaming: row.get::<_, i64>(7)? != 0,
            status_code: row.get(8)?,
            error_message: row.get(9)?,
        })
    })
    .expect("query usage rows")
    .collect::<Result<Vec<_>, _>>()
    .expect("read usage rows")
}

/// usage 记录在后台任务中写入：有界轮询直到出现 `expected` 行。
async fn wait_for_usage_rows(db: &Database, expected: usize) -> Vec<UsageRow> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let rows = usage_rows(db);
        if rows.len() >= expected || tokio::time::Instant::now() >= deadline {
            return rows;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[derive(Clone, Debug)]
struct RecordedRequest {
    method: Method,
    path_and_query: String,
    headers: HeaderMap,
    body: Vec<u8>,
}

#[derive(Clone)]
struct RecordingUpstream {
    response: Arc<MockResponse>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

async fn recording_handler(State(state): State<RecordingUpstream>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    state.requests.lock().unwrap().push(RecordedRequest {
        method: parts.method,
        path_and_query: parts
            .uri
            .path_and_query()
            .map(|pq| pq.as_str().to_string())
            .unwrap_or_default(),
        headers: parts.headers,
        body: body.to_vec(),
    });

    let (status, headers, body) = state.response.as_ref();
    let mut builder = Response::builder().status(*status);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::from(body.clone())).unwrap()
}

/// 记录完整请求（方法、路径、请求头、请求体）并始终返回同一响应的模拟上游。
async fn spawn_recording_upstream(
    response: MockResponse,
) -> (SocketAddr, Arc<Mutex<Vec<RecordedRequest>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let state = RecordingUpstream {
        response: Arc::new(response),
        requests: requests.clone(),
    };
    let app = axum::Router::new()
        .fallback(recording_handler)
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind recording upstream");
    let addr = listener.local_addr().expect("recording upstream addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (addr, requests)
}

const CLAUDE_SSE_BODY: &str = concat!(
    "event: message_start\n",
    "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_e2e_stream\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"upstream-sonnet\",\"content\":[],\"usage\":{\"input_tokens\":21,\"output_tokens\":1}}}\n\n",
    "event: content_block_start\n",
    "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
    "event: content_block_delta\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n",
    "event: content_block_stop\n",
    "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
    "event: message_delta\n",
    "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":9}}\n\n",
    "event: message_stop\n",
    "data: {\"type\":\"message_stop\"}\n\n",
);

#[tokio::test]
#[serial]
async fn claude_non_streaming_request_reaches_upstream_and_logs_usage() {
    let _home = TempHome::new();
    let upstream_body = r#"{"id":"msg_e2e_1","type":"message","role":"assistant","model":"upstream-sonnet","content":[{"type":"text","text":"hi"}],"stop_reason":"end_turn","usage":{"input_tokens":11,"output_tokens":5}}"#;
    let (addr, requests) =
        spawn_recording_upstream(json_response(StatusCode::OK, upstream_body)).await;

    let db = Arc::new(Database::memory().expect("memory db"));
    install_current_provider(
        &db,
        AppType::Claude,
        &claude_provider("a", &format!("http://{addr}/a"), "sk-e2e-a", 1),
    );
    let (server, port) = start_test_proxy(db.clone()).await;

    let response = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("authorization", "Bearer PROXY_MANAGED")
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "claude-sonnet-4-5",
            "max_tokens": 64,
            "messages": [{"role": "user", "content": "hello"}]
        }))
        .send()
        .await
        .expect("send request through proxy");

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.bytes().await.expect("read proxy response");
    assert_eq!(body.as_ref(), upstream_body.as_bytes());

    let recorded = requests.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    let upstream_request = &recorded[0];
    assert_eq!(upstream_request.method, Method::POST);
    assert_eq!(upstream_request.path_and_query, "/a/v1/messages");
    assert_eq!(
        upstream_request
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        Some("Bearer sk-e2e-a")
    );
    assert!(
        upstream_request
            .headers
            .values()
            .all(|value| !value.to_str().unwrap_or_default().contains("PROXY_MANAGED")),
        "client placeholder credentials must not reach the upstream"
    );
    let forwarded: Value =
        serde_json::from_slice(&upstream_request.body).expect("upstream body is JSON");
    assert_eq!(forwarded["model"], "upstream-sonnet");
    assert_eq!(forwarded["messages"][0]["content"], "hello");

    let rows = wait_for_usage_rows(&db, 1).await;
    assert_eq!(rows.len(), 1, "expected exactly one usage row: {rows:?}");
    let row = &rows[0];
    assert_eq!(row.provider_id, "a");
    assert_eq!(row.app_type, "claude");
    assert_eq!(row.model, "upstream-sonnet");
    assert_eq!(row.request_model.as_deref(), Some("claude-sonnet-4-5"));
    assert_eq!((row.input_tokens, row.output_tokens), (11, 5));
    assert!(!row.is_streaming);
    assert_eq!(row.status_code, 200);

    server.stop().await.expect("stop proxy server");
}

#[tokio::test]
#[serial]
async fn claude_streaming_request_passes_sse_through_and_logs_usage() {
    let _home = TempHome::new();
    let (addr, hits) = spawn_mock_upstream(vec![route(
        "/a",
        vec![(
            StatusCode::OK,
            vec![("content-type", "text/event-stream")],
            CLAUDE_SSE_BODY.as_bytes().to_vec(),
        )],
    )])
    .await;

    let db = Arc::new(Database::memory().expect("memory db"));
    install_current_provider(
        &db,
        AppType::Claude,
        &claude_provider("a", &format!("http://{addr}/a"), "sk-e2e-a", 1),
    );
    let (server, port) = start_test_proxy(db.clone()).await;

    let response = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .json(&json!({
            "model": "claude-sonnet-4-5",
            "max_tokens": 64,
            "stream": true,
            "messages": [{"role": "user", "content": "hello"}]
        }))
        .send()
        .await
        .expect("send streaming request through proxy");

    assert_eq!(response.status(), StatusCode::OK);
    assert!(response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream")));
    let body = response.bytes().await.expect("read proxied SSE stream");
    assert_eq!(
        String::from_utf8_lossy(&body),
        CLAUDE_SSE_BODY,
        "SSE bytes must be forwarded unchanged"
    );
    assert_eq!(hits.count("/a"), 1);

    let rows = wait_for_usage_rows(&db, 1).await;
    assert_eq!(rows.len(), 1, "expected exactly one usage row: {rows:?}");
    let row = &rows[0];
    assert_eq!(row.provider_id, "a");
    assert_eq!(row.model, "upstream-sonnet");
    assert_eq!((row.input_tokens, row.output_tokens), (21, 9));
    assert!(row.is_streaming);
    assert!(
        row.first_token_ms.is_some(),
        "streaming rows must record first_token_ms"
    );
    assert_eq!(row.status_code, 200);

    server.stop().await.expect("stop proxy server");
}

#[tokio::test]
#[serial]
async fn failover_moves_to_next_provider_after_upstream_500() {
    let _home = TempHome::new();
    let ok_body = r#"{"id":"msg_e2e_b","type":"message","role":"assistant","model":"upstream-sonnet","content":[],"usage":{"input_tokens":3,"output_tokens":2}}"#;
    let (addr, hits) = spawn_mock_upstream(vec![
        route(
            "/a",
            vec![json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                r#"{"type":"error","error":{"type":"api_error","message":"boom"}}"#,
            )],
        ),
        route("/b", vec![json_response(StatusCode::OK, ok_body)]),
    ])
    .await;

    let db = Arc::new(Database::memory().expect("memory db"));
    let provider_a = claude_provider("a", &format!("http://{addr}/a"), "sk-e2e-a", 1);
    let provider_b = claude_provider("b", &format!("http://{addr}/b"), "sk-e2e-b", 2);
    install_current_provider(&db, AppType::Claude, &provider_a);
    db.save_provider("claude", &provider_b)
        .expect("save provider b");
    enable_failover_queue(&db, AppType::Claude, &["a", "b"]).await;
    let (server, port) = start_test_proxy(db.clone()).await;

    let response = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .json(&json!({
            "model": "claude-sonnet-4-5",
            "max_tokens": 64,
            "messages": [{"role": "user", "content": "hello"}]
        }))
        .send()
        .await
        .expect("send request through proxy");

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.bytes().await.expect("read proxy response");
    assert_eq!(body.as_ref(), ok_body.as_bytes());
    assert_eq!(hits.count("/a"), 1);
    assert_eq!(hits.count("/b"), 1);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let a_stats = loop {
        let stats = server.get_circuit_breaker_stats("a", "claude").await;
        let settled = stats
            .as_ref()
            .is_some_and(|stats| stats.failed_requests >= 1);
        if settled || tokio::time::Instant::now() >= deadline {
            break stats.expect("breaker for provider a");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(a_stats.failed_requests, 1);

    let rows = wait_for_usage_rows(&db, 1).await;
    assert!(
        rows.iter()
            .any(|row| row.provider_id == "b" && row.status_code == 200),
        "the successful attempt must be logged against provider b: {rows:?}"
    );

    server.stop().await.expect("stop proxy server");
}

#[tokio::test]
#[serial]
async fn health_endpoint_returns_ok() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().expect("memory db"));
    let (server, port) = start_test_proxy(db).await;

    let response = client()
        .get(format!("http://127.0.0.1:{port}/health"))
        .send()
        .await
        .expect("send health request");

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.expect("health body is JSON");
    assert_eq!(body["status"], "healthy");

    server.stop().await.expect("stop proxy server");
}

#[tokio::test]
#[serial]
async fn unknown_route_returns_404() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().expect("memory db"));
    let (server, port) = start_test_proxy(db.clone()).await;

    for (method, path) in [
        (Method::GET, "/v2/unknown"),
        (Method::POST, "/v1/not-a-route"),
    ] {
        let response = client()
            .request(method.clone(), format!("http://127.0.0.1:{port}{path}"))
            .send()
            .await
            .expect("send request to unknown route");
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "{method} {path} should not be routed"
        );
    }
    assert!(usage_rows(&db).is_empty());

    server.stop().await.expect("stop proxy server");
}

#[tokio::test]
#[serial]
async fn gemini_get_models_with_empty_body_reaches_upstream() {
    let _home = TempHome::new();
    let models_body = r#"{"models":[{"name":"models/gemini-2.5-pro"}]}"#;
    let (addr, requests) =
        spawn_recording_upstream(json_response(StatusCode::OK, models_body)).await;

    let db = Arc::new(Database::memory().expect("memory db"));
    let provider = Provider::with_id(
        "g".to_string(),
        "Gemini Mock".to_string(),
        json!({
            "env": {
                "GOOGLE_GEMINI_BASE_URL": format!("http://{addr}/g"),
                "GEMINI_API_KEY": "AIza-e2e-key"
            }
        }),
        None,
    );
    install_current_provider(&db, AppType::Gemini, &provider);
    let (server, port) = start_test_proxy(db.clone()).await;

    let response = client()
        .get(format!("http://127.0.0.1:{port}/v1beta/models?pageSize=5"))
        .send()
        .await
        .expect("send Gemini models request through proxy");

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.bytes().await.expect("read proxy response");
    assert_eq!(body.as_ref(), models_body.as_bytes());

    let recorded = requests.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    let upstream_request = &recorded[0];
    assert_eq!(upstream_request.method, Method::GET);
    assert_eq!(
        upstream_request.path_and_query,
        "/g/v1beta/models?pageSize=5"
    );
    assert!(
        upstream_request.body.is_empty(),
        "GET must not carry a body upstream"
    );

    server.stop().await.expect("stop proxy server");
}

fn codex_provider(id: &str, base_url: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        format!("Codex {id}"),
        json!({
            "base_url": base_url,
            "auth": {"OPENAI_API_KEY": format!("sk-{id}")}
        }),
        None,
    )
}

/// 请求体前置处理（读取 → 解压 → 解析 JSON）把格式错误的 JSON 映射为 400：
/// 不转发上游、不写 usage 日志（错误发生在 `RequestContext::new` 之前）。
/// 每个被测路由所属的 app 都配置了指向同一录制上游的当前供应商，
/// 因此“未转发”断言对每条路由都有意义。
///
/// 413 只由单元测试覆盖（`read_request_body`、`decode_codex_request_body`、
/// `ProxyError` 的 `IntoResponse`）：上限 `MAX_REQUEST_BODY_BYTES` 是 200MB 常量。
#[tokio::test]
#[serial]
async fn malformed_json_body_returns_400_without_logging_or_forwarding() {
    let _home = TempHome::new();
    let (addr, requests) =
        spawn_recording_upstream(json_response(StatusCode::OK, r#"{"ok":true}"#)).await;

    let db = Arc::new(Database::memory().expect("memory db"));
    install_current_provider(
        &db,
        AppType::Claude,
        &claude_provider("a", &format!("http://{addr}/a"), "sk-e2e-a", 1),
    );
    install_current_provider(
        &db,
        AppType::Codex,
        &codex_provider("codex-a", &format!("http://{addr}/codex/v1")),
    );
    install_current_provider(
        &db,
        AppType::Gemini,
        &Provider::with_id(
            "g".to_string(),
            "Gemini Mock".to_string(),
            json!({
                "env": {
                    "GOOGLE_GEMINI_BASE_URL": format!("http://{addr}/g"),
                    "GEMINI_API_KEY": "AIza-e2e-key"
                }
            }),
            None,
        ),
    );
    let (server, port) = start_test_proxy(db.clone()).await;

    for path in [
        "/v1/messages",
        "/v1/chat/completions",
        "/v1/responses",
        "/v1/responses/compact",
        "/v1beta/models/gemini-2.5-pro:generateContent",
    ] {
        let response = client()
            .post(format!("http://127.0.0.1:{port}{path}"))
            .header("content-type", "application/json")
            .body(r#"{"model":"#)
            .send()
            .await
            .expect("send malformed request through proxy");
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "malformed JSON on {path} must be a client error"
        );
        let body: Value = response.json().await.expect("error body is JSON");
        assert_eq!(body["error"]["type"], "proxy_error", "{path}: {body}");
    }

    tokio::time::sleep(Duration::from_millis(200)).await;
    let rows = usage_rows(&db);
    assert!(
        rows.is_empty(),
        "rejected bodies must not be logged: {rows:?}"
    );
    assert!(
        requests.lock().unwrap().is_empty(),
        "rejected bodies must not reach the upstream"
    );

    server.stop().await.expect("stop proxy server");
}

/// Responses Compact 路由必须转发到上游的 `/responses/compact`，而不是普通的
/// `/responses`；Grok Build 走自己的 provider 命名空间。
#[tokio::test]
#[serial]
async fn responses_compact_reaches_upstream_compact_endpoint() {
    let _home = TempHome::new();
    let upstream_body = r#"{"id":"resp_1","object":"response","output":[],"usage":{"input_tokens":3,"output_tokens":2,"total_tokens":5}}"#;
    let (addr, requests) =
        spawn_recording_upstream(json_response(StatusCode::OK, upstream_body)).await;

    let db = Arc::new(Database::memory().expect("memory db"));
    install_current_provider(
        &db,
        AppType::Codex,
        &codex_provider("codex-a", &format!("http://{addr}/codex/v1")),
    );
    install_current_provider(
        &db,
        AppType::GrokBuild,
        &codex_provider("grok-a", &format!("http://{addr}/grok/v1")),
    );
    let (server, port) = start_test_proxy(db.clone()).await;

    for (path, expected_upstream, expected_provider) in [
        (
            "/v1/responses/compact",
            "/codex/v1/responses/compact",
            "codex-a",
        ),
        ("/v1/responses", "/codex/v1/responses", "codex-a"),
        (
            "/grokbuild/v1/responses/compact",
            "/grok/v1/responses/compact",
            "grok-a",
        ),
    ] {
        let response = client()
            .post(format!("http://127.0.0.1:{port}{path}"))
            .header("authorization", "Bearer PROXY_MANAGED")
            .json(&json!({"model": "gpt-5", "input": "hi"}))
            .send()
            .await
            .expect("send Responses request through proxy");
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let body = response.bytes().await.expect("read proxy response");
        assert_eq!(body.as_ref(), upstream_body.as_bytes(), "{path}");

        let upstream_request = requests
            .lock()
            .unwrap()
            .last()
            .cloned()
            .expect("upstream recorded the request");
        assert_eq!(upstream_request.method, Method::POST, "{path}");
        assert_eq!(upstream_request.path_and_query, expected_upstream, "{path}");
        let expected_auth = format!("Bearer sk-{expected_provider}");
        assert_eq!(
            upstream_request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok()),
            Some(expected_auth.as_str()),
            "{path}"
        );
        let forwarded: Value =
            serde_json::from_slice(&upstream_request.body).expect("upstream body is JSON");
        assert_eq!(forwarded["input"], "hi", "{path}");
    }
    assert_eq!(requests.lock().unwrap().len(), 3);

    let rows = wait_for_usage_rows(&db, 3).await;
    assert_eq!(
        rows.len(),
        3,
        "expected one usage row per request: {rows:?}"
    );
    let mut logged: Vec<_> = rows
        .iter()
        .map(|row| (row.provider_id.as_str(), row.app_type.as_str()))
        .collect();
    logged.sort_unstable();
    assert_eq!(
        logged,
        [
            ("codex-a", "codex"),
            ("codex-a", "codex"),
            ("grok-a", "grokbuild"),
        ]
    );
    assert!(rows.iter().all(|row| row.status_code == 200), "{rows:?}");

    server.stop().await.expect("stop proxy server");
}

/// 标记为 OpenAI Chat Completions 上游的 provider（Claude 走 openai_chat 转换，
/// Codex 走 Responses → Chat 转换）。
fn with_openai_chat_api_format(mut provider: Provider) -> Provider {
    provider.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..ProviderMeta::default()
    });
    provider
}

/// 上游以 HTTP 200 返回、却在体内报告失败（`finish_reason: "error"`），且已消耗 token。
const CHAT_FINISH_REASON_ERROR_BODY: &str = r#"{"id":"chatcmpl-e2e","model":"upstream-chat","choices":[{"index":0,"message":{"role":"assistant","content":"Partial"},"finish_reason":"error"}],"usage":{"prompt_tokens":5,"completion_tokens":1}}"#;

/// 经 openai_chat Claude provider 发送一次非流式请求：上游返回 `upstream_body`
/// 且转换失败时，客户端应收到 422；返回等待写入后的全部请求日志行。
async fn claude_openai_chat_transform_failure_rows(upstream_body: &str) -> Vec<UsageRow> {
    let (addr, requests) =
        spawn_recording_upstream(json_response(StatusCode::OK, upstream_body)).await;

    let db = Arc::new(Database::memory().expect("memory db"));
    install_current_provider(
        &db,
        AppType::Claude,
        &with_openai_chat_api_format(claude_provider(
            "a",
            &format!("http://{addr}/a"),
            "sk-e2e-a",
            1,
        )),
    );
    let (server, port) = start_test_proxy(db.clone()).await;

    let response = client()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .json(&json!({
            "model": "claude-sonnet-4-5",
            "max_tokens": 64,
            "messages": [{"role": "user", "content": "hello"}]
        }))
        .send()
        .await
        .expect("send request through proxy");

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let recorded = requests.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].path_and_query, "/a/v1/chat/completions");

    wait_for_usage_rows(&db, 1).await;
    // 给可能多写的一行留出落库时间，确保“恰好一行”的断言有意义。
    tokio::time::sleep(Duration::from_millis(100)).await;
    let rows = usage_rows(&db);
    server.stop().await.expect("stop proxy server");
    rows
}

/// 上游请求成功但响应转换失败（error-in-200）：消耗的 token 仍要记账，且该行按
/// 客户端实际收到的 422 记录，能被错误筛选看到。
#[tokio::test]
#[serial]
async fn claude_openai_chat_transform_failure_logs_consumed_usage_as_failed_request() {
    let _home = TempHome::new();
    let rows = claude_openai_chat_transform_failure_rows(CHAT_FINISH_REASON_ERROR_BODY).await;

    assert_eq!(
        rows.len(),
        1,
        "expected exactly one request log row: {rows:?}"
    );
    let row = &rows[0];
    assert_eq!(row.provider_id, "a");
    assert_eq!(row.app_type, "claude");
    assert_eq!(row.model, "upstream-chat");
    assert_eq!((row.input_tokens, row.output_tokens), (5, 1));
    assert!(!row.is_streaming);
    assert_eq!(row.status_code, 422);
}

/// 没有可计费 usage 的转换失败仍写一行带错误信息的失败日志。
#[tokio::test]
#[serial]
async fn claude_openai_chat_transform_failure_without_usage_logs_error_row() {
    let _home = TempHome::new();
    let rows = claude_openai_chat_transform_failure_rows(
        r#"{"error":{"message":"quota exhausted","type":"insufficient_quota"},"choices":[]}"#,
    )
    .await;

    assert_eq!(
        rows.len(),
        1,
        "expected exactly one request log row: {rows:?}"
    );
    let row = &rows[0];
    assert_eq!(row.provider_id, "a");
    assert_eq!((row.input_tokens, row.output_tokens), (0, 0));
    assert!(!row.is_streaming);
    assert_eq!(row.status_code, 422);
    assert!(
        row.error_message
            .as_deref()
            .is_some_and(|message| message.contains("quota exhausted")),
        "{row:?}"
    );
}

/// Codex Responses → Chat 转换路径：上游 error-in-200 同样记下已消耗的 token。
#[tokio::test]
#[serial]
async fn codex_chat_transform_failure_logs_consumed_usage_as_failed_request() {
    let _home = TempHome::new();
    let (addr, requests) =
        spawn_recording_upstream(json_response(StatusCode::OK, CHAT_FINISH_REASON_ERROR_BODY))
            .await;

    let db = Arc::new(Database::memory().expect("memory db"));
    install_current_provider(
        &db,
        AppType::Codex,
        &with_openai_chat_api_format(codex_provider(
            "codex-a",
            &format!("http://{addr}/codex/v1"),
        )),
    );
    let (server, port) = start_test_proxy(db.clone()).await;

    let response = client()
        .post(format!("http://127.0.0.1:{port}/v1/responses"))
        .header("authorization", "Bearer PROXY_MANAGED")
        .json(&json!({"model": "gpt-5", "input": "hi"}))
        .send()
        .await
        .expect("send Responses request through proxy");

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let recorded = requests.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].path_and_query, "/codex/v1/chat/completions");

    wait_for_usage_rows(&db, 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let rows = usage_rows(&db);
    assert_eq!(
        rows.len(),
        1,
        "expected exactly one request log row: {rows:?}"
    );
    let row = &rows[0];
    assert_eq!(row.provider_id, "codex-a");
    assert_eq!(row.app_type, "codex");
    assert_eq!(row.model, "upstream-chat");
    assert_eq!((row.input_tokens, row.output_tokens), (5, 1));
    assert!(!row.is_streaming);
    assert_eq!(row.status_code, 422);

    server.stop().await.expect("stop proxy server");
}
