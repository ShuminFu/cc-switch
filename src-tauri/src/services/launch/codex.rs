//! Codex `-c key=value` overrides for one run (AG-02).
//!
//! Codex parses the value of `-c` as TOML and falls back to the raw text when
//! it is not valid TOML, so plain strings (URLs, model names) are passed
//! unquoted; only strings that would parse as another TOML type are quoted.
//! The API key never appears on the command line: the active model provider
//! gets `env_key = "CC_SWITCH_CODEX_API_KEY"` and the key goes into the
//! environment.

use crate::error::AppError;

pub const CODEX_KEY_ENV: &str = "CC_SWITCH_CODEX_API_KEY";
const RUN_PROVIDER_ID: &str = "ccswitch_run";

/// Top-level tables that are not part of a provider (or are kept from the
/// user's own config).
const SKIP_TOP: &[&str] = &[
    "model_providers",
    "profiles",
    "mcp_servers",
    "projects",
    "mcp",
];

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// TOML text for a `-c` value.
fn render_value(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => {
            let parses_as_other = toml::from_str::<toml::Table>(&format!("v = {s}")).is_ok();
            let quoted_look = s.starts_with('"') || s.starts_with('\'');
            if s.is_empty() || parses_as_other || quoted_look || s.trim() != s {
                toml::Value::String(s.clone()).to_string()
            } else {
                s.clone()
            }
        }
        other => other.to_string(),
    }
}

fn push_leaves(prefix: &str, value: &toml::Value, out: &mut Vec<(String, toml::Value)>) {
    match value {
        toml::Value::Table(t) => {
            for (k, v) in t {
                if !safe_id(k) {
                    log::warn!("codex run: key {prefix}.{k} cannot be passed with -c, skipped");
                    continue;
                }
                push_leaves(&format!("{prefix}.{k}"), v, out);
            }
        }
        other => out.push((prefix.to_string(), other.clone())),
    }
}

/// Extra environment variables for the CLI.
pub type EnvVars = Vec<(String, String)>;

/// `-c` arguments and environment for a provider's `config.toml` text.
pub fn overrides(config: &str, api_key: Option<&str>) -> Result<(Vec<String>, EnvVars), AppError> {
    let table: toml::Table = if config.trim().is_empty() {
        toml::Table::new()
    } else {
        toml::from_str(config)
            .map_err(|e| AppError::toml(std::path::Path::new("config.toml"), e))?
    };
    let mut leaves: Vec<(String, toml::Value)> = Vec::new();
    let active = table
        .get("model_provider")
        .and_then(toml::Value::as_str)
        .map(str::to_string);
    let run_id = match &active {
        Some(id) if safe_id(id) => id.clone(),
        Some(_) => RUN_PROVIDER_ID.to_string(),
        None => String::new(),
    };
    for (k, v) in &table {
        if SKIP_TOP.contains(&k.as_str()) || v.is_table() {
            continue;
        }
        if k == "model_provider" {
            leaves.push((k.clone(), toml::Value::String(run_id.clone())));
        } else {
            leaves.push((k.clone(), v.clone()));
        }
    }
    let mut env = Vec::new();
    let provider_table = active.as_deref().and_then(|id| {
        table
            .get("model_providers")
            .and_then(|p| p.get(id))
            .and_then(toml::Value::as_table)
    });
    let bearer = provider_table
        .and_then(|t| t.get("experimental_bearer_token"))
        .and_then(toml::Value::as_str);
    let key = api_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .or(bearer.map(str::trim).filter(|k| !k.is_empty()));
    if let Some(provider_table) = provider_table {
        let prefix = format!("model_providers.{run_id}");
        for (k, v) in provider_table {
            if matches!(
                k.as_str(),
                "experimental_bearer_token" | "env_key" | "requires_openai_auth"
            ) && key.is_some()
            {
                continue;
            }
            if k == "experimental_bearer_token" {
                continue;
            }
            if !safe_id(k) {
                continue;
            }
            push_leaves(&format!("{prefix}.{k}"), v, &mut leaves);
        }
        if let Some(key) = key {
            leaves.push((
                format!("{prefix}.env_key"),
                toml::Value::String(CODEX_KEY_ENV.into()),
            ));
            leaves.push((
                format!("{prefix}.requires_openai_auth"),
                toml::Value::Boolean(false),
            ));
            env.push((CODEX_KEY_ENV.to_string(), key.to_string()));
        }
    } else if let Some(key) = key {
        // Built-in OpenAI provider with an API key: Codex reads OPENAI_API_KEY.
        env.push(("OPENAI_API_KEY".to_string(), key.to_string()));
    }
    let mut args = Vec::with_capacity(leaves.len() * 2);
    for (k, v) in leaves {
        args.push("-c".to_string());
        args.push(format!("{k}={}", render_value(&v)));
    }
    Ok((args, env))
}

/// Copy `[mcp_servers]` (and legacy `[mcp]`) from `live` into `config`
/// (Grok Build overlay: the provider's config with the user's MCP servers).
pub fn copy_mcp_tables(live: &str, config: &str) -> String {
    let (Ok(live), Ok(mut doc)) = (
        live.parse::<toml_edit::DocumentMut>(),
        config.parse::<toml_edit::DocumentMut>(),
    ) else {
        return config.to_string();
    };
    for key in ["mcp_servers", "mcp"] {
        if doc.contains_key(key) {
            continue;
        }
        if let Some(item) = live.get(key) {
            doc.insert(key, item.clone());
        }
    }
    doc.to_string()
}
