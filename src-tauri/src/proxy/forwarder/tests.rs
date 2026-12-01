use super::*;

#[test]
fn retry_after_is_parsed_and_capped() {
    let err = |v: &str| ProxyError::UpstreamError {
        status: 429,
        body: None,
        headers: vec![("retry-after".to_string(), v.to_string())],
    };
    assert_eq!(
        retry_after_cooldown(&err("7")),
        Some(std::time::Duration::from_secs(7))
    );
    assert_eq!(
        retry_after_cooldown(&err("9999")),
        Some(std::time::Duration::from_secs(120))
    );
    assert_eq!(
        retry_after_cooldown(&err("Wed, 21 Oct 2015 07:28:00 GMT")),
        None
    );
    assert_eq!(retry_after_cooldown(&err("0")), None);
}

#[test]
fn only_allowlisted_error_headers_are_forwarded() {
    let mut headers = http::HeaderMap::new();
    headers.insert("retry-after", "7".parse().unwrap());
    headers.insert(
        "anthropic-ratelimit-requests-remaining",
        "0".parse().unwrap(),
    );
    headers.insert("x-request-id", "req_1".parse().unwrap());
    headers.insert("set-cookie", "secret=1".parse().unwrap());
    headers.insert("content-length", "12".parse().unwrap());
    let mut names: Vec<_> = forwardable_error_headers(&headers)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "anthropic-ratelimit-requests-remaining",
            "retry-after",
            "x-request-id"
        ]
    );
}

#[test]
fn upstream_error_response_carries_retry_after() {
    use axum::response::IntoResponse;
    let response = ProxyError::UpstreamError {
        status: 429,
        body: Some("{}".to_string()),
        headers: vec![("retry-after".to_string(), "7".to_string())],
    }
    .into_response();
    assert_eq!(response.status().as_u16(), 429);
    assert_eq!(response.headers()["retry-after"], "7");
}

#[test]
fn rate_limit_detection() {
    assert!(is_rate_limited(&ProxyError::UpstreamError {
        status: 429,
        body: None,
        headers: Vec::new(),
    }));
    assert!(!is_rate_limited(&ProxyError::UpstreamError {
        status: 503,
        body: None,
        headers: Vec::new(),
    }));
}

#[test]
fn redact_url_for_log_masks_credentials() {
    let r = redact_url_for_log("https://u:p@host/v1beta/models?key=SECRET&alt=sse");
    assert!(!r.contains("SECRET"), "{r}");
    assert!(!r.contains(":p@"), "{r}");
    assert!(r.contains("alt=sse"), "{r}");
}

#[test]
fn request_hop_by_hop_and_private_headers_are_detected() {
    for h in [
        "connection",
        "keep-alive",
        "proxy-authorization",
        "te",
        "upgrade",
        "x-forwarded-for",
        "x-real-ip",
        "cookie",
    ] {
        assert!(is_request_hop_by_hop_or_private(h), "{h}");
    }
    assert!(!is_request_hop_by_hop_or_private("anthropic-version"));
    assert!(!is_request_hop_by_hop_or_private("content-type"));

    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::CONNECTION,
        http::HeaderValue::from_static("keep-alive, X-Secret-Hop"),
    );
    assert_eq!(
        connection_listed_header_names(&headers),
        vec!["keep-alive".to_string(), "x-secret-hop".to_string()]
    );
}
use crate::database::Database;
use crate::provider::LocalProxyRequestOverrides;
use axum::http::header::{HeaderValue, ACCEPT};
use axum::http::HeaderMap;
use bytes::Bytes;
use http::StatusCode;
use serde_json::json;
use std::collections::HashMap;
use std::time::Duration;

