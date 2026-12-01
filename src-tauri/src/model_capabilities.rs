//! Model capabilities (CCS-713): image input, context window, max output,
//! tools and reasoning.
//!
//! Capabilities are layered, the first source that knows a field wins:
//!
//! 1. the provider's own declaration (`modelCatalog.models`, `modelCatalog`
//!    or `models` in its settings);
//! 2. metadata reported by the provider's model list (`model_fetch`), kept
//!    per (provider, model) with a model-only fallback, capped, and persisted
//!    with a TTL in `learned_model_capabilities` (CCS-1316): one model id can
//!    have different context windows on different gateways;
//! 3. the shipped table `resources/model_capabilities.json`;
//! 4. capability fields of pricing entries (built-in pricing data and
//!    signed pricing updates, CCS-310).
//!
//! Every field is optional: unknown stays unknown, and callers fail open on
//! unknown (the router does not skip, the media rectifier leaves the body
//! alone, the Codex catalog advertises image input).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// What a model can do; `None` = unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCapabilities {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_input: Option<bool>,
    /// Input context window in tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// Longest answer in tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
}

impl ModelCapabilities {
    /// Fills the fields `self` does not know from `other`.
    pub fn or(mut self, other: Self) -> Self {
        self.image_input = self.image_input.or(other.image_input);
        self.context_window = self.context_window.or(other.context_window);
        self.max_output = self.max_output.or(other.max_output);
        self.tools = self.tools.or(other.tools);
        self.reasoning = self.reasoning.or(other.reasoning);
        self
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Capabilities described by a JSON object in any of the shapes the
    /// sources use (camelCase table fields, OpenAI / OpenRouter / Anthropic
    /// / Gemini model-list metadata, provider catalog entries).
    pub fn from_value(entry: &Value) -> Self {
        let bool_of = |keys: &[&str]| {
            keys.iter()
                .find_map(|k| entry.get(*k).and_then(Value::as_bool))
        };
        let u64_of = |keys: &[&str]| {
            keys.iter()
                .find_map(|k| entry.get(*k).and_then(Value::as_u64))
                .filter(|v| *v > 0)
        };
        let supported_parameters = entry
            .get("supported_parameters")
            .and_then(Value::as_array)
            .map(|params| {
                params
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_lowercase)
                    .collect::<Vec<_>>()
            });
        Self {
            image_input: explicit_image_support(entry),
            context_window: u64_of(&[
                "contextWindow",
                "context_window",
                "context_length",
                "contextLength",
                "max_input_tokens",
                "inputTokenLimit",
            ])
            .or_else(|| {
                entry
                    .pointer("/top_provider/context_length")
                    .and_then(Value::as_u64)
                    .filter(|v| *v > 0)
            }),
            max_output: u64_of(&[
                "maxOutput",
                "max_output",
                "max_output_tokens",
                "maxOutputTokens",
                "outputTokenLimit",
            ])
            .or_else(|| {
                entry
                    .pointer("/top_provider/max_completion_tokens")
                    .and_then(Value::as_u64)
                    .filter(|v| *v > 0)
            }),
            tools: bool_of(&["tools", "supportsTools", "supports_tools", "tool_call"]).or_else(
                || {
                    supported_parameters
                        .as_ref()
                        .map(|p| p.iter().any(|x| x == "tools"))
                },
            ),
            reasoning: bool_of(&["reasoning", "supportsReasoning", "supports_reasoning"]).or_else(
                || {
                    supported_parameters
                        .as_ref()
                        .map(|p| p.iter().any(|x| x == "reasoning"))
                },
            ),
        }
    }
}

/// Lookup key of a model id: the normalized tail.
fn table_key(model: &str) -> String {
    let normalized = crate::model_id::normalize(model);
    normalized
        .rsplit('/')
        .next()
        .unwrap_or(normalized.as_str())
        .to_string()
}

#[derive(Deserialize)]
struct ShippedTable {
    models: HashMap<String, ModelCapabilities>,
}

const SHIPPED_JSON: &str = include_str!("resources/model_capabilities.json");
const BUILTIN_PRICING_JSON: &str = include_str!("resources/model_pricing.json");

