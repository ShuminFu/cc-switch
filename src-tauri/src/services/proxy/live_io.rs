//! Per-app live file IO and Codex TOML/auth helpers.

use super::*;

impl ProxyService {
    /// 接管 Codex 时，本地客户端必须继续以 Responses wire API 访问代理。
    /// 真实上游是否走 Chat Completions 由 provider 配置决定，并在代理内部转换。
    pub(super) fn apply_codex_proxy_toml_config_for_provider(
        toml_str: &str,
        proxy_url: &str,
        provider: Option<&Provider>,
    ) -> Result<String, String> {
        if provider.is_some_and(crate::proxy::providers::is_codex_official_provider) {
            return crate::codex_config::apply_codex_official_proxy_route(toml_str, proxy_url)
                .map_err(|e| format!("生成 Codex 官方接管配置失败: {e}"));
        }

        let updated = crate::codex_config::update_codex_toml_field(toml_str, "base_url", proxy_url)
            .map_err(|e| format!("更新 Codex 代理地址失败: {e}"))?;
        let mut updated =
            crate::codex_config::update_codex_toml_field(&updated, "wire_api", "responses")
                .map_err(|e| format!("更新 Codex wire_api 失败: {e}"))?;

        if let Some(upstream_model) =
            provider.and_then(crate::proxy::providers::codex_provider_upstream_model)
        {
            updated =
                crate::codex_config::update_codex_toml_field(&updated, "model", &upstream_model)
                    .map_err(|e| format!("更新 Codex 上游模型失败: {e}"))?;
        }

        Ok(updated)
    }

    pub(super) fn apply_codex_takeover_auth_placeholder(
        settings: &mut Value,
        provider: Option<&Provider>,
    ) {
        if provider.is_some_and(crate::proxy::providers::is_codex_official_provider) {
            return;
        }

        if let Some(auth) = settings.get_mut("auth").and_then(|v| v.as_object_mut()) {
            auth.insert("OPENAI_API_KEY".to_string(), json!(PROXY_TOKEN_PLACEHOLDER));
        } else if let Some(root) = settings.as_object_mut() {
            root.insert(
                "auth".to_string(),
                json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
            );
        }
    }

