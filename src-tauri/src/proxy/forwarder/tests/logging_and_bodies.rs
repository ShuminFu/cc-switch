use super::*;

#[test]
fn single_provider_retryable_log_uses_single_provider_code() {
    let error = ProxyError::UpstreamError {
        status: 429,
        body: Some(r#"{"error":{"message":"rate limit exceeded"}}"#.to_string()),
    };

    let (code, message) = build_retryable_failure_log("PackyCode-response", 1, 1, &error);

    assert_eq!(code, log_fwd::SINGLE_PROVIDER_FAILED);
    assert!(message.contains("Provider PackyCode-response 请求失败"));
    assert!(message.contains("上游 HTTP 429"));
    assert!(message.contains("rate limit exceeded"));
    assert!(!message.contains("切换下一个"));
}

#[test]
fn multi_provider_retryable_log_keeps_failover_wording() {
    let error = ProxyError::Timeout("upstream timed out after 30s".to_string());

    let (code, message) = build_retryable_failure_log("primary", 1, 3, &error);

    assert_eq!(code, log_fwd::PROVIDER_FAILED_RETRY);
    assert!(message.contains("继续尝试下一个 (1/3)"));
    assert!(message.contains("请求超时"));
}

#[test]
fn single_provider_has_no_terminal_all_failed_log() {
    assert!(build_terminal_failure_log(1, 1, None).is_none());
}

#[test]
fn multi_provider_terminal_log_contains_last_error_summary() {
    let error = ProxyError::ForwardFailed("connection reset by peer".to_string());

    let (code, message) =
        build_terminal_failure_log(2, 2, Some(&error)).expect("expected terminal log");

    assert_eq!(code, log_fwd::ALL_PROVIDERS_FAILED);
    assert!(message.contains("已尝试 2/2 个 Provider，均失败"));
    assert!(message.contains("connection reset by peer"));
}

#[test]
fn summarize_upstream_body_prefers_json_message() {
    let body = json!({
        "error": {
            "message": "invalid_request_error: unsupported field"
        },
        "request_id": "req_123"
    });

    let summary = summarize_upstream_body(&body.to_string());

    assert_eq!(summary, "invalid_request_error: unsupported field");
}

#[test]
fn summarize_text_for_log_collapses_whitespace_and_truncates() {
    let summary = summarize_text_for_log("line1\n\n line2   line3", 12);

    assert_eq!(summary, "line1 line2...");
}

#[test]
fn canonical_json_sorts_object_keys_for_cache_trace_hashes() {
    let left = json!({
        "tools": [
            {
                "parameters": {
                    "properties": {
                        "b": {"type": "string"},
                        "a": {"type": "number"}
                    },
                    "type": "object"
                },
                "name": "lookup"
            }
        ]
    });
    let right = json!({
        "tools": [
            {
                "name": "lookup",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "a": {"type": "number"},
                        "b": {"type": "string"}
                    }
                }
            }
        ]
    });

    assert_eq!(
        crate::proxy::json_canonical::canonical_json_string(&left),
        crate::proxy::json_canonical::canonical_json_string(&right)
    );
    assert_eq!(
        short_value_hash(Some(&left)),
        short_value_hash(Some(&right))
    );
}

#[test]
fn prepare_upstream_request_body_filters_private_fields_and_canonicalizes_order() {
    let body = json!({
        "z": 1,
        "_internal": "drop",
        "tools": [
            {
                "name": "lookup",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "_id": {
                            "_private_note": "drop",
                            "type": "string"
                        },
                        "b": {"type": "number"},
                        "a": {"type": "string"}
                    }
                }
            }
        ],
        "a": 2
    });

    let prepared = prepare_upstream_request_body(body);

    assert!(prepared.get("_internal").is_none());
    assert!(prepared["tools"][0]["parameters"]["properties"]
        .get("_id")
        .is_some());
    assert!(prepared["tools"][0]["parameters"]["properties"]["_id"]
        .get("_private_note")
        .is_none());
    assert_eq!(
        serde_json::to_string(&prepared).unwrap(),
        r#"{"a":2,"tools":[{"name":"lookup","parameters":{"properties":{"_id":{"type":"string"},"a":{"type":"string"},"b":{"type":"number"}},"type":"object"}}],"z":1}"#
    );
}

#[test]
fn local_proxy_body_overrides_deep_merge_final_body_without_stream() {
    let mut body = json!({
        "model": "before",
        "stream": false,
        "metadata": {
            "keep": true,
            "temperature": 1
        },
        "messages": [{ "role": "user", "content": "hello" }]
    });
    let overrides = LocalProxyRequestOverrides {
        headers: HashMap::new(),
        body: Some(json!({
            "model": "after",
            "stream": true,
            "metadata": {
                "temperature": 0.2,
                "top_p": 0.9
            },
            "messages": []
        })),
    };

    assert!(apply_local_proxy_body_overrides(&mut body, &overrides));

    assert_eq!(body["model"], "after");
    assert_eq!(body["stream"], false);
    assert_eq!(body["metadata"]["keep"], true);
    assert_eq!(body["metadata"]["temperature"], 0.2);
    assert_eq!(body["metadata"]["top_p"], 0.9);
    assert_eq!(body["messages"], json!([]));
}