/// The shipped table, by normalized tail.
fn shipped() -> &'static HashMap<String, ModelCapabilities> {
    static TABLE: OnceLock<HashMap<String, ModelCapabilities>> = OnceLock::new();
    TABLE.get_or_init(
        || match serde_json::from_str::<ShippedTable>(SHIPPED_JSON) {
            Ok(table) => table
                .models
                .into_iter()
                .map(|(id, caps)| (table_key(&id), caps))
                .collect(),
            Err(e) => {
                log::error!("[Capabilities] model_capabilities.json is invalid: {e}");
                HashMap::new()
            }
        },
    )
}

/// Most model-list entries kept (in memory and in the table).
pub const MAX_LEARNED: usize = 4096;
/// Model-list metadata older than this is ignored and pruned.
pub const LEARNED_TTL_SECS: i64 = 30 * 86_400;

/// Model-list metadata of one (provider, model); provider `""` is the
/// model-only fallback.
#[derive(Debug, Clone, Copy)]
struct FetchedEntry {
    caps: ModelCapabilities,
    /// Epoch seconds of the last report.
    at: i64,
}

/// Key of [`Learned::fetched`]: (provider id or `""`, normalized model).
type FetchedKey = (String, String);

/// Capabilities learned at run time: model-list metadata and pricing data.
#[derive(Default)]
struct Learned {
    fetched: HashMap<FetchedKey, FetchedEntry>,
    pricing: HashMap<String, ModelCapabilities>,
    /// Entries changed since the last [`persist_learned`].
    dirty: std::collections::HashSet<FetchedKey>,
    /// Whether the table was read ([`load_learned`]).
    loaded: bool,
}

impl Learned {
    fn fresh(&self, provider: &str, key: &str, now: i64) -> Option<ModelCapabilities> {
        self.fetched
            .get(&(provider.to_string(), key.to_string()))
            .filter(|e| now - e.at < LEARNED_TTL_SECS)
            .map(|e| e.caps)
    }

    /// Stores (merges) an entry, evicting the oldest one beyond
    /// [`MAX_LEARNED`].
    fn put(&mut self, key: FetchedKey, caps: ModelCapabilities, at: i64) {
        let entry = self.fetched.entry(key.clone()).or_insert(FetchedEntry {
            caps: ModelCapabilities::default(),
            at,
        });
        entry.caps = caps.or(entry.caps);
        entry.at = entry.at.max(at);
        self.dirty.insert(key);
        while self.fetched.len() > MAX_LEARNED {
            let Some(oldest) = self
                .fetched
                .iter()
                .min_by_key(|(_, e)| e.at)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.fetched.remove(&oldest);
            self.dirty.remove(&oldest);
        }
    }
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

fn learned() -> &'static RwLock<Learned> {
    static LEARNED: OnceLock<RwLock<Learned>> = OnceLock::new();
    LEARNED.get_or_init(|| {
        let mut learned = Learned::default();
        merge_pricing_into(&mut learned.pricing, BUILTIN_PRICING_JSON.as_bytes());
        RwLock::new(learned)
    })
}

fn merge_pricing_into(target: &mut HashMap<String, ModelCapabilities>, document: &[u8]) -> usize {
    let Ok(doc) = serde_json::from_slice::<Value>(document) else {
        return 0;
    };
    let mut merged = 0;
    for entry in doc
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = entry.get("modelId").and_then(Value::as_str) else {
            continue;
        };
        let caps = ModelCapabilities::from_value(entry.get("capabilities").unwrap_or(entry));
        if !caps.is_empty() {
            target.insert(table_key(id), caps);
            merged += 1;
        }
    }
    merged
}

/// Merges the capability fields of a pricing document (same format as
/// `resources/model_pricing.json`; fields on the model entry or in its
/// `capabilities` object). Returns the number of models with capabilities.
pub fn merge_pricing_document(document: &[u8]) -> usize {
    let mut learned = learned().write().unwrap_or_else(|e| e.into_inner());
    merge_pricing_into(&mut learned.pricing, document)
}

/// Remembers what a provider's model list reported about `model`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn record_fetched(model: &str, caps: ModelCapabilities) {
    record_fetched_for(None, model, caps);
}

