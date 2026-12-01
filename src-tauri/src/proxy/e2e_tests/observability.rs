//! End-to-end tests of the observability and access features of the proxy:
//! Prometheus metrics (CCS-707), OTLP trace export (CCS-708), token
//! counting (CCS-709), prompt caching (CCS-710), inbound API keys (CCS-711).

use super::*;

fn update_settings(f: impl FnOnce(&mut crate::settings::AppSettings)) {
    let mut settings = crate::settings::get_settings();
    f(&mut settings);
    crate::settings::update_settings(settings).expect("update settings");
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn json_upstream_body() -> String {
    json!({
        "id": "msg_metrics",
        "type": "message",
        "role": "assistant",
        "model": "metrics-model",
        "content": [{"type": "text", "text": "ok"}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 11, "output_tokens": 7, "cache_read_input_tokens": 5}
    })
    .to_string()
}

fn non_stream_request(model: &str) -> Value {
    json!({
        "model": model,
        "max_tokens": 16,
        "messages": [{"role": "user", "content": "hi"}]
    })
}

#[tokio::test]
#[serial_test::serial]
async fn metrics_endpoint_is_opt_in_labelled_and_valid() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json_upstream_body(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;

    // Disabled by default.
    let resp = client()
        .get(format!("{}/metrics", harness.base))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 404);

    update_settings(|s| s.proxy_metrics_enabled = true);
    let (status, text) = harness
        .post_messages(non_stream_request("metrics-model"))
        .await;
    assert_eq!(status, StatusCode::OK, "{text}");

    // The series is recorded when the response has been processed.
    let mut body = String::new();
    for _ in 0..50 {
        let resp = client()
            .get(format!("{}/metrics", harness.base))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        assert_eq!(
            resp.headers()["content-type"],
            super::super::metrics::prometheus::CONTENT_TYPE
        );
        body = resp.text().await.unwrap();
        if body.contains("model=\"metrics-model\"") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    super::super::metrics::prometheus::tests::validate_exposition(&body)
        .unwrap_or_else(|e| panic!("{e}\n{body}"));
    assert!(
        body.contains(
            "ccswitch_requests_total{app=\"claude\",provider=\"e2e\",model=\"metrics-model\",status=\"2xx\"}"
        ),
        "{body}"
    );
    assert!(
        body.contains(
            "ccswitch_tokens_total{app=\"claude\",provider=\"e2e\",model=\"metrics-model\",type=\"output\"}"
        ),
        "{body}"
    );
    assert!(
        body.contains("ccswitch_provider_info{app=\"claude\",provider=\"e2e\",name=\"E2E\"} 1"),
        "{body}"
    );
    // CCS-1313: the routing families are part of the scrape.
    for (name, kind) in [
        ("ccswitch_budget_spent_usd", "gauge"),
        ("ccswitch_budget_limit_usd", "gauge"),
        ("ccswitch_provider_inflight", "gauge"),
        ("ccswitch_provider_queue_rejected_total", "counter"),
        ("ccswitch_provider_quota_demoted", "gauge"),
        ("ccswitch_shadow_similarity", "gauge"),
        ("ccswitch_shadow_cost_usd_total", "counter"),
        ("ccswitch_inbound_key_spend_usd", "gauge"),
    ] {
        assert!(
            body.contains(&format!("# TYPE {name} {kind}\n")),
            "{name}\n{body}"
        );
    }
    assert!(
        body.contains("ccswitch_budget_spent_usd{scope=\"global\",period=\"daily\"}"),
        "{body}"
    );

    update_settings(|s| s.proxy_metrics_enabled = false);
    harness.stop().await;
}

/// CCS-1002 AC: an upstream 429 with `retry-after: 30` is exported from the
/// cooldown registry: the gauge is 1 with `kind="rate_limited"` and the
/// remaining time is at most 30 s.
#[tokio::test]
#[serial_test::serial]
async fn rate_limit_cooldown_is_exported_with_its_kind() {
    let upstream = spawn_upstream_with_headers(
        Canned {
            status: StatusCode::TOO_MANY_REQUESTS,
            content_type: "application/json",
            body:
                json!({"type": "error", "error": {"type": "rate_limit_error", "message": "slow"}})
                    .to_string(),
        },
        &[("retry-after", "30")],
    )
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    update_settings(|s| s.proxy_metrics_enabled = true);
    let (status, _) = harness
        .post_messages(non_stream_request("metrics-model"))
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    let body = client()
        .get(format!("{}/metrics", harness.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    super::super::metrics::prometheus::tests::validate_exposition(&body)
        .unwrap_or_else(|e| panic!("{e}\n{body}"));
    assert!(
        body.contains(
            "ccswitch_provider_cooldown{app=\"claude\",provider=\"e2e\",kind=\"rate_limited\"} 1"
        ),
        "{body}"
    );
    let remaining: u64 = body
        .lines()
        .find_map(|l| {
            l.strip_prefix(
                "ccswitch_provider_cooldown_remaining_seconds{app=\"claude\",provider=\"e2e\",kind=\"rate_limited\"} ",
            )
        })
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("remaining seconds sample\n{body}"));
    assert!((1..=30).contains(&remaining), "{remaining}");

    update_settings(|s| s.proxy_metrics_enabled = false);
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-708: OTLP/HTTP export to a local collector stub
// ---------------------------------------------------------------------------

/// A stand-in OTLP collector: records every `POST /v1/traces` body.
async fn spawn_collector() -> (String, Arc<Mutex<Vec<Value>>>) {
    let received: Arc<Mutex<Vec<Value>>> = Default::default();
    let sink = received.clone();
    let app = axum::Router::new().route(
        "/v1/traces",
        axum::routing::post(move |headers: http::HeaderMap, body: axum::body::Bytes| {
            let sink = sink.clone();
            async move {
                // CCS-913: the exporter gzips its bodies.
                let gzipped = headers
                    .get("content-encoding")
                    .is_some_and(|v| v.as_bytes() == b"gzip");
                let mut json = Vec::new();
                if gzipped {
                    let _ = std::io::Read::read_to_end(
                        &mut flate2::read::GzDecoder::new(&body[..]),
                        &mut json,
                    );
                } else {
                    json = body.to_vec();
                }
                sink.lock()
                    .unwrap()
                    .push(serde_json::from_slice(&json).unwrap_or(Value::Null));
                axum::Json(json!({}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), received)
}

fn exported_spans(received: &Mutex<Vec<Value>>) -> Vec<Value> {
    received
        .lock()
        .unwrap()
        .iter()
        .flat_map(|req| {
            req["resourceSpans"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .flat_map(|rs| rs["scopeSpans"].as_array().cloned().unwrap_or_default())
                .flat_map(|ss| ss["spans"].as_array().cloned().unwrap_or_default())
        })
        .collect()
}

fn attr<'a>(span: &'a Value, key: &str) -> Option<&'a Value> {
    span["attributes"]
        .as_array()?
        .iter()
        .find(|a| a["key"] == key)
        .map(|a| &a["value"])
}

async fn wait_for_spans(
    received: &Mutex<Vec<Value>>,
    trace_id: Option<&str>,
    n: usize,
) -> Vec<Value> {
    for _ in 0..100 {
        let spans: Vec<Value> = exported_spans(received)
            .into_iter()
            .filter(|s| trace_id.is_none_or(|t| s["traceId"] == t))
            .collect();
        if spans.len() >= n {
            return spans;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!(
        "collector did not receive {n} spans: {:?}",
        received.lock().unwrap()
    );
}

#[tokio::test]
#[serial_test::serial]
async fn otlp_export_has_request_and_attempt_spans_without_prompts() {
    let failing = spawn_upstream(Canned {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        content_type: "application/json",
        body: json!({"type": "error", "error": {"type": "api_error", "message": "down"}})
            .to_string(),
    })
    .await;
    let healthy = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json_upstream_body(),
    })
    .await;
    let mut first = claude_provider(&failing.url, None);
    first.id = "first".into();
    first.name = "First".into();
    let mut second = claude_provider(&healthy.url, None);
    second.id = "second".into();
    second.name = "Second".into();
    let harness = Harness::start_with(vec![first, second], true).await;
    let (collector, received) = spawn_collector().await;
    update_settings(|s| {
        s.proxy_otel_enabled = true;
        s.proxy_otel_endpoint = Some(collector.clone());
        s.proxy_otel_capture_content = false;
    });

    let secret = "secret-prompt-text-708";
    let body = json!({
        "model": "otel-model",
        "max_tokens": 16,
        "system": "secret-system-708",
        "messages": [{"role": "user", "content": secret}]
    });
    let (status, text) = harness.post_messages(body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{text}");

    let spans = wait_for_spans(&received, None, 3).await;
    let request = spans.iter().find(|s| s["kind"] == 2).expect("request span");
    assert_eq!(request["name"], "chat otel-model");
    assert_eq!(
        attr(request, "gen_ai.request.model"),
        Some(&json!({"stringValue": "otel-model"}))
    );
    assert_eq!(
        attr(request, "gen_ai.system"),
        Some(&json!({"stringValue": "anthropic"}))
    );
    assert_eq!(
        attr(request, "gen_ai.usage.input_tokens"),
        Some(&json!({"intValue": "11"}))
    );
    assert_eq!(
        attr(request, "gen_ai.usage.output_tokens"),
        Some(&json!({"intValue": "7"}))
    );
    assert_eq!(
        attr(request, "http.response.status_code"),
        Some(&json!({"intValue": "200"}))
    );
    assert_eq!(request["status"]["code"], 1);
    let events: Vec<&Value> = request["events"].as_array().unwrap().iter().collect();
    assert!(events.iter().any(|e| e["name"] == "failover"), "{events:?}");

    let attempts: Vec<&Value> = spans
        .iter()
        .filter(|s| s["kind"] == 3 && s["traceId"] == request["traceId"])
        .collect();
    assert_eq!(attempts.len(), 2, "{spans:?}");
    for a in &attempts {
        assert_eq!(a["parentSpanId"], request["spanId"]);
    }
    assert_eq!(attempts[0]["status"]["code"], 2, "the failed attempt");
    assert_eq!(
        attempts[1]["status"]["code"], 1,
        "the attempt that answered"
    );
    assert_eq!(attempts[0]["name"], "attempt First");

    let exported = serde_json::to_string(&*received.lock().unwrap()).unwrap();
    assert!(!exported.contains(secret), "prompt leaked: {exported}");
    assert!(!exported.contains("secret-system-708"), "system leaked");

    // With content capture on, a client `traceparent` is honoured and the
    // prompt is exported.
    update_settings(|s| s.proxy_otel_capture_content = true);
    let trace_id = "4bf92f3577b34da6a3ce929d0e0e4736";
    let resp = client()
        .post(format!("{}/v1/messages", harness.base))
        .header("x-api-key", "client-key")
        .header("traceparent", format!("00-{trace_id}-00f067aa0ba902b7-01"))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let spans = wait_for_spans(&received, Some(trace_id), 2).await;
    let request = spans.iter().find(|s| s["kind"] == 2).expect("request span");
    assert_eq!(request["parentSpanId"], "00f067aa0ba902b7");
    let prompt = attr(request, "gen_ai.prompt").expect("prompt with capture on");
    assert!(prompt["stringValue"].as_str().unwrap().contains(secret));

    update_settings(|s| {
        s.proxy_otel_enabled = false;
        s.proxy_otel_endpoint = None;
        s.proxy_otel_capture_content = false;
    });
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-709: /v1/messages/count_tokens
// ---------------------------------------------------------------------------

/// A count request shaped like Claude Code's `/context` call.
fn context_count_request() -> Value {
    json!({
        "model": "count-model",
        "system": [{"type": "text", "text": "You are a coding assistant. Be concise."}],
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "Summarise the repository layout."}]},
            {"role": "assistant", "content": [
                {"type": "tool_use", "id": "toolu_1", "name": "list_files", "input": {"path": "."}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "src/\ntests/\nREADME.md"}
            ]}
        ],
        "tools": [{
            "name": "list_files",
            "description": "List files in a directory",
            "input_schema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}
        }]
    })
}

async fn post_count_tokens(harness: &Harness) -> (u16, String, Value) {
    let resp = client()
        .post(format!(
            "{}/v1/messages/count_tokens?beta=true",
            harness.base
        ))
        .header("x-api-key", "client-key")
        .header("anthropic-version", "2023-06-01")
        .header("anthropic-beta", "token-counting-2024-11-01")
        .json(&context_count_request())
        .send()
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let source = resp
        .headers()
        .get(super::super::token_estimate::SOURCE_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = resp.json().await.unwrap_or(Value::Null);
    (status, source, body)
}

#[tokio::test]
#[serial_test::serial]
async fn count_tokens_through_an_openai_backed_provider_is_estimated_locally() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: "{}".to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, Some("openai_chat"))).await;

    let (status, source, body) = post_count_tokens(&harness).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(source, "estimated");
    let tokens = body["input_tokens"].as_u64().expect("input_tokens");
    assert!((60..=200).contains(&tokens), "{tokens}");
    assert!(
        upstream.requests.lock().unwrap().is_empty(),
        "an OpenAI upstream has no count endpoint; nothing is sent"
    );
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn count_tokens_passes_through_to_anthropic_native_providers() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json!({"input_tokens": 4242}).to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;

    let (status, source, body) = post_count_tokens(&harness).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(source, "upstream");
    assert_eq!(body["input_tokens"], 4242);
    let requests = upstream.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, "/v1/messages/count_tokens");
    assert_eq!(requests[0].1["model"], "count-model");
    // Counting is not a model call: no usage row.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let rows: i64 = harness
        .db
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn count_tokens_falls_back_when_the_gateway_lacks_the_endpoint() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::NOT_FOUND,
        content_type: "application/json",
        body: json!({"error": {"message": "not found"}}).to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;

    let (status, source, body) = post_count_tokens(&harness).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(source, "estimated");
    assert!(body["input_tokens"].as_u64().unwrap() > 0);
    // A gateway without the endpoint is not a failing provider.
    let failed = harness
        .server
        .get_circuit_breaker_stats("e2e", "claude")
        .await
        .map(|s| s.failed_requests)
        .unwrap_or(0);
    assert_eq!(failed, 0);
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-710: per-provider prompt caching on Anthropic-format upstreams
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial_test::serial]
async fn provider_prompt_caching_marks_the_upstream_request() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json_upstream_body(),
    })
    .await;
    let mut provider = claude_provider(&upstream.url, None);
    provider.meta = Some(ProviderMeta {
        prompt_caching: Some(crate::provider::PromptCachingConfig {
            enabled: true,
            ttl: Some("1h".into()),
            cache_system: true,
            cache_tools: false,
            cache_last_turns: 1,
        }),
        ..Default::default()
    });
    let harness = Harness::start(provider).await;

    let (status, text) = harness
        .post_messages(json!({
            "model": "cache-model",
            "max_tokens": 16,
            "system": "Stable instructions",
            "tools": [{"name": "t", "description": "d", "input_schema": {"type": "object"}}],
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
        }))
        .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let sent = upstream.requests.lock().unwrap()[0].1.clone();
    let one_hour = json!({"type": "ephemeral", "ttl": "1h"});
    assert_eq!(sent["system"][0]["cache_control"], one_hour, "{sent}");
    assert_eq!(sent["messages"][0]["content"][0]["cache_control"], one_hour);
    assert!(sent["tools"][0].get("cache_control").is_none(), "tools off");
    harness.stop().await;
}

