//! OpenAI Responses request decode into the bridge IR.

use super::*;

/// Request parameters other targets forward verbatim when present (OpenAI
/// Chat accepts them as-is).
pub(super) const PASSTHROUGH_FIELDS: &[&str] = &[
    "max_tokens",
    "max_completion_tokens",
    "frequency_penalty",
    "logit_bias",
    "logprobs",
    "metadata",
    "n",
    "parallel_tool_calls",
    "presence_penalty",
    "response_format",
    "seed",
    "service_tier",
    "stop",
    "stream_options",
    "top_logprobs",
    "user",
];

/// Decode an OpenAI Responses request body (Codex client).
///
/// `input` is a flat item list; each item becomes one IR message (tool calls,
/// tool outputs and reasoning items as single-block assistant / `tool`
/// messages) and targets regroup them. The Codex tool table (namespaces,
/// custom tools, tool search — including tools loaded by earlier
/// `tool_search_output` items) is resolved once here; tool-call and
/// tool-choice names are already the flat upstream names.
pub(crate) fn decode_request(body: &Value) -> Request {
    let tool_context = build_codex_tool_context_from_request(body);
    let mut extra = serde_json::Map::new();
    if let Some(model) = body.get("model").filter(|model| !model.is_string()) {
        extra.insert("model".to_string(), model.clone());
    }
    for key in PASSTHROUGH_FIELDS {
        if let Some(value) = body.get(*key) {
            extra.insert(key.to_string(), value.clone());
        }
    }

    let input = body.get("input");
    let (input_shape, messages) = match input {
        None => (InputShape::Absent, Vec::new()),
        Some(Value::String(text)) => (
            InputShape::String,
            vec![Message::new("user", MessageContent::Text(text.clone()))],
        ),
        Some(Value::Array(items)) => (
            InputShape::Array,
            items
                .iter()
                .map(|item| decode_input_item(item, &tool_context))
                .collect(),
        ),
        Some(item @ Value::Object(_)) => (
            InputShape::Object,
            vec![decode_input_item(item, &tool_context)],
        ),
        Some(_) => (InputShape::Other, Vec::new()),
    };

    Request {
        model: body
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string),
        system_source: match body.get("instructions") {
            None => SystemSource::Absent,
            Some(Value::String(text)) => SystemSource::Text(text.clone()),
            Some(Value::Array(parts)) => SystemSource::Blocks(
                parts
                    .iter()
                    .filter_map(|part| {
                        part.get("text")
                            .and_then(Value::as_str)
                            .or_else(|| part.as_str())
                    })
                    .map(str::to_string)
                    .collect(),
            ),
            Some(_) => SystemSource::Invalid,
        },
        messages,
        max_tokens: body.get("max_output_tokens").cloned(),
        temperature: body.get("temperature").cloned(),
        top_p: body.get("top_p").cloned(),
        stream: body.get("stream").cloned(),
        reasoning: body.get("reasoning").cloned(),
        tools: tool_context
            .chat_tools()
            .iter()
            .map(|chat_tool| {
                let function = chat_tool.get("function").unwrap_or(&Value::Null);
                Tool {
                    name: function
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    description: function.get("description").cloned(),
                    input_schema: function.get("parameters").cloned().unwrap_or(Value::Null),
                    strict: function.get("strict").cloned(),
                    chat_definition: Some(chat_tool.clone()),
                }
            })
            .collect(),
        tool_choice: body
            .get("tool_choice")
            .map(|choice| decode_tool_choice(choice, &tool_context)),
        tool_choice_shorthand: body.get("tool_choice").is_some_and(Value::is_string),
        codex_tools: Some(tool_context),
        include: body.get("include").cloned(),
        input_shape,
        extra,
        ..Request::default()
    }
}

