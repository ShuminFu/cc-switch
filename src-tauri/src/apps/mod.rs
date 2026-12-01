//! REF-01: the list of apps CC Switch manages, and everything that is
//! generated from it.
//!
//! [`for_each_app!`] is the single place an app is registered: one line
//! `Variant => module`. Everything per-app lives in `apps/<module>.rs` as one
//! [`AppEntry`] (`ENTRY`): ids, names and aliases, capability flags, config
//! paths, prompt file, MCP projection, proxy profile, deep-link and usage
//! credential shapes, tray section, plus the per-app trait implementations
//! (`AppLive`, `TakeoverLive`, `AdditiveLive`) it points at.
//!
//! From that list this module generates the `AppType` enum (its string,
//! display and parsing tables come from the entries), the `mod` declarations
//! of the per-app modules, and every "one field per app" data structure
//! (`McpApps`, `SkillApps`, `PromptRoot`, `VisibleApps`, ...; see
//! [`per_app_struct!`]). Generic code asks `AppType::entry()` /
//! `services::app_registry` and never names an app; the guard test in
//! `services/app_registry.rs` enforces that.

use std::path::PathBuf;

use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;
use crate::provider::Provider;

/// Calls `$callback! { [args] Variant => module, ... }` with every registered
/// app, in display order. **Adding an app = one line here plus
/// `apps/<module>.rs`** (see CONTRIBUTING.md).
macro_rules! for_each_app {
    ($($callback:ident)::+ $(, $($args:tt)*)?) => {
        $($callback)::+! {
            [$($($args)*)?]
            Claude => claude,
            ClaudeDesktop => claude_desktop,
            Codex => codex,
            Gemini => gemini,
            GrokBuild => grokbuild,
            OpenCode => opencode,
            OpenClaw => openclaw,
            Hermes => hermes,
        }
    };
}
pub(crate) use for_each_app;

macro_rules! define_apps {
    ([] $($variant:ident => $module:ident,)*) => {
        $(pub(crate) mod $module;)*

        /// 应用类型 (generated from [`for_each_app!`]).
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub enum AppType {
            $($variant,)*
        }

        impl AppType {
            /// Every app, in registry order.
            pub(crate) const ALL: &'static [AppType] = &[$(AppType::$variant,)*];

            /// The app's registry entry (all of its per-app facts).
            pub(crate) fn entry(&self) -> &'static AppEntry {
                match self {
                    $(AppType::$variant => &$module::ENTRY,)*
                }
            }

            /// Rust field / module name of the app (`claude_desktop`, `grokbuild`, ...).
            pub(crate) fn field_name(&self) -> &'static str {
                match self {
                    $(AppType::$variant => stringify!($module),)*
                }
            }
        }
    };
}
for_each_app!(define_apps);

