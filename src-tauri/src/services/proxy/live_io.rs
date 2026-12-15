//! Reading and writing each app's live config files on behalf of the proxy.

use super::*;

impl ProxyService {
    pub(super) fn read_claude_live(&self) -> Result<Value, TakeoverError> {
        let path = get_claude_settings_path();
        if !path.exists() {
            return Err(TakeoverError::new(
                TakeoverErrorKind::LiveRead,
                "Claude 配置文件不存在",
            ));
        }

        let mut value: Value =
            read_json_file(&path).map_err(|e| format!("读取 Claude 配置失败: {e}"))?;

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
            return Err(TakeoverError::new(
                TakeoverErrorKind::LiveRead,
                format!(
                    "Claude 配置文件格式错误：根节点必须是 JSON 对象（当前为 {kind}），路径: {}",
                    path.display()
                ),
            ));
        }

        Ok(value)
    }

    pub(super) fn write_claude_live(&self, config: &Value) -> Result<(), TakeoverError> {
        #[cfg(test)]
        if tests::FAIL_CLAUDE_LIVE_WRITE.with(|fail| fail.get()) {
            return Err(TakeoverError::new(
                TakeoverErrorKind::LiveWrite,
                "写入 Claude 配置失败: injected test failure",
            ));
        }
        let path = get_claude_settings_path();
        let settings = crate::services::provider::sanitize_claude_settings_for_live(config);
        // CCS-037: same gate as ClaudeAdapter::write_live — refuse vault
        // placeholders before touching the file, back up, create it 0600.
        ensure_no_placeholder_in(&path, &settings)?;
        crate::config::backup_live_file("claude", &path);
        crate::config::write_json_file_secret(&path, &settings).map_err(TakeoverError::with(
            TakeoverErrorKind::LiveWrite,
            "写入 Claude 配置失败",
        ))
    }

    pub(super) fn read_codex_live(&self) -> Result<Value, TakeoverError> {
        crate::codex_config::read_codex_live_settings().map_err(TakeoverError::with(
            TakeoverErrorKind::LiveRead,
            "读取 Codex Live 配置失败",
        ))
    }

    pub(super) fn write_codex_live(&self, config: &Value) -> Result<(), TakeoverError> {
        self.write_codex_live_verbatim(config)
    }

    pub(super) fn write_codex_restore_backup(&self, config: &Value) -> Result<(), TakeoverError> {
        let mut config = config.clone();
        let auth_snapshot = self.preserve_codex_oauth_login_on_restore(&mut config)?;
        self.write_codex_live_verbatim_with_auth_guard(&config, Some(&auth_snapshot))
    }

    pub(super) fn write_codex_live_for_provider(
        &self,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), TakeoverError> {
        let Some(provider) = provider else {
            if crate::settings::preserve_codex_official_auth_on_switch() {
                if let (Some(auth), Some(config_str)) = (
                    config.get("auth"),
                    config.get("config").and_then(|v| v.as_str()),
                ) {
                    if auth.get("OPENAI_API_KEY").and_then(|v| v.as_str())
                        == Some(PROXY_TOKEN_PLACEHOLDER)
                    {
                        let live_config = crate::codex_config::prepare_codex_provider_live_config(
                            auth, config_str,
                        )
                        .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                        crate::codex_config::write_codex_live_config_atomic(Some(&live_config))
                            .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                        return Ok(());
                    }
                }
            }

            return self.write_codex_live_verbatim(config);
        };

        let auth = config
            .get("auth")
            .ok_or_else(|| "Codex 配置缺少 auth 字段".to_string())?;
        let config_str = config.get("config").and_then(|v| v.as_str());
        let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(provider);

        crate::codex_config::write_codex_provider_live_with_catalog(
            config,
            provider.category.as_deref(),
            auth,
            config_str,
            profile,
        )
        .map_err(TakeoverError::with(
            TakeoverErrorKind::LiveWrite,
            "写入 Codex 配置失败",
        ))
    }

    pub(super) fn codex_auth_has_proxy_placeholder(auth: &Value) -> bool {
        auth.get("OPENAI_API_KEY").and_then(|v| v.as_str()) == Some(PROXY_TOKEN_PLACEHOLDER)
    }

    /// The login state Codex will observe for `config_text`, as far as
    /// cc-switch can tell without touching the keyring: `Some(true)` signed
    /// in, `Some(false)` signed out, `None` undecidable. Which store Codex
    /// reads is decided first (`cli_auth_credentials_store`), and
    /// `auth.json` is only opened for the one mode that reads it:
    /// - `file` (the default): the file decides — see
    ///   `codex_auth_file_has_login`;
    /// - `ephemeral`: every process starts signed out, whatever is on disk;
    /// - `keyring`: Codex never opens the file (and deletes it after saving
    ///   to the keyring), so the file says nothing — undecidable;
    /// - `auto` (`AutoAuthStorage::load`): the keyring wins whenever it holds
    ///   anything and the file is only a fallback, so even a login in the
    ///   file cannot be ranked without reading the keyring — undecidable;
    /// - anything Codex would reject: undecidable.
    pub(super) fn codex_live_login_state(config_text: &str) -> Option<bool> {
        use crate::codex_config::CodexAuthStoreMode;

        match crate::codex_config::codex_config_auth_store_mode(config_text) {
            CodexAuthStoreMode::File => Some(Self::codex_auth_file_has_login()),
            CodexAuthStoreMode::Ephemeral => Some(false),
            CodexAuthStoreMode::Keyring
            | CodexAuthStoreMode::Auto
            | CodexAuthStoreMode::Unknown => None,
        }
    }

    /// Whether the live `auth.json` holds a login Codex's file store would
    /// load. The takeover placeholder is not a login, and neither are
    /// Bedrock credentials or leftover metadata
    /// (`codex_auth_has_openai_account_material`). A file that is missing,
    /// unreadable or unparsable is "no stored auth" to Codex as well
    /// (`FileAuthStorage::load` fails and `AuthManager::load_auth` swallows
    /// it with `.ok()`), so it means signed out here and must never fail the
    /// takeover write.
    pub(super) fn codex_auth_file_has_login() -> bool {
        let auth = match CodexAuthFileSnapshot::capture().and_then(|snapshot| snapshot.value()) {
            Ok(Some(auth)) => auth,
            Ok(None) => return false,
            Err(error) => {
                log::warn!("Codex auth.json 不可读，按未登录处理: {error}");
                return false;
            }
        };
        !Self::codex_auth_has_proxy_placeholder(&auth)
            && crate::codex_config::codex_auth_has_openai_account_material(&auth)
    }

    pub(super) fn write_codex_takeover_live_for_provider(
        &self,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), TakeoverError> {
        let official_passthrough =
            provider.is_some_and(crate::proxy::providers::is_codex_official_provider);
        let managed_account_id = provider
            .and_then(|provider| provider.meta.as_ref())
            .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
            .filter(|account_id| !account_id.trim().is_empty());
        let managed_official = official_passthrough && managed_account_id.is_some();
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
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
            if managed_official {
                let auth = config
                    .get("auth")
                    .ok_or_else(|| "Codex 托管官方配置缺少 auth 字段".to_string())?;
                // An explicitly managed official account is different from the
                // unbound native-login passthrough: the selected account owns
                // auth.json and must replace any previously active account.
                crate::codex_config::write_codex_live_for_provider(
                    Some("official"),
                    auth,
                    Some(&prepared_config),
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                crate::codex_config::record_codex_managed_oauth_live_auth(
                    auth,
                    managed_account_id
                        .as_deref()
                        .expect("managed official account checked"),
                )
                .map_err(|e| format!("记录 Codex 托管认证标记失败: {e}"))?;
                return Ok(());
            }
            let live_config = if official_passthrough {
                prepared_config
            } else {
                let injected = crate::codex_config::prepare_codex_provider_live_config(
                    config.get("auth").unwrap_or(&Value::Null),
                    &prepared_config,
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                // Takeover never touches auth.json, but it no longer owns the
                // file's presence: a preservation-off direct switch deletes
                // the login before takeover is enabled, and `codex logout`
                // can remove it mid-takeover. The stored card's
                // `requires_openai_auth` (presets carried `true` from the
                // pre-0.149 era) would then trap the TUI in the login screen
                // — Codex decides that screen from the flag and its account
                // probe alone, never from the bearer token — so stamp the
                // flag to the observed login state, exactly as the direct
                // switch does. When the state is undecidable from disk
                // (keyring-backed or auto stores) the card's flag is left
                // alone. Proxy-injected OAuth cards (xai_oauth, copilot) are
                // excluded outright: the effective snapshot already carries
                // the neutralized `false` (`neutralize_codex_proxy_oauth_fallback`)
                // because the official login is never their credential, and
                // a login on disk must not raise it back to `true`.
                let proxy_injected_oauth =
                    provider.is_some_and(Provider::uses_proxy_injected_oauth);
                let live_login_state = if proxy_injected_oauth {
                    None
                } else {
                    Self::codex_live_login_state(&injected)
                };
                match live_login_state {
                    Some(live_has_login) => {
                        crate::codex_config::align_codex_requires_openai_auth_with_login_preservation(
                            &injected,
                            live_has_login,
                        )
                        .map_err(|e| format!("写入 Codex 配置失败: {e}"))?
                    }
                    None => injected,
                }
            };
            crate::codex_config::write_codex_live_config_atomic(Some(&live_config))
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
            return Ok(());
        }

        self.write_codex_live_for_provider(config, provider)
    }

    pub(super) fn write_codex_live_verbatim(&self, config: &Value) -> Result<(), TakeoverError> {
        self.write_codex_live_verbatim_with_auth_guard(config, None)
    }

    pub(super) fn write_codex_live_verbatim_with_auth_guard(
        &self,
        config: &Value,
        expected_auth: Option<&CodexAuthFileSnapshot>,
    ) -> Result<(), TakeoverError> {
        use crate::codex_config::{get_codex_auth_path, get_codex_config_path};

        let auth = config.get("auth");
        let config_str = config.get("config").and_then(|v| v.as_str());

        // CCS-037: refuse vault placeholders before any file is touched, and
        // back up both live files before they are replaced.
        if let Some(auth) = auth {
            ensure_no_placeholder_in(&get_codex_auth_path(), auth)?;
        }
        if let Some(cfg) = config_str {
            ensure_no_placeholder_in(&get_codex_config_path(), &Value::String(cfg.to_string()))?;
        }
        if auth.is_some() {
            crate::config::backup_live_file("codex", &get_codex_auth_path());
        }
        if config_str.is_some() {
            crate::config::backup_live_file("codex", &get_codex_config_path());
        }

        let catalog_snapshot = if expected_auth.is_some()
            && config_str.is_some()
            && config.get("modelCatalog").is_some()
        {
            Some(
                crate::codex_config::CodexModelCatalogFileSnapshot::capture()
                    .map_err(|e| format!("捕获 Codex 模型目录失败: {e}"))?,
            )
        } else {
            None
        };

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
        // provider switch rewrites it via write_live_snapshot. Acceptable known
        // limitation (restore-of-deleted-provider-backup only).
        let prepared_cfg_result = config_str
            .map(|cfg| {
                crate::codex_config::prepare_codex_live_config_text_with_optional_catalog(
                    config,
                    cfg,
                    crate::codex_config::CodexCatalogToolProfile::ProxyChat,
                )
            })
            .transpose()
            .map_err(|e| format!("写入 Codex 配置失败: {e}"));
        let prepared_cfg = match prepared_cfg_result {
            Ok(prepared_cfg) => prepared_cfg,
            Err(error) => {
                if let Some(snapshot) = catalog_snapshot.as_ref() {
                    snapshot.restore().map_err(|rollback_error| {
                        format!("{error}; 回滚 Codex 模型目录失败: {rollback_error}")
                    })?;
                }
                return Err(TakeoverError::new(TakeoverErrorKind::LiveWrite, error));
            }
        };

        let write_result = if let (Some(expected_auth), Some(auth)) = (expected_auth, auth) {
            (|| -> Result<(), String> {
                let replacement = if auth.as_object().is_some_and(Map::is_empty) {
                    None
                } else {
                    // Same rendering as every other auth.json write: an existing
                    // file keeps its style (indentation, trailing newline), so a
                    // takeover round trip restores the original bytes (CCS-059).
                    Some(
                        crate::config::render_json_file(&get_codex_auth_path(), auth)
                            .map_err(|error| format!("序列化 Codex auth 失败: {error}"))?
                            .into_bytes(),
                    )
                };
                let mut transaction = CodexAuthFileTransaction::begin(expected_auth)?;
                if let Err(error) = transaction.install(replacement) {
                    return match transaction.rollback() {
                        Ok(()) => Err(error),
                        Err(rollback_error) => {
                            Err(format!("{error}; 回滚 Codex auth 失败: {rollback_error}"))
                        }
                    };
                }

                let config_result = prepared_cfg.as_deref().map_or(Ok(()), |cfg| {
                    crate::config::write_text_file_secret(&get_codex_config_path(), cfg)
                        .map_err(|error| format!("写入 Codex config 失败: {error}"))
                });
                match config_result {
                    Ok(()) => transaction.commit(),
                    Err(error) => match transaction.rollback() {
                        Ok(()) => Err(error),
                        Err(rollback_error) => {
                            Err(format!("{error}; 回滚 Codex auth 失败: {rollback_error}"))
                        }
                    },
                }
            })()
        } else {
            match (auth, prepared_cfg.as_deref()) {
                (Some(auth), Some(cfg)) => {
                    if auth.as_object().is_some_and(Map::is_empty) {
                        // Unguarded provider writes preserve an existing login;
                        // only restore transactions interpret empty auth as an
                        // exact-generation deletion.
                        crate::config::write_text_file_secret(&get_codex_config_path(), cfg)
                            .map_err(|e| format!("写入 Codex config 失败: {e}"))
                    } else {
                        crate::codex_config::write_codex_live_atomic(auth, Some(cfg))
                            .map_err(|e| format!("写入 Codex 配置失败: {e}"))
                    }
                }
                (Some(auth), None) => {
                    if auth.as_object().is_some_and(Map::is_empty) {
                        Ok(())
                    } else {
                        crate::config::write_json_file_secret(&get_codex_auth_path(), auth)
                            .map_err(|e| format!("写入 Codex auth 失败: {e}"))
                    }
                }
                (None, Some(cfg)) => {
                    crate::config::write_text_file_secret(&get_codex_config_path(), cfg)
                        .map_err(|e| format!("写入 Codex config 失败: {e}"))
                }
                (None, None) => Ok(()),
            }
        };

        if let Err(error) = write_result {
            if let Some(snapshot) = catalog_snapshot.as_ref() {
                snapshot.restore().map_err(|rollback_error| {
                    format!("{error}; 回滚 Codex 模型目录失败: {rollback_error}")
                })?;
            }
            return Err(TakeoverError::new(TakeoverErrorKind::LiveWrite, error));
        }

        Ok(())
    }

    pub(super) fn read_gemini_live(&self) -> Result<Value, TakeoverError> {
        use crate::gemini_config::{env_to_json, get_gemini_env_path, read_gemini_env};

        let env_path = get_gemini_env_path();
        if !env_path.exists() {
            return Err(TakeoverError::new(
                TakeoverErrorKind::LiveRead,
                "Gemini .env 文件不存在",
            ));
        }

        let env_map = read_gemini_env().map_err(|e| format!("读取 Gemini env 失败: {e}"))?;
        Ok(env_to_json(&env_map))
    }

    pub(super) fn write_gemini_live(&self, config: &Value) -> Result<(), TakeoverError> {
        use crate::gemini_config::{json_to_env, write_gemini_env_atomic};

        let env_map = json_to_env(config).map_err(|e| format!("转换 Gemini 配置失败: {e}"))?;
        write_gemini_env_atomic(&env_map).map_err(|e| format!("写入 Gemini env 失败: {e}"))?;
        Ok(())
    }

    pub(super) fn read_grok_live(&self) -> Result<Value, TakeoverError> {
        crate::grok_config::read_grok_live_settings().map_err(TakeoverError::with(
            TakeoverErrorKind::LiveRead,
            "读取 Grok Build 配置失败",
        ))
    }

    pub(super) fn write_grok_live(&self, config: &Value) -> Result<(), TakeoverError> {
        crate::grok_config::write_grok_live_settings(config).map_err(TakeoverError::with(
            TakeoverErrorKind::LiveWrite,
            "写入 Grok Build 配置失败",
        ))
    }
}

/// Refuse a live write whose content still carries an unresolved
/// secrets-vault placeholder (`secrets.placeholderInLiveConfig`), the same
/// check the adapters' secret writers run (CCS-037).
pub(super) fn ensure_no_placeholder_in(
    path: &std::path::Path,
    value: &Value,
) -> Result<(), TakeoverError> {
    let text = match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    crate::adapters::live_file::ensure_no_vault_placeholder(path, &text).map_err(
        TakeoverError::with(TakeoverErrorKind::LiveWrite, "写入配置失败"),
    )
}
