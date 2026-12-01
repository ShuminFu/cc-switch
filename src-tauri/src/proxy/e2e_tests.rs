//! End-to-end proxy tests: a real `ProxyServer` in front of a scripted mock
//! upstream, exercising handler → forwarder → transform → stream.
//!
//! The mock upstream serves canned bodies (optionally SSE, optionally with
//! missing delimiters, error events or truncation) so bridge regressions can
//! be caught without a live provider.

use super::server::ProxyServer;
use super::types::ProxyConfig;
use crate::database::Database;
use crate::provider::{Provider, ProviderMeta};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// A canned upstream response.
#[derive(Clone)]
struct Canned {
    status: StatusCode,
    content_type: &'static str,
    body: String,
}

struct MockUpstream {
    url: String,
    requests: Arc<Mutex<Vec<(String, Value)>>>,
}

async fn spawn_upstream(response: Canned) -> MockUpstream {
    let requests: Arc<Mutex<Vec<(String, Value)>>> = Default::default();
    let recorded = requests.clone();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri, body: axum::body::Bytes| {
        let response = response.clone();
        let recorded = recorded.clone();
        async move {
            let parsed = serde_json::from_slice(&body).unwrap_or(Value::Null);
            recorded
                .lock()
                .unwrap()
                .push((uri.path().to_string(), parsed));
            axum::response::Response::builder()
                .status(response.status)
                .header("content-type", response.content_type)
                .body(axum::body::Body::from(response.body))
                .unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    MockUpstream {
        url: format!("http://{addr}"),
        requests,
    }
}

struct Harness {
    server: ProxyServer,
    db: Arc<Database>,
    base: String,
    _home: tempfile::TempDir,
}

impl Harness {
    async fn start(provider: Provider) -> Self {
        Self::start_with(vec![provider], false).await
    }

    /// Starts the proxy with several Claude providers; with `failover` the
    /// providers form the failover queue in the given order.
    async fn start_with(providers: Vec<Provider>, failover: bool) -> Self {
        Self::start_app_with("claude", providers, failover).await
    }

    /// Starts the proxy with `providers` configured for `app`.
    async fn start_app_with(app: &str, providers: Vec<Provider>, failover: bool) -> Self {
        let provider = providers[0].clone();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().unwrap());
        for p in &providers {
            db.save_provider(app, p).unwrap();
        }
        db.set_current_provider(app, &provider.id).unwrap();
        if failover {
            for p in &providers {
                db.add_to_failover_queue(app, &p.id).unwrap();
            }
            let mut cfg = db.get_proxy_config_for_app(app).await.unwrap();
            cfg.auto_failover_enabled = true;
            cfg.streaming_first_byte_timeout = 10;
            db.update_proxy_config_for_app(cfg).await.unwrap();
        }
        let app_type: crate::app_config::AppType = app.parse().unwrap();
        crate::settings::set_current_provider(&app_type, Some(&provider.id)).unwrap();

        let config = ProxyConfig {
            listen_address: "127.0.0.1".to_string(),
            listen_port: 0,
            ..ProxyConfig::default()
        };
        let server = ProxyServer::new(config, db.clone(), None);
        let info = server.start().await.expect("start proxy");
        Harness {
            server,
            db,
            base: format!("http://127.0.0.1:{}", info.port),
            _home: home,
        }
    }

    async fn post_messages(&self, body: Value) -> (StatusCode, String) {
        let (status, _, text) = self.post_messages_with_headers(body).await;
        (status, text)
    }

    async fn post_messages_with_headers(
        &self,
        body: Value,
    ) -> (StatusCode, reqwest::header::HeaderMap, String) {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp = client
            .post(format!("{}/v1/messages", self.base))
            .header("x-api-key", "client-key")
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .expect("request to proxy");
        let status = resp.status();
        let headers = resp.headers().clone();
        let text = resp.text().await.unwrap_or_default();
        (
            StatusCode::from_u16(status.as_u16()).unwrap(),
            headers,
            text,
        )
    }

    async fn stop(self) {
        let _ = self.server.stop().await;
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}

fn claude_provider(upstream: &str, api_format: Option<&str>) -> Provider {
    let mut provider = Provider::with_id(
        "e2e".to_string(),
        "E2E".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": upstream,
                "ANTHROPIC_AUTH_TOKEN": "upstream-key"
            }
        }),
        None,
    );
    if let Some(format) = api_format {
        provider.meta = Some(ProviderMeta {
            api_format: Some(format.to_string()),
            ..Default::default()
        });
    }
    provider
}

fn sse_events(text: &str) -> Vec<Value> {
    text.split("\n\n")
        .filter_map(|block| {
            let data = block
                .lines()
                .find_map(|l| l.strip_prefix("data: ").or_else(|| l.strip_prefix("data:")))?;
            serde_json::from_str(data).ok()
        })
        .collect()
}

fn event_types(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| e.get("type").and_then(|t| t.as_str()).map(str::to_string))
        .collect()
}

fn stream_request() -> Value {
    json!({
        "model": "claude-test",
        "max_tokens": 16,
        "stream": true,
        "messages": [{"role": "user", "content": "hi"}]
    })
}