/// Generates a struct with one `pub <module>: T` field per registered app,
/// plus [`PerApp`] (slot lookup by `AppType`). Serde and `Default` are
/// implemented by the caller (usually with [`serialize_slots`] /
/// [`deserialize_slots`]), because which apps a structure carries and how
/// they are keyed is a per-structure decision taken from the entries.
macro_rules! per_app_struct {
    ($(#[$meta:meta])* $vis:vis struct $name:ident { $($fixed:tt)* } per_app $ty:ty;) => {
        $crate::apps::for_each_app!(
            $crate::apps::per_app_struct_impl,
            $(#[$meta])* $vis struct $name { $($fixed)* } per_app $ty;
        );
    };
    ($(#[$meta:meta])* $vis:vis struct $name:ident($ty:ty);) => {
        $crate::apps::per_app_struct!($(#[$meta])* $vis struct $name {} per_app $ty;);
    };
}
pub(crate) use per_app_struct;

macro_rules! per_app_struct_impl {
    ([$(#[$meta:meta])* $vis:vis struct $name:ident { $($fixed:tt)* } per_app $ty:ty;]
     $($variant:ident => $module:ident,)*) => {
        $(#[$meta])*
        $vis struct $name {
            $($fixed)*
            $(pub $module: $ty,)*
        }

        impl $crate::apps::PerApp for $name {
            type Slot = $ty;

            fn slot(&self, app: &$crate::apps::AppType) -> &$ty {
                match app {
                    $($crate::apps::AppType::$variant => &self.$module,)*
                }
            }

            fn slot_mut(&mut self, app: &$crate::apps::AppType) -> &mut $ty {
                match app {
                    $($crate::apps::AppType::$variant => &mut self.$module,)*
                }
            }
        }
    };
}
pub(crate) use per_app_struct_impl;

/// A structure with one slot per registered app (see [`per_app_struct!`]).
pub(crate) trait PerApp {
    type Slot;
    fn slot(&self, app: &AppType) -> &Self::Slot;
    fn slot_mut(&mut self, app: &AppType) -> &mut Self::Slot;
}

impl AppType {
    pub fn as_str(&self) -> &str {
        self.entry().id
    }

    /// Human-readable name used in logs and the tray ("Grok Build").
    pub(crate) fn display_name(&self) -> &'static str {
        self.entry().display_name
    }

    /// Check if this app uses additive mode
    ///
    /// - Switch mode (false): Only the current provider is written to live config (Claude, Codex, Gemini)
    /// - Additive mode (true): All providers are written to live config (OpenCode, OpenClaw, Hermes)
    pub fn is_additive_mode(&self) -> bool {
        self.entry().additive.is_some()
    }

    /// Return an iterator over all app types
    pub fn all() -> impl Iterator<Item = AppType> {
        Self::ALL.iter().cloned()
    }

    /// Exact names accepted when deserializing: the id, the field name and
    /// its camelCase form (`claude-desktop`, `claude_desktop`, `claudeDesktop`).
    pub(crate) fn serde_names(&self) -> [String; 3] {
        let field = self.field_name();
        [
            self.as_str().to_string(),
            field.to_string(),
            camel_case(field),
        ]
    }

    /// Find the app whose id or serde name is exactly `name`.
    pub(crate) fn from_serde_name(name: &str) -> Option<AppType> {
        Self::all().find(|app| app.serde_names().iter().any(|n| n == name))
    }
}

/// `claude_desktop` → `claudeDesktop`.
pub(crate) fn camel_case(snake: &str) -> String {
    let pascal = pascal_case(snake);
    let mut chars = pascal.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `claude_desktop` → `ClaudeDesktop`.
pub(crate) fn pascal_case(snake: &str) -> String {
    snake
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect()
}

impl std::str::FromStr for AppType {
    type Err = AppError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let normalized = s.trim().to_lowercase();
        Self::all()
            .find(|app| {
                let field = app.field_name();
                normalized == app.as_str()
                    || normalized == field
                    || normalized == field.replace('_', "")
                    || app.entry().parse_aliases.contains(&normalized.as_str())
            })
            .ok_or_else(|| {
                let other = normalized.as_str();
                AppError::localized("unsupported_app", crate::tr!("app.unsupportedId", other))
            })
    }
}

impl Serialize for AppType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AppType {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct AppTypeVisitor;
        impl Visitor<'_> for AppTypeVisitor {
            type Value = AppType;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an app id")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<AppType, E> {
                AppType::from_serde_name(v).ok_or_else(|| {
                    let ids: Vec<&'static str> = AppType::all().map(|a| a.entry().id).collect();
                    E::unknown_variant(v, Box::leak(ids.into_boxed_slice()))
                })
            }
        }
        deserializer.deserialize_str(AppTypeVisitor)
    }
}

// ── The per-app registry entry ──────────────────────────────────────────

/// Which upstream protocol family the proxy speaks for an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApiFamily {
    /// Anthropic Messages (Claude adapter).
    Anthropic,
    /// OpenAI Responses / Chat (Codex adapter).
    OpenAi,
    /// Google Gemini (Gemini adapter).
    Gemini,
}

/// App-specific request-model mapping (see [`ProxyProfile::map_request_model`]).
pub(crate) type RequestModelMapper = fn(Value, &Provider) -> Result<Value, AppError>;

/// How the local proxy treats requests of an app.
#[derive(Clone, Copy)]
pub(crate) struct ProxyProfile {
    pub api_family: ApiFamily,
    /// The client speaks the Codex Responses API (Responses → Chat /
    /// Anthropic bridging and media prevention apply).
    pub codex_responses: bool,
    /// The built-in official provider forwards the client's own login
    /// (and may therefore be selected during takeover).
    pub official_auth_passthrough: bool,
    /// The client sends a stable model profile; route to the provider's real
    /// upstream model first.
    pub pins_upstream_model: bool,
    /// App-specific request-model mapping replacing the generic model mapper.
    pub map_request_model: Option<RequestModelMapper>,
    /// REF-21: the client reports `input_tokens` including cache reads
    /// (cost and usage rows subtract them); otherwise input is fresh only.
    pub input_includes_cache_read: bool,
    /// REF-21: the app's own session logs omit cache-creation tokens, so a
    /// proxy row may match a session row whose cache creation is zero.
    pub session_logs_omit_cache_creation: bool,
    /// REF-21: the app whose global pricing defaults (multiplier, pricing
    /// source) apply, by app id; `None` = its own.
    pub pricing_defaults_from: Option<&'static str>,
}

impl ProxyProfile {
    pub(crate) const fn new(api_family: ApiFamily) -> Self {
        Self {
            api_family,
            codex_responses: false,
            official_auth_passthrough: false,
            pins_upstream_model: false,
            map_request_model: None,
            input_includes_cache_read: false,
            session_logs_omit_cache_creation: false,
            pricing_defaults_from: None,
        }
    }
}

/// REF-21: the proxy / usage profile of the app with this exact id (`None`
/// for an unknown id).
pub(crate) fn proxy_profile(app_id: &str) -> Option<&'static ProxyProfile> {
    AppType::all()
        .find(|app| app.as_str() == app_id)
        .map(|app| &app.entry().proxy)
}

/// REF-21: whether usage of `app_id` reports input tokens including cache reads.
pub(crate) fn input_includes_cache_read(app_id: &str) -> bool {
    proxy_profile(app_id).is_some_and(|p| p.input_includes_cache_read)
}

/// REF-21: the app id whose global pricing defaults apply to `app_id`.
pub(crate) fn pricing_defaults_app(app_id: &str) -> &str {
    proxy_profile(app_id)
        .and_then(|p| p.pricing_defaults_from)
        .unwrap_or(app_id)
}

/// Environment variables "open terminal" derives from a provider's settings.
#[derive(Clone, Copy)]
pub(crate) struct TerminalEnv {
    /// `env` key holding the base URL (exported again explicitly).
    pub base_url_env: Option<&'static str>,
    /// Top-level settings field exported as an env var: `(field, ENV_NAME)`.
    pub key_field: Option<(&'static str, &'static str)>,
}

impl TerminalEnv {
    pub(crate) const NONE: TerminalEnv = TerminalEnv {
        base_url_env: None,
        key_field: None,
    };
}

/// Everything CC Switch knows about one app. Each `apps/<module>.rs` defines
/// one `pub(crate) static ENTRY: AppEntry`.
pub(crate) struct AppEntry {
    pub app: AppType,
    /// Stable id: config.json / DB key, serde name, `AppType::as_str()`.
    pub id: &'static str,
    /// Human-readable name for logs and the tray.
    pub display_name: &'static str,
    /// Extra lowercase spellings accepted by `AppType::from_str`.
    pub parse_aliases: &'static [&'static str],
    /// Shown on the main page until the user hides it.
    pub visible_by_default: bool,
    /// Has a slot in the legacy `config.json` `common_config_snippets`.
    pub legacy_snippet: bool,
    /// Providers may carry the legacy "common config" flag that is migrated
    /// once at startup / when the snippet changes.
    pub legacy_common_config_usage: bool,
    /// Shareable live changes are synced back into the common-config snippet
    /// before switching away from a provider.
    pub syncs_common_config_from_live: bool,

    /// Snapshot read / write, common config and per-app provider hooks.
    pub live: &'static dyn crate::services::provider::live::registry::AppLive,
    /// Proxy takeover; `None` when the proxy cannot take the app over.
    pub takeover: Option<&'static dyn crate::services::proxy::app_live::TakeoverLive>,
    /// Additive mode (several providers coexist in the live config).
    pub additive: Option<&'static dyn crate::services::provider::live::AdditiveLive>,
    /// MCP projection; `None` when CC Switch does not manage its MCP servers.
    pub mcp: Option<crate::services::app_registry::McpProjection>,
    /// Skills are installed for this app (has a `SkillApps` flag).
    pub skills: bool,
    /// Skill files are synced into [`Self::skills_dir`].
    pub syncs_skill_files: bool,
    /// Prompt file (CLAUDE.md / AGENTS.md / ...); `None` = no prompt support.
    pub prompt_file: Option<fn() -> Result<PathBuf, AppError>>,
    /// Configuration directory and live config files.
    pub paths: fn() -> Result<crate::services::app_registry::LivePaths, AppError>,
    /// Directory skills are installed into (honours the settings override).
    pub skills_dir: fn() -> PathBuf,
    /// Base URL probed by the reachability check.
    pub base_url: fn(&Provider) -> Result<String, AppError>,
    /// `(base_url, api_key)` for usage queries, from the stored settings.
    pub usage_credentials: fn(&Value) -> (String, String),
    /// Local proxy behaviour.
    pub proxy: ProxyProfile,
    /// Deep-link import: provider `settings_config` built from the request.
    pub deeplink_settings: fn(&crate::deeplink::DeepLinkImportRequest) -> Value,
    /// Deep-link import: adjust the provider meta (e.g. Claude Desktop mode).
    pub deeplink_meta: Option<fn(&mut Option<crate::provider::ProviderMeta>)>,
    /// "Open terminal" environment.
    pub terminal_env: TerminalEnv,
    /// Tray menu section; `None` = no provider switching from the tray.
    pub tray: Option<&'static crate::tray::TrayAppSection>,
    /// How the health check (FEAT-08) reads this app's live files.
    pub doctor: DoctorProfile,
    /// REF-21: session browser hooks; `None` = sessions are not listed.
    pub sessions: Option<SessionHooks>,
    /// REF-21: official subscription quota query; `None` = not supported.
    pub subscription_quota: Option<SubscriptionQuotaFn>,
    /// REF-21: environment variable name fragments that conflict with the
    /// app's provider settings (`ANTHROPIC`, `OPENAI`, ...).
    pub env_conflict_keywords: &'static [&'static str],
    /// REF-21: deep-link import merges a `config` file payload into the request.
    pub deeplink_merge: Option<DeepLinkMergeFn>,
}

