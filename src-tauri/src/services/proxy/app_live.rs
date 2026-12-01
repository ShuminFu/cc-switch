//! Per-app live-config abstraction for proxy takeover (REF-01, first step).
//!
//! Every app that supports proxy takeover (Claude Code, Codex, Gemini CLI,
//! Grok Build) implements [`TakeoverLive`]. Code that used to `match` on
//! `AppType` to pick `read_claude_live` / `write_codex_live` /
//! `is_gemini_live_taken_over` / … now asks the registry instead, so adding a
//! takeover-capable app means one impl named by its `apps/<app>.rs` entry.

use super::*;
use crate::services::proxy::error::{proxy_err, ProxyServiceError};

pub(crate) trait TakeoverLive: Sync {
    fn app(&self) -> AppType;
    /// Read the app's live config as JSON.
    fn read(&self, svc: &ProxyService) -> Result<Value, ProxyServiceError>;
    /// Write the app's live config (atomic).
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), ProxyServiceError>;
    /// Does this live config point at the local proxy / contain placeholders?
    fn has_proxy_placeholder(&self, config: &Value) -> bool;
    /// Remove takeover placeholders from the live config.
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), ProxyServiceError>;
    /// Human-readable app name used in logs / error messages.
    fn label(&self) -> &'static str;
    /// The part of the effective live settings stored as the takeover backup.
    /// Defaults to the whole document.
    fn backup_payload(&self, effective_settings: &Value) -> Value {
        effective_settings.clone()
    }
    /// Rewrite the live config so the app talks to the local proxy.
    ///
    /// `Strict` fails when the live config cannot be read; `IfPresent` skips a
    /// missing live config but otherwise behaves like `Strict`; `BestEffort`
    /// skips the app instead (each app keeps its own skip/error semantics).
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), ProxyServiceError>;
    /// Is the live config taken over *and* pointing at the current proxy URL?
    fn live_matches_proxy(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
    ) -> Result<bool, ProxyServiceError>;
    /// Copy the real token from the live config back into the current provider
    /// row before takeover replaces it with a placeholder.
    fn sync_live_to_provider(
        &self,
        svc: &ProxyService,
        live_config: &Value,
    ) -> Result<(), ProxyServiceError>;
    /// Whether rebuilding the backup from a provider (hot switch) merges the
    /// existing backup — or, without one, the live config — via
    /// [`Self::merge_existing_into_backup`]. Default: no.
    fn backup_merges_existing(&self) -> bool {
        false
    }
    /// Carry what must survive a hot switch (MCP servers, native auth, ...)
    /// from the existing backup into the backup rebuilt from `provider`.
    fn merge_existing_into_backup(
        &self,
        _settings: &mut Value,
        _existing: Option<&Value>,
        _provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        Ok(())
    }
    /// Whether a hot switch (and its rollback) rebuilds the live config from
    /// the provider via [`Self::sync_live_from_provider`]. `live_taken_over`
    /// says whether the live file currently points at the proxy. Default: the
    /// live file is left alone.
    fn resyncs_live_on_hot_switch(&self, _live_taken_over: bool) -> bool {
        false
    }
    /// Whether saving the current provider while the proxy runs and owns the
    /// live config rebuilds the live config via
    /// [`Self::sync_live_from_provider`]. Default: no.
    fn resyncs_live_on_save(&self, _live_taken_over: bool) -> bool {
        false
    }
    /// Error message for a failed [`Self::resyncs_live_on_save`] rebuild.
    fn live_sync_failed(&self, error: ProxyServiceError) -> ProxyServiceError {
        ProxyServiceError::other(format!("{}: {error}", self.label()))
    }
    /// With a takeover backup but a live config that is *not* taken over, a
    /// hot switch also writes the provider straight into the live config.
    /// Returns the live config to restore if the switch is rolled back, or
    /// `None` when the app does not do this (default).
    fn read_live_before_direct_write(
        &self,
        _svc: &ProxyService,
    ) -> Option<Result<Value, ProxyServiceError>> {
        None
    }
    /// The direct live write announced by [`Self::read_live_before_direct_write`].
    fn write_live_directly(
        &self,
        _svc: &ProxyService,
        _provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        Ok(())
    }
    /// Roll a [`Self::write_live_directly`] back to the live config read before it.
    fn restore_live_verbatim(
        &self,
        _svc: &ProxyService,
        _previous: &Value,
    ) -> Result<(), ProxyServiceError> {
        Ok(())
    }
    /// Rebuild the live config from `provider` while the proxy owns it.
    fn sync_live_from_provider(
        &self,
        _svc: &ProxyService,
        _urls: &TakeoverUrls,
        _provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        Ok(())
    }
}

