//! 转发器的无状态辅助函数：端点改写、错误摘要、请求头/体覆盖、日志摘要等。
//!
//! 从 `proxy/forwarder.rs` 拆出（REF-12）。

#[allow(unused_imports)]
use super::*;

/// 从 ProxyError 中提取错误消息
pub(super) fn extract_error_message(error: &ProxyError) -> Option<String> {
    match error {
        ProxyError::UpstreamError { body, .. } => body.clone(),
        _ => Some(error.to_string()),
    }
}

/// 检测 Provider 是否为 Bedrock（通过 CLAUDE_CODE_USE_BEDROCK 环境变量判断）
pub(super) fn is_bedrock_provider(provider: &Provider) -> bool {
    provider
        .settings_config
        .get("env")
        .and_then(|e| e.get("CLAUDE_CODE_USE_BEDROCK"))
        .and_then(|v| v.as_str())
        .map(|v| v == "1")
        .unwrap_or(false)
}

pub(super) fn build_retryable_failure_log(
    provider_name: &str,
    attempted_providers: usize,
    total_providers: usize,
    error: &ProxyError,
) -> (&'static str, String) {
    let error_summary = summarize_proxy_error(error);

    if total_providers <= 1 {
        (
            log_fwd::SINGLE_PROVIDER_FAILED,
            format!("Provider {provider_name} 请求失败: {error_summary}"),
        )
    } else {
        (
            log_fwd::PROVIDER_FAILED_RETRY,
            format!(
                "Provider {provider_name} 失败，继续尝试下一个 ({attempted_providers}/{total_providers}): {error_summary}"
            ),
        )
    }
}

pub(super) fn build_terminal_failure_log(
    attempted_providers: usize,
    total_providers: usize,
    last_error: Option<&ProxyError>,
) -> Option<(&'static str, String)> {
    if total_providers <= 1 {
        return None;
    }

    let error_summary = last_error
        .map(summarize_proxy_error)
        .unwrap_or_else(|| "未知错误".to_string());

    Some((
        log_fwd::ALL_PROVIDERS_FAILED,
        format!(
            "已尝试 {attempted_providers}/{total_providers} 个 Provider，均失败。最后错误: {error_summary}"
        ),
    ))
}

pub(super) fn summarize_proxy_error(error: &ProxyError) -> String {
    match error {
        ProxyError::UpstreamError { status, body, .. } => {
            let body_summary = body
                .as_deref()
                .map(summarize_upstream_body)
                .filter(|summary| !summary.is_empty());

            match body_summary {
                Some(summary) => format!("上游 HTTP {status}: {summary}"),
                None => format!("上游 HTTP {status}"),
            }
        }
        ProxyError::Timeout(message) => {
            format!("请求超时: {}", summarize_text_for_log(message, 180))
        }
        ProxyError::ForwardFailed(message) => {
            format!("请求转发失败: {}", summarize_text_for_log(message, 180))
        }
        ProxyError::TransformError(message) => {
            format!("响应转换失败: {}", summarize_text_for_log(message, 180))
        }
        ProxyError::ConfigError(message) => {
            format!("配置错误: {}", summarize_text_for_log(message, 180))
        }
        ProxyError::AuthError(message) => {
            format!("认证失败: {}", summarize_text_for_log(message, 180))
        }
        _ => summarize_text_for_log(&error.to_string(), 180),
    }
}

pub(super) fn summarize_upstream_body(body: &str) -> String {
    if let Ok(json_body) = serde_json::from_str::<Value>(body) {
        if let Some(message) = extract_json_error_message(&json_body) {
            return summarize_text_for_log(&message, 180);
        }

        if let Ok(compact_json) = serde_json::to_string(&json_body) {
            return summarize_text_for_log(&compact_json, 180);
        }
    }

    summarize_text_for_log(body, 180)
}

pub(super) fn extract_json_error_message(body: &Value) -> Option<String> {
    let candidates = [
        body.pointer("/error/message"),
        body.pointer("/message"),
        body.pointer("/detail"),
        body.pointer("/error"),
    ];

    candidates
        .into_iter()
        .flatten()
        .find_map(|value| value.as_str().map(ToString::to_string))
}

pub(super) fn split_endpoint_and_query(endpoint: &str) -> (&str, Option<&str>) {
    endpoint
        .split_once('?')
        .map_or((endpoint, None), |(path, query)| (path, Some(query)))
}

pub(super) fn strip_beta_query(query: Option<&str>) -> Option<String> {
    let filtered = query.map(|query| {
        query
            .split('&')
            .filter(|pair| !pair.is_empty() && !pair.starts_with("beta="))
            .collect::<Vec<_>>()
            .join("&")
    });

    match filtered.as_deref() {
        Some("") | None => None,
        Some(_) => filtered,
    }
}

pub(super) fn is_claude_messages_path(path: &str) -> bool {
    matches!(path, "/v1/messages" | "/claude/v1/messages")
}

pub(super) fn rewrite_codex_responses_endpoint_to_chat(endpoint: &str) -> (String, Option<String>) {
    let (_path, query) = split_endpoint_and_query(endpoint);
    let passthrough_query = query.map(ToString::to_string);
    let target_path = "/chat/completions";
    let rewritten = match passthrough_query.as_deref() {
        Some(query) if !query.is_empty() => format!("{target_path}?{query}"),
        _ => target_path.to_string(),
    };

    (rewritten, passthrough_query)
}

/// Claude Code client fingerprint (used for Codex→Anthropic emulation to pass a
/// gateway's "Claude Code only" check).
pub(super) const CLAUDE_CODE_USER_AGENT: &str = "claude-cli/1.0.119 (external, cli)";
pub(super) const CLAUDE_CODE_SYSTEM_IDENTITY: &str =
    "You are Claude Code, Anthropic's official CLI for Claude.";