#[test]
fn local_proxy_header_overrides_replace_allowed_headers_only() {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::USER_AGENT,
        http::HeaderValue::from_static("original"),
    );
    headers.insert(
        http::header::AUTHORIZATION,
        http::HeaderValue::from_static("Bearer good"),
    );
    headers.insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/json"),
    );

    let overrides = LocalProxyRequestOverrides {
        headers: HashMap::from([
            ("User-Agent".to_string(), "custom".to_string()),
            ("X-Test".to_string(), "ok".to_string()),
            ("Authorization".to_string(), "Bearer bad".to_string()),
            ("Content-Type".to_string(), "text/plain".to_string()),
            ("X-Bad".to_string(), "bad\nvalue".to_string()),
        ]),
        body: None,
    };

    apply_local_proxy_header_overrides(&mut headers, Some(&overrides), false);

    assert_eq!(
        headers
            .get(http::header::USER_AGENT)
            .and_then(|value| value.to_str().ok()),
        Some("custom")
    );
    assert_eq!(
        headers
            .get(http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok()),
        Some("Bearer good")
    );
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/json")
    );
    assert_eq!(
        headers.get("x-test").and_then(|value| value.to_str().ok()),
        Some("ok")
    );
    assert!(headers.get("x-bad").is_none());
}

#[test]
fn local_proxy_header_overrides_are_skipped_for_copilot() {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::USER_AGENT,
        http::HeaderValue::from_static("copilot"),
    );
    let overrides = LocalProxyRequestOverrides {
        headers: HashMap::from([("User-Agent".to_string(), "custom".to_string())]),
        body: None,
    };

    apply_local_proxy_header_overrides(&mut headers, Some(&overrides), true);

    assert_eq!(
        headers
            .get(http::header::USER_AGENT)
            .and_then(|value| value.to_str().ok()),
        Some("copilot")
    );
}

#[tokio::test]
async fn non_streaming_success_is_buffered_before_marking_provider_successful() {
    let forwarder = test_forwarder(Duration::from_secs(1), Duration::from_secs(1));
    let response = ProxyResponse::streamed(
        StatusCode::OK,
        HeaderMap::new(),
        futures::stream::once(async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"{\"ok\":true}"))
        }),
    );

    let prepared = forwarder
        .apply_body_timeouts(response, false, std::time::Instant::now())
        .await
        .expect("response should be buffered");

    assert_eq!(
        prepared.bytes().await.unwrap(),
        Bytes::from_static(b"{\"ok\":true}")
    );
}

#[tokio::test]
async fn non_streaming_body_read_error_is_retryable_before_success_record() {
    let forwarder = test_forwarder(Duration::from_secs(1), Duration::from_secs(1));
    let response = ProxyResponse::streamed(
        StatusCode::OK,
        HeaderMap::new(),
        futures::stream::once(async {
            Err::<Bytes, std::io::Error>(std::io::Error::other("body boom"))
        }),
    );

    let err = match forwarder
        .apply_body_timeouts(response, false, std::time::Instant::now())
        .await
    {
        Ok(_) => panic!("body read errors should fail the attempt"),
        Err(err) => err,
    };

    assert!(matches!(err, ProxyError::ForwardFailed(_)));
}

#[tokio::test]
async fn streaming_success_primes_first_chunk_and_replays_it() {
    let forwarder = test_forwarder(Duration::from_secs(1), Duration::from_secs(1));
    let response = ProxyResponse::streamed(
        StatusCode::OK,
        HeaderMap::new(),
        futures::stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"first")),
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"second")),
        ]),
    );

    let prepared = forwarder
        .prepare_success_response_for_failover(response, true)
        .await
        .expect("stream should be primed");

    assert_eq!(
        prepared.bytes().await.unwrap(),
        Bytes::from_static(b"firstsecond")
    );
}

#[tokio::test]
async fn streaming_first_chunk_error_is_retryable_before_success_record() {
    let forwarder = test_forwarder(Duration::from_secs(1), Duration::from_secs(1));
    let response = ProxyResponse::streamed(
        StatusCode::OK,
        HeaderMap::new(),
        futures::stream::once(async {
            Err::<Bytes, std::io::Error>(std::io::Error::other("first chunk boom"))
        }),
    );

    let err = match forwarder
        .prepare_success_response_for_failover(response, true)
        .await
    {
        Ok(_) => panic!("first chunk errors should fail the attempt"),
        Err(err) => err,
    };

    assert!(matches!(err, ProxyError::ForwardFailed(_)));
}
