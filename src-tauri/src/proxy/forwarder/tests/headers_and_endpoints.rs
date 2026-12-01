use super::*;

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
        true,
        &provider,
        Some("anthropic"),
        false
    ));
    assert!(!should_preserve_exact_header_case(
        true,
        &provider,
        Some("openai_responses"),
        false
    ));
    assert!(!should_preserve_exact_header_case(
        false, &provider, None, false
    ));
    assert!(!should_preserve_exact_header_case(
        false, &provider, None, false
    ));
}

#[test]
fn exact_header_case_skipped_for_codex_oauth_and_copilot() {
    let codex_oauth = test_provider_with_type(Some("codex_oauth"));
    let copilot = test_provider_with_type(Some("github_copilot"));

    assert!(!should_preserve_exact_header_case(
        true,
        &codex_oauth,
        Some("openai_responses"),
        false
    ));
    assert!(!should_preserve_exact_header_case(
        true,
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
    use super::super::super::providers::ProviderAdapter;
    let doubled = super::super::super::providers::CodexAdapter::new()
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
