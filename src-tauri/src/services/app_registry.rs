//! REF-01: one registry for everything CC Switch does with an app's live
//! configuration.
//!
//! Every [`AppType`] has exactly one entry here implementing
//! [`AppLiveConfig`]: reading and writing its live config, proxy takeover
//! (apply / detect / strip placeholders), additive-mode provider sets, MCP
//! projection and the capability flags shown to the frontend. Services look
//! an app up with [`get`] instead of matching on `AppType`.
//!
//! The per-app behaviour itself stays in the per-app modules
//! (`config.rs`, `codex_config.rs`, `gemini_config.rs`, ...); each entry below
//! only names those implementations. Adding an app means one module with its
//! implementations plus one entry in [`REGISTRY`] (see CONTRIBUTING.md).
#![allow(clippy::unwrap_used, clippy::expect_used)] // QA-03 baseline (scripts/check-rust-unwraps.sh)

use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::provider::live::registry::{
    AppLive, ClaudeApp, ClaudeDesktopApp, CodexApp, GeminiApp, GrokApp,
};
use crate::services::provider::live::{AdditiveLive, HermesLive, OpenClawLive, OpenCodeLive};
use crate::services::proxy::app_live::{
    ClaudeLive, CodexLive, GeminiLive, GrokLive, TakeoverLive, TakeoverMode, TakeoverUrls,
};
use crate::services::proxy::ProxyService;

/// What an app supports, as exposed to the frontend (`get_app_capabilities`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppCapabilities {
    /// The local proxy can take over this app's live config.
    pub proxy_takeover: bool,
    /// Several providers coexist in the live config (additive mode).
    pub additive_mode: bool,
    /// The provider key can be chosen / renamed (additive-mode apps).
    pub provider_key_editable: bool,
    /// MCP servers are projected into this app.
    pub mcp: bool,
    /// Skills are installed for this app.
    pub skills: bool,
    /// A prompt file (CLAUDE.md / AGENTS.md / ...) is managed for this app.
    pub prompts: bool,
}

/// Where an app keeps its configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePaths {
    /// The app's configuration directory (opened by "open config folder").
    pub dir: PathBuf,
    /// Live config files CC Switch reads and writes.
    pub files: Vec<PathBuf>,
}

/// The single per-app interface.
pub(crate) trait AppLiveConfig: Sync {
    fn app(&self) -> AppType;
    fn capabilities(&self) -> AppCapabilities;
    /// Configuration directory and live config files of the app.
    fn paths(&self) -> Result<LivePaths, AppError>;

    /// Snapshot read / write and common-config handling.
    fn live(&self) -> &'static dyn AppLive;
    /// Proxy takeover behaviour; `None` when the proxy does not support the app.
    fn takeover(&self) -> Option<&'static dyn TakeoverLive>;
    /// Provider-set behaviour of additive-mode apps; `None` for switch-mode apps.
    fn additive(&self) -> Option<&'static dyn AdditiveLive>;

    // ── Conveniences over the parts above ──

    fn read_live(&self) -> Result<Value, AppError> {
        self.live().read_settings()
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        self.live().write_snapshot(provider)
    }

    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), String> {
        match self.takeover() {
            Some(t) => t.apply_takeover(svc, urls, mode),
            None => Err(crate::services::proxy::app_live::unsupported()),
        }
    }

    /// Remove takeover placeholders from the live config (no-op without takeover).
    fn strip_placeholders(&self, svc: &ProxyService) -> Result<(), String> {
        match self.takeover() {
            Some(t) => t.cleanup_placeholders(svc),
            None => Ok(()),
        }
    }

    /// Whether the live config currently points at the proxy.
    fn is_taken_over(&self, svc: &ProxyService) -> bool {
        self.takeover()
            .and_then(|t| t.read(svc).ok().map(|c| t.has_proxy_placeholder(&c)))
            .unwrap_or(false)
    }

    /// Re-project enabled MCP servers into this app.
    fn sync_mcp(&self, state: &crate::store::AppState) -> Result<(), AppError> {
        if !self.capabilities().mcp {
            return Ok(());
        }
        crate::services::McpService::sync_enabled_for_app(state, &self.app())
    }
}

