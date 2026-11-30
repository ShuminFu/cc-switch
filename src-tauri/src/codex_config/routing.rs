//! Official proxy route and unified session-bucket edits on config.toml.
//!
//! Split out of `codex_config.rs` (REF-08).

use super::*;

/// `[model_providers.custom]` entry that makes an official (ChatGPT OAuth)
/// provider behave like Codex's built-in `openai` entry while running under
/// the shared custom id: `requires_openai_auth` routes auth to the ChatGPT
/// login in `auth.json` (base_url then defaults to the official Codex
/// backend), `name = "OpenAI"` keeps Codex's `is_openai()` feature gates
/// (web search, remote compaction), and `supports_websockets` restores the
/// built-in default that custom entries otherwise lose.
pub(super) fn codex_official_provider_table(
    base_url: Option<&str>,
    supports_websockets: bool,
) -> ::toml_edit::Table {
    let mut table = ::toml_edit::Table::new();
    table["name"] = ::toml_edit::value("OpenAI");
    table["requires_openai_auth"] = ::toml_edit::value(true);
    table["supports_websockets"] = ::toml_edit::value(supports_websockets);
    table["wire_api"] = ::toml_edit::value("responses");
    if let Some(base_url) = base_url {
        table["base_url"] = ::toml_edit::value(base_url.trim_end_matches('/'));
    }
    table
}

pub(super) fn codex_unified_official_provider_table() -> ::toml_edit::Table {
    codex_official_provider_table(None, true)
}

pub(super) fn remove_codex_proxy_placeholders_from_providers(providers: &mut ::toml_edit::Table) {
    for (_, item) in providers.iter_mut() {
        if let Some(table) = item.as_table_mut() {
            remove_proxy_token_header(table);
            let should_remove = table
                .get("experimental_bearer_token")
                .and_then(|item| item.as_str())
                .is_some_and(crate::proxy::access_token::is_proxy_token);
            if should_remove {
                table.remove("experimental_bearer_token");
            }
        } else if let Some(table) = item.as_inline_table_mut() {
            let should_remove = table
                .get("experimental_bearer_token")
                .and_then(|value| value.as_str())
                .is_some_and(crate::proxy::access_token::is_proxy_token);
            if should_remove {
                table.remove("experimental_bearer_token");
            }
        }
    }
}

/// Project the built-in Codex official provider through the local proxy while
/// keeping authentication owned by Codex itself.
///
/// The resulting custom provider explicitly opts into OpenAI authentication,
/// so Codex forwards its existing ChatGPT login to the local `/responses`
/// endpoint.  No API key or bearer placeholder is written to `auth.json`.
pub fn apply_codex_official_proxy_route(
    config_text: &str,
    proxy_base_url: &str,
) -> Result<String, AppError> {
    let mut doc = config_text
        .parse::<DocumentMut>()
        .map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?;

    // A third-party takeover may have left the proxy placeholder in config.toml.
    // The official route must use Codex's native OpenAI login instead.
    doc.as_table_mut().remove("experimental_bearer_token");
    doc["model_provider"] = ::toml_edit::value(CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID);

    let mut providers = match doc.as_table_mut().remove("model_providers") {
        Some(item) => item.into_table().map_err(|_| {
            AppError::Message(
                "Invalid Codex config.toml: model_providers must be a table".to_string(),
            )
        })?,
        None => {
            let mut table = ::toml_edit::Table::new();
            table.set_implicit(true);
            table
        }
    };

    // Clean only CC Switch's placeholder from every stale provider table. Real
    // user bearer tokens are preserved, as are all unrelated provider fields.
    remove_codex_proxy_placeholders_from_providers(&mut providers);

    // The local proxy currently exposes HTTP/SSE, not Codex websocket routes.
    let table = codex_official_provider_table(Some(proxy_base_url), false);

    providers.insert(
        CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID,
        ::toml_edit::Item::Table(table),
    );
    doc["model_providers"] = ::toml_edit::Item::Table(providers);
    Ok(doc.to_string())
}

