//! 代理端到端测试：真实的 accept 循环 + handler + forwarder + hyper 客户端，
//! 上游由 [`MockUpstream`] 脚本化模拟。
//!
//! 所有用例都标 `#[serial]`：harness 会改写 HOME、全局 settings 与进程级代理端口。
//! 客户端使用不走环境代理的 reqwest，或在需要精确控制请求头大小写时使用裸 TCP。

use super::media_sanitizer::UNSUPPORTED_IMAGE_MARKER;
use super::test_support::{
    anthropic_error_body, claude_body_with_budget, claude_body_with_image,
    claude_body_with_signed_thinking, claude_messages_body, e2e_client, poll_until,
    request_log_rows, send_raw_http, start_proxy_with_claude_providers, E2eProxy, MockAction,
    MockResponse, MockUpstream, RequestLogRow,
};
use super::types::{ProviderHealth, RectifierConfig};
use serde_json::{json, Value};
use serial_test::serial;
use std::time::Duration;

/// 一个成功的 Anthropic Messages 非流式响应
fn claude_message_response(text: &str) -> Value {
    json!({
        "id": "msg_e2e",
        "type": "message",
        "role": "assistant",
        "model": "claude-e2e",
        "content": [{"type": "text", "text": text}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 3, "output_tokens": 2}
    })
}

#[tokio::test]
#[serial]
async fn e2e_non_streaming_passthrough_preserves_header_case() {
    let upstream_body = claude_message_response("pong");
    let upstream = MockUpstream::respond(MockResponse::json(200, &upstream_body)).await;
    let proxy = start_proxy_with_claude_providers(&[&upstream]).await;

    // 裸 TCP：reqwest/hyper 会把请求头名规范化成小写。
    // 头名必须选不等于其 Title-Case 形式的写法：hyper-util 回退客户端开启了
    // title-case 编码，`X-Custom-Case` 这种名字即使丢了原始大小写也会原样出现，
    // 测不出回归。这里用混合大小写名和 Claude Code 实际发送的全小写名。
    let request_body = claude_messages_body(false).to_string();
    let request = format!(
        "POST /v1/messages HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\
         x-cUSTOM-Case: 1\r\n\
         anthropic-beta: test-beta\r\n\
         Content-Length: {len}\r\n\
         Connection: close\r\n\
         \r\n\
         {request_body}",
        port = proxy.port,
        len = request_body.len(),
    );
    let response = send_raw_http(proxy.port, request.as_bytes()).await;

    assert_eq!(response.status, 200, "{}", response.head);
    let client_body: Value = serde_json::from_slice(&response.body).expect("JSON response");
    assert_eq!(client_body, upstream_body, "response body must round-trip");

    let requests = upstream.requests();
    assert_eq!(requests.len(), 1);
    let forwarded = &requests[0];
    assert_eq!(forwarded.request_line(), "POST /v1/messages HTTP/1.1");
    let names = forwarded.header_names();
    assert!(
        names.contains(&"x-cUSTOM-Case"),
        "mixed-case header name must be forwarded verbatim, upstream saw: {names:?}"
    );
    assert!(
        names.contains(&"anthropic-beta"),
        "lowercase header name must stay lowercase, upstream saw: {names:?}"
    );
    for title_cased in ["X-Custom-Case", "Anthropic-Beta"] {
        assert!(
            !names.contains(&title_cased),
            "header name must not be title-cased to {title_cased}, upstream saw: {names:?}"
        );
    }
    assert_eq!(forwarded.header("x-custom-case"), Some("1"));
    assert!(
        forwarded
            .header("anthropic-beta")
            .is_some_and(|value| value.contains("test-beta")),
        "client anthropic-beta value must be kept, upstream saw: {:?}",
        forwarded.header("anthropic-beta")
    );

    let sent: Value = serde_json::from_str(&request_body).expect("request JSON");
    let received = forwarded.body_json();
    for field in ["model", "max_tokens", "messages"] {
        assert_eq!(received[field], sent[field], "request field {field}");
    }

    let status = proxy.server.get_status().await;
    assert_eq!(status.total_requests, 1);
    assert_eq!(status.success_requests, 1);
    assert_eq!(status.failover_count, 0);
    assert_eq!(status.current_provider_id.as_deref(), Some("p1"));

    proxy.stop().await;
}