/// Insert the Claude Code identity as the first line before the `system` field in
/// the Anthropic request body.
///
/// Anthropic subscription/OAuth plans require the first system block to be exactly
/// this identity line. After conversion `system` is a string (from Codex
/// instructions); normalize it into an array here: [identity line, original system...].
pub(super) fn prepend_claude_code_system_prompt(body: &mut Value) {
    let identity = serde_json::json!({ "type": "text", "text": CLAUDE_CODE_SYSTEM_IDENTITY });
    let mut blocks: Vec<Value> = vec![identity];
    match body.get("system") {
        Some(Value::String(existing)) if !existing.is_empty() => {
            blocks.push(serde_json::json!({ "type": "text", "text": existing }));
        }
        Some(Value::Array(existing)) => {
            // Idempotent: skip re-injection if the first block is already the identity line.
            if existing
                .first()
                .and_then(|b| b.get("text"))
                .and_then(|t| t.as_str())
                == Some(CLAUDE_CODE_SYSTEM_IDENTITY)
            {
                return;
            }
            blocks.extend(existing.iter().cloned());
        }
        _ => {}
    }
    body["system"] = Value::Array(blocks);
}

/// Headers a native Claude Code client never sends but the Codex/OpenAI CLI (and its
/// stainless SDK layer) do. Dropped for every Codex→Anthropic request so the upstream sees a
/// clean Anthropic client fingerprint. Centralized here so the set stays in one place and future
/// additions can't miss a code path. `key_str` is already lowercased by the http crate.
/// Whether `base_url` already ends in `endpoint_suffix` (e.g. `/v1/messages` or
/// `/chat/completions`), ignoring surrounding whitespace, any `?query`/`#fragment`, and a
/// trailing slash. Used to avoid double-appending the endpoint when a user pastes a full
/// URL but leaves the "full URL" switch off (`.../v1/messages` → `.../v1/messages/v1/messages`,
/// a non-retryable 400). `endpoint_suffix` must be lowercase.
pub(super) fn base_url_is_full_endpoint(base_url: &str, endpoint_suffix: &str) -> bool {
    let trimmed = base_url.trim();
    // Match against the path only: a `?query`/`#fragment` on a full endpoint URL must not
    // hide the suffix (`.../v1/messages?beta=true` still ends in the endpoint).
    let path = match trimmed.split_once(['?', '#']) {
        Some((head, _)) => head,
        None => trimmed,
    };
    path.trim_end_matches('/')
        .to_ascii_lowercase()
        .ends_with(endpoint_suffix)
}

pub(super) fn is_codex_client_fingerprint_header(key_str: &str) -> bool {
    matches!(
        key_str,
        "originator"
            | "session_id"
            | "session-id"
            | "thread-id"
            | "conversation_id"
            | "chatgpt-account-id"
            | "x-openai-subagent"
            | "x-client-request-id"
            | "openai-beta"
            | "openai-organization"
            | "openai-project"
    ) || key_str.starts_with("x-stainless-")
        || key_str.starts_with("x-codex-")
}

pub(super) fn codex_anthropic_error_envelope_message(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    if value.get("type").and_then(Value::as_str) != Some("error") && value.get("error").is_none() {
        return None;
    }
    let error = value.get("error").unwrap_or(&value);
    let error_type = error.get("type").and_then(Value::as_str).unwrap_or("error");
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| error.to_string());
    Some(format!("{error_type}: {message}"))
}

pub(super) fn responses_error_envelope_message(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let status = value.get("status").and_then(Value::as_str);
    let has_error = value.get("error").is_some_and(|error| !error.is_null());
    if !matches!(status, Some("failed" | "cancelled")) && !has_error {
        return None;
    }

    let error = value.get("error").unwrap_or(&value);
    let error_type = error
        .get("type")
        .and_then(Value::as_str)
        .or_else(|| error.get("code").and_then(Value::as_str))
        .unwrap_or_else(|| status.unwrap_or("error"));
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .filter(|message| !message.trim().is_empty())
        .unwrap_or(match status {
            Some("cancelled") => "response generation was cancelled",
            _ => "response generation failed",
        });
    Some(format!("{error_type}: {message}"))
}

/// Prompt caching is part of the Codex→Anthropic protocol bridge rather than an
/// optional Bedrock optimizer. Codex requests do not contain Anthropic
/// `cache_control`, so keep bridge caching on by default while still honoring the
/// dedicated cache-injection switch. Injected breakpoints always use Anthropic's
/// standard 5-minute TTL.
pub(super) fn codex_anthropic_cache_config(config: &OptimizerConfig) -> OptimizerConfig {
    OptimizerConfig {
        enabled: true,
        thinking_optimizer: false,
        cache_injection: config.cache_injection,
    }
}

/// A streaming request may receive a whole JSON document even when the gateway
/// omits `application/json`. `None` means either "not JSON" or "not complete yet";
/// a parsed document is safe to commit unless it is a semantic failure envelope.
pub(super) fn inspect_responses_json_document(buffer: &str) -> Option<Result<(), ProxyError>> {
    let trimmed = buffer.trim();
    if !matches!(trimmed.as_bytes().first(), Some(b'{') | Some(b'[')) {
        return None;
    }
    let _: Value = serde_json::from_str(trimmed).ok()?;
    if let Some(message) = responses_error_envelope_message(trimmed.as_bytes()) {
        return Some(Err(ProxyError::TransformError(format!(
            "Responses upstream returned a 2xx failure: {message}"
        ))));
    }
    Some(Ok(()))
}

