//! Grok Build: live `config.toml` I/O, takeover field rewriting, placeholder
//! cleanup and detection.
//!
//! Everything specific to this app's proxy takeover lives here (REF-01 /
//! REF-02); the app's registry entry (`apps/<app>.rs`) points at
//! [`GrokLive`].

use crate::services::proxy::app_live::{TakeoverLive, TakeoverMode, TakeoverUrls};
use crate::services::proxy::error::{proxy_err, ProxyServiceError};
use crate::services::proxy::*;

pub(crate) struct GrokLive;

impl ProxyService {
    pub(in crate::services::proxy) fn read_grok_live(&self) -> Result<Value, ProxyServiceError> {
        crate::grok_config::read_grok_live_settings()
            .map_err(|e| proxy_err!("takeover.grokReadFailed", e))
    }

    pub(in crate::services::proxy) fn write_grok_live(
        &self,
        config: &Value,
    ) -> Result<(), ProxyServiceError> {
        crate::grok_config::write_grok_live_settings(config)
            .map_err(|e| proxy_err!("takeover.grokWriteFailed", e))
    }

    pub(in crate::services::proxy) fn cleanup_grok_takeover_placeholders_in_live(
        &self,
    ) -> Result<(), ProxyServiceError> {
        let config = self.read_grok_live()?;
        let Some(config_toml) = config.get("config").and_then(Value::as_str) else {
            return Ok(());
        };
        if !crate::grok_config::has_proxy_placeholder(config_toml) {
            return Ok(());
        }

        // A valid provider snapshot should normally restore before this fallback.
        // Clearing the token prevents a stale local route from looking usable.
        let updated = crate::grok_config::update_api_key(config_toml, "")
            .map_err(|e| proxy_err!("takeover.grokCleanPlaceholderFailed", e))?;
        crate::config::write_text_file(&crate::grok_config::get_grok_config_path(), &updated)
            .map_err(|e| proxy_err!("takeover.grokWriteFailed", e))
    }

    pub(in crate::services::proxy) fn is_grok_live_taken_over(config: &Value) -> bool {
        config
            .get("config")
            .and_then(Value::as_str)
            .is_some_and(crate::grok_config::has_proxy_placeholder)
    }

    pub(in crate::services::proxy) fn apply_grok_takeover_fields(
        config: &mut Value,
        proxy_base_url: &str,
    ) -> Result<(), ProxyServiceError> {
        let config_toml = config
            .get("config")
            .and_then(Value::as_str)
            .ok_or_else(|| proxy_err!("takeover.grokMissingConfig"))?;
        let updated =
            crate::grok_config::apply_proxy_takeover(config_toml, proxy_base_url, &proxy_token())
                .map_err(|e| proxy_err!("takeover.grokUpdateFailed", e))?;
        config["config"] = json!(updated);
        Ok(())
    }

    pub async fn sync_grok_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let urls = self.takeover_urls().await?;
        self.sync_grok_live_from_provider_with_urls(&urls, provider)
    }

    fn sync_grok_live_from_provider_with_urls(
        &self,
        urls: &TakeoverUrls,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let existing_live = self.read_grok_live().ok();
        let mut effective_settings = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::GrokBuild,
            provider,
        )
        .map_err(|e| proxy_err!("takeover.grokBuildConfigFailed", e))?;
        if let Some(existing_live) = existing_live.as_ref() {
            Self::preserve_toml_mcp_servers_from_existing_config(
                &mut effective_settings,
                existing_live,
            )?;
        }
        Self::apply_grok_takeover_fields(&mut effective_settings, &urls.proxy_grok_base_url)?;
        self.write_grok_live(&effective_settings)
    }
}

