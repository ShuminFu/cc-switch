//! Typed canonical model (CCS-201).
//!
//! The canonical vocabulary is Anthropic Messages: [`CanonicalRequest`] and
//! [`CanonicalResponse`] are typed views of an Anthropic request / response
//! document, and [`CanonicalRequest::from_anthropic`] /
//! [`CanonicalRequest::to_anthropic`] (likewise for responses) are the
//! Anthropic codec's wire format.
//!
//! The model is lossless: every typed struct carries [`Extras`] with the
//! fields it does not model and the source key order, so decoding then
//! encoding reproduces the source document byte for byte. A modelled field
//! whose value has an unexpected JSON type is not lifted — it stays in
//! `extras` verbatim and the typed field reads as absent, which matches how
//! the bridges always read such fields (`get(..).and_then(Value::as_str)`).

use super::protocol::Protocol;
use super::tools::ToolChoice;
use serde_json::{Map, Number, Value};

pub(crate) type JsonMap = Map<String, Value>;

/// What a typed struct does not model: the unmodelled fields and the key
/// order of the source object, or the whole source value when it was not an
/// object. `Default` is a freshly built object (canonical key order).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Extras {
    order: Vec<String>,
    fields: JsonMap,
    opaque: Option<Value>,
}

impl Extras {
    /// An unmodelled field of the source object.
    pub(crate) fn get(&self, key: &str) -> Option<&Value> {
        self.fields.get(key)
    }

    /// Whether the source object had `key` (modelled or not).
    pub(crate) fn had(&self, key: &str) -> bool {
        self.order.iter().any(|k| k == key)
    }

    /// Encodes the typed `known` fields (canonical order, `None` = absent)
    /// together with the extras, in the source key order.
    pub(crate) fn write(&self, known: Vec<(&str, Option<Value>)>) -> Value {
        if let Some(value) = &self.opaque {
            return value.clone();
        }
        let mut known = known;
        let mut out = JsonMap::new();
        for key in &self.order {
            if let Some(value) = self.fields.get(key) {
                out.insert(key.clone(), value.clone());
            } else if let Some((_, slot)) = known.iter_mut().find(|(k, _)| k == key) {
                if let Some(value) = slot.take() {
                    out.insert(key.clone(), value);
                }
            }
        }
        for (key, value) in known {
            if let Some(value) = value {
                out.entry(key).or_insert(value);
            }
        }
        for (key, value) in &self.fields {
            out.entry(key.clone()).or_insert_with(|| value.clone());
        }
        Value::Object(out)
    }
}

/// Decoding cursor over one JSON value: typed fields are taken out, the rest
/// becomes [`Extras`].
pub(crate) struct Reader(Extras);

impl Reader {
    pub(crate) fn new(value: Value) -> Self {
        Self(match value {
            Value::Object(fields) => Extras {
                order: fields.keys().cloned().collect(),
                fields,
                opaque: None,
            },
            other => Extras {
                opaque: Some(other),
                ..Extras::default()
            },
        })
    }

    /// Takes `key` when `parse` accepts its value; a rejected value stays an extra.
    pub(crate) fn take<T>(
        &mut self,
        key: &str,
        parse: impl FnOnce(Value) -> Result<T, Value>,
    ) -> Option<T> {
        let value = self.0.fields.remove(key)?;
        match parse(value) {
            Ok(typed) => Some(typed),
            Err(value) => {
                self.0.fields.insert(key.to_string(), value);
                None
            }
        }
    }

    pub(crate) fn value(&mut self, key: &str) -> Option<Value> {
        self.take(key, Ok)
    }

    pub(crate) fn string(&mut self, key: &str) -> Option<String> {
        self.take(key, |v| match v {
            Value::String(s) => Ok(s),
            other => Err(other),
        })
    }

    /// A string or `null` (`Some(None)`).
    pub(crate) fn nullable_string(&mut self, key: &str) -> Option<Option<String>> {
        self.take(key, |v| match v {
            Value::String(s) => Ok(Some(s)),
            Value::Null => Ok(None),
            other => Err(other),
        })
    }

    pub(crate) fn u64(&mut self, key: &str) -> Option<u64> {
        self.take(key, |v| v.as_u64().ok_or(v))
    }

    pub(crate) fn number(&mut self, key: &str) -> Option<Number> {
        self.take(key, |v| match v {
            Value::Number(n) => Ok(n),
            other => Err(other),
        })
    }

    pub(crate) fn bool(&mut self, key: &str) -> Option<bool> {
        self.take(key, |v| v.as_bool().ok_or(v))
    }