    pub(super) fn apply_codex_takeover_fields_for_provider(
        settings: &mut Value,
        proxy_base_url: &str,
        provider: &Provider,
    ) -> Result<(), String> {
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

    pub(super) fn attach_codex_model_catalog_from_provider(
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

    pub(super) fn read_claude_live(&self) -> Result<Value, String> {
        let path = get_claude_settings_path();
        if !path.exists() {
            return Err("Claude 配置文件不存在".to_string());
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
            return Err(format!(
                "Claude 配置文件格式错误：根节点必须是 JSON 对象（当前为 {kind}），路径: {}",
                path.display()
            ));
        }

        Ok(value)
    }

    /// 每安装唯一的调用方 token（首次使用时生成并存入 settings 表）。
    pub(super) fn proxy_caller_token(&self) -> String {
        crate::proxy::caller_auth::get_or_create_token(self.db.as_ref()).unwrap_or_else(|e| {
            log::error!("读取代理调用方 token 失败，暂用旧占位符: {e}");
            PROXY_TOKEN_PLACEHOLDER.to_string()
        })
    }

    /// 写 live 前把接管占位符替换成调用方 token，CLI 会把它当作 API key 发给代理。
    /// 恢复路径写入的内容不含占位符，替换为空操作。
    pub(super) fn with_caller_token(&self, config: &Value) -> Value {
        let mut stamped = config.clone();
        crate::proxy::caller_auth::stamp_token(&mut stamped, &self.proxy_caller_token());
        stamped
    }

    pub(super) fn write_claude_live(&self, config: &Value) -> Result<(), String> {
        let path = get_claude_settings_path();
        let config = &self.with_caller_token(config);
        let settings = crate::services::provider::sanitize_claude_settings_for_live(config);
        crate::config::write_secret_json_file(&path, &settings)
            .map_err(|e| format!("写入 Claude 配置失败: {e}"))
    }

    pub(super) fn read_codex_live(&self) -> Result<Value, String> {
        crate::codex_config::read_codex_live_settings()
            .map_err(|e| format!("读取 Codex Live 配置失败: {e}"))
    }

    pub(super) fn write_codex_live(&self, config: &Value) -> Result<(), String> {
        self.write_codex_live_verbatim(config)
    }

    pub(super) fn write_codex_live_for_provider(
        &self,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), String> {
        let config = &self.with_caller_token(config);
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
        .map_err(|e| format!("写入 Codex 配置失败: {e}"))
    }

    pub(super) fn codex_auth_has_proxy_placeholder(auth: &Value) -> bool {
        auth.get("OPENAI_API_KEY")
            .and_then(|v| v.as_str())
            .is_some_and(is_proxy_token)
    }

    pub(super) fn write_codex_takeover_live_for_provider(
        &self,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), String> {
        let config = &self.with_caller_token(config);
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
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
            let live_config = if official_passthrough {
                prepared_config
            } else {
                crate::codex_config::prepare_codex_provider_live_config(
                    config.get("auth").unwrap_or(&Value::Null),
                    &prepared_config,
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?
            };
            crate::codex_config::write_codex_live_config_atomic(Some(&live_config))
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
            return Ok(());
        }

        self.write_codex_live_for_provider(config, provider)
    }

    pub(super) fn write_codex_live_verbatim(&self, config: &Value) -> Result<(), String> {
        use crate::codex_config::{get_codex_auth_path, get_codex_config_path};

        let config = &self.with_caller_token(config);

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
        // provider switch rewrites it via write_live_snapshot. Acceptable known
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
            .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;

        match (auth, prepared_cfg.as_deref()) {
            (Some(auth), Some(cfg)) => {
                if auth.as_object().is_some_and(|obj| obj.is_empty()) {
                    // An empty provider snapshot must not destroy an existing
                    // Codex login. This is especially important when takeover
                    // switches from an API-key-backed official session to the
                    // built-in empty `codex-official` seed.
                    let config_path = get_codex_config_path();
                    let _guard = crate::config::lock_config_file(&config_path);
                    crate::config::write_secret_text_file(&config_path, cfg)
                        .map_err(|e| format!("写入 Codex config 失败: {e}"))?;
                } else {
                    crate::codex_config::write_codex_live_atomic(auth, Some(cfg))
                        .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                }
            }
            (Some(auth), None) => {
                let auth_path = get_codex_auth_path();
                crate::config::write_secret_json_file(&auth_path, auth)
                    .map_err(|e| format!("写入 Codex auth 失败: {e}"))?;
            }
            (None, Some(cfg)) => {
                let config_path = get_codex_config_path();
                let _guard = crate::config::lock_config_file(&config_path);
                crate::config::write_secret_text_file(&config_path, cfg)
                    .map_err(|e| format!("写入 Codex config 失败: {e}"))?;
            }
            (None, None) => {}
        }

        Ok(())
    }

    pub(super) fn read_gemini_live(&self) -> Result<Value, String> {
        use crate::gemini_config::{env_to_json, get_gemini_env_path, read_gemini_env};

        let env_path = get_gemini_env_path();
        if !env_path.exists() {
            return Err("Gemini .env 文件不存在".to_string());
        }

        let env_map = read_gemini_env().map_err(|e| format!("读取 Gemini env 失败: {e}"))?;
        Ok(env_to_json(&env_map))
    }

    pub(super) fn write_gemini_live(&self, config: &Value) -> Result<(), String> {
        use crate::gemini_config::{json_to_env, write_gemini_env_atomic};

        let env_map = json_to_env(&self.with_caller_token(config))
            .map_err(|e| format!("转换 Gemini 配置失败: {e}"))?;
        write_gemini_env_atomic(&env_map).map_err(|e| format!("写入 Gemini env 失败: {e}"))?;
        Ok(())
    }

    /// [`Self::read_gemini_live`] plus the file text as it is on disk under
    /// `envRaw`, read once, so a takeover backup restores the file byte for byte
    /// (comments, blank lines, order, `export` prefixes) (CCS-222).
    pub(super) fn read_gemini_live_with_raw(&self) -> Result<Value, String> {
        use crate::gemini_config::{env_to_json, get_gemini_env_path, parse_env_file};

        let env_path = get_gemini_env_path();
        if !env_path.exists() {
            return Err("Gemini .env 文件不存在".to_string());
        }
        let raw =
            std::fs::read_to_string(&env_path).map_err(|e| format!("读取 Gemini env 失败: {e}"))?;
        let mut config = env_to_json(&parse_env_file(&raw));
        config["envRaw"] = json!(raw);
        Ok(config)
    }

    /// Restore the Gemini .env from a takeover backup: its `envRaw` text byte for
    /// byte (a hot switch carries it over to the new provider), or the env map
    /// for backups without it (written before it existed, or rebuilt from one).
    pub(super) fn restore_gemini_live(&self, backup: &Value) -> Result<(), String> {
        match backup.get("envRaw").and_then(Value::as_str) {
            Some(raw) => crate::gemini_config::write_gemini_env_text_atomic(raw)
                .map_err(|e| format!("写入 Gemini env 失败: {e}")),
            None => self.write_gemini_live(backup),
        }
    }

    /// Point the Gemini .env at the proxy by rewriting only its
    /// GOOGLE_GEMINI_BASE_URL and GEMINI_API_KEY lines; every other line stays as
    /// it is (CCS-222).
    pub(super) fn write_gemini_takeover_live(&self, proxy_url: &str) -> Result<(), String> {
        let env_path = crate::gemini_config::get_gemini_env_path();
        let raw =
            std::fs::read_to_string(&env_path).map_err(|e| format!("读取 Gemini env 失败: {e}"))?;
        let token = self.proxy_caller_token();
        let edited = set_env_lines(
            &raw,
            &[
                ("GOOGLE_GEMINI_BASE_URL", proxy_url),
                ("GEMINI_API_KEY", token.as_str()),
            ],
        )?;
        crate::gemini_config::write_gemini_env_text_atomic(&edited)
            .map_err(|e| format!("写入 Gemini env 失败: {e}"))
    }

    /// Whether `app_type`'s live config is missing or does not parse: a problem
    /// every launch would hit again, so a failed startup restore clears the
    /// app's takeover flag for it (CCS-223 follow-up). A live config that reads
    /// fine, or a file that is there but cannot be read (a sharing violation, a
    /// permission error), means the takeover failed for another reason, such as
    /// an IO error writing the file: the flag is kept for the next launch.
    pub(super) fn live_config_is_broken(&self, app_type: &AppType) -> bool {
        let (read, paths) = match app_type {
            AppType::Claude => (
                self.read_claude_live().map(drop),
                vec![get_claude_settings_path()],
            ),
            AppType::Codex => (
                self.read_codex_live().map(drop),
                vec![
                    crate::codex_config::get_codex_auth_path(),
                    crate::codex_config::get_codex_config_path(),
                ],
            ),
            AppType::Gemini => (
                self.read_gemini_live().map(drop),
                vec![crate::gemini_config::get_gemini_env_path()],
            ),
            AppType::GrokBuild => (
                self.read_grok_live().map(drop),
                vec![crate::grok_config::get_grok_config_path()],
            ),
            _ => return false,
        };
        read.is_err()
            && !paths.iter().any(|path| {
                std::fs::read(path).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
            })
    }

    pub(super) fn read_grok_live(&self) -> Result<Value, String> {
        crate::grok_config::read_grok_live_settings()
            .map_err(|e| format!("读取 Grok Build 配置失败: {e}"))
    }

    pub(super) fn write_grok_live(&self, config: &Value) -> Result<(), String> {
        crate::grok_config::write_grok_live_settings(&self.with_caller_token(config))
            .map_err(|e| format!("写入 Grok Build 配置失败: {e}"))
    }

    // ==================== 原有方法 ====================
}

/// The variable a dotenv line assigns (`KEY=...` or `export KEY=...`), with
/// the line's text before the key; None for comments, blank and other lines.
fn env_line_key(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start();
    let rest = match rest.strip_prefix("export") {
        Some(after) if after.starts_with(|c: char| c.is_whitespace()) => after.trim_start(),
        _ => rest,
    };
    let key_len = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let (key, after_key) = rest.split_at(key_len);
    (!key.is_empty() && after_key.trim_start().starts_with('='))
        .then(|| (key, &line[..line.len() - rest.len()]))
}

/// Set dotenv variables in `.env` text line by line: each line assigning one
/// of `updates` (with or without `export`) gets the new value and keeps its
/// prefix and line ending; a variable on no line is appended. Every other byte
/// stays as it is, and so does a line that already holds its new value, with
/// its quoting and inline comment.
fn set_env_lines(raw: &str, updates: &[(&str, &str)]) -> Result<String, String> {
    let assignment = |key: &str, value: &str| {
        let single = std::collections::HashMap::from([(key.to_string(), value.to_string())]);
        crate::gemini_config::serialize_env_file(&single)
            .map_err(|e| format!("生成 Gemini env 行失败: {e}"))
    };
    let newline = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let mut found = vec![false; updates.len()];
    let mut out = String::with_capacity(raw.len() + 128);
    for line in raw.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = &line[body.len()..];
        let update = env_line_key(body).and_then(|(key, prefix)| {
            updates
                .iter()
                .position(|(name, _)| *name == key)
                .map(|position| (position, prefix))
        });
        match update {
            Some((position, prefix)) => {
                found[position] = true;
                let (key, value) = updates[position];
                let current = crate::gemini_config::parse_env_file(body);
                if current.get(key).map(String::as_str) == Some(value) {
                    out.push_str(line);
                } else {
                    out.push_str(prefix);
                    out.push_str(&assignment(key, value)?);
                    out.push_str(ending);
                }
            }
            None => out.push_str(line),
        }
    }
    for ((key, value), found) in updates.iter().zip(found) {
        if found {
            continue;
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.push_str(&assignment(key, value)?);
        out.push_str(newline);
    }
    Ok(out)
}

/// Where a Gemini takeover backup records the variables the provider config
/// (with the common config) set in its `envRaw` text: from the takeover start,
/// then from each rebuild. A rebuild drops the lines of those the new config
/// lacks, whatever changed first: the provider, the common config or the whole
/// database (CCS-222 follow-up).
pub(super) const GEMINI_PROVIDER_ENV_KEYS: &str = "providerEnvKeys";

/// `env`'s variable names, sorted, for [`GEMINI_PROVIDER_ENV_KEYS`].
pub(super) fn provider_env_keys_json(env: &std::collections::HashMap<String, String>) -> Value {
    let mut keys: Vec<&str> = env.keys().map(String::as_str).collect();
    keys.sort_unstable();
    json!(keys)
}

/// Move a takeover backup's `.env` text from the outgoing provider's variables
/// to the incoming provider's (CCS-222 follow-up): each variable of `new_env`
/// is set on its lines (appended in key order when it is on none), the lines
/// of a variable the outgoing config set (`previous_keys`) and `new_env` lacks
/// are dropped, and every other line stays as it is: comments, blank lines,
/// `export` prefixes and the user's own variables.
pub(super) fn carry_env_text_to_provider(
    raw: &str,
    previous_keys: &std::collections::HashSet<String>,
    new_env: &std::collections::HashMap<String, String>,
) -> Result<String, String> {
    let dropped = |key: &str| previous_keys.contains(key) && !new_env.contains_key(key);
    let kept: String = raw
        .split_inclusive('\n')
        .filter(|line| {
            env_line_key(line.trim_end_matches(['\r', '\n'])).is_none_or(|(key, _)| !dropped(key))
        })
        .collect();
    let mut updates: Vec<(&str, &str)> = new_env
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    updates.sort_unstable();
    set_env_lines(&kept, &updates)
}

#[cfg(test)]
mod env_line_tests {
    use super::{carry_env_text_to_provider, set_env_lines};

    #[test]
    fn only_the_assigned_lines_change() {
        let raw = "# Gemini\n\nexport FOO=bar\n  export GEMINI_API_KEY=k # mine\nGOOGLE_GEMINI_BASE_URL = https://x\nGEMINI_API_KEYS=keep\n";
        let edited = set_env_lines(
            raw,
            &[
                ("GOOGLE_GEMINI_BASE_URL", "http://127.0.0.1:1"),
                ("GEMINI_API_KEY", "tok"),
            ],
        )
        .unwrap();
        assert_eq!(
            edited,
            "# Gemini\n\nexport FOO=bar\n  export GEMINI_API_KEY=tok\nGOOGLE_GEMINI_BASE_URL=http://127.0.0.1:1\nGEMINI_API_KEYS=keep\n"
        );
    }

    #[test]
    fn a_line_that_already_holds_its_value_stays_as_it_is() {
        let raw = "GEMINI_API_KEY=\"tok\" # proxy\r\nexport GOOGLE_GEMINI_BASE_URL='http://127.0.0.1:1'\nGEMINI_MODEL=pro # mine\n";
        let edited = set_env_lines(
            raw,
            &[
                ("GOOGLE_GEMINI_BASE_URL", "http://127.0.0.1:1"),
                ("GEMINI_API_KEY", "tok"),
                ("GEMINI_MODEL", "flash"),
            ],
        )
        .unwrap();
        assert_eq!(
            edited,
            "GEMINI_API_KEY=\"tok\" # proxy\r\nexport GOOGLE_GEMINI_BASE_URL='http://127.0.0.1:1'\nGEMINI_MODEL=flash\n"
        );
    }

    #[test]
    fn missing_variables_are_appended_with_the_file_line_ending() {
        assert_eq!(
            set_env_lines("# c\r\nFOO=1", &[("GEMINI_API_KEY", "tok")]).unwrap(),
            "# c\r\nFOO=1\r\nGEMINI_API_KEY=tok\r\n"
        );
        assert_eq!(
            set_env_lines("", &[("A", "1"), ("B", "two words")]).unwrap(),
            "A=1\nB='two words'\n"
        );
    }

    #[test]
    fn carrying_the_text_to_another_provider_keeps_the_users_lines() {
        let env = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect()
        };
        let carried = carry_env_text_to_provider(
            "# mine\nexport FOO=bar\nGEMINI_MODEL=pro # a\nexport GEMINI_API_KEY=a\nGOOGLE_GEMINI_BASE_URL=https://a",
            &["GEMINI_MODEL", "GEMINI_API_KEY", "GOOGLE_GEMINI_BASE_URL"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            &env(&[
                ("GEMINI_API_KEY", "b"),
                ("GOOGLE_GEMINI_BASE_URL", "https://b"),
                ("GOOGLE_CLOUD_PROJECT", "p"),
                ("A_FIRST", "1"),
            ]),
        )
        .unwrap();
        assert_eq!(
            carried,
            "# mine\nexport FOO=bar\nexport GEMINI_API_KEY=b\nGOOGLE_GEMINI_BASE_URL=https://b\nA_FIRST=1\nGOOGLE_CLOUD_PROJECT=p\n"
        );
    }
}
