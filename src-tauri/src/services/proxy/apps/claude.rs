//! Claude Code: live `settings.json` I/O, takeover field rewriting (base URL,
//! placeholder token, model role aliases), placeholder cleanup and detection.
//!
//! Everything specific to this app's proxy takeover lives here (REF-01 /
//! REF-02); the app's registry entry (`apps/<app>.rs`) points at
//! [`ClaudeLive`].

use crate::services::proxy::app_live::{TakeoverLive, TakeoverMode, TakeoverUrls};
use crate::services::proxy::error::{proxy_err, ProxyServiceError};
use crate::services::proxy::*;

pub(crate) struct ClaudeLive;

impl ProxyService {
    pub(in crate::services::proxy) fn apply_claude_takeover_fields_for_provider(
        config: &mut Value,
        proxy_url: &str,
        provider: &Provider,
    ) {
        let auth_policy = if provider.uses_managed_account_auth() {
            // Codex 系（含仅凭 base_url 识别、无 provider_type meta 的）必须保留
            // ANTHROPIC_AUTH_TOKEN 占位符：Claude Code 缺该键会弹登录提示（#3784）。
            // Copilot 维持仅 API_KEY 占位，避免与 /login 管理的 key 冲突（#1049）。
            ClaudeTakeoverAuthPolicy::ManagedAccount {
                keep_auth_token: !provider.is_github_copilot(),
            }
        } else {
            ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken
        };
        // Copilot/Codex 接管时 live config 可能还是旧供应商；显示模型必须跟随目标 provider。
        let takeover_model_fields = if provider.uses_managed_account_auth() {
            Self::build_claude_takeover_model_fields(&provider.settings_config)
        } else {
            Self::build_claude_takeover_model_fields(config)
        };

        Self::apply_claude_takeover_fields_with_policy_and_models(
            config,
            proxy_url,
            auth_policy,
            takeover_model_fields,
        );
    }

    pub(in crate::services::proxy) fn apply_claude_takeover_fields_with_policy(
        config: &mut Value,
        proxy_url: &str,
        auth_policy: ClaudeTakeoverAuthPolicy,
    ) {
        // 必须在 remove/insert 前 snapshot：避免读到自己刚写入的接管别名。
        let takeover_model_fields = Self::build_claude_takeover_model_fields(config);

        Self::apply_claude_takeover_fields_with_policy_and_models(
            config,
            proxy_url,
            auth_policy,
            takeover_model_fields,
        );
    }

