//! OpenAI Responses codec: the single implementation of Responses usage,
//! `status`/`incomplete_details`, and response mapping.

use super::{anthropic, Part, Response, StopReason, ToolInput, Usage};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::{canonical_json_string, canonicalize_tool_arguments};
use crate::proxy::providers::reasoning_bridge::anthropic_block_from_openai_reasoning_item;
use crate::proxy::providers::transform_codex_anthropic::responses_reasoning_item_from_anthropic_block;
use crate::proxy::providers::transform_codex_chat::{
    response_tool_call_item_from_chat_name, response_tool_call_item_id_from_chat_name,
    CodexToolContext,
};
use crate::proxy::providers::transform_responses::{
    merge_web_search_result_metadata, output_text_with_url_citations,
    sanitize_anthropic_tool_use_input, web_search_action_input, web_search_max_uses_exceeded_error,
    web_search_results_from_action, web_search_results_from_output_item,
    web_search_tool_result_error,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// Usage
// ---------------------------------------------------------------------------

/// Responses `usage` → IR.
///
/// `input_tokens` includes cache reads and writes; both are subtracted to get
/// fresh input. Field resolution: `input_tokens` → `prompt_tokens`;
/// `output_tokens` → `completion_tokens`; cache read: direct
/// `cache_read_input_tokens` → `input_tokens_details.cached_tokens` →
/// `prompt_tokens_details.cached_tokens`; cache write: direct
/// `cache_creation_input_tokens` → nested `cache_write_tokens` (GPT-5.6+).
/// A reported zero bucket stays `Some(0)`.
pub(crate) fn decode_usage(usage: Option<&Value>) -> Usage {
    let Some(u) = usage.filter(|v| v.is_object()) else {
        return Usage::default();
    };
    if u.as_object().is_some_and(|obj| obj.is_empty()) {
        log::warn!("[Responses] Empty usage object received, using defaults");
        return Usage::default();
    }
    let num = |pointer: &str| u.pointer(pointer).and_then(Value::as_u64);
    let input = num("/input_tokens").or_else(|| num("/prompt_tokens"));
    let output = num("/output_tokens").or_else(|| num("/completion_tokens"));
    let (input, output) = (input.unwrap_or(0), output.unwrap_or(0));
    if (input == 0 && output > 0) || (input > 0 && output == 0) {
        // Streaming chunks legitimately carry partial usage.
        log::debug!("[Responses] Partial usage object: {u:?}");
    }
    let cache_read = num("/cache_read_input_tokens")
        .or_else(|| num("/input_tokens_details/cached_tokens"))
        .or_else(|| num("/prompt_tokens_details/cached_tokens"));
    let cache_write = num("/cache_creation_input_tokens")
        .or_else(|| num("/input_tokens_details/cache_write_tokens"))
        .or_else(|| num("/prompt_tokens_details/cache_write_tokens"));
    Usage {
        input: input
            .saturating_sub(cache_read.unwrap_or(0))
            .saturating_sub(cache_write.unwrap_or(0)),
        output,
        cache_read,
        cache_write,
        cache_write_breakdown: u.get("cache_creation").filter(|v| !v.is_null()).cloned(),
        reasoning: num("/output_tokens_details/reasoning_tokens"),
        total: num("/total_tokens"),
        server_tool_use: None,
    }
}

/// IR → Responses `usage`.
///
/// `input_tokens = fresh + cache_read + cache_write`, with the cache buckets as
/// subsets in `input_tokens_details` (always present, #6423). The top-level
/// `cache_creation_input_tokens` alias is kept for one compatibility window;
/// new readers use the nested field.
pub(crate) fn encode_usage(usage: &Usage) -> Value {
    let input = usage.inclusive_input();
    let cache_read = usage.cache_read.unwrap_or(0);
    let cache_write = usage.cache_write.unwrap_or(0);
    let mut result = json!({
        "input_tokens": input,
        "output_tokens": usage.output,
        "total_tokens": usage.total.unwrap_or_else(|| input.saturating_add(usage.output)),
        "output_tokens_details": { "reasoning_tokens": usage.reasoning.unwrap_or(0) }
    });
    // `input_tokens_details` is always present: strict Responses clients (Grok
    // Build) reject usage without it (#6423).
    result["input_tokens_details"] = if cache_read > 0 || cache_write > 0 {
        json!({
            "cached_tokens": cache_read,
            "cache_write_tokens": cache_write
        })
    } else {
        json!({ "cached_tokens": 0 })
    };
    if cache_write > 0 {
        result["cache_creation_input_tokens"] = json!(cache_write);
    }
    result
}

// ---------------------------------------------------------------------------
// Stop reason
// ---------------------------------------------------------------------------

/// Responses `status` + `incomplete_details.reason` → IR stop reason.
pub(crate) fn decode_status(
    status: Option<&str>,
    has_tool_use: bool,
    incomplete_reason: Option<&str>,
) -> Option<StopReason> {
    status.map(|status| match (status, incomplete_reason) {
        ("completed", _) if has_tool_use => StopReason::ToolUse,
        ("incomplete", None | Some("max_output_tokens" | "max_tokens")) => StopReason::MaxTokens,
        // PROV-24: content filtering is a refusal, not a normal end of turn.
        ("incomplete", Some("content_filter")) => StopReason::Refusal,
        _ => StopReason::EndTurn,
    })
}

/// IR stop reason → Responses `(status, incomplete_details.reason)`.
pub(crate) fn encode_stop(stop: Option<&StopReason>) -> (&'static str, Option<&'static str>) {
    match stop {
        Some(StopReason::MaxTokens | StopReason::ContextWindowExceeded) => {
            ("incomplete", Some("max_output_tokens"))
        }
        // A safety refusal is incomplete so Codex does not treat it as a normal
        // empty reply.
        Some(StopReason::Refusal) => ("incomplete", Some("content_filter")),
        Some(StopReason::PauseTurn) => {
            // Unreachable for Codex requests (no Anthropic server tools declared).
            log::warn!("[Responses] Unexpected stop_reason=pause_turn, treating it as completed");
            ("completed", None)
        }
        _ => ("completed", None),
    }
}

/// Responses response id from an upstream id (`resp_` prefixed; a missing or
/// empty id becomes `resp_ccswitch`).
pub(crate) fn response_id(id: Option<&str>) -> String {
    match id.filter(|id| !id.is_empty()) {
        None => "resp_ccswitch".to_string(),
        Some(id) if id.starts_with("resp_") => id.to_string(),
        Some(id) => format!("resp_{id}"),
    }
}

// ---------------------------------------------------------------------------
// Response decode
// ---------------------------------------------------------------------------

fn error_message(body: &Value, fallback: &str) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| body.get("message").and_then(Value::as_str))
        .or_else(|| body.get("error").and_then(Value::as_str))
        .filter(|message| !message.trim().is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// A Responses failure can arrive inside an HTTP 2xx object; reject it before
/// looking at `output`, otherwise `{status:"failed", output:[]}` would become a
/// successful empty reply.
fn validate_terminal_status(body: &Value) -> Result<(), ProxyError> {
    let has_error = body.get("error").is_some_and(|error| !error.is_null());
    match body.get("status").and_then(Value::as_str) {
        Some("failed") => Err(ProxyError::TransformError(format!(
            "Responses upstream failed: {}",
            error_message(body, "response generation failed")
        ))),
        Some("cancelled") => Err(ProxyError::TransformError(format!(
            "Responses upstream cancelled the response: {}",
            error_message(body, "response generation was cancelled")
        ))),
        _ if has_error => Err(ProxyError::TransformError(format!(
            "Responses upstream returned an error envelope: {}",
            error_message(body, "unknown upstream error")
        ))),
        _ => Ok(()),
    }
}

/// Parse a `function_call.arguments` string. An incomplete response may carry
/// cut-off arguments, which become `{}`; a completed one must be a JSON object.
fn decode_function_call_arguments(
    name: &str,
    arguments: &str,
    completed: bool,
) -> Result<Value, ProxyError> {
    if arguments.trim().is_empty() {
        return Ok(json!({}));
    }
    let input = match serde_json::from_str::<Value>(arguments) {
        Ok(value) => value,
        Err(error) if !completed => {
            log::warn!(
                "[Responses] Replacing incomplete function_call '{name}' arguments with an empty object: {error}"
            );
            return Ok(json!({}));
        }
        Err(error) => {
            return Err(ProxyError::TransformError(format!(
                "Invalid function_call arguments for '{name}': {error}"
            )))
        }
    };
    if input.is_object() {
        return Ok(input);
    }
    if !completed {
        log::warn!(
            "[Responses] Replacing incomplete function_call '{name}' non-object arguments with an empty object"
        );
        return Ok(json!({}));
    }
    Err(ProxyError::TransformError(format!(
        "Function call arguments for '{name}' must be a JSON object"
    )))
}

/// Hosted WebSearch options for [`decode_response_with`]: request-derived
/// policy (the client's hosted tool name and `max_uses`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WebSearchOptions<'a> {
    /// The client's hosted WebSearch tool name (default `web_search`).
    pub name: Option<&'a str>,
    /// The client's `max_uses`; calls past it become `max_uses_exceeded` and
    /// any output after the first excess call is dropped.
    pub max_uses: Option<u64>,
}