pub(super) fn decode_tool_choice(choice: &Value, tool_context: &CodexToolContext) -> ToolChoice {
    let name = |obj: &serde_json::Map<String, Value>| {
        obj.get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    match choice {
        Value::String(s) => match s.as_str() {
            "required" => ToolChoice::Any,
            "auto" => ToolChoice::Auto,
            "none" => ToolChoice::None,
            _ => ToolChoice::Passthrough(choice.clone()),
        },
        Value::Object(obj) => match obj.get("type").and_then(Value::as_str) {
            Some("function") => ToolChoice::Tool {
                name: tool_context.chat_name_for_response_function(
                    &name(obj),
                    obj.get("namespace").and_then(Value::as_str),
                ),
            },
            Some("custom") => ToolChoice::Tool { name: name(obj) },
            Some("tool_search") => ToolChoice::Tool {
                name: TOOL_SEARCH_PROXY_NAME.to_string(),
            },
            _ => ToolChoice::Passthrough(choice.clone()),
        },
        _ => ToolChoice::Passthrough(choice.clone()),
    }
}

pub(super) fn decode_input_item(item: &Value, tool_context: &CodexToolContext) -> Message {
    let str_field = |key: &str| item.get(key).and_then(Value::as_str);
    let call_id = || {
        str_field("call_id")
            .or_else(|| str_field("id"))
            .unwrap_or("")
            .to_string()
    };
    let tool_call = |id: String, name: String, input: Value, call: ToolCallExt| {
        let call = ToolCallExt {
            status: str_field("status").map(str::to_string),
            reasoning: extract_reasoning_field_text(item),
            ..call
        };
        Message::new(
            "assistant",
            MessageContent::Blocks(vec![ContentBlock::ToolUse {
                id,
                name,
                input,
                call,
            }]),
        )
    };
    let tool_output = |kind: ToolOutputKind| {
        let (blocks, is_error) = match item.get("output") {
            Some(Value::Array(parts)) => {
                let mut is_error = false;
                let blocks = parts
                    .iter()
                    .filter_map(|part| {
                        let block = match part.get("type").and_then(Value::as_str) {
                            Some("input_text" | "output_text") => {
                                let text = part.get("text").and_then(Value::as_str)?;
                                if text == TOOL_RESULT_ERROR_MARKER {
                                    is_error = true;
                                    return None;
                                }
                                ContentBlock::Text {
                                    text: text.to_string(),
                                }
                            }
                            Some("input_image") => ContentBlock::Image {
                                source: Some(image_source(part)),
                            },
                            Some("input_file") => file_block(part),
                            _ => ContentBlock::Unknown { raw: part.clone() },
                        };
                        Some((block, part.clone()))
                    })
                    .collect();
                (Some(blocks), is_error)
            }
            _ => (None, false),
        };
        Message::new(
            "tool",
            MessageContent::Blocks(vec![ContentBlock::ToolResult {
                tool_use_id: str_field("call_id").unwrap_or("").to_string(),
                content: item.get("output").cloned(),
                is_error,
                blocks,
                kind,
                item: Some(item.clone()),
            }]),
        )
    };

    let mut message = match str_field("type") {
        Some("function_call") => {
            let name = str_field("name").unwrap_or("");
            let arguments = item.get("arguments").cloned();
            tool_call(
                call_id(),
                tool_context.chat_name_for_response_function(name, str_field("namespace")),
                arguments
                    .as_ref()
                    .and_then(Value::as_str)
                    .and_then(|args| serde_json::from_str(args).ok())
                    .unwrap_or_else(|| json!({})),
                ToolCallExt {
                    kind: ToolCallKind::Function,
                    raw_arguments: arguments,
                    original_name: Some(name.to_string()),
                    ..ToolCallExt::default()
                },
            )
        }
        Some("custom_tool_call") => tool_call(
            call_id(),
            str_field("name").unwrap_or("").to_string(),
            json!({ "input": item.get("input").cloned().unwrap_or_else(|| json!("")) }),
            ToolCallExt {
                kind: ToolCallKind::Custom,
                ..ToolCallExt::default()
            },
        ),
        Some("tool_search_call") => tool_call(
            call_id(),
            TOOL_SEARCH_PROXY_NAME.to_string(),
            item.get("arguments")
                .cloned()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({})),
            ToolCallExt {
                kind: ToolCallKind::ToolSearch,
                raw_arguments: item.get("arguments").cloned(),
                ..ToolCallExt::default()
            },
        ),
        Some("function_call_output") => tool_output(ToolOutputKind::Function),
        Some("custom_tool_call_output") => tool_output(ToolOutputKind::Custom),
        Some("tool_search_output") => tool_output(ToolOutputKind::ToolSearch),
        Some("reasoning") => Message::new(
            "assistant",
            MessageContent::Blocks(vec![ContentBlock::Thinking {
                thinking: extract_reasoning_summary_text(item).unwrap_or_default(),
                signature: None,
                // Anthropic thinking a previous turn carried in
                // `encrypted_content` (see `responses_reasoning_item_from_anthropic_block`).
                source: str_field("encrypted_content").and_then(decode_anthropic_thinking_block),
            }]),
        ),
        Some("input_text" | "input_image" | "input_file" | "input_audio") => {
            let mut message = Message::new(
                str_field("role").unwrap_or("user"),
                MessageContent::Blocks(decode_part(item).into_iter().collect()),
            );
            message.meta.bare = true;
            message
        }
        // A message item, or any other item carrying a role / content.
        _ => {
            let content = match item.get("content") {
                None => MessageContent::Missing,
                Some(Value::String(text)) => MessageContent::Text(text.clone()),
                Some(Value::Array(parts)) => {
                    MessageContent::Blocks(parts.iter().filter_map(decode_part).collect())
                }
                Some(other) => MessageContent::Opaque(other.clone()),
            };
            let mut message = Message::new(str_field("role").unwrap_or("user"), content);
            message.meta.reasoning = extract_reasoning_field_text(item);
            message
        }
    };
    message.meta.role_missing = item.get("role").is_none();
    message
}