/// Inspect one complete Responses SSE block while the response is still inside
/// the retry loop. `None` means the event is lifecycle-only and priming should
/// continue; `Some(Ok(()))` means it is safe to commit/replay the stream.
pub(super) fn inspect_responses_start_event(block: &str) -> Option<Result<(), ProxyError>> {
    let mut named_event = None;
    let mut data_lines = Vec::new();
    for line in block.lines() {
        if let Some(event) = crate::proxy::sse::strip_sse_field(line, "event") {
            named_event = Some(event.trim().to_string());
        } else if let Some(data) = crate::proxy::sse::strip_sse_field(line, "data") {
            data_lines.push(data);
        }
    }
    if data_lines.is_empty() {
        return None;
    }
    let value: Value = match serde_json::from_str(&data_lines.join("\n")) {
        Ok(value) => value,
        Err(_) => return None,
    };
    let event = named_event
        .as_deref()
        .filter(|event| !event.is_empty())
        .or_else(|| value.get("type").and_then(Value::as_str))
        .unwrap_or("");

    let response = value.get("response").unwrap_or(&value);
    if matches!(
        response.get("status").and_then(Value::as_str),
        Some("failed" | "cancelled")
    ) || response.get("error").is_some_and(|error| !error.is_null())
    {
        let error = response.get("error").unwrap_or(response);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.as_str())
            .unwrap_or("Responses upstream failed before output");
        let error_type = error
            .get("type")
            .and_then(Value::as_str)
            .or_else(|| error.get("code").and_then(Value::as_str))
            .or_else(|| response.get("status").and_then(Value::as_str))
            .unwrap_or("upstream_error");
        return Some(Err(ProxyError::TransformError(format!(
            "Responses upstream {error_type}: {message}"
        ))));
    }

    match event {
        "response.failed" | "error" => {
            let error = response.get("error").unwrap_or(response);
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| error.as_str())
                .unwrap_or("Responses upstream emitted an error before output");
            let error_type = error
                .get("type")
                .and_then(Value::as_str)
                .or_else(|| error.get("code").and_then(Value::as_str))
                .unwrap_or("upstream_error");
            Some(Err(ProxyError::TransformError(format!(
                "Responses upstream {error_type}: {message}"
            ))))
        }
        "response.created" | "response.in_progress" | "response.queued" => None,
        "" => None,
        // Productive output, incomplete, and completed terminals are all safe to
        // expose. Mid-stream failures after this point are surfaced by the converter
        // but intentionally do not switch providers.
        _ => Some(Ok(())),
    }
}

/// Rewrite Codex's `/responses` (and variants) to Anthropic's `/v1/messages`, preserving the query.
pub(super) fn rewrite_codex_responses_endpoint_to_anthropic(
    endpoint: &str,
) -> (String, Option<String>) {
    let (_path, query) = split_endpoint_and_query(endpoint);
    let passthrough_query = query.map(ToString::to_string);
    let target_path = "/v1/messages";
    let rewritten = match passthrough_query.as_deref() {
        Some(query) if !query.is_empty() => format!("{target_path}?{query}"),
        _ => target_path.to_string(),
    };

    (rewritten, passthrough_query)
}

pub(super) fn rewrite_claude_transform_endpoint(
    endpoint: &str,
    api_format: &str,
    is_copilot: bool,
    body: &Value,
) -> (String, Option<String>) {
    let (path, query) = split_endpoint_and_query(endpoint);
    let passthrough_query = if is_claude_messages_path(path) {
        strip_beta_query(query)
    } else {
        query.map(ToString::to_string)
    };

    if !is_claude_messages_path(path) {
        return (endpoint.to_string(), passthrough_query);
    }

    if api_format == "gemini_native" {
        let model = crate::proxy::providers::transform_gemini::extract_gemini_model(body)
            .unwrap_or("unknown");
        // Accept both bare ids (`gemini-2.5-pro`) and the resource-name
        // form (`models/gemini-2.5-pro`) that Gemini SDKs emit. See
        // `normalize_gemini_model_id` for rationale.
        let model = crate::proxy::gemini_url::normalize_gemini_model_id(model);
        let is_stream = body
            .get("stream")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let target_path = if is_stream {
            format!("/v1beta/models/{model}:streamGenerateContent")
        } else {
            format!("/v1beta/models/{model}:generateContent")
        };

        let rewritten_query = merge_query_params(
            passthrough_query.as_deref(),
            if is_stream { Some("alt=sse") } else { None },
        );

        let rewritten = match rewritten_query.as_deref() {
            Some(query) if !query.is_empty() => format!("{target_path}?{query}"),
            _ => target_path,
        };

        return (rewritten, rewritten_query);
    }

    let target_path = if is_copilot && api_format == "openai_responses" {
        "/v1/responses"
    } else if is_copilot {
        "/chat/completions"
    } else if api_format == "openai_responses" {
        "/v1/responses"
    } else {
        "/v1/chat/completions"
    };

    let rewritten = match passthrough_query.as_deref() {
        Some(query) if !query.is_empty() => format!("{target_path}?{query}"),
        _ => target_path.to_string(),
    };

    (rewritten, passthrough_query)
}

pub(super) fn merge_query_params(
    base_query: Option<&str>,
    extra_param: Option<&str>,
) -> Option<String> {
    let mut params: Vec<String> = base_query
        .into_iter()
        .flat_map(|query| query.split('&'))
        .filter(|pair| !pair.is_empty())
        .filter(|pair| !pair.starts_with("alt="))
        .map(ToString::to_string)
        .collect();

    if let Some(extra_param) = extra_param {
        params.push(extra_param.to_string());
    }

    if params.is_empty() {
        None
    } else {
        Some(params.join("&"))
    }
}

pub(super) fn append_query_to_full_url(base_url: &str, query: Option<&str>) -> String {
    match query {
        Some(query) if !query.is_empty() => {
            if base_url.contains('?') {
                format!("{base_url}&{query}")
            } else {
                format!("{base_url}?{query}")
            }
        }
        _ => base_url.to_string(),
    }
}

pub(super) fn build_codex_oauth_session_headers(
    session_id: &str,
) -> Vec<(http::HeaderName, http::HeaderValue)> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return Vec::new();
    }

    let mut headers = Vec::new();
    if let Ok(value) = http::HeaderValue::from_str(session_id) {
        headers.push((http::HeaderName::from_static("session_id"), value.clone()));
        headers.push((http::HeaderName::from_static("x-client-request-id"), value));
    }

    let window_id = format!("{session_id}:0");
    if let Ok(value) = http::HeaderValue::from_str(&window_id) {
        headers.push((http::HeaderName::from_static("x-codex-window-id"), value));
    }

    headers
}

