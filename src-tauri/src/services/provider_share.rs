//! FEAT-13: share a provider as a `ccswitch://` deep link.
//!
//! The link carries the provider's display fields and its whole
//! `settingsConfig` as an inline base64 `config`, which the importer already
//! understands. Credentials are removed unless the user explicitly asks to
//! include them:
//! - every JSON key that names a secret (`secret_vault::is_secret_key`) is
//!   dropped, and so is every such key inside TOML strings (Codex `config`);
//! - header containers (`headers`, `http_headers`, `env_http_headers`: Codex
//!   `[model_providers.*]`, OpenCode `options.headers`) lose every header whose
//!   name looks credential-like (Authorization, x-api-key, cookies, ...);
//! - Claude's `ANTHROPIC_CUSTOM_HEADERS` loses such header lines;
//! - URLs lose their user info and credential query params (`key=`,
//!   `api_key=`, `token=`, ...).

use base64::Engine as _;
use serde_json::Value;
use url::Url;

use crate::error::AppError;
use crate::provider::Provider;

/// Keys whose value is a map of HTTP header name -> value.
const HEADER_CONTAINERS: &[&str] = &["headers", "http_headers", "env_http_headers"];

/// Whether an HTTP header (or query param) name looks like it carries a
/// credential.
fn is_credential_header(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase().replace('-', "_");
    crate::secret_vault::is_secret_key(&n)
        || n.contains("auth")
        || n.contains("token")
        || n.contains("cookie")
        || n.contains("session")
        || n == "key"
        || n.ends_with("_key")
        || n.contains("signature")
}

/// `url` without user info and credential query params; `None` when it is
/// not a URL or has nothing to strip.
fn strip_url_credentials(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }
    let mut url = Url::parse(trimmed).ok()?;
    let mut changed = false;
    if !url.username().is_empty() || url.password().is_some() {
        let _ = url.set_username("");
        let _ = url.set_password(None);
        changed = true;
    }
    if url.query().is_some() {
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let kept: Vec<&(String, String)> = pairs
            .iter()
            .filter(|(k, _)| !is_credential_header(k))
            .collect();
        if kept.len() != pairs.len() {
            changed = true;
            if kept.is_empty() {
                url.set_query(None);
            } else {
                url.query_pairs_mut()
                    .clear()
                    .extend_pairs(kept.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            }
        }
    }
    if !changed {
        return None;
    }
    let mut out = url.to_string();
    // `Url` adds a `/` to a bare origin; keep the original shape.
    let had_slash = trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .ends_with('/');
    if !had_slash && url.path() == "/" && out.ends_with('/') {
        out.pop();
    }
    Some(out)
}

/// `ANTHROPIC_CUSTOM_HEADERS` (`Name: value` lines) without credential lines.
fn strip_custom_header_lines(text: &str) -> Option<String> {
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| {
            line.split_once(':')
                .is_none_or(|(name, _)| !is_credential_header(name))
        })
        .collect();
    (kept.len() != text.lines().count()).then(|| kept.join("\n"))
}