#[tokio::test]
#[serial_test::serial]
async fn anthropic_passthrough_delivers_final_event_without_trailing_delimiter() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "text/event-stream",
        body: concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"model\":\"claude-test\",\"usage\":{\"input_tokens\":3,\"output_tokens\":0}}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\n",
            "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":1}}\n\n",
            // final event deliberately lacks the trailing blank line
            "event: message_stop\ndata: {\"type\":\"message_stop\"}"
        )
        .to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;

    let (status, text) = harness.post_messages(stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let types = event_types(&sse_events(&text));
    assert!(
        types.contains(&"message_stop".to_string()),
        "{types:?}\n{text}"
    );
    assert_eq!(upstream.requests.lock().unwrap().len(), 1);
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn mid_stream_error_is_recorded_against_the_provider() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "text/event-stream",
        body: concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"model\":\"claude-test\",\"usage\":{\"input_tokens\":3,\"output_tokens\":0}}}\n\n",
            "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"busy\"}}\n\n"
        )
        .to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;

    let (_, text) = harness.post_messages(stream_request()).await;
    assert!(text.contains("overloaded_error"), "{text}");

    // The outcome is recorded asynchronously when the stream ends.
    let mut failed = 0;
    for _ in 0..50 {
        if let Some(stats) = harness
            .server
            .get_circuit_breaker_stats("e2e", "claude")
            .await
        {
            failed = stats.failed_requests;
            if failed > 0 {
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let stats = harness
        .server
        .get_circuit_breaker_stats("e2e", "claude")
        .await;
    assert_eq!(
        failed, 1,
        "mid-stream error must count as a provider failure: {stats:?}\n{text}"
    );
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn openai_chat_bridge_converts_stream_and_reports_truncation() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "text/event-stream",
        // no finish_reason and no [DONE]: the upstream died mid-answer
        body: "data: {\"id\":\"c1\",\"model\":\"gpt-test\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n"
            .to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, Some("openai_chat"))).await;

    let (status, text) = harness.post_messages(stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let events = sse_events(&text);
    let types = event_types(&events);
    assert!(types.contains(&"message_start".to_string()), "{types:?}");
    assert!(
        types.contains(&"error".to_string()),
        "truncation must surface: {types:?}"
    );
    assert!(!types.contains(&"message_stop".to_string()), "{types:?}");
    let first_path = upstream.requests.lock().unwrap()[0].0.clone();
    assert!(
        first_path.ends_with("/chat/completions"),
        "bridged to the chat endpoint: {first_path:?}"
    );
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn non_streaming_anthropic_request_round_trips() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json!({
            "id": "m2",
            "type": "message",
            "role": "assistant",
            "model": "claude-test",
            "content": [{"type": "text", "text": "pong"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 2, "output_tokens": 1}
        })
        .to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let mut body = stream_request();
    body["stream"] = json!(false);
    let (status, headers, text) = harness.post_messages_with_headers(body).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let trace_id = headers
        .get(super::trace::TRACE_HEADER)
        .and_then(|v| v.to_str().ok())
        .expect("trace id header")
        .to_string();
    assert_eq!(trace_id.len(), 12);
    // the usage row written for this request carries the same trace id
    let mut stored = None;
    for _ in 0..50 {
        stored = {
            let conn = harness.db.conn.lock().unwrap();
            conn.query_row(
                "SELECT trace_id FROM proxy_request_logs ORDER BY created_at DESC LIMIT 1",
                [],
                |r| r.get::<_, Option<String>>(0),
            )
            .ok()
            .flatten()
        };
        if stored.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(stored.as_deref(), Some(trace_id.as_str()));
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["content"][0]["text"], "pong");
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn openai_responses_bridge_converts_stream_to_anthropic() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "text/event-stream",
        body: concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-test\"}}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"output_index\":0,\"content_index\":0,\"delta\":\"hey\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":4,\"output_tokens\":1}}}"
        )
        .to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, Some("openai_responses"))).await;

    let (status, text) = harness.post_messages(stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let events = sse_events(&text);
    let types = event_types(&events);
    assert!(types.contains(&"message_start".to_string()), "{types:?}");
    assert!(
        types.contains(&"message_stop".to_string()),
        "final event w/o delimiter must be seen: {types:?}"
    );
    let text_out: String = events
        .iter()
        .filter_map(|e| e.pointer("/delta/text").and_then(|v| v.as_str()))
        .collect();
    assert_eq!(text_out, "hey");
    let first_path = upstream.requests.lock().unwrap()[0].0.clone();
    assert!(first_path.ends_with("/responses"), "{first_path:?}");
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn inspector_captures_client_and_upstream_sides_with_redaction() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "text/event-stream",
        body: "data: {\"id\":\"c1\",\"model\":\"gpt-test\",\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"
            .to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, Some("openai_chat"))).await;
    super::inspector::set_enabled(true);

    let (status, headers, text) = harness.post_messages_with_headers(stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let trace_id = headers
        .get(super::trace::TRACE_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap()
        .to_string();

    let entry = super::inspector::get(&trace_id).expect("inspector entry");
    let client_request = entry.client_request.expect("client request");
    assert!(client_request.body.contains("\"model\":\"claude-test\""));
    assert!(
        !format!("{:?}", client_request.headers).contains("client-key"),
        "x-api-key must be redacted"
    );
    let upstream_request = entry.upstream_request.expect("upstream request");
    assert!(upstream_request.url.unwrap().ends_with("/chat/completions"));
    assert!(!format!("{:?}", upstream_request.headers).contains("upstream-key"));
    assert!(entry
        .upstream_stream
        .expect("upstream stream")
        .body
        .contains("[DONE]"));
    let client_response = entry.client_response.expect("client response");
    assert_eq!(client_response.status, Some(200));
    assert!(client_response.body.contains("message_stop"));

    super::inspector::set_enabled(false);
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn error_before_first_token_fails_over_to_next_provider() {
    let failing = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "text/event-stream",
        body: concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m0\",\"model\":\"claude-test\",\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n",
            "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"busy\"}}\n\n"
        )
        .to_string(),
    })
    .await;
    let healthy = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "text/event-stream",
        body: concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"model\":\"claude-test\",\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"from-second\"}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
        )
        .to_string(),
    })
    .await;
    let mut first = claude_provider(&failing.url, None);
    first.id = "first".to_string();
    let mut second = claude_provider(&healthy.url, None);
    second.id = "second".to_string();
    let harness = Harness::start_with(vec![first, second], true).await;

    let (status, text) = harness.post_messages(stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("from-second"), "{text}");
    assert!(
        !text.contains("overloaded_error"),
        "pre-content error must not reach the client: {text}"
    );
    assert_eq!(failing.requests.lock().unwrap().len(), 1);
    assert_eq!(healthy.requests.lock().unwrap().len(), 1);
    harness.stop().await;
}

/// Raw TCP upstream that records each request head verbatim (to observe
/// header casing) and answers with a fixed Anthropic JSON message.
async fn spawn_raw_upstream() -> (String, Arc<Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let heads: Arc<Mutex<Vec<String>>> = Default::default();
    let recorded = heads.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let recorded = recorded.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    // read one request (head + content-length body)
                    let head_end = loop {
                        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break p + 4;
                        }
                        match sock.read(&mut tmp).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&tmp[..n]),
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                    let len = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    while buf.len() < head_end + len {
                        match sock.read(&mut tmp).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&tmp[..n]),
                        }
                    }
                    buf.drain(..head_end + len);
                    recorded.lock().unwrap().push(head);
                    let body = r#"{"id":"m","type":"message","role":"assistant","model":"claude-test","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    if sock.write_all(resp.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    (format!("http://{addr}"), heads)
}