/// Non-streaming Responses response → IR. Reasoning items keep their full
/// opaque state through the reasoning bridge envelope.
#[cfg(test)]
pub(crate) fn decode_response(body: &Value) -> Result<Response, ProxyError> {
    decode_response_with(body, WebSearchOptions::default())
}

/// [`decode_response`] with hosted WebSearch options.
///
/// `web_search_call` items become Anthropic `server_tool_use` +
/// `web_search_tool_result` blocks ([`Part::Other`]: only an Anthropic client
/// can represent hosted search), `output_text` URL annotations are rendered
/// inline, and the call count is reported as `server_tool_use` usage (#5681).
pub(crate) fn decode_response_with(
    body: &Value,
    web_search: WebSearchOptions<'_>,
) -> Result<Response, ProxyError> {
    validate_terminal_status(body)?;
    let output = body
        .get("output")
        .and_then(Value::as_array)
        .ok_or_else(|| ProxyError::TransformError("No output in response".to_string()))?;
    let completed = body.get("status").and_then(Value::as_str) == Some("completed");
    let mut hosted = HostedWebSearch::plan(output, web_search);

    let mut content = Vec::new();
    let mut web_search_count = 0_u64;
    for (output_index, item) in output.iter().enumerate() {
        if hosted.is_past_limit(output_index) {
            continue;
        }
        match item.get("type").and_then(Value::as_str).unwrap_or("") {
            "message" => {
                for block in item
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    match block.get("type").and_then(Value::as_str) {
                        Some("output_text") => {
                            content.extend(output_text_with_url_citations(block).map(Part::Text))
                        }
                        Some("refusal") => content.extend(
                            block
                                .get("refusal")
                                .and_then(Value::as_str)
                                .filter(|text| !text.is_empty())
                                .map(|text| Part::Refusal(text.to_string())),
                        ),
                        _ => {}
                    }
                }
            }
            "function_call" => {
                let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                let arguments = item
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                content.push(Part::ToolUse {
                    id: item
                        .get("call_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    name: name.to_string(),
                    input: ToolInput::Json(decode_function_call_arguments(
                        name, arguments, completed,
                    )?),
                });
            }
            "web_search_call" => {
                if let Some((tool_use, tool_result, counted)) =
                    hosted.blocks_for(output_index, item)
                {
                    if counted {
                        web_search_count += 1;
                    }
                    content.push(Part::Other(tool_use));
                    content.push(Part::Other(tool_result));
                }
            }
            "reasoning" => {
                if let Some(block) = anthropic_block_from_openai_reasoning_item(item) {
                    content.push(anthropic::decode_block(&block));
                }
            }
            _ => {}
        }
    }

    let mut usage = decode_usage(body.get("usage"));
    if web_search_count > 0 {
        usage.server_tool_use = Some(json!({ "web_search_requests": web_search_count }));
    }
    let mut response = Response {
        id: body
            .get("id")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        model: body
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        created: body.get("created_at").and_then(Value::as_u64),
        stop: None,
        usage,
        content,
    };
    response.stop = decode_status(
        body.get("status").and_then(Value::as_str),
        response.has_tool_use(),
        body.pointer("/incomplete_details/reason")
            .and_then(Value::as_str),
    );
    Ok(response)
}

