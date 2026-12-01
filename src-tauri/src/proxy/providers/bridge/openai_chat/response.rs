//! OpenAI Chat Completions response decode (Anthropic and Codex readings).

use super::*;

/// How a Chat Completions response is read.
///
/// The two bridges that consume Chat responses have always applied slightly
/// different source-side rules; both are kept so each client's wire format
/// stays byte-identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatResponseReading {
    /// Anthropic-client bridge: only `reasoning_content` is reasoning,
    /// refusals become text, every tool call is kept.
    Anthropic,
    /// Codex bridge: any reasoning field (or a leading `<think>` block) is
    /// reasoning and is attached to every tool call, refusals stay refusals,
    /// nameless tool calls are dropped, missing call ids are synthesized
    /// (`call_{n}`) and arguments are kept as sent.
    Codex,
}

impl ChatResponseReading {
    pub(super) fn log_context(self) -> &'static str {
        match self {
            ChatResponseReading::Anthropic => "Claude/OpenAI",
            ChatResponseReading::Codex => "Codex/Chat",
        }
    }
}

/// Decode an OpenAI Chat Completions (non-streaming) response body.
pub(crate) fn decode_response(
    body: &Value,
    reading: ChatResponseReading,
) -> Result<Response, ProxyError> {
    let codex = reading == ChatResponseReading::Codex;
    let error = |anthropic: &str, codex_message: &str| {
        ProxyError::TransformError(if codex { codex_message } else { anthropic }.to_string())
    };
    let choice = body
        .get("choices")
        .and_then(|c| c.as_array())
        .ok_or_else(|| error("No choices in response", "No choices in chat response"))?
        .first()
        .ok_or_else(|| error("Empty choices array", "Empty choices in chat response"))?;
    let message = choice
        .get("message")
        .ok_or_else(|| error("No message in choice", "No message in chat choice"))?;

    let mut content = Vec::new();
    let push = |content: &mut Vec<ContentBlock>, text: Option<&str>, refusal: bool| {
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            let text = text.to_string();
            content.push(if refusal && codex {
                ContentBlock::Refusal { text }
            } else {
                ContentBlock::Text { text }
            });
        }
    };

    let reasoning = if codex {
        codex_reasoning_text(message)
    } else {
        // DeepSeek-style providers put reasoning in message.reasoning_content.
        message
            .get("reasoning_content")
            .and_then(|r| r.as_str())
            .map(str::to_string)
    }
    .filter(|r| !r.is_empty());
    if let Some(reasoning) = &reasoning {
        content.push(ContentBlock::Thinking {
            thinking: reasoning.clone(),
            signature: None,
            source: None,
        });
    }

    match message.get("content") {
        Some(Value::String(text)) if codex => {
            let answer = split_leading_think_block(text).map(|(_reasoning, answer)| answer);
            push(&mut content, Some(answer.as_deref().unwrap_or(text)), false);
        }
        Some(Value::String(text)) => push(&mut content, Some(text), false),
        Some(Value::Array(parts)) => {
            for part in parts {
                match part.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                    "text" | "output_text" => push(
                        &mut content,
                        part.get("text").and_then(|t| t.as_str()),
                        false,
                    ),
                    "refusal" => push(
                        &mut content,
                        part.get("refusal").and_then(|r| r.as_str()),
                        true,
                    ),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    // Some providers put refusal at message level.
    push(
        &mut content,
        message.get("refusal").and_then(|r| r.as_str()),
        true,
    );

    let has_tool_use = if codex {
        decode_codex_tool_calls(message, reasoning.as_deref(), &mut content)
    } else {
        decode_tool_calls(message, &mut content)
    };

    let finish_reason = choice.get("finish_reason").and_then(|r| r.as_str());
    let stop_reason = finish_reason
        .map(|r| openai_finish_reason_to_stop_reason(r, reading.log_context()))
        .or((has_tool_use && !codex).then_some(StopReason::ToolUse));

    // OpenAI prompt_tokens includes cache hits; the IR keeps the buckets
    // disjoint (see `TokenCounts`).
    let counts = TokenCounts::from_openai_chat_usage_json(
        body.get("usage")
            .unwrap_or(&Value::Object(Default::default())),
    );

    Ok(Response {
        id: body.get("id").and_then(|i| i.as_str()).map(str::to_string),
        model: body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string(),
        created_at: body.get("created").and_then(Value::as_u64),
        content,
        stop_reason,
        usage: Usage::OpenAiChat {
            counts,
            raw: body.get("usage").cloned(),
        },
        output_item_ids: OutputItemIds::PerResponse,
    })
}

/// Reasoning of a Codex-bound Chat message: any reasoning field, else the
/// leading `<think>` block of the text.
pub(super) fn codex_reasoning_text(message: &Value) -> Option<String> {
    if let Some(reasoning) = extract_reasoning_field_text(message) {
        return Some(reasoning);
    }
    let content = message.get("content").and_then(|v| v.as_str())?;
    split_leading_think_block(content)
        .map(|(reasoning, _answer)| reasoning)
        .filter(|reasoning| !reasoning.is_empty())
}

/// `tool_calls` (or the legacy `function_call`) as tool-use blocks with the
/// arguments parsed (unparseable → `{}`). Returns whether there were any.
pub(super) fn decode_tool_calls(message: &Value, content: &mut Vec<ContentBlock>) -> bool {
    let mut has_tool_use = false;
    if let Some(tool_calls) = message.get("tool_calls").and_then(|t| t.as_array()) {
        has_tool_use = !tool_calls.is_empty();
        for tc in tool_calls {
            let func = tc.get("function");
            let field = |v: Option<&Value>, name: &str| {
                v.and_then(|v| v.get(name))
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let args = func
                .and_then(|f| f.get("arguments"))
                .and_then(|a| a.as_str())
                .unwrap_or("{}");
            content.push(ContentBlock::ToolUse {
                id: field(Some(tc), "id"),
                name: field(func, "name"),
                input: serde_json::from_str(args).unwrap_or(json!({})),
                call: Default::default(),
            });
        }
    }
    // Legacy `function_call`.
    if !has_tool_use {
        if let Some(function_call) = message.get("function_call") {
            let field = |name: &str| {
                function_call
                    .get(name)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let name = field("name");
            let arguments = function_call.get("arguments");
            if !name.is_empty() || arguments.is_some() {
                let input = match arguments {
                    Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(json!({})),
                    Some(v @ Value::Object(_)) | Some(v @ Value::Array(_)) => v.clone(),
                    _ => json!({}),
                };
                content.push(ContentBlock::ToolUse {
                    id: field("id"),
                    name,
                    input,
                    call: Default::default(),
                });
                has_tool_use = true;
            }
        }
    }
    has_tool_use
}

/// The Codex reading of tool calls: nameless calls are skipped, missing ids
/// become `call_{index}`, the arguments stay raw and each call carries the
/// message's reasoning. The legacy `function_call` is read only when there
/// is no `tool_calls` array at all.
pub(super) fn decode_codex_tool_calls(
    message: &Value,
    reasoning: Option<&str>,
    content: &mut Vec<ContentBlock>,
) -> bool {
    let mut push = |id: String, name: &str, arguments: Option<&Value>| {
        let raw = arguments.cloned().unwrap_or_else(|| json!(""));
        content.push(ContentBlock::ToolUse {
            id,
            name: name.to_string(),
            input: raw
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_else(|| json!({})),
            call: ToolCallExt {
                raw_arguments: Some(raw),
                reasoning: reasoning.map(str::to_string),
                ..ToolCallExt::default()
            },
        });
    };
    if let Some(tool_calls) = message.get("tool_calls").and_then(|v| v.as_array()) {
        for (index, tool_call) in tool_calls.iter().enumerate() {
            // Some models emit tool calls without a usable function name.
            let function = tool_call.get("function").unwrap_or(&Value::Null);
            let name = function.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name.is_empty() {
                log::warn!("[Codex] Skipping tool call with missing name");
                continue;
            }
            let call_id = tool_call
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("call_{index}"));
            push(call_id, name, function.get("arguments"));
        }
        return !tool_calls.is_empty();
    }
    let Some(function_call) = message.get("function_call") else {
        return false;
    };
    let name = function_call
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if name.is_empty() {
        log::warn!("[Codex] Skipping legacy function_call with missing name");
        return false;
    }
    let call_id = function_call
        .get("id")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or("call_0");
    push(call_id.to_string(), name, function_call.get("arguments"));
    true
}