fn test_provider_with_type(provider_type: Option<&str>) -> Provider {
    Provider {
        id: "provider-1".to_string(),
        name: "Provider 1".to_string(),
        settings_config: json!({}),
        website_url: None,
        category: None,
        created_at: None,
        sort_index: None,
        notes: None,
        meta: provider_type.map(|value| crate::provider::ProviderMeta {
            provider_type: Some(value.to_string()),
            ..Default::default()
        }),
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn test_forwarder(
    non_streaming_timeout: Duration,
    streaming_first_byte_timeout: Duration,
) -> RequestForwarder {
    let db = Arc::new(Database::memory().expect("memory db"));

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
        non_streaming_timeout,
        streaming_first_byte_timeout,
        max_attempts: 1,
        routing_override: None,
        inspector: None,
    }
}

#[test]
fn single_provider_retryable_log_uses_single_provider_code() {
    let error = ProxyError::UpstreamError {
        status: 429,
        body: Some(r#"{"error":{"message":"rate limit exceeded"}}"#.to_string()),
        headers: Vec::new(),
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
        .prepare_success_response_for_failover(response, false)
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
        .prepare_success_response_for_failover(response, false)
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

#[test]
fn codex_oauth_session_headers_match_codex_cache_identity() {
    let headers = build_codex_oauth_session_headers("session-123");
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        map.insert(name, value);
    }

    assert_eq!(
        map.get("session_id"),
        Some(&HeaderValue::from_static("session-123"))
    );
    assert_eq!(
        map.get("x-client-request-id"),
        Some(&HeaderValue::from_static("session-123"))
    );
    assert_eq!(
        map.get("x-codex-window-id"),
        Some(&HeaderValue::from_static("session-123:0"))
    );
}

#[test]
fn managed_account_upstream_rejects_proxy_managed_placeholder_header() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        HeaderValue::from_static("Bearer PROXY_MANAGED"),
    );

    let err = reject_proxy_placeholder_for_managed_account_upstream(
        "https://api.githubcopilot.com/chat/completions",
        &headers,
    )
    .expect_err("placeholder should be rejected before upstream");

    assert!(matches!(
        err,
        ProxyError::AuthError(message) if message.contains("PROXY_MANAGED")
    ));
}

#[test]
fn codex_oauth_upstream_rejects_proxy_managed_placeholder_header() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        HeaderValue::from_static("Bearer PROXY_MANAGED"),
    );

    let err = reject_proxy_placeholder_for_managed_account_upstream(
        "https://chatgpt.com/backend-api/codex/responses",
        &headers,
    )
    .expect_err("placeholder should be rejected before upstream");

    assert!(matches!(
        err,
        ProxyError::AuthError(message) if message.contains("PROXY_MANAGED")
    ));
}

#[test]
fn non_managed_upstream_allows_proxy_managed_placeholder_guard() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        HeaderValue::from_static("Bearer PROXY_MANAGED"),
    );

    reject_proxy_placeholder_for_managed_account_upstream(
        "https://api.example.com/v1/messages",
        &headers,
    )
    .expect("guard is scoped to managed-account upstreams");
}

#[test]
fn exact_header_case_preserved_for_native_claude_only() {
    let provider = test_provider_with_type(None);

    assert!(should_preserve_exact_header_case(
        "Claude",
        &provider,
        Some("anthropic"),
        false
    ));
    assert!(!should_preserve_exact_header_case(
        "Claude",
        &provider,
        Some("openai_responses"),
        false
    ));
    assert!(!should_preserve_exact_header_case(
        "Codex", &provider, None, false
    ));
    assert!(!should_preserve_exact_header_case(
        "Gemini", &provider, None, false
    ));
}

#[test]
fn exact_header_case_skipped_for_codex_oauth_and_copilot() {
    let codex_oauth = test_provider_with_type(Some("codex_oauth"));
    let copilot = test_provider_with_type(Some("github_copilot"));

    assert!(!should_preserve_exact_header_case(
        "Claude",
        &codex_oauth,
        Some("openai_responses"),
        false
    ));
    assert!(!should_preserve_exact_header_case(
        "Claude",
        &copilot,
        Some("openai_chat"),
        true
    ));
}

#[test]
fn rewrite_claude_transform_endpoint_strips_beta_for_chat_completions() {
    let (endpoint, passthrough_query) = rewrite_claude_transform_endpoint(
        "/v1/messages?beta=true&foo=bar",
        "openai_chat",
        false,
        &json!({ "model": "gpt-5.4" }),
    );

    assert_eq!(endpoint, "/v1/chat/completions?foo=bar");
    assert_eq!(passthrough_query.as_deref(), Some("foo=bar"));
}

#[test]
fn rewrite_claude_transform_endpoint_strips_beta_for_responses() {
    let (endpoint, passthrough_query) = rewrite_claude_transform_endpoint(
        "/claude/v1/messages?beta=true&x-id=1",
        "openai_responses",
        false,
        &json!({ "model": "gpt-5.4" }),
    );

    assert_eq!(endpoint, "/v1/responses?x-id=1");
    assert_eq!(passthrough_query.as_deref(), Some("x-id=1"));
}

#[test]
fn rewrite_codex_responses_endpoint_to_chat_preserves_query() {
    let (endpoint, passthrough_query) =
        rewrite_codex_responses_endpoint_to_chat("/v1/responses?foo=bar");

    assert_eq!(endpoint, "/chat/completions?foo=bar");
    assert_eq!(passthrough_query.as_deref(), Some("foo=bar"));
}

#[test]
fn prepend_claude_code_system_prompt_from_string() {
    let mut body = json!({ "system": "You are a Codex agent." });
    prepend_claude_code_system_prompt(&mut body);
    let system = body["system"].as_array().unwrap();
    assert_eq!(system[0]["text"], CLAUDE_CODE_SYSTEM_IDENTITY);
    assert_eq!(system[1]["text"], "You are a Codex agent.");
}

#[test]
fn prepend_claude_code_system_prompt_when_absent() {
    let mut body = json!({});
    prepend_claude_code_system_prompt(&mut body);
    let system = body["system"].as_array().unwrap();
    assert_eq!(system.len(), 1);
    assert_eq!(system[0]["text"], CLAUDE_CODE_SYSTEM_IDENTITY);
}