    pub(crate) fn object<T>(&mut self, key: &str, decode: impl FnOnce(Value) -> T) -> Option<T> {
        self.take(key, |v| Ok(decode(v)))
    }

    pub(crate) fn finish(self) -> Extras {
        self.0
    }
}

fn string(s: &Option<String>) -> Option<Value> {
    s.clone().map(Value::String)
}

fn nullable(s: &Option<Option<String>>) -> Option<Value> {
    s.as_ref()
        .map(|s| s.clone().map_or(Value::Null, Value::String))
}

// ---------------------------------------------------------------------------
// Content
// ---------------------------------------------------------------------------

/// `system`, a message's `content` or a `tool_result`'s `content`: a plain
/// string, a block list, or any other JSON value (kept verbatim).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Content {
    Text(String),
    Blocks(Vec<Block>),
    Other(Value),
}

impl Content {
    pub(crate) fn from_anthropic(value: Value) -> Self {
        match value {
            Value::String(text) => Self::Text(text),
            Value::Array(blocks) => {
                Self::Blocks(blocks.into_iter().map(Block::from_anthropic).collect())
            }
            other => Self::Other(other),
        }
    }

    pub(crate) fn to_anthropic(&self) -> Value {
        match self {
            Self::Text(text) => Value::String(text.clone()),
            Self::Blocks(blocks) => Value::Array(blocks.iter().map(Block::to_anthropic).collect()),
            Self::Other(value) => value.clone(),
        }
    }

    pub(crate) fn blocks(&self) -> &[Block] {
        match self {
            Self::Blocks(blocks) => blocks,
            _ => &[],
        }
    }
}

/// An image / document `source`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct MediaSource {
    /// `type`: `base64`, `url`, …
    pub kind: Option<String>,
    pub media_type: Option<String>,
    pub data: Option<String>,
    pub url: Option<String>,
    pub extras: Extras,
}

impl MediaSource {
    fn from_anthropic(value: Value) -> Self {
        let mut r = Reader::new(value);
        Self {
            kind: r.string("type"),
            media_type: r.string("media_type"),
            data: r.string("data"),
            url: r.string("url"),
            extras: r.finish(),
        }
    }

    fn to_anthropic(&self) -> Value {
        self.extras.write(vec![
            ("type", string(&self.kind)),
            ("media_type", string(&self.media_type)),
            ("data", string(&self.data)),
            ("url", string(&self.url)),
        ])
    }
}

/// One content block.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BlockKind {
    Text {
        text: Option<String>,
    },
    Image {
        source: Option<MediaSource>,
    },
    Document {
        source: Option<MediaSource>,
        title: Option<String>,
    },
    ToolUse {
        id: Option<String>,
        name: Option<String>,
        input: Option<Value>,
    },
    ToolResult {
        tool_use_id: Option<String>,
        content: Option<Content>,
        is_error: Option<bool>,
    },
    Thinking {
        thinking: Option<String>,
        signature: Option<String>,
    },
    RedactedThinking {
        data: Option<String>,
    },
    /// Any other block type (server tools, search results…), kept in `extras`.
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Block {
    pub kind: BlockKind,
    /// Prompt-cache breakpoint (`cache_control`) on this block.
    pub cache_control: Option<Value>,
    pub extras: Extras,
}

impl Block {
    fn new(kind: BlockKind) -> Self {
        Self {
            kind,
            cache_control: None,
            extras: Extras::default(),
        }
    }

    pub(crate) fn text(text: impl Into<String>) -> Self {
        Self::new(BlockKind::Text {
            text: Some(text.into()),
        })
    }

    pub(crate) fn tool_use(id: impl Into<String>, name: impl Into<String>, input: Value) -> Self {
        Self::new(BlockKind::ToolUse {
            id: Some(id.into()),
            name: Some(name.into()),
            input: Some(input),
        })
    }

    pub(crate) fn thinking(thinking: impl Into<String>, signature: Option<String>) -> Self {
        Self::new(BlockKind::Thinking {
            thinking: Some(thinking.into()),
            signature,
        })
    }

    pub(crate) fn redacted_thinking(data: impl Into<String>) -> Self {
        Self::new(BlockKind::RedactedThinking {
            data: Some(data.into()),
        })
    }