/// One content part of a Responses message (or a bare content item).
pub(super) fn decode_part(part: &Value) -> Option<ContentBlock> {
    let text = |key: &str| part.get(key).and_then(Value::as_str).map(str::to_string);
    match part.get("type").and_then(Value::as_str).unwrap_or("") {
        "input_text" | "output_text" => text("text").map(|text| ContentBlock::Text { text }),
        "text" => text("text").map(|text| ContentBlock::GenericText { text }),
        "refusal" => text("refusal").map(|text| ContentBlock::Refusal { text }),
        "input_image" => part.get("image_url").map(|_| ContentBlock::Image {
            source: Some(image_source(part)),
        }),
        "input_file" => Some(file_block(part)),
        "input_audio" => part
            .get("input_audio")
            .map(|input_audio| ContentBlock::Audio {
                input_audio: input_audio.clone(),
            }),
        _ => None,
    }
}

/// `data:<media type>;…,<data>` → (media type, data).
pub(super) fn parse_data_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let media_type = meta.split(';').next().unwrap_or_default();
    Some((media_type.to_string(), data.to_string()))
}

/// An `input_image` part's `image_url` (a string or `{url}`): a data URL is
/// base64 data, an http(s) URL a URL source; anything else has no kind.
pub(super) fn image_source(part: &Value) -> MediaSource {
    let image_url = part.get("image_url");
    let mut source = MediaSource {
        openai_part: image_url.cloned(),
        ..MediaSource::default()
    };
    let url = image_url.and_then(|v| v.as_str().or_else(|| v.get("url").and_then(Value::as_str)));
    if let Some(url) = url {
        if url.starts_with("data:") {
            if let Some((media_type, data)) = parse_data_url(url) {
                source.kind = Some("base64".to_string());
                source.media_type = Some(media_type);
                source.data = Some(data);
            }
        } else if url.starts_with("http://") || url.starts_with("https://") {
            source.kind = Some("url".to_string());
            source.url = Some(url.to_string());
        }
    }
    source
}

/// An `input_file` part: an http(s) `file_url`, else non-empty base64
/// `file_data`; the part itself is kept for targets that take file ids.
pub(super) fn file_block(part: &Value) -> ContentBlock {
    let mut source = MediaSource {
        openai_part: Some(part.clone()),
        ..MediaSource::default()
    };
    if let Some(url) = part
        .get("file_url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
    {
        source.kind = Some("url".to_string());
        source.url = Some(url.to_string());
    } else if let Some((media_type, data)) = part
        .get("file_data")
        .and_then(Value::as_str)
        .and_then(parse_data_url)
        .filter(|(_, data)| !data.is_empty())
    {
        source.kind = Some("base64".to_string());
        source.media_type = Some(media_type);
        source.data = Some(data);
    }
    ContentBlock::Document {
        source: Some(source),
        title: part
            .get("filename")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_string),
    }
}