/// One registry entry: the app's implementations and capability facts.
struct App {
    app: AppType,
    live: &'static dyn AppLive,
    takeover: Option<&'static dyn TakeoverLive>,
    additive: Option<&'static dyn AdditiveLive>,
    mcp: bool,
    skills: bool,
    prompts: bool,
    paths: fn() -> Result<LivePaths, AppError>,
}

impl AppLiveConfig for App {
    fn app(&self) -> AppType {
        self.app.clone()
    }

    fn capabilities(&self) -> AppCapabilities {
        AppCapabilities {
            proxy_takeover: self.takeover.is_some(),
            additive_mode: self.additive.is_some(),
            provider_key_editable: self.additive.is_some(),
            mcp: self.mcp,
            skills: self.skills,
            prompts: self.prompts,
        }
    }

    fn paths(&self) -> Result<LivePaths, AppError> {
        (self.paths)()
    }

    fn live(&self) -> &'static dyn AppLive {
        self.live
    }

    fn takeover(&self) -> Option<&'static dyn TakeoverLive> {
        self.takeover
    }

    fn additive(&self) -> Option<&'static dyn AdditiveLive> {
        self.additive
    }
}

/// Every app, in `AppType::all()` order.
static REGISTRY: [App; 8] = [
    App {
        app: AppType::Claude,
        live: &ClaudeApp,
        takeover: Some(&ClaudeLive),
        additive: None,
        mcp: true,
        skills: true,
        prompts: true,
        paths: || {
            Ok(LivePaths {
                dir: crate::config::get_claude_config_dir(),
                files: vec![crate::config::get_claude_settings_path()],
            })
        },
    },
    App {
        app: AppType::ClaudeDesktop,
        live: &ClaudeDesktopApp,
        takeover: None,
        additive: None,
        mcp: false,
        skills: false,
        prompts: false,
        paths: || {
            let dir = crate::claude_desktop_config::get_config_library_path()?;
            Ok(LivePaths {
                files: vec![dir.clone()],
                dir,
            })
        },
    },
    App {
        app: AppType::Codex,
        live: &CodexApp,
        takeover: Some(&CodexLive),
        additive: None,
        mcp: true,
        skills: true,
        prompts: true,
        paths: || {
            Ok(LivePaths {
                dir: crate::codex_config::get_codex_config_dir(),
                files: vec![
                    crate::codex_config::get_codex_auth_path(),
                    crate::codex_config::get_codex_config_path(),
                ],
            })
        },
    },
    App {
        app: AppType::Gemini,
        live: &GeminiApp,
        takeover: Some(&GeminiLive),
        additive: None,
        mcp: true,
        skills: true,
        prompts: true,
        paths: || {
            Ok(LivePaths {
                dir: crate::gemini_config::get_gemini_dir(),
                files: vec![
                    crate::gemini_config::get_gemini_env_path(),
                    crate::gemini_config::get_gemini_settings_path(),
                ],
            })
        },
    },
    App {
        app: AppType::GrokBuild,
        live: &GrokApp,
        takeover: Some(&GrokLive),
        additive: None,
        mcp: true,
        skills: true,
        prompts: true,
        paths: || {
            Ok(LivePaths {
                dir: crate::grok_config::get_grok_config_dir(),
                files: vec![crate::grok_config::get_grok_config_path()],
            })
        },
    },
    App {
        app: AppType::OpenCode,
        live: &OpenCodeLive,
        takeover: None,
        additive: Some(&OpenCodeLive),
        mcp: true,
        skills: true,
        prompts: true,
        paths: || {
            Ok(LivePaths {
                dir: crate::opencode_config::get_opencode_dir(),
                files: vec![crate::opencode_config::get_opencode_config_path()],
            })
        },
    },
    App {
        app: AppType::OpenClaw,
        live: &OpenClawLive,
        takeover: None,
        additive: Some(&OpenClawLive),
        mcp: false,
        skills: false,
        prompts: true,
        paths: || {
            Ok(LivePaths {
                dir: crate::openclaw_config::get_openclaw_dir(),
                files: vec![crate::openclaw_config::get_openclaw_config_path()],
            })
        },
    },
    App {
        app: AppType::Hermes,
        live: &HermesLive,
        takeover: None,
        additive: Some(&HermesLive),
        mcp: true,
        skills: true,
        prompts: true,
        paths: || {
            Ok(LivePaths {
                dir: crate::hermes_config::get_hermes_dir(),
                files: vec![crate::hermes_config::get_hermes_config_path()],
            })
        },
    },
];