#[tokio::test]
#[serial_test::serial]
async fn keep_alive_requests_keep_their_own_header_casing() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (url, heads) = spawn_raw_upstream().await;
    let harness = Harness::start(claude_provider(&url, None)).await;
    let addr = harness.base.trim_start_matches("http://").to_string();
    let mut sock = tokio::net::TcpStream::connect(&addr).await.unwrap();
    let body =
        r#"{"model":"claude-test","max_tokens":8,"messages":[{"role":"user","content":"hi"}]}"#;
    for case in ["X-Custom-Probe", "x-CUSTOM-probe"] {
        let req = format!(
            "POST /v1/messages HTTP/1.1\r\nHost: {addr}\r\n{case}: 1\r\nContent-Type: application/json\r\nAnthropic-Version: 2023-06-01\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        sock.write_all(req.as_bytes()).await.unwrap();
        // read the full response before sending the next request
        let mut resp = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            let n = sock.read(&mut tmp).await.unwrap();
            assert!(n > 0, "connection closed early");
            resp.extend_from_slice(&tmp[..n]);
            let text = String::from_utf8_lossy(&resp);
            if let Some(p) = text.find("\r\n\r\n") {
                let head = &text[..p];
                let len = head.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())?
                });
                match len {
                    Some(len) if resp.len() >= p + 4 + len => break,
                    None if text.ends_with("0\r\n\r\n") => break,
                    _ => {}
                }
            }
        }
    }
    let heads = heads.lock().unwrap().clone();
    assert_eq!(heads.len(), 2, "{heads:?}");
    assert!(heads[0].contains("X-Custom-Probe: 1"), "{}", heads[0]);
    assert!(
        heads[1].contains("x-CUSTOM-probe: 1"),
        "second request must keep its own casing: {}",
        heads[1]
    );
    harness.stop().await;
}

/// CCS-401: browser and DNS-rebinding requests never reach a handler.
#[tokio::test]
#[serial_test::serial]
async fn browser_and_foreign_host_requests_are_rejected() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: "{}".to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("{}/v1/messages", harness.base);
    let port = harness.base.rsplit(':').next().unwrap().to_string();
    let body = json!({"model": "claude-test", "max_tokens": 8, "messages": []}).to_string();

    let resp = client
        .post(&url)
        .header("origin", "https://evil.example")
        .header("content-type", "application/json")
        .body(body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);
    let value: Value = resp.json().await.unwrap();
    assert_eq!(value["type"], "error");
    assert_eq!(value["error"]["type"], "permission_error");

    let resp = client
        .post(&url)
        .header("host", format!("evil.example:{port}"))
        .header("content-type", "application/json")
        .body(body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);

    let resp = client
        .post(&url)
        .header("content-type", "text/plain")
        .body(body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 415);

    // GET routes are covered too.
    let resp = client
        .get(format!("{}/status", harness.base))
        .header("origin", "https://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);

    assert!(
        upstream.requests.lock().unwrap().is_empty(),
        "rejected requests must not be forwarded"
    );
    harness.stop().await;
}

/// CCS-402: a chunked body larger than the limit (no Content-Length, so the
/// up-front check cannot catch it) is rejected with 413 by the handler.
#[tokio::test]
#[serial_test::serial]
async fn oversized_chunked_body_is_rejected_with_413() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: "{}".to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let addr = harness.base.trim_start_matches("http://").to_string();
    let sock = tokio::net::TcpStream::connect(&addr).await.unwrap();
    let (mut reader, mut writer) = sock.into_split();

    const CHUNK: usize = 1024 * 1024;
    const TOTAL: usize = 201 * CHUNK;
    let head = format!(
        "POST /v1/messages HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n"
    );
    let writer_task = tokio::spawn(async move {
        writer.write_all(head.as_bytes()).await?;
        let chunk = vec![b' '; CHUNK];
        let mut sent = 0;
        while sent < TOTAL {
            writer
                .write_all(format!("{CHUNK:x}\r\n").as_bytes())
                .await?;
            writer.write_all(&chunk).await?;
            writer.write_all(b"\r\n").await?;
            sent += CHUNK;
        }
        writer.write_all(b"0\r\n\r\n").await?;
        Ok::<usize, std::io::Error>(sent)
    });

    let mut response = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_text = tokio::time::timeout(std::time::Duration::from_secs(120), async {
        loop {
            let n = reader.read(&mut tmp).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            response.extend_from_slice(&tmp[..n]);
            if response.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        String::from_utf8_lossy(&response).to_string()
    })
    .await
    .expect("proxy answers");
    assert!(head_text.starts_with("HTTP/1.1 413"), "{head_text}");
    writer_task.abort();
    assert!(
        upstream.requests.lock().unwrap().is_empty(),
        "oversized body must not be forwarded"
    );
    harness.stop().await;
}

/// CCS-508: a malformed client body is a 400 `invalid_request_error` in the
/// client's own protocol, not a retryable 500.
#[tokio::test]
#[serial_test::serial]
async fn malformed_json_body_is_a_400_in_the_client_protocol() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: "{}".to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = |path: &str| {
        client
            .post(format!("{}{path}", harness.base))
            .header("content-type", "application/json")
            .body("{\"model\": ")
            .send()
    };

    // Anthropic Messages
    let resp = post("/v1/messages").await.unwrap();
    assert_eq!(resp.status().as_u16(), 400);
    let value: Value = resp.json().await.unwrap();
    assert_eq!(value["type"], "error");
    assert_eq!(value["error"]["type"], "invalid_request_error");
    assert!(value["error"]["message"].as_str().unwrap().contains("JSON"));

    // OpenAI Chat Completions / Responses
    for path in [
        "/v1/chat/completions",
        "/v1/responses",
        "/v1/responses/compact",
    ] {
        let resp = post(path).await.unwrap();
        assert_eq!(resp.status().as_u16(), 400, "{path}");
        let value: Value = resp.json().await.unwrap();
        assert_eq!(value["error"]["type"], "invalid_request_error", "{path}");
        assert!(value["error"].get("param").is_some(), "{path}");
    }

    // Gemini
    let resp = post("/v1beta/models/gemini-test:generateContent")
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 400);
    let value: Value = resp.json().await.unwrap();
    assert_eq!(value["error"]["code"], 400);
    assert_eq!(value["error"]["status"], "INVALID_ARGUMENT");

    assert!(upstream.requests.lock().unwrap().is_empty());
    harness.stop().await;
}

