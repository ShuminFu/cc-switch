//! Client → upstream header rewriting for the forwarder.

use super::*;

/// Inputs that decide how client headers are rewritten for the upstream.
pub(super) struct HeaderRewrite<'a> {
    pub upstream_host: Option<&'a str>,
    pub codex_official_auth_passthrough: bool,
    pub auth_headers: &'a [(http::HeaderName, http::HeaderValue)],
    pub codex_impersonate_claude_code: bool,
    pub codex_responses_to_anthropic: bool,
    pub force_identity_encoding: bool,
    pub is_copilot: bool,
    pub custom_user_agent: Option<&'a http::HeaderValue>,
    pub anthropic_beta_value: Option<&'a str>,
    pub should_send_anthropic_headers: bool,
    pub copilot_fingerprint_headers: &'a [&'a str],
}

/// Rewritten headers plus which special headers the client sent.
#[derive(Default)]
pub(super) struct RewrittenHeaders {
    pub headers: http::HeaderMap,
    pub saw_auth: bool,
    pub saw_accept_encoding: bool,
    pub saw_accept: bool,
    pub saw_user_agent: bool,
    pub saw_anthropic_beta: bool,
    pub saw_anthropic_version: bool,
}

/// Builds the upstream header map in the client's original order, replacing
/// host/auth/user-agent/anthropic headers in place and dropping hop-by-hop,
/// tracing and CDN headers.
pub(super) fn rewrite_client_headers(
    client_headers: &axum::http::HeaderMap,
    plan: &HeaderRewrite<'_>,
) -> RewrittenHeaders {
    let mut out = RewrittenHeaders::default();
    for (key, value) in client_headers {
        let key_str = key.as_str();

        // --- host — 原位替换为上游 host（保持客户端原始位置） ---
        if key_str.eq_ignore_ascii_case("host") {
            if let Some(host_val) = plan.upstream_host {
                if let Ok(hv) = http::HeaderValue::from_str(host_val) {
                    out.headers.append(key.clone(), hv);
                }
            }
            continue;
        }

        // --- 连接 / 追踪 / CDN 类 — 无条件跳过 ---
        if matches!(
            key_str,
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
        ) {
            continue;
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
            if plan.codex_official_auth_passthrough && key_str.eq_ignore_ascii_case("authorization")
            {
                out.saw_auth = true;
                out.headers.append(key.clone(), value.clone());
                continue;
            }
            if !out.saw_auth {
                out.saw_auth = true;
                for (ah_name, ah_value) in plan.auth_headers {
                    out.headers.append(ah_name.clone(), ah_value.clone());
                }
            }
            continue;
        }

        // --- x-app — during Codex→Anthropic emulation, `cli` is injected uniformly below ---
        if plan.codex_impersonate_claude_code && key_str.eq_ignore_ascii_case("x-app") {
            continue;
        }

        // --- Codex/OpenAI fingerprint headers — never leak to an Anthropic upstream ---
        // These are client/session identifiers from the incoming Codex request,
        // not Anthropic protocol headers. Forwarding them both leaks identity and
        // can defeat strict gateway fingerprint checks.
        // The full set lives in `is_codex_client_fingerprint_header` so it stays in one
        // place. (HeaderName is lowercased by the http crate, so a direct match is safe.)
        if plan.codex_responses_to_anthropic && is_codex_client_fingerprint_header(key_str) {
            continue;
        }

        // --- accept — force application/json on the Codex→Anthropic path ---
        // The Codex CLI sends `Accept: text/event-stream`, whereas a native
        // Anthropic client sends `application/json` (streaming is driven by
        // the body's stream:true). Strict Anthropic gateways return 406 Not
        // Acceptable for an event-stream Accept, so normalize it here.
        if plan.codex_responses_to_anthropic && key_str.eq_ignore_ascii_case("accept") {
            if !out.saw_accept {
                out.saw_accept = true;
                out.headers.append(
                    http::header::ACCEPT,
                    http::HeaderValue::from_static("application/json"),
                );
            }
            continue;
        }

        // --- accept-encoding — transform / SSE 路径强制 identity，其余保留原值 ---
        if key_str.eq_ignore_ascii_case("accept-encoding") {
            if !out.saw_accept_encoding {
                out.saw_accept_encoding = true;
                if plan.force_identity_encoding {
                    out.headers.append(
                        http::header::ACCEPT_ENCODING,
                        http::HeaderValue::from_static("identity"),
                    );
                } else {
                    out.headers.append(key.clone(), value.clone());
                }
            }
            continue;
        }

        // --- user-agent: provider-level override for local proxy routing ---
        if !plan.is_copilot && key_str.eq_ignore_ascii_case("user-agent") {
            if !out.saw_user_agent {
                out.saw_user_agent = true;
                if let Some(ua) = plan.custom_user_agent {
                    out.headers.append(http::header::USER_AGENT, ua.clone());
                } else {
                    out.headers.append(key.clone(), value.clone());
                }
            }
            continue;
        }

        // --- anthropic-beta — 用重建值替换（确保含 claude-code 标记） ---
        if key_str.eq_ignore_ascii_case("anthropic-beta") {
            if !out.saw_anthropic_beta {
                out.saw_anthropic_beta = true;
                if let Some(beta_val) = plan.anthropic_beta_value {
                    if let Ok(hv) = http::HeaderValue::from_str(beta_val) {
                        out.headers.append("anthropic-beta", hv);
                    }
                }
            }
            continue;
        }

        // --- anthropic-version — 透传客户端值 ---
        if key_str.eq_ignore_ascii_case("anthropic-version") {
            if plan.should_send_anthropic_headers {
                out.saw_anthropic_version = true;
                out.headers.append(key.clone(), value.clone());
            }
            continue;
        }

        // --- Copilot 指纹头 — 跳过（由 auth_headers 提供） ---
        if plan
            .copilot_fingerprint_headers
            .iter()
            .any(|h| key_str.eq_ignore_ascii_case(h))
        {
            continue;
        }

        // --- 默认：透传 ---
        out.headers.append(key.clone(), value.clone());
    }
    out
}