/// Look an app up. Total over `AppType` (checked by a unit test).
pub(crate) fn get(app: &AppType) -> &'static dyn AppLiveConfig {
    REGISTRY
        .iter()
        .find(|entry| &entry.app == app)
        .expect("every AppType has a registry entry")
}

/// Every registered app, in `AppType::all()` order.
pub(crate) fn all() -> impl Iterator<Item = &'static dyn AppLiveConfig> {
    REGISTRY.iter().map(|entry| entry as &dyn AppLiveConfig)
}

/// Capabilities of every app, keyed by `AppType::as_str()`.
pub fn capabilities_by_app() -> std::collections::BTreeMap<String, AppCapabilities> {
    all()
        .map(|a| (a.app().as_str().to_string(), a.capabilities()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_covers_every_app_exactly_once_and_is_consistent() {
        for app in AppType::all() {
            let entry = get(&app);
            assert_eq!(entry.app(), app);
            assert_eq!(entry.live().app(), app, "live impl for {app:?}");
            if let Some(t) = entry.takeover() {
                assert_eq!(t.app(), app, "takeover impl for {app:?}");
            }
            if let Some(a) = entry.additive() {
                assert_eq!(a.app(), app, "additive impl for {app:?}");
            }
            assert_eq!(
                entry.capabilities().additive_mode,
                app.is_additive_mode(),
                "{app:?}"
            );
            assert_eq!(
                REGISTRY.iter().filter(|e| e.app == app).count(),
                1,
                "{app:?}"
            );
        }
        assert_eq!(REGISTRY.len(), AppType::all().count());
    }

    #[test]
    fn capability_flags_match_the_data_model() {
        // McpApps / SkillApps have one flag per app that supports the feature.
        let field_names =
            |v: Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
        let mcp_apps =
            field_names(serde_json::to_value(crate::app_config::McpApps::default()).unwrap());
        let skill_apps =
            field_names(serde_json::to_value(crate::app_config::SkillApps::default()).unwrap());
        for app in AppType::all() {
            let caps = get(&app).capabilities();
            let name = app.as_str().replace('-', "");
            assert_eq!(caps.mcp, mcp_apps.contains(&name), "mcp for {app:?}");
            assert_eq!(
                caps.skills,
                skill_apps.contains(&name),
                "skills for {app:?}"
            );
            assert_eq!(
                caps.prompts,
                crate::prompt_files::prompt_file_path(&app).is_ok(),
                "prompts for {app:?}"
            );
        }
    }

    /// The frontend reads the same table (src/config/appCapabilities.json);
    /// keep the two in lock-step.
    #[test]
    fn frontend_capability_table_matches() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/config/appCapabilities.json");
        let frontend: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read json"))
                .expect("parse json");
        let backend = serde_json::to_value(capabilities_by_app()).unwrap();
        assert_eq!(
            frontend,
            backend,
            "update src/config/appCapabilities.json to:\n{}",
            serde_json::to_string_pretty(&backend).unwrap()
        );
    }
}
