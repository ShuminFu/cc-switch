//! Passthrough routes for additive and declarative apps (RT-01, RT-02, CA-18,
//! ADR-0020).
//!
//! OpenCode, OpenClaw and Hermes keep several providers in their config at
//! once, and declarative apps (Qwen Code, ...) have no `AppType`. Their
//! requests reach the proxy on routes that carry the app and the provider id:
//!
//! * `/<opencode|openclaw|hermes>/<provider-id>/<rest>`
//! * `/x/<app-id>/<provider-id>/<rest>` (declarative apps)
//!
//! The rest of the path is appended to the provider's real base URL, so the
//! proxy forwards exactly what the client would have sent without it, with the
//! provider's own credentials and protocol (no bridge). Usage is logged under
//! the app's id; budgets, limits, breakers and the inspector apply. An optional
//! per-provider fallback list (RT-02) is tried behind the provider, only
//! between providers of the same protocol.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::provider::{Provider, ProviderMeta};
use crate::proxy::error::ErrorProtocol;
use crate::proxy::handler_config::{
    UsageParserConfig, CLAUDE_PARSER_CONFIG, CODEX_PARSER_CONFIG, GEMINI_PARSER_CONFIG,
    OPENAI_PARSER_CONFIG,
};

/// Wire protocol a passthrough provider speaks.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Protocol {
    /// Anthropic Messages.
    Anthropic,
    /// OpenAI Chat Completions / Responses.
    Openai,
    /// Google Gemini `generateContent`.
    Gemini,
}

impl Protocol {
    /// The app type whose adapter speaks this protocol to the upstream. The
    /// OpenAI path uses an additive app type: Codex-only behaviour (Responses
    /// bridges, official-login passthrough) never applies to it.
    pub fn forward_app(self) -> AppType {
        match self {
            Protocol::Anthropic => AppType::Claude,
            Protocol::Openai => AppType::OpenCode,
            Protocol::Gemini => AppType::Gemini,
        }
    }

    /// Usage parser for a request to `path` (Responses vs. Chat for OpenAI).
    pub fn parser(self, path: &str) -> &'static UsageParserConfig {
        match self {
            Protocol::Anthropic => &CLAUDE_PARSER_CONFIG,
            Protocol::Gemini => &GEMINI_PARSER_CONFIG,
            Protocol::Openai if path.contains("responses") => &CODEX_PARSER_CONFIG,
            Protocol::Openai => &OPENAI_PARSER_CONFIG,
        }
    }

    pub fn error_protocol(self) -> ErrorProtocol {
        match self {
            Protocol::Anthropic => ErrorProtocol::Anthropic,
            Protocol::Openai => ErrorProtocol::OpenAi,
            Protocol::Gemini => ErrorProtocol::Gemini,
        }
    }
}

/// Where a provider's requests really go.
#[derive(Debug, Clone, PartialEq)]
pub struct Upstream {
    pub protocol: Protocol,
    /// Base URL the client would use without the proxy (no trailing `/`).
    pub base_url: String,
    pub api_key: Option<String>,
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = v;
    for seg in path {
        cur = cur.get(seg)?;
    }
    cur.as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// OpenCode resolves `{env:NAME}` in option values.
fn resolve_env_ref(raw: &str) -> String {
    match raw
        .strip_prefix("{env:")
        .and_then(|rest| rest.strip_suffix('}'))
    {
        Some(name) => std::env::var(name.trim()).unwrap_or_default(),
        None => raw.to_string(),
    }
}

/// The key path of the base URL inside an additive provider's live entry.
pub fn base_url_key(app: &AppType) -> Option<&'static [&'static str]> {
    match app {
        AppType::OpenCode => Some(&["options", "baseURL"]),
        AppType::OpenClaw => Some(&["baseUrl"]),
        AppType::Hermes => Some(&["base_url"]),
        _ => None,
    }
}

