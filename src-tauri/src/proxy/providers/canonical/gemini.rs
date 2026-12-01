//! Gemini Native codec（REF-13 PR 4）：Claude 客户端 ⇄ Gemini 上游桥接需要的
//! 三个方向——请求编码、响应解码、流解码。
//!
//! Gemini 特有的状态在 codec 里：
//! - 影子存储（[`GeminiShadowStore`]）：Gemini 的 `thoughtSignature` 与真实
//!   `functionCall` 结构在 Anthropic 形态里会丢失，响应 / 流解码时按会话记录助手轮次，
//!   请求编码时按 tool_use id（或位置）回放；
//! - 工具参数整流（[`AnthropicToolSchemaHints`]）：Gemini 偶尔把参数放错键，按客户端
//!   请求里的 schema 纠正；
//! - 合成的工具调用 id：Gemini 并行调用常不带 id，对客户端合成 `gemini_synth_*`，
//!   回发上游前剥掉。

use super::{
    BlockDelta, BlockStart, ContentPart, ImageSource, Message, MessageContent, ProtocolCodec,
    Request, Response, Role, StopReason, StreamEvent, ToolChoice, ToolResultContent, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::providers::gemini_schema::build_gemini_function_declaration;
use crate::proxy::providers::gemini_shadow::{
    GeminiAssistantTurn, GeminiShadowStore, GeminiToolCallMeta,
};
use crate::proxy::providers::transform_gemini::{
    is_synthesized_tool_call_id, rectify_tool_call_parts, synthesize_tool_call_id,
    AnthropicToolSchemaHints,
};
use crate::proxy::sse::SseEvent;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// 影子存储的持有方式：非流式调用借用，流式调用共享所有权（流需要 `'static`）
pub(crate) enum ShadowStoreRef<'a> {
    Borrowed(&'a GeminiShadowStore),
    Shared(Arc<GeminiShadowStore>),
}

impl ShadowStoreRef<'_> {
    fn get(&self) -> &GeminiShadowStore {
        match self {
            Self::Borrowed(store) => store,
            Self::Shared(store) => store,
        }
    }
}

/// 某个供应商 + 会话的影子存储
pub(crate) struct ShadowSession<'a> {
    pub store: ShadowStoreRef<'a>,
    pub provider_id: String,
    pub session_id: String,
}

#[derive(Default)]
pub(crate) struct GeminiCodec<'a> {
    shadow: Option<ShadowSession<'a>>,
    hints: Option<Cow<'a, AnthropicToolSchemaHints>>,
    stream: StreamState,
}

impl<'a> GeminiCodec<'a> {
    pub(crate) fn new(
        shadow: Option<ShadowSession<'a>>,
        hints: Option<Cow<'a, AnthropicToolSchemaHints>>,
    ) -> Self {
        Self {
            shadow,
            hints,
            stream: StreamState::default(),
        }
    }

    fn hints(&self) -> Option<&AnthropicToolSchemaHints> {
        self.hints.as_deref()
    }

    fn shadow_turns(&self) -> Vec<GeminiAssistantTurn> {
        self.shadow
            .as_ref()
            .and_then(|s| s.store.get().get_session(&s.provider_id, &s.session_id))
            .map(|snapshot| snapshot.turns)
            .unwrap_or_default()
    }

    fn record_turn(&self, content: Value, tool_calls: Vec<GeminiToolCallMeta>) {
        if let Some(s) = &self.shadow {
            s.store
                .get()
                .record_assistant_turn(&s.provider_id, &s.session_id, content, tool_calls);
        }
    }
}