/// Like [`spawn_upstream`], with extra response headers.
async fn spawn_upstream_with_headers(
    response: Canned,
    headers: &'static [(&'static str, &'static str)],
) -> MockUpstream {
    let requests: Arc<Mutex<Vec<(String, Value)>>> = Default::default();
    let recorded = requests.clone();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri, body: axum::body::Bytes| {
        let response = response.clone();
        let recorded = recorded.clone();
        async move {
            let parsed = serde_json::from_slice(&body).unwrap_or(Value::Null);
            recorded
                .lock()
                .unwrap()
                .push((uri.path().to_string(), parsed));
            let mut builder = axum::response::Response::builder()
                .status(response.status)
                .header("content-type", response.content_type);
            for (name, value) in headers {
                builder = builder.header(*name, *value);
            }
            builder.body(axum::body::Body::from(response.body)).unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    MockUpstream {
        url: format!("http://{addr}"),
        requests,
    }
}

/// CCS-507: rate-limit and request-id headers from an OpenAI upstream reach
/// a Claude Code client through the Chat→Anthropic stream bridge, both under
/// their own names and under the Anthropic equivalents.
#[tokio::test]
#[serial_test::serial]
async fn openai_rate_limit_headers_reach_claude_client_on_transformed_stream() {
    let upstream = spawn_upstream_with_headers(
        Canned {
            status: StatusCode::OK,
            content_type: "text/event-stream",
            body: "data: {\"id\":\"c1\",\"model\":\"gpt-test\",\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"
                .to_string(),
        },
        &[
            ("x-request-id", "req_upstream_1"),
            ("x-ratelimit-limit-requests", "500"),
            ("x-ratelimit-remaining-requests", "499"),
            ("x-ratelimit-remaining-tokens", "29000"),
            ("x-ratelimit-reset-requests", "120ms"),
            ("retry-after", "3"),
            ("x-internal-secret", "do-not-forward"),
        ],
    )
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, Some("openai_chat"))).await;

    let (status, headers, text) = harness.post_messages_with_headers(stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let get = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    assert_eq!(get("content-type"), Some("text/event-stream"));
    assert_eq!(get("x-ratelimit-remaining-requests"), Some("499"));
    assert_eq!(get("x-ratelimit-reset-requests"), Some("120ms"));
    assert_eq!(get("anthropic-ratelimit-requests-limit"), Some("500"));
    assert_eq!(get("anthropic-ratelimit-requests-remaining"), Some("499"));
    assert_eq!(get("anthropic-ratelimit-tokens-remaining"), Some("29000"));
    assert_eq!(get("retry-after"), Some("3"));
    assert_eq!(get("x-request-id"), Some("req_upstream_1"));
    assert_eq!(get("request-id"), Some("req_upstream_1"));
    assert_eq!(
        get("x-internal-secret"),
        None,
        "only the allowlist is copied"
    );
    assert!(text.contains("message_stop"), "{text}");
    harness.stop().await;
}

/// Upstream that sends SSE headers and `first` and then never sends another
/// byte (nor closes the stream).
async fn spawn_stalling_upstream(first: &'static str) -> String {
    use futures::StreamExt;
    let app = axum::Router::new().fallback(move || async move {
        let stream = futures::stream::once(async move {
            Ok::<_, std::io::Error>(axum::body::Bytes::from_static(first.as_bytes()))
        })
        .chain(futures::stream::pending());
        axum::response::Response::builder()
            .status(200)
            .header("content-type", "text/event-stream")
            .body(axum::body::Body::from_stream(stream))
            .unwrap()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// CCS-503: with auto-failover OFF (the default), a stream that stalls after
/// its first event is ended after the idle timeout with a proper SSE error
/// event instead of hanging the client forever.
#[tokio::test]
#[serial_test::serial]
async fn stalled_stream_ends_with_sse_error_after_idle_timeout() {
    let url = spawn_stalling_upstream(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_stall\",\"model\":\"claude-test\",\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n",
    )
    .await;
    let harness = Harness::start(claude_provider(&url, None)).await;
    let mut cfg = harness.db.get_proxy_config_for_app("claude").await.unwrap();
    assert!(!cfg.auto_failover_enabled);
    cfg.streaming_idle_timeout = 1;
    harness.db.update_proxy_config_for_app(cfg).await.unwrap();

    let started = std::time::Instant::now();
    let (status, text) = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        harness.post_messages(stream_request()),
    )
    .await
    .expect("stalled stream must terminate");
    assert_eq!(status, StatusCode::OK);
    assert!(started.elapsed() >= std::time::Duration::from_secs(1));
    let events = sse_events(&text);
    let types = event_types(&events);
    assert_eq!(types.first().map(String::as_str), Some("message_start"));
    let last = events.last().expect("events");
    assert_eq!(last["type"], "error", "{text}");
    assert_eq!(last["error"]["type"], "timeout_error", "{text}");
    harness.stop().await;
}

/// Upstream that answers 503 and then trickles its error body one byte at a
/// time, never finishing (slow-loris).
async fn spawn_slow_loris_503_upstream() -> String {
    use futures::StreamExt;
    let app = axum::Router::new().fallback(|| async {
        let stream = futures::stream::unfold((), |_| async {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            Some((
                Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"x")),
                (),
            ))
        })
        .boxed();
        axum::response::Response::builder()
            .status(503)
            .header("content-type", "text/plain")
            .body(axum::body::Body::from_stream(stream))
            .unwrap()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// CCS-502: a 503 whose body trickles in forever must not block failover; the
/// error body read gives up after the configured (first-byte) timeout.
#[tokio::test]
#[serial_test::serial]
async fn slow_loris_error_body_fails_over_within_timeout() {
    let slow = spawn_slow_loris_503_upstream().await;
    let healthy = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json!({
            "id": "msg_after_failover",
            "type": "message",
            "role": "assistant",
            "model": "claude-test",
            "content": [{"type": "text", "text": "from-second"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 1, "output_tokens": 1}
        })
        .to_string(),
    })
    .await;
    let mut first = claude_provider(&slow, None);
    first.id = "slow".to_string();
    let mut second = claude_provider(&healthy.url, None);
    second.id = "healthy".to_string();
    let harness = Harness::start_with(vec![first, second], true).await;
    let mut cfg = harness.db.get_proxy_config_for_app("claude").await.unwrap();
    cfg.streaming_first_byte_timeout = 2;
    harness.db.update_proxy_config_for_app(cfg).await.unwrap();

    let mut body = stream_request();
    body["stream"] = json!(false);
    let started = std::time::Instant::now();
    let (status, text) = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        harness.post_messages(body),
    )
    .await
    .expect("failover must not wait for the trickling body");
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("from-second"), "{text}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(8),
        "took {:?}",
        started.elapsed()
    );
    assert_eq!(healthy.requests.lock().unwrap().len(), 1);
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-505: one usage-logging path — TTFT for every bridge direction and one
// missing-usage policy for passthrough and transformed streams.
// ---------------------------------------------------------------------------

fn ttft_samples() -> u64 {
    super::metrics::global()
        .snapshot()
        .ttfb_histogram
        .iter()
        .map(|(_, count)| count)
        .sum()
}

/// `(first_token_ms, usage_missing, is_streaming)` of the newest usage row.
async fn wait_for_usage_row(db: &Database) -> (Option<i64>, i64, i64) {
    for _ in 0..100 {
        let row = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT first_token_ms, usage_missing, is_streaming FROM proxy_request_logs
                 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok()
        };
        if let Some(row) = row {
            return row;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("no usage row written");
}

fn codex_provider(upstream: &str, api_format: &str) -> Provider {
    let mut provider = Provider::with_id(
        "e2e-codex".to_string(),
        "E2E Codex".to_string(),
        json!({
            "base_url": upstream,
            "api_key": "upstream-key"
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        api_format: Some(api_format.to_string()),
        ..Default::default()
    });
    provider
}

impl Harness {
    async fn post_responses(&self, body: Value) -> (StatusCode, String) {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp = client
            .post(format!("{}/v1/responses", self.base))
            .header("authorization", "Bearer client-key")
            .json(&body)
            .send()
            .await
            .expect("request to proxy");
        let status = StatusCode::from_u16(resp.status().as_u16()).unwrap();
        (status, resp.text().await.unwrap_or_default())
    }
}

const ANTHROPIC_SSE: &str = concat!(
    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_ttft\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"usage\":{\"input_tokens\":3,\"output_tokens\":0}}}\n\n",
    "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\n",
    "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
    "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":1}}\n\n",
    "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
);

const CHAT_SSE: &str = concat!(
    "data: {\"id\":\"chatcmpl-ttft\",\"model\":\"gpt-test\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"hi\"},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-ttft\",\"model\":\"gpt-test\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":1,\"total_tokens\":4}}\n\n",
    "data: [DONE]\n\n"
);

const RESPONSES_SSE: &str = concat!(
    "event: response.created\n",
    "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_ttft\",\"model\":\"gpt-test\"}}\n\n",
    "event: response.output_text.delta\n",
    "data: {\"type\":\"response.output_text.delta\",\"output_index\":0,\"content_index\":0,\"delta\":\"hey\"}\n\n",
    "event: response.completed\n",
    "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_ttft\",\"status\":\"completed\",\"model\":\"gpt-test\",\"usage\":{\"input_tokens\":4,\"output_tokens\":1}}}\n\n"
);

const GEMINI_SSE: &str = concat!(
    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hi\"}],\"role\":\"model\"},\"index\":0}],\"modelVersion\":\"gemini-test\"}\n\n",
    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"!\"}],\"role\":\"model\"},\"finishReason\":\"STOP\",\"index\":0}],\"usageMetadata\":{\"promptTokenCount\":3,\"candidatesTokenCount\":1,\"totalTokenCount\":4},\"modelVersion\":\"gemini-test\"}\n\n"
);

async fn sse_upstream(body: &str) -> MockUpstream {
    spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "text/event-stream",
        body: body.to_string(),
    })
    .await
}