pub(super) fn reject_proxy_placeholder_for_managed_account_upstream(
    url: &str,
    headers: &http::HeaderMap,
) -> Result<(), ProxyError> {
    if !is_managed_account_upstream_url(url) || !headers_contain_proxy_placeholder(headers) {
        return Ok(());
    }

    Err(ProxyError::AuthError(
        "Managed account proxy auth was not resolved; PROXY_MANAGED must not be sent upstream"
            .to_string(),
    ))
}

pub(super) fn is_managed_account_upstream_url(url: &str) -> bool {
    let Ok(uri) = url.parse::<http::Uri>() else {
        return false;
    };

    let Some(host) = uri.host().map(str::to_ascii_lowercase) else {
        return false;
    };

    host == "githubcopilot.com"
        || host.ends_with(".githubcopilot.com")
        || (host == "chatgpt.com" && uri.path().starts_with("/backend-api/codex"))
}

pub(super) fn headers_contain_proxy_placeholder(headers: &http::HeaderMap) -> bool {
    headers.values().any(|value| {
        value
            .to_str()
            .map(|value| value.contains(PROXY_AUTH_PLACEHOLDER))
            .unwrap_or(false)
    })
}

pub(super) fn should_preserve_exact_header_case(
    adapter_name: &str,
    provider: &Provider,
    resolved_claude_api_format: Option<&str>,
    is_copilot: bool,
) -> bool {
    if matches!(adapter_name, "Codex" | "Gemini" | "Additive") {
        return false;
    }

    if is_copilot || provider.is_codex_oauth() {
        return false;
    }

    matches!(resolved_claude_api_format, None | Some("anthropic"))
}

pub(super) fn is_streaming_request(
    endpoint: &str,
    body: &Value,
    headers: &axum::http::HeaderMap,
) -> bool {
    if body
        .get("stream")
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    {
        return true;
    }

    if endpoint.contains("streamGenerateContent") || endpoint.contains("alt=sse") {
        return true;
    }

    headers
        .get(axum::http::header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .map(|accept| accept.contains("text/event-stream"))
        .unwrap_or(false)
}

/// 上游是否返回了限流（429）
/// 上游错误响应中需要透传给客户端的头（PRX-04）：客户端 SDK 依赖它们做退避重试。
pub(crate) fn forwardable_error_headers(headers: &http::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| is_forwardable_error_header(name.as_str()))
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|v| (name.as_str().to_string(), v.to_string()))
        })
        .collect()
}

pub(super) fn is_forwardable_error_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "retry-after" | "x-should-retry" | "request-id" | "x-request-id"
    ) || name.starts_with("anthropic-ratelimit-")
        || name.starts_with("x-ratelimit-")
}

/// 从 `Retry-After` 解析冷却时长（仅支持秒数形式），上限 120 秒。
pub(crate) fn retry_after_cooldown(error: &ProxyError) -> Option<std::time::Duration> {
    let ProxyError::UpstreamError { headers, .. } = error else {
        return None;
    };
    let value = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
        .map(|(_, v)| v.trim())?;
    parse_retry_after(value, chrono::Utc::now())
}

/// `Retry-After` 支持两种形式：秒数或 HTTP-date（PRX-04）；上限 120 s
pub(crate) fn parse_retry_after(
    value: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<std::time::Duration> {
    const MAX_SECS: f64 = 120.0;
    let secs = match value.parse::<f64>() {
        Ok(secs) => secs,
        // HTTP-date（IMF-fixdate，如 `Wed, 21 Oct 2026 07:28:00 GMT`）与 RFC 2822 兼容
        Err(_) => {
            let at = chrono::DateTime::parse_from_rfc2822(value).ok()?;
            (at.with_timezone(&chrono::Utc) - now).num_milliseconds() as f64 / 1000.0
        }
    };
    (secs.is_finite() && secs > 0.0).then(|| std::time::Duration::from_secs_f64(secs.min(MAX_SECS)))
}

pub(crate) fn is_rate_limited(error: &ProxyError) -> bool {
    matches!(error, ProxyError::UpstreamError { status: 429, .. })
}

/// 日志用：遮蔽 URL 中的凭据类查询参数与 userinfo
pub(crate) fn redact_url_for_log(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(mut parsed) => {
            if !parsed.username().is_empty() || parsed.password().is_some() {
                let _ = parsed.set_username("***");
                let _ = parsed.set_password(None);
            }
            if parsed.query().is_some() {
                let pairs: Vec<(String, String)> = parsed
                    .query_pairs()
                    .map(|(k, v)| {
                        let lower = k.to_ascii_lowercase();
                        let sensitive = matches!(
                            lower.as_str(),
                            "key" | "api_key" | "apikey" | "access_token" | "token" | "sig"
                        );
                        (
                            k.into_owned(),
                            if sensitive {
                                "***".to_string()
                            } else {
                                v.into_owned()
                            },
                        )
                    })
                    .collect();
                parsed.query_pairs_mut().clear().extend_pairs(pairs);
            }
            parsed.to_string()
        }
        Err(_) => url.split('?').next().unwrap_or(url).to_string(),
    }
}

/// 请求方向上必须剥离的头：逐跳头、本地代理凭据、客户端 IP 与 Cookie。
pub(crate) fn is_request_hop_by_hop_or_private(name: &str) -> bool {
    matches!(
        name,
        "connection"
            | "keep-alive"
            | "proxy-connection"
            | "proxy-authorization"
            | "proxy-authenticate"
            | "te"
            | "trailer"
            | "upgrade"
            | "x-forwarded-for"
            | "x-real-ip"
            | "cookie"
            // 请求检查器的回放钉选头（PRX-F3），只在本地代理内部有效
            | crate::proxy::inspector::REPLAY_HEADER
    )
}

