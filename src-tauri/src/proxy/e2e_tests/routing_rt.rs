//! Routing & proxy scenarios of phase 3: token counting (RT-03), context
//! windows (RT-04), project / session rules (RT-05), the routing simulator
//! (RT-06) and secret scanning (RT-08).

use super::harness::*;
use super::*;

use crate::proxy::routing::RoutingConditions;
use crate::proxy::secret_scan::{SecretScanMode, SecretScanSettings};

// ---------------------------------------------------------------------------
// RT-03
// ---------------------------------------------------------------------------

const COUNT_REQUEST: &str = r#"{"model":"claude-test","messages":[{"role":"user","content":"Hello there, how many tokens is this?"}],"system":"be brief"}"#;

async fn count_tokens(h: &Harness) -> (u16, HeaderMap, Value) {
    let resp = h
        .post(
            "/v1/messages/count_tokens",
            COUNT_REQUEST,
            &[
                ("x-api-key", "PROXY_MANAGED"),
                ("anthropic-version", "2023-06-01"),
                ("anthropic-beta", "token-counting-2024-11-01"),
            ],
        )
        .await;
    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let body = resp.json().await.unwrap();
    (status, headers, body)
}

/// RT-03 acceptance: an Anthropic-format upstream answers count_tokens
/// itself (credentials and beta header forwarded); a bridged provider and an
/// upstream without the endpoint get a local estimate in the same shape,
/// flagged `x-cc-switch-estimate: 1`. No usage row is written either way.
#[tokio::test]
#[serial]
async fn count_tokens_is_forwarded_or_estimated_and_never_logged() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, json!({"input_tokens": 42})));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    let (status, headers, body) = count_tokens(&h).await;
    assert_eq!(status, 200);
    assert_eq!(body, json!({"input_tokens": 42}));
    assert!(headers.get("x-cc-switch-estimate").is_none());
    let sent = upstream.last_headers.lock().unwrap().clone().unwrap();
    assert_eq!(sent["authorization"], "Bearer key-p1");
    assert_eq!(sent["anthropic-beta"], "token-counting-2024-11-01");
    assert_eq!(
        upstream.last_body.lock().unwrap().clone().unwrap()["model"],
        "claude-test"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_logs"),
        0
    );
    h.shutdown().await;

    // Bridged provider: estimated locally, upstream never called.
    let bridged = MockUpstream::default();
    let bridged_url = bridged.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &bridged_url)], false, responses_provider).await;
    let (status, headers, body) = count_tokens(&h).await;
    assert_eq!(status, 200);
    assert_eq!(headers["x-cc-switch-estimate"], "1");
    let object = body.as_object().unwrap();
    assert_eq!(object.len(), 1, "same shape as Anthropic's answer: {body}");
    let tokens = body["input_tokens"].as_u64().unwrap();
    assert!((8..40).contains(&tokens), "{tokens}");
    assert_eq!(bridged.hits(), 0);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_logs"),
        0
    );
    h.shutdown().await;

    // Anthropic-format gateway without the endpoint: estimate.
    let gateway = MockUpstream::default();
    gateway.always(MockResponse::Json(404, json!({"error": "not found"})));
    let gateway_url = gateway.clone().serve().await;
    let h = Harness::claude(&[("p1", &gateway_url)], false).await;
    let (status, headers, body) = count_tokens(&h).await;
    assert_eq!(status, 200);
    assert_eq!(headers["x-cc-switch-estimate"], "1");
    assert!(body["input_tokens"].as_u64().unwrap() > 0);
    assert_eq!(gateway.hits(), 1);
    h.shutdown().await;
}

// ---------------------------------------------------------------------------
// RT-04
// ---------------------------------------------------------------------------

fn overflow_error() -> Value {
    json!({
        "type": "error",
        "error": {"type": "invalid_request_error", "message": "prompt is too long: 210000 tokens > 200000 maximum"}
    })
}

async fn live_log(h: &Harness, provider: &str) -> crate::proxy::inspector::LiveRequestLog {
    let db = h.db.clone();
    let provider = provider.to_string();
    wait_for(move || {
        crate::proxy::inspector::list_live_logs(
            &db,
            Some("claude"),
            20,
            chrono::Utc::now().timestamp(),
        )
        .ok()?
        .into_iter()
        .find(|l| l.provider_id == provider)
    })
    .await
}