#[tokio::test]
#[serial]
async fn e2e_failover_500_then_success_updates_status() {
    let failing = MockUpstream::respond(MockResponse::json(
        500,
        &json!({"type": "error", "error": {"type": "api_error", "message": "p1 is down"}}),
    ))
    .await;
    let healthy_body = claude_message_response("from p2");
    let healthy = MockUpstream::respond(MockResponse::json(200, &healthy_body)).await;
    let proxy = start_proxy_with_claude_providers(&[&failing, &healthy]).await;

    let response = e2e_client()
        .post(proxy.url("/v1/messages"))
        .json(&claude_messages_body(false))
        .send()
        .await
        .expect("send request through proxy");

    assert_eq!(response.status().as_u16(), 200);
    let client_body: Value = response.json().await.expect("JSON response");
    assert_eq!(client_body, healthy_body);
    assert_eq!(failing.request_count(), 1, "P1 must be tried first");
    assert_eq!(healthy.request_count(), 1, "P2 must serve the retry");

    // 没有 AppHandle 时不会热切换，这里只断言状态统计
    let p2 = proxy.provider_ids[1].as_str();
    let status = proxy.server.get_status().await;
    assert_eq!(status.failover_count, 1);
    assert_eq!(status.current_provider_id.as_deref(), Some(p2));
    assert_eq!(status.total_requests, 1);
    assert_eq!(status.success_requests, 1);
    assert_eq!(status.last_error, None);
    assert!(status
        .active_targets
        .iter()
        .any(|target| target.app_type == "claude" && target.provider_id == p2));

    proxy.stop().await;
}

#[tokio::test]
#[serial]
async fn e2e_streaming_sse_passthrough_records_usage() {
    let events = [
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_stream_e2e\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-e2e\",\"content\":[],\"usage\":{\"input_tokens\":11,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"pong\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":7}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    ];
    let upstream =
        MockUpstream::respond(MockResponse::sse(events, Duration::from_millis(10))).await;
    let proxy = start_proxy_with_claude_providers(&[&upstream]).await;

    let response = e2e_client()
        .post(proxy.url("/v1/messages"))
        .json(&claude_messages_body(true))
        .send()
        .await
        .expect("send streaming request through proxy");
    assert_eq!(response.status().as_u16(), 200);
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(
        content_type.starts_with("text/event-stream"),
        "{content_type}"
    );

    let streamed = response.text().await.expect("read SSE body");
    assert_eq!(streamed, events.concat(), "SSE must pass through unchanged");

    // 用量记录由后台任务写入：轮询直到出现，最多 3s
    let row = poll_until(Duration::from_secs(3), || async {
        request_log_rows(&proxy.db)
            .into_iter()
            .find(|row| row.input_tokens == 11 && row.output_tokens == 7)
    })
    .await
    .unwrap_or_else(|| {
        panic!(
            "usage row not recorded within 3s; rows: {:?}",
            request_log_rows(&proxy.db)
        )
    });
    assert_eq!(row.provider_id, "p1");
    assert_eq!(row.app_type, "claude");
    assert_eq!(row.model, "claude-e2e");
    assert_eq!(row.status_code, 200);
    assert!(row.is_streaming);
    assert_eq!(row.error_message, None);

    proxy.stop().await;
}

/// PROXYCORE-15：失败请求的日志遵循运行时切换的"启用日志"开关，且错误消息有界。
#[tokio::test]
#[serial]
async fn e2e_failed_request_logging_follows_runtime_switch() {
    let huge_message = "upstream rejected the request ".repeat(1_000);
    let upstream = MockUpstream::respond(MockResponse::json(
        400,
        &json!({"type": "error", "error": {"type": "invalid_request_error", "message": huge_message}}),
    ))
    .await;
    let proxy = start_proxy_with_claude_providers(&[&upstream]).await;
    let client = e2e_client();
    let send = || async {
        client
            .post(proxy.url("/v1/messages"))
            .json(&claude_messages_body(false))
            .send()
            .await
            .expect("send request through proxy")
            .status()
            .as_u16()
    };

    // 日志开启：失败请求写一行，错误消息截断到 4096 字符
    assert_eq!(send().await, 400);
    let rows = request_log_rows(&proxy.db);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].status_code, 400);
    assert_eq!(rows[0].provider_id, "p1");
    let message = rows[0].error_message.as_deref().expect("error message");
    assert!(
        message.contains("upstream rejected the request"),
        "{message}"
    );
    assert!(
        message.chars().count() <= 4096,
        "{}",
        message.chars().count()
    );

    // 运行时关闭日志（不重启）：后续失败请求不再写入
    proxy.server.set_runtime_enable_logging(false).await;
    assert_eq!(send().await, 400);
    assert_eq!(request_log_rows(&proxy.db).len(), 1);

    // 重新开启后恢复记录
    proxy.server.set_runtime_enable_logging(true).await;
    assert_eq!(send().await, 400);
    assert_eq!(request_log_rows(&proxy.db).len(), 2);
    assert_eq!(upstream.request_count(), 3);

    proxy.stop().await;
}

