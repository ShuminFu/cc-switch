//! 请求处理器
//!
//! 每个代理路由由一个 [`RouteSpec`] 描述（应用、日志标签、客户端协议、请求体解码、
//! 上游端点与错误形态），共用一条流水线 [`run_pipeline`]：
//! 读取（限长）→ 解码 → `RequestContext::new` → `forward_with_retry` →
//! 失败记录 → 交给路由自己的响应处理（透传或协议桥接，CCS-601）。
//!
//! - `claude`：Claude 客户端 ⇄ OpenAI Chat / Responses / Gemini 上游的响应桥接
//! - `codex`：Codex（Responses）客户端 ⇄ Chat / Anthropic 上游的响应桥接与错误体
//! - `sniff`：上游响应体的现场诊断（#2234）

mod claude;
mod codex;
mod sniff;

use super::{
    content_encoding::{decompress_body, get_content_encoding, is_supported_content_encoding},
    error_mapper::{get_error_message, map_proxy_error_to_status},
    forwarder::ActiveConnectionGuard,
    handler_config::{
        CLAUDE_PARSER_CONFIG, CODEX_PARSER_CONFIG, GEMINI_PARSER_CONFIG, OPENAI_PARSER_CONFIG,
    },
    handler_context::RequestContext,
    hyper_client::ProxyResponse,
    ingress::{client_error_response, parse_json_body, read_limited_body, ClientProtocol},
    kinds::ApiFormat,
    providers::{
        claude_api_format, get_adapter,
        transform_codex_chat::{self, CodexToolContext},
        transform_gemini::{self, AnthropicToolSchemaHints},
    },
    response_processor::process_response,
    server::ProxyState,
    types::*,
    ProxyError,
};
use crate::app_config::AppType;
use axum::{extract::State, http::StatusCode, Json};
use bytes::Bytes;
use serde_json::{json, Value};

#[cfg(test)]
use super::codec::protocol::{ChatCodec, ProtocolCodec, ResponsesCodec};
#[cfg(test)]
use claude::should_use_claude_transform_streaming;
#[cfg(test)]
use codex::codex_proxy_error_json;
#[cfg(test)]
use sniff::{body_looks_like_sse, body_snippet, upstream_body_parse_error};

type HandlerResult = Result<axum::response::Response, ProxyError>;

// ============================================================================
// 健康检查和状态查询（简单端点）
// ============================================================================

/// 健康检查
pub async fn health_check() -> (StatusCode, Json<Value>) {
    (
        StatusCode::OK,
        Json(json!({
            "status": "healthy",
            "timestamp": chrono::Utc::now().to_rfc3339(),
        })),
    )
}

/// 获取服务状态
pub async fn get_status(State(state): State<ProxyState>) -> Result<Json<ProxyStatus>, ProxyError> {
    let mut status = state.status.read().await.clone();
    status.live.clone().fill(&mut status);
    Ok(Json(status))
}

