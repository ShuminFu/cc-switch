//! OpenAI Responses API 格式转换模块
//!
//! 实现 Anthropic Messages ↔ OpenAI Responses API 格式转换。
//! Responses API 是 OpenAI 2025 年推出的新一代 API，采用扁平化的 input/output 结构。
//!
//! 与 Chat Completions 的主要差异：
//! - tool_use/tool_result 从 message content 中"提升"为顶层 input item
//! - system prompt 使用 `instructions` 字段而非 system role message
//! - usage 字段命名与 Anthropic 一致 (input_tokens/output_tokens)

use crate::proxy::codec::model::CanonicalRequest;
use crate::proxy::codec::responses;
use crate::proxy::error::ProxyError;
use serde_json::{json, Value};

#[cfg(test)]
use super::reasoning_bridge::anthropic_block_from_openai_reasoning_item;

pub(crate) const TOOL_RESULT_ERROR_MARKER: &str = "[cc-switch:tool-result-error]";

pub(crate) fn sanitize_anthropic_tool_use_input(name: &str, input: Value) -> Value {
    if name != "Read" {
        return input;
    }

    match input {
        Value::Object(mut object) => {
            if matches!(object.get("pages"), Some(Value::String(value)) if value.is_empty()) {
                object.remove("pages");
            }
            Value::Object(object)
        }
        other => other,
    }
}

pub(crate) fn sanitize_anthropic_tool_use_input_json(name: &str, raw: &str) -> String {
    if name != "Read" || raw.is_empty() {
        return raw.to_string();
    }

    let Ok(input) = serde_json::from_str::<Value>(raw) else {
        return raw.to_string();
    };

    serde_json::to_string(&sanitize_anthropic_tool_use_input(name, input))
        .unwrap_or_else(|_| raw.to_string())
}

/// Anthropic 请求 → OpenAI Responses 请求
///
/// `cache_key`: optional prompt_cache_key to inject for improved cache routing
/// `is_codex_oauth`: 当目标后端是 ChatGPT Plus/Pro 反代 (`chatgpt.com/backend-api/codex`) 时为 true。
/// 该后端强制要求 `store: false`，并要求 `include` 包含 `reasoning.encrypted_content`
/// 以便在无服务端状态下保持多轮 reasoning 上下文。
/// `codex_fast_mode`: 仅在 `is_codex_oauth` 为 true 时生效，控制是否注入
/// `service_tier = "priority"`。
#[allow(dead_code)] // conversion API; the proxy path goes through codec::protocol
pub fn anthropic_to_responses(
    body: Value,
    cache_key: Option<&str>,
    is_codex_oauth: bool,
    codex_fast_mode: bool,
) -> Result<Value, ProxyError> {
    let request = CanonicalRequest::from_anthropic(body);
    Ok(responses::encode_request(
        &request,
        cache_key,
        is_codex_oauth,
        codex_fast_mode,
    ))
}

pub(crate) fn map_responses_stop_reason(
    status: Option<&str>,
    has_tool_use: bool,
    incomplete_reason: Option<&str>,
) -> Option<&'static str> {
    status.map(|s| match s {
        "completed" if has_tool_use => "tool_use",
        "incomplete"
            if matches!(
                incomplete_reason,
                Some("max_output_tokens") | Some("max_tokens")
            ) || incomplete_reason.is_none() =>
        {
            "max_tokens"
        }
        "incomplete" => "end_turn",
        _ => "end_turn",
    })
}

fn responses_error_message(body: &Value, fallback: &str) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| body.get("message").and_then(Value::as_str))
        .or_else(|| body.get("error").and_then(Value::as_str))
        .filter(|message| !message.trim().is_empty())
        .unwrap_or(fallback)
        .to_string()
}

