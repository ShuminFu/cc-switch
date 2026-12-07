//! 代理端到端测试：真实的 accept 循环 + handler + forwarder + hyper 客户端，
//! 上游由 [`MockUpstream`] 脚本化模拟。
//!
//! 所有用例都标 `#[serial]`：harness 会改写 HOME、全局 settings 与进程级代理端口。
//! 客户端使用不走环境代理的 reqwest，或在需要精确控制请求头大小写时使用裸 TCP。

use super::test_support::{
    claude_messages_body, e2e_client, poll_until, request_log_rows, send_raw_http,
    start_proxy_with_claude_providers, MockResponse, MockUpstream,
};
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