/// RT-04 acceptance: an overflow 400 from provider A leads to provider B;
/// A's breaker stays closed and records no failure, and the inspector row
/// says why.
#[tokio::test]
#[serial]
async fn context_overflow_falls_back_without_tripping_the_breaker() {
    let small = MockUpstream::default();
    small.always(MockResponse::Json(400, overflow_error()));
    let large = MockUpstream::default();
    large.always(MockResponse::Json(200, anthropic_message("fits")));
    let small_url = small.clone().serve().await;
    let large_url = large.clone().serve().await;
    // p1 serves claude-* models with the built-in 200k window; p2 declares 1M.
    let h = Harness::claude_custom(&[("p1", &small_url), ("p2", &large_url)], true, |id, p| {
        if id == "p2" {
            p.meta = Some(crate::provider::ProviderMeta {
                context_window: Some(1_000_000),
                ..Default::default()
            });
        }
    })
    .await;
    for _ in 0..4 {
        let resp = h.post_messages(SIMPLE_REQUEST).await;
        assert_eq!(resp.status(), 200);
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["content"][0]["text"], "fits");
    }
    assert_eq!(small.hits(), 4);
    assert_eq!(large.hits(), 4);
    let breaker = h.breaker("p1").await;
    assert_eq!(breaker.state, crate::proxy::CircuitState::Closed);
    assert_eq!(breaker.consecutive_failures, 0);
    assert_eq!(breaker.failed_requests, 0);
    let row = live_log(&h, "p2").await;
    let reason = row.routing_reason.unwrap_or_default();
    assert!(reason.contains("context_overflow"), "{reason}");
    h.shutdown().await;

    // Without a larger window behind it, the overflow goes back to the client.
    let other = MockUpstream::default();
    other.always(MockResponse::Json(200, anthropic_message("unused")));
    let other_url = other.clone().serve().await;
    let h = Harness::claude(&[("p1", &small_url), ("p2", &other_url)], true).await;
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 400);
    assert_eq!(other.hits(), 0);
    assert_eq!(h.breaker("p1").await.failed_requests, 0);
    h.shutdown().await;

    // A client error that is not an overflow still does not fail over.
    let bad = MockUpstream::default();
    bad.always(MockResponse::Json(
        400,
        json!({"error": {"message": "invalid tool schema"}}),
    ));
    let other = MockUpstream::default();
    other.always(MockResponse::Json(200, anthropic_message("unused")));
    let bad_url = bad.clone().serve().await;
    let other_url = other.clone().serve().await;
    let h = Harness::claude(&[("p1", &bad_url), ("p2", &other_url)], true).await;
    assert_eq!(h.post_messages(SIMPLE_REQUEST).await.status(), 400);
    assert_eq!(other.hits(), 0);
    h.shutdown().await;
}

/// RT-04: a provider whose known window cannot hold the estimated prompt is
/// skipped up front; the reason is in the inspector.
#[tokio::test]
#[serial]
async fn provider_with_a_too_small_window_is_skipped() {
    let small = MockUpstream::default();
    small.always(MockResponse::Json(200, anthropic_message("small")));
    let large = MockUpstream::default();
    large.always(MockResponse::Json(200, anthropic_message("large")));
    let small_url = small.clone().serve().await;
    let large_url = large.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &small_url), ("p2", &large_url)], true, |id, p| {
        if id == "p1" {
            p.meta = Some(crate::provider::ProviderMeta {
                context_window: Some(2_000),
                ..Default::default()
            });
        }
    })
    .await;
    // ~2,500 estimated tokens: too big for p1's 2,000.
    let resp = h.post_messages(&big_request(10_000)).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "large");
    assert_eq!(small.hits(), 0);
    let row = live_log(&h, "p2").await;
    let reason = row.routing_reason.unwrap_or_default();
    assert!(reason.contains("context_window"), "{reason}");

    // A small prompt still goes to p1.
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "small");
    h.shutdown().await;
}

// ---------------------------------------------------------------------------
// RT-05
// ---------------------------------------------------------------------------

fn request_in_dir(dir: &str) -> String {
    json!({
        "model": "claude-test",
        "max_tokens": 16,
        "system": [{"type": "text", "text": format!("<env>\nWorking directory: {dir}\nIs directory a git repo: Yes\n</env>")}],
        "messages": [{"role": "user", "content": "hi"}],
    })
    .to_string()
}