/// Default base URL of an OpenCode AI SDK package (used when `baseURL` is
/// not set; the SDK appends `/messages`, `/chat/completions`, ...).
fn opencode_default_base(npm: Option<&str>) -> Option<&'static str> {
    match npm {
        Some("@ai-sdk/anthropic") => Some("https://api.anthropic.com/v1"),
        Some("@ai-sdk/google") => Some("https://generativelanguage.googleapis.com/v1beta"),
        Some("@ai-sdk/openai") => Some("https://api.openai.com/v1"),
        _ => None,
    }
}

/// Protocol of an additive provider's settings.
pub fn additive_protocol(app: &AppType, settings: &Value) -> Option<Protocol> {
    match app {
        AppType::OpenCode => Some(match str_at(settings, &["npm"]) {
            Some("@ai-sdk/anthropic") => Protocol::Anthropic,
            Some("@ai-sdk/google") => Protocol::Gemini,
            _ => Protocol::Openai,
        }),
        AppType::OpenClaw => Some(match str_at(settings, &["api"]) {
            Some("anthropic-messages") => Protocol::Anthropic,
            Some("google-generative-ai") => Protocol::Gemini,
            _ => Protocol::Openai,
        }),
        AppType::Hermes => Some(match str_at(settings, &["api_mode"]) {
            Some("anthropic_messages") => Protocol::Anthropic,
            _ => Protocol::Openai,
        }),
        _ => None,
    }
}

/// Upstream of an additive app's provider (`None`: not an additive app or
/// no base URL).
pub fn additive_upstream(app: &AppType, settings: &Value) -> Option<Upstream> {
    let protocol = additive_protocol(app, settings)?;
    let (base, key) = match app {
        AppType::OpenCode => (
            str_at(settings, &["options", "baseURL"])
                .map(resolve_env_ref)
                .or_else(|| opencode_default_base(str_at(settings, &["npm"])).map(str::to_string)),
            str_at(settings, &["options", "apiKey"]).map(resolve_env_ref),
        ),
        AppType::OpenClaw => (
            str_at(settings, &["baseUrl"]).map(str::to_string),
            str_at(settings, &["apiKey"]).map(str::to_string),
        ),
        AppType::Hermes => (
            str_at(settings, &["base_url"]).map(str::to_string),
            str_at(settings, &["api_key"]).map(str::to_string),
        ),
        _ => (None, None),
    };
    let base = base.filter(|b| !b.is_empty() && !is_passthrough_url(b))?;
    Some(Upstream {
        protocol,
        base_url: base.trim_end_matches('/').to_string(),
        api_key: key.filter(|k| !k.is_empty()),
    })
}

/// Upstream of a declarative app's provider (CA-18): the spec's `proxy`
/// section names the protocol and the field holding the base URL.
pub fn declarative_upstream(
    spec: &crate::services::declarative_apps::AppSpec,
    values: &BTreeMap<String, String>,
) -> Option<Upstream> {
    let proxy = spec.proxy.as_ref()?;
    let base = values
        .get(&proxy.base_url_field)
        .map(|v| v.trim())
        .filter(|v| !v.is_empty() && !is_passthrough_url(v))?;
    Some(Upstream {
        protocol: proxy.protocol,
        base_url: base.trim_end_matches('/').to_string(),
        api_key: values
            .get("apiKey")
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty()),
    })
}

