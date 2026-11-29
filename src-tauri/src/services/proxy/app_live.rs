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
    /// Human-readable app name used in logs / error messages.
    fn label(&self) -> &'static str;
    /// The part of the effective live settings stored as the takeover backup.
    /// Defaults to the whole document.
    fn backup_payload(&self, effective_settings: &Value) -> Value {
        effective_settings.clone()
    }
    /// Rewrite the live config so the app talks to the local proxy.
    ///
    /// `Strict` fails when the live config cannot be read; `BestEffort` skips
    /// the app instead (each app keeps its own skip/error semantics).
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), String>;
    /// Is the live config taken over *and* pointing at the current proxy URL?
    fn live_matches_proxy(&self, svc: &ProxyService, urls: &TakeoverUrls) -> Result<bool, String>;
    /// Copy the real token from the live config back into the current provider
    /// row before takeover replaces it with a placeholder.
    fn sync_live_to_provider(&self, svc: &ProxyService, live_config: &Value) -> Result<(), String>;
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
    /// Missing / unreadable live config is skipped.
    BestEffort,
}

struct ClaudeLive;
struct CodexLive;
struct GeminiLive;
struct GrokLive;

impl TakeoverLive for ClaudeLive {
    fn label(&self) -> &'static str {
        "Claude"
    }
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
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), String> {
        let proxy_url = urls.proxy_url.as_str();
        match mode {
            TakeoverMode::Strict => {
                let mut live_config = svc.read_claude_live()?;
                let claude_provider = svc.require_current_provider_for_app(&AppType::Claude)?;
                let claude_provider =
                    svc.claude_provider_with_effective_settings(&claude_provider)?;
                ProxyService::apply_claude_takeover_fields_for_provider(
                    &mut live_config,
                    proxy_url,
                    &claude_provider,
                );
                svc.write_claude_live(&live_config)?;
                log::info!("Claude Live 配置已接管，代理地址: {proxy_url}");
            }
            TakeoverMode::BestEffort => {
                if let Ok(mut live_config) = svc.read_claude_live() {
                    let claude_provider = svc
                        .get_current_provider_for_app(&AppType::Claude)
                        .ok()
                        .flatten();
                    if let Some(provider) = claude_provider.as_ref() {
                        let provider = svc.claude_provider_with_effective_settings(provider)?;
                        ProxyService::apply_claude_takeover_fields_for_provider(
                            &mut live_config,
                            proxy_url,
                            &provider,
                        );
                    } else {
                        ProxyService::apply_claude_takeover_fields_with_policy(
                            &mut live_config,
                            proxy_url,
                            ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken,
                        );
                    }
                    let _ = svc.write_claude_live(&live_config);
                }
            }
        }
        Ok(())
    }
    fn live_matches_proxy(&self, svc: &ProxyService, urls: &TakeoverUrls) -> Result<bool, String> {
        let proxy_url = urls.proxy_url.as_str();
        let config = svc.read_claude_live()?;
        let base_url_matches = config
            .get("env")
            .and_then(|value| value.get("ANTHROPIC_BASE_URL"))
            .and_then(|value| value.as_str())
            .is_some_and(|url| ProxyService::proxy_urls_match(url, proxy_url));
        Ok(ProxyService::is_claude_live_taken_over(&config) && base_url_matches)
    }
    fn sync_live_to_provider(&self, svc: &ProxyService, live_config: &Value) -> Result<(), String> {
        let provider_id =
            crate::settings::get_effective_current_provider(&svc.db, &AppType::Claude)
                .map_err(|e| format!("获取 Claude 当前供应商失败: {e}"))?;

        if let Some(provider_id) = provider_id {
            if let Ok(Some(mut provider)) = svc.db.get_provider_by_id(&provider_id, "claude") {
                if let Some(env) = live_config.get("env").and_then(|v| v.as_object()) {
                    let token_pair = [
                        "ANTHROPIC_AUTH_TOKEN",
                        "ANTHROPIC_API_KEY",
                        "OPENROUTER_API_KEY",
                        "OPENAI_API_KEY",
                    ]
                    .into_iter()
                    .find_map(|key| {
                        env.get(key)
                            .and_then(|v| v.as_str())
                            .map(|s| (key, s.trim()))
                    })
                    .filter(|(_, token)| !token.is_empty() && *token != PROXY_TOKEN_PLACEHOLDER);

                    if let Some((token_key, token)) = token_pair {
                        let env_obj = provider
                            .settings_config
                            .get_mut("env")
                            .and_then(|v| v.as_object_mut());

                        match env_obj {
                            Some(obj) => {
                                if token_key == "ANTHROPIC_AUTH_TOKEN"
                                    || token_key == "ANTHROPIC_API_KEY"
                                {
                                    let mut updated = false;
                                    if obj.contains_key("ANTHROPIC_AUTH_TOKEN") {
                                        obj.insert(
                                            "ANTHROPIC_AUTH_TOKEN".to_string(),
                                            json!(token),
                                        );
                                        updated = true;
                                    }
                                    if obj.contains_key("ANTHROPIC_API_KEY") {
                                        obj.insert("ANTHROPIC_API_KEY".to_string(), json!(token));
                                        updated = true;
                                    }
                                    if !updated {
                                        obj.insert(token_key.to_string(), json!(token));
                                    }
                                } else {
                                    obj.insert(token_key.to_string(), json!(token));
                                }
                            }
                            None => {
                                // 至少写入一份可用的 Token
                                if provider.settings_config.is_null() {
                                    provider.settings_config = json!({});
                                }

                                if let Some(root) = provider.settings_config.as_object_mut() {
                                    root.insert("env".to_string(), json!({ token_key: token }));
                                } else {
                                    log::warn!(
                                        "Claude provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                                    );
                                }
                            }
                        }

                        if let Err(e) = svc.db.update_provider_settings_config(
                            "claude",
                            &provider_id,
                            &provider.settings_config,
                        ) {
                            log::warn!("同步 Claude Token 到数据库失败: {e}");
                        } else {
                            log::info!("已同步 Claude Token 到数据库 (provider: {provider_id})");
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl TakeoverLive for CodexLive {
    fn label(&self) -> &'static str {
        "Codex"
    }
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
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), String> {
        let proxy_codex_base_url = urls.proxy_codex_base_url.as_str();
        match mode {
            TakeoverMode::Strict => {
                let mut live_config = svc.read_codex_live()?;
                let codex_provider = svc.require_current_provider_for_app(&AppType::Codex)?;
                ProxyService::apply_codex_takeover_fields_for_provider(
                    &mut live_config,
                    proxy_codex_base_url,
                    &codex_provider,
                )?;

                svc.write_codex_takeover_live_for_provider(&live_config, Some(&codex_provider))?;
                log::info!("Codex Live 配置已接管，代理地址: {proxy_codex_base_url}");
            }
            TakeoverMode::BestEffort => {
                if let Ok(mut live_config) = svc.read_codex_live() {
                    let codex_provider = svc.require_current_provider_for_app(&AppType::Codex)?;
                    ProxyService::apply_codex_takeover_fields_for_provider(
                        &mut live_config,
                        proxy_codex_base_url,
                        &codex_provider,
                    )?;

                    svc.write_codex_takeover_live_for_provider(
                        &live_config,
                        Some(&codex_provider),
                    )?;
                }
            }
        }
        Ok(())
    }
    fn live_matches_proxy(&self, svc: &ProxyService, urls: &TakeoverUrls) -> Result<bool, String> {
        let proxy_codex_base_url = urls.proxy_codex_base_url.as_str();
        let config = svc.read_codex_live()?;
        let base_url_matches = config
            .get("config")
            .and_then(|value| value.as_str())
            .is_some_and(|config_text| {
                ProxyService::codex_config_has_base_url_matching(config_text, |url| {
                    ProxyService::proxy_urls_match(url, proxy_codex_base_url)
                })
            });
        Ok(ProxyService::is_codex_live_taken_over(&config) && base_url_matches)
    }
    fn sync_live_to_provider(&self, svc: &ProxyService, live_config: &Value) -> Result<(), String> {
        let provider_id = crate::settings::get_effective_current_provider(&svc.db, &AppType::Codex)
            .map_err(|e| format!("获取 Codex 当前供应商失败: {e}"))?;

        if let Some(provider_id) = provider_id {
            if let Ok(Some(mut provider)) = svc.db.get_provider_by_id(&provider_id, "codex") {
                // The built-in official row is a routing capability, not
                // a credential store. Its auth must remain empty even
                // when the live Codex login uses OPENAI_API_KEY mode.
                if crate::proxy::providers::is_codex_official_provider(&provider) {
                    return Ok(());
                }
                if let Some(token) = live_config
                    .get("auth")
                    .and_then(|v| v.get("OPENAI_API_KEY"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty() && *s != PROXY_TOKEN_PLACEHOLDER)
                {
                    if let Some(auth_obj) = provider
                        .settings_config
                        .get_mut("auth")
                        .and_then(|v| v.as_object_mut())
                    {
                        auth_obj.insert("OPENAI_API_KEY".to_string(), json!(token));
                    } else {
                        if provider.settings_config.is_null() {
                            provider.settings_config = json!({});
                        }

                        if let Some(root) = provider.settings_config.as_object_mut() {
                            root.insert("auth".to_string(), json!({ "OPENAI_API_KEY": token }));
                        } else {
                            log::warn!(
                                "Codex provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                            );
                        }
                    }

                    if let Err(e) = svc.db.update_provider_settings_config(
                        "codex",
                        &provider_id,
                        &provider.settings_config,
                    ) {
                        log::warn!("同步 Codex Token 到数据库失败: {e}");
                    } else {
                        log::info!("已同步 Codex Token 到数据库 (provider: {provider_id})");
                    }
                }
            }
        }
        Ok(())
    }
}

impl TakeoverLive for GeminiLive {
    fn label(&self) -> &'static str {
        "Gemini"
    }
    /// Gemini takeover 仅修改 .env；settings.json（含 mcpServers）保持原样。
    fn backup_payload(&self, effective_settings: &Value) -> Value {
        if let Some(env) = effective_settings.get("env") {
            json!({ "env": env })
        } else {
            json!({ "env": {} })
        }
    }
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
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), String> {
        let proxy_url = urls.proxy_url.as_str();
        match mode {
            TakeoverMode::Strict => {
                let mut live_config = svc.read_gemini_live()?;

                ProxyService::apply_gemini_takeover_fields(&mut live_config, proxy_url);

                svc.write_gemini_live(&live_config)?;
                log::info!("Gemini Live 配置已接管，代理地址: {proxy_url}");
            }
            TakeoverMode::BestEffort => {
                if let Ok(mut live_config) = svc.read_gemini_live() {
                    ProxyService::apply_gemini_takeover_fields(&mut live_config, proxy_url);

                    let _ = svc.write_gemini_live(&live_config);
                }
            }
        }
        Ok(())
    }
    fn live_matches_proxy(&self, svc: &ProxyService, urls: &TakeoverUrls) -> Result<bool, String> {
        let proxy_url = urls.proxy_url.as_str();
        let config = svc.read_gemini_live()?;
        let base_url_matches = config
            .get("env")
            .and_then(|value| value.get("GOOGLE_GEMINI_BASE_URL"))
            .and_then(|value| value.as_str())
            .is_some_and(|url| ProxyService::proxy_urls_match(url, proxy_url));
        Ok(ProxyService::is_gemini_live_taken_over(&config) && base_url_matches)
    }
    fn sync_live_to_provider(&self, svc: &ProxyService, live_config: &Value) -> Result<(), String> {
        let provider_id =
            crate::settings::get_effective_current_provider(&svc.db, &AppType::Gemini)
                .map_err(|e| format!("获取 Gemini 当前供应商失败: {e}"))?;

        if let Some(provider_id) = provider_id {
            if let Ok(Some(mut provider)) = svc.db.get_provider_by_id(&provider_id, "gemini") {
                if let Some(token) = live_config
                    .get("env")
                    .and_then(|v| v.get("GEMINI_API_KEY"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty() && *s != PROXY_TOKEN_PLACEHOLDER)
                {
                    if let Some(env_obj) = provider
                        .settings_config
                        .get_mut("env")
                        .and_then(|v| v.as_object_mut())
                    {
                        env_obj.insert("GEMINI_API_KEY".to_string(), json!(token));
                    } else {
                        if provider.settings_config.is_null() {
                            provider.settings_config = json!({});
                        }

                        if let Some(root) = provider.settings_config.as_object_mut() {
                            root.insert("env".to_string(), json!({ "GEMINI_API_KEY": token }));
                        } else {
                            log::warn!(
                                "Gemini provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                            );
                        }
                    }

                    if let Err(e) = svc.db.update_provider_settings_config(
                        "gemini",
                        &provider_id,
                        &provider.settings_config,
                    ) {
                        log::warn!("同步 Gemini Token 到数据库失败: {e}");
                    } else {
                        log::info!("已同步 Gemini Token 到数据库 (provider: {provider_id})");
                    }
                }
            }
        }
        Ok(())
    }
}

impl TakeoverLive for GrokLive {
    fn label(&self) -> &'static str {
        "Grok Build"
    }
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
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), String> {
        let proxy_grok_base_url = urls.proxy_grok_base_url.as_str();
        match mode {
            TakeoverMode::Strict => {
                let mut live_config = svc.read_grok_live()?;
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
    fn live_matches_proxy(&self, svc: &ProxyService, urls: &TakeoverUrls) -> Result<bool, String> {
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
    fn sync_live_to_provider(&self, svc: &ProxyService, live_config: &Value) -> Result<(), String> {
        let provider_id =
            crate::settings::get_effective_current_provider(&svc.db, &AppType::GrokBuild)
                .map_err(|e| format!("获取 Grok Build 当前供应商失败: {e}"))?;

        if let Some(provider_id) = provider_id {
            if let Ok(Some(mut provider)) = svc.db.get_provider_by_id(&provider_id, "grokbuild") {
                let live_config_toml = live_config
                    .get("config")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if let Some(token) = crate::grok_config::extract_inline_api_key(live_config_toml) {
                    if !token.is_empty() && token != PROXY_TOKEN_PLACEHOLDER {
                        if let Some(provider_config) = provider
                            .settings_config
                            .get("config")
                            .and_then(Value::as_str)
                        {
                            let updated =
                                crate::grok_config::update_api_key(provider_config, &token)
                                    .map_err(|e| format!("更新 Grok Build API Key 失败: {e}"))?;
                            provider.settings_config["config"] = json!(updated);
                            svc.db
                                .update_provider_settings_config(
                                    "grokbuild",
                                    &provider_id,
                                    &provider.settings_config,
                                )
                                .map_err(|e| format!("同步 Grok Build Token 到数据库失败: {e}"))?;
                        }
                    }
                }
            }
        }
        Ok(())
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
    fn backup_payload_keeps_whole_document_except_gemini_env_only() {
        let settings = json!({"env": {"K": "v"}, "config": {"mcpServers": {}}});
        for app in [AppType::Claude, AppType::Codex, AppType::GrokBuild] {
            let live = takeover_live(&app).unwrap();
            assert_eq!(live.backup_payload(&settings), settings, "{}", live.label());
        }
        let gemini = takeover_live(&AppType::Gemini).unwrap();
        assert_eq!(gemini.label(), "Gemini");
        assert_eq!(gemini.backup_payload(&settings), json!({"env": {"K": "v"}}));
        assert_eq!(gemini.backup_payload(&json!({})), json!({"env": {}}));
    }

    #[test]
    fn labels_match_legacy_log_names() {
        let labels: Vec<_> = TAKEOVER_APPS.iter().map(|t| t.label()).collect();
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
