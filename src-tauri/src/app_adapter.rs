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
    AppCapabilities {
        additive,
        mcp,
        skills,
        proxy_takeover,
        deeplink_provider,
        sessions,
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
        // FEAT-10: providers can be imported via deeplink.
        caps: caps(false, false, false, false, true, false),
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
        caps: caps(true, false, true, false, true, true),
    },
    StaticAdapter {
        app: AppType::Hermes,
        id: "hermes",
        aliases: &[],
        caps: caps(true, true, true, false, true, true),
    },
];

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