/// Local proxy endpoints each takeover-capable app is pointed at.
pub(crate) struct TakeoverUrls {
    /// Base proxy URL (Claude, Gemini).
    pub proxy_url: String,
    /// Codex base URL (`.../v1`).
    pub proxy_codex_base_url: String,
    /// Grok Build base URL (`.../grokbuild/v1`).
    pub proxy_grok_base_url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TakeoverMode {
    /// The live config must exist; errors propagate.
    Strict,
    /// Missing / unreadable live config is skipped; once it was read, the
    /// takeover behaves like `Strict` (bulk takeover at proxy start).
    IfPresent,
    /// Missing / unreadable live config is skipped.
    BestEffort,
}

impl TakeoverMode {
    /// The live config to rewrite in `Strict` / `IfPresent` mode: `None` when
    /// `IfPresent` and it could not be read.
    pub(crate) fn live_config(
        self,
        read: Result<Value, ProxyServiceError>,
    ) -> Result<Option<Value>, ProxyServiceError> {
        match (read, self) {
            (Ok(config), _) => Ok(Some(config)),
            (Err(_), TakeoverMode::IfPresent | TakeoverMode::BestEffort) => Ok(None),
            (Err(e), TakeoverMode::Strict) => Err(e),
        }
    }
}

/// Every takeover-capable app, in registry order.
pub(crate) fn takeover_apps() -> impl Iterator<Item = &'static dyn TakeoverLive> {
    crate::services::app_registry::all().filter_map(|a| a.takeover())
}

pub(crate) fn unsupported() -> ProxyServiceError {
    proxy_err!("proxy.appNotSupported")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_payload_keeps_whole_document_except_gemini_env_only() {
        let settings = json!({"env": {"K": "v"}, "config": {"mcpServers": {}}});
        for app in [AppType::Claude, AppType::Codex, AppType::GrokBuild] {
            let live = crate::services::app_registry::get(&app).takeover().unwrap();
            assert_eq!(live.backup_payload(&settings), settings, "{}", live.label());
        }
        let gemini = crate::services::app_registry::get(&AppType::Gemini)
            .takeover()
            .unwrap();
        assert_eq!(gemini.label(), "Gemini");
        assert_eq!(gemini.backup_payload(&settings), json!({"env": {"K": "v"}}));
        assert_eq!(gemini.backup_payload(&json!({})), json!({"env": {}}));
    }

    #[test]
    fn labels_match_legacy_log_names() {
        let labels: Vec<_> = crate::services::app_registry::all()
            .filter_map(|a| a.takeover())
            .map(|t| t.label())
            .collect();
        assert_eq!(labels, ["Claude", "Codex", "Gemini", "Grok Build"]);
    }

    #[test]
    fn registry_covers_exactly_the_takeover_apps() {
        for app in [
            AppType::Claude,
            AppType::Codex,
            AppType::Gemini,
            AppType::GrokBuild,
        ] {
            assert_eq!(
                crate::services::app_registry::get(&app)
                    .takeover()
                    .map(|t| t.app()),
                Some(app.clone())
            );
        }
        for app in [
            AppType::OpenCode,
            AppType::OpenClaw,
            AppType::Hermes,
            AppType::ClaudeDesktop,
        ] {
            assert!(crate::services::app_registry::get(&app)
                .takeover()
                .is_none());
        }
    }
}