/// Runs one streaming request in `direction` and checks that it fed the TTFT
/// histogram and wrote a streaming row carrying `first_token_ms`.
async fn assert_ttft_recorded(direction: &str, harness: Harness, codex_client: bool) {
    let before = ttft_samples();
    let (status, text) = if codex_client {
        harness
            .post_responses(json!({"model": "gpt-test", "input": "hi", "stream": true}))
            .await
    } else {
        harness.post_messages(stream_request()).await
    };
    assert_eq!(status, StatusCode::OK, "{direction}: {text}");
    let (first_token_ms, usage_missing, is_streaming) = wait_for_usage_row(&harness.db).await;
    assert!(first_token_ms.is_some(), "{direction}: row without TTFT");
    assert_eq!(usage_missing, 0, "{direction}");
    assert_eq!(is_streaming, 1, "{direction}");
    assert!(
        ttft_samples() > before,
        "{direction}: TTFT histogram not fed"
    );
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn ttft_recorded_for_anthropic_passthrough() {
    let upstream = sse_upstream(ANTHROPIC_SSE).await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    assert_ttft_recorded("anthropic passthrough", harness, false).await;
}

#[tokio::test]
#[serial_test::serial]
async fn ttft_recorded_for_anthropic_to_chat_bridge() {
    let upstream = sse_upstream(CHAT_SSE).await;
    let harness = Harness::start(claude_provider(&upstream.url, Some("openai_chat"))).await;
    assert_ttft_recorded("anthropic -> chat", harness, false).await;
}

#[tokio::test]
#[serial_test::serial]
async fn ttft_recorded_for_anthropic_to_responses_bridge() {
    let upstream = sse_upstream(RESPONSES_SSE).await;
    let harness = Harness::start(claude_provider(&upstream.url, Some("openai_responses"))).await;
    assert_ttft_recorded("anthropic -> responses", harness, false).await;
}

#[tokio::test]
#[serial_test::serial]
async fn ttft_recorded_for_anthropic_to_gemini_bridge() {
    let upstream = sse_upstream(GEMINI_SSE).await;
    let harness = Harness::start(claude_provider(&upstream.url, Some("gemini_native"))).await;
    assert_ttft_recorded("anthropic -> gemini", harness, false).await;
}

#[tokio::test]
#[serial_test::serial]
async fn ttft_recorded_for_responses_to_chat_bridge() {
    let upstream = sse_upstream(CHAT_SSE).await;
    let harness = Harness::start_app_with(
        "codex",
        vec![codex_provider(&upstream.url, "openai_chat")],
        false,
    )
    .await;
    assert_ttft_recorded("responses -> chat", harness, true).await;
}

#[tokio::test]
#[serial_test::serial]
async fn ttft_recorded_for_responses_to_anthropic_bridge() {
    let upstream = sse_upstream(ANTHROPIC_SSE).await;
    let harness = Harness::start_app_with(
        "codex",
        vec![codex_provider(&upstream.url, "anthropic")],
        false,
    )
    .await;
    assert_ttft_recorded("responses -> anthropic", harness, true).await;
}

#[tokio::test]
#[serial_test::serial]
async fn ttft_recorded_for_responses_passthrough() {
    let upstream = sse_upstream(RESPONSES_SSE).await;
    let harness = Harness::start_app_with(
        "codex",
        vec![codex_provider(&upstream.url, "openai_responses")],
        false,
    )
    .await;
    assert_ttft_recorded("responses passthrough", harness, true).await;
}

/// Streams without usage: passthrough and bridged streams both write exactly
/// one row, flagged `usage_missing`.
#[tokio::test]
#[serial_test::serial]
async fn missing_usage_policy_is_the_same_for_passthrough_and_bridged_streams() {
    let no_usage_anthropic = concat!(
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"x\"}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    let no_usage_chat = concat!(
        "data: {\"id\":\"chatcmpl-nu\",\"model\":\"gpt-test\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\"},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    for (label, body, api_format) in [
        ("passthrough", no_usage_anthropic, None),
        ("bridged", no_usage_chat, Some("openai_chat")),
    ] {
        let upstream = sse_upstream(body).await;
        let harness = Harness::start(claude_provider(&upstream.url, api_format)).await;
        let (status, text) = harness.post_messages(stream_request()).await;
        assert_eq!(status, StatusCode::OK, "{label}: {text}");
        let (_, usage_missing, _) = wait_for_usage_row(&harness.db).await;
        assert_eq!(usage_missing, 1, "{label}");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let rows: i64 = harness
            .db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1, "{label}: one row per request");
        harness.stop().await;
    }
}