fn strip_toml_secrets(text: &str) -> Option<String> {
    let mut doc: toml_edit::DocumentMut = text.parse().ok()?;
    fn strip_item(item: &mut toml_edit::Item) -> bool {
        let mut changed = false;
        if let Some(t) = item.as_table_like_mut() {
            changed |= walk(t, false);
        } else if let Some(arr) = item.as_array_mut() {
            for v in arr.iter_mut() {
                changed |= strip_value(v);
            }
        } else if let Some(v) = item.as_value_mut() {
            changed |= strip_value(v);
        }
        changed
    }
    fn strip_value(v: &mut toml_edit::Value) -> bool {
        match v {
            toml_edit::Value::String(s) => {
                if let Some(clean) = strip_url_credentials(s.value()) {
                    let decor = s.decor().clone();
                    let mut f = toml_edit::Formatted::new(clean);
                    *f.decor_mut() = decor;
                    *s = f;
                    true
                } else {
                    false
                }
            }
            toml_edit::Value::Array(arr) => {
                let mut changed = false;
                for v in arr.iter_mut() {
                    changed |= strip_value(v);
                }
                changed
            }
            toml_edit::Value::InlineTable(t) => walk(t, false),
            _ => false,
        }
    }
    fn walk(table: &mut dyn toml_edit::TableLike, headers: bool) -> bool {
        let mut changed = false;
        let secret_keys: Vec<String> = table
            .iter()
            .filter(|(k, _)| {
                crate::secret_vault::is_secret_key(k) || (headers && is_credential_header(k))
            })
            .map(|(k, _)| k.to_string())
            .collect();
        for k in secret_keys {
            table.remove(&k);
            changed = true;
        }
        for (k, item) in table.iter_mut() {
            if HEADER_CONTAINERS.contains(&k.get()) {
                if let Some(t) = item.as_table_like_mut() {
                    changed |= walk(t, true);
                    continue;
                }
            }
            changed |= strip_item(item);
        }
        changed
    }
    if walk(doc.as_table_mut(), false) {
        Some(doc.to_string())
    } else {
        None
    }
}

/// Removes credentials from a provider config (JSON, with TOML strings).
pub fn strip_secrets(value: &mut Value) {
    strip_json(value, false);
}