impl ProtocolCodec for GeminiCodec<'_> {
    const NAME: &'static str = "Gemini Native";

    fn encode_request(&self, request: Request) -> Result<Value, ProxyError> {
        let mut result = json!({});
        let shadow_turns = self.shadow_turns();

        if let Some(system) = encode_system_instruction(&request)? {
            result["systemInstruction"] = system;
        }

        result["contents"] = json!(encode_contents(&request.messages, &shadow_turns)?);

        if let Some(generation_config) = encode_generation_config(&request) {
            result["generationConfig"] = generation_config;
        }

        let function_declarations: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                build_gemini_function_declaration(
                    &tool.name,
                    tool.description.as_ref().and_then(Value::as_str),
                    tool.input_schema.clone(),
                )
            })
            .collect();
        if !function_declarations.is_empty() {
            result["tools"] = json!([{ "functionDeclarations": function_declarations }]);
        }

        if let Some(tool_config) = encode_tool_choice(request.tool_choice.as_ref())? {
            result["toolConfig"] = tool_config;
        }

        Ok(result)
    }

    fn decode_response(&self, body: Value) -> Result<Response, ProxyError> {
        let id = Some(str_field(&body, "responseId").to_string());
        let model = str_field(&body, "modelVersion").to_string();
        let usage = usage_from_gemini(body.get("usageMetadata"));

        if let Some(block_reason) = body
            .get("promptFeedback")
            .and_then(|value| value.get("blockReason"))
            .and_then(Value::as_str)
        {
            return Ok(Response {
                id,
                model,
                created: None,
                content: vec![ContentPart::Text {
                    text: format!("Request blocked by Gemini safety filters: {block_reason}"),
                }],
                stop_reason: Some(StopReason::Refusal),
                usage,
                openai_usage: None,
            });
        }

        let candidate = body
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|value| value.first())
            .ok_or_else(|| {
                ProxyError::TransformError("No candidates in Gemini response".to_string())
            })?;

        let mut parts = candidate
            .get("content")
            .and_then(|value| value.get("parts"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        rectify_tool_call_parts(&mut parts, self.hints());

        // 先给缺 id（或 id 为空串）的 functionCall 合成 id 并写回：客户端看到的
        // tool_use、影子存储里的助手内容与工具调用元数据必须是同一个 id，否则下一轮
        // tool_result 无法经影子存储解析出函数名。
        for part in parts.iter_mut() {
            let Some(function_call) = part.get_mut("functionCall").and_then(Value::as_object_mut)
            else {
                continue;
            };
            let needs_synth = function_call
                .get("id")
                .and_then(Value::as_str)
                .map(str::is_empty)
                .unwrap_or(true);
            if needs_synth {
                function_call.insert("id".to_string(), json!(synthesize_tool_call_id()));
            }
        }

        let mut content = Vec::new();
        let mut has_tool_use = false;
        for part in &parts {
            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                if !text.is_empty() {
                    content.push(ContentPart::Text {
                        text: text.to_string(),
                    });
                }
                continue;
            }
            if let Some(function_call) = part.get("functionCall") {
                has_tool_use = true;
                content.push(ContentPart::ToolUse {
                    id: function_call
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string)
                        .unwrap_or_else(synthesize_tool_call_id),
                    name: str_field(function_call, "name").to_string(),
                    input: function_call.get("args").cloned().unwrap_or(json!({})),
                    arguments: None,
                });
            }
        }

        let stop_reason = StopReason::from_gemini(
            candidate.get("finishReason").and_then(Value::as_str),
            has_tool_use,
            false,
        );

        if let Some(candidate_content) = candidate.get("content") {
            let mut shadow_content = candidate_content.clone();
            if let Some(parts_value) = shadow_content.get_mut("parts") {
                *parts_value = json!(parts.clone());
            }
            self.record_turn(shadow_content, tool_call_meta(&parts));
        }

        Ok(Response {
            id,
            model,
            created: None,
            content,
            stop_reason: Some(stop_reason),
            usage,
            openai_usage: None,
        })
    }

    fn decode_stream(&mut self, event: SseEvent) -> Result<Vec<StreamEvent>, ProxyError> {
        let hints = self.hints.as_deref();
        Ok(self.stream.on_data(&event.data, hints))
    }

    fn finish_stream(&mut self) -> Result<Vec<StreamEvent>, ProxyError> {
        let (events, shadow) = self.stream.finish();
        if let Some((content, tool_calls)) = shadow {
            self.record_turn(content, tool_calls);
        }
        Ok(events)
    }

    fn propagate_transport_error(&self) -> bool {
        true
    }
}

fn str_field<'v>(value: &'v Value, key: &str) -> &'v str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Gemini `usageMetadata` → 规范化用量。
///
/// Gemini 的 `promptTokenCount` 含缓存命中（`cachedContentTokenCount`），而
/// Anthropic 语义的 `input_tokens` 不含缓存，所以先扣减，否则缓存 token 会被双重计费；
/// 输出按 `total - prompt` 计算。
pub(crate) fn usage_from_gemini(usage: Option<&Value>) -> Usage {
    let Some(usage) = usage else {
        return Usage::default();
    };
    let count = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    let prompt_tokens = count("promptTokenCount");
    let total_tokens = count("totalTokenCount");
    let cached_tokens = count("cachedContentTokenCount");
    Usage {
        input_tokens: prompt_tokens.saturating_sub(cached_tokens),
        output_tokens: total_tokens.saturating_sub(prompt_tokens),
        cache_read_input_tokens: cached_tokens,
        ..Usage::default()
    }
}

// ---------------------------------------------------------------------------
// 请求编码
// ---------------------------------------------------------------------------

fn transform_error(message: impl Into<String>) -> ProxyError {
    ProxyError::TransformError(message.into())
}

/// 顶层 system 片段 + `role: "system"` 消息里的文本，以空行拼接
fn encode_system_instruction(request: &Request) -> Result<Option<Value>, ProxyError> {
    let mut texts: Vec<String> = request.system.clone();
    for message in &request.messages {
        if message.role != Role::System {
            continue;
        }
        match &message.content {
            MessageContent::Missing => {}
            MessageContent::Text(text) => {
                if !text.is_empty() {
                    texts.push(text.clone());
                }
            }
            MessageContent::Parts(parts) => {
                texts.extend(parts.iter().filter_map(|part| match part {
                    ContentPart::Text { text } if !text.is_empty() => Some(text.clone()),
                    _ => None,
                }));
            }
            MessageContent::Opaque(_) => {
                return Err(transform_error(
                    "Anthropic system must be a string or an array",
                ))
            }
        }
    }
    if texts.is_empty() {
        return Ok(None);
    }
    Ok(Some(json!({ "parts": [{ "text": texts.join("\n\n") }] })))
}

fn encode_generation_config(request: &Request) -> Option<Value> {
    let mut config = serde_json::Map::new();
    for (key, value) in [
        ("maxOutputTokens", &request.max_tokens),
        ("temperature", &request.temperature),
        ("topP", &request.top_p),
        ("stopSequences", &request.stop_sequences),
    ] {
        if let Some(value) = value {
            config.insert(key.to_string(), value.clone());
        }
    }
    (!config.is_empty()).then_some(Value::Object(config))
}

