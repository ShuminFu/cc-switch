//! Per-app metadata registry (REF-01).
//!
//! One place that knows each supported app's id, accepted aliases and
//! capabilities. Parsers (deeplinks, MCP app lists, `AppType::from_str`) and
//! feature gates read from here instead of keeping their own hard-coded lists,
//! which had drifted apart (e.g. the `grok` alias was only accepted for MCP).
//!
//! Live-config IO still lives in the per-app modules; new behaviour should be
//! added behind this trait so adding an app stays a one-file change.

use crate::app_config::AppType;

/// What an app supports. Used to validate inputs and drive UI matrices.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppCapabilities {
    /// Providers are added side by side instead of switching a single current one.
    pub additive: bool,
    /// MCP servers can be synced into this app's config.
    pub mcp: bool,
    /// Skills can be installed for this app.
    pub skills: bool,
    /// The local proxy can take over this app's live config.
    pub proxy_takeover: bool,
    /// Providers can be imported via `ccswitch://` deeplinks.
    pub deeplink_provider: bool,
    /// The session manager can list this app's sessions.
    pub sessions: bool,
    /// Single providers can be routed through the proxy's passthrough
    /// routes (RT-01; additive apps, whose live config keeps several
    /// providers, have no app-wide takeover).
    pub proxy_passthrough: bool,
}

/// Metadata for one supported app.
pub trait AppAdapter: Send + Sync {
    fn app(&self) -> AppType;
    /// Canonical id (matches `AppType::as_str`).
    fn id(&self) -> &'static str;
    /// Additional accepted spellings (deeplinks, CLI, legacy data).
    fn aliases(&self) -> &'static [&'static str];
    fn capabilities(&self) -> AppCapabilities;
}

struct StaticAdapter {
    app: AppType,
    id: &'static str,
    aliases: &'static [&'static str],
    caps: AppCapabilities,
}

impl AppAdapter for StaticAdapter {
    fn app(&self) -> AppType {
        self.app.clone()
    }
    fn id(&self) -> &'static str {
        self.id
    }
    fn aliases(&self) -> &'static [&'static str] {
        self.aliases
    }
    fn capabilities(&self) -> AppCapabilities {
        self.caps
    }
}

const fn caps(
    additive: bool,
    mcp: bool,
    skills: bool,
    proxy_takeover: bool,
    deeplink_provider: bool,
    sessions: bool,
) -> AppCapabilities {
    let proxy_passthrough = additive;
    AppCapabilities {
        additive,
        mcp,
        skills,
        proxy_takeover,
        deeplink_provider,
        sessions,
        proxy_passthrough,
    }
}

static ADAPTERS: [StaticAdapter; 8] = [
    StaticAdapter {
        app: AppType::Claude,
        id: "claude",
        aliases: &[],
        caps: caps(false, true, true, true, true, true),
    },
    StaticAdapter {
        app: AppType::ClaudeDesktop,
        id: "claude-desktop",
        aliases: &["claude_desktop", "claudedesktop"],
        // FEAT-10: providers can be imported via deeplink. EX-03: MCP (stdio).
        caps: caps(false, true, false, false, true, false),
    },
    StaticAdapter {
        app: AppType::Codex,
        id: "codex",
        aliases: &[],
        caps: caps(false, true, true, true, true, true),
    },
    StaticAdapter {
        app: AppType::Gemini,
        id: "gemini",
        aliases: &[],
        caps: caps(false, true, true, true, true, true),
    },
    StaticAdapter {
        app: AppType::GrokBuild,
        id: "grokbuild",
        aliases: &["grok-build", "grok_build", "grok"],
        caps: caps(false, true, true, true, true, true),
    },
    StaticAdapter {
        app: AppType::OpenCode,
        id: "opencode",
        aliases: &[],
        caps: caps(true, true, true, false, true, true),
    },
    StaticAdapter {
        app: AppType::OpenClaw,
        id: "openclaw",
        aliases: &[],
        caps: caps(true, true, true, false, true, true),
    },
    StaticAdapter {
        app: AppType::Hermes,
        id: "hermes",
        aliases: &[],
        caps: caps(true, true, true, false, true, true),
    },
];