impl TakeoverLive for GrokLive {
    fn label(&self) -> &'static str {
        "Grok Build"
    }
    fn app(&self) -> AppType {
        AppType::GrokBuild
    }
    fn read(&self, svc: &ProxyService) -> Result<Value, ProxyServiceError> {
        svc.read_grok_live()
    }
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), ProxyServiceError> {
        svc.write_grok_live(config)
    }
    fn has_proxy_placeholder(&self, config: &Value) -> bool {
        ProxyService::is_grok_live_taken_over(config)
    }
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), ProxyServiceError> {
        svc.cleanup_grok_takeover_placeholders_in_live()
    }
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), ProxyServiceError> {
        let proxy_grok_base_url = urls.proxy_grok_base_url.as_str();
        match mode {
            TakeoverMode::Strict | TakeoverMode::IfPresent => {
                let Some(mut live_config) = mode.live_config(svc.read_grok_live())? else {
                    return Ok(());
                };
                ProxyService::apply_grok_takeover_fields(&mut live_config, proxy_grok_base_url)?;
                svc.write_grok_live(&live_config)?;
                log::info!("Grok Build Live 配置已接管，代理地址: {proxy_grok_base_url}");
            }
            TakeoverMode::BestEffort => {
                if let Ok(mut live_config) = svc.read_grok_live() {
                    ProxyService::apply_grok_takeover_fields(
                        &mut live_config,
                        proxy_grok_base_url,
                    )?;
                    let _ = svc.write_grok_live(&live_config);
                }
            }
        }
        Ok(())
    }
    fn live_matches_proxy(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
    ) -> Result<bool, ProxyServiceError> {
        let proxy_grok_base_url = urls.proxy_grok_base_url.as_str();
        let config = svc.read_grok_live()?;
        let base_url_matches =
            config
                .get("config")
                .and_then(Value::as_str)
                .is_some_and(|config_toml| {
                    crate::grok_config::base_url_matches(config_toml, |url| {
                        ProxyService::proxy_urls_match(url, proxy_grok_base_url)
                    })
                });
        Ok(ProxyService::is_grok_live_taken_over(&config) && base_url_matches)
    }
    fn backup_merges_existing(&self) -> bool {
        true
    }
    fn merge_existing_into_backup(
        &self,
        settings: &mut Value,
        existing: Option<&Value>,
        _provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        if let Some(existing_value) = existing {
            ProxyService::preserve_toml_mcp_servers_from_existing_config(settings, existing_value)?;
        }
        Ok(())
    }
    fn resyncs_live_on_hot_switch(&self, live_taken_over: bool) -> bool {
        live_taken_over
    }
    fn sync_live_from_provider(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        svc.sync_grok_live_from_provider_with_urls(urls, provider)
    }
    fn sync_live_to_provider(
        &self,
        svc: &ProxyService,
        live_config: &Value,
    ) -> Result<(), ProxyServiceError> {
        let provider_id =
            crate::settings::get_effective_current_provider(&svc.db, &AppType::GrokBuild)
                .map_err(|e| proxy_err!("takeover.grokCurrentFailed", e))?;

        if let Some(provider_id) = provider_id {
            if let Ok(Some(mut provider)) = svc.db.get_provider_by_id(&provider_id, "grokbuild") {
                let live_config_toml = live_config
                    .get("config")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if let Some(token) = crate::grok_config::extract_inline_api_key(live_config_toml) {
                    if !token.is_empty() && !is_proxy_token(&token) {
                        if let Some(provider_config) = provider
                            .settings_config
                            .get("config")
                            .and_then(Value::as_str)
                        {
                            let updated =
                                crate::grok_config::update_api_key(provider_config, &token)
                                    .map_err(|e| proxy_err!("takeover.grokUpdateKeyFailed", e))?;
                            provider.settings_config["config"] = json!(updated);
                            svc.db
                                .update_provider_settings_config(
                                    "grokbuild",
                                    &provider_id,
                                    &provider.settings_config,
                                )
                                .map_err(|e| proxy_err!("takeover.grokSyncTokenFailed", e))?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