fn encode_tool_choice(tool_choice: Option<&ToolChoice>) -> Result<Option<Value>, ProxyError> {
    let config = match tool_choice {
        None => return Ok(None),
        Some(ToolChoice::Auto) => json!({ "mode": "AUTO" }),
        Some(ToolChoice::None) => json!({ "mode": "NONE" }),
        Some(ToolChoice::Any) => json!({ "mode": "ANY" }),
        Some(ToolChoice::Tool { name }) => json!({
            "mode": "ANY",
            "allowedFunctionNames": [name]
        }),
        Some(ToolChoice::Other(Value::String(other))) => {
            return Err(transform_error(format!(
                "Unsupported Gemini tool_choice string: {other}"
            )))
        }
        Some(ToolChoice::Other(Value::Object(object))) => {
            return match object.get("type").and_then(Value::as_str) {
                None => Ok(None),
                Some(other) => Err(transform_error(format!(
                    "Unsupported Gemini tool_choice type: {other}"
                ))),
            }
        }
        Some(ToolChoice::Other(_)) => return Ok(None),
    };
    Ok(Some(json!({ "functionCallingConfig": config })))
}

fn tool_uses(message: &Message) -> impl Iterator<Item = (&str, &str)> {
    let parts: &[ContentPart] = match &message.content {
        MessageContent::Parts(parts) => parts,
        _ => &[],
    };
    parts.iter().filter_map(|part| match part {
        ContentPart::ToolUse { id, name, .. } => Some((id.as_str(), name.as_str())),
        _ => None,
    })
}

/// 消息 → Gemini `contents`，助手轮次优先回放影子存储里的原始 parts
fn encode_contents(
    messages: &[Message],
    shadow_turns: &[GeminiAssistantTurn],
) -> Result<Vec<Value>, ProxyError> {
    let mut contents = Vec::new();
    let mut used_shadow_indices = HashSet::new();
    let total_assistant_messages = messages
        .iter()
        .filter(|message| message.role == Role::Assistant)
        .count();
    let effective_shadow_turns = if shadow_turns.len() > total_assistant_messages {
        &shadow_turns[shadow_turns.len() - total_assistant_messages..]
    } else {
        shadow_turns
    };

    // 影子存储里的工具名与 thoughtSignature：用于把 tool_result 解析成
    // functionResponse.name，以及回放 functionCall 时带上签名
    let mut tool_name_by_id = build_tool_name_map(shadow_turns);
    let mut thought_signature_by_id = build_thought_signature_map(shadow_turns);

    // 先扫一遍请求里所有助手 tool_use：影子存储已淘汰相应轮次时
    // （长对话、会话重启等），tool_result 仍能解析出函数名
    for message in messages.iter().filter(|m| m.role == Role::Assistant) {
        for (id, name) in tool_uses(message) {
            if !id.is_empty() && !name.is_empty() {
                tool_name_by_id
                    .entry(id.to_string())
                    .or_insert_with(|| name.to_string());
            }
        }
    }

    let shadow_start_index = total_assistant_messages.saturating_sub(effective_shadow_turns.len());
    let mut assistant_seen_index = 0usize;

    for message in messages {
        if message.role == Role::System {
            continue;
        }
        let is_assistant = message.role == Role::Assistant;
        let gemini_role = if is_assistant { "model" } else { "user" };

        let mut shadow_parts_for_turn = None;
        if is_assistant {
            let positional_shadow_index = assistant_seen_index
                .checked_sub(shadow_start_index)
                .filter(|index| *index < effective_shadow_turns.len())
                .filter(|index| !used_shadow_indices.contains(index));
            let tool_use_match_index = find_matching_shadow_turn(message, effective_shadow_turns)
                .filter(|index| !used_shadow_indices.contains(index));
            assistant_seen_index += 1;
            if let Some(index) = tool_use_match_index.or(positional_shadow_index) {
                used_shadow_indices.insert(index);
                let shadow_turn = &effective_shadow_turns[index];
                merge_tool_names_from_shadow(shadow_turn, &mut tool_name_by_id);
                merge_thought_signatures_from_shadow(shadow_turn, &mut thought_signature_by_id);
                shadow_parts_for_turn = shadow_parts(&shadow_turn.assistant_content);
            }
        }

        let parts = match shadow_parts_for_turn {
            Some(parts) => parts,
            None => encode_message_parts(
                &message.content,
                is_assistant,
                &mut tool_name_by_id,
                &thought_signature_by_id,
            )?,
        };

        if is_assistant {
            merge_tool_names_from_parts(&parts, &mut tool_name_by_id);
        }

        contents.push(json!({ "role": gemini_role, "parts": parts }));
    }

    Ok(contents)
}