// ============================================================================
// 同一供应商的整流 / media 降级重试（forward_with_retry_inner）
// ============================================================================

/// 触发 thinking 签名整流器（invalid + signature + thinking + block）
const SIGNATURE_ERROR: &str = "messages.1.content.0: Invalid 'signature' in 'thinking' block";
/// 触发 thinking budget 整流器（budget_tokens + thinking + 1024 约束）
const BUDGET_ERROR: &str = "thinking.budget_tokens: Input should be greater than or equal to 1024";
/// 触发 media 降级（提到 image + 不支持）
const IMAGE_ERROR: &str = "This model does not support image input";

fn respond_error(status: u16, message: &str) -> MockAction {
    MockAction::Respond(MockResponse::json(status, &anthropic_error_body(message)))
}

fn respond_server_error() -> MockAction {
    MockAction::Respond(MockResponse::json(
        500,
        &json!({"type": "error", "error": {"type": "api_error", "message": "overloaded"}}),
    ))
}

fn respond_ok(text: &str) -> MockAction {
    MockAction::Respond(MockResponse::json(200, &claude_message_response(text)))
}

/// 请求体中 thinking / redacted_thinking 块与残留 signature 字段的总数
fn thinking_artifacts(body: &Value) -> usize {
    body["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .filter(|block| {
            matches!(
                block["type"].as_str(),
                Some("thinking" | "redacted_thinking")
            ) || block.get("signature").is_some()
        })
        .count()
}

/// 经代理发送一个非流式 Messages 请求，返回 `(状态码, JSON 响应体)`
async fn post_messages(proxy: &E2eProxy, body: &Value) -> (u16, Value) {
    let response = e2e_client()
        .post(proxy.url("/v1/messages"))
        .json(body)
        .send()
        .await
        .expect("send request through proxy");
    let status = response.status().as_u16();
    let body = response.json().await.expect("JSON response");
    (status, body)
}

/// 等待成功请求的用量行写入（后台任务），并断言整个请求只记录了这一行
async fn single_log_row(proxy: &E2eProxy) -> RequestLogRow {
    poll_until(Duration::from_secs(3), || async {
        (!request_log_rows(&proxy.db).is_empty()).then_some(())
    })
    .await
    .expect("request log row within 3s");
    let rows = request_log_rows(&proxy.db);
    assert_eq!(rows.len(), 1, "one client request, one log row: {rows:?}");
    rows.into_iter().next().unwrap()
}

async fn provider_health(proxy: &E2eProxy, provider_id: &str) -> ProviderHealth {
    proxy
        .db
        .get_provider_health(provider_id, "claude")
        .await
        .expect("provider health")
}

/// 成功结果在熔断器闭合时异步记录：轮询直到写入
async fn wait_for_health_success(proxy: &E2eProxy, provider_id: &str) -> ProviderHealth {
    poll_until(Duration::from_secs(3), || async {
        let health = provider_health(proxy, provider_id).await;
        health.last_success_at.is_some().then_some(health)
    })
    .await
    .unwrap_or_else(|| panic!("{provider_id} success not recorded within 3s"))
}

