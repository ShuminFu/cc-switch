//! Codex: live `auth.json` + `config.toml` I/O, Responses routing through the
//! proxy, model catalog projection, placeholder cleanup and detection.
//!
//! Everything specific to this app's proxy takeover lives here (REF-01 /
//! REF-02); the app's registry entry (`apps/<app>.rs`) points at
//! [`CodexLive`].

use crate::services::proxy::app_live::{TakeoverLive, TakeoverMode, TakeoverUrls};
use crate::services::proxy::error::{proxy_err, ProxyServiceError};
use crate::services::proxy::*;

pub(crate) struct CodexLive;

impl ProxyService {
    /// 接管 Codex 时，本地客户端必须继续以 Responses wire API 访问代理。
    /// 真实上游是否走 Chat Completions 由 provider 配置决定，并在代理内部转换。
    pub(in crate::services::proxy) fn apply_codex_proxy_toml_config_for_provider(
        toml_str: &str,
        proxy_url: &str,
        provider: Option<&Provider>,
    ) -> Result<String, ProxyServiceError> {
        if provider.is_some_and(crate::proxy::providers::is_codex_official_provider) {
            let routed = crate::codex_config::apply_codex_official_proxy_route(toml_str, proxy_url)
                .map_err(|e| proxy_err!("takeover.codexOfficialConfigFailed", e))?;
            // FEAT-03: Authorization carries the ChatGPT login here, so the
            // proxy access token travels in its own header.
            return crate::codex_config::set_codex_proxy_token_header(&routed, &proxy_token())
                .map_err(|e| proxy_err!("takeover.codexWriteTokenFailed", e));
        }

        let updated = crate::codex_config::update_codex_toml_field(toml_str, "base_url", proxy_url)
            .map_err(|e| proxy_err!("takeover.codexUpdateAddressFailed", e))?;
        let mut updated =
            crate::codex_config::update_codex_toml_field(&updated, "wire_api", "responses")
                .map_err(|e| proxy_err!("takeover.codexUpdateWireApiFailed", e))?;

        if let Some(upstream_model) =
            provider.and_then(crate::proxy::providers::codex_provider_upstream_model)
        {
            updated =
                crate::codex_config::update_codex_toml_field(&updated, "model", &upstream_model)
                    .map_err(|e| proxy_err!("takeover.codexUpdateModelFailed", e))?;
        }

        crate::codex_config::set_codex_proxy_token_header(&updated, &proxy_token())
            .map_err(|e| proxy_err!("takeover.codexWriteTokenFailed", e))
    }

    pub(in crate::services::proxy) fn apply_codex_takeover_auth_placeholder(
        settings: &mut Value,
        provider: Option<&Provider>,
    ) {
        if provider.is_some_and(crate::proxy::providers::is_codex_official_provider) {
            return;
        }

        if let Some(auth) = settings.get_mut("auth").and_then(|v| v.as_object_mut()) {
            auth.insert("OPENAI_API_KEY".to_string(), json!(proxy_token()));
        } else if let Some(root) = settings.as_object_mut() {
            root.insert(
                "auth".to_string(),
                json!({ "OPENAI_API_KEY": proxy_token() }),
            );
        }
    }

    pub(in crate::services::proxy) fn apply_codex_takeover_fields_for_provider(
        settings: &mut Value,
        proxy_base_url: &str,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        Self::apply_codex_takeover_auth_placeholder(settings, Some(provider));
        let config_text = settings
            .get("config")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let projected = Self::apply_codex_proxy_toml_config_for_provider(
            &config_text,
            proxy_base_url,
            Some(provider),
        )?;
        settings["config"] = json!(projected);
        Self::attach_codex_model_catalog_from_provider(settings, Some(provider));
        Ok(())
    }

    pub(in crate::services::proxy) fn attach_codex_model_catalog_from_provider(
        live_config: &mut Value,
        provider: Option<&Provider>,
    ) {
        let Some(provider) = provider else {
            return;
        };

        let model_catalog = provider
            .settings_config
            .get("modelCatalog")
            .cloned()
            .unwrap_or_else(|| json!({ "models": [] }));

        if let Some(root) = live_config.as_object_mut() {
            root.insert("modelCatalog".to_string(), model_catalog);
        }
    }

    pub(in crate::services::proxy) fn read_codex_live(&self) -> Result<Value, ProxyServiceError> {
        crate::codex_config::read_codex_live_settings()
            .map_err(|e| proxy_err!("takeover.codexReadLiveFailed", e))
    }

    pub(in crate::services::proxy) fn write_codex_live(
        &self,
        config: &Value,
    ) -> Result<(), ProxyServiceError> {
        self.write_codex_live_verbatim(config)
    }