/// 解析 `Connection:` 头中声明的逐跳头名称（小写）
pub(crate) fn connection_listed_header_names(headers: &http::HeaderMap) -> Vec<String> {
    headers
        .get_all(http::header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|n| n.trim().to_ascii_lowercase())
        .filter(|n| !n.is_empty())
        .collect()
}

#[cfg(test)]
pub(super) fn should_force_identity_encoding(
    endpoint: &str,
    body: &Value,
    headers: &axum::http::HeaderMap,
) -> bool {
    is_streaming_request(endpoint, body, headers)
}

pub(super) fn map_reqwest_send_error(error: reqwest::Error) -> ProxyError {
    if error.is_timeout() {
        ProxyError::Timeout(format!("请求超时: {error}"))
    } else if error.is_connect() {
        ProxyError::ForwardFailed(format!("连接失败: {error}"))
    } else {
        ProxyError::ForwardFailed(error.to_string())
    }
}

pub(super) fn summarize_text_for_log(text: &str, max_chars: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = normalized.trim();

    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }

    let truncated: String = trimmed.chars().take(max_chars).collect();
    let truncated = truncated.trim_end();
    format!("{truncated}...")
}

pub(super) fn apply_local_proxy_body_overrides(
    body: &mut Value,
    overrides: &LocalProxyRequestOverrides,
) -> bool {
    let Some(override_body) = overrides.body.as_ref() else {
        return false;
    };

    if !override_body.is_object() {
        log::warn!("[LocalProxyOverrides] Ignoring body override because it is not an object");
        return false;
    }

    merge_json_override(body, override_body)
}

pub(super) fn merge_json_override(target: &mut Value, patch: &Value) -> bool {
    merge_json_override_inner(target, patch, true)
}

pub(super) fn merge_json_override_inner(
    target: &mut Value,
    patch: &Value,
    is_top_level: bool,
) -> bool {
    match (target, patch) {
        (Value::Object(target_map), Value::Object(patch_map)) => {
            let mut changed = false;
            for (key, patch_value) in patch_map {
                if is_top_level && key == "stream" {
                    log::warn!(
                        "[LocalProxyOverrides] Ignoring body override for protected field: stream"
                    );
                    continue;
                }
                match target_map.get_mut(key) {
                    Some(target_value) => {
                        changed |= merge_json_override_inner(target_value, patch_value, false);
                    }
                    None => {
                        target_map.insert(key.clone(), patch_value.clone());
                        changed = true;
                    }
                }
            }
            changed
        }
        (target_value, patch_value) => {
            if target_value == patch_value {
                false
            } else {
                *target_value = patch_value.clone();
                true
            }
        }
    }
}

pub(super) fn apply_local_proxy_header_overrides(
    headers: &mut http::HeaderMap,
    overrides: Option<&LocalProxyRequestOverrides>,
    is_copilot: bool,
) {
    if is_copilot {
        return;
    }

    let Some(header_overrides) = overrides.map(|overrides| &overrides.headers) else {
        return;
    };

    for (raw_name, raw_value) in header_overrides {
        let header_name = raw_name.trim().to_ascii_lowercase();
        if header_name.is_empty() {
            log::warn!("[LocalProxyOverrides] Ignoring header override with empty name");
            continue;
        }

        let Ok(name) = http::HeaderName::from_bytes(header_name.as_bytes()) else {
            log::warn!("[LocalProxyOverrides] Ignoring invalid header override name: {raw_name}");
            continue;
        };

        if is_protected_local_proxy_override_header(&name) {
            log::debug!(
                "[LocalProxyOverrides] Ignoring protected header override: {}",
                name.as_str()
            );
            continue;
        }

        let Ok(value) = http::HeaderValue::from_str(raw_value) else {
            log::warn!(
                "[LocalProxyOverrides] Ignoring invalid header override value for {}",
                name.as_str()
            );
            continue;
        };

        headers.insert(name, value);
    }
}

pub(super) fn is_protected_local_proxy_override_header(name: &http::HeaderName) -> bool {
    matches!(
        name.as_str(),
        "host"
            | "content-length"
            | "transfer-encoding"
            | "connection"
            | "proxy-authorization"
            | "proxy-authenticate"
            | "te"
            | "trailer"
            | "upgrade"
            | "accept-encoding"
            | "content-type"
            | "authorization"
            | "x-api-key"
            | "x-goog-api-key"
            | "chatgpt-account-id"
            | "session_id"
            | "x-client-request-id"
            | "x-codex-window-id"
            | "x-forwarded-host"
            | "x-forwarded-port"
            | "x-forwarded-proto"
            | "forwarded"
            | "cf-connecting-ip"
            | "cf-ipcountry"
            | "cf-ray"
            | "cf-visitor"
            | "true-client-ip"
            | "fastly-client-ip"
            | "x-azure-clientip"
            | "x-azure-fdid"
            | "x-azure-ref"
            | "akamai-origin-hop"
            | "x-akamai-config-log-detail"
            | "x-request-id"
            | "x-correlation-id"
            | "x-trace-id"
            | "x-amzn-trace-id"
            | "x-b3-traceid"
            | "x-b3-spanid"
            | "x-b3-parentspanid"
            | "x-b3-sampled"
            | "traceparent"
            | "tracestate"
    )
}

pub(super) fn prepare_upstream_request_body(request_body: Value) -> Value {
    canonicalize_value(filter_private_params_with_whitelist(request_body, &[]))
}