#[test]
fn prepend_claude_code_system_prompt_is_idempotent() {
    let mut body = json!({ "system": "orig" });
    prepend_claude_code_system_prompt(&mut body);
    prepend_claude_code_system_prompt(&mut body);
    let system = body["system"].as_array().unwrap();
    assert_eq!(system.len(), 2);
    assert_eq!(system[0]["text"], CLAUDE_CODE_SYSTEM_IDENTITY);
    assert_eq!(system[1]["text"], "orig");
}

#[test]
fn rewrite_codex_responses_endpoint_to_anthropic_preserves_query() {
    let (endpoint, passthrough_query) =
        rewrite_codex_responses_endpoint_to_anthropic("/responses?x=1");
    assert_eq!(endpoint, "/v1/messages?x=1");
    assert_eq!(passthrough_query.as_deref(), Some("x=1"));

    let (endpoint, _) = rewrite_codex_responses_endpoint_to_anthropic("/v1/responses");
    assert_eq!(endpoint, "/v1/messages");
}

#[test]
fn codex_anthropic_full_endpoint_guard_avoids_double_messages() {
    // On the Codex→Anthropic path a base URL already ending in `/v1/messages` (switch
    // off) must be treated as a full endpoint by the real `base_url_is_full_endpoint`.

    // Without the guard, build_url would concatenate the pasted endpoint with the
    // rewritten `/v1/messages` target, producing a broken double suffix.
    use super::super::providers::ProviderAdapter;
    let doubled = super::super::providers::CodexAdapter::new()
        .build_url("https://host.example/v1/messages", "/v1/messages");
    assert_eq!(doubled, "https://host.example/v1/messages/v1/messages");

    // With the guard, the pasted URL is used verbatim (plus preserved query). Includes
    // query/fragment/whitespace suffixes, which must not hide the endpoint (fix: a base
    // like `.../v1/messages?beta=true` previously evaded the suffix check).
    for base in [
        "https://host.example/v1/messages",
        "https://host.example/v1/messages/",
        "https://host.example/api/v1/messages", // prefixed gateway
        "https://host.example/v1/messages?beta=true",
        "https://host.example/v1/messages/?beta=true",
        "https://host.example/v1/messages#frag",
        "  https://host.example/v1/messages  ",
    ] {
        assert!(
            base_url_is_full_endpoint(base, "/v1/messages"),
            "expected full-endpoint match: {base:?}"
        );
    }
    assert_eq!(
        append_query_to_full_url("https://host.example/v1/messages", Some("x=1")),
        "https://host.example/v1/messages?x=1"
    );
    // A base URL that already carries its own query is preserved verbatim (no double
    // `/v1/messages`, query kept).
    assert_eq!(
        append_query_to_full_url("https://host.example/v1/messages?beta=true", None),
        "https://host.example/v1/messages?beta=true"
    );

    // A non-endpoint base (origin/prefix) must NOT match, so build_url still appends.
    assert!(!base_url_is_full_endpoint(
        "https://host.example",
        "/v1/messages"
    ));
    assert!(!base_url_is_full_endpoint(
        "https://host.example/v1",
        "/v1/messages"
    ));
    // The shared helper also backs the Chat path's `/chat/completions` guard.
    assert!(base_url_is_full_endpoint(
        "https://host.example/v1/chat/completions?api-version=2024",
        "/chat/completions"
    ));
}

#[test]
fn codex_client_fingerprint_headers_are_dropped_for_anthropic_upstreams() {
    // Codex/OpenAI fingerprints a native Claude Code client never sends → must drop.
    for header in [
        "originator",
        "session_id",
        "session-id",
        "thread-id",
        "conversation_id",
        "chatgpt-account-id",
        "x-openai-subagent",
        "x-client-request-id",
        "x-codex-window-id",
        "openai-beta",
        "openai-organization",
        "openai-project",
        "x-stainless-lang",
        "x-stainless-runtime",
        "x-codex-turn-id",
    ] {
        assert!(
            is_codex_client_fingerprint_header(header),
            "expected {header} to be dropped while impersonating Claude Code"
        );
    }

    // Headers a real Claude Code client sends (or that the forwarder rebuilds) must
    // NOT be caught by the denylist.
    for header in [
        "anthropic-version",
        "anthropic-beta",
        "user-agent",
        "accept",
        "content-type",
        "x-app",
    ] {
        assert!(
            !is_codex_client_fingerprint_header(header),
            "{header} must be preserved while impersonating Claude Code"
        );
    }
}