/// GET /metrics — Prometheus exposition (CCS-707).
///
/// Opt-in (`proxyMetricsEnabled`, 404 otherwise) and answered over a
/// loopback connection, or to a caller with a valid inbound key (CCS-911).
pub async fn handle_metrics(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> axum::response::Response {
    use super::metrics::prometheus;
    use axum::response::IntoResponse;

    if !crate::settings::get_settings().proxy_metrics_enabled {
        return (StatusCode::NOT_FOUND, "metrics endpoint is disabled").into_response();
    }
    let keyed = request
        .extensions()
        .get::<super::inbound_keys::InboundIdentity>()
        .is_some();
    if !keyed && !super::ingress::peer_is_loopback(&request) {
        return (
            StatusCode::FORBIDDEN,
            "metrics are only served to loopback callers",
        )
            .into_response();
    }

    let metrics = super::metrics::global();
    let breakers = prometheus::breaker_samples(&state).await;
    // CCS-1002: cooldowns live in the cooldown registry, not the breaker.
    let cooldowns = prometheus::cooldown_samples(&state.provider_router);
    // Display names of the providers that appear in the output.
    let mut wanted: std::collections::BTreeSet<(String, String)> = metrics
        .labelled_series()
        .into_iter()
        .map(|(key, _)| (key.app, key.provider))
        .collect();
    wanted.extend(breakers.iter().map(|b| (b.app.clone(), b.provider.clone())));
    wanted.extend(
        cooldowns
            .iter()
            .map(|c| (c.app.clone(), c.provider.clone())),
    );
    // CCS-1313: budgets, limit queues, shadow, demotions.
    let mut routing = super::metrics::routing::collect(&state.provider_router).await;
    let db = state.db.clone();
    let key_db = state.db.clone();
    routing.key_spend =
        tokio::task::spawn_blocking(move || super::metrics::routing::key_spend(&key_db))
            .await
            .unwrap_or_default();
    let providers = tokio::task::spawn_blocking(move || {
        let mut by_app: std::collections::HashMap<String, Vec<(String, String)>> =
            Default::default();
        let mut out = Vec::new();
        for (app, id) in wanted {
            let names = by_app.entry(app.clone()).or_insert_with(|| {
                db.get_all_providers(&app)
                    .map(|all| {
                        all.into_iter()
                            .map(|(id, p)| (id, p.name))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            });
            if let Some((_, name)) = names.iter().find(|(pid, _)| *pid == id) {
                out.push(prometheus::ProviderInfo {
                    app,
                    provider: id,
                    name: name.clone(),
                });
            }
        }
        out
    })
    .await
    .unwrap_or_default();

    let mut body = prometheus::render(metrics, &breakers, &cooldowns, &providers);
    // CCS-913: dropped OTLP spans.
    body.push_str(&super::otel::render_prometheus());
    // CCS-1309: requests and cost per inbound key.
    body.push_str(&super::inbound_keys::render_prometheus());
    body.push_str(&super::metrics::routing::render(&routing));
    (
        [(axum::http::header::CONTENT_TYPE, prometheus::CONTENT_TYPE)],
        body,
    )
        .into_response()
}

/// GET /v1/models — Codex model list (reachability check)
///
/// Codex CLI probes this endpoint at startup and deserializes the response as a
/// catalog with a top-level `models` field.  Return the cc-switch–managed model
/// catalog file directly so the format always matches what the current version
/// of Codex expects.
///
/// Only serves the catalog when the live config.toml still references the
/// cc-switch–owned `model_catalog_json`, using the same path ownership rules as
/// Codex live-setting import.
pub async fn handle_models() -> Result<Json<Value>, ProxyError> {
    // CCS-516: served from an mtime-keyed cache; the stat/read calls run on
    // the blocking pool instead of a tokio worker.
    let catalog = tokio::task::spawn_blocking(|| {
        super::models_catalog::global().get(
            &crate::codex_config::get_codex_config_path(),
            &crate::codex_config::get_codex_model_catalog_path(),
        )
    })
    .await
    .map_err(|e| ProxyError::Internal(format!("models catalog task failed: {e}")))?;
    Ok(Json(catalog))
}

// ============================================================================
// 路由描述与公共流水线（CCS-601）
// ============================================================================

/// How a route turns its request body into JSON.
#[derive(Clone, Copy)]
enum BodyDecode {
    /// Plain JSON.
    Json,
    /// JSON, possibly zstd/gzip/… compressed by Codex clients.
    CodexJson,
    /// JSON, or no body at all (`Value::Null`) for read-only GET endpoints.
    OptionalJson,
}

/// How a route derives the upstream endpoint.
#[derive(Clone, Copy)]
enum EndpointRule {
    /// The request path and query, minus an optional local route prefix.
    FromUri { strip_prefix: Option<&'static str> },
    /// A fixed upstream path plus the client's query string.
    Fixed(&'static str),
}

/// How forwarding errors reach the client.
#[derive(Clone, Copy)]
enum ErrorStyle {
    /// `ProxyError`'s own response.
    Proxy,
    /// An enriched Responses-style error body (Codex clients).
    Codex,
}

/// Everything that distinguishes one proxy route from another before the
/// response is processed.
struct RouteSpec {
    app_type: AppType,
    tag: &'static str,
    app_type_str: &'static str,
    client: ClientProtocol,
    decode: BodyDecode,
    endpoint: EndpointRule,
    errors: ErrorStyle,
    /// Gemini carries the model in the URI path.
    model_from_uri: bool,
}

const CLAUDE_ROUTE: RouteSpec = RouteSpec {
    app_type: AppType::Claude,
    tag: "Claude",
    app_type_str: "claude",
    client: ClientProtocol::Anthropic,
    decode: BodyDecode::Json,
    endpoint: EndpointRule::FromUri { strip_prefix: None },
    errors: ErrorStyle::Proxy,
    model_from_uri: false,
};

const CLAUDE_DESKTOP_ROUTE: RouteSpec = RouteSpec {
    app_type: AppType::ClaudeDesktop,
    tag: "Claude Desktop",
    app_type_str: "claude-desktop",
    endpoint: EndpointRule::FromUri {
        strip_prefix: Some("/claude-desktop"),
    },
    ..CLAUDE_ROUTE
};

const CODEX_CHAT_ROUTE: RouteSpec = RouteSpec {
    app_type: AppType::Codex,
    tag: "Codex",
    app_type_str: "codex",
    client: ClientProtocol::OpenAi,
    decode: BodyDecode::CodexJson,
    endpoint: EndpointRule::Fixed("/chat/completions"),
    errors: ErrorStyle::Codex,
    model_from_uri: false,
};

const CODEX_RESPONSES_ROUTE: RouteSpec = RouteSpec {
    endpoint: EndpointRule::Fixed("/responses"),
    ..CODEX_CHAT_ROUTE
};

const CODEX_COMPACT_ROUTE: RouteSpec = RouteSpec {
    endpoint: EndpointRule::Fixed("/responses/compact"),
    ..CODEX_CHAT_ROUTE
};

const GROK_RESPONSES_ROUTE: RouteSpec = RouteSpec {
    app_type: AppType::GrokBuild,
    tag: "Grok Build",
    app_type_str: "grokbuild",
    ..CODEX_RESPONSES_ROUTE
};

const GROK_COMPACT_ROUTE: RouteSpec = RouteSpec {
    endpoint: EndpointRule::Fixed("/responses/compact"),
    ..GROK_RESPONSES_ROUTE
};

const GEMINI_ROUTE: RouteSpec = RouteSpec {
    app_type: AppType::Gemini,
    tag: "Gemini",
    app_type_str: "gemini",
    client: ClientProtocol::Gemini,
    decode: BodyDecode::OptionalJson,
    endpoint: EndpointRule::FromUri { strip_prefix: None },
    errors: ErrorStyle::Proxy,
    model_from_uri: true,
};

/// A request that reached an upstream, ready for the route's response step.
struct Forwarded<T> {
    ctx: RequestContext,
    response: ProxyResponse,
    connection_guard: Option<ActiveConnectionGuard>,
    claude_api_format: Option<ApiFormat>,
    endpoint: String,
    is_stream: bool,
    /// What the route extracted from the request body before it was sent.
    extra: T,
}

/// Outcome of the shared pipeline.
enum Pipeline<T> {
    Forwarded(Box<Forwarded<T>>),
    /// The pipeline already produced the client response (client error or a
    /// Codex-shaped forwarding error).
    Done(axum::response::Response),
}

/// Runs the steps every route shares: bounded body read → decode →
/// `RequestContext` → forward with failover → error logging. `extract` sees
/// the decoded body before it is moved into the forwarder.
async fn run_pipeline<T>(
    state: &ProxyState,
    request: axum::extract::Request,
    spec: &RouteSpec,
    extract: impl FnOnce(&Value) -> T,
) -> Result<Pipeline<T>, ProxyError> {
    let (parts, req_body) = request.into_parts();
    let method = parts.method.clone();
    let uri = parts.uri;
    let mut headers = parts.headers;
    let extensions = parts.extensions;
    let body_bytes = match read_limited_body(req_body, state.max_request_body_bytes()).await {
        Ok(bytes) => bytes,
        Err(e) => return Ok(Pipeline::Done(client_error_response(spec.client, e))),
    };
    let decoded = match spec.decode {
        BodyDecode::Json => parse_json_body(&body_bytes),
        BodyDecode::CodexJson => decode_codex_request_body(&mut headers, body_bytes)
            .and_then(|bytes| parse_json_body(&bytes)),
        // GET 类只读端点（/v1beta/models 等）没有请求体，不能强制 parse 为 JSON
        BodyDecode::OptionalJson if body_bytes.is_empty() => Ok(Value::Null),
        BodyDecode::OptionalJson => parse_json_body(&body_bytes),
    };
    let body = match decoded {
        Ok(body) => body,
        Err(e) => return Ok(Pipeline::Done(client_error_response(spec.client, e))),
    };

    let mut ctx = RequestContext::new(
        state,
        &body,
        &headers,
        spec.app_type.clone(),
        spec.tag,
        spec.app_type_str,
    )
    .await?;
    if spec.model_from_uri {
        ctx = ctx.with_model_from_uri(&uri);
    }
    let identity = extensions.get::<super::inbound_keys::InboundIdentity>();
    if let Some(identity) = identity {
        // CCS-917: the allowlist covers the model the request ends up
        // with (alias and rule override), not only the one it named.
        if method == axum::http::Method::POST {
            if let Some(model) = identity.disallowed_model(effective_models(&ctx)) {
                return Ok(Pipeline::Done(model_not_allowed(spec, model)));
            }
        }
        ctx.inbound_key_id = Some(identity.id.clone());
        // CCS-1007: reserve the estimated cost against the key's budget.
        match super::inbound_keys::reserve(identity, ctx.estimated_cost_usd).await {
            Ok(reservation) => ctx
                .reservations
                .extend(reservation.map(std::sync::Arc::new)),
            Err(exceeded) => {
                return Ok(Pipeline::Done(super::ingress::key_budget_response(
                    spec.client,
                    &exceeded,
                )))
            }
        }
    }
    super::otel::record_request(spec.app_type_str, &ctx.request_model, &body);

    let endpoint = route_endpoint(spec, &uri);

    let is_stream = body
        .get("stream")
        .and_then(|s| s.as_bool())
        .unwrap_or(false);
    let extra = extract(&body);
    // CCS-702: a model alias replaces the client model before provider
    // model mapping (the original stays in ctx.request_model for the log).
    let mut body = body;
    if let Some(alias) = &ctx.route_overrides.alias_model {
        if body.get("model").is_some_and(Value::is_string) {
            body["model"] = Value::String(alias.clone());
        }
    }

    // CCS-712: a sampled share of non-streaming requests is mirrored to a
    // candidate in the background once the client's response arrived.
    // CCS-917: a key limited to some models is never mirrored to a shadow
    // candidate, whose model and provider the key may not be meant to use.
    let restricted = identity.is_some_and(|i| !i.allowed_models.is_empty());
    let shadow = if restricted {
        None
    } else {
        super::forwarder::shadow::plan(state, &ctx, &method, &body, &headers, is_stream).await
    };

    let forwarder = ctx.create_forwarder(state);
    let mut result = match forwarder
        .forward_with_retry(
            &spec.app_type,
            method,
            &endpoint,
            body,
            headers,
            extensions,
            ctx.get_providers(),
        )
        .await
    {
        Ok(result) => result,
        Err(mut err) => {
            if let Some(provider) = err.provider.take() {
                ctx.provider = provider;
            }
            ctx.routing.attempts = forwarder.take_attempts();
            // CCS-1009: the model the last attempt sent upstream labels the
            // error like a success would be labelled.
            ctx.outbound_model = forwarder.last_outbound_model();
            super::routing::decision::publish_and_store(
                state.provider_router.writer(),
                super::usage::recorder::logging_enabled(state),
                &ctx.routing,
                Some((&ctx.provider.id, &ctx.provider.name)),
            );
            log_forward_error(state, &ctx, is_stream, &err.error);
            return match spec.errors {
                ErrorStyle::Proxy => Err(err.error),
                ErrorStyle::Codex => Ok(Pipeline::Done(codex::build_codex_proxy_error_response(
                    &ctx, &endpoint, &err.error,
                )?)),
            };
        }
    };

    let connection_guard = result.connection_guard.take();
    ctx.outbound_model = result.outbound_model.take();
    ctx.provider = result.provider;
    ctx.routing.attempts = forwarder.take_attempts();
    if let Some(plan) = &shadow {
        plan.note(&mut ctx.routing, &ctx.provider.id);
    }
    super::routing::decision::publish_and_store(
        state.provider_router.writer(),
        super::usage::recorder::logging_enabled(state),
        &ctx.routing,
        Some((&ctx.provider.id, &ctx.provider.name)),
    );
    let response = match shadow {
        Some(plan) => plan.launch(
            result.response,
            &ctx.provider,
            ctx.outbound_model.clone(),
            &endpoint,
        ),
        None => result.response,
    };
    Ok(Pipeline::Forwarded(Box::new(Forwarded {
        ctx,
        response,
        connection_guard,
        claude_api_format: result.claude_api_format,
        endpoint,
        is_stream,
        extra,
    })))
}

// ============================================================================
// Claude API 处理器
// ============================================================================

/// 处理 /v1/messages 请求（Claude API）
///
/// 需要格式转换的供应商（OpenAI Chat / Responses / Gemini 上游）走 `claude` 模块的
/// 响应桥接，其余透传。
pub async fn handle_messages(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    run_messages(&state, request, &CLAUDE_ROUTE).await
}

pub async fn handle_claude_desktop_messages(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    validate_claude_desktop_gateway_auth(&state, request.headers())?;
    run_messages(&state, request, &CLAUDE_DESKTOP_ROUTE).await
}

pub async fn handle_claude_desktop_models(
    State(state): State<ProxyState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Value>, ProxyError> {
    validate_claude_desktop_gateway_auth(&state, &headers)?;
    let providers = state
        .provider_router
        .select_providers("claude-desktop")
        .await
        .map_err(|e| ProxyError::DatabaseError(e.to_string()))?;
    let provider = providers.first().ok_or(ProxyError::NoAvailableProvider)?;
    let response = crate::claude_desktop_config::model_list_response(provider)
        .map_err(|e| ProxyError::ConfigError(e.to_string()))?;
    Ok(Json(response))
}

/// Tool schema hints of an Anthropic request (used by the Gemini bridge).
fn tool_schema_hints(body: &Value) -> Option<AnthropicToolSchemaHints> {
    let hints = transform_gemini::extract_anthropic_tool_schema_hints(body);
    (!hints.is_empty()).then_some(hints)
}

async fn run_messages(
    state: &ProxyState,
    request: axum::extract::Request,
    spec: &RouteSpec,
) -> HandlerResult {
    let f = match run_pipeline(state, request, spec, tool_schema_hints).await? {
        Pipeline::Forwarded(f) => *f,
        Pipeline::Done(response) => return Ok(response),
    };
    let api_format = f
        .claude_api_format
        .unwrap_or_else(|| claude_api_format(&f.ctx.provider));

    // 检查是否需要格式转换（OpenRouter 等中转服务）。以转发实际解析出的格式为准：
    // 路由规则可能改写了上游格式（CCS-702）。
    let needs_transform = match f.claude_api_format {
        Some(format) => format.needs_transform(),
        None => get_adapter(&spec.app_type).needs_transform(&f.ctx.provider),
    };
    if needs_transform {
        return claude::handle_claude_transform(
            f.response,
            &f.ctx,
            state,
            f.extra,
            f.is_stream,
            api_format,
            f.connection_guard,
        )
        .await;
    }

    // 通用响应处理（透传模式）
    process_response(
        f.response,
        &f.ctx,
        state,
        &CLAUDE_PARSER_CONFIG,
        f.connection_guard,
    )
    .await
}

fn validate_claude_desktop_gateway_auth(
    state: &ProxyState,
    headers: &axum::http::HeaderMap,
) -> Result<(), ProxyError> {
    let Some(value) = headers.get(axum::http::header::AUTHORIZATION) else {
        return Err(ProxyError::AuthError(
            "Claude Desktop gateway 缺少 Authorization 头".to_string(),
        ));
    };
    let value = value
        .to_str()
        .map_err(|_| ProxyError::AuthError("Authorization 头格式无效".to_string()))?;
    let token = value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))
        .unwrap_or("")
        .trim();
    // CCS-910: constant-time compare against the cached token.
    let matches = super::gateway_auth::token_matches(state.db.as_ref(), token)
        .map_err(|e| ProxyError::AuthError(e.to_string()))?;
    if !matches {
        return Err(ProxyError::AuthError(
            "Claude Desktop gateway token 无效".to_string(),
        ));
    }
    Ok(())
}

// ============================================================================
// /v1/messages/count_tokens（CCS-709）
// ============================================================================

/// POST /v1/messages/count_tokens — Claude Code's `/context` and
/// auto-compaction ask for input-token counts here.
pub async fn handle_count_tokens(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    run_count_tokens(&state, request, &CLAUDE_ROUTE).await
}

pub async fn handle_claude_desktop_count_tokens(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    validate_claude_desktop_gateway_auth(&state, request.headers())?;
    run_count_tokens(&state, request, &CLAUDE_DESKTOP_ROUTE).await
}

/// Anthropic-native providers: one passthrough attempt to the upstream
/// endpoint (no failover, no breaker, cooldown, quota or usage bookkeeping,
/// and routing runs as a dry run: counting is free and must not trip a
/// provider or move routing state). Bridged providers (OpenAI / Gemini
/// upstreams have no such endpoint), full-URL providers and upstreams that
/// fail the call get a local estimate for the upstream's tokenizer family.
/// The `x-cc-switch-token-count` header says which one answered.
async fn run_count_tokens(
    state: &ProxyState,
    request: axum::extract::Request,
    spec: &RouteSpec,
) -> HandlerResult {
    use super::token_estimate::{estimate_input_tokens, Family, SOURCE_HEADER};
    use axum::response::IntoResponse;

    let (parts, req_body) = request.into_parts();
    let body_bytes = match read_limited_body(req_body, state.max_request_body_bytes()).await {
        Ok(bytes) => bytes,
        Err(e) => return Ok(client_error_response(spec.client, e)),
    };
    let mut body = match parse_json_body(&body_bytes) {
        Ok(body) => body,
        Err(e) => return Ok(client_error_response(spec.client, e)),
    };
    // CCS-1001: counting is frequent and must not move routing state, so the
    // provider is picked with a dry run (no round-robin step, no A/B roll).
    let ctx = RequestContext::new_dry_run(
        state,
        &body,
        &parts.headers,
        spec.app_type.clone(),
        spec.tag,
        spec.app_type_str,
    )
    .await?;
    // The alias reaches upstream as its mapped model, as in `run_pipeline`.
    if let Some(alias) = &ctx.route_overrides.alias_model {
        if body.get("model").is_some_and(Value::is_string) {
            body["model"] = Value::String(alias.clone());
        }
    }
    if let Some(identity) = parts
        .extensions
        .get::<super::inbound_keys::InboundIdentity>()
    {
        if let Some(model) = identity.disallowed_model(effective_models(&ctx)) {
            return Ok(model_not_allowed(spec, model));
        }
    }
    let provider = ctx.provider.clone();
    let adapter = get_adapter(&spec.app_type);
    let bridged = adapter.needs_transform(&provider);
    let full_url = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.is_full_url)
        .unwrap_or(false);

    if !bridged && !full_url {
        let endpoint = route_endpoint(spec, &parts.uri);
        let forwarder = ctx.create_forwarder(state);
        match forwarder
            .forward_single(
                &spec.app_type,
                parts.method.clone(),
                &provider,
                &endpoint,
                &body,
                &parts.headers,
                &parts.extensions,
            )
            .await
        {
            Ok(response) => {
                let status = response.status();
                let headers = response.headers().clone();
                match response.bytes().await {
                    Ok(bytes) => {
                        let bytes = match get_content_encoding(&headers) {
                            Some(encoding) => match decompress_body(&encoding, &bytes) {
                                Ok(Some(plain)) => Bytes::from(plain),
                                _ => bytes,
                            },
                            None => bytes,
                        };
                        if serde_json::from_slice::<Value>(&bytes)
                            .ok()
                            .and_then(|v| v.get("input_tokens").and_then(Value::as_u64))
                            .is_some()
                        {
                            return Ok((
                                StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::OK),
                                [
                                    (axum::http::header::CONTENT_TYPE, "application/json"),
                                    (
                                        axum::http::HeaderName::from_static(SOURCE_HEADER),
                                        "upstream",
                                    ),
                                ],
                                bytes,
                            )
                                .into_response());
                        }
                        log::info!(
                            "[{}] count_tokens: upstream answered without input_tokens; using a local estimate",
                            spec.tag
                        );
                    }
                    Err(e) => log::info!(
                        "[{}] count_tokens: reading the upstream answer failed ({e}); using a local estimate",
                        spec.tag
                    ),
                }
            }
            Err(e) => log::info!(
                "[{}] count_tokens: upstream cannot count ({e}); using a local estimate",
                spec.tag
            ),
        }
    }

    let family = if bridged {
        Family::for_api_format(claude_api_format(&provider))
    } else {
        Family::Anthropic
    };
    // CCS-1312: calibrated from the input this provider reported for the
    // model family, once enough requests were answered.
    let calibrated = super::token_estimate::calibration().calibrated(
        spec.app_type_str,
        &provider.id,
        &ctx.request_model,
        ctx.token_estimate(),
    );
    let (tokens, source) = match calibrated {
        Some((tokens, ratio)) => (tokens, format!("estimated;ratio={ratio:.3}")),
        None => (
            estimate_input_tokens(&body, family),
            "estimated".to_string(),
        ),
    };
    let source = axum::http::HeaderValue::from_str(&source)
        .unwrap_or_else(|_| axum::http::HeaderValue::from_static("estimated"));
    Ok((
        [(axum::http::HeaderName::from_static(SOURCE_HEADER), source)],
        Json(json!({ "input_tokens": tokens })),
    )
        .into_response())
}

// ============================================================================
// Codex API 处理器
// ============================================================================

/// 处理 /v1/chat/completions 请求（OpenAI Chat Completions API - Codex CLI）
pub async fn handle_chat_completions(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    let f = match run_pipeline(&state, request, &CODEX_CHAT_ROUTE, |_| ()).await? {
        Pipeline::Forwarded(f) => *f,
        Pipeline::Done(response) => return Ok(response),
    };
    process_response(
        f.response,
        &f.ctx,
        &state,
        &OPENAI_PARSER_CONFIG,
        f.connection_guard,
    )
    .await
}

/// 处理 /v1/responses 请求（OpenAI Responses API - Codex CLI 透传）
pub async fn handle_responses(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    run_responses(&state, request, &CODEX_RESPONSES_ROUTE).await
}

pub async fn handle_grokbuild_responses(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    run_responses(&state, request, &GROK_RESPONSES_ROUTE).await
}

/// 处理 /v1/responses/compact 请求（OpenAI Responses Compact API - Codex CLI 透传）
pub async fn handle_responses_compact(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    run_responses(&state, request, &CODEX_COMPACT_ROUTE).await
}

pub async fn handle_grokbuild_responses_compact(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    run_responses(&state, request, &GROK_COMPACT_ROUTE).await
}

/// Responses routes: passthrough, or bridged to an Anthropic / Chat upstream.
async fn run_responses(
    state: &ProxyState,
    request: axum::extract::Request,
    spec: &RouteSpec,
) -> HandlerResult {
    let extract_tools: fn(&Value) -> CodexToolContext =
        transform_codex_chat::build_codex_tool_context_from_request;
    let f = match run_pipeline(state, request, spec, extract_tools).await? {
        Pipeline::Forwarded(f) => *f,
        Pipeline::Done(response) => return Ok(response),
    };

    if super::providers::should_convert_codex_responses_to_anthropic(&f.ctx.provider, &f.endpoint) {
        return codex::handle_codex_anthropic_to_responses_transform(
            f.response,
            &f.ctx,
            state,
            f.is_stream,
            f.connection_guard,
            f.extra,
        )
        .await;
    }

    if super::providers::should_convert_codex_responses_to_chat(&f.ctx.provider, &f.endpoint) {
        return codex::handle_codex_chat_to_responses_transform(
            f.response,
            &f.ctx,
            state,
            f.is_stream,
            f.connection_guard,
            f.extra,
        )
        .await;
    }

    process_response(
        f.response,
        &f.ctx,
        state,
        &CODEX_PARSER_CONFIG,
        f.connection_guard,
    )
    .await
}

/// The models a request is served as: the client model, an alias target
/// and a routing-rule override (CCS-917).
fn effective_models(ctx: &RequestContext) -> impl Iterator<Item = &str> {
    std::iter::once(ctx.request_model.as_str())
        .chain(ctx.route_overrides.alias_model.as_deref())
        .chain(ctx.route_overrides.model.as_deref())
}

/// 403 for a model outside the inbound key's allowlist (CCS-711).
fn model_not_allowed(spec: &RouteSpec, model: &str) -> axum::response::Response {
    log::info!(
        "[{}] model {model} is not allowed for the inbound key",
        spec.tag
    );
    spec.client.error_response(
        StatusCode::FORBIDDEN,
        "permission_error",
        &format!("Model {model} is not allowed for this CC Switch key"),
    )
}

/// The upstream endpoint (path + query) of a request on `spec`'s route.
fn route_endpoint(spec: &RouteSpec, uri: &axum::http::Uri) -> String {
    match spec.endpoint {
        EndpointRule::FromUri { strip_prefix } => {
            let raw = uri
                .path_and_query()
                .map(|path_and_query| path_and_query.as_str())
                .unwrap_or(uri.path());
            strip_prefix
                .and_then(|prefix| raw.strip_prefix(prefix))
                .unwrap_or(raw)
                .to_string()
        }
        EndpointRule::Fixed(path) => endpoint_with_query(uri, path),
    }
}

fn endpoint_with_query(uri: &axum::http::Uri, endpoint: &str) -> String {
    match uri.query() {
        Some(query) => format!("{endpoint}?{query}"),
        None => endpoint.to_string(),
    }
}

/// Codex 客户端（尤其 Desktop 登录态）可能对请求体启用 zstd 压缩，使得后续
/// `serde_json::from_slice` 直接解析失败。这里在解析前解压，并剥掉已失真的实体头
/// （content-encoding / content-length / transfer-encoding）——转发层会基于解压后的
/// 明文 JSON 重新生成正确的头。
fn decode_codex_request_body(
    headers: &mut axum::http::HeaderMap,
    body_bytes: Bytes,
) -> Result<Bytes, ProxyError> {
    let Some(encoding) = get_content_encoding(headers) else {
        return Ok(body_bytes);
    };

    if !is_supported_content_encoding(&encoding) {
        return Err(ProxyError::InvalidRequest(format!(
            "Unsupported request content-encoding: {encoding}"
        )));
    }

    log::debug!("[Codex] 解压请求体: content-encoding={encoding}");
    let decompressed = match decompress_body(&encoding, &body_bytes) {
        Ok(Some(decompressed)) => decompressed,
        // is_supported_content_encoding 已确保编码受支持，正常不会返回 None；
        // 防御性兜底：宁可报错，也不能把压缩字节当 JSON 透传下去。
        Ok(None) => {
            return Err(ProxyError::InvalidRequest(format!(
                "Unsupported request content-encoding: {encoding}"
            )));
        }
        Err(e) => {
            log::warn!("[Codex] 请求体解压失败 ({encoding}): {e}");
            return Err(ProxyError::InvalidRequest(format!(
                "Failed to decompress request body ({encoding}): {e}"
            )));
        }
    };

    headers.remove(axum::http::header::CONTENT_ENCODING);
    headers.remove(axum::http::header::CONTENT_LENGTH);
    headers.remove(axum::http::header::TRANSFER_ENCODING);

    Ok(Bytes::from(decompressed))
}

// ============================================================================
// Gemini API 处理器
// ============================================================================

/// 处理 Gemini API 请求（透传，包括查询参数；模型名称在 URI 中）
pub async fn handle_gemini(
    State(state): State<ProxyState>,
    request: axum::extract::Request,
) -> HandlerResult {
    let f = match run_pipeline(&state, request, &GEMINI_ROUTE, |_| ()).await? {
        Pipeline::Forwarded(f) => *f,
        Pipeline::Done(response) => return Ok(response),
    };
    process_response(
        f.response,
        &f.ctx,
        &state,
        &GEMINI_PARSER_CONFIG,
        f.connection_guard,
    )
    .await
}

/// Chat SSE aggregation (#2234 fallback), as the handlers run it.
#[cfg(test)]
pub(super) fn chat_sse_to_response_value(body: &str) -> Result<Value, ProxyError> {
    ChatCodec.collect_sse(body)
}

/// Responses SSE aggregation (Codex OAuth upgrade / #2234 fallback).
#[cfg(test)]
pub(super) fn responses_sse_to_response_value(body: &str) -> Result<Value, ProxyError> {
    ResponsesCodec.collect_sse(body)
}

// ============================================================================
// 失败请求记录
// ============================================================================

fn log_forward_error(
    state: &ProxyState,
    ctx: &RequestContext,
    is_streaming: bool,
    error: &ProxyError,
) {
    let status_code = map_proxy_error_to_status(error);
    let error_message = get_error_message(error);
    let request_id = uuid::Uuid::new_v4().to_string();

    super::otel::record_error(&ctx.provider.id, status_code, &error_message);
    // CCS-1009: labelled with the outbound model, like successes; a request
    // that never reached an upstream admits no new model label.
    let outbound = ctx.outbound_model.as_deref();
    super::metrics::global().observe_request(&super::metrics::RequestObservation {
        app: ctx.app_type_str,
        provider: &ctx.provider.id,
        model: outbound.unwrap_or(&ctx.request_model),
        local_error: outbound.is_none(),
        status_code,
        latency_ms: ctx.latency_ms(),
        ..Default::default()
    });

    // CCS-512: the error row goes through the batched writer.
    let row = super::usage::logger::RequestLog {
        request_id,
        provider_id: ctx.provider.id.clone(),
        app_type: ctx.app_type_str.to_string(),
        model: ctx.request_model.clone(),
        request_model: ctx.request_model.clone(),
        // 错误行未经过计价，留空（回填的 has_usage 闸门也不会碰全 0 行）
        pricing_model: String::new(),
        usage: Default::default(),
        cost: None,
        latency_ms: ctx.latency_ms(),
        first_token_ms: None,
        status_code,
        error_message: Some(error_message),
        session_id: Some(ctx.session_id.clone()),
        provider_type: None,
        is_streaming,
        cost_multiplier: "1.0".to_string(),
        inbound_key_id: ctx.inbound_key_id.clone(),
    };
    drop(state.provider_router.writer().log(row));
}

#[cfg(test)]
mod tests;