#[tokio::test]
#[serial_test::serial]
async fn prompt_caching_is_off_without_a_provider_policy() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json_upstream_body(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let (status, _) = harness
        .post_messages(json!({
            "model": "cache-model",
            "max_tokens": 16,
            "system": "Stable instructions",
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]
        }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let sent = upstream.requests.lock().unwrap()[0].1.clone();
    assert_eq!(sent["system"], json!("Stable instructions"), "untouched");
    harness.stop().await;
}

/// The provider weighted round robin would pick next, without advancing it.
async fn next_round_robin_pick(harness: &Harness) -> String {
    let mut request = super::super::provider_router::RouteRequest::from_body(
        "count-model",
        "",
        &context_count_request(),
    );
    request.dry_run = true;
    harness
        .server
        .provider_router()
        .select("claude", &request)
        .await
        .unwrap()
        .providers[0]
        .id
        .clone()
}

/// CCS-1001 AC: `count_tokens` routes as a dry run, so 100 calls leave the
/// weighted round-robin sequence where it was.
#[tokio::test]
#[serial_test::serial]
async fn count_tokens_does_not_advance_round_robin() {
    use super::super::routing::policy::RoutingPolicy;
    use super::super::routing::strategy::Strategy;
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json!({"input_tokens": 7}).to_string(),
    })
    .await;
    let harness = Harness::start_with(
        vec![
            named_provider(&upstream.url, "a"),
            named_provider(&upstream.url, "b"),
        ],
        true,
    )
    .await;
    let mut policy = RoutingPolicy::default();
    policy.apps.entry("claude".into()).or_default().strategy = Strategy::WeightedRoundRobin;
    policy.save(&harness.db).unwrap();

    let before = next_round_robin_pick(&harness).await;
    for _ in 0..100 {
        let (status, source, body) = post_count_tokens(&harness).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(source, "upstream");
    }
    assert_eq!(next_round_robin_pick(&harness).await, before);
    assert_eq!(upstream.requests.lock().unwrap().len(), 100);

    // A live request does advance it.
    let (status, text) = harness.post_messages(non_stream_request("m")).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_ne!(next_round_robin_pick(&harness).await, before);
    harness.stop().await;
}

