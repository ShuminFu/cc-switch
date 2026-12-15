//! Route and endpoint stage: which protocol bridge a request takes and which
//! upstream URL it is sent to. Pure functions of (app, provider, endpoint, body).

use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::providers::ProviderAdapter;
use crate::proxy::ProxyError;
use serde_json::Value;

/// Protocol/route decisions taken once per attempt, before the body is touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Route {
    /// The provider's base URL is the complete endpoint URL.
    pub is_full_url: bool,
    /// GitHub Copilot (OpenAI-compatible endpoints without the `/v1` prefix).
    pub is_copilot: bool,
    /// Codex Responses request bridged to an OpenAI Chat upstream.
    pub codex_responses_to_chat: bool,
    /// Codex Responses request bridged to an Anthropic Messages upstream.
    pub codex_responses_to_anthropic: bool,
    /// Built-in official Codex provider: the client's own ChatGPT auth passes through.
    pub codex_official_auth_passthrough: bool,
    /// Codex→Anthropic with the "impersonate Claude Code" switch on.
    pub codex_impersonate_claude_code: bool,
    /// Codex standalone protocol endpoint (Alpha Search, Images API): never
    /// bridged, and a full-URL provider is rewritten to the sibling endpoint.
    pub codex_standalone: Option<CodexStandaloneEndpoint>,
}

impl Route {
    pub fn resolve(
        app_type: &AppType,
        provider: &Provider,
        endpoint: &str,
        base_url: &str,
    ) -> Self {
        let meta = provider.meta.as_ref();
        // Managed OAuth providers (Codex ChatGPT, xAI Grok) always use their fixed
        // upstream base; a stale full-URL flag must not turn it into an endpoint.
        let is_full_url = meta.and_then(|meta| meta.is_full_url).unwrap_or(false)
            && !provider.is_codex_oauth()
            && !provider.is_xai_oauth();
        let is_copilot = meta.and_then(|m| m.provider_type.as_deref()) == Some("github_copilot")
            || crate::url_host::is_copilot_url(base_url);
        let is_codex_like = matches!(app_type, AppType::Codex | AppType::GrokBuild);
        let codex_responses_to_chat = is_codex_like
            && crate::proxy::providers::should_convert_codex_responses_to_chat(provider, endpoint);
        let codex_responses_to_anthropic = is_codex_like
            && crate::proxy::providers::should_convert_codex_responses_to_anthropic(
                provider, endpoint,
            );
        let codex_official_auth_passthrough = matches!(app_type, AppType::Codex)
            && crate::proxy::providers::is_codex_official_provider(provider);
        // Claude Code emulation is off by default and only enabled when the user
        // explicitly turns it on, so general-purpose gateways never see the Claude
        // Code fingerprint and identity prompt.
        let codex_impersonate_claude_code = codex_responses_to_anthropic
            && meta.and_then(|meta| meta.impersonate_claude_code) == Some(true);
        // Standalone endpoints are never bridged (the bridges only match
        // `/responses`), so the client endpoint is also the effective one.
        let codex_standalone = matches!(app_type, AppType::Codex)
            .then(|| CodexStandaloneEndpoint::from_effective_endpoint(endpoint))
            .flatten();
        Self {
            is_full_url,
            is_copilot,
            codex_responses_to_chat,
            codex_responses_to_anthropic,
            codex_official_auth_passthrough,
            codex_impersonate_claude_code,
            codex_standalone,
        }
    }

    /// Request bodies on these routes are rewritten, so the upstream must answer
    /// with an identity-encoded body the converters can read.
    pub fn is_bridged(&self) -> bool {
        self.codex_responses_to_chat || self.codex_responses_to_anthropic
    }
}

/// Where one attempt is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamTarget {
    pub url: String,
    /// Endpoint (path + query) after protocol rewriting.
    pub effective_endpoint: String,
}