// ---------------------------------------------------------------------------
// CCS-512: routing snapshot, batched writer
// ---------------------------------------------------------------------------

fn json_upstream_body() -> Canned {
    Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json!({
            "id": "m-snap",
            "type": "message",
            "role": "assistant",
            "model": "model-a",
            "content": [{"type": "text", "text": "ok"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 2, "output_tokens": 1}
        })
        .to_string(),
    }
}

fn non_stream_request() -> Value {
    let mut body = stream_request();
    body["stream"] = json!(false);
    body
}

/// Waits (without touching the database) until the writer stored `rows`.
async fn wait_for_written_rows(harness: &Harness, rows: u64) {
    let writer = harness.server.provider_router();
    for _ in 0..200 {
        if writer.writer().rows_written() >= rows {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!(
        "writer stored {} rows, expected {rows}",
        writer.writer().rows_written()
    );
}

/// CCS-512 AC: once the routing snapshot is warm, a proxied request — routing,
/// forwarding, usage pricing and logging — makes no database call on the
/// request path (the batched writer's thread is not the request path).
#[tokio::test]
#[serial_test::serial]
async fn warm_snapshot_request_path_makes_no_database_calls() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let upstream = spawn_upstream(json_upstream_body()).await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;

    // Warm-up request: builds the snapshot and the breaker.
    let (status, text) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    wait_for_written_rows(&harness, 1).await;
    harness.server.provider_router().writer().flush().await;

    let before = harness.db.conn.calls();
    for _ in 0..5 {
        let (status, text) = harness.post_messages(non_stream_request()).await;
        assert_eq!(status, StatusCode::OK, "{text}");
    }
    wait_for_written_rows(&harness, 6).await;
    harness.server.provider_router().writer().flush().await;
    let after = harness.db.conn.calls();
    assert_eq!(
        after - before,
        0,
        "request path touched the database {} times",
        after - before
    );
    harness.stop().await;
}

fn p99(mut samples: Vec<std::time::Duration>) -> std::time::Duration {
    samples.sort();
    let idx = ((samples.len() as f64) * 0.99).ceil() as usize - 1;
    samples[idx.min(samples.len() - 1)]
}

async fn time_requests(harness: &Harness, n: usize) -> Vec<std::time::Duration> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut samples = Vec::with_capacity(n);
    for _ in 0..n {
        let started = std::time::Instant::now();
        let (status, text) = harness.post_messages(non_stream_request()).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        samples.push(started.elapsed());
    }
    samples
}

/// CCS-512 AC (benchmark): p99 proxy overhead stays the same while a long
/// dashboard query occupies the database. The "query" holds the main
/// connection for the whole measurement — the worst case of the old design,
/// where every request waited behind it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn p99_overhead_unchanged_while_dashboard_query_holds_the_database() {
    let upstream = spawn_upstream(json_upstream_body()).await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    // Warm the snapshot, connection pool and breaker.
    time_requests(&harness, 5).await;
    let baseline = p99(time_requests(&harness, 60).await);

    let (locked_tx, locked_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let db = harness.db.clone();
    let holder = std::thread::spawn(move || {
        let _busy = db.conn.lock().unwrap();
        locked_tx.send(()).unwrap();
        let _ = release_rx.recv_timeout(std::time::Duration::from_secs(30));
    });
    locked_rx.recv().unwrap();
    let loaded = p99(time_requests(&harness, 60).await);
    release_tx.send(()).unwrap();
    holder.join().unwrap();

    eprintln!("CCS-512 benchmark: p99 baseline {baseline:?}, p99 under dashboard load {loaded:?}");
    assert!(
        loaded <= baseline * 3 + std::time::Duration::from_millis(500),
        "p99 under load {loaded:?} vs baseline {baseline:?}"
    );
    // The usage rows queued while the database was busy are written after.
    wait_for_written_rows(&harness, 125).await;
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-704: rate-limit-aware cooldowns
// ---------------------------------------------------------------------------

fn rate_limited_body() -> Canned {
    Canned {
        status: StatusCode::TOO_MANY_REQUESTS,
        content_type: "application/json",
        body:
            json!({"type": "error", "error": {"type": "rate_limit_error", "message": "slow down"}})
                .to_string(),
    }
}

fn named_provider(upstream: &str, id: &str) -> Provider {
    let mut p = claude_provider(upstream, None);
    p.id = id.to_string();
    p.name = id.to_uppercase();
    p
}

/// CCS-704 AC: a 429 with `retry-after: 30` puts the provider in a 30 s
/// cooldown — the next request skips it — and the breaker is untouched. The
/// routing journal explains both decisions.
#[tokio::test]
#[serial_test::serial]
async fn retry_after_429_skips_provider_for_the_cooldown_and_leaves_breaker_alone() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let limited = spawn_upstream_with_headers(rate_limited_body(), &[("retry-after", "30")]).await;
    let healthy = spawn_upstream(json_upstream_body()).await;
    let harness = Harness::start_with(
        vec![
            named_provider(&limited.url, "a"),
            named_provider(&healthy.url, "b"),
        ],
        true,
    )
    .await;

    let (status, text) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::OK, "first request fails over: {text}");
    let (status, text) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(
        limited.requests.lock().unwrap().len(),
        1,
        "provider A is skipped during its cooldown"
    );
    assert_eq!(healthy.requests.lock().unwrap().len(), 2);

    let router = harness.server.provider_router();
    let cooldowns = router.list_cooldowns("claude");
    assert_eq!(cooldowns.len(), 1);
    assert_eq!(cooldowns[0].provider_id, "a");
    assert!(
        (28..=30).contains(&cooldowns[0].remaining_secs),
        "{cooldowns:?}"
    );
    assert_eq!(cooldowns[0].source, "retry-after: 30");
    let stats = harness
        .server
        .get_circuit_breaker_stats("a", "claude")
        .await
        .expect("breaker exists");
    assert_eq!(stats.failed_requests, 0, "429 is not a breaker failure");
    assert_eq!(
        stats.state,
        super::circuit_breaker::CircuitState::Closed,
        "{stats:?}"
    );

    let journal = super::routing::decision::journal().recent(Some("claude"), 2);
    assert!(
        journal[0].explanation.contains("skipped A: cooldown")
            && journal[0].explanation.contains("retry-after: 30")
            && journal[0].explanation.starts_with("routed to B"),
        "{}",
        journal[0].explanation
    );
    assert!(
        journal[1].explanation.contains("A rate limited (429)"),
        "{}",
        journal[1].explanation
    );
    harness.stop().await;
}

