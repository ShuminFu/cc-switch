//! FEAT-13: share a provider as a `ccswitch://` deep link.
//!
//! The link carries the provider's display fields and its whole
//! `settingsConfig` as an inline base64 `config`, which the importer already
//! understands. Credentials are removed unless the user explicitly asks to
//! include them: every JSON key that names a secret
//! (`secret_vault::is_secret_key`) is dropped, and so is every such key inside
//! TOML strings (Codex `config`).

use base64::Engine as _;
use serde_json::Value;
use url::Url;

use crate::error::AppError;
use crate::provider::Provider;

fn strip_toml_secrets(text: &str) -> Option<String> {
    let mut doc: toml_edit::DocumentMut = text.parse().ok()?;
    fn walk(table: &mut dyn toml_edit::TableLike) -> bool {
        let mut changed = false;
        let secret_keys: Vec<String> = table
            .iter()
            .filter(|(k, _)| crate::secret_vault::is_secret_key(k))
            .map(|(k, _)| k.to_string())
            .collect();
        for k in secret_keys {
            table.remove(&k);
            changed = true;
        }
        for (_, item) in table.iter_mut() {
            if let Some(t) = item.as_table_like_mut() {
                changed |= walk(t);
            }
        }
        changed
    }
    if walk(doc.as_table_mut()) {
        Some(doc.to_string())
    } else {
        None
    }
}

/// Removes credentials from a provider config (JSON, with TOML strings).
pub fn strip_secrets(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.retain(|k, _| !crate::secret_vault::is_secret_key(k));
            for v in map.values_mut() {
                strip_secrets(v);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_secrets),
        Value::String(s) if s.contains('\n') && s.contains('=') => {
            if let Some(stripped) = strip_toml_secrets(s) {
                *s = stripped;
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
    let config_json = serde_json::to_string(&config)
        .map_err(|e| AppError::Message(format!("serialize provider config: {e}")))?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(config_json);

    let mut url = Url::parse("ccswitch://v1/import")
        .map_err(|e| AppError::Message(format!("share link base: {e}")))?;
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
}