/// RT-05 acceptance: two requests that differ only in working directory
/// route to different providers; a session condition does the same by
/// session id.
#[tokio::test]
#[serial]
async fn working_directory_and_session_rules_route_requests() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Json(200, anthropic_message("p1")));
    let p2 = MockUpstream::default();
    p2.always(MockResponse::Json(200, anthropic_message("p2")));
    let p3 = MockUpstream::default();
    p3.always(MockResponse::Json(200, anthropic_message("p3")));
    let urls = [
        p1.clone().serve().await,
        p2.clone().serve().await,
        p3.clone().serve().await,
    ];
    let h = Harness::claude(
        &[("p1", &urls[0]), ("p2", &urls[1]), ("p3", &urls[2])],
        false,
    )
    .await;
    crate::proxy::routing::save_rules(
        &h.db,
        "claude",
        &[
            routing_rule(
                "client A",
                "p2",
                RoutingConditions {
                    project: Some("/work/client-a/*".into()),
                    ..Default::default()
                },
                None,
            ),
            routing_rule(
                "ci sessions",
                "p3",
                RoutingConditions {
                    session_id: Some("ci-*".into()),
                    ..Default::default()
                },
                None,
            ),
        ],
    )
    .unwrap();

    let text = |resp: reqwest::Response| async move {
        let body: Value = resp.json().await.unwrap();
        body["content"][0]["text"].as_str().unwrap().to_string()
    };
    assert_eq!(
        text(h.post_messages(&request_in_dir("/work/client-a/api")).await).await,
        "p2"
    );
    assert_eq!(
        text(h.post_messages(&request_in_dir("/work/client-b/api")).await).await,
        "p1"
    );
    let ci = h
        .post_messages_with_headers(
            &request_in_dir("/work/client-b/api"),
            &[("x-claude-code-session-id", "ci-42")],
        )
        .await;
    assert_eq!(text(ci).await, "p3");
    h.shutdown().await;
}

// ---------------------------------------------------------------------------
// RT-06
// ---------------------------------------------------------------------------