/// CCS-704: with failover off, a rate-limited current provider is not
/// hammered — requests during its cooldown are answered locally with 429
/// and a `Retry-After`.
#[tokio::test]
#[serial_test::serial]
async fn rate_limited_single_provider_answers_locally_during_cooldown() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let limited = spawn_upstream_with_headers(rate_limited_body(), &[("retry-after", "20")]).await;
    let harness = Harness::start(claude_provider(&limited.url, None)).await;

    let (status, _) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, headers, text) = harness
        .post_messages_with_headers(non_stream_request())
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{text}");
    let retry_after: u64 = headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .expect("retry-after header");
    assert!((18..=20).contains(&retry_after), "{retry_after}");
    assert!(text.contains("rate limited"), "{text}");
    assert_eq!(limited.requests.lock().unwrap().len(), 1);
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-702: model routing rules & aliases
// ---------------------------------------------------------------------------

/// CCS-702 AC (e2e): two requests with different models hit different
/// upstreams; the rule's outbound model and an alias reach the upstream.
#[tokio::test]
#[serial_test::serial]
async fn requests_with_different_models_hit_different_upstreams() {
    use super::routing::policy::RoutingPolicy;
    use super::routing::rules::{ModelAlias, RoutingRule, RuleMatch};
    let _ = rustls::crypto::ring::default_provider().install_default();
    let big = spawn_upstream(json_upstream_body()).await;
    let small = spawn_upstream(json_upstream_body()).await;
    let harness = Harness::start(named_provider(&big.url, "big")).await;
    harness
        .db
        .save_provider("claude", &named_provider(&small.url, "small"))
        .unwrap();
    let rule = |name: &str, pattern: &str, provider: &str, model: Option<&str>| RoutingRule {
        name: name.into(),
        enabled: true,
        when: RuleMatch {
            model: Some(pattern.into()),
            ..Default::default()
        },
        providers: vec![provider.into()],
        model: model.map(str::to_string),
        api_format: None,
        strategy: None,
        priority: None,
    };
    let mut policy = RoutingPolicy::default();
    let app = policy.apps.entry("claude".into()).or_default();
    app.rules = vec![
        rule("large models", "*-large", "big", None),
        rule("small models", "*-small", "small", Some("model-tiny")),
    ];
    app.aliases = vec![ModelAlias {
        alias: "quick".into(),
        model: "model-small".into(),
    }];
    policy.save(&harness.db).unwrap();

    let mut body = non_stream_request();
    body["model"] = json!("model-large");
    let (status, text) = harness.post_messages(body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    body["model"] = json!("quick");
    let (status, text) = harness.post_messages(body).await;
    assert_eq!(status, StatusCode::OK, "{text}");

    let big_requests = big.requests.lock().unwrap().clone();
    let small_requests = small.requests.lock().unwrap().clone();
    assert_eq!(big_requests.len(), 1);
    assert_eq!(small_requests.len(), 1);
    assert_eq!(big_requests[0].1["model"], "model-large");
    assert_eq!(
        small_requests[0].1["model"], "model-tiny",
        "the rule's outbound model is sent"
    );
    let journal = super::routing::decision::journal().recent(Some("claude"), 1);
    assert!(
        journal[0]
            .explanation
            .starts_with("routed to SMALL because rule 2 'small models'"),
        "{}",
        journal[0].explanation
    );
    harness.stop().await;
}

/// CCS-702: a rule's api_format bridges the request for that rule only.
#[tokio::test]
#[serial_test::serial]
async fn rule_api_format_bridges_to_the_chat_endpoint() {
    use super::routing::policy::RoutingPolicy;
    use super::routing::rules::{RoutingRule, RuleMatch};
    let _ = rustls::crypto::ring::default_provider().install_default();
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json!({
            "id": "c1",
            "object": "chat.completion",
            "model": "model-chat",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "bridged"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 2, "completion_tokens": 1, "total_tokens": 3}
        })
        .to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let mut policy = RoutingPolicy::default();
    policy.apps.entry("claude".into()).or_default().rules = vec![RoutingRule {
        name: "chat".into(),
        enabled: true,
        when: RuleMatch {
            model: Some("model-chat".into()),
            ..Default::default()
        },
        providers: vec![],
        model: None,
        api_format: Some(super::kinds::ApiFormat::OpenaiChat),
        strategy: None,
        priority: None,
    }];
    policy.save(&harness.db).unwrap();

    let mut body = non_stream_request();
    body["model"] = json!("model-chat");
    let (status, text) = harness.post_messages(body).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["content"][0]["text"], "bridged", "{text}");
    let path = upstream.requests.lock().unwrap()[0].0.clone();
    assert!(path.ends_with("/chat/completions"), "{path}");
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-706: configurable retry policy
// ---------------------------------------------------------------------------

fn error_body(status: StatusCode) -> Canned {
    Canned {
        status,
        content_type: "application/json",
        body: json!({"type": "error", "error": {"type": "api_error", "message": "nope"}})
            .to_string(),
    }
}

fn save_retry_policy(db: &Database, retry: super::routing::retry_policy::RetryPolicy) {
    let mut policy = super::routing::policy::RoutingPolicy::default();
    policy.apps.entry("claude".into()).or_default().retry = retry;
    policy.save(db).unwrap();
}

async fn two_provider_harness(first: &MockUpstream, second: &MockUpstream) -> Harness {
    Harness::start_with(
        vec![
            named_provider(&first.url, "a"),
            named_provider(&second.url, "b"),
        ],
        true,
    )
    .await
}