fn find_matching_shadow_turn(
    message: &Message,
    shadow_turns: &[GeminiAssistantTurn],
) -> Option<usize> {
    let mut tool_use_ids = HashSet::new();
    let mut tool_use_names = HashSet::new();
    for (id, name) in tool_uses(message) {
        if !id.is_empty() {
            tool_use_ids.insert(id.to_string());
        }
        if !name.is_empty() {
            tool_use_names.insert(name.to_string());
            tool_use_names.insert(normalize_tool_name(name).to_string());
        }
    }
    if tool_use_ids.is_empty() && tool_use_names.is_empty() {
        return None;
    }

    // 优先按工具调用 id 精确匹配：不同服务器的同名工具（`server_a:search` /
    // `server_b:search`）按名字匹配会命中错误的影子轮次，把 functionCall id /
    // thoughtSignature 回放错位。只有 id 匹配不到或消息没有 id 时才按名字匹配。
    if !tool_use_ids.is_empty() {
        if let Some(index) = shadow_turns.iter().position(|turn| {
            turn.tool_calls.iter().any(|tool_call| {
                tool_call
                    .id
                    .as_deref()
                    .is_some_and(|id| tool_use_ids.contains(id))
            })
        }) {
            return Some(index);
        }
    }

    shadow_turns.iter().enumerate().find_map(|(index, turn)| {
        turn.tool_calls
            .iter()
            .any(|tool_call| {
                tool_use_names.contains(tool_call.name.as_str())
                    || tool_use_names.contains(normalize_tool_name(&tool_call.name))
            })
            .then_some(index)
    })
}

fn normalize_tool_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn base64_inline_data(
    kind: &str,
    source_type: &str,
    media_type: &str,
    data: &str,
) -> Result<Value, ProxyError> {
    if source_type != "base64" {
        return Err(transform_error(format!(
            "Gemini Native only supports base64 {kind} sources, got `{source_type}`"
        )));
    }
    Ok(json!({ "inlineData": { "mimeType": media_type, "data": data } }))
}

fn encode_message_parts(
    content: &MessageContent,
    is_assistant: bool,
    tool_name_by_id: &mut HashMap<String, String>,
    thought_signature_by_id: &HashMap<String, String>,
) -> Result<Vec<Value>, ProxyError> {
    let blocks = match content {
        MessageContent::Missing => return Ok(Vec::new()),
        MessageContent::Text(text) => return Ok(vec![json!({ "text": text })]),
        MessageContent::Opaque(_) => {
            return Err(transform_error(
                "Anthropic message content must be a string or array",
            ))
        }
        MessageContent::Parts(parts) => parts,
    };

    let mut parts = Vec::new();
    for block in blocks {
        match block {
            ContentPart::Text { text } => parts.push(json!({ "text": text })),
            ContentPart::Image { source } => parts.push(match source {
                ImageSource::Base64 { media_type, data } => {
                    base64_inline_data("image", "base64", media_type, data)?
                }
                ImageSource::Url { .. } => base64_inline_data("image", "url", "", "")?,
                ImageSource::OpenAi(_) => base64_inline_data("image", "image_url", "", "")?,
            }),
            // Anthropic 解码器把 document 块原样保留为 Opaque
            ContentPart::Opaque { block } if str_field(block, "type") == "document" => {
                let source = block
                    .get("source")
                    .ok_or_else(|| transform_error("Gemini document block missing source"))?;
                let media_type = source
                    .get("media_type")
                    .and_then(Value::as_str)
                    .unwrap_or("application/pdf");
                parts.push(base64_inline_data(
                    "document",
                    str_field(source, "type"),
                    media_type,
                    str_field(source, "data"),
                )?);
            }
            ContentPart::ToolUse {
                id, name, input, ..
            } => {
                if !is_assistant {
                    return Err(transform_error(
                        "tool_use blocks are only valid in assistant messages",
                    ));
                }
                if !id.is_empty() && !name.is_empty() {
                    tool_name_by_id.insert(id.clone(), name.clone());
                }
                // 合成的 id 是代理内部标识，不能发给 Gemini：Gemini 按调用顺序对应
                let mut function_call = json!({ "name": name, "args": input });
                if !id.is_empty() && !is_synthesized_tool_call_id(id) {
                    function_call["id"] = json!(id);
                }
                // 回放 Gemini 原先给这个 functionCall 的 thoughtSignature：
                // 多轮工具调用缺少它时上游会以 "missing a `thought_signature`" 拒绝
                if let Some(signature) = thought_signature_by_id.get(id) {
                    function_call["thoughtSignature"] = json!(signature);
                }
                parts.push(json!({ "functionCall": function_call }));
            }
            ContentPart::ToolResult {
                tool_use_id,
                content,
                ..
            } => {
                // 最后兜底：在同一条消息里找 id 相同的 tool_use（非标准客户端）
                let name = tool_name_by_id
                    .get(tool_use_id)
                    .cloned()
                    .or_else(|| {
                        blocks.iter().find_map(|b| match b {
                            ContentPart::ToolUse { id, name, .. } if id == tool_use_id => {
                                Some(name.clone())
                            }
                            _ => None,
                        })
                    })
                    .ok_or_else(|| {
                        transform_error(format!(
                            "Unable to resolve Gemini functionResponse.name for tool_use_id `{tool_use_id}`"
                        ))
                    })?;
                let mut function_response = json!({
                    "name": name,
                    "response": encode_tool_result_response(content)
                });
                if !tool_use_id.is_empty() && !is_synthesized_tool_call_id(tool_use_id) {
                    function_response["id"] = json!(tool_use_id);
                }
                parts.push(json!({ "functionResponse": function_response }));
            }
            _ => {}
        }
    }
    Ok(parts)
}