// ---------------------------------------------------------------------------
// PL-06: declarative apps
// ---------------------------------------------------------------------------
//
// CLIs supported through the declarative engine
// (`services/declarative_apps`): providers and MCP servers only, written into
// the files listed here. The format is the same one plugins use (PL-05,
// `docs/dev/plugins.md`). Config formats were taken from the projects' public
// docs; the assumptions are listed in `docs/user-manual/en/2-providers/2.9-more-apps.md`.

/// Qwen Code (QwenLM/qwen-code, a Gemini CLI fork). OpenAI-compatible
/// credentials go into `~/.qwen/.env` (`OPENAI_API_KEY` / `OPENAI_BASE_URL` /
/// `OPENAI_MODEL`), the auth type into `settings.json`
/// (`security.auth.selectedType = "openai"`), MCP servers into
/// `settings.json` → `mcpServers` (Gemini CLI shape). CA-21: global context
/// in `~/.qwen/QWEN.md` (Gemini CLI's `GEMINI.md`, renamed), skills in
/// `~/.qwen/skills/<name>/SKILL.md`.
const QWEN_CODE: &str = r#"{
  "id": "qwen-code",
  "name": "Qwen Code",
  "homepage": "https://github.com/QwenLM/qwen-code",
  "files": [
    { "id": "settings", "path": "~/.qwen/settings.json", "format": "json" },
    { "id": "env", "path": "~/.qwen/.env", "format": "env" }
  ],
  "provider": {
    "fields": [
      { "key": "apiKey", "required": true },
      { "key": "baseUrl", "required": true, "placeholder": "https://dashscope.aliyuncs.com/compatible-mode/v1" },
      { "key": "model", "required": true, "placeholder": "qwen3-coder-plus" }
    ],
    "writes": [
      { "file": "env", "path": "OPENAI_API_KEY", "value": "{{apiKey}}" },
      { "file": "env", "path": "OPENAI_BASE_URL", "value": "{{baseUrl}}" },
      { "file": "env", "path": "OPENAI_MODEL", "value": "{{model}}" },
      { "file": "settings", "path": "security.auth.selectedType", "value": "openai" }
    ]
  },
  "presets": [
    { "name": "Alibaba Cloud Bailian (China)", "website": "https://bailian.console.aliyun.com/",
      "values": { "baseUrl": "https://dashscope.aliyuncs.com/compatible-mode/v1", "model": "qwen3-coder-plus" } },
    { "name": "Alibaba Cloud Model Studio (International)", "website": "https://modelstudio.console.alibabacloud.com/",
      "values": { "baseUrl": "https://dashscope-intl.aliyuncs.com/compatible-mode/v1", "model": "qwen3-coder-plus" } },
    { "name": "ModelScope", "website": "https://modelscope.cn/",
      "values": { "baseUrl": "https://api-inference.modelscope.cn/v1", "model": "Qwen/Qwen3-Coder-480B-A35B-Instruct" } },
    { "name": "OpenRouter", "website": "https://openrouter.ai/",
      "values": { "baseUrl": "https://openrouter.ai/api/v1", "model": "qwen/qwen3-coder" } }
  ],
  "mcp": { "file": "settings", "path": "mcpServers", "format": "gemini" },
  "proxy": { "protocol": "openai", "baseUrlField": "baseUrl" },
  "promptFile": "~/.qwen/QWEN.md",
  "skillsDir": "~/.qwen/skills"
}"#;

/// Crush (charmbracelet/crush). A `cc-switch` entry of type `openai-compat`
/// under `providers` in the global `crush.json`, selected as the large model
/// (`models.large`); MCP servers under `mcp` with an explicit `type`.
const CRUSH: &str = r#"{
  "id": "crush",
  "name": "Crush",
  "homepage": "https://github.com/charmbracelet/crush",
  "files": [
    { "id": "config", "path": "~/.config/crush/crush.json",
      "windowsPath": "~/AppData/Local/crush/crush.json", "format": "json" }
  ],
  "provider": {
    "fields": [
      { "key": "apiKey", "required": true },
      { "key": "baseUrl", "required": true, "placeholder": "https://api.deepseek.com/v1" },
      { "key": "model", "required": true, "placeholder": "deepseek-chat" }
    ],
    "writes": [
      { "file": "config", "path": "providers.cc-switch", "value": {
          "name": "CC Switch", "type": "openai-compat",
          "base_url": "{{baseUrl}}", "api_key": "{{apiKey}}",
          "models": [ { "id": "{{model}}", "name": "{{model}}",
                        "context_window": 128000, "default_max_tokens": 8192 } ] } },
      { "file": "config", "path": "models.large",
        "value": { "model": "{{model}}", "provider": "cc-switch" } }
    ]
  },
  "presets": [
    { "name": "DeepSeek", "website": "https://platform.deepseek.com/",
      "values": { "baseUrl": "https://api.deepseek.com/v1", "model": "deepseek-chat" } },
    { "name": "OpenRouter", "website": "https://openrouter.ai/",
      "values": { "baseUrl": "https://openrouter.ai/api/v1", "model": "qwen/qwen3-coder" } }
  ],
  "mcp": { "file": "config", "path": "mcp", "format": "typed" },
  "proxy": { "protocol": "openai", "baseUrlField": "baseUrl" }
}"#;