/// CCS-1001 AC: a model alias reaches the count endpoint as the model it
/// maps to, not as the raw alias.
#[tokio::test]
#[serial_test::serial]
async fn count_tokens_applies_model_aliases() {
    use super::super::routing::policy::RoutingPolicy;
    use super::super::routing::rules::ModelAlias;
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json!({"input_tokens": 9}).to_string(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let mut policy = RoutingPolicy::default();
    policy.apps.entry("claude".into()).or_default().aliases = vec![ModelAlias {
        alias: "count-model".into(),
        model: "model-mapped".into(),
    }];
    policy.save(&harness.db).unwrap();

    let (status, source, body) = post_count_tokens(&harness).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(source, "upstream");
    let requests = upstream.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].1["model"], "model-mapped");
    harness.stop().await;
}

/// CCS-1001 AC: a 429 on `count_tokens` falls back to the estimate and
/// puts the provider in no cooldown for live traffic.
#[tokio::test]
#[serial_test::serial]
async fn count_tokens_rate_limit_sets_no_cooldown() {
    let upstream = spawn_upstream_with_headers(
        Canned {
            status: StatusCode::TOO_MANY_REQUESTS,
            content_type: "application/json",
            body:
                json!({"type": "error", "error": {"type": "rate_limit_error", "message": "slow"}})
                    .to_string(),
        },
        &[
            ("retry-after", "30"),
            ("anthropic-ratelimit-requests-remaining", "0"),
            ("anthropic-ratelimit-requests-reset", "2099-01-01T00:00:00Z"),
        ],
    )
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;

    let (status, source, body) = post_count_tokens(&harness).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(source, "estimated");
    assert_eq!(upstream.requests.lock().unwrap().len(), 1);
    assert!(
        harness
            .server
            .provider_router()
            .list_cooldowns("claude")
            .is_empty(),
        "count_tokens must not cool the provider down"
    );
    harness.stop().await;
}