fn encode_tool_result_response(content: &ToolResultContent) -> Value {
    match content {
        ToolResultContent::Missing => json!({ "content": "" }),
        ToolResultContent::Text(text) => json!({ "content": text }),
        ToolResultContent::Structured(Value::Array(blocks)) => {
            let texts: Vec<&str> = blocks
                .iter()
                .filter(|block| str_field(block, "type") == "text")
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect();
            if texts.is_empty() {
                json!({ "content": Value::Array(blocks.clone()) })
            } else {
                json!({ "content": texts.join("\n") })
            }
        }
        ToolResultContent::Structured(value) => json!({ "content": value }),
        ToolResultContent::Parts(parts) => {
            let texts: Vec<&str> = parts
                .iter()
                .filter_map(|part| match part {
                    ContentPart::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            json!({ "content": texts.join("\n") })
        }
    }
}

/// 影子存储里的助手 parts，回放前剥掉空的或合成的 functionCall.id
fn shadow_parts(content: &Value) -> Option<Vec<Value>> {
    let mut parts = content
        .get("parts")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| content.as_array().cloned())?;
    for part in &mut parts {
        let Some(function_call) = part.get_mut("functionCall").and_then(Value::as_object_mut)
        else {
            continue;
        };
        let drop_id = function_call
            .get("id")
            .and_then(Value::as_str)
            .map(|id| id.is_empty() || is_synthesized_tool_call_id(id))
            .unwrap_or(true);
        if drop_id {
            function_call.remove("id");
        }
    }
    Some(parts)
}

fn merge_tool_names_from_shadow(
    turn: &GeminiAssistantTurn,
    tool_name_by_id: &mut HashMap<String, String>,
) {
    for tool_call in &turn.tool_calls {
        if let Some(id) = &tool_call.id {
            tool_name_by_id.insert(id.clone(), tool_call.name.clone());
        }
    }
    if let Some(parts) = shadow_parts(&turn.assistant_content) {
        merge_tool_names_from_parts(&parts, tool_name_by_id);
    }
}

fn build_tool_name_map(shadow_turns: &[GeminiAssistantTurn]) -> HashMap<String, String> {
    let mut tool_name_by_id = HashMap::new();
    for turn in shadow_turns {
        merge_tool_names_from_shadow(turn, &mut tool_name_by_id);
    }
    tool_name_by_id
}

fn build_thought_signature_map(shadow_turns: &[GeminiAssistantTurn]) -> HashMap<String, String> {
    let mut thought_signature_by_id = HashMap::new();
    for turn in shadow_turns {
        merge_thought_signatures_from_shadow(turn, &mut thought_signature_by_id);
    }
    thought_signature_by_id
}

fn merge_thought_signatures_from_shadow(
    turn: &GeminiAssistantTurn,
    thought_signature_by_id: &mut HashMap<String, String>,
) {
    for tool_call in &turn.tool_calls {
        if let (Some(id), Some(signature)) = (&tool_call.id, &tool_call.thought_signature) {
            thought_signature_by_id.insert(id.clone(), signature.clone());
        }
    }
}

fn merge_tool_names_from_parts(parts: &[Value], tool_name_by_id: &mut HashMap<String, String>) {
    for part in parts {
        let Some(function_call) = part.get("functionCall") else {
            continue;
        };
        let (Some(id), Some(name)) = (
            function_call.get("id").and_then(Value::as_str),
            function_call.get("name").and_then(Value::as_str),
        ) else {
            continue;
        };
        if !id.is_empty() && !name.is_empty() {
            tool_name_by_id.insert(id.to_string(), name.to_string());
        }
    }
}

fn part_thought_signature(part: &Value) -> Option<&str> {
    part.get("thoughtSignature")
        .or_else(|| part.get("thought_signature"))
        .and_then(Value::as_str)
}

/// 非流式响应：每个 functionCall 都带上区分用的 id（缺失时合成）
fn tool_call_meta(parts: &[Value]) -> Vec<GeminiToolCallMeta> {
    parts
        .iter()
        .filter_map(|part| {
            let function_call = part.get("functionCall")?;
            let id = function_call
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(synthesize_tool_call_id);
            Some(GeminiToolCallMeta::new(
                Some(id),
                str_field(function_call, "name"),
                function_call.get("args").cloned().unwrap_or(json!({})),
                part_thought_signature(part),
            ))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 流解码
// ---------------------------------------------------------------------------

/// `streamGenerateContent?alt=sse` 的解码状态。
///
/// Gemini 每个 chunk 都是 `content.parts` 的累计快照：可见文本按前缀求增量，
/// 工具调用按 id（或位置）合并快照，流结束时才一次性发出全部 tool_use 块。
#[derive(Default)]
struct StreamState {
    message_id: Option<String>,
    model: Option<String>,
    sent_message_start: bool,
    accumulated_text: String,
    text_block_index: Option<u32>,
    next_index: u32,
    open_indices: HashSet<u32>,
    tool_calls: Vec<GeminiToolCallMeta>,
    text_thought_signature: Option<String>,
    latest_usage: Option<Value>,
    latest_finish_reason: Option<String>,
    blocked_text: Option<String>,
}

impl StreamState {
    fn text_block(&mut self, events: &mut Vec<StreamEvent>) -> u32 {
        let next_index = &mut self.next_index;
        let index = *self.text_block_index.get_or_insert_with(|| {
            let assigned = *next_index;
            *next_index += 1;
            assigned
        });
        if self.open_indices.insert(index) {
            events.push(StreamEvent::BlockStart {
                index,
                block: BlockStart::Text {
                    initial: String::new(),
                },
            });
        }
        index
    }

    fn message_start(&self, usage: Option<&Value>) -> StreamEvent {
        StreamEvent::MessageStart {
            id: self.message_id.clone().unwrap_or_default(),
            model: self.model.clone().unwrap_or_default(),
            usage: usage_from_gemini(usage),
        }
    }

    fn on_data(
        &mut self,
        data: &str,
        hints: Option<&AnthropicToolSchemaHints>,
    ) -> Vec<StreamEvent> {
        let mut events = Vec::new();
        if data.trim() == "[DONE]" {
            return events;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data) else {
            return events;
        };

        if self.message_id.is_none() {
            self.message_id = chunk
                .get("responseId")
                .and_then(Value::as_str)
                .map(ToString::to_string);
        }
        if self.model.is_none() {
            self.model = chunk
                .get("modelVersion")
                .and_then(Value::as_str)
                .map(ToString::to_string);
        }
        if self.latest_usage.is_none() {
            self.latest_usage = chunk.get("usageMetadata").cloned();
        }
        if !self.sent_message_start {
            events.push(self.message_start(chunk.get("usageMetadata")));
            self.sent_message_start = true;
        }

        if let Some(reason) = chunk
            .get("promptFeedback")
            .and_then(|value| value.get("blockReason"))
            .and_then(Value::as_str)
        {
            self.blocked_text = Some(format!(
                "Request blocked by Gemini safety filters: {reason}"
            ));
        }

        let Some(candidate) = chunk
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|value| value.first())
        else {
            return events;
        };
        if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
            self.latest_finish_reason = Some(reason.to_string());
        }
        if let Some(usage) = chunk.get("usageMetadata") {
            self.latest_usage = Some(usage.clone());
        }
        let Some(parts) = candidate
            .get("content")
            .and_then(|value| value.get("parts"))
            .and_then(Value::as_array)
        else {
            return events;
        };

        let mut rectified_parts = parts.clone();
        rectify_tool_call_parts(&mut rectified_parts, hints);
        if let Some(signature) = text_thought_signature(parts) {
            self.text_thought_signature = Some(signature);
        }
        merge_tool_call_snapshots(
            &mut self.tool_calls,
            stream_tool_calls(&rectified_parts, hints),
        );

        let visible_text = visible_text(&rectified_parts);
        if visible_text.is_empty() {
            return events;
        }
        let is_cumulative = visible_text.starts_with(&self.accumulated_text);
        let delta = if is_cumulative {
            visible_text[self.accumulated_text.len()..].to_string()
        } else {
            visible_text.clone()
        };
        if delta.is_empty() {
            return events;
        }
        let index = self.text_block(&mut events);
        if is_cumulative {
            self.accumulated_text = visible_text;
        } else {
            self.accumulated_text.push_str(&delta);
        }
        events.push(StreamEvent::BlockDelta {
            index,
            delta: BlockDelta::Text(delta),
        });
        events
    }

    /// 收尾：补发 message_start、被拦截时的提示文本、关闭文本块、发出全部
    /// tool_use 块与停止原因。另返回要写入影子存储的助手轮次。
    ///
    /// 已知取舍：tool_use 块全部排在文本块之后。累计快照下若在首次看到工具调用时
    /// 就发出 tool_use，就得关闭仍在累积的文本块、之后再开新文本块，产生大量碎块；
    /// 目标客户端按 tool_use 块执行工具，不依赖文本与工具的严格交错。非流式路径
    /// 保留原始顺序。
    #[allow(clippy::type_complexity)]
    fn finish(&mut self) -> (Vec<StreamEvent>, Option<(Value, Vec<GeminiToolCallMeta>)>) {
        let mut events = Vec::new();
        if !self.sent_message_start {
            events.push(self.message_start(self.latest_usage.as_ref()));
        }

        if self.accumulated_text.is_empty() {
            if let Some(blocked_text) = self.blocked_text.clone() {
                let index = self.text_block(&mut events);
                events.push(StreamEvent::BlockDelta {
                    index,
                    delta: BlockDelta::Text(blocked_text),
                });
            }
        }

        if let Some(index) = self.text_block_index {
            if self.open_indices.remove(&index) {
                events.push(StreamEvent::BlockStop { index });
            }
        }

        let shadow_text = if self.accumulated_text.is_empty() {
            self.blocked_text.as_deref()
        } else {
            Some(self.accumulated_text.as_str())
        };
        let shadow_parts = build_shadow_assistant_parts(
            shadow_text,
            self.text_thought_signature.as_deref(),
            &self.tool_calls,
        );
        let shadow = (!shadow_parts.is_empty())
            .then(|| (json!({ "parts": shadow_parts }), self.tool_calls.clone()));

        for tool_call in &self.tool_calls {
            let index = self.next_index;
            self.next_index += 1;
            events.push(StreamEvent::BlockStart {
                index,
                block: BlockStart::ToolUse {
                    id: tool_call.id.clone().unwrap_or_default(),
                    name: tool_call.name.clone(),
                    reasoning: None,
                },
            });
            events.push(StreamEvent::BlockDelta {
                index,
                delta: BlockDelta::ToolInputJson(
                    serde_json::to_string(&tool_call.args).unwrap_or_else(|_| "{}".to_string()),
                ),
            });
            events.push(StreamEvent::BlockStop { index });
        }

        events.push(StreamEvent::MessageDelta {
            stop_reason: Some(StopReason::from_gemini(
                self.latest_finish_reason.as_deref(),
                !self.tool_calls.is_empty(),
                self.blocked_text.is_some(),
            )),
            usage: Some(usage_from_gemini(self.latest_usage.as_ref())),
        });
        events.push(StreamEvent::MessageStop);
        (events, shadow)
    }
}

fn visible_text(parts: &[Value]) -> String {
    parts
        .iter()
        .filter(|part| part.get("thought").and_then(Value::as_bool) != Some(true))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect()
}

/// 流式快照里的工具调用。空串 id 视为缺失：有些 Gemini 中转把缺失的 id 序列化成
/// `"id": ""`，否则它会跨 chunk 与自己匹配，把并行的无 id 调用合并成一个。
fn stream_tool_calls(
    parts: &[Value],
    hints: Option<&AnthropicToolSchemaHints>,
) -> Vec<GeminiToolCallMeta> {
    let mut rectified_parts = parts.to_vec();
    rectify_tool_call_parts(&mut rectified_parts, hints);
    rectified_parts
        .iter()
        .filter_map(|part| {
            let function_call = part.get("functionCall")?;
            let id = function_call
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            Some(GeminiToolCallMeta::new(
                id,
                str_field(function_call, "name"),
                function_call.get("args").cloned().unwrap_or(json!({})),
                part_thought_signature(part),
            ))
        })
        .collect()
}

fn text_thought_signature(parts: &[Value]) -> Option<String> {
    parts
        .iter()
        .filter(|part| part.get("text").is_some() && part.get("functionCall").is_none())
        .filter_map(part_thought_signature)
        .next_back()
        .map(ToString::to_string)
}

/// 把一个 chunk 的工具调用快照合并进已有快照。
///
/// 1. 两边都有真实 Gemini id 时按 id 匹配；
/// 2. 否则按在累计 `parts` 里的位置匹配——并行的无 id 调用靠位置区分。
///
/// （早先按函数名兜底匹配，会把对同一函数的两个并行调用合并成一个、丢掉第一个的参数。）
pub(crate) fn merge_tool_call_snapshots(
    snapshots: &mut Vec<GeminiToolCallMeta>,
    incoming: Vec<GeminiToolCallMeta>,
) {
    for (position, mut tool_call) in incoming.into_iter().enumerate() {
        if tool_call.id.as_deref() == Some("") {
            tool_call.id = None;
        }

        let existing_index = match tool_call.id.as_deref() {
            Some(incoming_id) => snapshots
                .iter()
                .position(|existing| existing.id.as_deref() == Some(incoming_id))
                .or_else(|| {
                    // 「合成 id → 真实 id」升级：首个 chunk 没有 id（已合成），后来的
                    // chunk 才给出真实 id。同位置是合成 id 时合并进去，否则流结束时
                    // 会出现重复的 tool_use 块。
                    snapshots
                        .get(position)
                        .filter(|existing| {
                            matches!(
                                existing.id.as_deref(),
                                Some(id) if is_synthesized_tool_call_id(id)
                            )
                        })
                        .map(|_| position)
                }),
            // 只有同位置的旧快照本身无 id（或是合成 id）时才按位置合并；
            // 同位置带真实 id 的是另一个调用
            None => snapshots
                .get(position)
                .filter(|existing| match existing.id.as_deref() {
                    Some(id) => is_synthesized_tool_call_id(id),
                    None => true,
                })
                .map(|_| position),
        };

        if let Some(index) = existing_index {
            // 保留之前合成的 id，客户端看到的 id 在整条流里不变；
            // 新来的真实 id 优先（`Some(real).or(Some(synth))`）
            let preserved_id = snapshots[index].id.clone();
            tool_call.id = tool_call.id.or(preserved_id);
            // 累计快照可能某个 chunk 带 thoughtSignature、下一个不带：保留旧签名，
            // 否则影子存储回放时缺签名，上游会拒绝后续请求
            if tool_call.thought_signature.is_none() {
                tool_call
                    .thought_signature
                    .clone_from(&snapshots[index].thought_signature);
            }
        }
        if tool_call.id.is_none() {
            tool_call.id = Some(synthesize_tool_call_id());
        }

        match existing_index {
            Some(index) => snapshots[index] = tool_call,
            None => snapshots.push(tool_call),
        }
    }
}

fn build_shadow_assistant_parts(
    text: Option<&str>,
    text_thought_signature: Option<&str>,
    tool_calls: &[GeminiToolCallMeta],
) -> Vec<Value> {
    let mut parts = Vec::new();
    if text.filter(|text| !text.is_empty()).is_some() || text_thought_signature.is_some() {
        let mut part = json!({ "text": text.unwrap_or("") });
        if let Some(signature) = text_thought_signature {
            part["thoughtSignature"] = json!(signature);
        }
        parts.push(part);
    }
    for tool_call in tool_calls {
        let mut part = json!({
            "functionCall": {
                "id": tool_call.id.clone().unwrap_or_default(),
                "name": tool_call.name,
                "args": tool_call.args
            }
        });
        if let Some(signature) = &tool_call.thought_signature {
            part["thoughtSignature"] = json!(signature);
        }
        parts.push(part);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::super::anthropic::AnthropicCodec;
    use super::super::stream::encode_all;
    use super::*;

    fn session(store: &GeminiShadowStore) -> Option<ShadowSession<'_>> {
        Some(ShadowSession {
            store: ShadowStoreRef::Borrowed(store),
            provider_id: "p".into(),
            session_id: "s".into(),
        })
    }

    /// Gemini 响应 → 规范化 → Anthropic 响应；客户端把这条助手消息原样发回时，
    /// Anthropic → 规范化 → Gemini 请求要还原出原来的 functionCall（真实 id、
    /// thoughtSignature），合成 id 不能发给上游。
    #[test]
    fn response_round_trips_back_into_the_next_request() {
        let store = GeminiShadowStore::with_limits(4, 4);
        let upstream = json!({
            "responseId": "r",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{"content": {"role": "model", "parts": [
                {"text": "checking"},
                {"functionCall": {"id": "fc_real", "name": "search", "args": {"q": "x"}}, "thoughtSignature": "sig"},
                {"functionCall": {"name": "read", "args": {"p": 1}}}
            ]}, "finishReason": "STOP"}]
        });
        let response = GeminiCodec::new(session(&store), None)
            .decode_response(upstream)
            .unwrap();
        assert_eq!(response.stop_reason, Some(StopReason::ToolUse));
        let anthropic = AnthropicCodec::default().encode_response(response).unwrap();
        let content = anthropic["content"].as_array().unwrap();
        assert_eq!(content[1]["id"], "fc_real");
        let synth_id = content[2]["id"].as_str().unwrap().to_string();
        assert!(is_synthesized_tool_call_id(&synth_id));

        let next_request = json!({
            "messages": [
                {"role": "user", "content": "go"},
                {"role": "assistant", "content": content},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "fc_real", "content": "found"},
                    {"type": "tool_result", "tool_use_id": synth_id, "content": "read"}
                ]}
            ]
        });
        let canonical = AnthropicCodec::default()
            .decode_request(next_request)
            .unwrap();
        let gemini = GeminiCodec::new(session(&store), None)
            .encode_request(canonical)
            .unwrap();
        let model_parts = &gemini["contents"][1]["parts"];
        assert_eq!(gemini["contents"][1]["role"], "model");
        assert_eq!(model_parts[1]["functionCall"]["id"], "fc_real");
        assert_eq!(model_parts[1]["thoughtSignature"], "sig");
        assert!(model_parts[2]["functionCall"].get("id").is_none());
        let responses = &gemini["contents"][2]["parts"];
        assert_eq!(responses[0]["functionResponse"]["name"], "search");
        assert_eq!(responses[0]["functionResponse"]["id"], "fc_real");
        assert_eq!(responses[1]["functionResponse"]["name"], "read");
        assert!(responses[1]["functionResponse"].get("id").is_none());
    }

    /// 流解码出的规范化事件经 Anthropic 编码后，与非流式响应给出同样的内容与用量
    #[test]
    fn stream_and_response_decode_to_the_same_message() {
        let chunk = json!({
            "responseId": "r",
            "modelVersion": "m",
            "candidates": [{"content": {"parts": [
                {"text": "hi"},
                {"functionCall": {"id": "f", "name": "n", "args": {"a": 1}}}
            ]}, "finishReason": "STOP"}],
            "usageMetadata": {"promptTokenCount": 10, "totalTokenCount": 15, "cachedContentTokenCount": 4}
        });
        let response = GeminiCodec::default()
            .decode_response(chunk.clone())
            .unwrap();

        let mut codec = GeminiCodec::default();
        let mut events = codec
            .decode_stream(SseEvent {
                event: None,
                data: chunk.to_string(),
            })
            .unwrap();
        events.extend(codec.finish_stream().unwrap());
        let wire: String = encode_all(&mut AnthropicCodec::default(), events)
            .iter()
            .map(|b| String::from_utf8_lossy(b).to_string())
            .collect();

        assert_eq!(
            response.usage,
            Usage {
                input_tokens: 6,
                output_tokens: 5,
                cache_read_input_tokens: 4,
                ..Usage::default()
            }
        );
        assert!(wire.contains(r#""text":"hi""#));
        assert!(wire.contains(r#""type":"tool_use","id":"f","name":"n""#));
        assert!(wire.contains(r#""partial_json":"{\"a\":1}""#));
        assert!(wire.contains(r#""stop_reason":"tool_use""#));
        assert!(wire.contains(r#""cache_read_input_tokens":4"#));
    }

    #[test]
    fn tool_choice_maps_every_canonical_form() {
        let mode = |choice: ToolChoice| {
            encode_tool_choice(Some(&choice)).map(|v| v.map(|v| v["functionCallingConfig"].clone()))
        };
        assert_eq!(
            mode(ToolChoice::Auto).unwrap(),
            Some(json!({"mode": "AUTO"}))
        );
        assert_eq!(
            mode(ToolChoice::None).unwrap(),
            Some(json!({"mode": "NONE"}))
        );
        assert_eq!(mode(ToolChoice::Any).unwrap(), Some(json!({"mode": "ANY"})));
        assert_eq!(
            mode(ToolChoice::Tool { name: "t".into() }).unwrap(),
            Some(json!({"mode": "ANY", "allowedFunctionNames": ["t"]}))
        );
        assert!(mode(ToolChoice::Other(json!("required"))).is_err());
        assert!(mode(ToolChoice::Other(json!({"type": "weird"}))).is_err());
        assert_eq!(mode(ToolChoice::Other(json!({"name": "x"}))).unwrap(), None);
        assert_eq!(mode(ToolChoice::Other(json!(3))).unwrap(), None);
        assert_eq!(encode_tool_choice(None).unwrap(), None);
    }
}