/// A provider the forwarder can send: the original's id and name (breakers,
/// usage rows and budgets use them), settings in the shape of the protocol's
/// adapter, and the full upstream URL (`isFullUrl`) so the client's path is
/// kept verbatim. Only the meta fields that matter for cost, limits and the
/// transport are carried over.
pub fn synthetic_provider(
    original: &Provider,
    upstream: &Upstream,
    rest: &str,
    key: Option<&str>,
) -> Provider {
    let url = format!(
        "{}/{}",
        upstream.base_url.trim_end_matches('/'),
        rest.trim_start_matches('/')
    );
    let key = key.unwrap_or_default();
    let settings = match upstream.protocol {
        Protocol::Anthropic => serde_json::json!({
            "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_API_KEY": key }
        }),
        Protocol::Gemini => serde_json::json!({
            "env": { "GOOGLE_GEMINI_BASE_URL": url, "GEMINI_API_KEY": key }
        }),
        Protocol::Openai => serde_json::json!({ "base_url": url, "apiKey": key }),
    };
    let meta = original.meta.as_ref();
    let carried = |f: fn(&ProviderMeta) -> Option<String>| meta.and_then(f);
    let mut p = Provider::with_id(
        original.id.clone(),
        original.name.clone(),
        settings,
        original.website_url.clone(),
    );
    p.meta = Some(ProviderMeta {
        is_full_url: Some(true),
        cost_multiplier: carried(|m| m.cost_multiplier.clone()),
        pricing_model_source: carried(|m| m.pricing_model_source.clone()),
        limit_daily_usd: carried(|m| m.limit_daily_usd.clone()),
        limit_monthly_usd: carried(|m| m.limit_monthly_usd.clone()),
        outbound_proxy: carried(|m| m.outbound_proxy.clone()),
        ca_bundle: carried(|m| m.ca_bundle.clone()),
        custom_user_agent: carried(|m| m.custom_user_agent.clone()),
        context_window: meta.and_then(|m| m.context_window),
        ..Default::default()
    });
    p
}

/// A `&'static str` for a validated app id (usage rows and breakers key on
/// `&'static str`). The set of ids is small and bounded by the app specs.
pub fn intern(id: &str) -> &'static str {
    static IDS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut ids = IDS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(found) = ids.get(id) {
        return found;
    }
    let leaked: &'static str = Box::leak(id.to_string().into_boxed_str());
    ids.insert(leaked);
    leaked
}

// ---------------------------------------------------------------------------
// Settings (`proxy_passthrough.<app>`)
// ---------------------------------------------------------------------------

/// Per-provider passthrough settings of an additive app.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PassthroughEntry {
    /// Rewrite this provider's base URL to the proxy while it runs.
    #[serde(default)]
    pub takeover: bool,
    /// Providers (same app, same protocol) tried after this one (RT-02).
    #[serde(default)]
    pub fallbacks: Vec<String>,
}

/// Passthrough settings of one app.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PassthroughSettings {
    /// Additive apps: settings per provider id.
    #[serde(default)]
    pub providers: BTreeMap<String, PassthroughEntry>,
    /// Declarative apps: route the current provider through the proxy.
    #[serde(default)]
    pub takeover: bool,
}

impl PassthroughSettings {
    pub fn setting_key(app: &str) -> String {
        format!("proxy_passthrough.{app}")
    }

    pub fn load(db: &Database, app: &str) -> Self {
        db.get_setting(&Self::setting_key(app))
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, db: &Database, app: &str) -> Result<(), AppError> {
        let text =
            serde_json::to_string(self).map_err(|source| AppError::JsonSerialize { source })?;
        db.set_setting(&Self::setting_key(app), &text)
    }