#[tokio::test]
#[serial]
async fn e2e_signature_rectifier_retries_same_provider() {
    let upstream = MockUpstream::start(vec![
        respond_error(400, SIGNATURE_ERROR),
        respond_ok("rectified"),
    ])
    .await;
    let proxy = start_proxy_with_claude_providers(&[&upstream]).await;
    let original = claude_body_with_signed_thinking();

    let (status, body) = post_messages(&proxy, &original).await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(body, claude_message_response("rectified"));
    let requests = upstream.requests();
    assert_eq!(
        requests.len(),
        2,
        "one rectified retry on the same upstream"
    );
    let first = requests[0].body_json();
    assert_eq!(first["messages"], original["messages"]);
    assert_eq!(thinking_artifacts(&first), 2);
    let retry = requests[1].body_json();
    assert_eq!(thinking_artifacts(&retry), 0, "{retry}");
    assert_eq!(
        retry["messages"][1]["content"],
        json!([{"type": "text", "text": "pong"}])
    );
    assert_eq!(retry["messages"][2], original["messages"][2]);
    assert_eq!(
        retry["thinking"], original["thinking"],
        "no tool_use, so top-level thinking stays"
    );

    let status = proxy.server.get_status().await;
    assert_eq!(status.total_requests, 1);
    assert_eq!(status.success_requests, 1);
    assert_eq!(status.failed_requests, 0);
    assert_eq!(status.failover_count, 0);
    assert_eq!(status.last_error, None);

    let row = single_log_row(&proxy).await;
    assert_eq!((row.provider_id.as_str(), row.status_code), ("p1", 200));
    let health = wait_for_health_success(&proxy, "p1").await;
    assert_eq!(health.consecutive_failures, 0);
    assert_eq!(
        health.last_failure_at, None,
        "the rectified 400 must not count against the provider"
    );

    proxy.stop().await;
}

#[tokio::test]
#[serial]
async fn e2e_signature_rectifier_retry_5xx_fails_over_with_original_body() {
    let p1 = MockUpstream::start(vec![
        respond_error(400, SIGNATURE_ERROR),
        respond_server_error(),
    ])
    .await;
    let p2 = MockUpstream::start(vec![respond_ok("from p2")]).await;
    let proxy = start_proxy_with_claude_providers(&[&p1, &p2]).await;
    let original = claude_body_with_signed_thinking();

    let (status, body) = post_messages(&proxy, &original).await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(body, claude_message_response("from p2"));
    let p1_requests = p1.requests();
    assert_eq!(p1_requests.len(), 2);
    assert_eq!(thinking_artifacts(&p1_requests[0].body_json()), 2);
    assert_eq!(thinking_artifacts(&p1_requests[1].body_json()), 0);
    let p2_requests = p2.requests();
    assert_eq!(p2_requests.len(), 1);
    let p2_body = p2_requests[0].body_json();
    assert_eq!(
        p2_body["messages"], original["messages"],
        "the next provider gets the original body, thinking blocks intact"
    );

    let status = proxy.server.get_status().await;
    assert_eq!(status.total_requests, 1);
    assert_eq!(status.success_requests, 1);
    assert_eq!(status.failed_requests, 0);
    assert_eq!(status.failover_count, 1);
    assert_eq!(status.current_provider_id.as_deref(), Some("p2"));
    assert_eq!(status.last_error, None);

    let row = single_log_row(&proxy).await;
    assert_eq!((row.provider_id.as_str(), row.status_code), ("p2", 200));
    // Only the failed retry counts against p1 (the rectified 400 does not).
    let p1_health = provider_health(&proxy, "p1").await;
    assert_eq!(p1_health.consecutive_failures, 1);
    assert!(p1_health.last_failure_at.is_some());
    assert_eq!(
        wait_for_health_success(&proxy, "p2")
            .await
            .consecutive_failures,
        0
    );

    proxy.stop().await;
}