// ---------------------------------------------------------------------------
// CCS-711: inbound API keys and network binds
// ---------------------------------------------------------------------------

/// A non-loopback address of this machine, if it has one.
fn lan_ip() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    // No packet is sent: connect only picks the outgoing interface.
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

#[tokio::test]
#[serial_test::serial]
async fn lan_bind_requires_inbound_keys_and_attributes_usage() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        // No message id: every answer gets its own usage row.
        body: json_upstream_body().replace("\"msg_metrics\"", "\"\""),
    })
    .await;
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    std::env::set_var("NO_PROXY", "*");
    std::env::set_var("no_proxy", "*");
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().unwrap());
    let provider = claude_provider(&upstream.url, None);
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", &provider.id).unwrap();
    crate::settings::set_current_provider(&crate::app_config::AppType::Claude, Some(&provider.id))
        .unwrap();
    let lan_config = ProxyConfig {
        listen_address: "0.0.0.0".to_string(),
        listen_port: 0,
        ..ProxyConfig::default()
    };

    // No key yet: the network bind is refused (CCS-401).
    let refused = ProxyServer::new(lan_config.clone(), db.clone(), None);
    match refused.start().await {
        Err(super::super::ProxyError::BindFailed(m)) => assert!(m.contains("non-loopback"), "{m}"),
        other => panic!("expected BindFailed, got {:?}", other.map(|_| ())),
    }

    let created = super::super::inbound_keys::create(
        &db,
        &super::super::inbound_keys::InboundKeyInput {
            name: "Laptop".into(),
            allowed_models: vec!["lan-*".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let server = ProxyServer::new(lan_config, db.clone(), None);
    let port = server.start().await.expect("LAN bind with a key").port;
    let local = format!("http://127.0.0.1:{port}");
    let remote_host = format!("192.168.1.10:{port}");
    let lan_base = lan_ip().map(|ip| format!("http://{ip}:{port}"));

    let send = |base: String, host: Option<String>, key: Option<String>, model: &str| {
        let mut request = client()
            .post(format!("{base}/v1/messages"))
            .header("anthropic-version", "2023-06-01")
            .json(&non_stream_request(model));
        if let Some(host) = host {
            request = request.header("host", host);
        }
        if let Some(key) = key {
            request = request.header("x-api-key", key);
        }
        async move {
            let resp = request.send().await.unwrap();
            (
                resp.status().as_u16(),
                resp.text().await.unwrap_or_default(),
            )
        }
    };

    // A LAN caller without a key → 401 (over a real LAN address when the
    // machine has one, and with a LAN Host header either way).
    if let Some(base) = lan_base.clone() {
        let (status, body) = send(base, None, None, "lan-model").await;
        assert_eq!(status, 401, "{body}");
        assert!(body.contains("authentication_error"), "{body}");
    }
    let (status, _) = send(local.clone(), Some(remote_host.clone()), None, "lan-model").await;
    assert_eq!(status, 401);
    // A wrong key → 401.
    let (status, _) = send(
        local.clone(),
        Some(remote_host.clone()),
        Some("ccsk-not-a-key".into()),
        "lan-model",
    )
    .await;
    assert_eq!(status, 401);
    // The browser guard still applies on a network bind.
    let resp = client()
        .post(format!("{local}/v1/messages"))
        .header("origin", "https://evil.example")
        .header("x-api-key", created.secret.clone())
        .json(&non_stream_request("lan-model"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 403);

    // With the key: answered and attributed; a model outside the
    // allowlist is refused.
    let base = lan_base.clone().unwrap_or_else(|| local.clone());
    let host = lan_base.is_none().then(|| remote_host.clone());
    let (status, body) = send(
        base.clone(),
        host.clone(),
        Some(created.secret.clone()),
        "lan-model",
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = send(base, host, Some(created.secret.clone()), "other-model").await;
    assert_eq!(status, 403, "{body}");
    assert!(body.contains("not allowed"), "{body}");

    // A CLI on this machine (loopback peer + loopback Host) needs no key.
    let (status, body) = send(local.clone(), None, None, "local-model").await;
    assert_eq!(status, 200, "{body}");

    // Per-key usage is visible.
    let mut attributed = 0i64;
    for _ in 0..50 {
        attributed = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE inbound_key_id = ?1",
                [&created.key.id],
                |r| r.get(0),
            )
            .unwrap();
        if attributed > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(attributed, 1, "only the keyed request is attributed");
    let views = super::super::inbound_keys::list_views(&db).unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].key.name, "Laptop");
    assert_eq!(views[0].usage.requests_today, 1);
    assert!(views[0].usage.last_used_at.is_some());

    // The key never reaches the upstream.
    let upstream_bodies = serde_json::to_string(&*upstream.requests.lock().unwrap()).unwrap();
    assert!(!upstream_bodies.contains(&created.secret));

    let _ = server.stop().await;
    std::env::remove_var("CC_SWITCH_TEST_HOME");
}

#[tokio::test]
#[serial_test::serial]
async fn over_budget_key_is_refused() {
    let upstream = spawn_upstream(Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json_upstream_body(),
    })
    .await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let created = super::super::inbound_keys::create(
        &harness.db,
        &super::super::inbound_keys::InboundKeyInput {
            name: "Budgeted".into(),
            daily_budget_usd: Some(0.5),
            ..Default::default()
        },
    )
    .unwrap();
    // Spend recorded earlier today (e.g. before a restart).
    harness
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                total_cost_usd, latency_ms, status_code, created_at, inbound_key_id)
             VALUES ('earlier', 'e2e', 'claude', 'm', '0.75', 1, 200, ?1, ?2)",
            rusqlite::params![chrono::Utc::now().timestamp(), created.key.id],
        )
        .unwrap();
    let resp = client()
        .post(format!("{}/v1/messages", harness.base))
        .header("x-api-key", created.secret.clone())
        .json(&non_stream_request("budget-model"))
        .send()
        .await
        .unwrap();
    // CCS-1011: the same answer as an exhausted router budget.
    assert_eq!(resp.status().as_u16(), 429);
    assert_eq!(
        resp.headers()
            .get(crate::proxy::routing::budget::BUDGET_HEADER)
            .and_then(|v| v.to_str().ok()),
        Some("key")
    );
    let retry_after: u64 = resp
        .headers()
        .get(http::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .expect("retry-after");
    let until_midnight = crate::proxy::routing::budget::secs_until_reset(
        crate::proxy::routing::budget::BudgetPeriod::Daily,
        chrono::Local::now(),
    );
    assert!(retry_after.abs_diff(until_midnight) <= 2, "{retry_after}");
    assert!(resp.text().await.unwrap().contains("budget"));
    assert!(upstream.requests.lock().unwrap().is_empty());
    super::super::inbound_keys::delete(&harness.db, &created.key.id).unwrap();
    harness.stop().await;
}
