//! Upstream header assembly for `forward()` (REF-03): auth header resolution,
//! Copilot optimizer header rewrites, `anthropic-beta` / User-Agent selection
//! and the order-preserving client-header rewrite.

use super::request_builder::{CopilotOptimization, RouteFlags};
use super::*;

pub(super) type HeaderList = Vec<(http::HeaderName, http::HeaderValue)>;

/// Copilot 指纹头名（由 get_auth_headers 注入，需在原始头中去重）
const COPILOT_FINGERPRINT_HEADERS: &[&str] = &[
    "user-agent",
    "editor-version",
    "editor-plugin-version",
    "copilot-integration-id",
    "x-github-api-version",
    "openai-intent",
    // 新增 headers
    "x-initiator",
    "x-interaction-type",
    "x-interaction-id",
    "x-vscode-user-agent-library-version",
    "x-request-id",
    "x-agent-task-id",
];

/// Inputs of [`assemble_upstream_headers`].
pub(super) struct HeaderPlan<'a> {
    pub(super) route: &'a RouteFlags,
    pub(super) upstream_host: Option<String>,
    pub(super) auth_headers: &'a [(http::HeaderName, http::HeaderValue)],
    pub(super) force_identity_encoding: bool,
    pub(super) custom_user_agent: Option<http::HeaderValue>,
    pub(super) anthropic_beta_value: Option<String>,
    pub(super) should_send_anthropic_headers: bool,
    pub(super) codex_oauth_session_headers: HeaderList,
}

impl RequestForwarder {
    /// Resolve the adapter's auth headers (Copilot / Codex OAuth tokens are
    /// fetched from their managers) plus the Codex OAuth session headers.
    pub(super) async fn resolve_auth_headers(
        &self,
        adapter: &dyn ProviderAdapter,
        provider: &Provider,
    ) -> Result<(HeaderList, HeaderList), ProxyError> {
        // Codex OAuth 需要注入的 ChatGPT-Account-Id（在动态 token 获取期间填充）
        let mut codex_oauth_account_id: Option<String> = None;
        let mut should_send_codex_oauth_session_headers = false;

        // 获取认证头（提前准备，用于内联替换）
        let mut auth_headers = if let Some(mut auth) = adapter.extract_auth(provider) {
            // GitHub Copilot 特殊处理：从 CopilotAuthManager 获取真实 token
            if auth.strategy == AuthStrategy::GitHubCopilot {
                auth = self.resolve_copilot_auth(provider).await?;
            }

            // Codex OAuth 特殊处理：从 CodexOAuthManager 获取真实 access_token
            if auth.strategy == AuthStrategy::CodexOAuth {
                let (resolved, account_id) = self.resolve_codex_oauth_auth(provider).await?;
                auth = resolved;
                should_send_codex_oauth_session_headers = true;
                codex_oauth_account_id = account_id;
            }

            adapter.get_auth_headers(&auth)?
        } else {
            Vec::new()
        };

        // 注入 Codex OAuth 的 ChatGPT-Account-Id header（如果有 account_id）
        if let Some(ref account_id) = codex_oauth_account_id {
            if let Ok(hv) = http::HeaderValue::from_str(account_id) {
                auth_headers.push((http::HeaderName::from_static("chatgpt-account-id"), hv));
            }
        }

        let codex_oauth_session_headers =
            if should_send_codex_oauth_session_headers && self.session_client_provided {
                build_codex_oauth_session_headers(&self.session_id)
            } else {
                Vec::new()
            };
        Ok((auth_headers, codex_oauth_session_headers))
    }

    /// Copilot 优化器：动态 header 注入。
    pub(super) fn apply_copilot_optimization_headers(
        &self,
        auth_headers: &mut HeaderList,
        optimization: &CopilotOptimization,
    ) {
        let (classification, det_request_id, interaction_id) = optimization;
        for (name, value) in auth_headers.iter_mut() {
            match name.as_str() {
                "x-initiator" if self.copilot_optimizer_config.request_classification => {
                    *value = http::HeaderValue::from_static(classification.initiator);
                }
                "x-interaction-type" if classification.is_subagent => {
                    // 子代理请求：conversation-subagent 不计 premium interaction
                    *value = http::HeaderValue::from_static("conversation-subagent");
                }
                "x-request-id" | "x-agent-task-id" => {
                    if let Some(ref det_id) = det_request_id {
                        if let Ok(hv) = http::HeaderValue::from_str(det_id) {
                            *value = hv;
                        }
                    }
                }
                _ => {}
            }
        }

        // x-interaction-id：仅在有 session 时注入（不在 get_auth_headers 中）
        if let Some(ref iid) = interaction_id {
            if let Ok(hv) = http::HeaderValue::from_str(iid) {
                auth_headers.push((http::HeaderName::from_static("x-interaction-id"), hv));
            }
        }

        if classification.is_subagent {
            log::info!(
                "[Copilot] 子代理请求: x-initiator=agent, x-interaction-type=conversation-subagent"
            );
        }
    }
}