/// Per-response hosted WebSearch plan: which `web_search_call` items are kept,
/// which hit `max_uses`, and which search results each call reports.
struct HostedWebSearch<'a> {
    name: &'a str,
    max_uses: Option<usize>,
    ordinal_by_index: HashMap<usize, usize>,
    limit_exceeded_index: Option<usize>,
    results_by_index: HashMap<usize, Vec<Value>>,
}

impl<'a> HostedWebSearch<'a> {
    fn plan(output: &[Value], options: WebSearchOptions<'a>) -> Self {
        let name = options
            .name
            .filter(|name| !name.is_empty())
            .unwrap_or("web_search");
        let all_indices: Vec<usize> = output
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                (item.get("type").and_then(Value::as_str) == Some("web_search_call"))
                    .then_some(index)
            })
            .collect();
        let max_uses = options
            .max_uses
            .map(|limit| usize::try_from(limit).unwrap_or(usize::MAX));
        let retained = max_uses
            .map(|limit| limit.saturating_add(1))
            .unwrap_or(usize::MAX);
        let indices: Vec<usize> = all_indices.iter().copied().take(retained).collect();
        let ordinal_by_index: HashMap<usize, usize> = indices
            .iter()
            .enumerate()
            .map(|(ordinal, index)| (*index, ordinal))
            .collect();
        let limit_exceeded_index = max_uses.and_then(|limit| all_indices.get(limit).copied());
        let mut plan = Self {
            name,
            max_uses,
            ordinal_by_index,
            limit_exceeded_index,
            results_by_index: HashMap::new(),
        };

        let last_index = indices
            .iter()
            .rev()
            .copied()
            .find(|index| plan.result_error(*index, &output[*index]).is_none());
        for &index in &indices {
            let results = if plan.result_error(index, &output[index]).is_some() {
                Vec::new()
            } else {
                web_search_results_from_action(&output[index])
            };
            plan.results_by_index.insert(index, results);
        }

        let mut terminal_results = Vec::new();
        let mut seen_urls = HashSet::new();
        for (index, item) in output.iter().enumerate() {
            if plan.is_past_limit(index) {
                continue;
            }
            for result in web_search_results_from_output_item(item) {
                let Some(url) = result.get("url").and_then(Value::as_str) else {
                    continue;
                };
                if seen_urls.insert(url.to_string()) {
                    terminal_results.push(result);
                }
            }
        }
        // action.sources often contains only URLs, while final-message
        // annotations carry the titles: enrich per-call results first, then
        // remove citations a call already reports.
        let ok_indices: HashSet<usize> = indices
            .iter()
            .copied()
            .filter(|index| plan.result_error(*index, &output[*index]).is_none())
            .collect();
        for (index, results) in &mut plan.results_by_index {
            if ok_indices.contains(index) {
                merge_web_search_result_metadata(results, &terminal_results);
            }
        }
        let attributed: HashSet<String> = plan
            .results_by_index
            .iter()
            .filter(|(index, _)| ok_indices.contains(index))
            .flat_map(|(_, results)| results)
            .filter_map(|result| result.get("url").and_then(Value::as_str))
            .map(ToString::to_string)
            .collect();
        // Gateways may ignore the action.sources include. Annotations do not
        // say which call produced them, so attach only the unassigned citations
        // to the last successful call (deterministic best effort).
        if let Some(last_index) = last_index {
            let results = plan.results_by_index.entry(last_index).or_default();
            let mut seen_last: HashSet<String> = results
                .iter()
                .filter_map(|result| result.get("url").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect();
            for result in terminal_results {
                let Some(url) = result.get("url").and_then(Value::as_str) else {
                    continue;
                };
                if !attributed.contains(url) && seen_last.insert(url.to_string()) {
                    results.push(result);
                }
            }
        }
        plan
    }

    /// Output after the first call past `max_uses` is dropped.
    fn is_past_limit(&self, index: usize) -> bool {
        self.limit_exceeded_index
            .is_some_and(|limit_index| index > limit_index)
    }

    fn is_limit_error(&self, index: usize) -> bool {
        self.max_uses.is_some_and(|limit| {
            self.ordinal_by_index
                .get(&index)
                .is_some_and(|ordinal| *ordinal >= limit)
        })
    }

    fn result_error(&self, index: usize, item: &Value) -> Option<Value> {
        if self.is_limit_error(index) {
            Some(web_search_max_uses_exceeded_error())
        } else {
            web_search_tool_result_error(item)
        }
    }

    /// `(server_tool_use, web_search_tool_result, counts_as_a_request)` for a
    /// retained call; `None` for calls dropped past the limit.
    fn blocks_for(&mut self, index: usize, item: &Value) -> Option<(Value, Value, bool)> {
        self.ordinal_by_index.get(&index)?;
        let limit_exceeded = self.is_limit_error(index);
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("ws_{index}"));
        let tool_use = json!({
            "type": "server_tool_use",
            "id": id,
            "name": self.name,
            "input": web_search_action_input(item),
            "caller": {"type": "direct"}
        });
        let results = self.results_by_index.remove(&index).unwrap_or_default();
        let result_content = if limit_exceeded {
            web_search_max_uses_exceeded_error()
        } else {
            web_search_tool_result_error(item).unwrap_or(Value::Array(results))
        };
        let tool_result = json!({
            "type": "web_search_tool_result",
            "tool_use_id": id,
            "content": result_content,
            "caller": {"type": "direct"}
        });
        Some((tool_use, tool_result, !limit_exceeded))
    }
}