pub(super) fn log_prompt_cache_trace(
    app_type: &AppType,
    provider: &Provider,
    endpoint: &str,
    api_format: Option<&str>,
    body: &Value,
    session_client_provided: bool,
) {
    if !log::log_enabled!(log::Level::Debug) {
        return;
    }

    let prompt_cache_key = body
        .get("prompt_cache_key")
        .and_then(|value| value.as_str())
        .map(|key| format!("present(len={})", key.len()))
        .unwrap_or_else(|| "absent".to_string());
    let store = body
        .get("store")
        .map(value_for_log)
        .unwrap_or_else(|| "absent".to_string());
    let stream = body
        .get("stream")
        .map(value_for_log)
        .unwrap_or_else(|| "absent".to_string());
    let cache_controls = cache_control_summary(body);

    log::debug!(
        "[CacheTrace] app={}, provider={}, endpoint={}, api_format={}, session_client_provided={}, prompt_cache_key={}, store={}, stream={}, instructions_hash={}, system_hash={}, tools_hash={}, input_hash={}, messages_hash={}, include_hash={}, cache_controls={}, body_hash={}",
        app_type.as_str(),
        provider.id,
        endpoint,
        api_format.unwrap_or("native"),
        session_client_provided,
        prompt_cache_key,
        store,
        stream,
        short_value_hash(body.get("instructions")),
        short_value_hash(body.get("system")),
        short_value_hash(body.get("tools")),
        short_value_hash(body.get("input")),
        short_value_hash(body.get("messages")),
        short_value_hash(body.get("include")),
        cache_controls,
        short_value_hash(Some(body)),
    );
}

pub(super) fn cache_control_summary(value: &Value) -> String {
    fn walk(value: &Value, count: &mut usize, ttls: &mut std::collections::BTreeSet<String>) {
        match value {
            Value::Object(object) => {
                if let Some(cache_control) = object.get("cache_control") {
                    *count += 1;
                    let ttl = cache_control
                        .get("ttl")
                        .and_then(Value::as_str)
                        .unwrap_or("default");
                    ttls.insert(ttl.to_string());
                }
                for child in object.values() {
                    walk(child, count, ttls);
                }
            }
            Value::Array(items) => {
                for child in items {
                    walk(child, count, ttls);
                }
            }
            _ => {}
        }
    }

    let mut count = 0;
    let mut ttls = std::collections::BTreeSet::new();
    walk(value, &mut count, &mut ttls);
    format!(
        "count={count},ttls={}",
        if ttls.is_empty() {
            "none".to_string()
        } else {
            ttls.into_iter().collect::<Vec<_>>().join("|")
        }
    )
}

pub(super) fn value_for_log(value: &Value) -> String {
    match value {
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => value.clone(),
        Value::Null => "null".to_string(),
        Value::Array(values) => format!("array(len={})", values.len()),
        Value::Object(values) => format!("object(len={})", values.len()),
    }
}

/// 出站 `anthropic-beta` 值（REF-12：从 `forward` 抽出）。
///
/// - Claude 原生 Anthropic 上游：确保包含 `claude-code-20250219`，保留客户端已有的 beta；
/// - Codex→Anthropic：仿真 Claude Code 时注入 claude-code 标记，`[1m]` 模型注入 context-1m；
/// - 其余：不发送。
pub(super) fn outbound_anthropic_beta(
    headers: &http::HeaderMap,
    claude_anthropic_upstream: bool,
    codex_impersonate_claude_code: bool,
    codex_anthropic_one_m: bool,
) -> Option<String> {
    const CLAUDE_CODE_BETA: &str = "claude-code-20250219";
    if claude_anthropic_upstream {
        return Some(match headers.get("anthropic-beta").map(|b| b.to_str()) {
            Some(Ok(beta)) if beta.contains(CLAUDE_CODE_BETA) => beta.to_string(),
            Some(Ok(beta)) => format!("{CLAUDE_CODE_BETA},{beta}"),
            _ => CLAUDE_CODE_BETA.to_string(),
        });
    }
    if codex_impersonate_claude_code || codex_anthropic_one_m {
        let mut betas: Vec<&str> = Vec::new();
        if codex_impersonate_claude_code {
            betas.push(CLAUDE_CODE_BETA);
        }
        if codex_anthropic_one_m {
            betas.push("context-1m-2025-08-07");
        }
        return Some(betas.join(","));
    }
    None
}

/// 连接、追踪与 CDN 类请求头：无条件不转发给上游（REF-12：从 `forward` 抽出）
pub(super) fn is_stripped_infrastructure_header(name: &str) -> bool {
    matches!(
        name,
        "content-length"
            | "transfer-encoding"
            | "x-forwarded-host"
            | "x-forwarded-port"
            | "x-forwarded-proto"
            | "forwarded"
            | "cf-connecting-ip"
            | "cf-ipcountry"
            | "cf-ray"
            | "cf-visitor"
            | "true-client-ip"
            | "fastly-client-ip"
            | "x-azure-clientip"
            | "x-azure-fdid"
            | "x-azure-ref"
            | "akamai-origin-hop"
            | "x-akamai-config-log-detail"
            | "x-request-id"
            | "x-correlation-id"
            | "x-trace-id"
            | "x-amzn-trace-id"
            | "x-b3-traceid"
            | "x-b3-spanid"
            | "x-b3-parentspanid"
            | "x-b3-sampled"
            | "traceparent"
            | "tracestate"
    )
}

/// `build_outbound_headers` 的输入（REF-12：从 `forward` 抽出）
pub(super) struct OutboundHeaderInputs<'a> {
    pub headers: &'a http::HeaderMap,
    pub upstream_host: Option<&'a str>,
    pub auth_headers: &'a [(http::HeaderName, http::HeaderValue)],
    pub codex_official_auth_passthrough: bool,
    pub codex_impersonate_claude_code: bool,
    pub codex_responses_to_anthropic: bool,
    pub force_identity_encoding: bool,
    pub is_copilot: bool,
    pub copilot_fingerprint_headers: &'a [&'a str],
    pub custom_user_agent: Option<&'a http::HeaderValue>,
    pub anthropic_beta_value: Option<&'a str>,
    pub should_send_anthropic_headers: bool,
    pub codex_oauth_session_headers: Vec<(http::HeaderName, http::HeaderValue)>,
}

/// 客户端请求里已出现过的、需要原位替换的头（其余缺失时在末尾补齐）
#[derive(Default)]
struct SeenHeaders {
    auth: bool,
    accept_encoding: bool,
    accept: bool,
    user_agent: bool,
    anthropic_beta: bool,
    anthropic_version: bool,
}