/// Merges a deep-link `config` payload into the request (REF-21).
pub(crate) type DeepLinkMergeFn =
    fn(&mut crate::deeplink::DeepLinkImportRequest, &Value) -> Result<(), AppError>;

/// Queries the app's official subscription quota (REF-21).
pub(crate) type SubscriptionQuotaFn = fn() -> std::pin::Pin<
    Box<
        dyn std::future::Future<
                Output = Result<crate::services::subscription::SubscriptionQuota, String>,
            > + Send,
    >,
>;

/// Where an app keeps its sessions and how they are read and deleted (REF-21).
#[derive(Clone, Copy)]
pub(crate) struct SessionHooks {
    pub scan: fn() -> Vec<crate::session_manager::SessionMeta>,
    /// Directories a deletable session file must live under.
    pub roots: fn() -> Vec<PathBuf>,
    pub load_messages:
        fn(&std::path::Path) -> Result<Vec<crate::session_manager::SessionMessage>, String>,
    /// `(validated root, validated source, session id)`.
    pub delete: fn(&std::path::Path, &std::path::Path, &str) -> Result<bool, String>,
    /// Sessions stored in SQLite (`sqlite:` source paths).
    pub sqlite: Option<SqliteSessionHooks>,
}

/// SQLite-backed session store hooks; the source path starts with `sqlite:`.
#[derive(Clone, Copy)]
pub(crate) struct SqliteSessionHooks {
    pub load_messages: fn(&str) -> Result<Vec<crate::session_manager::SessionMessage>, String>,
    /// `(session id, source path)`.
    pub delete: fn(&str, &str) -> Result<bool, String>,
    /// The database a `sqlite:` source must point into (FEAT-16 export).
    pub db_path: fn() -> PathBuf,
}