pub(crate) fn validate_responses_terminal_status(body: &Value) -> Result<(), ProxyError> {
    let status = body.get("status").and_then(Value::as_str);
    let has_error = body.get("error").is_some_and(|error| !error.is_null());

    match status {
        Some("failed") => Err(ProxyError::TransformError(format!(
            "Responses upstream failed: {}",
            responses_error_message(body, "response generation failed")
        ))),
        Some("cancelled") => Err(ProxyError::TransformError(format!(
            "Responses upstream cancelled the response: {}",
            responses_error_message(body, "response generation was cancelled")
        ))),
        _ if has_error => Err(ProxyError::TransformError(format!(
            "Responses upstream returned an error envelope: {}",
            responses_error_message(body, "unknown upstream error")
        ))),
        _ => Ok(()),
    }
}

/// Build Anthropic-style usage JSON from Responses API usage, including cache tokens.
///
/// Null, missing, empty or partial objects are handled gracefully (the result is
/// always `{"input_tokens": N, "output_tokens": N, ...}`):
/// 1. input/output: Responses `input_tokens`/`output_tokens`, falling back to the
///    OpenAI `prompt_tokens`/`completion_tokens` names;
/// 2. cache read/write: nested `input_tokens_details` → `prompt_tokens_details`
///    values first, then direct Anthropic-style fields (`cache_read_input_tokens`,
///    `cache_creation_input_tokens`, `cache_creation`) override when present.
pub(crate) fn build_anthropic_usage_from_responses(usage: Option<&Value>) -> Value {
    let zero = || json!({ "input_tokens": 0, "output_tokens": 0 });
    let Some(u) = usage.filter(|v| v.is_object()) else {
        return zero();
    };
    if u.as_object().is_some_and(|obj| obj.is_empty()) {
        log::warn!("[Responses] Empty usage object received, using defaults");
        return zero();
    }
    let tokens = |key: &str, fallback: &str| {
        u.get(key)
            .and_then(Value::as_u64)
            .or_else(|| {
                let value = u.get(fallback).and_then(Value::as_u64);
                if value.is_some() {
                    log::debug!(
                        "[Responses] Using OpenAI field name fallback '{fallback}' for {key}"
                    );
                }
                value
            })
            .unwrap_or(0)
    };
    let input = tokens("input_tokens", "prompt_tokens");
    let output = tokens("output_tokens", "completion_tokens");
    // Streaming chunks legitimately arrive with partial usage: debug level only.
    if (input == 0 && output > 0) || (input > 0 && output == 0) {
        log::debug!("[Responses] Partial usage object: {:?}", u);
    }

    let mut result = json!({ "input_tokens": input, "output_tokens": output });
    let nested = |key: &str| {
        ["input_tokens_details", "prompt_tokens_details"]
            .iter()
            .find_map(|details| {
                u.pointer(&format!("/{details}/{key}"))
                    .and_then(Value::as_u64)
            })
    };
    if let Some(cached) = nested("cached_tokens") {
        result["cache_read_input_tokens"] = json!(cached);
    }
    // GPT-5.6+ reports cache writes in the nested OpenAI token-details object;
    // treat them as Anthropic cache creation, distinct from fresh input.
    if let Some(cache_write) = nested("cache_write_tokens") {
        result["cache_creation_input_tokens"] = json!(cache_write);
    }
    // Direct Anthropic-style fields are authoritative (even without input/output).
    for key in [
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "cache_creation",
    ] {
        if let Some(value) = u.get(key) {
            result[key] = value.clone();
        }
    }

    // OpenAI/Responses 的 input 含缓存命中，Anthropic input_tokens 不含 → 减去 cache_read 与
    // cache_creation，使其成为 fresh input（三桶互斥）。本函数仅用于 claude 计量路径
    // （Codex Responses 透传走 from_codex_response_*），一处同时覆盖非流式与流式。
    let bucket = |key: &str| result.get(key).and_then(Value::as_u64).unwrap_or(0);
    let (cached, cache_creation) = (
        bucket("cache_read_input_tokens"),
        bucket("cache_creation_input_tokens"),
    );
    if cached > 0 || cache_creation > 0 {
        result["input_tokens"] = json!(input.saturating_sub(cached).saturating_sub(cache_creation));
    }
    result
}

/// OpenAI Responses 响应 → Anthropic 响应
pub fn responses_to_anthropic(body: Value) -> Result<Value, ProxyError> {
    responses::decode_response(&body).map(|response| response.to_anthropic())
}

#[cfg(test)]
mod tests;