/// CCS-706: a `retryOn` status is retried on the same provider (with
/// backoff) before failing over; the journal shows each retry.
#[tokio::test]
#[serial_test::serial]
async fn retry_on_status_retries_same_provider_then_fails_over() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let flaky = spawn_upstream(error_body(StatusCode::SERVICE_UNAVAILABLE)).await;
    let healthy = spawn_upstream(json_upstream_body()).await;
    let harness = two_provider_harness(&flaky, &healthy).await;
    save_retry_policy(
        &harness.db,
        super::routing::retry_policy::RetryPolicy {
            same_provider_retries: 2,
            backoff_base_ms: 10,
            backoff_max_ms: 20,
            ..Default::default()
        },
    );
    let (status, text) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(flaky.requests.lock().unwrap().len(), 3, "1 try + 2 retries");
    assert_eq!(healthy.requests.lock().unwrap().len(), 1);
    let journal = super::routing::decision::journal().recent(Some("claude"), 1);
    let text = &journal[0].explanation;
    assert!(
        text.contains("A failed: HTTP 503 (retry 1/2")
            && text.contains("(retry 2/2")
            && text.ends_with("A failed: HTTP 503")
            && text.starts_with("routed to B"),
        "{text}"
    );
    harness.stop().await;
}

/// CCS-706: statuses outside `retryOn` fail over at once (default bucket).
#[tokio::test]
#[serial_test::serial]
async fn status_outside_retry_on_fails_over_without_same_provider_retry() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let broken = spawn_upstream(error_body(StatusCode::INTERNAL_SERVER_ERROR)).await;
    let healthy = spawn_upstream(json_upstream_body()).await;
    let harness = two_provider_harness(&broken, &healthy).await;
    save_retry_policy(
        &harness.db,
        super::routing::retry_policy::RetryPolicy {
            same_provider_retries: 3,
            backoff_base_ms: 10,
            ..Default::default()
        },
    );
    let (status, text) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(broken.requests.lock().unwrap().len(), 1);
    assert_eq!(healthy.requests.lock().unwrap().len(), 1);
    harness.stop().await;
}

/// CCS-706: `neverRetry` statuses end the request — no retry, no failover.
#[tokio::test]
#[serial_test::serial]
async fn never_retry_status_returns_without_failover() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let denied = spawn_upstream(error_body(StatusCode::UNAUTHORIZED)).await;
    let healthy = spawn_upstream(json_upstream_body()).await;
    let harness = two_provider_harness(&denied, &healthy).await;
    save_retry_policy(
        &harness.db,
        super::routing::retry_policy::RetryPolicy {
            same_provider_retries: 2,
            never_retry: vec![401, 403],
            ..Default::default()
        },
    );
    let (status, _) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(denied.requests.lock().unwrap().len(), 1);
    assert_eq!(healthy.requests.lock().unwrap().len(), 0);
    let stats = harness
        .server
        .get_circuit_breaker_stats("a", "claude")
        .await;
    assert_eq!(
        stats.map(|s| s.failed_requests).unwrap_or(0),
        0,
        "a never-retry status is the client's problem, not the provider's"
    );
    harness.stop().await;
}

/// CCS-706: connect errors are their own bucket.
#[tokio::test]
#[serial_test::serial]
async fn connect_error_bucket_retries_unreachable_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let healthy = spawn_upstream(json_upstream_body()).await;
    let harness = Harness::start_with(
        vec![
            named_provider("http://127.0.0.1:1", "a"),
            named_provider(&healthy.url, "b"),
        ],
        true,
    )
    .await;
    save_retry_policy(
        &harness.db,
        super::routing::retry_policy::RetryPolicy {
            same_provider_retries: 1,
            backoff_base_ms: 10,
            ..Default::default()
        },
    );
    let (status, text) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let journal = super::routing::decision::journal().recent(Some("claude"), 1);
    assert!(
        journal[0]
            .explanation
            .contains("A failed: connection failed (retry 1/1"),
        "{}",
        journal[0].explanation
    );
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-714: upstream quota headers
// ---------------------------------------------------------------------------

/// CCS-714: a successful answer whose quota window is used up
/// (`x-ratelimit-remaining-requests: 0`) demotes its provider until the
/// announced reset — the next request starts with the other provider.
#[tokio::test]
#[serial_test::serial]
async fn exhausted_quota_headers_demote_provider_for_the_next_request() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let exhausted = spawn_upstream_with_headers(
        json_upstream_body(),
        &[
            ("x-ratelimit-remaining-requests", "0"),
            ("x-ratelimit-reset-requests", "45s"),
        ],
    )
    .await;
    let other = spawn_upstream(json_upstream_body()).await;
    let harness = two_provider_harness(&exhausted, &other).await;

    let (status, text) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let (status, text) = harness.post_messages(non_stream_request()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(exhausted.requests.lock().unwrap().len(), 1);
    assert_eq!(other.requests.lock().unwrap().len(), 1);
    let journal = super::routing::decision::journal().recent(Some("claude"), 1);
    assert!(
        journal[0].explanation.starts_with("routed to B")
            && journal[0]
                .explanation
                .contains("demoted A: quota exhausted"),
        "{}",
        journal[0].explanation
    );
    let headers = harness
        .server
        .provider_router()
        .rate_limit_headers("claude");
    assert_eq!(headers[0].provider_id, "a");
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-513: one prepared body per format
// ---------------------------------------------------------------------------

/// CCS-513: a body prepared for provider A and reused for provider B is
/// exactly what B receives when it is tried alone.
#[tokio::test]
#[serial_test::serial]
async fn shared_prepared_body_equals_a_fresh_preparation() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut body = non_stream_request();
    body["thinking"] = json!({"type": "enabled", "budget_tokens": 1024});
    body["metadata"] = json!({"user_id": "u"});

    let failing = spawn_upstream(error_body(StatusCode::SERVICE_UNAVAILABLE)).await;
    let shared = spawn_upstream(json_upstream_body()).await;
    let harness = two_provider_harness(&failing, &shared).await;
    let (status, text) = harness.post_messages(body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    harness.stop().await;

    let alone = spawn_upstream(json_upstream_body()).await;
    let harness = Harness::start(named_provider(&alone.url, "b")).await;
    let (status, text) = harness.post_messages(body).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    harness.stop().await;

    let via_cache = shared.requests.lock().unwrap()[0].1.clone();
    let fresh = alone.requests.lock().unwrap()[0].1.clone();
    assert_eq!(via_cache, fresh);
    assert_eq!(failing.requests.lock().unwrap()[0].1, fresh);
}
/// CCS-917 / CCS-1308: inbound key enforcement.
mod inbound_keys;
/// CCS-707–711: metrics, tracing, count_tokens, prompt caching, inbound keys.
mod observability;