/// Goose (block/goose, EX-08; format checked against Goose 1.x docs). The
/// OpenAI provider settings go into `config.yaml` (`GOOSE_PROVIDER`,
/// `GOOSE_MODEL`, `OPENAI_HOST`, `OPENAI_BASE_PATH`), the key into
/// `secrets.yaml` (read when the system keyring is disabled), MCP servers
/// into `config.yaml` → `extensions` (Goose shape: `cmd` / `envs` / `uri`).
const GOOSE: &str = r#"{
  "id": "goose",
  "name": "Goose",
  "homepage": "https://github.com/block/goose",
  "files": [
    { "id": "config", "path": "~/.config/goose/config.yaml",
      "windowsPath": "~/AppData/Roaming/Block/goose/config/config.yaml", "format": "yaml" },
    { "id": "secrets", "path": "~/.config/goose/secrets.yaml",
      "windowsPath": "~/AppData/Roaming/Block/goose/config/secrets.yaml", "format": "yaml" }
  ],
  "provider": {
    "fields": [
      { "key": "apiKey", "required": true },
      { "key": "baseUrl", "required": true, "placeholder": "https://api.openai.com" },
      { "key": "model", "required": true, "placeholder": "gpt-4o" }
    ],
    "writes": [
      { "file": "config", "path": "GOOSE_PROVIDER", "value": "openai" },
      { "file": "config", "path": "GOOSE_MODEL", "value": "{{model}}" },
      { "file": "config", "path": "OPENAI_HOST", "value": "{{baseUrl}}" },
      { "file": "config", "path": "OPENAI_BASE_PATH", "value": "v1/chat/completions" },
      { "file": "secrets", "path": "OPENAI_API_KEY", "value": "{{apiKey}}" }
    ]
  },
  "presets": [
    { "name": "OpenAI", "website": "https://platform.openai.com/",
      "values": { "baseUrl": "https://api.openai.com", "model": "gpt-4o" } },
    { "name": "DeepSeek", "website": "https://platform.deepseek.com/",
      "values": { "baseUrl": "https://api.deepseek.com", "model": "deepseek-chat" } }
  ],
  "mcp": { "file": "config", "path": "extensions", "format": "goose" }
}"#;

/// Aider (Aider-AI/aider, EX-08; format checked against aider 0.86 docs).
/// OpenAI-compatible settings go into `~/.aider.conf.yml` (`openai-api-key`,
/// `openai-api-base`, `model: openai/<model>`). Aider has no MCP support.
///
/// CA-18: Qwen Code, Crush and Aider append the API path to the base URL, so
/// they can be routed through the proxy (`proxy`). Goose is not: it joins
/// `OPENAI_HOST` and `OPENAI_BASE_PATH` as URLs, which drops a path prefix.
const AIDER: &str = r#"{
  "id": "aider",
  "name": "Aider",
  "homepage": "https://aider.chat",
  "files": [
    { "id": "config", "path": "~/.aider.conf.yml", "format": "yaml" }
  ],
  "provider": {
    "fields": [
      { "key": "apiKey", "required": true },
      { "key": "baseUrl", "required": true, "placeholder": "https://api.deepseek.com/v1" },
      { "key": "model", "required": true, "placeholder": "deepseek-chat" }
    ],
    "writes": [
      { "file": "config", "path": "openai-api-key", "value": "{{apiKey}}" },
      { "file": "config", "path": "openai-api-base", "value": "{{baseUrl}}" },
      { "file": "config", "path": "model", "value": "openai/{{model}}" }
    ]
  },
  "presets": [
    { "name": "DeepSeek", "website": "https://platform.deepseek.com/",
      "values": { "baseUrl": "https://api.deepseek.com/v1", "model": "deepseek-chat" } },
    { "name": "OpenRouter", "website": "https://openrouter.ai/",
      "values": { "baseUrl": "https://openrouter.ai/api/v1", "model": "qwen/qwen3-coder" } }
  ],
  "proxy": { "protocol": "openai", "baseUrlField": "baseUrl" }
}"#;