    pub(crate) fn from_anthropic(value: Value) -> Self {
        let mut r = Reader::new(value);
        let kind = match r.0.fields.get("type").and_then(Value::as_str) {
            Some("text") => BlockKind::Text {
                text: r.string("text"),
            },
            Some("image") => BlockKind::Image {
                source: r.object("source", MediaSource::from_anthropic),
            },
            Some("document") => BlockKind::Document {
                source: r.object("source", MediaSource::from_anthropic),
                title: r.string("title"),
            },
            Some("tool_use") => BlockKind::ToolUse {
                id: r.string("id"),
                name: r.string("name"),
                input: r.value("input"),
            },
            Some("tool_result") => BlockKind::ToolResult {
                tool_use_id: r.string("tool_use_id"),
                content: r.object("content", Content::from_anthropic),
                is_error: r.bool("is_error"),
            },
            Some("thinking") => BlockKind::Thinking {
                thinking: r.string("thinking"),
                signature: r.string("signature"),
            },
            Some("redacted_thinking") => BlockKind::RedactedThinking {
                data: r.string("data"),
            },
            _ => {
                return Self {
                    kind: BlockKind::Unknown,
                    cache_control: None,
                    extras: r.finish(),
                }
            }
        };
        r.string("type");
        Self {
            kind,
            cache_control: r.value("cache_control"),
            extras: r.finish(),
        }
    }

    /// The block's `type` (also for unknown blocks).
    pub(crate) fn type_name(&self) -> Option<&str> {
        Some(match &self.kind {
            BlockKind::Text { .. } => "text",
            BlockKind::Image { .. } => "image",
            BlockKind::Document { .. } => "document",
            BlockKind::ToolUse { .. } => "tool_use",
            BlockKind::ToolResult { .. } => "tool_result",
            BlockKind::Thinking { .. } => "thinking",
            BlockKind::RedactedThinking { .. } => "redacted_thinking",
            BlockKind::Unknown => return self.extras.get("type").and_then(Value::as_str),
        })
    }

    /// The block's string `text` field, whatever its type.
    pub(crate) fn text_field(&self) -> Option<&str> {
        match &self.kind {
            BlockKind::Text { text } => text.as_deref(),
            _ => self.extras.get("text").and_then(Value::as_str),
        }
    }

    pub(crate) fn to_anthropic(&self) -> Value {
        let ty = |name: &str| Some(Value::String(name.to_string()));
        let mut known = match &self.kind {
            BlockKind::Text { text } => vec![("type", ty("text")), ("text", string(text))],
            BlockKind::Image { source } => vec![
                ("type", ty("image")),
                ("source", source.as_ref().map(MediaSource::to_anthropic)),
            ],
            BlockKind::Document { source, title } => vec![
                ("type", ty("document")),
                ("source", source.as_ref().map(MediaSource::to_anthropic)),
                ("title", string(title)),
            ],
            BlockKind::ToolUse { id, name, input } => vec![
                ("type", ty("tool_use")),
                ("id", string(id)),
                ("name", string(name)),
                ("input", input.clone()),
            ],
            BlockKind::ToolResult {
                tool_use_id,
                content,
                is_error,
            } => vec![
                ("type", ty("tool_result")),
                ("tool_use_id", string(tool_use_id)),
                ("content", content.as_ref().map(Content::to_anthropic)),
                ("is_error", is_error.map(Value::Bool)),
            ],
            BlockKind::Thinking {
                thinking,
                signature,
            } => vec![
                ("type", ty("thinking")),
                ("thinking", string(thinking)),
                ("signature", string(signature)),
            ],
            BlockKind::RedactedThinking { data } => {
                vec![("type", ty("redacted_thinking")), ("data", string(data))]
            }
            BlockKind::Unknown => Vec::new(),
        };
        known.push(("cache_control", self.cache_control.clone()));
        self.extras.write(known)
    }
}

// ---------------------------------------------------------------------------
// Request
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Message {
    pub role: Option<String>,
    pub content: Option<Content>,
    pub extras: Extras,
}

impl Message {
    fn from_anthropic(value: Value) -> Self {
        let mut r = Reader::new(value);
        Self {
            role: r.string("role"),
            content: r.object("content", Content::from_anthropic),
            extras: r.finish(),
        }
    }

    fn to_anthropic(&self) -> Value {
        self.extras.write(vec![
            ("role", string(&self.role)),
            ("content", self.content.as_ref().map(Content::to_anthropic)),
        ])
    }

    /// `role`, defaulting to `user` like every bridge does.
    pub(crate) fn role(&self) -> &str {
        self.role.as_deref().unwrap_or("user")
    }

    /// Content blocks (empty for string / missing content).
    pub(crate) fn blocks(&self) -> &[Block] {
        self.content.as_ref().map_or(&[], Content::blocks)
    }
}