#[test]
fn codex_anthropic_2xx_error_envelope_is_detected_for_failover() {
    let body = br#"{"type":"error","error":{"type":"overloaded_error","message":"busy"}}"#;
    assert_eq!(
        codex_anthropic_error_envelope_message(body).as_deref(),
        Some("overloaded_error: busy")
    );
    assert!(
        codex_anthropic_error_envelope_message(br#"{"type":"message","content":[]}"#).is_none()
    );
}

#[test]
fn responses_2xx_failure_is_detected_for_failover() {
    assert_eq!(
        responses_error_envelope_message(
            br#"{"status":"failed","error":{"type":"server_error","message":"busy"},"output":[]}"#
        )
        .as_deref(),
        Some("server_error: busy")
    );
    assert_eq!(
        responses_error_envelope_message(br#"{"status":"cancelled","output":[]}"#).as_deref(),
        Some("cancelled: response generation was cancelled")
    );
    assert!(responses_error_envelope_message(
        br#"{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"output":[]}"#
    )
    .is_none());
    assert!(responses_error_envelope_message(
        br#"{"status":"completed","error":null,"output":[]}"#
    )
    .is_none());
}

#[test]
fn responses_stream_start_semantic_failure_is_retryable() {
    let created = concat!(
        "event: response.created\n",
        "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}"
    );
    assert!(inspect_responses_start_event(created).is_none());

    let failed = concat!(
        "event: response.failed\n",
        "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"type\":\"server_error\",\"message\":\"boom\"}}}"
    );
    assert!(matches!(
        inspect_responses_start_event(failed),
        Some(Err(ProxyError::TransformError(message))) if message.contains("boom")
    ));

    let delta = concat!(
        "event: response.output_text.delta\n",
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}"
    );
    assert!(matches!(inspect_responses_start_event(delta), Some(Ok(()))));
}

#[test]
fn responses_stream_start_accepts_unlabelled_whole_json() {
    assert!(matches!(
        inspect_responses_json_document(
            r#"{
                "status": "completed",

                "output": []
            }"#
        ),
        Some(Ok(()))
    ));
    assert!(inspect_responses_json_document(r#"{"status":"completed""#).is_none());

    let failed = inspect_responses_json_document(
        r#"{"status":"failed","error":{"message":"backend unavailable"}}"#,
    );
    assert!(
        matches!(failed, Some(Err(ProxyError::TransformError(message))) if message.contains("backend unavailable"))
    );
}

#[test]
fn codex_anthropic_cache_is_default_on_but_honors_sub_switch() {
    let default = codex_anthropic_cache_config(&OptimizerConfig::default());
    assert!(default.enabled);
    assert!(default.cache_injection);

    let disabled = codex_anthropic_cache_config(&OptimizerConfig {
        cache_injection: false,
        ..OptimizerConfig::default()
    });
    assert!(disabled.enabled);
    assert!(!disabled.cache_injection);
}

#[test]
fn invalid_client_history_is_not_retryable() {
    let forwarder = test_forwarder(Duration::ZERO, Duration::ZERO);
    let provider = test_provider_with_type(None);
    assert_eq!(
        forwarder.categorize_proxy_error(
            &ProxyError::InvalidRequest("invalid historical tool arguments".to_string()),
            &provider,
        ),
        ErrorCategory::NonRetryable
    );
}

/// REF-12: which upstream statuses and error kinds fail over to the next provider.
#[test]
fn failover_decision_table_by_status_and_error_kind() {
    let forwarder = test_forwarder(Duration::ZERO, Duration::ZERO);
    let provider = test_provider_with_type(None);
    let upstream = |status| ProxyError::UpstreamError {
        status,
        body: None,
        headers: Vec::new(),
    };
    for status in [400, 405, 406, 413, 414, 415, 422, 501] {
        assert_eq!(
            forwarder.categorize_proxy_error(&upstream(status), &provider),
            ErrorCategory::NonRetryable,
            "status {status} is the client's fault on every provider"
        );
    }
    for status in [401, 403, 404, 408, 409, 429, 451, 500, 502, 503, 504, 529] {
        assert_eq!(
            forwarder.categorize_proxy_error(&upstream(status), &provider),
            ErrorCategory::Retryable,
            "status {status} may succeed on another provider"
        );
    }
    for error in [
        ProxyError::Timeout("t".into()),
        ProxyError::ForwardFailed("f".into()),
        ProxyError::ProviderUnhealthy("u".into()),
        ProxyError::ConfigError("c".into()),
        ProxyError::TransformError("x".into()),
        ProxyError::AuthError("a".into()),
        ProxyError::StreamIdleTimeout(30),
    ] {
        assert_eq!(
            forwarder.categorize_proxy_error(&error, &provider),
            ErrorCategory::Retryable,
            "{error:?}"
        );
    }
    for error in [
        ProxyError::NoAvailableProvider,
        ProxyError::Internal("i".into()),
    ] {
        assert_eq!(
            forwarder.categorize_proxy_error(&error, &provider),
            ErrorCategory::NonRetryable,
            "{error:?}"
        );
    }
}

#[test]
fn official_codex_auth_failures_are_not_retryable() {
    let forwarder = test_forwarder(Duration::ZERO, Duration::ZERO);
    let mut provider = test_provider_with_type(None);
    provider.id = "codex-official".to_string();
    provider.category = Some("official".to_string());

    for error in [
        ProxyError::AuthError("restart Codex".to_string()),
        ProxyError::UpstreamError {
            status: 401,
            body: None,
            headers: Vec::new(),
        },
        ProxyError::UpstreamError {
            status: 403,
            body: None,
            headers: Vec::new(),
        },
    ] {
        assert_eq!(
            forwarder.categorize_proxy_error(&error, &provider),
            ErrorCategory::NonRetryable
        );
    }
}

#[test]
fn official_codex_rejects_stale_proxy_placeholder_with_restart_hint() {
    let mut headers = HeaderMap::new();
    headers.insert(
        http::header::AUTHORIZATION,
        HeaderValue::from_static("Bearer PROXY_MANAGED"),
    );
    let error = validate_codex_official_authorization(&headers)
        .expect_err("stale placeholder must be rejected");
    assert!(matches!(error, ProxyError::AuthError(message) if message.contains("重启 Codex")));
}

#[test]
fn rewrite_codex_responses_compact_endpoint_to_chat_preserves_query() {
    let (endpoint, passthrough_query) =
        rewrite_codex_responses_endpoint_to_chat("/v1/responses/compact?foo=bar");

    assert_eq!(endpoint, "/chat/completions?foo=bar");
    assert_eq!(passthrough_query.as_deref(), Some("foo=bar"));
}

#[test]
fn rewrite_claude_transform_endpoint_uses_copilot_path() {
    let (endpoint, passthrough_query) = rewrite_claude_transform_endpoint(
        "/v1/messages?beta=true&x-id=1",
        "anthropic",
        true,
        &json!({ "model": "claude-sonnet-4-6" }),
    );

    assert_eq!(endpoint, "/chat/completions?x-id=1");
    assert_eq!(passthrough_query.as_deref(), Some("x-id=1"));
}

#[test]
fn rewrite_claude_transform_endpoint_uses_copilot_responses_path() {
    let (endpoint, passthrough_query) = rewrite_claude_transform_endpoint(
        "/v1/messages?beta=true&x-id=1",
        "openai_responses",
        true,
        &json!({ "model": "gpt-5.4" }),
    );

    assert_eq!(endpoint, "/v1/responses?x-id=1");
    assert_eq!(passthrough_query.as_deref(), Some("x-id=1"));
}

#[test]
fn rewrite_claude_transform_endpoint_maps_gemini_generate_content() {
    let (endpoint, passthrough_query) = rewrite_claude_transform_endpoint(
        "/v1/messages?beta=true&x-id=1",
        "gemini_native",
        false,
        &json!({ "model": "gemini-2.5-pro" }),
    );

    assert_eq!(
        endpoint,
        "/v1beta/models/gemini-2.5-pro:generateContent?x-id=1"
    );
    assert_eq!(passthrough_query.as_deref(), Some("x-id=1"));
}

/// Regression: body.model arriving as the resource-name form
/// `models/gemini-2.5-pro` must not produce a doubled
/// `/v1beta/models/models/...` path.
#[test]
fn rewrite_claude_transform_endpoint_strips_gemini_model_resource_prefix() {
    let (endpoint, _) = rewrite_claude_transform_endpoint(
        "/v1/messages",
        "gemini_native",
        false,
        &json!({ "model": "models/gemini-2.5-pro" }),
    );

    assert_eq!(endpoint, "/v1beta/models/gemini-2.5-pro:generateContent");
}

#[test]
fn rewrite_claude_transform_endpoint_maps_gemini_streaming() {
    let (endpoint, passthrough_query) = rewrite_claude_transform_endpoint(
        "/v1/messages?beta=true",
        "gemini_native",
        false,
        &json!({ "model": "gemini-2.5-flash", "stream": true }),
    );

    assert_eq!(
        endpoint,
        "/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
    );
    assert_eq!(passthrough_query.as_deref(), Some("alt=sse"));
}

#[test]
fn append_query_to_full_url_preserves_existing_query_string() {
    let url = append_query_to_full_url("https://relay.example/api?foo=bar", Some("x-id=1"));

    assert_eq!(url, "https://relay.example/api?foo=bar&x-id=1");
}

#[test]
fn build_gemini_native_url_uses_origin_when_base_ends_with_v1beta() {
    let url = crate::proxy::gemini_url::build_gemini_native_url(
        "https://generativelanguage.googleapis.com/v1beta",
        "/v1beta/models/gemini-2.5-pro:generateContent",
    );

    assert_eq!(
        url,
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent"
    );
}

#[test]
fn build_gemini_native_url_uses_origin_when_base_already_contains_models_prefix() {
    let url = crate::proxy::gemini_url::build_gemini_native_url(
        "https://generativelanguage.googleapis.com/v1beta/models",
        "/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse",
    );

    assert_eq!(
        url,
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
    );
}

#[test]
fn resolve_gemini_native_url_keeps_opaque_full_url_as_is() {
    let url = crate::proxy::gemini_url::resolve_gemini_native_url(
        "https://relay.example/custom/generate-content",
        "/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse",
        true,
    );

    assert_eq!(url, "https://relay.example/custom/generate-content?alt=sse");
}

#[test]
fn force_identity_for_stream_flag_requests() {
    let headers = HeaderMap::new();

    assert!(should_force_identity_encoding(
        "/v1/responses",
        &json!({ "stream": true }),
        &headers
    ));
}

#[test]
fn force_identity_for_gemini_stream_endpoints() {
    let headers = HeaderMap::new();

    assert!(should_force_identity_encoding(
        "/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse",
        &json!({ "model": "gemini-2.5-pro" }),
        &headers
    ));
}

#[test]
fn streaming_request_detects_gemini_sse_without_body_stream_flag() {
    let headers = HeaderMap::new();

    assert!(is_streaming_request(
        "/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse",
        &json!({ "model": "gemini-2.5-pro" }),
        &headers
    ));
}

#[test]
fn force_identity_for_sse_accept_header() {
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));

    assert!(should_force_identity_encoding(
        "/v1/responses",
        &json!({ "model": "gpt-5" }),
        &headers
    ));
}