/// Remembers what the model list of `provider` (when known) reported about
/// `model`: under (provider, model) and as the model-only fallback
/// (CCS-1316).
pub fn record_fetched_for(provider: Option<&str>, model: &str, caps: ModelCapabilities) {
    if caps.is_empty() || model.trim().is_empty() {
        return;
    }
    let key = table_key(model);
    let now = now_secs();
    let mut learned = learned().write().unwrap_or_else(|e| e.into_inner());
    if let Some(provider) = provider.map(str::trim).filter(|p| !p.is_empty()) {
        learned.put((provider.to_string(), key.clone()), caps, now);
    }
    learned.put((String::new(), key), caps, now);
}

/// Capabilities of `model` from the model-independent sources (model-list
/// metadata, shipped table, pricing data) — without a provider declaration.
pub fn registry_capabilities(model: &str) -> ModelCapabilities {
    registry_capabilities_for(None, model)
}

/// [`registry_capabilities`] as served by `provider`: what its own model
/// list reported comes first (CCS-1316), then the model-only sources.
pub fn registry_capabilities_for(provider: Option<&str>, model: &str) -> ModelCapabilities {
    let key = table_key(model);
    let now = now_secs();
    let learned = learned().read().unwrap_or_else(|e| e.into_inner());
    let own = provider
        .and_then(|p| learned.fresh(p, &key, now))
        .unwrap_or_default();
    own.or(learned.fresh("", &key, now).unwrap_or_default())
        .or(shipped().get(&key).copied().unwrap_or_default())
        .or(learned.pricing.get(&key).copied().unwrap_or_default())
}

/// Reads the persisted model-list metadata once per process (CCS-1316);
/// entries past [`LEARNED_TTL_SECS`] are skipped. Values recorded since
/// start win over stored ones.
pub fn load_learned(db: &crate::database::Database) {
    {
        let mut learned = learned().write().unwrap_or_else(|e| e.into_inner());
        if learned.loaded {
            return;
        }
        learned.loaded = true;
    }
    merge_stored(db);
}

/// Adds the stored, unexpired entries to memory (entries already in memory
/// win).
fn merge_stored(db: &crate::database::Database) {
    let rows = match db.load_learned_capabilities(now_secs() - LEARNED_TTL_SECS, MAX_LEARNED) {
        Ok(rows) => rows,
        Err(e) => {
            log::warn!("[Capabilities] reading learned capabilities failed: {e}");
            return;
        }
    };
    let mut learned = learned().write().unwrap_or_else(|e| e.into_inner());
    for (provider, model, raw, at) in rows {
        let Ok(caps) = serde_json::from_str::<ModelCapabilities>(&raw) else {
            continue;
        };
        let key = (provider, model);
        if learned.fetched.contains_key(&key) {
            continue;
        }
        learned.fetched.insert(key, FetchedEntry { caps, at });
    }
}

/// Writes the entries changed since the last call and prunes the table
/// (TTL and [`MAX_LEARNED`]).
pub fn persist_learned(db: &crate::database::Database) -> Result<(), crate::error::AppError> {
    let rows: Vec<(String, String, String, i64)> = {
        let mut learned = learned().write().unwrap_or_else(|e| e.into_inner());
        let dirty = std::mem::take(&mut learned.dirty);
        dirty
            .into_iter()
            .filter_map(|key| {
                let entry = learned.fetched.get(&key)?;
                let raw = serde_json::to_string(&entry.caps).ok()?;
                Some((key.0, key.1, raw, entry.at))
            })
            .collect()
    };
    db.store_learned_capabilities(&rows, now_secs() - LEARNED_TTL_SECS, MAX_LEARNED)
}

/// Forgets the in-memory entries of `model` (a simulated restart).
#[cfg(test)]
fn forget_model_for_test(model: &str) {
    let key = table_key(model);
    let mut learned = learned().write().unwrap_or_else(|e| e.into_inner());
    learned.fetched.retain(|(_, m), _| *m != key);
    learned.dirty.retain(|(_, m)| *m != key);
}

/// Capabilities of `model` as served by a provider with `settings`:
/// the provider's declaration first, then the registry.
#[cfg_attr(not(test), allow(dead_code))]
pub fn capabilities_for(settings: &Value, model: &str) -> ModelCapabilities {
    declared_capabilities(settings, model).or(registry_capabilities(model))
}