    pub(in crate::services::proxy) fn apply_claude_takeover_fields_with_policy_and_models(
        config: &mut Value,
        proxy_url: &str,
        auth_policy: ClaudeTakeoverAuthPolicy,
        takeover_model_fields: Vec<(&'static str, String)>,
    ) {
        if !config.is_object() {
            *config = json!({});
        }

        let root = config
            .as_object_mut()
            .expect("Claude config should be normalized to an object");
        let env = root.entry("env".to_string()).or_insert_with(|| json!({}));
        if !env.is_object() {
            *env = json!({});
        }

        let env = env
            .as_object_mut()
            .expect("Claude env should be normalized to an object");
        env.insert("ANTHROPIC_BASE_URL".to_string(), json!(proxy_url));

        for key in CLAUDE_MODEL_OVERRIDE_ENV_KEYS {
            env.remove(key);
        }

        for (key, value) in takeover_model_fields {
            env.insert(key.to_string(), Value::String(value));
        }

        let token_keys = [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ];

        match auth_policy {
            ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken => {
                let mut replaced_any = false;
                for key in token_keys {
                    if env.contains_key(key) {
                        env.insert(key.to_string(), json!(proxy_token()));
                        replaced_any = true;
                    }
                }

                if !replaced_any {
                    env.insert("ANTHROPIC_AUTH_TOKEN".to_string(), json!(proxy_token()));
                }
            }
            ClaudeTakeoverAuthPolicy::ManagedAccount { keep_auth_token } => {
                for key in token_keys {
                    env.remove(key);
                }
                // 只注入一个认证键：两者同时存在会触发 Claude Code 的
                // "Both ANTHROPIC_AUTH_TOKEN and ANTHROPIC_API_KEY set" 警告（#4919）。
                // - Codex 系保留 AUTH_TOKEN：缺该键 Claude Code 会弹登录提示（#3784）。
                //   无条件注入而非"已存在才保留"：热切换路径传入的是 provider
                //   settings（预设不含该键），且旧版接管已把存量用户 live 中的键删光。
                // - Copilot 仅 API_KEY：避免与 /login 管理的 key 冲突（#1049）。
                if keep_auth_token {
                    env.insert("ANTHROPIC_AUTH_TOKEN".to_string(), json!(proxy_token()));
                } else {
                    env.insert("ANTHROPIC_API_KEY".to_string(), json!(proxy_token()));
                }
            }
        }
    }

    pub(in crate::services::proxy) fn build_claude_takeover_model_fields(
        config: &Value,
    ) -> Vec<(&'static str, String)> {
        let Some(env) = config.get("env").and_then(Value::as_object) else {
            return Vec::new();
        };

        let default_model = Self::claude_env_string(env, "ANTHROPIC_MODEL");
        let small_fast_model = Self::claude_env_string(env, "ANTHROPIC_SMALL_FAST_MODEL");
        let haiku_model = Self::claude_env_string(env, "ANTHROPIC_DEFAULT_HAIKU_MODEL")
            .or(small_fast_model)
            .or(default_model);
        let sonnet_model = Self::claude_env_string(env, "ANTHROPIC_DEFAULT_SONNET_MODEL")
            .or(default_model)
            .or(small_fast_model);
        let opus_model = Self::claude_env_string(env, "ANTHROPIC_DEFAULT_OPUS_MODEL")
            .or(default_model)
            .or(small_fast_model);
        // Fable 未配置时不写稳定别名；映射侧会 fable→opus 降级（与官方一致）。
        let fable_model = Self::claude_env_string(env, "ANTHROPIC_DEFAULT_FABLE_MODEL");

        let subagent_model = Self::claude_env_string(env, "CLAUDE_CODE_SUBAGENT_MODEL");

        let mut fields = Vec::with_capacity(9);
        Self::push_claude_takeover_role_fields(
            &mut fields,
            env,
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
            CLAUDE_TAKEOVER_HAIKU_MODEL,
            false,
            haiku_model,
        );
        Self::push_claude_takeover_role_fields(
            &mut fields,
            env,
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
            CLAUDE_TAKEOVER_SONNET_MODEL,
            true,
            sonnet_model,
        );
        Self::push_claude_takeover_role_fields(
            &mut fields,
            env,
            "ANTHROPIC_DEFAULT_OPUS_MODEL",
            "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
            CLAUDE_TAKEOVER_OPUS_MODEL,
            true,
            opus_model,
        );
        Self::push_claude_takeover_role_fields(
            &mut fields,
            env,
            "ANTHROPIC_DEFAULT_FABLE_MODEL",
            "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
            CLAUDE_TAKEOVER_FABLE_MODEL,
            true,
            fable_model,
        );
        if let Some(subagent_model) = subagent_model {
            fields.push(("CLAUDE_CODE_SUBAGENT_MODEL", subagent_model.to_string()));
        }
        fields
    }

    pub(in crate::services::proxy) fn push_claude_takeover_role_fields(
        fields: &mut Vec<(&'static str, String)>,
        env: &Map<String, Value>,
        model_key: &'static str,
        name_key: &'static str,
        takeover_model: &'static str,
        supports_one_m: bool,
        upstream_model: Option<&str>,
    ) {
        let Some(upstream_model) = upstream_model else {
            return;
        };

        let mut client_model = takeover_model.to_string();
        if supports_one_m && Self::has_claude_one_m_marker(upstream_model) {
            client_model.push_str(CLAUDE_ONE_M_MARKER_FOR_CLIENT);
        }
        fields.push((model_key, client_model));

        let display_name = Self::claude_env_string(env, name_key)
            .map(str::to_string)
            .unwrap_or_else(|| Self::strip_claude_one_m_marker(upstream_model));
        if !display_name.is_empty() {
            fields.push((name_key, display_name));
        }
    }

    pub(in crate::services::proxy) fn claude_env_string<'a>(
        env: &'a Map<String, Value>,
        key: &str,
    ) -> Option<&'a str> {
        env.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    pub(in crate::services::proxy) fn has_claude_one_m_marker(model: &str) -> bool {
        model
            .trim_end()
            .to_ascii_lowercase()
            .ends_with(crate::claude_desktop_config::ONE_M_CONTEXT_MARKER)
    }

    pub(in crate::services::proxy) fn strip_claude_one_m_marker(model: &str) -> String {
        crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(model)
            .trim()
            .to_string()
    }

    pub(in crate::services::proxy) fn claude_provider_with_effective_settings(
        &self,
        provider: &Provider,
    ) -> Result<Provider, ProxyServiceError> {
        let mut effective_provider = provider.clone();
        effective_provider.settings_config = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::Claude,
            provider,
        )
        .map_err(|e| proxy_err!("takeover.buildClaudeConfigFailed", e))?;
        Ok(effective_provider)
    }

    #[cfg(test)]
    pub(in crate::services::proxy) fn apply_claude_takeover_fields(
        config: &mut Value,
        proxy_url: &str,
    ) {
        Self::apply_claude_takeover_fields_with_policy(
            config,
            proxy_url,
            ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken,
        );
    }

    pub(in crate::services::proxy) fn read_claude_live(&self) -> Result<Value, ProxyServiceError> {
        let path = get_claude_settings_path();
        if !path.exists() {
            return Err(proxy_err!("takeover.claudeConfigMissing"));
        }

        let mut value: Value =
            read_json_file(&path).map_err(|e| proxy_err!("takeover.readClaudeConfigFailed", e))?;

        if value.is_null() {
            value = json!({});
        }

        if !value.is_object() {
            let kind = match &value {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
            };
            return Err(proxy_err!(
                "takeover.claudeConfigRootInvalid",
                kind,
                path = path.display()
            ));
        }

        Ok(value)
    }