/// 构建出站请求头（REF-12：从 `forward` 抽出）。
///
/// 按客户端原始顺序逐个处理：剔除逐跳 / 私有 / 追踪类头，host 原位替换为上游，
/// 认证头原位替换为供应商凭据，再按需补齐 accept / user-agent / anthropic-* 等。
pub(super) fn build_outbound_headers(inputs: OutboundHeaderInputs<'_>) -> http::HeaderMap {
    let mut ordered_headers = http::HeaderMap::new();
    let mut seen = SeenHeaders::default();

    // 客户端 `Connection:` 头中列出的逐跳头（RFC 9110 §7.6.1）也不得转发
    let connection_listed = connection_listed_header_names(inputs.headers);

    for (key, value) in inputs.headers {
        let key_str = key.as_str();

        // --- 逐跳头 / 本地代理凭据 / 客户端身份 — 不得泄露给上游 ---
        if is_request_hop_by_hop_or_private(key_str)
            || connection_listed.iter().any(|n| n == key_str)
        {
            continue;
        }
        place_client_header(&inputs, &mut seen, &mut ordered_headers, key, value);
    }

    append_missing_headers(inputs, &seen, &mut ordered_headers);
    ordered_headers
}

/// 按客户端原始位置放置一个客户端头：替换、改写、跳过或透传
fn place_client_header(
    inputs: &OutboundHeaderInputs<'_>,
    seen: &mut SeenHeaders,
    ordered_headers: &mut http::HeaderMap,
    key: &http::HeaderName,
    value: &http::HeaderValue,
) {
    let key_str = key.as_str();
    let upstream_host = inputs.upstream_host;
    let auth_headers = inputs.auth_headers;
    let codex_official_auth_passthrough = inputs.codex_official_auth_passthrough;
    let codex_impersonate_claude_code = inputs.codex_impersonate_claude_code;
    let codex_responses_to_anthropic = inputs.codex_responses_to_anthropic;
    let force_identity_encoding = inputs.force_identity_encoding;
    let is_copilot = inputs.is_copilot;
    let copilot_fingerprint_headers = inputs.copilot_fingerprint_headers;
    let custom_user_agent = inputs.custom_user_agent;
    let anthropic_beta_value = inputs.anthropic_beta_value;
    let should_send_anthropic_headers = inputs.should_send_anthropic_headers;

    // --- host — 原位替换为上游 host（保持客户端原始位置） ---
    if key_str.eq_ignore_ascii_case("host") {
        if let Some(host_val) = upstream_host {
            if let Ok(hv) = http::HeaderValue::from_str(host_val) {
                ordered_headers.append(key.clone(), hv);
            }
        }
        return;
    }

    // --- 连接 / 追踪 / CDN 类 — 无条件跳过 ---
    if is_stripped_infrastructure_header(key_str) {
        return;
    }

    // --- 认证类 — 用 adapter 提供的认证头替换（在原始位置） ---
    if key_str.eq_ignore_ascii_case("authorization")
        || key_str.eq_ignore_ascii_case("x-api-key")
        || key_str.eq_ignore_ascii_case("x-goog-api-key")
    {
        // The built-in Codex official provider deliberately has no
        // credential in CC Switch. `requires_openai_auth = true` makes
        // Codex send its native ChatGPT authorization, which must reach
        // the fixed official upstream unchanged. Other credential
        // headers are still discarded.
        if codex_official_auth_passthrough && key_str.eq_ignore_ascii_case("authorization") {
            seen.auth = true;
            ordered_headers.append(key.clone(), value.clone());
            return;
        }
        if !seen.auth {
            seen.auth = true;
            for (ah_name, ah_value) in auth_headers {
                ordered_headers.append(ah_name.clone(), ah_value.clone());
            }
        }
        return;
    }

    // --- x-app — during Codex→Anthropic emulation, `cli` is injected uniformly below ---
    if codex_impersonate_claude_code && key_str.eq_ignore_ascii_case("x-app") {
        return;
    }

    // --- Codex/OpenAI fingerprint headers — never leak to an Anthropic upstream ---
    // These are client/session identifiers from the incoming Codex request,
    // not Anthropic protocol headers. Forwarding them both leaks identity and
    // can defeat strict gateway fingerprint checks.
    // The full set lives in `is_codex_client_fingerprint_header` so it stays in one
    // place. (HeaderName is lowercased by the http crate, so a direct match is safe.)
    if codex_responses_to_anthropic && is_codex_client_fingerprint_header(key_str) {
        return;
    }

    // --- accept — force application/json on the Codex→Anthropic path ---
    // The Codex CLI sends `Accept: text/event-stream`, whereas a native
    // Anthropic client sends `application/json` (streaming is driven by
    // the body's stream:true). Strict Anthropic gateways return 406 Not
    // Acceptable for an event-stream Accept, so normalize it here.
    if codex_responses_to_anthropic && key_str.eq_ignore_ascii_case("accept") {
        if !seen.accept {
            seen.accept = true;
            ordered_headers.append(
                http::header::ACCEPT,
                http::HeaderValue::from_static("application/json"),
            );
        }
        return;
    }

    // --- accept-encoding — transform / SSE 路径强制 identity，其余保留原值 ---
    if key_str.eq_ignore_ascii_case("accept-encoding") {
        if !seen.accept_encoding {
            seen.accept_encoding = true;
            if force_identity_encoding {
                ordered_headers.append(
                    http::header::ACCEPT_ENCODING,
                    http::HeaderValue::from_static("identity"),
                );
            } else {
                ordered_headers.append(key.clone(), value.clone());
            }
        }
        return;
    }

    // --- user-agent: provider-level override for local proxy routing ---
    if !is_copilot && key_str.eq_ignore_ascii_case("user-agent") {
        if !seen.user_agent {
            seen.user_agent = true;
            if let Some(ua) = custom_user_agent {
                ordered_headers.append(http::header::USER_AGENT, ua.clone());
            } else {
                ordered_headers.append(key.clone(), value.clone());
            }
        }
        return;
    }

    // --- anthropic-beta — 用重建值替换（确保含 claude-code 标记） ---
    if key_str.eq_ignore_ascii_case("anthropic-beta") {
        if !seen.anthropic_beta {
            seen.anthropic_beta = true;
            if let Some(beta_val) = anthropic_beta_value {
                if let Ok(hv) = http::HeaderValue::from_str(beta_val) {
                    ordered_headers.append("anthropic-beta", hv);
                }
            }
        }
        return;
    }

    // --- anthropic-version — 透传客户端值 ---
    if key_str.eq_ignore_ascii_case("anthropic-version") {
        if should_send_anthropic_headers {
            seen.anthropic_version = true;
            ordered_headers.append(key.clone(), value.clone());
        }
        return;
    }

    // --- Copilot 指纹头 — 跳过（由 auth_headers 提供） ---
    if copilot_fingerprint_headers
        .iter()
        .any(|h| key_str.eq_ignore_ascii_case(h))
    {
        return;
    }

    // --- 默认：透传 ---
    ordered_headers.append(key.clone(), value.clone());
}