/// [`capabilities_for`] of provider `provider_id`: its declaration, then
/// what its own model list reported (CCS-1316), then the model-only
/// sources.
pub fn capabilities_for_provider(
    provider_id: &str,
    settings: &Value,
    model: &str,
) -> ModelCapabilities {
    declared_capabilities(settings, model).or(registry_capabilities_for(Some(provider_id), model))
}

/// Image-input capability shared by Codex catalog generation and proxy request
/// rectification.
///
/// `Unknown` is intentionally distinct from `Supported`: callers may choose
/// different execution policies without duplicating the model-name registry.
/// The Codex catalog treats unknown models as image-capable (fail open), while
/// the media rectifier leaves their request bodies untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageInputCapability {
    Supported,
    Unsupported,
    Unknown,
}

/// Resolve image-input capability from an explicit declaration first, then the
/// capability registry when the caller enables registry lookup.
pub(crate) fn resolve_image_input_capability(
    model: &str,
    declared_support: Option<bool>,
    use_confirmed_registry: bool,
) -> ImageInputCapability {
    let support = declared_support.or_else(|| {
        use_confirmed_registry
            .then(|| registry_capabilities(model).image_input)
            .flatten()
    });
    match support {
        Some(true) => ImageInputCapability::Supported,
        Some(false) => ImageInputCapability::Unsupported,
        None => ImageInputCapability::Unknown,
    }
}

/// Resolve a model's image-input capability from the provider settings shapes
/// accepted by the proxy (`modelCatalog.models`, `modelCatalog`, or `models`).
pub(crate) fn image_input_capability_from_settings(
    settings: &Value,
    model: &str,
    use_confirmed_registry: bool,
) -> ImageInputCapability {
    resolve_image_input_capability(
        model,
        declared_capabilities(settings, model).image_input,
        use_confirmed_registry,
    )
}

/// Convert a catalog row's explicit modality list into the shared capability
/// representation, falling back to the registry when omitted.
pub(crate) fn image_input_capability_from_modalities(
    model: &str,
    modalities: Option<&[String]>,
) -> ImageInputCapability {
    let declared_support = modalities.map(|items| {
        items
            .iter()
            .any(|item| item.trim().eq_ignore_ascii_case("image"))
    });
    resolve_image_input_capability(model, declared_support, true)
}

/// Models that CC Switch is willing to advertise to clients as text-only:
/// the registry says they take no image input.
///
/// Matching is exact on the normalized tail and fail-open. A new suffix is
/// not inherited automatically: it remains image-capable until its
/// capability is confirmed, preventing a future `-vision`/`-vl` variant from
/// being blocked by the Codex client before a request can reach the proxy.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn is_confirmed_text_only_model(model: &str) -> bool {
    registry_capabilities(model).image_input == Some(false)
}

/// The provider's declared capabilities of `model`.
fn declared_capabilities(settings: &Value, model: &str) -> ModelCapabilities {
    [
        settings
            .get("modelCatalog")
            .and_then(|catalog| catalog.get("models")),
        settings.get("modelCatalog"),
        settings.get("models"),
    ]
    .into_iter()
    .flatten()
    .filter_map(|value| declared_entry(value, model))
    .fold(ModelCapabilities::default(), |acc, caps| acc.or(caps))
}

fn declared_entry(value: &Value, model: &str) -> Option<ModelCapabilities> {
    if let Some(models) = value.as_array() {
        return models
            .iter()
            .filter(|entry| model_entry_matches(entry, None, model))
            .map(ModelCapabilities::from_value)
            .find(|caps| !caps.is_empty());
    }

    let object = value.as_object()?;
    object
        .iter()
        .filter(|(key, entry)| model_entry_matches(entry, Some(key), model))
        .map(|(_, entry)| ModelCapabilities::from_value(entry))
        .find(|caps| !caps.is_empty())
}

fn explicit_image_support(entry: &Value) -> Option<bool> {
    if let Some(value) = entry
        .get("imageInput")
        .or_else(|| entry.get("supportsImage"))
        .or_else(|| entry.get("supports_image"))
        .or_else(|| entry.get("vision"))
        .and_then(Value::as_bool)
    {
        return Some(value);
    }

    [
        entry.get("input"),
        entry.pointer("/modalities/input"),
        entry.get("input_modalities"),
        entry.get("inputModalities"),
        entry.pointer("/architecture/input_modalities"),
    ]
    .into_iter()
    .flatten()
    .find_map(input_modalities_support_image)
}