#[test]
fn non_streaming_requests_allow_automatic_compression() {
    let headers = HeaderMap::new();

    assert!(!should_force_identity_encoding(
        "/v1/responses",
        &json!({ "model": "gpt-5" }),
        &headers
    ));
}

// ==================== Copilot 动态 endpoint 路由相关测试 ====================

/// 验证 is_copilot 检测逻辑：通过 provider_type 判断
#[test]
fn copilot_detection_via_provider_type() {
    use crate::provider::{Provider, ProviderMeta};

    let provider = Provider {
        id: "test".to_string(),
        name: "Test Copilot".to_string(),
        settings_config: serde_json::json!({}),
        website_url: None,
        category: None,
        created_at: None,
        sort_index: None,
        notes: None,
        meta: Some(ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            ..Default::default()
        }),
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    };

    let is_copilot = provider
        .meta
        .as_ref()
        .and_then(|m| m.provider_type.as_deref())
        == Some("github_copilot");

    assert!(is_copilot, "应该通过 provider_type 检测为 Copilot");
}

/// 验证 is_copilot 检测逻辑：通过 base_url 判断
#[test]
fn copilot_detection_via_base_url() {
    let base_url = "https://api.githubcopilot.com";
    let is_copilot = base_url.contains("githubcopilot.com");
    assert!(is_copilot, "应该通过 base_url 检测为 Copilot");

    let non_copilot_url = "https://api.anthropic.com";
    let is_not_copilot = non_copilot_url.contains("githubcopilot.com");
    assert!(!is_not_copilot, "非 Copilot URL 不应被检测为 Copilot");
}