/// Whether a live Codex config is the official route projected by CC Switch.
pub fn codex_config_has_official_proxy_route(config_text: &str) -> bool {
    if !config_text.contains(CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID) {
        return false;
    }
    config_text
        .parse::<DocumentMut>()
        .ok()
        .and_then(|doc| {
            doc.get("model_provider")
                .and_then(|item| item.as_str())
                .map(str::to_string)
        })
        .as_deref()
        == Some(CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID)
}

/// Remove only the official takeover route owned by CC Switch. This is a
/// last-resort crash cleanup when no live backup or provider SSOT is usable.
pub fn remove_codex_official_proxy_route(config_text: &str) -> Result<String, AppError> {
    let mut doc = config_text
        .parse::<DocumentMut>()
        .map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?;
    if doc.get("model_provider").and_then(|item| item.as_str())
        != Some(CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID)
    {
        return Ok(config_text.to_string());
    }

    doc.as_table_mut().remove("model_provider");
    if let Some(item) = doc.as_table_mut().remove("model_providers") {
        let mut providers = item.into_table().map_err(|_| {
            AppError::Message(
                "Invalid Codex config.toml: model_providers must be a table".to_string(),
            )
        })?;
        providers.remove(CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID);
        remove_codex_proxy_placeholders_from_providers(&mut providers);
        if !providers.is_empty() {
            doc["model_providers"] = ::toml_edit::Item::Table(providers);
        }
    }
    Ok(doc.to_string())
}

pub(super) fn table_matches_codex_unified_official_provider(table: &::toml_edit::Table) -> bool {
    table.len() == 4
        && table.get("name").and_then(|item| item.as_str()) == Some("OpenAI")
        && table
            .get("requires_openai_auth")
            .and_then(|item| item.as_bool())
            == Some(true)
        && table
            .get("supports_websockets")
            .and_then(|item| item.as_bool())
            == Some(true)
        && table.get("wire_api").and_then(|item| item.as_str()) == Some("responses")
}

/// 统一 Codex 会话历史：把官方供应商的 live 配置改写为以共享的
/// `custom` model_provider 标识运行（认证仍走 `auth.json` 的 ChatGPT 登录），
/// 使开关开启后创建的官方会话与第三方会话共用同一个 resume 历史桶。
///
/// 两种情况拒绝注入、原样返回：
/// - 配置已有显式 `model_provider`：用户手工指定的路由不被覆盖；
/// - 配置已有形态不同的 `[model_providers.custom]` 表：设置 `model_provider`
///   会激活这张我们不认识的表（可能带第三方 base_url/token，会把 ChatGPT
///   OAuth 流量路由到错误后端），宁可让开关对该配置不生效。
pub fn inject_codex_unified_session_bucket(config_text: &str) -> Result<String, AppError> {
    let mut doc = config_text
        .parse::<DocumentMut>()
        .map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?;

    if doc.get("model_provider").is_some() {
        return Ok(config_text.to_string());
    }

    let existing_custom_conflicts = doc
        .get("model_providers")
        .and_then(|item| item.as_table())
        .and_then(|providers| providers.get(CC_SWITCH_CODEX_MODEL_PROVIDER_ID))
        .and_then(|item| item.as_table())
        .is_some_and(|table| !table_matches_codex_unified_official_provider(table));
    if existing_custom_conflicts {
        log::warn!(
            "官方 Codex 配置已存在自定义 [model_providers.custom]，跳过统一会话路由注入以避免激活未知路由"
        );
        return Ok(config_text.to_string());
    }

    doc["model_provider"] = ::toml_edit::value(CC_SWITCH_CODEX_MODEL_PROVIDER_ID);

    if doc.get("model_providers").is_none() {
        let mut parent = ::toml_edit::Table::new();
        parent.set_implicit(true);
        doc["model_providers"] = ::toml_edit::Item::Table(parent);
    }
    if let Some(providers) = doc["model_providers"].as_table_mut() {
        if !providers.contains_key(CC_SWITCH_CODEX_MODEL_PROVIDER_ID) {
            providers.insert(
                CC_SWITCH_CODEX_MODEL_PROVIDER_ID,
                ::toml_edit::Item::Table(codex_unified_official_provider_table()),
            );
        }
    }
    Ok(doc.to_string())
}

