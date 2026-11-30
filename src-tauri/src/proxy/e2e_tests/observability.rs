//! End-to-end tests of the observability and access features of the proxy:
//! Prometheus metrics (CCS-707).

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

    update_settings(|s| s.proxy_metrics_enabled = false);
    harness.stop().await;
}