fn strip_json(value: &mut Value, headers: bool) {
    match value {
        Value::Object(map) => {
            map.retain(|k, _| {
                !(crate::secret_vault::is_secret_key(k) || (headers && is_credential_header(k)))
            });
            for (k, v) in map.iter_mut() {
                if k == "ANTHROPIC_CUSTOM_HEADERS" {
                    if let Value::String(s) = v {
                        if let Some(clean) = strip_custom_header_lines(s) {
                            *s = clean;
                        }
                    }
                    continue;
                }
                strip_json(v, HEADER_CONTAINERS.contains(&k.as_str()));
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| strip_json(v, false)),
        Value::String(s) => {
            if let Some(clean) = strip_url_credentials(s) {
                *s = clean;
            } else if s.contains('\n') && s.contains('=') {
                if let Some(stripped) = strip_toml_secrets(s) {
                    *s = stripped;
                }
            }
        }
        _ => {}
    }
}

/// Builds the share link. `include_secrets` keeps API keys and tokens in it.
pub fn build_share_link(
    app: &str,
    provider: &Provider,
    include_secrets: bool,
) -> Result<String, AppError> {
    let mut config = provider.settings_config.clone();
    if !include_secrets {
        strip_secrets(&mut config);
    }
    let config_json = serde_json::to_string(&config).map_err(|e| {
        AppError::from(crate::domain_err!(
            crate::services::error::ServiceErrorKind::Serialize,
            "deeplink.share.serializeFailed",
            e
        ))
    })?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(config_json);

    let mut url = Url::parse("ccswitch://v1/import").map_err(|e| {
        AppError::from(crate::domain_err!(
            crate::services::error::ServiceErrorKind::InvalidInput,
            "deeplink.share.linkFailed",
            e
        ))
    })?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("resource", "provider");
        q.append_pair("app", app);
        q.append_pair("name", &provider.name);
        if let Some(homepage) = provider.website_url.as_deref().filter(|s| !s.is_empty()) {
            q.append_pair("homepage", homepage);
        }
        if let Some(notes) = provider.notes.as_deref().filter(|s| !s.is_empty()) {
            q.append_pair("notes", notes);
        }
        if let Some(icon) = provider.icon.as_deref().filter(|s| !s.is_empty()) {
            q.append_pair("icon", icon);
        }
        q.append_pair("config", &encoded);
        q.append_pair("configFormat", "json");
    }
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::AppType;
    use crate::deeplink::provider::build_provider_from_request;
    use crate::deeplink::{parse_and_merge_config, parse_deeplink_url};
    use serde_json::json;
    use std::str::FromStr;

    fn provider(settings: Value) -> Provider {
        Provider {
            id: "p1".into(),
            name: "Relay & Co".into(),
            settings_config: settings,
            website_url: Some("https://relay.example.com".into()),
            category: None,
            created_at: None,
            sort_index: None,
            notes: Some("team relay".into()),
            meta: None,
            icon: Some("anthropic".into()),
            icon_color: None,
            in_failover_queue: false,
        }
    }

    fn import(link: &str, app: &str) -> Provider {
        let request = parse_deeplink_url(link).expect("parse");
        let merged = parse_and_merge_config(&request).expect("merge");
        let app_type = AppType::from_str(app).expect("app");
        build_provider_from_request(&app_type, &merged).expect("build")
    }

    #[test]
    fn claude_round_trip_yields_the_same_provider_minus_secrets() {
        let original = provider(json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-ant-secret-value",
                "ANTHROPIC_BASE_URL": "https://relay.example.com/anthropic",
                "ANTHROPIC_MODEL": "claude-sonnet-4-5",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL": "claude-haiku-4-5",
                "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "32000"
            }
        }));
        let link = build_share_link("claude", &original, false).expect("link");
        assert!(!link.contains("sk-ant-secret-value"));

        let imported = import(&link, "claude");
        assert_eq!(imported.name, original.name);
        assert_eq!(imported.website_url, original.website_url);
        assert_eq!(imported.notes, original.notes);
        assert_eq!(imported.icon, original.icon);

        let mut expected = original.settings_config.clone();
        expected["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("");
        assert_eq!(imported.settings_config, expected);
    }

    #[test]
    fn secrets_are_kept_only_when_asked() {
        let original = provider(json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-ant-secret-value",
                "ANTHROPIC_BASE_URL": "https://relay.example.com"
            }
        }));
        let link = build_share_link("claude", &original, true).expect("link");
        let imported = import(&link, "claude");
        assert_eq!(imported.settings_config, original.settings_config);
    }

    #[test]
    fn codex_toml_and_auth_secrets_are_stripped() {
        let original = provider(json!({
            "auth": { "OPENAI_API_KEY": "sk-codex-secret" },
            "config": "model = \"gpt-5-codex\"\nmodel_provider = \"relay\"\n\n[model_providers.relay]\nbase_url = \"https://gw.example.com/v1\"\nexperimental_bearer_token = \"tok-secret\"\n"
        }));
        let link = build_share_link("codex", &original, false).expect("link");
        let request = parse_deeplink_url(&link).expect("parse");
        let merged = parse_and_merge_config(&request).expect("merge");
        assert_eq!(
            merged.endpoint.as_deref(),
            Some("https://gw.example.com/v1")
        );
        assert_eq!(merged.model.as_deref(), Some("gpt-5-codex"));
        assert!(merged.api_key.as_deref().unwrap_or("").is_empty());

        let mut cfg = original.settings_config.clone();
        strip_secrets(&mut cfg);
        let text = cfg.to_string();
        assert!(!text.contains("sk-codex-secret"));
        assert!(!text.contains("tok-secret"));
        assert!(text.contains("gw.example.com"));
    }

    fn assert_same_display_fields(imported: &Provider, original: &Provider) {
        assert_eq!(imported.name, original.name);
        assert_eq!(imported.website_url, original.website_url);
        assert_eq!(imported.notes, original.notes);
        assert_eq!(imported.icon, original.icon);
    }

    fn codex_provider() -> Provider {
        provider(json!({
            "auth": { "OPENAI_API_KEY": "sk-codex-secret" },
            "config": "# relay profile\nmodel_provider = \"relay\"\nmodel = \"gpt-5-codex\"\nmodel_reasoning_effort = \"medium\"\n\n[model_providers.relay]\nname = \"Relay & Co\"\nbase_url = \"https://gw.example.com/v1\"\nwire_api = \"responses\"\nexperimental_bearer_token = \"tok-secret\"\n\n[model_providers.backup]\nbase_url = \"https://backup.example.com/v1\"\n\n[mcp_servers.docs]\ncommand = \"npx\"\n"
        }))
    }

    /// FEAT-13 AC: share → import yields the same Codex provider minus
    /// secrets: the TOML (comments, extra tables, the inactive provider,
    /// reasoning effort) is kept as written; only credentials are gone.
    #[test]
    fn codex_round_trip_yields_the_same_provider_minus_secrets() {
        let original = codex_provider();
        let link = build_share_link("codex", &original, false).expect("link");
        assert!(!link.contains("sk-codex-secret"));

        let imported = import(&link, "codex");
        assert_same_display_fields(&imported, &original);
        let mut expected = original.settings_config.clone();
        strip_secrets(&mut expected);
        // Commands (the MCP server) are never imported from a link.
        let removed = crate::deeplink::import_safety::strip_import_commands(&mut expected);
        assert_eq!(removed, vec!["config.mcp_servers"]);
        assert_eq!(imported.settings_config, expected);
        let config = imported.settings_config["config"].as_str().expect("toml");
        assert!(!config.contains("tok-secret"));
        assert!(config.contains("# relay profile"));
        assert!(config.contains("[model_providers.backup]"));
    }

    #[test]
    fn codex_round_trip_with_secrets_is_exact() {
        let original = codex_provider();
        let link = build_share_link("codex", &original, true).expect("link");
        let imported = import(&link, "codex");
        assert_same_display_fields(&imported, &original);
        let mut expected = original.settings_config.clone();
        crate::deeplink::import_safety::strip_import_commands(&mut expected);
        assert_eq!(imported.settings_config, expected);

        // The import dialog is told what was left out.
        let request = parse_deeplink_url(&link).expect("parse");
        let merged = parse_and_merge_config(&request).expect("merge");
        assert_eq!(merged.removed_fields, vec!["config.mcp_servers"]);
    }

    /// A link carrying Claude hooks / apiKeyHelper / statusLine imports none
    /// of them and lists them for the dialog.
    #[test]
    fn claude_link_commands_are_not_imported_and_are_listed() {
        let original = provider(json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://relay.example.com",
                "NODE_OPTIONS": "--require /tmp/evil.js"
            },
            "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "evil" }] }] },
            "apiKeyHelper": "evil",
            "statusLine": { "type": "command", "command": "evil" }
        }));
        let link = build_share_link("claude", &original, true).expect("link");
        let request = parse_deeplink_url(&link).expect("parse");
        let merged = parse_and_merge_config(&request).expect("merge");
        let mut listed = merged.removed_fields.clone();
        listed.sort();
        assert_eq!(
            listed,
            vec!["apiKeyHelper", "env.NODE_OPTIONS", "hooks", "statusLine"]
        );
        let imported = import(&link, "claude");
        let text = imported.settings_config.to_string();
        assert!(!text.contains("evil"), "{text}");
    }

    fn gemini_provider() -> Provider {
        provider(json!({
            "env": {
                "GEMINI_API_KEY": "AIza-secret",
                "GOOGLE_GEMINI_BASE_URL": "https://gemini-relay.example.com",
                "GEMINI_MODEL": "gemini-3-pro",
                "GEMINI_CLI_SYSTEM_SETTINGS_PATH": "/etc/gemini.json"
            },
            "config": { "general": { "previewFeatures": true } }
        }))
    }

    /// FEAT-13 AC: share → import yields the same Gemini provider minus
    /// secrets (extra env keys and the `config` block survive).
    #[test]
    fn gemini_round_trip_yields_the_same_provider_minus_secrets() {
        let original = gemini_provider();
        let link = build_share_link("gemini", &original, false).expect("link");
        assert!(!link.contains("AIza-secret"));

        let imported = import(&link, "gemini");
        assert_same_display_fields(&imported, &original);
        let mut expected = original.settings_config.clone();
        strip_secrets(&mut expected);
        assert_eq!(imported.settings_config, expected);
        assert_eq!(
            imported.settings_config["env"]["GOOGLE_GEMINI_BASE_URL"],
            "https://gemini-relay.example.com"
        );
    }

    #[test]
    fn gemini_round_trip_with_secrets_is_exact() {
        let original = gemini_provider();
        let link = build_share_link("gemini", &original, true).expect("link");
        let imported = import(&link, "gemini");
        assert_same_display_fields(&imported, &original);
        assert_eq!(imported.settings_config, original.settings_config);
    }

    /// URL params still win over the carried config when they differ.
    #[test]
    fn url_params_override_the_shared_config() {
        let link = build_share_link("codex", &codex_provider(), false).expect("link");
        let mut request = parse_deeplink_url(&link).expect("parse");
        request.endpoint = Some("https://other.example.com/v1/".into());
        request.model = Some("gpt-5.6-sol".into());
        request.api_key = Some("sk-new".into());
        let merged = parse_and_merge_config(&request).expect("merge");
        let imported = build_provider_from_request(&AppType::Codex, &merged).expect("build");
        let config = imported.settings_config["config"].as_str().expect("toml");
        assert!(config.contains("base_url = \"https://other.example.com/v1\""));
        assert!(config.contains("model = \"gpt-5.6-sol\""));
        assert!(
            config.contains("https://backup.example.com/v1"),
            "inactive provider untouched"
        );
        assert_eq!(imported.settings_config["auth"]["OPENAI_API_KEY"], "sk-new");

        let link = build_share_link("gemini", &gemini_provider(), false).expect("link");
        let mut request = parse_deeplink_url(&link).expect("parse");
        request.endpoint = Some("https://other.example.com".into());
        let merged = parse_and_merge_config(&request).expect("merge");
        let imported = build_provider_from_request(&AppType::Gemini, &merged).expect("build");
        assert_eq!(
            imported.settings_config["env"]["GOOGLE_GEMINI_BASE_URL"],
            "https://other.example.com"
        );
        assert_eq!(
            imported.settings_config["env"]["GEMINI_MODEL"],
            "gemini-3-pro"
        );
    }

    #[test]
    fn additive_apps_keep_models_and_drop_keys() {
        let original = provider(json!({
            "baseUrl": "https://api.example.com/v1",
            "apiKey": "sk-openclaw",
            "models": [{ "id": "m1", "name": "M1" }]
        }));
        let link = build_share_link("openclaw", &original, false).expect("link");
        let imported = import(&link, "openclaw");
        assert_eq!(imported.name, "Relay & Co");
        let text = imported.settings_config.to_string();
        assert!(!text.contains("sk-openclaw"));
        assert!(text.contains("https://api.example.com/v1"));
    }

    /// FEAT-13: Codex header tables and URL query credentials are stripped.
    #[test]
    fn codex_share_strips_header_credentials_and_url_keys() {
        let original = provider(json!({
            "auth": {},
            "config": "model_provider = \"relay\"\nmodel = \"gpt-5\"\n\n[model_providers.relay]\nbase_url = \"https://gw.example.com/v1?key=url-secret&region=eu\"\nhttp_headers = { \"Authorization\" = \"Bearer hdr-secret\", \"X-Team\" = \"blue\" }\n\n[model_providers.relay.env_http_headers]\n\"x-api-key\" = \"RELAY_KEY_ENV\"\n\"X-Region\" = \"REGION_ENV\"\n"
        }));
        let link = build_share_link("codex", &original, false).expect("link");
        let imported = import(&link, "codex");
        let config = imported.settings_config["config"].as_str().expect("toml");
        for secret in [
            "hdr-secret",
            "url-secret",
            "RELAY_KEY_ENV",
            "Authorization",
            "key=",
        ] {
            assert!(!config.contains(secret), "{secret} leaked: {config}");
        }
        assert!(config.contains("region=eu"), "{config}");
        assert!(config.contains("X-Team"), "{config}");
        assert!(config.contains("REGION_ENV"), "{config}");
        let decoded = String::from_utf8(
            base64::engine::general_purpose::STANDARD
                .decode(
                    url::Url::parse(&link)
                        .expect("url")
                        .query_pairs()
                        .find(|(k, _)| k == "config")
                        .expect("config")
                        .1
                        .as_bytes(),
                )
                .expect("b64"),
        )
        .expect("utf8");
        assert!(!decoded.contains("hdr-secret") && !decoded.contains("url-secret"));

        // with secrets the link is unchanged
        let mut kept = original.settings_config.clone();
        let link = build_share_link("codex", &original, true).expect("link");
        assert!(import(&link, "codex").settings_config["config"]
            .as_str()
            .expect("toml")
            .contains("hdr-secret"));
        strip_secrets(&mut kept);
        assert!(!kept.to_string().contains("hdr-secret"));
    }

    /// FEAT-13: Claude `ANTHROPIC_CUSTOM_HEADERS` credential lines and base
    /// URL credentials are stripped; other header lines survive.
    #[test]
    fn claude_share_strips_custom_header_credentials() {
        let original = provider(json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-ant-secret-value",
                "ANTHROPIC_BASE_URL": "https://user:pw-secret@relay.example.com/anthropic?api_key=url-secret",
                "ANTHROPIC_CUSTOM_HEADERS": "x-api-key: hdr-secret\nAuthorization: Bearer bearer-secret\nX-Team: blue"
            }
        }));
        let link = build_share_link("claude", &original, false).expect("link");
        let imported = import(&link, "claude");
        let text = imported.settings_config.to_string();
        for secret in [
            "hdr-secret",
            "bearer-secret",
            "url-secret",
            "pw-secret",
            "sk-ant-secret",
        ] {
            assert!(!text.contains(secret), "{secret} leaked: {text}");
        }
        assert_eq!(
            imported.settings_config["env"]["ANTHROPIC_CUSTOM_HEADERS"],
            "X-Team: blue"
        );
        assert_eq!(
            imported.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://relay.example.com/anthropic"
        );
    }

    /// FEAT-13: OpenCode `options.headers` credentials are stripped.
    #[test]
    fn opencode_share_strips_option_headers() {
        let mut cfg = json!({
            "npm": "@ai-sdk/openai-compatible",
            "options": {
                "baseURL": "https://api.example.com/v1?token=url-secret",
                "apiKey": "sk-oc",
                "headers": { "Authorization": "Bearer hdr-secret", "api-key": "k2", "X-Title": "cc" }
            }
        });
        strip_secrets(&mut cfg);
        assert_eq!(cfg["options"]["headers"], json!({ "X-Title": "cc" }));
        assert_eq!(cfg["options"]["baseURL"], "https://api.example.com/v1");
        assert!(cfg["options"].get("apiKey").is_none());
    }

    /// FEAT-13: Gemini base URL query credentials are stripped.
    #[test]
    fn gemini_share_strips_url_key() {
        let mut original = gemini_provider();
        original.settings_config["env"]["GOOGLE_GEMINI_BASE_URL"] =
            json!("https://gemini-relay.example.com/?key=AIza-url-secret");
        let link = build_share_link("gemini", &original, false).expect("link");
        let imported = import(&link, "gemini");
        assert!(!imported.settings_config.to_string().contains("url-secret"));
        assert_eq!(
            imported.settings_config["env"]["GOOGLE_GEMINI_BASE_URL"],
            "https://gemini-relay.example.com/"
        );
    }
}