/// Rewrite the client endpoint for the chosen bridge and build the upstream URL.
#[allow(clippy::too_many_arguments)]
pub fn resolve_upstream_target(
    adapter: &dyn ProviderAdapter,
    provider: &Provider,
    base_url: &str,
    endpoint: &str,
    route: &Route,
    claude_api_format: Option<&str>,
    needs_transform: bool,
    body: &Value,
) -> Result<UpstreamTarget, ProxyError> {
    let (effective_endpoint, passthrough_query) = if route.codex_responses_to_chat {
        rewrite_codex_responses_endpoint_to_chat(endpoint)
    } else if route.codex_responses_to_anthropic {
        rewrite_codex_responses_endpoint_to_anthropic(endpoint)
    } else if needs_transform && adapter.name() == "Claude" {
        let api_format = claude_api_format
            .unwrap_or_else(|| crate::proxy::providers::get_claude_api_format(provider));
        rewrite_claude_transform_endpoint(endpoint, api_format, route.is_copilot, body)
    } else {
        (
            endpoint.to_string(),
            split_endpoint_and_query(endpoint)
                .1
                .map(ToString::to_string),
        )
    };

    let codex_chat_base_is_full_endpoint =
        route.codex_responses_to_chat && base_url_is_full_endpoint(base_url, "/chat/completions");
    // Defensive fallback mirroring the Chat guard: a base URL already ending in the
    // Anthropic `/v1/messages` endpoint with the "full URL" switch off is treated as a
    // full endpoint so `/v1/messages` is not appended twice (a non-retryable 400).
    let codex_anthropic_base_is_full_endpoint =
        route.codex_responses_to_anthropic && base_url_is_full_endpoint(base_url, "/v1/messages");

    let url = if matches!(claude_api_format, Some("gemini_native")) {
        crate::proxy::gemini_url::resolve_gemini_native_url(
            base_url,
            &effective_endpoint,
            route.is_full_url,
        )
    } else if route.is_full_url {
        if let Some(standalone) = route.codex_standalone {
            rewrite_codex_standalone_full_url(base_url, passthrough_query.as_deref(), standalone)?
        } else {
            append_query_to_full_url(base_url, passthrough_query.as_deref())
        }
    } else if let Some(standalone) = route
        .codex_standalone
        .filter(|standalone| standalone.base_url_is_source_endpoint(base_url))
    {
        // Same tolerance as `codex_chat_base_is_full_endpoint`: a base URL pasted
        // as a complete endpoint with the full-URL switch off would otherwise
        // become `.../chat/completions/images/generations`.
        rewrite_codex_standalone_full_url(base_url, passthrough_query.as_deref(), standalone)?
    } else if codex_chat_base_is_full_endpoint || codex_anthropic_base_is_full_endpoint {
        append_query_to_full_url(base_url, passthrough_query.as_deref())
    } else {
        adapter.build_url(base_url, &effective_endpoint)
    };

    Ok(UpstreamTarget {
        url,
        effective_endpoint,
    })
}

/// Codex protocols that live on their own endpoint next to `/responses`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexStandaloneEndpoint {
    AlphaSearch,
    ImagesGenerations,
    ImagesEdits,
}

impl CodexStandaloneEndpoint {
    pub(crate) fn from_effective_endpoint(endpoint: &str) -> Option<Self> {
        match split_endpoint_and_query(endpoint).0 {
            "/alpha/search" => Some(Self::AlphaSearch),
            "/images/generations" => Some(Self::ImagesGenerations),
            "/images/edits" => Some(Self::ImagesEdits),
            _ => None,
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::AlphaSearch => "/alpha/search",
            Self::ImagesGenerations => "/images/generations",
            Self::ImagesEdits => "/images/edits",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::AlphaSearch => "Codex Alpha Search",
            Self::ImagesGenerations => "Codex Images generations",
            Self::ImagesEdits => "Codex Images edits",
        }
    }