// ---------------------------------------------------------------------------
// Response encode
// ---------------------------------------------------------------------------

/// Output-item layout for [`encode_response`]; a bridge policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layout {
    /// Items follow content order: consecutive text parts form one message item
    /// (`{id}_msg_{n}`), each thinking part becomes a reasoning item
    /// (`rs_{id}_{n}`) carrying the Anthropic block in `encrypted_content`.
    Interleaved,
    /// Chat-compatible layout: one summary-only reasoning item (`rs_{id}`), one
    /// message item (`{id}_msg`), then the tool calls, each carrying the
    /// reasoning text as `reasoning_content` for replay through Chat gateways.
    ChatCompat,
}

fn tool_call_arguments(name: &str, input: &ToolInput) -> String {
    match input {
        ToolInput::Json(value) => {
            canonical_json_string(&sanitize_anthropic_tool_use_input(name, value.clone()))
        }
        ToolInput::Raw(raw) => canonicalize_tool_arguments(raw.as_ref()),
    }
}

fn tool_call_item(
    id: &str,
    name: &str,
    input: &ToolInput,
    reasoning: Option<&str>,
    tool_context: &CodexToolContext,
) -> Value {
    let item_id = response_tool_call_item_id_from_chat_name(id, name, tool_context);
    response_tool_call_item_from_chat_name(
        &item_id,
        "completed",
        id,
        name,
        &tool_call_arguments(name, input),
        reasoning,
        tool_context,
    )
}