/// A tool definition.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tool {
    /// `type`: absent for custom tools, set for server tools (`BatchTool`…).
    pub kind: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub input_schema: Option<Value>,
    pub cache_control: Option<Value>,
    pub extras: Extras,
}

impl Tool {
    fn from_anthropic(value: Value) -> Self {
        let mut r = Reader::new(value);
        Self {
            kind: r.string("type"),
            name: r.string("name"),
            description: r.string("description"),
            input_schema: r.value("input_schema"),
            cache_control: r.value("cache_control"),
            extras: r.finish(),
        }
    }

    fn to_anthropic(&self) -> Value {
        self.extras.write(vec![
            ("type", string(&self.kind)),
            ("name", string(&self.name)),
            ("description", string(&self.description)),
            ("input_schema", self.input_schema.clone()),
            ("cache_control", self.cache_control.clone()),
        ])
    }

    /// The `description` value verbatim (also when it is not a string).
    pub(crate) fn description_json(&self) -> Option<Value> {
        string(&self.description).or_else(|| self.extras.get("description").cloned())
    }

    /// The `input_schema`, `{}` when missing.
    pub(crate) fn schema(&self) -> Value {
        self.input_schema
            .clone()
            .unwrap_or_else(|| Value::Object(JsonMap::new()))
    }
}

/// `tool_choice`: the canonical [`ToolChoice`] plus the object's extra
/// fields (`disable_parallel_tool_use`…).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CanonicalToolChoice {
    pub choice: ToolChoice,
    pub extras: Extras,
}

impl CanonicalToolChoice {
    fn from_anthropic(value: Value) -> Self {
        let choice = ToolChoice::from_anthropic(&value);
        if matches!(choice, ToolChoice::Mode(_) | ToolChoice::Other(_)) {
            return Self {
                choice,
                extras: Extras::default(),
            };
        }
        let mut r = Reader::new(value);
        r.string("type");
        if matches!(choice, ToolChoice::Tool { .. }) {
            r.string("name");
        }
        Self {
            choice,
            extras: r.finish(),
        }
    }

    fn to_anthropic(&self) -> Value {
        let ty = |name: &str| ("type", Some(Value::String(name.to_string())));
        let known = match &self.choice {
            ToolChoice::Mode(mode) => return Value::String(mode.clone()),
            ToolChoice::Other(value) => return value.clone(),
            ToolChoice::Auto => vec![ty("auto")],
            ToolChoice::Any => vec![ty("any")],
            ToolChoice::None => vec![ty("none")],
            ToolChoice::Tool { name, .. } => {
                // `{"type":"tool"}` without a string name decodes to an empty name.
                let keep = !name.is_empty() || self.extras.order.is_empty();
                let keep = keep || self.extras.had("name");
                vec![
                    ty("tool"),
                    ("name", keep.then(|| Value::String(name.clone()))),
                ]
            }
            other => return other.to_anthropic(None),
        };
        self.extras.write(known)
    }
}

/// Sampling parameters.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Sampling {
    pub max_tokens: Option<u64>,
    pub temperature: Option<Number>,
    pub top_p: Option<Number>,
    pub top_k: Option<u64>,
    pub stop_sequences: Option<Vec<String>>,
}

/// `thinking` configuration.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ThinkingConfig {
    /// `type`: `enabled`, `adaptive`, `disabled`.
    pub kind: Option<String>,
    pub budget_tokens: Option<u64>,
    pub extras: Extras,
}

/// `output_config` (reasoning `effort` and other output options).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OutputConfig {
    pub effort: Option<String>,
    pub extras: Extras,
}

/// Reasoning controls: thinking budget and effort.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Reasoning {
    pub thinking: Option<ThinkingConfig>,
    pub output_config: Option<OutputConfig>,
}

impl Reasoning {
    /// OpenAI `reasoning_effort` for this request.
    ///
    /// 1. Explicit `output_config.effort`: `low`/`medium`/`high` map 1:1, `max`
    ///    maps to `xhigh`; unknown values are ignored.
    /// 2. Fallback `thinking`: `adaptive` → `xhigh`; `enabled` → `low`
    ///    (budget < 4 000) / `medium` (< 16 000) / `high` (larger or no
    ///    budget); `disabled` / absent → none.
    pub(crate) fn openai_effort(&self) -> Option<&'static str> {
        if let Some(effort) = self
            .output_config
            .as_ref()
            .and_then(|c| c.effort.as_deref())
        {
            return match effort {
                "low" => Some("low"),
                "medium" => Some("medium"),
                "high" => Some("high"),
                "max" => Some("xhigh"),
                _ => None,
            };
        }
        let thinking = self.thinking.as_ref()?;
        match thinking.kind.as_deref() {
            Some("adaptive") => Some("xhigh"),
            Some("enabled") => match thinking.budget_tokens {
                Some(b) if b < 4_000 => Some("low"),
                Some(b) if b < 16_000 => Some("medium"),
                _ => Some("high"),
            },
            _ => None,
        }
    }
}