    /// Provider ids whose base URL is rewritten.
    pub fn takeover_ids(&self) -> Vec<String> {
        self.providers
            .iter()
            .filter(|(_, e)| e.takeover)
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn fallbacks_of(&self, provider_id: &str) -> &[String] {
        self.providers
            .get(provider_id)
            .map(|e| e.fallbacks.as_slice())
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Route URLs and the active-rewrite registry
// ---------------------------------------------------------------------------

/// Percent-encode a provider id for one path segment.
fn encode_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Route prefix for `app` (`opencode`, or `x/<id>` for a declarative app).
pub fn route_prefix(app: &str) -> String {
    if matches!(
        crate::app_adapter::resolve_app_id(app),
        Some(AppType::OpenCode | AppType::OpenClaw | AppType::Hermes)
    ) {
        app.to_string()
    } else {
        format!("x/{app}")
    }
}

/// The URL written into the app's config for `provider_id`.
pub fn route_url(origin: &str, app: &str, provider_id: &str) -> String {
    format!(
        "{}/{}/{}",
        origin.trim_end_matches('/'),
        route_prefix(app),
        encode_segment(provider_id)
    )
}

/// Whether `url` is one of our passthrough URLs (never an upstream).
pub fn is_passthrough_url(url: &str) -> bool {
    let url = url.trim();
    let local = ["http://127.0.0.1", "http://localhost", "http://[::1]"]
        .iter()
        .any(|p| url.starts_with(p));
    local
        && ["/opencode/", "/openclaw/", "/hermes/", "/x/"]
            .iter()
            .any(|seg| url.contains(seg))
}

#[derive(Debug, Clone)]
struct ActiveRewrite {
    origin: String,
    /// Additive apps: rewritten provider ids. Declarative apps: empty (the
    /// current provider, whichever it is).
    providers: HashSet<String>,
}

fn active() -> &'static Mutex<HashMap<String, ActiveRewrite>> {
    static ACTIVE: OnceLock<Mutex<HashMap<String, ActiveRewrite>>> = OnceLock::new();
    ACTIVE.get_or_init(Default::default)
}

/// Record that `app`'s live config points at the proxy at `origin`.
pub fn set_active(app: &str, origin: &str, providers: impl IntoIterator<Item = String>) {
    active().lock().unwrap_or_else(|e| e.into_inner()).insert(
        app.to_string(),
        ActiveRewrite {
            origin: origin.to_string(),
            providers: providers.into_iter().collect(),
        },
    );
}

pub fn clear_active(app: &str) {
    active()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(app);
}

/// The proxy URL a live writer must use for an additive provider whose
/// base URL is taken over, so editing it in CC Switch keeps the takeover.
pub fn active_url_for_provider(app: &str, provider_id: &str) -> Option<String> {
    let map = active().lock().unwrap_or_else(|e| e.into_inner());
    let a = map.get(app)?;
    a.providers
        .contains(provider_id)
        .then(|| route_url(&a.origin, app, provider_id))
}

/// The proxy URL for a declarative app's provider while the app is taken over.
pub fn active_url_for_app(app: &str, provider_id: &str) -> Option<String> {
    let map = active().lock().unwrap_or_else(|e| e.into_inner());
    map.get(app).map(|a| route_url(&a.origin, app, provider_id))
}

/// Return `settings` with the base URL replaced by `url` (additive apps).
pub fn with_base_url(app: &AppType, settings: &Value, url: Option<&str>) -> Value {
    let mut out = settings.clone();
    let Some(path) = base_url_key(app) else {
        return out;
    };
    set_path(&mut out, path, url);
    out
}

/// A provider read back from a taken-over live config keeps its real base
/// URL (`stored`, from the database): the proxy route never leaks into the
/// database through live imports.
pub fn unmask_live(app: &AppType, live: Value, stored: &Value) -> Value {
    let Some(path) = base_url_key(app) else {
        return live;
    };
    match get_path(&live, path) {
        Some(url) if is_passthrough_url(&url) => {
            with_base_url(app, &live, get_path(stored, path).as_deref())
        }
        _ => live,
    }
}

/// Set (or remove, with `None`) a nested string key.
pub fn set_path(target: &mut Value, path: &[&str], value: Option<&str>) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut cur = target;
    for seg in parents {
        if !cur.is_object() {
            *cur = Value::Object(Default::default());
        }
        let obj = cur.as_object_mut().expect("object");
        cur = obj
            .entry(seg.to_string())
            .or_insert_with(|| Value::Object(Default::default()));
    }
    if !cur.is_object() {
        *cur = Value::Object(Default::default());
    }
    let obj = cur.as_object_mut().expect("object");
    match value {
        Some(v) => {
            obj.insert(last.to_string(), Value::String(v.to_string()));
        }
        None => {
            obj.remove(*last);
        }
    }
}

/// Read a nested string key.
pub fn get_path(value: &Value, path: &[&str]) -> Option<String> {
    let mut cur = value;
    for seg in path {
        cur = cur.get(seg)?;
    }
    cur.as_str().map(str::to_string)
}

#[cfg(test)]
mod tests;