/// `inject_codex_unified_session_bucket` 的反向操作：从配置文本里剥掉注入的
/// 统一会话路由，保证切换回填不会把它带进数据库的存储配置（关闭开关后
/// 切换即可完全还原）。仅当形态与注入产物完全一致时才剥离；第三方模板和
/// 用户自定义的 `custom` 条目（带 base_url 等差异字段）原样保留。
pub fn strip_codex_unified_session_bucket(config_text: &str) -> Result<String, AppError> {
    if !config_text.contains("model_provider") {
        return Ok(config_text.to_string());
    }
    let mut doc = config_text
        .parse::<DocumentMut>()
        .map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?;

    if doc.get("model_provider").and_then(|item| item.as_str())
        != Some(CC_SWITCH_CODEX_MODEL_PROVIDER_ID)
    {
        return Ok(config_text.to_string());
    }
    let matches_injected = doc
        .get("model_providers")
        .and_then(|item| item.as_table())
        .and_then(|providers| providers.get(CC_SWITCH_CODEX_MODEL_PROVIDER_ID))
        .and_then(|item| item.as_table())
        .is_some_and(table_matches_codex_unified_official_provider);
    if !matches_injected {
        return Ok(config_text.to_string());
    }

    doc.as_table_mut().remove("model_provider");
    let providers_empty = doc["model_providers"]
        .as_table_mut()
        .map(|providers| {
            providers.remove(CC_SWITCH_CODEX_MODEL_PROVIDER_ID);
            providers.is_empty()
        })
        .unwrap_or(false);
    if providers_empty {
        doc.as_table_mut().remove("model_providers");
    }
    Ok(doc.to_string())
}

/// 统一会话开关开启时，把官方供应商 `{ auth, config }` 设置对象中的
/// config 文本注入共享 custom 路由；开关关闭或非官方供应商时不做改动。
///
/// 普通 live 写入（`write_codex_live_for_provider`）与代理接管备份
/// （`update_live_backup_from_provider`）两条落盘路径共用：接管期间
/// live 归代理所有，注入必须进备份，接管释放恢复的 live 才带统一路由。
pub fn apply_codex_unified_session_bucket_to_settings(
    category: Option<&str>,
    settings: &mut Value,
) -> Result<(), AppError> {
    if category != Some("official") || !crate::settings::unify_codex_session_history() {
        return Ok(());
    }
    let config_text = settings
        .get("config")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let injected = inject_codex_unified_session_bucket(&config_text)?;
    if injected != config_text {
        if let Some(obj) = settings.as_object_mut() {
            obj.insert("config".to_string(), Value::String(injected));
        }
    }
    Ok(())
}

/// Backfill helper: strip the unified-session injection from a live
/// `{ auth, config }` settings object before it is stored back to the DB.
pub fn strip_codex_unified_session_bucket_from_settings(
    settings: &mut Value,
) -> Result<(), AppError> {
    let Some(config_text) = settings
        .get("config")
        .and_then(|value| value.as_str())
        .map(str::to_string)
    else {
        return Ok(());
    };
    let stripped = strip_codex_unified_session_bucket(&config_text)?;
    if stripped != config_text {
        if let Some(obj) = settings.as_object_mut() {
            obj.insert("config".to_string(), Value::String(stripped));
        }
    }
    Ok(())
}

/// FEAT-03 header carrying the proxy access token for Codex model providers.
const PROXY_TOKEN_HEADER: &str = "x-cc-switch-token";

/// Drop CC Switch's proxy-token entry from a provider's `http_headers`,
/// removing the table when nothing else is left in it.
fn remove_proxy_token_header(table: &mut ::toml_edit::Table) {
    let now_empty = match table.get_mut("http_headers") {
        Some(item) => {
            if let Some(inline) = item.as_inline_table_mut() {
                inline.remove(PROXY_TOKEN_HEADER);
                inline.is_empty()
            } else if let Some(t) = item.as_table_mut() {
                t.remove(PROXY_TOKEN_HEADER);
                t.is_empty()
            } else {
                false
            }
        }
        None => false,
    };
    if now_empty {
        table.remove("http_headers");
    }
}