/// 自定义 User-Agent：与 stream_check / model_fetch 共用 parse_custom_user_agent，
/// 运行时静默忽略非法值（前端在输入处给非阻断提示，不在保存时阻断）。
/// Copilot 指纹 UA 不可覆盖。Codex→Anthropic emulation without a custom UA
/// overrides Codex's codex_cli_rs UA with the Claude Code UA.
pub(super) fn resolve_custom_user_agent(
    provider: &Provider,
    route: &RouteFlags,
) -> Option<http::HeaderValue> {
    let custom_user_agent = if route.is_copilot {
        None
    } else {
        provider
            .meta
            .as_ref()
            .and_then(|meta| meta.custom_user_agent_header().ok().flatten())
    };
    if custom_user_agent.is_none() && route.codex_impersonate_claude_code {
        Some(http::HeaderValue::from_static(CLAUDE_CODE_USER_AGENT))
    } else {
        custom_user_agent
    }
}

/// 预计算 anthropic-beta 值（Claude 原生 Anthropic 格式，或 Codex→Anthropic
/// 的 emulation / [1m] 标记）。
pub(super) fn build_anthropic_beta_value(
    client_headers: &axum::http::HeaderMap,
    should_send_anthropic_headers: bool,
    codex_impersonate_claude_code: bool,
    codex_anthropic_one_m: bool,
) -> Option<String> {
    if should_send_anthropic_headers {
        const CLAUDE_CODE_BETA: &str = "claude-code-20250219";
        Some(if let Some(beta) = client_headers.get("anthropic-beta") {
            if let Ok(beta_str) = beta.to_str() {
                if beta_str.contains(CLAUDE_CODE_BETA) {
                    beta_str.to_string()
                } else {
                    format!("{CLAUDE_CODE_BETA},{beta_str}")
                }
            } else {
                CLAUDE_CODE_BETA.to_string()
            }
        } else {
            CLAUDE_CODE_BETA.to_string()
        })
    } else if codex_impersonate_claude_code || codex_anthropic_one_m {
        // Codex→Anthropic: emulation injects the claude-code marker; a [1m]
        // model injects the context-1m marker.
        let mut betas: Vec<&str> = Vec::new();
        if codex_impersonate_claude_code {
            betas.push("claude-code-20250219");
        }
        if codex_anthropic_one_m {
            betas.push("context-1m-2025-08-07");
        }
        Some(betas.join(","))
    } else {
        None
    }
}

