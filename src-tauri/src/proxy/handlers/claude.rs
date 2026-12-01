//! Claude client ⇄ OpenAI Chat / Responses / Gemini upstream response bridge.

use super::sniff::{aggregate_fallback_error, body_looks_like_sse, upstream_body_parse_error};
use crate::proxy::codec::protocol::{
    bridge_response, bridge_stream, byte_stream, AnthropicCodec, ChatCodec, GeminiCodec,
    ProtocolCodec, ResponsesCodec, TargetCaps,
};
use crate::proxy::kinds::{ApiFormat, ProviderKind};
use crate::proxy::{
    forwarder::ActiveConnectionGuard,
    handler_config::CLAUDE_PARSER_CONFIG,
    handler_context::RequestContext,
    ingress::ClientProtocol,
    providers::{transform_gemini::AnthropicToolSchemaHints, transform_responses},
    response_processor::{
        create_logged_passthrough_stream, read_decoded_body, strip_entity_headers_for_rebuilt_body,
        strip_hop_by_hop_response_headers, transformed_sse_headers,
    },
    server::ProxyState,
    usage::{
        collector::stream_usage_collector,
        parser::TokenUsage,
        recorder::{self, spawn_response_record},
    },
    ProxyError,
};
use axum::response::IntoResponse;
use serde_json::{json, Value};