fn output_text(text: &str) -> Value {
    json!({"type": "output_text", "text": text, "annotations": []})
}

fn message_item(id: String, content: Vec<Value>) -> Value {
    json!({
        "id": id,
        "type": "message",
        "status": "completed",
        "role": "assistant",
        "content": content
    })
}

fn encode_interleaved(
    response: &Response,
    response_id: &str,
    tool_context: &CodexToolContext,
) -> Vec<Value> {
    let mut output: Vec<Value> = Vec::new();
    let mut text_parts: Vec<Value> = Vec::new();
    let flush = |output: &mut Vec<Value>, text_parts: &mut Vec<Value>| {
        if !text_parts.is_empty() {
            let id = format!("{response_id}_msg_{}", output.len());
            output.push(message_item(id, std::mem::take(text_parts)));
        }
    };
    for part in &response.content {
        match part {
            Part::Text(text) => text_parts.push(output_text(text)),
            Part::Refusal(text) => text_parts.push(json!({"type": "refusal", "refusal": text})),
            Part::ToolUse { id, name, input } => {
                flush(&mut output, &mut text_parts);
                output.push(tool_call_item(id, name, input, None, tool_context));
            }
            Part::Thinking { .. } | Part::RedactedThinking { .. } => {
                flush(&mut output, &mut text_parts);
                let item_id = format!("rs_{response_id}_{}", output.len());
                if let Some(item) = anthropic::encode_part(part, false).ok().and_then(|block| {
                    responses_reasoning_item_from_anthropic_block(&item_id, &block)
                }) {
                    output.push(item);
                }
            }
            Part::Other(_) => {
                log::debug!("[Responses] Dropping a content block Responses cannot represent");
            }
        }
    }
    flush(&mut output, &mut text_parts);
    output
}