/// 验证企业版 endpoint（不包含 githubcopilot.com）场景下 is_copilot 仍然正确
#[test]
fn copilot_detection_for_enterprise_endpoint() {
    use crate::provider::{Provider, ProviderMeta};

    // 企业版场景：provider_type 是 github_copilot，但 base_url 可能是企业内部域名
    let provider = Provider {
        id: "enterprise".to_string(),
        name: "Enterprise Copilot".to_string(),
        settings_config: serde_json::json!({}),
        website_url: None,
        category: None,
        created_at: None,
        sort_index: None,
        notes: None,
        meta: Some(ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            ..Default::default()
        }),
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    };

    let enterprise_base_url = "https://copilot-api.corp.example.com";

    // is_copilot 应该通过 provider_type 检测成功，即使 base_url 不包含 githubcopilot.com
    let is_copilot = provider
        .meta
        .as_ref()
        .and_then(|m| m.provider_type.as_deref())
        == Some("github_copilot")
        || enterprise_base_url.contains("githubcopilot.com");

    assert!(
        is_copilot,
        "企业版 Copilot 应该通过 provider_type 被正确检测"
    );
}

/// 验证动态 endpoint 替换条件
#[test]
fn dynamic_endpoint_replacement_conditions() {
    // 条件：is_copilot && !is_full_url
    let test_cases = [
        (true, false, true, "Copilot + 非 full_url 应该替换"),
        (true, true, false, "Copilot + full_url 不应替换"),
        (false, false, false, "非 Copilot 不应替换"),
        (false, true, false, "非 Copilot + full_url 不应替换"),
    ];

    for (is_copilot, is_full_url, should_replace, desc) in test_cases {
        let will_replace = is_copilot && !is_full_url;
        assert_eq!(will_replace, should_replace, "{desc}");
    }
}

// ===== P3: forwarder 层 media 开关回归测试 =====
// 验证 gate 在 forwarder 这一层的"接线"，而非 media_sanitizer 纯函数本身。

fn forwarder_with_rectifier(config: RectifierConfig) -> RequestForwarder {
    let mut fwd = test_forwarder(Duration::from_secs(1), Duration::from_secs(1));
    fwd.rectifier_config = config;
    fwd
}

