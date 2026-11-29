//! Per-app live-config abstraction for proxy takeover (REF-01, first step).
//!
//! Every app that supports proxy takeover (Claude Code, Codex, Gemini CLI,
//! Grok Build) implements [`TakeoverLive`]. Code that used to `match` on
//! `AppType` to pick `read_claude_live` / `write_codex_live` /
//! `is_gemini_live_taken_over` / … now asks the registry instead, so adding a
//! takeover-capable app means one impl plus one registry line.

use super::*;

pub(crate) trait TakeoverLive: Sync {
    fn app(&self) -> AppType;
    /// Read the app's live config as JSON.
    fn read(&self, svc: &ProxyService) -> Result<Value, String>;
    /// Write the app's live config (atomic).
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), String>;
    /// Does this live config point at the local proxy / contain placeholders?
    fn has_proxy_placeholder(&self, config: &Value) -> bool;
    /// Remove takeover placeholders from the live config.
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), String>;
}

struct ClaudeLive;
struct CodexLive;
struct GeminiLive;
struct GrokLive;

impl TakeoverLive for ClaudeLive {
    fn app(&self) -> AppType {
        AppType::Claude
    }
    fn read(&self, svc: &ProxyService) -> Result<Value, String> {
        svc.read_claude_live()
    }
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), String> {
        svc.write_claude_live(config)
    }
    fn has_proxy_placeholder(&self, config: &Value) -> bool {
        ProxyService::is_claude_live_taken_over(config)
    }
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), String> {
        svc.cleanup_claude_takeover_placeholders_in_live()
    }
}

impl TakeoverLive for CodexLive {
    fn app(&self) -> AppType {
        AppType::Codex
    }
    fn read(&self, svc: &ProxyService) -> Result<Value, String> {
        svc.read_codex_live()
    }
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), String> {
        svc.write_codex_live(config)
    }
    fn has_proxy_placeholder(&self, config: &Value) -> bool {
        ProxyService::is_codex_live_taken_over(config)
    }
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), String> {
        svc.cleanup_codex_takeover_placeholders_in_live()
    }
}

impl TakeoverLive for GeminiLive {
    fn app(&self) -> AppType {
        AppType::Gemini
    }
    fn read(&self, svc: &ProxyService) -> Result<Value, String> {
        svc.read_gemini_live()
    }
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), String> {
        svc.write_gemini_live(config)
    }
    fn has_proxy_placeholder(&self, config: &Value) -> bool {
        ProxyService::is_gemini_live_taken_over(config)
    }
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), String> {
        svc.cleanup_gemini_takeover_placeholders_in_live()
    }
}

impl TakeoverLive for GrokLive {
    fn app(&self) -> AppType {
        AppType::GrokBuild
    }
    fn read(&self, svc: &ProxyService) -> Result<Value, String> {
        svc.read_grok_live()
    }
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), String> {
        svc.write_grok_live(config)
    }
    fn has_proxy_placeholder(&self, config: &Value) -> bool {
        ProxyService::is_grok_live_taken_over(config)
    }
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), String> {
        svc.cleanup_grok_takeover_placeholders_in_live()
    }
}

/// All takeover-capable apps, in the order recovery/detection visits them.
pub(crate) static TAKEOVER_APPS: [&dyn TakeoverLive; 4] =
    [&ClaudeLive, &CodexLive, &GeminiLive, &GrokLive];

/// Look up the takeover implementation for an app (None = no proxy support).
pub(crate) fn takeover_live(app: &AppType) -> Option<&'static dyn TakeoverLive> {
    TAKEOVER_APPS.iter().copied().find(|t| &t.app() == app)
}

pub(super) fn unsupported() -> String {
    "该应用不支持代理功能".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_covers_exactly_the_takeover_apps() {
        for app in [
            AppType::Claude,
            AppType::Codex,
            AppType::Gemini,
            AppType::GrokBuild,
        ] {
            assert_eq!(takeover_live(&app).map(|t| t.app()), Some(app.clone()));
        }
        for app in [
            AppType::OpenCode,
            AppType::OpenClaw,
            AppType::Hermes,
            AppType::ClaudeDesktop,
        ] {
            assert!(takeover_live(&app).is_none());
        }
    }
}