/// FEAT-03: make the active Codex model provider send the proxy access token
/// in `x-cc-switch-token` (needed when `Authorization` carries the user's
/// ChatGPT login rather than the token). Existing headers are preserved.
pub fn set_codex_proxy_token_header(config_text: &str, token: &str) -> Result<String, AppError> {
    let mut doc = config_text
        .parse::<DocumentMut>()
        .map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?;
    let Some(provider_key) = doc
        .get("model_provider")
        .and_then(|item| item.as_str())
        .map(str::to_string)
    else {
        return Ok(doc.to_string());
    };
    if doc.get("model_providers").is_none() {
        doc["model_providers"] = ::toml_edit::table();
    }
    let providers = doc["model_providers"].as_table_mut().ok_or_else(|| {
        AppError::Message("Invalid Codex config.toml: model_providers must be a table".to_string())
    })?;
    if !providers.contains_key(&provider_key) {
        providers[&provider_key] = ::toml_edit::table();
    }
    let Some(table) = providers[&provider_key].as_table_mut() else {
        return Ok(doc.to_string());
    };
    match table.get_mut("http_headers") {
        Some(item) if item.is_inline_table() => {
            if let Some(inline) = item.as_inline_table_mut() {
                inline.insert(PROXY_TOKEN_HEADER, token.into());
            }
        }
        Some(item) if item.is_table() => {
            if let Some(t) = item.as_table_mut() {
                t[PROXY_TOKEN_HEADER] = ::toml_edit::value(token);
            }
        }
        _ => {
            let mut inline = ::toml_edit::InlineTable::new();
            inline.insert(PROXY_TOKEN_HEADER, token.into());
            table["http_headers"] = ::toml_edit::value(inline);
        }
    }
    Ok(doc.to_string())
}

/// Remove the FEAT-03 proxy-token header from every Codex model provider.
pub fn strip_codex_proxy_token_headers(config_text: &str) -> Result<String, AppError> {
    let mut doc = config_text
        .parse::<DocumentMut>()
        .map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?;
    if let Some(providers) = doc
        .get_mut("model_providers")
        .and_then(|item| item.as_table_mut())
    {
        for (_, item) in providers.iter_mut() {
            if let Some(table) = item.as_table_mut() {
                remove_proxy_token_header(table);
            }
        }
    }
    Ok(doc.to_string())
}

#[cfg(test)]
mod proxy_token_header_tests {
    use super::*;

    #[test]
    fn header_is_added_to_the_active_provider_and_stripped_again() {
        let input = "model_provider = \"cc\"\n\n[model_providers.cc]\nbase_url = \"http://127.0.0.1:15721/v1\"\nhttp_headers = { \"X-Keep\" = \"1\" }\n";
        let with = set_codex_proxy_token_header(input, "PROXY_MANAGED-t").unwrap();
        let doc: DocumentMut = with.parse().unwrap();
        let headers = doc["model_providers"]["cc"]["http_headers"]
            .as_inline_table()
            .unwrap();
        assert_eq!(
            headers.get("x-cc-switch-token").unwrap().as_str(),
            Some("PROXY_MANAGED-t")
        );
        assert_eq!(headers.get("X-Keep").unwrap().as_str(), Some("1"));

        let without = strip_codex_proxy_token_headers(&with).unwrap();
        let doc: DocumentMut = without.parse().unwrap();
        let headers = doc["model_providers"]["cc"]["http_headers"]
            .as_inline_table()
            .unwrap();
        assert!(headers.get("x-cc-switch-token").is_none());
        assert!(headers.get("X-Keep").is_some());
    }

    #[test]
    fn header_table_is_created_and_removed_when_only_ours() {
        let input = "model_provider = \"cc\"\n";
        let with = set_codex_proxy_token_header(input, "PROXY_MANAGED-t").unwrap();
        assert!(with.contains("x-cc-switch-token"));
        let without = strip_codex_proxy_token_headers(&with).unwrap();
        assert!(!without.contains("http_headers"));
    }
}