#[tokio::test]
#[serial]
async fn e2e_signature_rectifier_runs_independently_per_provider() {
    let p1 = MockUpstream::start(vec![
        respond_error(400, SIGNATURE_ERROR),
        respond_server_error(),
    ])
    .await;
    let p2 = MockUpstream::start(vec![
        respond_error(400, SIGNATURE_ERROR),
        respond_ok("p2 rectified"),
    ])
    .await;
    let proxy = start_proxy_with_claude_providers(&[&p1, &p2]).await;
    let original = claude_body_with_signed_thinking();

    let (status, body) = post_messages(&proxy, &original).await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(body, claude_message_response("p2 rectified"));
    assert_eq!(p1.request_count(), 2);
    let p2_requests = p2.requests();
    assert_eq!(
        p2_requests.len(),
        2,
        "p2 is rectified on its own, not short-circuited by p1's retry"
    );
    assert_eq!(p2_requests[0].body_json()["messages"], original["messages"]);
    assert_eq!(thinking_artifacts(&p2_requests[1].body_json()), 0);

    let status = proxy.server.get_status().await;
    assert_eq!(status.total_requests, 1);
    assert_eq!(status.success_requests, 1);
    assert_eq!(status.failed_requests, 0);
    assert_eq!(status.failover_count, 1);
    assert_eq!(status.current_provider_id.as_deref(), Some("p2"));

    let row = single_log_row(&proxy).await;
    assert_eq!((row.provider_id.as_str(), row.status_code), ("p2", 200));
    assert_eq!(provider_health(&proxy, "p1").await.consecutive_failures, 1);
    let p2_health = wait_for_health_success(&proxy, "p2").await;
    assert_eq!(p2_health.last_failure_at, None);

    proxy.stop().await;
}

#[tokio::test]
#[serial]
async fn e2e_signature_rectifier_retry_4xx_returns_error() {
    let retry_error = "messages: roles must alternate between user and assistant";
    let p1 = MockUpstream::start(vec![
        respond_error(400, SIGNATURE_ERROR),
        respond_error(400, retry_error),
    ])
    .await;
    let p2 = MockUpstream::start(vec![respond_ok("must not be reached")]).await;
    let proxy = start_proxy_with_claude_providers(&[&p1, &p2]).await;

    let (status, body) = post_messages(&proxy, &claude_body_with_signed_thinking()).await;

    assert_eq!(status, 400);
    assert_eq!(
        body,
        anthropic_error_body(retry_error),
        "the retry's error is returned"
    );
    assert_eq!(p1.request_count(), 2);
    assert_eq!(p2.request_count(), 0, "a client error must not fail over");

    let status = proxy.server.get_status().await;
    assert_eq!(status.total_requests, 1);
    assert_eq!(status.success_requests, 0);
    assert_eq!(status.failed_requests, 1);
    assert_eq!(status.failover_count, 0);
    assert!(
        status
            .last_error
            .as_deref()
            .is_some_and(|error| error.contains("roles must alternate")),
        "{:?}",
        status.last_error
    );

    let rows = request_log_rows(&proxy.db);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        (rows[0].provider_id.as_str(), rows[0].status_code),
        ("p1", 400)
    );
    assert!(
        rows[0]
            .error_message
            .as_deref()
            .is_some_and(|message| message.contains("roles must alternate")),
        "{:?}",
        rows[0].error_message
    );
    let p1_health = provider_health(&proxy, "p1").await;
    assert_eq!(
        (p1_health.consecutive_failures, p1_health.last_failure_at),
        (0, None),
        "client errors leave provider health untouched"
    );

    proxy.stop().await;
}

/// RECT-006：签名错误但请求里没有可整流的内容 → 不重试，按客户端错误返回。
#[tokio::test]
#[serial]
async fn e2e_signature_rectifier_without_thinking_returns_client_error() {
    let upstream = MockUpstream::start(vec![
        respond_error(400, SIGNATURE_ERROR),
        respond_ok("must not be reached"),
    ])
    .await;
    let proxy = start_proxy_with_claude_providers(&[&upstream]).await;

    let (status, body) = post_messages(&proxy, &claude_messages_body(false)).await;

    assert_eq!(status, 400);
    assert_eq!(body, anthropic_error_body(SIGNATURE_ERROR));
    assert_eq!(upstream.request_count(), 1, "nothing to rectify, no retry");
    let status = proxy.server.get_status().await;
    assert_eq!(status.success_requests, 0);
    assert_eq!(status.failed_requests, 1);
    assert_eq!(request_log_rows(&proxy.db).len(), 1);

    proxy.stop().await;
}