/// A client or upstream document a direct Responses ⇄ Chat path consumes
/// as is: Codex-only data the Anthropic vocabulary cannot represent (tool
/// namespaces, custom / tool_search tools, reasoning config; Chat
/// reasoning_content, refusal and legacy function_call).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SourceDocument {
    pub protocol: Protocol,
    pub body: Value,
}

impl SourceDocument {
    /// A canonical request that is only this source document.
    pub(crate) fn request(protocol: Protocol, body: Value) -> CanonicalRequest {
        CanonicalRequest {
            source: Some(Self { protocol, body }),
            ..CanonicalRequest::default()
        }
    }

    /// A canonical response that is only this source document.
    pub(crate) fn response(protocol: Protocol, body: Value) -> CanonicalResponse {
        CanonicalResponse {
            source: Some(Self { protocol, body }),
            ..CanonicalResponse::default()
        }
    }
}

/// A canonical (Anthropic Messages) request.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CanonicalRequest {
    pub model: Option<String>,
    pub system: Option<Content>,
    pub messages: Option<Vec<Message>>,
    pub tools: Option<Vec<Tool>>,
    pub tool_choice: Option<CanonicalToolChoice>,
    pub sampling: Sampling,
    pub reasoning: Reasoning,
    pub stream: Option<bool>,
    pub extras: Extras,
    /// Typed extras of a direct path: the source document (not encoded).
    pub source: Option<SourceDocument>,
}

impl CanonicalRequest {
    pub(crate) fn from_anthropic(body: Value) -> Self {
        let mut r = Reader::new(body);
        let list = |v: Value| match v {
            Value::Array(items) => Ok(items),
            other => Err(other),
        };
        let strings = |v: Value| -> Result<Vec<String>, Value> {
            match &v {
                Value::Array(items) if items.iter().all(Value::is_string) => Ok(items
                    .iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .collect()),
                _ => Err(v),
            }
        };
        Self {
            model: r.string("model"),
            system: r.object("system", Content::from_anthropic),
            messages: r
                .take("messages", list)
                .map(|items| items.into_iter().map(Message::from_anthropic).collect()),
            tools: r
                .take("tools", list)
                .map(|items| items.into_iter().map(Tool::from_anthropic).collect()),
            tool_choice: r.object("tool_choice", CanonicalToolChoice::from_anthropic),
            sampling: Sampling {
                max_tokens: r.u64("max_tokens"),
                temperature: r.number("temperature"),
                top_p: r.number("top_p"),
                top_k: r.u64("top_k"),
                stop_sequences: r.take("stop_sequences", strings),
            },
            reasoning: Reasoning {
                thinking: r.object("thinking", |v| {
                    let mut r = Reader::new(v);
                    ThinkingConfig {
                        kind: r.string("type"),
                        budget_tokens: r.u64("budget_tokens"),
                        extras: r.finish(),
                    }
                }),
                output_config: r.object("output_config", |v| {
                    let mut r = Reader::new(v);
                    OutputConfig {
                        effort: r.string("effort"),
                        extras: r.finish(),
                    }
                }),
            },
            stream: r.bool("stream"),
            extras: r.finish(),
            source: None,
        }
    }

    /// The Anthropic JSON of one top-level scalar field (sampling, `stream`,
    /// `model`, or any unmodelled field), verbatim.
    pub(crate) fn field(&self, key: &str) -> Option<Value> {
        let s = &self.sampling;
        let typed = match key {
            "model" => string(&self.model),
            "max_tokens" => s.max_tokens.map(Value::from),
            "temperature" => s.temperature.clone().map(Value::Number),
            "top_p" => s.top_p.clone().map(Value::Number),
            "top_k" => s.top_k.map(Value::from),
            "stop_sequences" => s.stop_sequences.clone().map(Value::from),
            "stream" => self.stream.map(Value::Bool),
            _ => None,
        };
        typed.or_else(|| self.extras.get(key).cloned())
    }