    fn full_url_hint(self) -> &'static str {
        match self {
            Self::AlphaSearch => "/responses",
            Self::ImagesGenerations | Self::ImagesEdits => {
                "/responses, /chat/completions, /images/generations, or /images/edits"
            }
        }
    }

    /// Full-URL suffixes that unambiguously locate this endpoint's sibling.
    ///
    /// Order matters: a longer suffix must precede any suffix it ends with
    /// (`/responses/compact` before `/responses`), otherwise the shorter one
    /// wins and the rewrite keeps a stray `/compact` segment.
    fn source_suffixes(self) -> &'static [&'static str] {
        match self {
            Self::AlphaSearch => &["/responses/compact", "/responses"],
            // Both Images routes live next to each other, so a full URL pasted
            // for either one is a valid source for the other.
            Self::ImagesGenerations | Self::ImagesEdits => &[
                "/images/generations",
                "/images/edits",
                "/chat/completions",
                "/responses/compact",
                "/responses",
            ],
        }
    }

    fn source_suffix(self, parsed_path: &str) -> Option<&'static str> {
        // Match the case-insensitive pasted-endpoint check. Only normalize for
        // matching; the rewrite keeps the original URL prefix and query intact.
        let parsed_path = parsed_path.to_ascii_lowercase();
        self.source_suffixes()
            .iter()
            .copied()
            .find(|suffix| parsed_path.ends_with(suffix))
    }

    /// Whether a base URL (full-URL switch off) already ends in one of this
    /// endpoint's source suffixes, i.e. was pasted as a complete endpoint URL.
    fn base_url_is_source_endpoint(self, base_url: &str) -> bool {
        self.source_suffixes()
            .iter()
            .any(|suffix| base_url_is_full_endpoint(base_url, suffix))
    }
}

/// Derive Codex standalone sibling endpoints from a provider configured with a
/// complete Codex-compatible API URL.
///
/// Full-URL mode normally means "use this exact URL". That is correct for the
/// request type it was configured for, but standalone Codex protocols cannot be
/// posted to chat/responses endpoints. Only rewrite URL shapes whose sibling
/// endpoint is unambiguous; opaque full URLs fail closed instead of leaking the
/// payload to an unrelated route.
pub(crate) fn rewrite_codex_standalone_full_url(
    base_url: &str,
    request_query: Option<&str>,
    endpoint: CodexStandaloneEndpoint,
) -> Result<String, ProxyError> {
    let trimmed = base_url.trim();
    let parsed = url::Url::parse(trimmed).map_err(|_| {
        ProxyError::ConfigError(format!("{} requires a valid full URL", endpoint.label()))
    })?;

    // Fragments are never sent in HTTP requests. Drop one before splitting the
    // query so an accidental fragment cannot move the incoming query behind `#`.
    let without_fragment = trimmed
        .split_once('#')
        .map_or(trimmed, |(head, _fragment)| head);
    let (url_without_query, base_query) = without_fragment
        .split_once('?')
        .map_or((without_fragment, None), |(head, query)| {
            (head, Some(query))
        });
    let url_without_query = url_without_query.trim_end_matches('/');

    let parsed_path = parsed.path().trim_end_matches('/').to_string();
    let suffix = endpoint.source_suffix(&parsed_path).ok_or_else(|| {
        ProxyError::ConfigError(format!(
            "{} cannot derive {} from an opaque full URL; use a base URL or a full URL ending in {}",
            endpoint.label(),
            endpoint.path(),
            endpoint.full_url_hint()
        ))
    })?;

    let prefix_len = url_without_query
        .len()
        .checked_sub(suffix.len())
        .ok_or_else(|| ProxyError::ConfigError("Invalid Codex full URL".to_string()))?;
    let mut rewritten = format!("{}{}", &url_without_query[..prefix_len], endpoint.path());

    let request_query = request_query.filter(|query| !query.is_empty());
    let base_query = base_query.filter(|query| !query.is_empty());
    match (base_query, request_query) {
        (Some(base), Some(request)) => rewritten.push_str(&format!("?{base}&{request}")),
        (Some(base), None) => rewritten.push_str(&format!("?{base}")),
        (None, Some(request)) => rewritten.push_str(&format!("?{request}")),
        (None, None) => {}
    }

    Ok(rewritten)
}

