//! Expose Codex providers as `codex --profile cc-<slug>` (AG-04).
//!
//! An exposed provider becomes `[profiles.cc-<slug>]` plus its own
//! `[model_providers.cc-<slug>]` in the live `config.toml` (through the live
//! overlay, ADR-0015), so `codex --profile cc-<slug>` uses it while the
//! default `model_provider` stays on the current provider. The API key is not
//! written: the model provider reads it from `CC_SWITCH_<SLUG>_API_KEY`
//! (`env_key`, the same convention as `auth.json`'s `OPENAI_API_KEY`).

use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Table};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::live_overlay::{self, CodexProfileState};
use crate::store::AppState;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexProfileEntry {
    pub provider_id: String,
    pub provider_name: String,
    pub profile_name: String,
    pub exposed: bool,
    #[cfg_attr(test, ts(optional))]
    pub env_key: Option<String>,
}

/// `cc-<slug>` from the provider name (ASCII lowercase, `-` separated).
pub fn slug(name: &str, id: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        let id: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(12)
            .collect::<String>()
            .to_ascii_lowercase();
        format!("cc-{}", if id.is_empty() { "provider".into() } else { id })
    } else {
        format!("cc-{out}")
    }
}

pub fn env_key_for(profile_name: &str) -> String {
    let body = profile_name.trim_start_matches("cc-").replace('-', "_");
    format!("CC_SWITCH_{}_API_KEY", body.to_ascii_uppercase())
}

fn invalid(msg: String) -> AppError {
    AppError::localized(
        "codex_profiles.invalid_provider",
        format!("无法生成 Codex profile：{msg}"),
        format!("Cannot build a Codex profile: {msg}"),
    )
}

/// Render the profile + model provider tables for `provider`.
pub fn render(provider: &Provider, name: &str) -> Result<CodexProfileState, AppError> {
    let config = provider
        .settings_config
        .get("config")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let doc = config
        .parse::<DocumentMut>()
        .map_err(|e| invalid(format!("config.toml: {e}")))?;
    let api_key = provider
        .settings_config
        .get("auth")
        .and_then(crate::codex_config::extract_codex_auth_api_key)
        .or_else(|| crate::codex_config::extract_codex_experimental_bearer_token(config));

    let mut profile = Table::new();
    let active = doc
        .get("model_provider")
        .and_then(Item::as_str)
        .map(str::to_string);
    let source_table = active.as_deref().and_then(|id| {
        doc.get("model_providers")
            .and_then(|p| p.get(id))
            .and_then(Item::as_table_like)
    });
    let mut env_key = None;
    let provider_toml = match source_table {
        Some(src) => {
            let mut table = Table::new();
            for (k, v) in src.iter() {
                if matches!(k, "experimental_bearer_token" | "env_key") {
                    continue;
                }
                table.insert(k, v.clone());
            }
            if api_key.is_some() {
                let key = env_key_for(name);
                table.insert("env_key", toml_edit::value(key.clone()));
                table.insert("requires_openai_auth", toml_edit::value(false));
                env_key = Some(key);
            } else if let Some(existing) = src.get("env_key").and_then(Item::as_str) {
                table.insert("env_key", toml_edit::value(existing));
                env_key = Some(existing.to_string());
            }
            if !table.contains_key("name") {
                table.insert("name", toml_edit::value(provider.name.clone()));
            }
            profile.insert("model_provider", toml_edit::value(name));
            let mut out = DocumentMut::new();
            *out.as_table_mut() = table;
            Some(out.to_string())
        }
        None => {
            // Built-in provider (e.g. `openai`): the profile selects it by id.
            if let Some(id) = &active {
                profile.insert("model_provider", toml_edit::value(id.clone()));
            }
            None
        }
    };
    for key in [
        "model",
        "model_reasoning_effort",
        "model_reasoning_summary",
        "model_verbosity",
    ] {
        if let Some(v) = doc.get(key).and_then(Item::as_value) {
            let mut v = v.clone();
            v.decor_mut().clear();
            profile.insert(key, Item::Value(v));
        }
    }
    let mut out = DocumentMut::new();
    *out.as_table_mut() = profile;
    Ok(CodexProfileState {
        provider_id: provider.id.clone(),
        name: name.to_string(),
        profile_toml: out.to_string(),
        provider_toml,
        env_key,
    })
}

fn unique_name(provider: &Provider, taken: &[String]) -> String {
    let base = slug(&provider.name, &provider.id);
    if !taken.contains(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|n| !taken.contains(n))
        .unwrap_or(base)
}

pub fn list(state: &AppState) -> Result<Vec<CodexProfileEntry>, AppError> {
    let overlay = live_overlay::load();
    let providers = state.db.get_all_providers(AppType::Codex.as_str())?;
    let taken: Vec<String> = overlay
        .codex_profiles
        .iter()
        .map(|p| p.name.clone())
        .collect();
    Ok(providers
        .values()
        .map(|p| {
            let exposed = overlay
                .codex_profiles
                .iter()
                .find(|x| x.provider_id == p.id);
            let profile_name = exposed
                .map(|x| x.name.clone())
                .unwrap_or_else(|| unique_name(p, &taken));
            CodexProfileEntry {
                provider_id: p.id.clone(),
                provider_name: p.name.clone(),
                env_key: exposed
                    .map(|x| x.env_key.clone())
                    .unwrap_or_else(|| Some(env_key_for(&profile_name))),
                profile_name,
                exposed: exposed.is_some(),
            }
        })
        .collect())
}

pub fn set_exposed(state: &AppState, provider_id: &str, exposed: bool) -> Result<(), AppError> {
    let providers = state.db.get_all_providers(AppType::Codex.as_str())?;
    let provider = providers.get(provider_id).cloned();
    live_overlay::update(|s| {
        let existing = s
            .codex_profiles
            .iter()
            .position(|p| p.provider_id == provider_id);
        match (exposed, existing) {
            (true, Some(i)) => {
                let provider =
                    provider.ok_or_else(|| invalid(format!("no provider {provider_id}")))?;
                let name = s.codex_profiles[i].name.clone();
                s.codex_profiles[i] = render(&provider, &name)?;
            }
            (true, None) => {
                let provider =
                    provider.ok_or_else(|| invalid(format!("no provider {provider_id}")))?;
                let taken: Vec<String> = s.codex_profiles.iter().map(|p| p.name.clone()).collect();
                let name = unique_name(&provider, &taken);
                s.codex_profiles.push(render(&provider, &name)?);
            }
            (false, Some(i)) => {
                s.codex_profiles.remove(i);
            }
            (false, None) => {}
        }
        Ok(())
    })
}

/// Keep an exposed provider's profile in step with its settings
/// (`ProviderService::update`); a no-op for providers that are not exposed.
pub fn on_provider_updated(state: &AppState, provider_id: &str) {
    if !live_overlay::load()
        .codex_profiles
        .iter()
        .any(|p| p.provider_id == provider_id)
    {
        return;
    }
    if let Err(e) = set_exposed(state, provider_id, true) {
        log::warn!("Codex profile for '{provider_id}' not refreshed: {e}");
    }
}

/// Removing the provider removes its profile (`ProviderService::delete`).
pub fn on_provider_deleted(provider_id: &str) {
    let result = live_overlay::update(|s| {
        s.codex_profiles.retain(|p| p.provider_id != provider_id);
        Ok(())
    });
    if let Err(e) = result {
        log::warn!("Codex profile for '{provider_id}' not removed: {e}");
    }
}

#[cfg(test)]
#[path = "codex_profiles_tests.rs"]
mod tests;