fn encode_chat_compat(
    response: &Response,
    response_id: &str,
    tool_context: &CodexToolContext,
) -> Vec<Value> {
    let reasoning = response.content.iter().find_map(|part| match part {
        Part::Thinking { text, .. } if !text.is_empty() => Some(text.as_str()),
        _ => None,
    });
    let mut output = Vec::new();
    if let Some(reasoning) = reasoning {
        output.push(json!({
            "id": format!("rs_{response_id}"),
            "type": "reasoning",
            "summary": [{ "type": "summary_text", "text": reasoning }]
        }));
    }
    let message_content: Vec<Value> = response
        .content
        .iter()
        .filter_map(|part| match part {
            Part::Text(text) if !text.is_empty() => Some(output_text(text)),
            Part::Refusal(text) if !text.is_empty() => {
                Some(json!({"type": "refusal", "refusal": text}))
            }
            _ => None,
        })
        .collect();
    if !message_content.is_empty() {
        output.push(message_item(format!("{response_id}_msg"), message_content));
    }
    let tool_calls = response
        .content
        .iter()
        .filter(|part| matches!(part, Part::ToolUse { .. }))
        .count();
    for (index, part) in response.content.iter().enumerate() {
        if let Part::ToolUse { id, name, input } = part {
            // Defensive: some gateways emit tool calls without a function name
            // (whitespace-only names match no published tool either). Log only
            // structure, never argument content (#4341).
            if name.trim().is_empty() {
                let args_bytes = match input {
                    ToolInput::Raw(Some(Value::String(raw))) => raw.len(),
                    ToolInput::Raw(Some(value)) | ToolInput::Json(value) => value.to_string().len(),
                    ToolInput::Raw(None) => 0,
                };
                log::warn!(
                    "[Codex] dropped tool call: index={index} call_id_empty={} \
                     args_bytes={args_bytes} tools_total={tool_calls}",
                    id.is_empty()
                );
                continue;
            }
            output.push(tool_call_item(id, name, input, reasoning, tool_context));
        }
    }
    output
}

/// A turn that should complete but whose tool calls all lack a function name
/// would reach Codex as `completed` with nothing to do, silently ending its
/// agent loop; report it instead (#4341). Truncated turns keep their own
/// `incomplete` status.
pub(crate) fn validate_chat_compat_tool_calls(response: &Response) -> Result<(), ProxyError> {
    let (status, _) = encode_stop(response.stop.as_ref());
    let (mut dropped, mut kept) = (0usize, 0usize);
    for part in &response.content {
        if let Part::ToolUse { name, .. } = part {
            if name.trim().is_empty() {
                dropped += 1;
            } else {
                kept += 1;
            }
        }
    }
    if status == "completed" && dropped > 0 && kept == 0 {
        return Err(ProxyError::TransformError(format!(
            "Upstream returned {dropped} tool call(s) without a function name, \
             leaving no usable tool call in this turn"
        )));
    }
    Ok(())
}

/// IR → non-streaming Responses response. `tool_context` restores Codex tool
/// names/kinds (custom tools, namespaces, tool_search) from the original request.
pub(crate) fn encode_response(
    response: &Response,
    tool_context: &CodexToolContext,
    layout: Layout,
) -> Value {
    let id = response_id(response.id.as_deref());
    let output = match layout {
        Layout::Interleaved => encode_interleaved(response, &id, tool_context),
        Layout::ChatCompat => encode_chat_compat(response, &id, tool_context),
    };
    let (status, incomplete_reason) = encode_stop(response.stop.as_ref());
    let mut result = json!({
        "id": id,
        "object": "response",
        "created_at": response.created.unwrap_or(0),
        "status": status,
        "model": response.model,
        "output": output,
        "usage": encode_usage(&response.usage)
    });
    if let Some(reason) = incomplete_reason {
        result["incomplete_details"] = json!({ "reason": reason });
    }
    result
}