    pub(crate) fn to_anthropic(&self) -> Value {
        let list = |items: Vec<Value>| Some(Value::Array(items));
        let reasoning = &self.reasoning;
        let mut known = vec![("model", string(&self.model))];
        known.push(("max_tokens", self.field("max_tokens")));
        known.push(("system", self.system.as_ref().map(Content::to_anthropic)));
        known.push((
            "messages",
            self.messages
                .as_ref()
                .and_then(|m| list(m.iter().map(Message::to_anthropic).collect())),
        ));
        known.push((
            "tools",
            self.tools
                .as_ref()
                .and_then(|t| list(t.iter().map(Tool::to_anthropic).collect())),
        ));
        known.push((
            "tool_choice",
            self.tool_choice
                .as_ref()
                .map(CanonicalToolChoice::to_anthropic),
        ));
        for key in ["temperature", "top_p", "top_k", "stop_sequences"] {
            known.push((key, self.field(key)));
        }
        known.push((
            "thinking",
            reasoning.thinking.as_ref().map(|t| {
                t.extras.write(vec![
                    ("type", string(&t.kind)),
                    ("budget_tokens", t.budget_tokens.map(Value::from)),
                ])
            }),
        ));
        known.push((
            "output_config",
            reasoning
                .output_config
                .as_ref()
                .map(|c| c.extras.write(vec![("effort", string(&c.effort))])),
        ));
        known.push(("stream", self.stream.map(Value::Bool)));
        self.extras.write(known)
    }

    /// Messages (empty when missing).
    pub(crate) fn messages(&self) -> &[Message] {
        self.messages.as_deref().unwrap_or_default()
    }

    /// Tool definitions (empty when missing).
    pub(crate) fn tools(&self) -> &[Tool] {
        self.tools.as_deref().unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Response
// ---------------------------------------------------------------------------

/// Anthropic `usage`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Usage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_input_tokens: Option<u64>,
    pub cache_creation_input_tokens: Option<u64>,
    pub extras: Extras,
}

impl Usage {
    pub(crate) fn from_anthropic(value: Value) -> Self {
        let mut r = Reader::new(value);
        Self {
            input_tokens: r.u64("input_tokens"),
            output_tokens: r.u64("output_tokens"),
            cache_read_input_tokens: r.u64("cache_read_input_tokens"),
            cache_creation_input_tokens: r.u64("cache_creation_input_tokens"),
            extras: r.finish(),
        }
    }

    pub(crate) fn to_anthropic(&self) -> Value {
        let n = |v: Option<u64>| v.map(Value::from);
        self.extras.write(vec![
            ("input_tokens", n(self.input_tokens)),
            ("output_tokens", n(self.output_tokens)),
            ("cache_read_input_tokens", n(self.cache_read_input_tokens)),
            (
                "cache_creation_input_tokens",
                n(self.cache_creation_input_tokens),
            ),
        ])
    }
}

impl From<super::CanonicalUsage> for Usage {
    /// Cache fields are only present when non-zero.
    fn from(u: super::CanonicalUsage) -> Self {
        Self {
            input_tokens: Some(u.fresh_input),
            output_tokens: Some(u.output),
            cache_read_input_tokens: (u.cache_read > 0).then_some(u.cache_read),
            cache_creation_input_tokens: (u.cache_write > 0).then_some(u.cache_write),
            extras: Extras::default(),
        }
    }
}

/// A canonical (Anthropic Messages) non-stream response.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CanonicalResponse {
    pub id: Option<String>,
    /// `type`: `message`, or `error` for an error envelope.
    pub kind: Option<String>,
    pub role: Option<String>,
    pub content: Option<Vec<Block>>,
    pub model: Option<String>,
    /// `stop_reason` (`Some(None)` = explicit `null`).
    pub stop_reason: Option<Option<String>>,
    pub stop_sequence: Option<Option<String>>,
    pub usage: Option<Usage>,
    pub extras: Extras,
    /// Typed extras of a direct path: the source document (not encoded).
    pub source: Option<SourceDocument>,
}

impl CanonicalResponse {
    /// A complete assistant message (every envelope field present).
    pub(crate) fn message(
        id: &str,
        model: &str,
        content: Vec<Block>,
        stop_reason: Option<&str>,
        usage: Usage,
    ) -> Self {
        Self {
            id: Some(id.to_string()),
            kind: Some("message".to_string()),
            role: Some("assistant".to_string()),
            content: Some(content),
            model: Some(model.to_string()),
            stop_reason: Some(stop_reason.map(str::to_string)),
            stop_sequence: Some(None),
            usage: Some(usage),
            extras: Extras::default(),
            source: None,
        }
    }