    pub(in crate::services::proxy) fn write_codex_live_for_provider(
        &self,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), ProxyServiceError> {
        let Some(provider) = provider else {
            if crate::settings::preserve_codex_official_auth_on_switch() {
                if let (Some(auth), Some(config_str)) = (
                    config.get("auth"),
                    config.get("config").and_then(|v| v.as_str()),
                ) {
                    if auth
                        .get("OPENAI_API_KEY")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_proxy_token)
                    {
                        let live_config = crate::codex_config::prepare_codex_provider_live_config(
                            auth, config_str,
                        )
                        .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))?;
                        crate::codex_config::write_codex_live_config_atomic(Some(&live_config))
                            .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))?;
                        return Ok(());
                    }
                }
            }

            return self.write_codex_live_verbatim(config);
        };

        let auth = config
            .get("auth")
            .ok_or_else(|| proxy_err!("takeover.codexConfigMissingAuth"))?;
        let config_str = config.get("config").and_then(|v| v.as_str());
        let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(provider);

        crate::codex_config::write_codex_provider_live_with_catalog(
            config,
            provider.category.as_deref(),
            auth,
            config_str,
            profile,
        )
        .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))
    }

    pub(in crate::services::proxy) fn codex_auth_has_proxy_placeholder(auth: &Value) -> bool {
        auth.get("OPENAI_API_KEY")
            .and_then(|v| v.as_str())
            .is_some_and(is_proxy_token)
    }

    pub(in crate::services::proxy) fn write_codex_takeover_live_for_provider(
        &self,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), ProxyServiceError> {
        let official_passthrough =
            provider.is_some_and(crate::proxy::providers::is_codex_official_provider);
        let placeholder_auth = config
            .get("auth")
            .is_some_and(Self::codex_auth_has_proxy_placeholder);

        // Takeover must never overwrite Codex's long-lived ChatGPT login. For
        // third-party providers the placeholder is moved into config.toml; for
        // codex-official no placeholder is needed because requires_openai_auth
        // makes Codex supply its native authorization.
        if official_passthrough || placeholder_auth {
            let config_str = config.get("config").and_then(|v| v.as_str()).unwrap_or("");
            let profile = provider
                .map(crate::proxy::providers::resolve_codex_catalog_tool_profile)
                .unwrap_or(crate::codex_config::CodexCatalogToolProfile::ProxyChat);
            let prepared_config =
                crate::codex_config::prepare_codex_live_config_text_with_optional_catalog(
                    config, config_str, profile,
                )
                .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))?;
            let live_config = if official_passthrough {
                prepared_config
            } else {
                crate::codex_config::prepare_codex_provider_live_config(
                    config.get("auth").unwrap_or(&Value::Null),
                    &prepared_config,
                )
                .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))?
            };
            crate::codex_config::write_codex_live_config_atomic(Some(&live_config))
                .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))?;
            return Ok(());
        }

        self.write_codex_live_for_provider(config, provider)
    }

    pub(in crate::services::proxy) fn write_codex_live_verbatim(
        &self,
        config: &Value,
    ) -> Result<(), ProxyServiceError> {
        use crate::codex_config::{get_codex_auth_path, get_codex_config_path};

        let auth = config.get("auth");
        let config_str = config.get("config").and_then(|v| v.as_str());

        // Decide the config.toml text ONCE, before splitting on auth. A stored
        // Codex backup comes in two shapes needing opposite handling:
        //  - snapshot backup (`read_codex_live_settings`): no inline `modelCatalog`;
        //    the config text already carries the live `model_catalog_json` pointer
        //    → keep raw, or projection would strip it.
        //  - provider-rebuilt backup (`update_live_backup_from_provider`): inline
        //    `modelCatalog` (DB SSOT) with a pointer-less config text → project,
        //    or the mapping is lost on restore.
        // The projection decision is orthogonal to auth: a provider-rebuilt backup
        // can pair an inline `modelCatalog` with empty/absent `auth.json` (the key
        // living in the config's `experimental_bearer_token`). Computing it up here
        // keeps every config-writing branch — write-auth, delete-auth, no-auth —
        // consistent instead of letting the empty-auth path skip projection.
        // Verbatim restore has no Provider in hand (we only have the stored
        // backup config), so the catalog tool profile can't be recovered here.
        // Default to ProxyChat: a restored native-direct backup keeps its inline
        // modelCatalog but would not get apply_patch re-stripped until the next
        // provider switch rewrites it via write_live_with_common_config. Acceptable known
        // limitation (restore-of-deleted-provider-backup only).
        let prepared_cfg = config_str
            .map(|cfg| {
                crate::codex_config::prepare_codex_live_config_text_with_optional_catalog(
                    config,
                    cfg,
                    crate::codex_config::CodexCatalogToolProfile::ProxyChat,
                )
            })
            .transpose()
            .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))?;

        match (auth, prepared_cfg.as_deref()) {
            (Some(auth), Some(cfg)) => {
                if auth.as_object().is_some_and(|obj| obj.is_empty()) {
                    // An empty provider snapshot must not destroy an existing
                    // Codex login. This is especially important when takeover
                    // switches from an API-key-backed official session to the
                    // built-in empty `codex-official` seed.
                    let config_path = get_codex_config_path();
                    crate::config::write_text_file(&config_path, cfg)
                        .map_err(|e| proxy_err!("takeover.codexWriteConfigTomlFailed", e))?;
                } else {
                    crate::codex_config::write_codex_live_atomic(auth, Some(cfg))
                        .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))?;
                }
            }
            (Some(auth), None) => {
                let auth_path = get_codex_auth_path();
                write_json_file(&auth_path, auth)
                    .map_err(|e| proxy_err!("takeover.codexWriteAuthFailed", e))?;
            }
            (None, Some(cfg)) => {
                let config_path = get_codex_config_path();
                crate::config::write_text_file(&config_path, cfg)
                    .map_err(|e| proxy_err!("takeover.codexWriteConfigTomlFailed", e))?;
            }
            (None, None) => {}
        }

        Ok(())
    }

    pub(in crate::services::proxy) fn codex_config_has_base_url_matching(
        config_text: &str,
        predicate: impl Fn(&str) -> bool,
    ) -> bool {
        let Ok(doc) = toml::from_str::<toml::Value>(config_text) else {
            return false;
        };

        let active_provider = doc
            .get("model_provider")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|id| !id.is_empty());

        if let Some(provider_id) = active_provider {
            if doc
                .get("model_providers")
                .and_then(|value| value.get(provider_id))
                .and_then(|value| value.get("base_url"))
                .and_then(|value| value.as_str())
                .is_some_and(&predicate)
            {
                return true;
            }
        }

        doc.get("base_url")
            .and_then(|value| value.as_str())
            .is_some_and(predicate)
    }

    pub(in crate::services::proxy) fn cleanup_codex_takeover_placeholders_in_live(
        &self,
    ) -> Result<(), ProxyServiceError> {
        let mut config = self.read_codex_live()?;

        if let Some(auth) = config.get_mut("auth").and_then(|v| v.as_object_mut()) {
            if auth
                .get("OPENAI_API_KEY")
                .and_then(|v| v.as_str())
                .is_some_and(is_proxy_token)
            {
                auth.remove("OPENAI_API_KEY");
            }
        }

        if let Some(cfg_str) = config.get("config").and_then(|v| v.as_str()) {
            let updated = Self::remove_local_toml_base_url(cfg_str);
            let updated =
                crate::codex_config::remove_codex_experimental_bearer_token_if(&updated, |token| {
                    is_proxy_token(token)
                })
                .map_err(|e| proxy_err!("takeover.codexCleanPlaceholderFailed", e))?;
            let updated = crate::codex_config::remove_codex_official_proxy_route(&updated)
                .map_err(|e| proxy_err!("takeover.codexCleanOfficialRouteFailed", e))?;
            let updated = crate::codex_config::strip_codex_proxy_token_headers(&updated)
                .map_err(|e| proxy_err!("takeover.codexCleanTokenHeaderFailed", e))?;
            config["config"] = json!(updated);
        }

        self.write_codex_live(&config)?;
        Ok(())
    }

    /// Remove local proxy base_url from TOML（委托给 codex_config 共享实现）
    pub(in crate::services::proxy) fn remove_local_toml_base_url(toml_str: &str) -> String {
        crate::codex_config::remove_codex_toml_base_url_if(toml_str, Self::is_local_proxy_url)
    }

    pub(in crate::services::proxy) fn codex_live_has_proxy_placeholder(config: &Value) -> bool {
        if config
            .get("auth")
            .and_then(|v| v.as_object())
            .and_then(|auth| auth.get("OPENAI_API_KEY"))
            .and_then(|v| v.as_str())
            .is_some_and(is_proxy_token)
        {
            return true;
        }

        config
            .get("config")
            .and_then(|v| v.as_str())
            .and_then(crate::codex_config::extract_codex_experimental_bearer_token)
            .as_deref()
            .is_some_and(is_proxy_token)
    }

    pub(in crate::services::proxy) fn is_codex_live_taken_over(config: &Value) -> bool {
        Self::codex_live_has_proxy_placeholder(config)
            || config
                .get("config")
                .and_then(|v| v.as_str())
                .is_some_and(crate::codex_config::codex_config_has_official_proxy_route)
    }

    pub async fn sync_codex_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let urls = self.takeover_urls().await?;
        self.sync_codex_live_from_provider_with_urls(&urls, provider)
    }

    fn sync_codex_live_from_provider_with_urls(
        &self,
        urls: &TakeoverUrls,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let existing_live = self.read_codex_live().ok();
        let mut effective_settings = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::Codex,
            provider,
        )
        .map_err(|e| proxy_err!("takeover.buildCodexConfigFailed", e))?;
        if let Some(existing_live) = existing_live.as_ref() {
            Self::preserve_toml_mcp_servers_from_existing_config(
                &mut effective_settings,
                existing_live,
            )?;
        }
        Self::apply_codex_takeover_fields_for_provider(
            &mut effective_settings,
            &urls.proxy_codex_base_url,
            provider,
        )?;

        self.write_codex_takeover_live_for_provider(&effective_settings, Some(provider))?;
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
    fn read(&self, svc: &ProxyService) -> Result<Value, ProxyServiceError> {
        svc.read_codex_live()
    }
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), ProxyServiceError> {
        svc.write_codex_live(config)
    }
    fn has_proxy_placeholder(&self, config: &Value) -> bool {
        ProxyService::is_codex_live_taken_over(config)
    }
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), ProxyServiceError> {
        svc.cleanup_codex_takeover_placeholders_in_live()
    }
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), ProxyServiceError> {
        let proxy_codex_base_url = urls.proxy_codex_base_url.as_str();
        match mode {
            TakeoverMode::Strict | TakeoverMode::IfPresent => {
                let Some(mut live_config) = mode.live_config(svc.read_codex_live())? else {
                    return Ok(());
                };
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
    fn live_matches_proxy(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
    ) -> Result<bool, ProxyServiceError> {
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
    fn backup_merges_existing(&self) -> bool {
        true
    }
    fn merge_existing_into_backup(
        &self,
        settings: &mut Value,
        existing: Option<&Value>,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        if let Some(existing_value) = existing {
            ProxyService::preserve_toml_mcp_servers_from_existing_config(settings, existing_value)?;
            ProxyService::preserve_codex_auth_in_backup(
                settings,
                existing_value,
                crate::proxy::providers::is_codex_official_provider(provider),
            )?;
        }

        // 统一会话开关：备份是接管释放时恢复 live 的来源，官方配置的
        // 共享 custom 路由注入必须落在备份里，否则恢复后开关失效。
        crate::codex_config::apply_codex_unified_session_bucket_to_settings(
            provider.category.as_deref(),
            settings,
        )
        .map_err(|e| proxy_err!("takeover.injectUnifiedRouteFailed", e))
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
        svc.sync_codex_live_from_provider_with_urls(urls, provider)
    }
    /// Model mappings are projected into a generated model_catalog_json file:
    /// refresh takeover-owned Live on save so adding/removing mappings cannot
    /// leave the previous catalog pointer and capabilities active.
    fn resyncs_live_on_save(&self, live_taken_over: bool) -> bool {
        live_taken_over
    }
    fn live_sync_failed(&self, error: ProxyServiceError) -> ProxyServiceError {
        proxy_err!("provider.syncCodexLiveFailed", e = error)
    }
    fn read_live_before_direct_write(
        &self,
        svc: &ProxyService,
    ) -> Option<Result<Value, ProxyServiceError>> {
        Some(
            svc.read_codex_live()
                .map_err(|error| proxy_err!("takeover.codexReadOriginalLiveFailed", error)),
        )
    }
    fn write_live_directly(
        &self,
        svc: &ProxyService,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let effective_settings =
            build_effective_settings_with_common_config(svc.db.as_ref(), &AppType::Codex, provider)
                .map_err(|e| proxy_err!("takeover.buildCodexEffectiveFailed", e))?;
        let auth = effective_settings
            .get("auth")
            .ok_or_else(|| proxy_err!("takeover.codexProviderMissingAuth"))?;
        let config_str = effective_settings.get("config").and_then(|v| v.as_str());
        let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(provider);

        crate::codex_config::write_codex_provider_live_with_catalog(
            &effective_settings,
            provider.category.as_deref(),
            auth,
            config_str,
            profile,
        )
        .map_err(|e| proxy_err!("takeover.codexWriteConfigFailed", e))
    }
    fn restore_live_verbatim(
        &self,
        svc: &ProxyService,
        previous: &Value,
    ) -> Result<(), ProxyServiceError> {
        svc.write_codex_live_verbatim(previous)
    }
    fn sync_live_to_provider(
        &self,
        svc: &ProxyService,
        live_config: &Value,
    ) -> Result<(), ProxyServiceError> {
        let provider_id = crate::settings::get_effective_current_provider(&svc.db, &AppType::Codex)
            .map_err(|e| proxy_err!("takeover.codexCurrentFailed", e))?;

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
                    .filter(|s| !s.is_empty() && !is_proxy_token(s))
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