    pub(in crate::services::proxy) fn write_claude_live(
        &self,
        config: &Value,
    ) -> Result<(), ProxyServiceError> {
        let path = get_claude_settings_path();
        let settings = crate::services::provider::sanitize_claude_settings_for_live(config);
        write_json_file(&path, &settings)
            .map_err(|e| proxy_err!("takeover.writeClaudeConfigFailed", e))
    }

    pub(in crate::services::proxy) fn cleanup_claude_takeover_placeholders_in_live(
        &self,
    ) -> Result<(), ProxyServiceError> {
        let mut config = self.read_claude_live()?;

        let Some(env) = config.get_mut("env").and_then(|v| v.as_object_mut()) else {
            return Ok(());
        };

        for key in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ] {
            if env
                .get(key)
                .and_then(|v| v.as_str())
                .is_some_and(is_proxy_token)
            {
                env.remove(key);
            }
        }

        if env
            .get("ANTHROPIC_BASE_URL")
            .and_then(|v| v.as_str())
            .map(Self::is_local_proxy_url)
            .unwrap_or(false)
        {
            env.remove("ANTHROPIC_BASE_URL");
        }

        self.write_claude_live(&config)?;
        Ok(())
    }

    pub(in crate::services::proxy) fn is_claude_live_taken_over(config: &Value) -> bool {
        let env = match config.get("env").and_then(|v| v.as_object()) {
            Some(env) => env,
            None => return false,
        };

        for key in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ] {
            if env
                .get(key)
                .and_then(|v| v.as_str())
                .is_some_and(is_proxy_token)
            {
                return true;
            }
        }

        false
    }

    pub async fn sync_claude_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let urls = self.takeover_urls().await?;
        self.sync_claude_live_from_provider_with_urls(&urls, provider)
    }

    fn sync_claude_live_from_provider_with_urls(
        &self,
        urls: &TakeoverUrls,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let effective_provider = self.claude_provider_with_effective_settings(provider)?;
        let mut effective_settings = effective_provider.settings_config.clone();
        Self::apply_claude_takeover_fields_for_provider(
            &mut effective_settings,
            &urls.proxy_url,
            &effective_provider,
        );
        self.write_claude_live(&effective_settings)?;
        Ok(())
    }
}

impl TakeoverLive for ClaudeLive {
    fn label(&self) -> &'static str {
        "Claude"
    }
    fn app(&self) -> AppType {
        AppType::Claude
    }
    fn read(&self, svc: &ProxyService) -> Result<Value, ProxyServiceError> {
        svc.read_claude_live()
    }
    fn write(&self, svc: &ProxyService, config: &Value) -> Result<(), ProxyServiceError> {
        svc.write_claude_live(config)
    }
    fn has_proxy_placeholder(&self, config: &Value) -> bool {
        ProxyService::is_claude_live_taken_over(config)
    }
    fn cleanup_placeholders(&self, svc: &ProxyService) -> Result<(), ProxyServiceError> {
        svc.cleanup_claude_takeover_placeholders_in_live()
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
                let Some(mut live_config) = mode.live_config(svc.read_claude_live())? else {
                    return Ok(());
                };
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
    fn live_matches_proxy(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
    ) -> Result<bool, ProxyServiceError> {
        let proxy_url = urls.proxy_url.as_str();
        let config = svc.read_claude_live()?;
        let base_url_matches = config
            .get("env")
            .and_then(|value| value.get("ANTHROPIC_BASE_URL"))
            .and_then(|value| value.as_str())
            .is_some_and(|url| ProxyService::proxy_urls_match(url, proxy_url));
        Ok(ProxyService::is_claude_live_taken_over(&config) && base_url_matches)
    }
    /// Claude's live file is rebuilt on every hot switch, taken over or not.
    fn resyncs_live_on_hot_switch(&self, _live_taken_over: bool) -> bool {
        true
    }
    fn sync_live_from_provider(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        svc.sync_claude_live_from_provider_with_urls(urls, provider)
    }
    /// Saving the current provider refreshes the proxy-safe live labels.
    fn resyncs_live_on_save(&self, _live_taken_over: bool) -> bool {
        true
    }
    fn live_sync_failed(&self, error: ProxyServiceError) -> ProxyServiceError {
        proxy_err!("provider.syncClaudeLiveFailed", e = error)
    }
    fn sync_live_to_provider(
        &self,
        svc: &ProxyService,
        live_config: &Value,
    ) -> Result<(), ProxyServiceError> {
        let provider_id =
            crate::settings::get_effective_current_provider(&svc.db, &AppType::Claude)
                .map_err(|e| proxy_err!("takeover.claudeCurrentFailed", e))?;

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
                    .filter(|(_, token)| !token.is_empty() && !is_proxy_token(token));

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