    pub(crate) fn from_anthropic(body: Value) -> Self {
        let mut r = Reader::new(body);
        let blocks = |v: Value| match v {
            Value::Array(items) => Ok(items.into_iter().map(Block::from_anthropic).collect()),
            other => Err(other),
        };
        Self {
            id: r.string("id"),
            kind: r.string("type"),
            role: r.string("role"),
            content: r.take("content", blocks),
            model: r.string("model"),
            stop_reason: r.nullable_string("stop_reason"),
            stop_sequence: r.nullable_string("stop_sequence"),
            usage: r.object("usage", Usage::from_anthropic),
            extras: r.finish(),
            source: None,
        }
    }

    pub(crate) fn to_anthropic(&self) -> Value {
        let content = self.content.as_ref();
        self.extras.write(vec![
            ("id", string(&self.id)),
            ("type", string(&self.kind)),
            ("role", string(&self.role)),
            (
                "content",
                content.map(|c| Value::Array(c.iter().map(Block::to_anthropic).collect())),
            ),
            ("model", string(&self.model)),
            ("stop_reason", nullable(&self.stop_reason)),
            ("stop_sequence", nullable(&self.stop_sequence)),
            ("usage", self.usage.as_ref().map(Usage::to_anthropic)),
        ])
    }

    /// Content blocks (empty when missing).
    pub(crate) fn blocks(&self) -> &[Block] {
        self.content.as_deref().unwrap_or_default()
    }

    /// The `stop_reason` string, if any.
    pub(crate) fn stop_reason(&self) -> Option<&str> {
        self.stop_reason.as_ref().and_then(|s| s.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn golden_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/proxy/golden")
    }

    /// Every JSON object under `value` that is an Anthropic request
    /// (`messages` array) or response (`type: message|error`).
    fn anthropic_documents(value: &Value, requests: &mut Vec<Value>, responses: &mut Vec<Value>) {
        match value {
            Value::Object(map) => {
                if map.get("messages").is_some_and(Value::is_array) {
                    requests.push(value.clone());
                }
                if matches!(
                    map.get("type").and_then(Value::as_str),
                    Some("message" | "error")
                ) {
                    responses.push(value.clone());
                }
                map.values()
                    .for_each(|v| anthropic_documents(v, requests, responses));
            }
            Value::Array(items) => items
                .iter()
                .for_each(|v| anthropic_documents(v, requests, responses)),
            _ => {}
        }
    }

    fn assert_request_round_trip(doc: &Value) {
        let encoded = CanonicalRequest::from_anthropic(doc.clone()).to_anthropic();
        assert_eq!(
            serde_json::to_string_pretty(doc).unwrap(),
            serde_json::to_string_pretty(&encoded).unwrap()
        );
    }

    fn assert_response_round_trip(doc: &Value) {
        let encoded = CanonicalResponse::from_anthropic(doc.clone()).to_anthropic();
        assert_eq!(
            serde_json::to_string_pretty(doc).unwrap(),
            serde_json::to_string_pretty(&encoded).unwrap()
        );
    }

    #[test]
    fn golden_anthropic_documents_round_trip_byte_identically() {
        let (mut requests, mut responses) = (Vec::new(), Vec::new());
        for entry in std::fs::read_dir(golden_dir()).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let value: Value = serde_json::from_str(&text).unwrap();
            // A golden file holds pretty-printed JSON: parse → print is the identity.
            assert_eq!(serde_json::to_string_pretty(&value).unwrap() + "\n", text);
            anthropic_documents(&value, &mut requests, &mut responses);
        }
        // Every content block of a Chat/Responses/Gemini → Anthropic fixture,
        // also as a request body (blocks inside `messages`).
        assert!(requests.len() >= 5, "{}", requests.len());
        assert!(responses.len() >= 15, "{}", responses.len());
        for doc in requests.iter() {
            assert_request_round_trip(doc);
        }
        for doc in responses.iter() {
            assert_response_round_trip(doc);
            let as_request = json!({"model": doc["model"], "messages": [
                {"role": "assistant", "content": doc["content"]}
            ]});
            assert_request_round_trip(&as_request);
        }
    }

