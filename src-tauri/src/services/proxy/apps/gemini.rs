//! Gemini CLI: live `.env` I/O, takeover field rewriting, placeholder cleanup
//! and detection.
//!
//! Everything specific to this app's proxy takeover lives here (REF-01 /
//! REF-02); the app's registry entry (`apps/<app>.rs`) points at
//! [`GeminiLive`].

use crate::services::proxy::app_live::{TakeoverLive, TakeoverMode, TakeoverUrls};
use crate::services::proxy::error::{proxy_err, ProxyServiceError};
use crate::services::proxy::*;

pub(crate) struct GeminiLive;

impl ProxyService {
    pub(in crate::services::proxy) fn read_gemini_live(&self) -> Result<Value, ProxyServiceError> {
        use crate::gemini_config::{env_to_json, get_gemini_env_path, read_gemini_env};

        let env_path = get_gemini_env_path();
        if !env_path.exists() {
            return Err(proxy_err!("takeover.geminiEnvMissing"));
        }

        let env_map =
            read_gemini_env().map_err(|e| proxy_err!("takeover.geminiReadEnvFailed", e))?;
        Ok(env_to_json(&env_map))
    }

    pub(in crate::services::proxy) fn write_gemini_live(
        &self,
        config: &Value,
    ) -> Result<(), ProxyServiceError> {
        use crate::gemini_config::{json_to_env, write_gemini_env_atomic};

        let env_map =
            json_to_env(config).map_err(|e| proxy_err!("takeover.geminiConvertFailed", e))?;
        write_gemini_env_atomic(&env_map)
            .map_err(|e| proxy_err!("takeover.geminiWriteEnvFailed", e))?;
        Ok(())
    }

    pub(in crate::services::proxy) fn cleanup_gemini_takeover_placeholders_in_live(
        &self,
    ) -> Result<(), ProxyServiceError> {
        let mut config = self.read_gemini_live()?;

        let Some(env) = config.get_mut("env").and_then(|v| v.as_object_mut()) else {
            return Ok(());
        };

        if env
            .get("GEMINI_API_KEY")
            .and_then(|v| v.as_str())
            .is_some_and(is_proxy_token)
        {
            env.remove("GEMINI_API_KEY");
        }

        if env
            .get("GOOGLE_GEMINI_BASE_URL")
            .and_then(|v| v.as_str())
            .map(Self::is_local_proxy_url)
            .unwrap_or(false)
        {
            env.remove("GOOGLE_GEMINI_BASE_URL");
        }

        self.write_gemini_live(&config)?;
        Ok(())
    }

    pub(in crate::services::proxy) fn is_gemini_live_taken_over(config: &Value) -> bool {
        let env = match config.get("env").and_then(|v| v.as_object()) {
            Some(env) => env,
            None => return false,
        };
        env.get("GEMINI_API_KEY")
            .and_then(|v| v.as_str())
            .is_some_and(is_proxy_token)
    }

    /// Point Gemini CLI's live env at the local proxy with a placeholder key.
    pub(in crate::services::proxy) fn apply_gemini_takeover_fields(
        live_config: &mut Value,
        proxy_url: &str,
    ) {
        if let Some(env) = live_config.get_mut("env").and_then(|v| v.as_object_mut()) {
            env.insert("GOOGLE_GEMINI_BASE_URL".to_string(), json!(proxy_url));
            env.insert("GEMINI_API_KEY".to_string(), json!(proxy_token()));
        } else {
            live_config["env"] = json!({
                "GOOGLE_GEMINI_BASE_URL": proxy_url,
                "GEMINI_API_KEY": proxy_token()
            });
        }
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
    fn read(&self, svc: &ProxyService) -> Result<Value, ProxyServiceError> {
        svc.read_gemini_live()
    }
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), ProxyServiceError> {
        svc.write_gemini_live(config)
    }
    fn has_proxy_placeholder(&self, config: &Value) -> bool {
        ProxyService::is_gemini_live_taken_over(config)
    }
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), ProxyServiceError> {
        svc.cleanup_gemini_takeover_placeholders_in_live()
    }
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), ProxyServiceError> {
        let proxy_url = urls.proxy_url.as_str();
        match mode {
            TakeoverMode::Strict | TakeoverMode::IfPresent => {
                let Some(mut live_config) = mode.live_config(svc.read_gemini_live())? else {
                    return Ok(());
                };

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
    fn live_matches_proxy(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
    ) -> Result<bool, ProxyServiceError> {
        let proxy_url = urls.proxy_url.as_str();
        let config = svc.read_gemini_live()?;
        let base_url_matches = config
            .get("env")
            .and_then(|value| value.get("GOOGLE_GEMINI_BASE_URL"))
            .and_then(|value| value.as_str())
            .is_some_and(|url| ProxyService::proxy_urls_match(url, proxy_url));
        Ok(ProxyService::is_gemini_live_taken_over(&config) && base_url_matches)
    }
    fn sync_live_to_provider(
        &self,
        svc: &ProxyService,
        live_config: &Value,
    ) -> Result<(), ProxyServiceError> {
        let provider_id =
            crate::settings::get_effective_current_provider(&svc.db, &AppType::Gemini)
                .map_err(|e| proxy_err!("takeover.geminiCurrentFailed", e))?;

        if let Some(provider_id) = provider_id {
            if let Ok(Some(mut provider)) = svc.db.get_provider_by_id(&provider_id, "gemini") {
                if let Some(token) = live_config
                    .get("env")
                    .and_then(|v| v.get("GEMINI_API_KEY"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty() && !is_proxy_token(s))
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