fn input_modalities_support_image(value: &Value) -> Option<bool> {
    let modalities = value.as_array()?;
    Some(modalities.iter().any(|item| {
        item.as_str()
            .map(str::trim)
            .is_some_and(|item| item.eq_ignore_ascii_case("image"))
    }))
}

fn model_entry_matches(entry: &Value, key: Option<&str>, model: &str) -> bool {
    key.is_some_and(|key| model_ids_match(key, model))
        || ["model", "id", "name"]
            .into_iter()
            .filter_map(|field| entry.get(field).and_then(Value::as_str))
            .any(|candidate| model_ids_match(candidate, model))
}

fn model_ids_match(candidate: &str, model: &str) -> bool {
    crate::model_id::same_model(candidate, model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gpt_and_unknown_models_remain_unknown_without_declarations() {
        for model in ["gpt-5.4", "gpt-5.5", "gpt-5.6-sol", "custom-alias"] {
            assert_eq!(
                resolve_image_input_capability(model, None, true),
                ImageInputCapability::Unknown,
                "{model} must fail open"
            );
        }
    }

    #[test]
    fn confirmed_text_only_registry_normalizes_namespaces_and_context_markers() {
        assert!(is_confirmed_text_only_model("deepseek/deepseek-v4-pro"));
        assert!(is_confirmed_text_only_model("GLM-5.2[1M]"));
        assert!(is_confirmed_text_only_model("qwen/qwen3-coder-plus"));
        assert!(is_confirmed_text_only_model(
            "Qwen/Qwen3-Coder-480B-A35B-Instruct"
        ));
        assert!(is_confirmed_text_only_model("MiniMax-M2.7-Highspeed"));
        assert!(is_confirmed_text_only_model("step-3.5-flash-2603"));
        assert!(!is_confirmed_text_only_model("glm-5.2v"));
    }

    #[test]
    fn unconfirmed_family_suffixes_fail_open() {
        for model in [
            "minimax-m2.7-vision",
            "qwen3-coder-ultra",
            "qwen3-coder-vl",
            "step-3.5-flash-vision",
        ] {
            assert!(
                !is_confirmed_text_only_model(model),
                "unconfirmed variant {model} must not be hard-gated"
            );
        }
    }

    #[test]
    fn explicit_capability_overrides_the_registry() {
        assert_eq!(
            resolve_image_input_capability("deepseek-v4-pro", Some(true), true),
            ImageInputCapability::Supported
        );
        assert_eq!(
            resolve_image_input_capability("gpt-5.4", Some(false), true),
            ImageInputCapability::Unsupported
        );
    }

    #[test]
    fn provider_settings_support_multiple_capability_shapes() {
        let settings = json!({
            "modelCatalog": {
                "models": [
                    { "model": "vision", "modalities": { "input": ["text", "image"] } },
                    { "model": "text", "inputModalities": ["text"] }
                ]
            }
        });

        assert_eq!(
            image_input_capability_from_settings(&settings, "vision", true),
            ImageInputCapability::Supported
        );
        assert_eq!(
            image_input_capability_from_settings(&settings, "text", true),
            ImageInputCapability::Unsupported
        );
    }

    #[test]
    fn shipped_table_parses_and_keeps_the_text_only_registry() {
        let table = shipped();
        assert!(table.len() >= 27, "shipped table loaded");
        assert_eq!(table["deepseek-chat"].context_window, Some(128_000));
        assert!(table.values().all(|caps| !caps.is_empty()));
    }

    #[test]
    fn provider_declaration_wins_over_the_registry_field_by_field() {
        let settings = json!({
            "models": {
                "deepseek-chat": { "contextWindow": 64000, "maxOutput": 8000 }
            }
        });
        let caps = capabilities_for(&settings, "deepseek-chat");
        assert_eq!(caps.context_window, Some(64_000));
        assert_eq!(caps.max_output, Some(8_000));
        // Not declared: from the shipped table.
        assert_eq!(caps.image_input, Some(false));
        assert_eq!(caps.tools, Some(true));
        assert!(capabilities_for(&json!({}), "unknown-model-x").is_empty());
    }

    #[test]
    fn model_list_metadata_is_understood_and_recorded() {
        let openrouter = json!({
            "id": "vendor/fetched-model-q",
            "context_length": 32768,
            "architecture": { "input_modalities": ["text"] },
            "top_provider": { "max_completion_tokens": 4096 },
            "supported_parameters": ["temperature", "tools"]
        });
        let caps = ModelCapabilities::from_value(&openrouter);
        assert_eq!(
            caps,
            ModelCapabilities {
                image_input: Some(false),
                context_window: Some(32_768),
                max_output: Some(4_096),
                tools: Some(true),
                reasoning: Some(false),
            }
        );
        let gemini = json!({ "inputTokenLimit": 1000, "outputTokenLimit": 10 });
        assert_eq!(
            ModelCapabilities::from_value(&gemini).context_window,
            Some(1000)
        );

        record_fetched("vendor/fetched-model-q", caps);
        assert_eq!(
            registry_capabilities("fetched-model-q").context_window,
            Some(32_768)
        );
    }

    /// CCS-1316 AC: one model id with different windows on two providers
    /// resolves per provider (the model-only fallback serves the rest), and
    /// the values survive a restart through the table.
    #[test]
    fn capabilities_are_learned_per_provider_and_persisted() {
        let db = crate::database::Database::memory().unwrap();
        let window = |w: u64| ModelCapabilities {
            context_window: Some(w),
            ..Default::default()
        };
        record_fetched_for(Some("gw-a"), "shared-model-1316", window(32_000));
        record_fetched_for(Some("gw-b"), "shared-model-1316", window(200_000));
        let of = |p: Option<&str>| registry_capabilities_for(p, "shared-model-1316").context_window;
        assert_eq!(of(Some("gw-a")), Some(32_000));
        assert_eq!(of(Some("gw-b")), Some(200_000));
        assert!(of(None).is_some(), "model-only fallback");
        assert_eq!(of(Some("gw-c")), of(None));
        persist_learned(&db).unwrap();

        // A restart: memory is empty until the table is read.
        forget_model_for_test("shared-model-1316");
        assert_eq!(of(Some("gw-a")), None);
        merge_stored(&db);
        assert_eq!(of(Some("gw-a")), Some(32_000));
        assert_eq!(of(Some("gw-b")), Some(200_000));

        // Expired rows are neither loaded nor kept.
        db.store_learned_capabilities(
            &[(
                "gw-old".into(),
                table_key("shared-model-1316"),
                serde_json::to_string(&window(1)).unwrap(),
                now_secs() - LEARNED_TTL_SECS - 10,
            )],
            now_secs() - LEARNED_TTL_SECS,
            MAX_LEARNED,
        )
        .unwrap();
        forget_model_for_test("shared-model-1316");
        merge_stored(&db);
        assert_eq!(of(Some("gw-old")), of(None));
        assert_eq!(of(None), Some(200_000), "the newest report is the fallback");
        forget_model_for_test("shared-model-1316");
    }

    #[test]
    fn learned_entries_are_capped() {
        let mut learned = Learned::default();
        for i in 0..(MAX_LEARNED + 10) {
            learned.put(
                ("p".into(), format!("m{i}")),
                ModelCapabilities {
                    tools: Some(true),
                    ..Default::default()
                },
                i as i64,
            );
        }
        assert_eq!(learned.fetched.len(), MAX_LEARNED);
        assert!(!learned
            .fetched
            .contains_key(&("p".to_string(), "m0".to_string())));
        assert!(learned
            .fetched
            .contains_key(&("p".to_string(), format!("m{}", MAX_LEARNED + 9))));
    }

    #[test]
    fn pricing_documents_add_capabilities() {
        let doc = json!({
            "seedVersion": 99,
            "models": [
                { "modelId": "priced-model-z", "input": "1", "output": "2",
                  "capabilities": { "contextWindow": 2048, "imageInput": true } },
                { "modelId": "priced-model-plain", "input": "1", "output": "2" }
            ]
        });
        assert_eq!(merge_pricing_document(doc.to_string().as_bytes()), 1);
        let caps = registry_capabilities("priced-model-z");
        assert_eq!(caps.context_window, Some(2048));
        assert_eq!(caps.image_input, Some(true));
        assert!(registry_capabilities("priced-model-plain").is_empty());
    }
}