#[tokio::test]
#[serial]
async fn e2e_budget_rectifier_retries_with_adjusted_budget() {
    let upstream = MockUpstream::start(vec![
        respond_error(400, BUDGET_ERROR),
        respond_ok("budget fixed"),
    ])
    .await;
    let proxy = start_proxy_with_claude_providers(&[&upstream]).await;
    let original = claude_body_with_budget(512);

    let (status, body) = post_messages(&proxy, &original).await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(body, claude_message_response("budget fixed"));
    let requests = upstream.requests();
    assert_eq!(
        requests.len(),
        2,
        "one budget-rectified retry on the same upstream"
    );
    let first = requests[0].body_json();
    assert_eq!(first["thinking"]["budget_tokens"], 512);
    assert_eq!(first["max_tokens"], 4096);
    let retry = requests[1].body_json();
    assert_eq!(
        retry["thinking"],
        json!({"type": "enabled", "budget_tokens": 32000})
    );
    assert_eq!(
        retry["max_tokens"], 64000,
        "max_tokens must exceed the budget"
    );
    assert_eq!(retry["messages"], original["messages"]);

    let status = proxy.server.get_status().await;
    assert_eq!(status.total_requests, 1);
    assert_eq!(status.success_requests, 1);
    assert_eq!(status.failed_requests, 0);
    assert_eq!(status.failover_count, 0);

    let row = single_log_row(&proxy).await;
    assert_eq!((row.provider_id.as_str(), row.status_code), ("p1", 200));
    assert_eq!(
        wait_for_health_success(&proxy, "p1").await.last_failure_at,
        None
    );

    proxy.stop().await;
}

#[tokio::test]
#[serial]
async fn e2e_media_fallback_retries_with_marker() {
    let upstream = MockUpstream::start(vec![
        respond_error(400, IMAGE_ERROR),
        respond_ok("text only answer"),
    ])
    .await;
    let proxy = start_proxy_with_claude_providers(&[&upstream]).await;
    let original = claude_body_with_image();

    let (status, body) = post_messages(&proxy, &original).await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(body, claude_message_response("text only answer"));
    let requests = upstream.requests();
    assert_eq!(
        requests.len(),
        2,
        "one media-fallback retry on the same upstream"
    );
    let first = requests[0].body_json();
    assert_eq!(
        first["messages"], original["messages"],
        "the image is sent first (no proactive stripping for this model)"
    );
    let retry = requests[1].body_json();
    let content = &retry["messages"][0]["content"];
    assert_eq!(content[0], original["messages"][0]["content"][0]);
    assert_eq!(
        content[1],
        json!({"type": "text", "text": UNSUPPORTED_IMAGE_MARKER})
    );

    let status = proxy.server.get_status().await;
    assert_eq!(status.total_requests, 1);
    assert_eq!(status.success_requests, 1);
    assert_eq!(status.failed_requests, 0);

    let row = single_log_row(&proxy).await;
    assert_eq!((row.provider_id.as_str(), row.status_code), ("p1", 200));

    proxy.stop().await;
}

#[tokio::test]
#[serial]
async fn e2e_rectifier_disabled_does_not_retry() {
    let upstream = MockUpstream::start(vec![
        respond_error(400, SIGNATURE_ERROR),
        respond_ok("must not be reached"),
    ])
    .await;
    let proxy = start_proxy_with_claude_providers(&[&upstream]).await;
    // 整流器配置按请求从数据库读取：代理启动后再关闭也立即生效
    proxy
        .db
        .set_rectifier_config(&RectifierConfig {
            enabled: false,
            ..RectifierConfig::default()
        })
        .expect("disable rectifier");

    let (status, body) = post_messages(&proxy, &claude_body_with_signed_thinking()).await;

    assert_eq!(status, 400);
    assert_eq!(body, anthropic_error_body(SIGNATURE_ERROR));
    assert_eq!(
        upstream.request_count(),
        1,
        "disabled rectifier must not retry"
    );
    let status = proxy.server.get_status().await;
    assert_eq!(status.success_requests, 0);
    assert_eq!(status.failed_requests, 1);
    let rows = request_log_rows(&proxy.db);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].status_code, 400);

    proxy.stop().await;
}