    #[test]
    fn rich_and_irregular_documents_round_trip() {
        let request = json!({
            "stream": true,
            "model": "m",
            "metadata": {"user_id": "u"},
            "system": [
                {"type": "text", "text": "a", "cache_control": {"type": "ephemeral"}},
                {"text": "no type"},
                "bare string"
            ],
            "messages": [
                {"role": "user", "content": "plain"},
                {"role": "user", "content": null},
                {"content": 7, "role": 1, "x": true},
                "not an object",
                {"role": "user", "content": [
                    {"type": "image", "source": {"type": "url", "url": "https://e/a.png", "extra": 1}},
                    {"source": {"data": "AA", "type": "base64", "media_type": "image/png"}, "type": "image"},
                    {"type": "image", "source": "weird"},
                    {"type": "document", "filename": "f.pdf", "title": 3, "source": {"type": "base64", "data": "UA"}},
                    {"type": "tool_result", "content": [{"type": "text", "text": "x"}], "is_error": "yes", "tool_use_id": "t"},
                    {"type": "tool_result", "tool_use_id": "t2", "content": {"k": 1}},
                    {"type": "text", "text": 5},
                    {"type": "server_tool_use", "id": "s", "name": "web_search", "input": {}},
                    {"cache_control": {"type": "ephemeral", "ttl": "1h"}, "type": "text", "text": "cached"}
                ]},
                {"role": "assistant", "content": [
                    {"type": "thinking", "signature": "s", "thinking": "t"},
                    {"type": "redacted_thinking", "data": "d"},
                    {"type": "tool_use", "name": "n", "id": "i", "input": "string input"}
                ]}
            ],
            "tools": [
                {"name": "a", "input_schema": {"type": "object"}, "description": 5},
                {"type": "web_search_20250305", "name": "web_search", "max_uses": 2},
                {"name": "c", "cache_control": {"type": "ephemeral"}}
            ],
            "tool_choice": {"name": "a", "type": "tool", "disable_parallel_tool_use": true},
            "max_tokens": 1.5,
            "temperature": 1,
            "top_p": 0.95,
            "top_k": 40,
            "stop_sequences": ["a", 1],
            "thinking": {"budget_tokens": 1024, "type": "enabled"},
            "output_config": {"effort": "max", "format": {"type": "json"}}
        });
        assert_request_round_trip(&request);
        let decoded = CanonicalRequest::from_anthropic(request.clone());
        assert_eq!(decoded.sampling.max_tokens, None);
        assert_eq!(decoded.field("max_tokens"), Some(json!(1.5)));
        assert_eq!(decoded.sampling.top_k, Some(40));
        assert_eq!(decoded.stream, Some(true));
        assert_eq!(decoded.reasoning.openai_effort(), Some("xhigh"));
        assert_eq!(decoded.tools()[0].description_json(), Some(json!(5)));

        for choice in [
            json!("any"),
            json!({"type": "tool"}),
            json!({"type": "tool", "name": ""}),
            json!({"type": "tool", "name": 3}),
            json!({"disable_parallel_tool_use": true, "type": "auto"}),
            json!({"type": "mystery", "x": 1}),
            json!(7),
        ] {
            assert_request_round_trip(&json!({"messages": [], "tool_choice": choice}));
        }
        for body in [json!([1]), json!(null), json!({"messages": {}})] {
            let encoded = CanonicalRequest::from_anthropic(body.clone()).to_anthropic();
            assert_eq!(encoded, body);
        }

        let response = json!({
            "type": "message", "id": "m", "content": [{"type": "text", "text": "hi", "citations": []}],
            "stop_reason": null, "usage": {"output_tokens": 2, "input_tokens": 1, "service_tier": "standard"},
            "container": null
        });
        assert_response_round_trip(&response);
        assert_response_round_trip(
            &json!({"type": "error", "error": {"type": "overloaded_error"}}),
        );
        assert_response_round_trip(&json!({"content": "x", "usage": null, "stop_reason": 3}));
    }

    #[test]
    fn fresh_response_uses_the_anthropic_envelope_order() {
        let usage = Usage::from(crate::proxy::codec::CanonicalUsage {
            fresh_input: 3,
            output: 1,
            cache_read: 2,
            cache_write: 0,
        });
        let response = CanonicalResponse::message(
            "id",
            "m",
            vec![
                Block::text("a"),
                Block::tool_use("t", "f", json!({})),
                Block::thinking("x", Some("s".into())),
                Block::redacted_thinking("d"),
            ],
            Some("tool_use"),
            usage,
        );
        assert_eq!(
            serde_json::to_string(&response.to_anthropic()).unwrap(),
            serde_json::to_string(&json!({
                "id": "id", "type": "message", "role": "assistant",
                "content": [
                    {"type": "text", "text": "a"},
                    {"type": "tool_use", "id": "t", "name": "f", "input": {}},
                    {"type": "thinking", "thinking": "x", "signature": "s"},
                    {"type": "redacted_thinking", "data": "d"}
                ],
                "model": "m", "stop_reason": "tool_use", "stop_sequence": null,
                "usage": {"input_tokens": 3, "output_tokens": 1, "cache_read_input_tokens": 2}
            }))
            .unwrap()
        );
    }
}