/// 客户端请求里缺失的头在末尾补齐（认证、identity 编码、accept、x-app、UA、
/// anthropic-*），最后写入 Codex OAuth 会话头。
fn append_missing_headers(
    inputs: OutboundHeaderInputs<'_>,
    seen: &SeenHeaders,
    ordered_headers: &mut http::HeaderMap,
) {
    let OutboundHeaderInputs {
        auth_headers,
        codex_impersonate_claude_code,
        codex_responses_to_anthropic,
        force_identity_encoding,
        custom_user_agent,
        anthropic_beta_value,
        should_send_anthropic_headers,
        codex_oauth_session_headers,
        ..
    } = inputs;

    // 如果原始请求中没有认证头，在末尾追加
    if !seen.auth && !auth_headers.is_empty() {
        for (ah_name, ah_value) in auth_headers {
            ordered_headers.append(ah_name.clone(), ah_value.clone());
        }
    }

    // transform / SSE 路径在缺失时补 identity；普通透传不主动补 accept-encoding
    if !seen.accept_encoding && force_identity_encoding {
        ordered_headers.append(
            http::header::ACCEPT_ENCODING,
            http::HeaderValue::from_static("identity"),
        );
    }

    // On the Codex→Anthropic path, add application/json when Accept is missing (matching a native Anthropic client).
    if codex_responses_to_anthropic && !seen.accept {
        ordered_headers.append(
            http::header::ACCEPT,
            http::HeaderValue::from_static("application/json"),
        );
    }

    // Codex→Anthropic emulation: inject Claude Code's x-app: cli
    if codex_impersonate_claude_code {
        ordered_headers.append("x-app", http::HeaderValue::from_static("cli"));
    }

    if !seen.user_agent {
        if let Some(ua) = custom_user_agent {
            ordered_headers.append(http::header::USER_AGENT, ua.clone());
        }
    }

    // 如果原始请求中没有 anthropic-beta 且有值需要添加，追加
    if !seen.anthropic_beta {
        if let Some(beta_val) = anthropic_beta_value {
            if let Ok(hv) = http::HeaderValue::from_str(beta_val) {
                ordered_headers.append("anthropic-beta", hv);
            }
        }
    }

    // anthropic-version: add the default only when it is missing.
    // The Codex→Anthropic path also needs this header. Note this is independent
    // of anthropic-beta: the Claude Code-specific beta is only sent when
    // impersonation is on (handled above); on the plain Codex→Anthropic path
    // (impersonation off) anthropic-version is still required but no beta is sent.
    if (should_send_anthropic_headers || codex_responses_to_anthropic) && !seen.anthropic_version {
        ordered_headers.append(
            "anthropic-version",
            http::HeaderValue::from_static("2023-06-01"),
        );
    }

    // Codex OAuth 反代尽量对齐官方 Codex CLI 的会话路由信号。
    // 只发送客户端提供的 session_id；生成的 UUID 每次不同，反而会破坏前缀缓存。
    for (name, value) in codex_oauth_session_headers {
        ordered_headers.insert(name, value);
    }
}

#[cfg(test)]
mod extracted_helper_tests {
    use super::*;

    #[test]
    fn anthropic_beta_for_each_path() {
        let mut headers = http::HeaderMap::new();
        assert_eq!(
            outbound_anthropic_beta(&headers, true, false, false).as_deref(),
            Some("claude-code-20250219")
        );
        headers.insert("anthropic-beta", "files-api-2025-04-14".parse().unwrap());
        assert_eq!(
            outbound_anthropic_beta(&headers, true, false, false).as_deref(),
            Some("claude-code-20250219,files-api-2025-04-14")
        );
        headers.insert("anthropic-beta", "claude-code-20250219,x".parse().unwrap());
        assert_eq!(
            outbound_anthropic_beta(&headers, true, false, false).as_deref(),
            Some("claude-code-20250219,x")
        );
        assert_eq!(
            outbound_anthropic_beta(&headers, false, true, true).as_deref(),
            Some("claude-code-20250219,context-1m-2025-08-07")
        );
        assert_eq!(
            outbound_anthropic_beta(&headers, false, false, true).as_deref(),
            Some("context-1m-2025-08-07")
        );
        assert_eq!(outbound_anthropic_beta(&headers, false, false, false), None);
    }

    #[test]
    fn tracing_and_cdn_headers_are_stripped() {
        for name in [
            "traceparent",
            "cf-ray",
            "x-request-id",
            "content-length",
            "forwarded",
        ] {
            assert!(is_stripped_infrastructure_header(name), "{name}");
        }
        for name in [
            "authorization",
            "content-type",
            "anthropic-version",
            "user-agent",
        ] {
            assert!(!is_stripped_infrastructure_header(name), "{name}");
        }
    }
}