fn provider_with_settings(settings_config: Value) -> Provider {
    let mut p = test_provider_with_type(Some("anthropic"));
    p.settings_config = settings_config;
    p
}

fn body_with_image(model: &str) -> Value {
    json!({
        "model": model,
        "messages": [{
            "role": "user",
            "content": [
                { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "abc" } }
            ]
        }]
    })
}

fn body_with_codex_input_image(model: &str) -> Value {
    json!({
        "model": model,
        "input": [{
            "role": "user",
            "content": [
                { "type": "input_image", "image_url": "data:image/png;base64,abc" }
            ]
        }]
    })
}

fn image_unsupported_error() -> ProxyError {
    ProxyError::UpstreamError {
        status: 400,
        body: Some(
            r#"{"error":{"message":"This model does not support image input"}}"#.to_string(),
        ),
        headers: Vec::new(),
    }
}
#[test]
fn prevention_replaces_when_all_switches_on_and_model_in_heuristic_list() {
    let fwd = forwarder_with_rectifier(RectifierConfig::default());
    let provider = provider_with_settings(json!({}));
    let mut body = body_with_image("deepseek-v4-pro");

    let replaced = fwd.apply_media_prevention(&mut body, &provider);

    assert_eq!(replaced, 1, "默认全开 + 名单内模型应预替换");
    assert_eq!(body["messages"][0]["content"][0]["type"], "text");
}

#[test]
fn prevention_skipped_when_media_fallback_off() {
    // 关闭 request_media_fallback：即使名单命中也不预替换。
    let fwd = forwarder_with_rectifier(RectifierConfig {
        request_media_fallback: false,
        ..RectifierConfig::default()
    });
    let provider = provider_with_settings(json!({}));
    let mut body = body_with_image("deepseek-v4-pro");

    let replaced = fwd.apply_media_prevention(&mut body, &provider);

    assert_eq!(replaced, 0);
    assert_eq!(body["messages"][0]["content"][0]["type"], "image");
}

#[test]
fn prevention_skipped_when_master_switch_off() {
    let fwd = forwarder_with_rectifier(RectifierConfig {
        enabled: false,
        ..RectifierConfig::default()
    });
    let provider = provider_with_settings(json!({}));
    let mut body = body_with_image("deepseek-v4-pro");

    assert_eq!(fwd.apply_media_prevention(&mut body, &provider), 0);
    assert_eq!(body["messages"][0]["content"][0]["type"], "image");
}

#[test]
fn prevention_heuristic_off_skips_list_but_keeps_explicit_text_only() {
    // 关闭 request_media_heuristic：名单预测失效，但显式声明 text-only 仍预替换。
    let fwd = forwarder_with_rectifier(RectifierConfig {
        request_media_heuristic: false,
        ..RectifierConfig::default()
    });

    // (a) 名单内模型、无显式声明 → 不再预替换
    let bare_provider = provider_with_settings(json!({}));
    let mut list_body = body_with_image("deepseek-v4-pro");
    assert_eq!(
        fwd.apply_media_prevention(&mut list_body, &bare_provider),
        0,
        "heuristic 关闭后名单模型不应被预替换"
    );
    assert_eq!(list_body["messages"][0]["content"][0]["type"], "image");

    // (b) 显式声明 text-only → 仍预替换（声明驱动，不受 heuristic 开关影响）
    let declared_provider = provider_with_settings(json!({
        "models": [ { "id": "some-text-model", "input": ["text"] } ]
    }));
    let mut declared_body = body_with_image("some-text-model");
    assert_eq!(
        fwd.apply_media_prevention(&mut declared_body, &declared_provider),
        1,
        "显式 text-only 即使关闭 heuristic 也应预替换"
    );
    assert_eq!(declared_body["messages"][0]["content"][0]["type"], "text");
}

#[test]
fn reactive_triggers_when_all_switches_on() {
    let fwd = forwarder_with_rectifier(RectifierConfig::default());
    let body = body_with_image("any-model");
    assert!(fwd.media_retry_should_trigger("Claude", false, &body, &image_unsupported_error()));
}

#[test]
fn reactive_triggers_for_codex_image_url_deserialize_errors() {
    let fwd = forwarder_with_rectifier(RectifierConfig::default());
    let body = body_with_codex_input_image("deepseek-v4-flash");
    let error = ProxyError::UpstreamError {
        status: 400,
        body: Some(
            r#"{"error":{"message":"Failed to deserialize the JSON body into the target type: messages[11]: unknown variant image_url, expected text"}}"#
                .to_string(),
        ),
        headers: Vec::new(),
    };

    assert!(fwd.media_retry_should_trigger("Codex", false, &body, &error));
}