/// RT-06 acceptance: the simulated order equals the order
/// `RequestContext::new` produces over the same state, with a routing rule,
/// a parked provider and a context-window skip in play; the simulator also
/// says why the others are left out.
#[tokio::test]
#[serial]
async fn simulated_order_equals_request_context_order() {
    let up = MockUpstream::default();
    up.always(MockResponse::Json(200, anthropic_message("ok")));
    let url = up.clone().serve().await;
    let ids = ["p1", "p2", "p3", "p4"];
    let h = Harness::claude_custom(
        &ids.iter().map(|id| (*id, url.as_str())).collect::<Vec<_>>(),
        true,
        |id, p| {
            if id == "p2" {
                p.meta = Some(crate::provider::ProviderMeta {
                    context_window: Some(1_000),
                    ..Default::default()
                });
            }
        },
    )
    .await;
    crate::proxy::routing::save_rules(
        &h.db,
        "claude",
        &[routing_rule(
            "tools to p4",
            "p4",
            RoutingConditions {
                has_tools: Some(true),
                ..Default::default()
            },
            None,
        )],
    )
    .unwrap();
    let state = h.service.state_for_tests().await.unwrap();
    state
        .provider_router
        .park_provider("p3", "claude", Duration::from_secs(60))
        .await;

    let bodies = [
        json!({"model": "claude-test", "max_tokens": 16, "messages": [{"role": "user", "content": "hi"}]}),
        json!({"model": "claude-test", "max_tokens": 16, "tools": [{"name": "t", "input_schema": {"type": "object"}}],
               "messages": [{"role": "user", "content": "hi"}]}),
        json!({"model": "claude-test", "max_tokens": 16, "messages": [{"role": "user", "content": "x".repeat(20_000)}]}),
    ];
    let headers = HeaderMap::new();
    for body in bodies {
        let extensions = http::Extensions::new();
        let ctx = crate::proxy::handler_context::RequestContext::new(
            &state,
            &body,
            &headers,
            &extensions,
            AppType::Claude,
            "Claude",
            "claude",
        )
        .await
        .unwrap();
        let real: Vec<String> = ctx.get_providers().into_iter().map(|p| p.id).collect();
        let simulated = h
            .service
            .simulate_routing(
                "claude",
                &crate::proxy::route_plan::RoutingSimulationInput {
                    body: Some(body.clone()),
                    ..Default::default()
                },
            )
            .await;
        let sim: Vec<String> = simulated
            .candidates
            .iter()
            .map(|c| c.provider_id.clone())
            .collect();
        assert_eq!(sim, real, "{body}");
        assert!(!sim.contains(&"p3".to_string()));
        let parked = simulated
            .decisions
            .iter()
            .find(|d| d.provider_id == "p3")
            .expect("p3 is explained");
        assert_eq!(parked.reason, "circuit_open");

        // The form fields describe the same request.
        let form = crate::proxy::route_plan::RoutingSimulationInput {
            model: "claude-test".into(),
            body_bytes: body.to_string().len() as u64,
            has_tools: body.get("tools").is_some(),
            estimated_tokens: Some(crate::proxy::token_estimate::estimate_input_tokens(&body)),
            ..Default::default()
        };
        let by_form = h.service.simulate_routing("claude", &form).await;
        let form_ids: Vec<String> = by_form
            .candidates
            .iter()
            .map(|c| c.provider_id.clone())
            .collect();
        assert_eq!(form_ids, real, "form: {body}");
    }
    let tools = h
        .service
        .simulate_routing(
            "claude",
            &crate::proxy::route_plan::RoutingSimulationInput {
                model: "claude-test".into(),
                has_tools: true,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(tools.candidates[0].provider_id, "p4");
    assert_eq!(tools.matched_rule_name.as_deref(), Some("tools to p4"));
    let big = h
        .service
        .simulate_routing(
            "claude",
            &crate::proxy::route_plan::RoutingSimulationInput {
                model: "claude-test".into(),
                estimated_tokens: Some(5_000),
                ..Default::default()
            },
        )
        .await;
    assert!(big
        .decisions
        .iter()
        .any(|d| d.provider_id == "p2" && d.reason == "context_window"));
    assert_eq!(up.hits(), 0, "the simulator sends nothing");
    h.shutdown().await;
}

// ---------------------------------------------------------------------------
// RT-08
// ---------------------------------------------------------------------------

const SECRET: &str = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUv";

fn secret_request() -> Value {
    json!({
        "model": "claude-test",
        "max_tokens": 16,
        "messages": [{"role": "user", "content": format!("why does {SECRET} not work?")}],
    })
}

fn set_mode(db: &Database, app: &str, mode: SecretScanMode) {
    crate::proxy::secret_scan::save_settings(db, app, &SecretScanSettings { mode }).unwrap();
}

/// RT-08 acceptance: each mode end to end. Off leaves the wire bytes
/// unchanged; warn sends them unchanged and records an activity event;
/// redact replaces the secret; block answers a protocol-shaped 400 without
/// calling the upstream.
#[tokio::test]
#[serial]
async fn secret_scan_modes_warn_redact_and_block() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("ok")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    let request = secret_request();
    let expected = buffered_wire_bytes(&request);
    let last_body = || upstream.raw_bodies.lock().unwrap().last().cloned().unwrap();
    let activity = |db: &Database| {
        count_rows(
            db,
            "SELECT COUNT(*) FROM activity_events WHERE kind = 'secret_detected'",
        )
    };

    // Off (default).
    assert_eq!(h.post_messages(&request.to_string()).await.status(), 200);
    assert!(last_body().as_ref() == expected.as_slice());
    assert_eq!(activity(&h.db), 0);

    set_mode(&h.db, "claude", SecretScanMode::Warn);
    assert_eq!(h.post_messages(&request.to_string()).await.status(), 200);
    assert!(last_body().as_ref() == expected.as_slice());
    assert_eq!(activity(&h.db), 1);
    let payload: String = {
        let conn = h.db.conn.lock().unwrap();
        conn.query_row(
            "SELECT payload FROM activity_events WHERE kind = 'secret_detected'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert!(
        !payload.contains(SECRET),
        "the event never holds the secret"
    );

    set_mode(&h.db, "claude", SecretScanMode::Redact);
    assert_eq!(h.post_messages(&request.to_string()).await.status(), 200);
    let sent = String::from_utf8(last_body().to_vec()).unwrap();
    assert!(!sent.contains("AbCdEfGhIjKlMnOpQrStUv"), "{sent}");
    assert!(sent.contains("sk-ant-[REDACTED]"), "{sent}");

    set_mode(&h.db, "claude", SecretScanMode::Block);
    let hits = upstream.hits();
    let resp = h.post_messages(&request.to_string()).await;
    assert_eq!(resp.status(), 400);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "invalid_request_error");
    assert!(!body.to_string().contains(SECRET));
    assert_eq!(upstream.hits(), hits);
    // Requests without secrets still go out in block mode.
    assert_eq!(h.post_messages(SIMPLE_REQUEST).await.status(), 200);
    h.shutdown().await;

    // Codex clients get an OpenAI-shaped error.
    let codex_up = MockUpstream::default();
    codex_up.always(MockResponse::Json(200, responses_reply("ok")));
    let codex_url = codex_up.clone().serve().await;
    let h = Harness::app(
        "codex",
        &[("c1", codex_settings("c1", &codex_url))],
        false,
        |_, _| {},
    )
    .await;
    set_mode(&h.db, "codex", SecretScanMode::Block);
    let resp = h
        .post(
            "/v1/responses",
            json!({"model": "gpt-test", "input": format!("key {SECRET}")}).to_string(),
            &[],
        )
        .await;
    assert_eq!(resp.status(), 400);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["code"], "cc_switch_secret_detected");
    assert_eq!(codex_up.hits(), 0);
    h.shutdown().await;
}