/// An extra file the health check parses: `(check id, path)`.
pub(crate) type DoctorFile = (&'static str, fn() -> PathBuf);

/// Health-check facts for one app (FEAT-08).
pub(crate) struct DoctorProfile {
    /// `.json` live files are JSON5 (comments / trailing commas allowed).
    pub json_is_json5: bool,
    /// `(file name, check-id suffix)` for live files other than the main one,
    /// e.g. Codex `auth.json` → `liveConfig.codexAuth`.
    pub file_id_suffixes: &'static [(&'static str, &'static str)],
    /// Extra JSON files to parse-check: `(check id, path)`.
    pub extra_json_files: &'static [DoctorFile],
}

impl DoctorProfile {
    pub const DEFAULT: DoctorProfile = DoctorProfile {
        json_is_json5: false,
        file_id_suffixes: &[],
        extra_json_files: &[],
    };
}

// ── Shared helpers for per-app entries ─────────────────────────────────

/// `value` as a string, or "".
pub(crate) fn str_at(value: Option<&Value>) -> String {
    value.and_then(|v| v.as_str()).unwrap_or("").to_string()
}

/// First present, non-empty string among `keys`, mirroring the frontend's
/// `a || b || c` — JS `||` skips empty strings, and presets seed fields like
/// `ANTHROPIC_AUTH_TOKEN` as present-but-empty placeholders, so a plain
/// `.get().or_else()` chain (which only skips *absent* keys) would stop short.
pub(crate) fn first_non_empty(env: Option<&Value>, keys: &[&str]) -> String {
    let Some(env) = env else {
        return String::new();
    };
    for key in keys {
        if let Some(s) = env.get(key).and_then(|v| v.as_str()) {
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    String::new()
}

/// `<override dir>/skills` when the user configured one, else `default`.
pub(crate) fn skills_dir_with_override(override_dir: Option<PathBuf>, default: PathBuf) -> PathBuf {
    override_dir
        .map(|dir| dir.join("skills"))
        .unwrap_or(default)
}

/// get_home_dir() 可被 CC_SWITCH_TEST_HOME 覆盖（测试隔离真实用户目录）。
pub(crate) fn home() -> PathBuf {
    crate::config::get_home_dir()
}

// ── Serde for per-app structures ───────────────────────────────────────

/// Serialize the slots of `apps` (in registry order) as map entries keyed by
/// `key(app)`, skipping slots for which `skip` returns true.
pub(crate) fn serialize_slots<M, P>(
    map: &mut M,
    value: &P,
    include: impl Fn(&AppType) -> bool,
    key: impl Fn(&AppType) -> String,
    skip: impl Fn(&P::Slot) -> bool,
) -> Result<(), M::Error>
where
    M: SerializeMap,
    P: PerApp,
    P::Slot: Serialize,
{
    for app in AppType::all().filter(|a| include(a)) {
        let slot = value.slot(&app);
        if !skip(slot) {
            map.serialize_entry(&key(&app), slot)?;
        }
    }
    Ok(())
}

/// Serialize a whole per-app structure as a map (see [`serialize_slots`]).
pub(crate) fn serialize_per_app<S, P>(
    serializer: S,
    value: &P,
    include: impl Fn(&AppType) -> bool,
    key: impl Fn(&AppType) -> String,
    skip: impl Fn(&P::Slot) -> bool,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    P: PerApp,
    P::Slot: Serialize,
{
    let mut map = serializer.serialize_map(None)?;
    serialize_slots(&mut map, value, include, key, skip)?;
    map.end()
}

/// Resolve one map key of a per-app structure to the app whose slot it
/// fills; `None` for keys the structure does not carry.
pub(crate) type KeyResolver<'a> = &'a dyn Fn(&str) -> Option<AppType>;

/// Deserialize a per-app structure from a map. Keys `app_for_key` does not
/// resolve (including those of apps the structure does not carry) are
/// ignored, like unknown fields of a derived struct.
pub(crate) fn deserialize_slots<'de, D, P>(
    deserializer: D,
    initial: P,
    app_for_key: KeyResolver<'_>,
) -> Result<P, D::Error>
where
    D: Deserializer<'de>,
    P: PerApp,
    P::Slot: Deserialize<'de>,
{
    struct SlotsVisitor<'a, P> {
        initial: P,
        app_for_key: KeyResolver<'a>,
    }
    impl<'de, P> Visitor<'de> for SlotsVisitor<'_, P>
    where
        P: PerApp,
        P::Slot: Deserialize<'de>,
    {
        type Value = P;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a map keyed by app")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<P, A::Error> {
            let mut value = self.initial;
            while let Some(key) = map.next_key::<String>()? {
                match (self.app_for_key)(&key) {
                    Some(app) => *value.slot_mut(&app) = map.next_value()?,
                    None => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            Ok(value)
        }
    }
    deserializer.deserialize_map(SlotsVisitor {
        initial,
        app_for_key,
    })
}

#[cfg(test)]
mod tests {
    //! Characterization of the JSON shapes the generated per-app structures
    //! must keep (they used to be hand-written structs with one serde field
    //! per app).
    use crate::app_config::{
        AppType, CommonConfigSnippets, McpApps, McpRoot, MultiAppConfig, PromptRoot, SkillApps,
    };
    use crate::settings::{AppSettings, VisibleApps};
    use serde_json::{json, Value};

    fn keys(value: &Value) -> Vec<&str> {
        value
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    #[test]
    fn mcp_and_skill_flags_keep_their_keys() {
        let expected = [
            "claude",
            "codex",
            "gemini",
            "grokbuild",
            "opencode",
            "hermes",
        ];
        // (An app added later with MCP / skills support is appended.)
        let mcp = serde_json::to_value(McpApps::default()).unwrap();
        assert_eq!(keys(&mcp)[..expected.len()], expected);
        assert!(mcp
            .as_object()
            .unwrap()
            .values()
            .all(|v| v == &json!(false)));
        let skills = serde_json::to_value(SkillApps::default()).unwrap();
        assert_eq!(keys(&skills)[..expected.len()], expected);

        // Unknown / unsupported keys are ignored, missing ones default to false.
        let parsed: McpApps =
            serde_json::from_value(json!({"codex": true, "openclaw": true, "x": 1})).unwrap();
        assert_eq!(parsed.enabled_apps(), vec![AppType::Codex]);
        assert!(!parsed.is_enabled_for(&AppType::OpenClaw));
        let mut apps = McpApps::default();
        apps.set_enabled_for(&AppType::ClaudeDesktop, true);
        assert!(apps.is_empty(), "apps without MCP support never get a flag");
    }

    #[test]
    fn prompt_and_legacy_mcp_roots_keep_their_keys() {
        // (Later apps are appended after the original keys.)
        let prompts = serde_json::to_value(PromptRoot::default()).unwrap();
        assert_eq!(
            keys(&prompts)[..8],
            [
                "claude",
                "claude-desktop",
                "codex",
                "gemini",
                "grokbuild",
                "opencode",
                "openclaw",
                "hermes"
            ]
        );
        for alias in ["claude-desktop", "claudeDesktop", "claude_desktop"] {
            let root: PromptRoot = serde_json::from_value(json!({
                alias: {"prompts": {"p": {"id": "p", "name": "n", "content": "c", "enabled": true}}}
            }))
            .unwrap();
            assert_eq!(root.claude_desktop.prompts.len(), 1, "{alias}");
        }

        // McpRoot: `servers` first, empty legacy sections omitted.
        let mut root = McpRoot::default();
        root.codex
            .servers
            .insert("s".into(), json!({"enabled": true}));
        let value = serde_json::to_value(&root).unwrap();
        assert_eq!(keys(&value), ["servers", "codex"]);
        let legacy: McpRoot =
            serde_json::from_value(json!({"claude": {"servers": {"a": {}}}})).unwrap();
        assert!(legacy.servers.is_none(), "a v3.6 file has no unified store");
        assert_eq!(legacy.claude.servers.len(), 1);
    }

    #[test]
    fn common_config_snippets_keep_their_keys() {
        let mut snippets = CommonConfigSnippets::default();
        snippets.set(&AppType::Codex, Some("c".into()));
        snippets.set(&AppType::GrokBuild, Some("ignored".into()));
        assert_eq!(
            serde_json::to_value(&snippets).unwrap(),
            json!({"codex": "c"})
        );
        assert_eq!(snippets.get(&AppType::GrokBuild), None);
        let parsed: CommonConfigSnippets =
            serde_json::from_value(json!({"hermes": "h", "grokbuild": "g"})).unwrap();
        assert_eq!(parsed.get(&AppType::Hermes).map(String::as_str), Some("h"));
        assert_eq!(parsed.grokbuild, None);
        let config = serde_json::to_value(MultiAppConfig::default()).unwrap();
        for app in AppType::all() {
            assert!(config.get(app.as_str()).is_some(), "{app:?} manager");
        }
    }

    #[test]
    fn settings_keep_visible_apps_and_current_provider_keys() {
        let visible = serde_json::to_value(VisibleApps::default()).unwrap();
        let legacy = json!({
            "claude": true, "claude-desktop": true, "codex": true, "gemini": true,
            "grokbuild": true, "opencode": true, "openclaw": true, "hermes": false
        });
        for (key, default) in legacy.as_object().unwrap() {
            assert_eq!(&visible[key], default, "{key}");
        }
        assert_eq!(keys(&visible).len(), AppType::ALL.len());
        let parsed: VisibleApps = serde_json::from_value(json!({"claudeDesktop": false})).unwrap();
        assert!(!parsed.is_visible(&AppType::ClaudeDesktop));
        assert!(parsed.is_visible(&AppType::Codex));
        assert!(!parsed.is_visible(&AppType::Hermes));

        let mut settings = AppSettings::default();
        settings.current_providers.claude_desktop = Some("d".into());
        settings.current_providers.grokbuild = Some("g".into());
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value["currentProviderClaudeDesktop"], json!("d"));
        assert_eq!(value["currentProviderGrokbuild"], json!("g"));
        assert!(value.get("currentProviderClaude").is_none());
        let back: AppSettings = serde_json::from_value(json!({
            "currentProviderHermes": "h",
            "currentProviderOpenclaw": "o",
            "showInTray": false
        }))
        .unwrap();
        assert_eq!(back.current_providers.hermes.as_deref(), Some("h"));
        assert_eq!(back.current_providers.openclaw.as_deref(), Some("o"));
        assert!(!back.show_in_tray);
    }
}