#[test]
fn reactive_skipped_when_media_fallback_off() {
    // 关闭 request_media_fallback：上游报图片错误也不触发兜底重试。
    let fwd = forwarder_with_rectifier(RectifierConfig {
        request_media_fallback: false,
        ..RectifierConfig::default()
    });
    let body = body_with_image("any-model");
    assert!(!fwd.media_retry_should_trigger("Claude", false, &body, &image_unsupported_error()));
}

#[test]
fn reactive_skipped_when_master_switch_off() {
    let fwd = forwarder_with_rectifier(RectifierConfig {
        enabled: false,
        ..RectifierConfig::default()
    });
    let body = body_with_image("any-model");
    assert!(!fwd.media_retry_should_trigger("Claude", false, &body, &image_unsupported_error()));
}

#[test]
fn reactive_unaffected_by_heuristic_switch() {
    // 关闭 request_media_heuristic 不影响反应式兜底——它是上游实测错误后的恢复，不是预测。
    let fwd = forwarder_with_rectifier(RectifierConfig {
        request_media_heuristic: false,
        ..RectifierConfig::default()
    });
    let body = body_with_image("any-model");
    assert!(fwd.media_retry_should_trigger("Claude", false, &body, &image_unsupported_error()));
}

#[test]
fn retry_after_accepts_seconds_and_http_dates() {
    use chrono::TimeZone;
    let now = chrono::Utc
        .with_ymd_and_hms(2026, 10, 21, 7, 28, 0)
        .unwrap();
    assert_eq!(
        parse_retry_after("7", now),
        Some(std::time::Duration::from_secs(7))
    );
    assert_eq!(
        parse_retry_after("Wed, 21 Oct 2026 07:28:30 GMT", now),
        Some(std::time::Duration::from_secs(30))
    );
    // 过去的时间 / 非法值 → 不冷却；超长值封顶 120 s
    assert_eq!(
        parse_retry_after("Wed, 21 Oct 2026 07:00:00 GMT", now),
        None
    );
    assert_eq!(parse_retry_after("soon", now), None);
    assert_eq!(
        parse_retry_after("9999", now),
        Some(std::time::Duration::from_secs(120))
    );
}

/// REF-12: after a rectifier retry fails, only upstream/network faults fail over
/// to the next provider; anything that means "the request itself is still bad"
/// goes straight back to the client.
#[test]
fn rectifier_retry_failover_decision() {
    let upstream = |status: u16| ProxyError::UpstreamError {
        status,
        body: None,
        headers: vec![],
    };
    for err in [
        ProxyError::Timeout("t".into()),
        ProxyError::ForwardFailed("f".into()),
        upstream(500),
        upstream(502),
        upstream(529),
    ] {
        assert!(rectifier_retry_should_fail_over(&err), "{err:?}");
    }
    for err in [
        upstream(400),
        upstream(401),
        upstream(413),
        upstream(429),
        upstream(499),
        ProxyError::InvalidRequest("bad".into()),
        ProxyError::TransformError("x".into()),
        ProxyError::PayloadTooLarge("big".into()),
        ProxyError::AuthError("key".into()),
    ] {
        assert!(!rectifier_retry_should_fail_over(&err), "{err:?}");
    }
}

/// REF-12: upstream URL choice — append the endpoint normally, but never append
/// it to a base URL that already is the full endpoint.
#[test]
fn resolve_upstream_url_decisions() {
    let join = |base: &str, endpoint: &str| format!("{}{endpoint}", base.trim_end_matches('/'));
    let inputs = |base: &'static str, chat: bool, anth: bool, full: bool| UpstreamUrlInputs {
        base_url: base,
        effective_endpoint: "/v1/messages",
        passthrough_query: Some("beta=true"),
        is_full_url: full,
        gemini_native: false,
        codex_responses_to_chat: chat,
        codex_responses_to_anthropic: anth,
        build_url: &join,
    };
    // normal: adapter joins base + endpoint
    assert_eq!(
        resolve_upstream_url(inputs("https://gw.example/", false, false, false)),
        "https://gw.example/v1/messages"
    );
    // user switched "full URL" on: no endpoint appended, query preserved
    assert_eq!(
        resolve_upstream_url(inputs("https://gw.example/custom", false, false, true)),
        "https://gw.example/custom?beta=true"
    );
    // Codex → Anthropic with a pasted full endpoint but the switch off: no double append
    assert_eq!(
        resolve_upstream_url(inputs(
            "https://gw.example/api/v1/messages",
            false,
            true,
            false
        )),
        "https://gw.example/api/v1/messages?beta=true"
    );
    // Codex → Chat with a pasted /chat/completions endpoint
    assert_eq!(
        resolve_upstream_url(inputs(
            "https://gw.example/v1/chat/completions",
            true,
            false,
            false
        )),
        "https://gw.example/v1/chat/completions?beta=true"
    );
    // the full-endpoint fallback only applies on the matching conversion path
    assert_eq!(
        resolve_upstream_url(inputs(
            "https://gw.example/v1/messages",
            false,
            false,
            false
        )),
        "https://gw.example/v1/messages/v1/messages"
    );
}