/// Connection / tracing / CDN headers that are never forwarded.
fn is_hop_or_tracing_header(key_str: &str) -> bool {
    matches!(
        key_str,
        "content-length"
            | "transfer-encoding"
            // FEAT-03: CC Switch's own proxy token never goes upstream.
            | "x-cc-switch-token"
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

/// 构建有序 HeaderMap — 内联替换，保持客户端原始顺序；随后补齐缺失的
/// 认证 / encoding / accept / UA / anthropic 头、Codex OAuth 会话头与
/// content-type。
pub(super) fn assemble_upstream_headers(
    headers: &axum::http::HeaderMap,
    plan: HeaderPlan<'_>,
) -> http::HeaderMap {
    let route = plan.route;
    let copilot_fingerprint_headers: &[&str] = if route.is_copilot {
        COPILOT_FINGERPRINT_HEADERS
    } else {
        &[]
    };

    let mut ordered_headers = http::HeaderMap::new();
    let mut saw_auth = false;
    let mut saw_accept_encoding = false;
    let mut saw_accept = false;
    let mut saw_user_agent = false;
    let mut saw_anthropic_beta = false;
    let mut saw_anthropic_version = false;

    for (key, value) in headers {
        let key_str = key.as_str();

        // --- host — 原位替换为上游 host（保持客户端原始位置） ---
        if key_str.eq_ignore_ascii_case("host") {
            if let Some(ref host_val) = plan.upstream_host {
                if let Ok(hv) = http::HeaderValue::from_str(host_val) {
                    ordered_headers.append(key.clone(), hv);
                }
            }
            continue;
        }

        // --- 连接 / 追踪 / CDN 类 — 无条件跳过 ---
        if is_hop_or_tracing_header(key_str) {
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
            if route.codex_official_auth_passthrough
                && key_str.eq_ignore_ascii_case("authorization")
            {
                saw_auth = true;
                ordered_headers.append(key.clone(), value.clone());
                continue;
            }
            if !saw_auth {
                saw_auth = true;
                for (ah_name, ah_value) in plan.auth_headers {
                    ordered_headers.append(ah_name.clone(), ah_value.clone());
                }
            }
            continue;
        }

        // --- x-app — during Codex→Anthropic emulation, `cli` is injected uniformly below ---
        if route.codex_impersonate_claude_code && key_str.eq_ignore_ascii_case("x-app") {
            continue;
        }

        // --- Codex/OpenAI fingerprint headers — never leak to an Anthropic upstream ---
        // These are client/session identifiers from the incoming Codex request,
        // not Anthropic protocol headers. Forwarding them both leaks identity and
        // can defeat strict gateway fingerprint checks.
        // The full set lives in `is_codex_client_fingerprint_header` so it stays in one
        // place. (HeaderName is lowercased by the http crate, so a direct match is safe.)
        if route.codex_responses_to_anthropic && is_codex_client_fingerprint_header(key_str) {
            continue;
        }

        // --- accept — force application/json on the Codex→Anthropic path ---
        // The Codex CLI sends `Accept: text/event-stream`, whereas a native
        // Anthropic client sends `application/json` (streaming is driven by
        // the body's stream:true). Strict Anthropic gateways return 406 Not
        // Acceptable for an event-stream Accept, so normalize it here.
        if route.codex_responses_to_anthropic && key_str.eq_ignore_ascii_case("accept") {
            if !saw_accept {
                saw_accept = true;
                ordered_headers.append(
                    http::header::ACCEPT,
                    http::HeaderValue::from_static("application/json"),
                );
            }
            continue;
        }

        // --- accept-encoding — transform / SSE 路径强制 identity，其余保留原值 ---
        if key_str.eq_ignore_ascii_case("accept-encoding") {
            if !saw_accept_encoding {
                saw_accept_encoding = true;
                if plan.force_identity_encoding {
                    ordered_headers.append(
                        http::header::ACCEPT_ENCODING,
                        http::HeaderValue::from_static("identity"),
                    );
                } else {
                    ordered_headers.append(key.clone(), value.clone());
                }
            }
            continue;
        }

        // --- user-agent: provider-level override for local proxy routing ---
        if !route.is_copilot && key_str.eq_ignore_ascii_case("user-agent") {
            if !saw_user_agent {
                saw_user_agent = true;
                if let Some(ref ua) = plan.custom_user_agent {
                    ordered_headers.append(http::header::USER_AGENT, ua.clone());
                } else {
                    ordered_headers.append(key.clone(), value.clone());
                }
            }
            continue;
        }

        // --- anthropic-beta — 用重建值替换（确保含 claude-code 标记） ---
        if key_str.eq_ignore_ascii_case("anthropic-beta") {
            if !saw_anthropic_beta {
                saw_anthropic_beta = true;
                if let Some(ref beta_val) = plan.anthropic_beta_value {
                    if let Ok(hv) = http::HeaderValue::from_str(beta_val) {
                        ordered_headers.append("anthropic-beta", hv);
                    }
                }
            }
            continue;
        }

        // --- anthropic-version — 透传客户端值 ---
        if key_str.eq_ignore_ascii_case("anthropic-version") {
            if plan.should_send_anthropic_headers {
                saw_anthropic_version = true;
                ordered_headers.append(key.clone(), value.clone());
            }
            continue;
        }

        // --- Copilot 指纹头 — 跳过（由 auth_headers 提供） ---
        if copilot_fingerprint_headers
            .iter()
            .any(|h| key_str.eq_ignore_ascii_case(h))
        {
            continue;
        }

        // --- 默认：透传 ---
        ordered_headers.append(key.clone(), value.clone());
    }

    // 如果原始请求中没有认证头，在末尾追加
    if !saw_auth && !plan.auth_headers.is_empty() {
        for (ah_name, ah_value) in plan.auth_headers {
            ordered_headers.append(ah_name.clone(), ah_value.clone());
        }
    }

    // transform / SSE 路径在缺失时补 identity；普通透传不主动补 accept-encoding
    if !saw_accept_encoding && plan.force_identity_encoding {
        ordered_headers.append(
            http::header::ACCEPT_ENCODING,
            http::HeaderValue::from_static("identity"),
        );
    }

    // On the Codex→Anthropic path, add application/json when Accept is missing (matching a native Anthropic client).
    if route.codex_responses_to_anthropic && !saw_accept {
        ordered_headers.append(
            http::header::ACCEPT,
            http::HeaderValue::from_static("application/json"),
        );
    }

    // Codex→Anthropic emulation: inject Claude Code's x-app: cli
    if route.codex_impersonate_claude_code {
        ordered_headers.append("x-app", http::HeaderValue::from_static("cli"));
    }

    if !saw_user_agent {
        if let Some(ref ua) = plan.custom_user_agent {
            ordered_headers.append(http::header::USER_AGENT, ua.clone());
        }
    }

    // 如果原始请求中没有 anthropic-beta 且有值需要添加，追加
    if !saw_anthropic_beta {
        if let Some(ref beta_val) = plan.anthropic_beta_value {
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
    if (plan.should_send_anthropic_headers || route.codex_responses_to_anthropic)
        && !saw_anthropic_version
    {
        ordered_headers.append(
            "anthropic-version",
            http::HeaderValue::from_static("2023-06-01"),
        );
    }

    // Codex OAuth 反代尽量对齐官方 Codex CLI 的会话路由信号。
    // 只发送客户端提供的 session_id；生成的 UUID 每次不同，反而会破坏前缀缓存。
    for (name, value) in plan.codex_oauth_session_headers {
        ordered_headers.insert(name, value);
    }

    // 确保 content-type 存在
    if !ordered_headers.contains_key(http::header::CONTENT_TYPE) {
        ordered_headers.insert(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/json"),
        );
    }

    ordered_headers
}