/// Built-in declarative apps whose CLI has no MCP support.
#[cfg(test)]
const WITHOUT_MCP: [&str; 1] = ["aider"];

const DECLARATIVE_APPS: [&str; 4] = [QWEN_CODE, CRUSH, GOOSE, AIDER];

/// Specs of the built-in declarative apps (validated by tests).
pub fn declarative_app_specs() -> Vec<crate::services::declarative_apps::AppSpec> {
    DECLARATIVE_APPS
        .iter()
        .filter_map(|json| match serde_json::from_str(json) {
            Ok(spec) => Some(spec),
            Err(e) => {
                log::error!("[apps] invalid built-in declarative app: {e}");
                None
            }
        })
        .collect()
}

/// All registered apps, in display order.
pub fn adapters() -> impl Iterator<Item = &'static dyn AppAdapter> {
    ADAPTERS.iter().map(|a| a as &'static dyn AppAdapter)
}

/// Adapter for an app.
pub fn adapter(app: &AppType) -> &'static dyn AppAdapter {
    ADAPTERS
        .iter()
        .find(|a| &a.app == app)
        .map(|a| a as &'static dyn AppAdapter)
        .expect("every AppType has an adapter (checked by tests)")
}

/// Resolve an id or alias (case-insensitive, surrounding whitespace ignored).
pub fn resolve_app_id(raw: &str) -> Option<AppType> {
    let normalized = raw.trim().to_ascii_lowercase();
    ADAPTERS
        .iter()
        .find(|a| a.id == normalized || a.aliases.contains(&normalized.as_str()))
        .map(|a| a.app.clone())
}

/// Canonical ids of apps that have a given capability, for error messages.
pub fn ids_with(filter: impl Fn(&AppCapabilities) -> bool) -> Vec<&'static str> {
    ADAPTERS
        .iter()
        .filter(|a| filter(&a.caps))
        .map(|a| a.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_app_type_has_exactly_one_adapter() {
        for app in AppType::all() {
            assert_eq!(adapters().filter(|a| a.app() == app).count(), 1, "{app:?}");
            assert_eq!(adapter(&app).id(), app.as_str());
        }
    }

    #[test]
    fn ids_and_aliases_are_unique_and_resolve() {
        let mut seen = std::collections::HashSet::new();
        for a in adapters() {
            for name in std::iter::once(a.id()).chain(a.aliases().iter().copied()) {
                assert!(seen.insert(name), "duplicate app name {name}");
                assert_eq!(resolve_app_id(name), Some(a.app()));
                assert_eq!(
                    resolve_app_id(&format!(" {} ", name.to_uppercase())),
                    Some(a.app())
                );
            }
        }
        assert_eq!(resolve_app_id("nope"), None);
    }

    #[test]
    fn declarative_apps_are_valid_and_do_not_clash() {
        let specs = declarative_app_specs();
        assert_eq!(specs.len(), DECLARATIVE_APPS.len(), "every spec parses");
        let mut ids = std::collections::HashSet::new();
        for spec in &specs {
            spec.validate()
                .unwrap_or_else(|e| panic!("{}: {e}", spec.id));
            assert!(resolve_app_id(&spec.id).is_none(), "{} clashes", spec.id);
            assert!(ids.insert(spec.id.clone()));
            assert_eq!(
                spec.mcp.is_some(),
                !WITHOUT_MCP.contains(&spec.id.as_str()),
                "{} declares MCP",
                spec.id
            );
        }
    }

    #[test]
    fn additive_matches_legacy_definition() {
        for a in adapters() {
            assert_eq!(
                a.capabilities().additive,
                matches!(
                    a.app(),
                    AppType::OpenCode | AppType::OpenClaw | AppType::Hermes
                )
            );
        }
    }
}