pub(crate) fn split_endpoint_and_query(endpoint: &str) -> (&str, Option<&str>) {
    endpoint
        .split_once('?')
        .map_or((endpoint, None), |(path, query)| (path, Some(query)))
}

fn strip_beta_query(query: Option<&str>) -> Option<String> {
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

fn is_claude_messages_path(path: &str) -> bool {
    matches!(path, "/v1/messages" | "/claude/v1/messages")
}

fn with_query(target_path: &str, query: Option<&str>) -> String {
    match query {
        Some(query) if !query.is_empty() => format!("{target_path}?{query}"),
        _ => target_path.to_string(),
    }
}

pub(crate) fn rewrite_codex_responses_endpoint_to_chat(endpoint: &str) -> (String, Option<String>) {
    let (_path, query) = split_endpoint_and_query(endpoint);
    let passthrough_query = query.map(ToString::to_string);
    (
        with_query("/chat/completions", passthrough_query.as_deref()),
        passthrough_query,
    )
}

/// Rewrite Codex's `/responses` (and variants) to Anthropic's `/v1/messages`, preserving the query.
pub(crate) fn rewrite_codex_responses_endpoint_to_anthropic(
    endpoint: &str,
) -> (String, Option<String>) {
    let (_path, query) = split_endpoint_and_query(endpoint);
    let passthrough_query = query.map(ToString::to_string);
    (
        with_query("/v1/messages", passthrough_query.as_deref()),
        passthrough_query,
    )
}

pub(crate) fn rewrite_claude_transform_endpoint(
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
        // Accept both bare ids (`gemini-2.5-pro`) and the resource-name form
        // (`models/gemini-2.5-pro`) that Gemini SDKs emit.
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
        return (
            with_query(&target_path, rewritten_query.as_deref()),
            rewritten_query,
        );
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

    (
        with_query(target_path, passthrough_query.as_deref()),
        passthrough_query,
    )
}

fn merge_query_params(base_query: Option<&str>, extra_param: Option<&str>) -> Option<String> {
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

pub(crate) fn append_query_to_full_url(base_url: &str, query: Option<&str>) -> String {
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

/// Whether `base_url` already ends in `endpoint_suffix` (e.g. `/v1/messages` or
/// `/chat/completions`), ignoring surrounding whitespace, any `?query`/`#fragment`, and a
/// trailing slash. Used to avoid double-appending the endpoint when a user pastes a full
/// URL but leaves the "full URL" switch off. `endpoint_suffix` must be lowercase.
pub(crate) fn base_url_is_full_endpoint(base_url: &str, endpoint_suffix: &str) -> bool {
    let trimmed = base_url.trim();
    let path = match trimmed.split_once(['?', '#']) {
        Some((head, _)) => head,
        None => trimmed,
    };
    path.trim_end_matches('/')
        .to_ascii_lowercase()
        .ends_with(endpoint_suffix)
}

/// Whether the client asked for a streamed response.
pub(crate) fn is_streaming_request(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::providers::get_adapter;
    use serde_json::json;

    fn provider(settings: Value, meta: Option<crate::provider::ProviderMeta>) -> Provider {
        let mut provider = Provider::with_id("p".into(), "P".into(), settings, None);
        provider.meta = meta;
        provider
    }

    #[test]
    fn native_claude_route_is_plain_passthrough() {
        let p = provider(
            json!({"env": {"ANTHROPIC_BASE_URL": "https://relay.example"}}),
            None,
        );
        let route = Route::resolve(
            &AppType::Claude,
            &p,
            "/v1/messages",
            "https://relay.example",
        );
        assert_eq!(route, Route::default());
        let adapter = get_adapter(&AppType::Claude).expect("claude adapter");
        let target = resolve_upstream_target(
            adapter.as_ref(),
            &p,
            "https://relay.example",
            "/v1/messages?beta=true",
            &route,
            Some("anthropic"),
            false,
            &json!({}),
        )
        .expect("target");
        assert_eq!(target.url, "https://relay.example/v1/messages?beta=true");
        assert_eq!(target.effective_endpoint, "/v1/messages?beta=true");
    }

    #[test]
    fn copilot_is_detected_from_the_base_url() {
        let p = provider(json!({}), None);
        let route = Route::resolve(
            &AppType::Claude,
            &p,
            "/v1/messages",
            "https://api.githubcopilot.com",
        );
        assert!(route.is_copilot);
        assert!(!route.is_bridged());
    }

    #[test]
    fn full_url_provider_keeps_its_url_and_appends_the_query() {
        let p = provider(
            json!({}),
            Some(crate::provider::ProviderMeta {
                is_full_url: Some(true),
                ..Default::default()
            }),
        );
        let route = Route::resolve(&AppType::Claude, &p, "/v1/messages", "https://h/x");
        assert!(route.is_full_url);
        let adapter = get_adapter(&AppType::Claude).expect("claude adapter");
        let target = resolve_upstream_target(
            adapter.as_ref(),
            &p,
            "https://h/custom/messages",
            "/v1/messages?a=1",
            &route,
            Some("anthropic"),
            false,
            &json!({}),
        )
        .expect("target");
        assert_eq!(target.url, "https://h/custom/messages?a=1");
    }

    #[test]
    fn claude_transform_rewrites_to_chat_completions() {
        let p = provider(json!({}), None);
        let adapter = get_adapter(&AppType::Claude).expect("claude adapter");
        let target = resolve_upstream_target(
            adapter.as_ref(),
            &p,
            "https://h",
            "/v1/messages?beta=true",
            &Route::default(),
            Some("openai_chat"),
            true,
            &json!({}),
        )
        .expect("target");
        assert_eq!(target.effective_endpoint, "/v1/chat/completions");
        assert_eq!(target.url, "https://h/v1/chat/completions");
    }

    #[test]
    fn alpha_search_rewrites_known_full_responses_urls() {
        let cases = [
            (
                "https://relay.example/Gateway/%2F/v1/Responses/Compact/?api-version=CaseValue#fragment",
                "https://relay.example/Gateway/%2F/v1/alpha/search?api-version=CaseValue&client_version=0.144.6",
            ),
            (
                "https://relay.example/v1/responses",
                "https://relay.example/v1/alpha/search?client_version=0.144.6",
            ),
            (
                "https://relay.example/backend-api/codex/responses/compact/",
                "https://relay.example/backend-api/codex/alpha/search?client_version=0.144.6",
            ),
            (
                "https://relay.example/custom/%2F/v1/responses?api-version=2026-07",
                "https://relay.example/custom/%2F/v1/alpha/search?api-version=2026-07&client_version=0.144.6",
            ),
        ];

        for (base_url, expected) in cases {
            assert_eq!(
                rewrite_codex_standalone_full_url(
                    base_url,
                    Some("client_version=0.144.6"),
                    CodexStandaloneEndpoint::AlphaSearch,
                )
                .expect("known Responses full URL should be rewritable"),
                expected
            );
        }
    }

    #[test]
    fn images_generations_rewrites_known_full_codex_urls() {
        let cases = [
            (
                "https://relay.example/Gateway/v1/Images/Edits/?api-version=CaseValue#fragment",
                "https://relay.example/Gateway/v1/images/generations?api-version=CaseValue&client_version=0.145.0",
            ),
            (
                "https://relay.example/v1/responses",
                "https://relay.example/v1/images/generations?client_version=0.145.0",
            ),
            (
                "https://relay.example/backend-api/codex/responses/compact/",
                "https://relay.example/backend-api/codex/images/generations?client_version=0.145.0",
            ),
            (
                "https://relay.example/custom/%2F/v1/responses?api-version=2026-07",
                "https://relay.example/custom/%2F/v1/images/generations?api-version=2026-07&client_version=0.145.0",
            ),
            (
                "https://relay.example/v1/chat/completions?api-version=2026-07",
                "https://relay.example/v1/images/generations?api-version=2026-07&client_version=0.145.0",
            ),
            (
                "https://relay.example/v1/images/edits",
                "https://relay.example/v1/images/generations?client_version=0.145.0",
            ),
        ];

        for (base_url, expected) in cases {
            assert_eq!(
                rewrite_codex_standalone_full_url(
                    base_url,
                    Some("client_version=0.145.0"),
                    CodexStandaloneEndpoint::ImagesGenerations,
                )
                .expect("known Codex full URL should be rewritable"),
                expected
            );
        }
    }

    #[test]
    fn images_generations_preserves_existing_full_images_url() {
        let url = rewrite_codex_standalone_full_url(
            "https://relay.example/v1/images/generations?api-version=2026-07",
            Some("client_version=0.145.0"),
            CodexStandaloneEndpoint::ImagesGenerations,
        )
        .expect("full Images URL should be preserved");

        assert_eq!(
            url,
            "https://relay.example/v1/images/generations?api-version=2026-07&client_version=0.145.0"
        );
    }

    #[test]
    fn images_generations_rejects_opaque_full_url_instead_of_misrouting_payload() {
        let error = rewrite_codex_standalone_full_url(
            "https://relay.example/custom/rpc-endpoint",
            Some("client_version=0.145.0"),
            CodexStandaloneEndpoint::ImagesGenerations,
        )
        .expect_err("opaque endpoint must fail closed");

        assert!(matches!(
            error,
            ProxyError::ConfigError(message)
                if message.contains("cannot derive /images/generations")
        ));
    }

    #[test]
    fn codex_standalone_endpoint_recognizes_images_edits() {
        assert!(matches!(
            CodexStandaloneEndpoint::from_effective_endpoint(
                "/images/edits?client_version=0.145.0"
            ),
            Some(CodexStandaloneEndpoint::ImagesEdits)
        ));
        // Codex ImageGen never calls the variations route; keep it unrouted.
        assert!(CodexStandaloneEndpoint::from_effective_endpoint("/images/variations").is_none());
    }

    #[test]
    fn images_edits_rewrites_known_full_codex_urls() {
        let cases = [
            (
                "https://relay.example/Gateway/v1/Chat/Completions/?api-version=CaseValue#fragment",
                "https://relay.example/Gateway/v1/images/edits?api-version=CaseValue&client_version=0.145.0",
            ),
            (
                "https://relay.example/v1/responses",
                "https://relay.example/v1/images/edits?client_version=0.145.0",
            ),
            (
                "https://relay.example/backend-api/codex/responses/compact/",
                "https://relay.example/backend-api/codex/images/edits?client_version=0.145.0",
            ),
            (
                "https://relay.example/v1/chat/completions?api-version=2026-07",
                "https://relay.example/v1/images/edits?api-version=2026-07&client_version=0.145.0",
            ),
            (
                "https://relay.example/v1/images/generations?api-version=2026-07",
                "https://relay.example/v1/images/edits?api-version=2026-07&client_version=0.145.0",
            ),
        ];

        for (base_url, expected) in cases {
            assert_eq!(
                rewrite_codex_standalone_full_url(
                    base_url,
                    Some("client_version=0.145.0"),
                    CodexStandaloneEndpoint::ImagesEdits,
                )
                .expect("known Codex full URL should be rewritable"),
                expected
            );
        }
    }

    #[test]
    fn images_edits_preserves_existing_full_edits_url() {
        let url = rewrite_codex_standalone_full_url(
            "https://relay.example/v1/images/edits?api-version=2026-07",
            Some("client_version=0.145.0"),
            CodexStandaloneEndpoint::ImagesEdits,
        )
        .expect("full Images edits URL should be preserved");

        assert_eq!(
            url,
            "https://relay.example/v1/images/edits?api-version=2026-07&client_version=0.145.0"
        );
    }

    #[test]
    fn images_edits_rejects_opaque_full_url_instead_of_misrouting_payload() {
        let error = rewrite_codex_standalone_full_url(
            "https://relay.example/custom/rpc-endpoint",
            Some("client_version=0.145.0"),
            CodexStandaloneEndpoint::ImagesEdits,
        )
        .expect_err("opaque endpoint must fail closed");

        assert!(matches!(
            error,
            ProxyError::ConfigError(message)
                if message.contains("cannot derive /images/edits")
        ));
    }

    #[test]
    fn alpha_search_rejects_opaque_full_url_instead_of_misrouting_payload() {
        let error = rewrite_codex_standalone_full_url(
            "https://relay.example/custom/rpc-endpoint",
            Some("client_version=0.144.6"),
            CodexStandaloneEndpoint::AlphaSearch,
        )
        .expect_err("opaque endpoint must fail closed");

        assert!(matches!(
            error,
            ProxyError::ConfigError(message)
                if message.contains("cannot derive /alpha/search")
        ));
    }

    fn codex_provider(base_url: &str, full_url: bool) -> Provider {
        provider(
            json!({"config": format!("base_url = \"{base_url}\"\n")}),
            Some(crate::provider::ProviderMeta {
                is_full_url: Some(full_url),
                ..Default::default()
            }),
        )
    }

    fn codex_target(base_url: &str, full_url: bool, endpoint: &str) -> Result<String, ProxyError> {
        let p = codex_provider(base_url, full_url);
        let route = Route::resolve(&AppType::Codex, &p, endpoint, base_url);
        let adapter = get_adapter(&AppType::Codex).expect("codex adapter");
        resolve_upstream_target(
            adapter.as_ref(),
            &p,
            base_url,
            endpoint,
            &route,
            None,
            false,
            &json!({}),
        )
        .map(|target| target.url)
    }

    #[test]
    fn codex_standalone_routes_resolve_like_upstream() {
        // Base URL mode: the adapter appends the endpoint.
        assert_eq!(
            codex_target("https://relay.example/v1", false, "/alpha/search?x=1").unwrap(),
            "https://relay.example/v1/alpha/search?x=1"
        );
        assert_eq!(
            codex_target("https://relay.example/v1", false, "/images/generations").unwrap(),
            "https://relay.example/v1/images/generations"
        );
        assert_eq!(
            codex_target("https://relay.example/v1", false, "/images/edits").unwrap(),
            "https://relay.example/v1/images/edits"
        );
        // A complete endpoint pasted with the full-URL switch off is rewritten too.
        assert_eq!(
            codex_target(
                "https://relay.example/v1/chat/completions",
                false,
                "/images/edits"
            )
            .unwrap(),
            "https://relay.example/v1/images/edits"
        );
        // Full-URL mode derives the sibling endpoint.
        assert_eq!(
            codex_target("https://relay.example/v1/responses", true, "/alpha/search").unwrap(),
            "https://relay.example/v1/alpha/search"
        );
        assert_eq!(
            codex_target(
                "https://relay.example/v1/responses",
                true,
                "/images/generations?client_version=1"
            )
            .unwrap(),
            "https://relay.example/v1/images/generations?client_version=1"
        );
        // Opaque full URLs fail closed.
        assert!(matches!(
            codex_target("https://relay.example/rpc", true, "/images/edits"),
            Err(ProxyError::ConfigError(_))
        ));
        // Ordinary Responses requests keep the exact full URL.
        assert_eq!(
            codex_target("https://relay.example/custom", true, "/responses").unwrap(),
            "https://relay.example/custom"
        );
    }

    #[test]
    fn managed_oauth_providers_ignore_a_stale_full_url_flag() {
        let mut p = codex_provider("https://chatgpt.com/backend-api/codex", true);
        p.meta.as_mut().unwrap().provider_type = Some("codex_oauth".into());
        let route = Route::resolve(
            &AppType::Codex,
            &p,
            "/responses",
            "https://chatgpt.com/backend-api/codex",
        );
        assert!(!route.is_full_url);
    }
}