/// Claude 格式转换处理（独有逻辑）
///
/// 支持 OpenAI Chat Completions 和 Responses API 两种格式的转换
pub(super) async fn handle_claude_transform(
    response: crate::proxy::hyper_client::ProxyResponse,
    ctx: &RequestContext,
    state: &ProxyState,
    tool_schema_hints: Option<AnthropicToolSchemaHints>,
    is_stream: bool,
    api_format: ApiFormat,
    connection_guard: Option<ActiveConnectionGuard>,
) -> Result<axum::response::Response, ProxyError> {
    let status = response.status();
    let is_codex_oauth = ProviderKind::is_codex_oauth(&ctx.provider);
    // Codex OAuth 会把 openai_responses 响应强制升级为 SSE，即使客户端发的是 stream:false。
    // should_use_claude_transform_streaming 默认会把这个组合路由到流式转换器——虽然能避免
    // JSON parse 报 422，但会让非流客户端收到 text/event-stream，违反 Anthropic 非流语义。
    // 这里为这个特定组合打开 override：把上游 SSE 聚合成 Anthropic JSON 回给客户端，其它
    // 场景（任意上游 is_sse、非 Codex OAuth 等）仍沿用原有流式兜底。
    let aggregate_codex_oauth_responses_sse =
        !is_stream && is_codex_oauth && api_format == ApiFormat::OpenaiResponses;
    let use_streaming = if aggregate_codex_oauth_responses_sse {
        false
    } else {
        should_use_claude_transform_streaming(
            is_stream,
            response.is_sse(),
            api_format,
            is_codex_oauth,
        )
    };

    if use_streaming {
        let upstream_headers = response.headers().clone();
        // 根据 api_format 选择流式转换器
        let stream = response.bytes_stream();
        let caps = TargetCaps {
            gemini_shadow_stream: Some(state.gemini_shadow.clone()),
            provider_id: Some(&ctx.provider.id),
            session_id: Some(&ctx.session_id),
            tool_schema_hints: tool_schema_hints.as_ref(),
            ..Default::default()
        };
        let sse_stream = bridge_stream(
            claude_upstream_codec(api_format),
            &AnthropicCodec,
            byte_stream(stream),
            &caps,
        )?;

        // Usage collector: accounting runs even with usage logging off (CCS-902).
        let usage_collector =
            stream_usage_collector(ctx, state, status.as_u16(), &CLAUDE_PARSER_CONFIG);

        // 获取流式超时配置
        let timeout_config = ctx.streaming_timeout_config();

        let logged_stream = create_logged_passthrough_stream(
            sse_stream,
            "Claude/OpenRouter",
            usage_collector,
            timeout_config,
            connection_guard,
        );

        // CCS-507: keep upstream status and request-id / rate-limit headers.
        let headers = transformed_sse_headers(&upstream_headers, ClientProtocol::Anthropic);
        let body = axum::body::Body::from_stream(logged_stream);
        return Ok((status, headers, body).into_response());
    }

    // 非流式响应转换 (OpenAI/Responses → Anthropic)
    // CCS-503: total non-streaming timeout from the request's TimeoutPolicy,
    // independent of failover.
    let body_timeout = ctx.timeouts.total_non_stream;
    let (mut response_headers, _status, body_bytes) =
        read_decoded_body(response, ctx.tag, body_timeout).await?;

    let body_str = String::from_utf8_lossy(&body_bytes);

    let upstream_response: Value = if aggregate_codex_oauth_responses_sse {
        ResponsesCodec.collect_sse(&body_str)?
    } else {
        match serde_json::from_slice(&body_bytes) {
            Ok(value) => value,
            // 兜底嗅探（#2234）：部分网关对 stream:false 强制返回 SSE 体，却把
            // Content-Type 标成 application/json 等，is_sse() 的 header 检查失效。
            // 此时按 SSE 聚合成单个 JSON 再走既有非流转换器，客户端仍收到
            // Anthropic JSON，非流语义不变。gemini_native 暂无聚合器，落诊断错误。
            Err(_) if body_looks_like_sse(&body_str) && api_format != ApiFormat::GeminiNative => {
                log::warn!(
                    "[Claude] 上游对非流请求返回未标记的 SSE 体（api_format={api_format}），按 SSE 聚合兜底"
                );
                let aggregated = claude_upstream_codec(api_format).collect_sse(&body_str);
                // 聚合也失败时：保留全量 body 服务端日志，并给客户端错误附带同款
                // 现场诊断（content-type/body 摘要），否则命中嗅探臂的用户只拿到
                // 裸聚合错误、丢失非嗅探臂已有的诊断增强（C7）
                aggregated.map_err(|e| {
                    log::error!(
                        "[Claude] SSE 聚合兜底失败: {e}, body: {}",
                        crate::proxy::redact::truncate_body(&body_str)
                    );
                    aggregate_fallback_error(e, &response_headers, &body_str)
                })?
            }
            Err(e) => {
                log::error!(
                    "[Claude] 解析上游响应失败: {e}, body: {}",
                    crate::proxy::redact::truncate_body(&body_str)
                );
                return Err(upstream_body_parse_error(
                    "Failed to parse upstream response",
                    &e,
                    &response_headers,
                    &body_str,
                ));
            }
        }
    };

    // Preserve raw Responses usage so a post-upstream conversion failure still
    // records the tokens already consumed by the successful upstream request.
    let raw_usage_response = (api_format == ApiFormat::OpenaiResponses).then(|| {
        json!({
            "id": upstream_response.get("id").cloned().unwrap_or(Value::Null),
            "model": upstream_response.get("model").cloned().unwrap_or(Value::Null),
            "usage": transform_responses::build_anthropic_usage_from_responses(
                upstream_response.get("usage")
            )
        })
    });

    // 根据 api_format 选择非流式转换器
    let caps = TargetCaps {
        gemini_shadow: Some(state.gemini_shadow.as_ref()),
        provider_id: Some(&ctx.provider.id),
        session_id: Some(&ctx.session_id),
        tool_schema_hints: tool_schema_hints.as_ref(),
        ..Default::default()
    };
    let transform_result = bridge_response(
        claude_upstream_codec(api_format),
        &AnthropicCodec,
        upstream_response,
        &caps,
    );
    let anthropic_response = match transform_result {
        Ok(response) => response,
        Err(error) => {
            log::error!("[Claude] 转换响应失败: {error}");
            if let Some(response) = raw_usage_response.as_ref() {
                // The upstream request already succeeded and consumed tokens. Persist
                // usage before returning the terminal transform error to the client.
                recorder::record(
                    state,
                    recorder::response_record(
                        ctx,
                        Some(response),
                        TokenUsage::from_claude_response,
                        status.as_u16(),
                    ),
                )
                .await;
            }
            return Err(error);
        }
    };

    // 记录使用量（缺 usage 时记为 usage_missing 行，与透传路径同一策略，CCS-505）
    spawn_response_record(
        state,
        ctx,
        Some(&anthropic_response),
        TokenUsage::from_claude_response,
        status.as_u16(),
    );

    // 构建响应
    let mut builder = axum::response::Response::builder().status(status);
    strip_entity_headers_for_rebuilt_body(&mut response_headers);
    strip_hop_by_hop_response_headers(&mut response_headers);
    // Builder::header 是 append 语义；不先 remove 会和上游 Content-Type 双发。
    response_headers.remove(axum::http::header::CONTENT_TYPE);

    for (key, value) in response_headers.iter() {
        builder = builder.header(key, value);
    }

    builder = builder.header(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/json"),
    );

    let response_body = serde_json::to_vec(&anthropic_response).map_err(|e| {
        log::error!("[Claude] 序列化响应失败: {e}");
        ProxyError::TransformError(format!("Failed to serialize response: {e}"))
    })?;

    let body = axum::body::Body::from(response_body);
    builder.body(body).map_err(|e| {
        log::error!("[Claude] 构建响应失败: {e}");
        ProxyError::Internal(format!("Failed to build response: {e}"))
    })
}

/// Upstream codec of the Claude transform path for a provider `api_format`.
pub(super) fn claude_upstream_codec(api_format: ApiFormat) -> &'static dyn ProtocolCodec {
    match api_format {
        ApiFormat::OpenaiResponses => &ResponsesCodec,
        ApiFormat::GeminiNative => &GeminiCodec,
        ApiFormat::OpenaiChat | ApiFormat::Anthropic => &ChatCodec,
    }
}

pub(super) fn should_use_claude_transform_streaming(
    requested_streaming: bool,
    upstream_is_sse: bool,
    api_format: impl Into<ApiFormat>,
    is_codex_oauth: bool,
) -> bool {
    requested_streaming
        || upstream_is_sse
        || (is_codex_oauth && api_format.into() == ApiFormat::OpenaiResponses)
}
