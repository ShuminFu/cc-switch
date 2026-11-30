//! Provider-owned vs user-owned keys in exclusive live files (CCS-410).
//!
//! A switch used to write the stored provider snapshot over the whole live
//! file. Keys Claude Code / Codex add on their own while provider A is live
//! (`enabledPlugins`, `permissions`, `hooks`, Codex `[projects."…"]` trust
//! entries, …) were only backfilled into A, so switching to B dropped them.
//!
//! Every top-level key (and every `env` entry for Claude, every
//! `projects.<path>` entry for Codex) is classified:
//! - [`KeyOwner::Provider`]: endpoint, credentials, model routing. Written
//!   from the provider and backfilled into it.
//! - [`KeyOwner::Managed`]: projected by another cc-switch subsystem (MCP
//!   servers); neither preserved nor backfilled here.
//! - [`KeyOwner::User`]: everything else. On a switch, user-owned entries
//!   that the outgoing provider did not write itself are carried over to the
//!   incoming provider ([`user_key_additions`] + [`overlay_user_keys`]), and
//!   the backfill into the outgoing provider skips them
//!   ([`restrict_backfill`]), so they are not frozen into one provider.
//!
//! A user-owned key the incoming provider declares itself still wins: the
//! provider snapshot is the explicit choice for that provider.

use serde_json::{Map, Value};
use toml_edit::{DocumentMut, Item, Table};

use crate::app_config::AppType;

use super::ProviderService;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyOwner {
    Provider,
    User,
    Managed,
}

/// Key ownership of one app's exclusive live file; an app adapter exposes
/// it through `AppAdapter::owned_keys` (CCS-608).
pub(crate) trait KeyOwnership: Send + Sync {
    /// See [`user_key_additions`].
    fn user_additions(&self, live: &Value, previous: Option<&Value>) -> Option<Value>;
    /// See [`overlay_user_keys`].
    fn overlay(&self, effective: &mut Value, additions: &Value);
    /// See [`restrict_backfill`].
    fn restrict_backfill(&self, live: Value, stored: &Value) -> Value;
}

/// Claude Code `settings.json`.
pub(crate) struct ClaudeKeys;

impl KeyOwnership for ClaudeKeys {
    fn user_additions(&self, live: &Value, previous: Option<&Value>) -> Option<Value> {
        claude_user_additions(live, previous)
    }
    fn overlay(&self, effective: &mut Value, additions: &Value) {
        claude_overlay(effective, additions)
    }
    fn restrict_backfill(&self, live: Value, stored: &Value) -> Value {
        claude_restrict_backfill(live, stored)
    }
}

/// Codex `config.toml`.
pub(crate) struct CodexKeys;

impl KeyOwnership for CodexKeys {
    fn user_additions(&self, live: &Value, previous: Option<&Value>) -> Option<Value> {
        codex_user_additions(live, previous)
    }
    fn overlay(&self, effective: &mut Value, additions: &Value) {
        codex_overlay(effective, additions)
    }
    fn restrict_backfill(&self, live: Value, stored: &Value) -> Value {
        codex_restrict_backfill(live, stored)
    }
}

fn keys_of(app_type: &AppType) -> Option<&'static dyn KeyOwnership> {
    super::adapters::adapter_for(app_type).owned_keys()
}

/// Apps whose exclusive live file gets user-key preservation on switch.
pub(crate) fn preserves_user_keys(app_type: &AppType) -> bool {
    keys_of(app_type).is_some()
}

// ---------------------------------------------------------------------------
// Classification
// ---------------------------------------------------------------------------

/// Top-level keys of Claude Code's `settings.json`. `env` is a container
/// whose entries are classified by [`claude_env_owner`].
pub(crate) fn claude_top_level_owner(key: &str) -> KeyOwner {
    const PROVIDER: &[&str] = &[
        "model",
        "apiKeyHelper",
        "awsAuthRefresh",
        "awsCredentialExport",
        "forceLoginMethod",
        "forceLoginOrgUUID",
        // legacy model / endpoint fields
        "apiBaseUrl",
        "primaryModel",
        "smallFastModel",
    ];
    if PROVIDER.contains(&key) || ProviderService::is_sensitive_config_key(key) {
        KeyOwner::Provider
    } else {
        KeyOwner::User
    }
}

/// Entries of Claude Code's `env` block.
pub(crate) fn claude_env_owner(key: &str) -> KeyOwner {
    const PROVIDER_PREFIXES: &[&str] = &[
        "ANTHROPIC_",
        "AWS_",
        "CLOUD_ML_",
        "VERTEX_REGION_",
        "OPENROUTER_",
    ];
    // Keys provider presets set: they describe what the upstream supports.
    const PROVIDER_EXACT: &[&str] = &[
        "API_TIMEOUT_MS",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_SKIP_BEDROCK_AUTH",
        "CLAUDE_CODE_SKIP_VERTEX_AUTH",
        "CLAUDE_CODE_SUBAGENT_MODEL",
        "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
        "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
        "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
        "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
        "DISABLE_PROMPT_CACHING",
        "ENABLE_TOOL_SEARCH",
        "MAX_THINKING_TOKENS",
    ];
    if PROVIDER_PREFIXES.iter().any(|p| key.starts_with(p))
        || PROVIDER_EXACT.contains(&key)
        || ProviderService::is_sensitive_config_key(key)
    {
        KeyOwner::Provider
    } else {
        KeyOwner::User
    }
}

/// Top-level keys of Codex `config.toml`. `projects` is a container whose
/// entries (one per trusted directory) are user-owned individually.
pub(crate) fn codex_top_level_owner(key: &str) -> KeyOwner {
    const PROVIDER: &[&str] = &[
        "model",
        "model_provider",
        "model_providers",
        "base_url",
        "wire_api",
        "env_key",
        "query_params",
        "experimental_bearer_token",
        "model_catalog_json",
        "model_reasoning_effort",
        "model_reasoning_summary",
        "model_verbosity",
        "model_context_window",
        "model_auto_compact_token_limit",
        "model_max_output_tokens",
        "disable_response_storage",
        "requires_openai_auth",
        "preferred_auth_method",
        "web_search",
    ];
    const MANAGED: &[&str] = &["mcp_servers", "mcp"];
    if MANAGED.contains(&key) {
        KeyOwner::Managed
    } else if PROVIDER.contains(&key) || ProviderService::is_sensitive_config_key(key) {
        KeyOwner::Provider
    } else {
        KeyOwner::User
    }
}

// ---------------------------------------------------------------------------
// Claude (JSON)
// ---------------------------------------------------------------------------

fn claude_user_additions(live: &Value, previous: Option<&Value>) -> Option<Value> {
    let live = live.as_object()?;
    let prev = previous.and_then(Value::as_object);
    let prev_has = |key: &str| prev.is_some_and(|p| p.contains_key(key));
    let prev_env = prev.and_then(|p| p.get("env")).and_then(Value::as_object);

    let mut additions = Map::new();
    for (key, value) in live {
        if key == "env" {
            let Some(env) = value.as_object() else {
                continue;
            };
            let mut env_additions = Map::new();
            for (env_key, env_value) in env {
                if claude_env_owner(env_key) == KeyOwner::User
                    && !prev_env.is_some_and(|p| p.contains_key(env_key))
                {
                    env_additions.insert(env_key.clone(), env_value.clone());
                }
            }
            if !env_additions.is_empty() {
                additions.insert("env".to_string(), Value::Object(env_additions));
            }
        } else if claude_top_level_owner(key) == KeyOwner::User && !prev_has(key) {
            additions.insert(key.clone(), value.clone());
        }
    }
    (!additions.is_empty()).then_some(Value::Object(additions))
}

fn claude_overlay(effective: &mut Value, additions: &Value) {
    let (Some(target), Some(additions)) = (effective.as_object_mut(), additions.as_object()) else {
        return;
    };
    for (key, value) in additions {
        if key == "env" {
            let Some(env_additions) = value.as_object() else {
                continue;
            };
            let env = target
                .entry("env".to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            let Some(env) = env.as_object_mut() else {
                continue;
            };
            for (env_key, env_value) in env_additions {
                env.entry(env_key.clone())
                    .or_insert_with(|| env_value.clone());
            }
        } else {
            target.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
}

fn claude_restrict_backfill(live: Value, stored: &Value) -> Value {
    let Value::Object(live) = live else {
        return live;
    };
    let stored = stored.as_object();
    let stored_has = |key: &str| stored.is_some_and(|s| s.contains_key(key));
    let stored_env = stored.and_then(|s| s.get("env")).and_then(Value::as_object);

    let mut result = Map::new();
    for (key, value) in live {
        if key == "env" {
            let Value::Object(env) = value else {
                result.insert(key, value);
                continue;
            };
            let kept: Map<String, Value> = env
                .into_iter()
                .filter(|(env_key, _)| {
                    claude_env_owner(env_key) == KeyOwner::Provider
                        || stored_env.is_some_and(|s| s.contains_key(env_key))
                })
                .collect();
            if !kept.is_empty() || stored_has("env") {
                result.insert(key, Value::Object(kept));
            }
        } else if claude_top_level_owner(&key) == KeyOwner::Provider || stored_has(&key) {
            result.insert(key, value);
        }
    }
    Value::Object(result)
}

// ---------------------------------------------------------------------------
// Codex (TOML inside `{"config": "..."}`)
// ---------------------------------------------------------------------------

const CODEX_PROJECTS: &str = "projects";

fn codex_config_doc(settings: &Value) -> Option<DocumentMut> {
    let text = settings.get("config").and_then(Value::as_str)?;
    text.parse::<DocumentMut>().ok()
}

fn codex_user_additions(live: &Value, previous: Option<&Value>) -> Option<Value> {
    let live_doc = codex_config_doc(live)?;
    let prev_doc = previous.and_then(codex_config_doc);
    let prev_root = prev_doc.as_ref().map(|d| d.as_table());

    let mut additions = DocumentMut::new();
    for (key, item) in live_doc.as_table().iter() {
        if codex_top_level_owner(key) != KeyOwner::User {
            continue;
        }
        if key == CODEX_PROJECTS {
            let Some(projects) = item.as_table_like() else {
                continue;
            };
            let prev_projects = prev_root
                .and_then(|root| root.get(CODEX_PROJECTS))
                .and_then(Item::as_table_like);
            let mut added = Table::new();
            added.set_implicit(true);
            for (path, entry) in projects.iter() {
                if !prev_projects.is_some_and(|p| p.contains_key(path)) {
                    added.insert(path, entry.clone());
                }
            }
            if !added.is_empty() {
                additions.insert(CODEX_PROJECTS, Item::Table(added));
            }
        } else if !prev_root.is_some_and(|root| root.contains_key(key)) {
            additions.insert(key, item.clone());
        }
    }
    if additions.as_table().is_empty() {
        return None;
    }
    let mut map = Map::new();
    map.insert("config".to_string(), Value::String(additions.to_string()));
    Some(Value::Object(map))
}

fn codex_overlay(effective: &mut Value, additions: &Value) {
    let Some(add_doc) = codex_config_doc(additions) else {
        return;
    };
    let current = effective
        .get("config")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let Ok(mut doc) = current.parse::<DocumentMut>() else {
        // Never rewrite a provider config we cannot parse.
        return;
    };
    for (key, item) in add_doc.as_table().iter() {
        if key == CODEX_PROJECTS {
            let Some(added) = item.as_table_like() else {
                continue;
            };
            if !doc.as_table().contains_key(CODEX_PROJECTS) {
                let mut table = Table::new();
                table.set_implicit(true);
                doc.insert(CODEX_PROJECTS, Item::Table(table));
            }
            let Some(projects) = doc
                .get_mut(CODEX_PROJECTS)
                .and_then(Item::as_table_like_mut)
            else {
                continue;
            };
            for (path, entry) in added.iter() {
                if !projects.contains_key(path) {
                    projects.insert(path, entry.clone());
                }
            }
        } else if !doc.as_table().contains_key(key) {
            doc.insert(key, item.clone());
        }
    }
    if let Some(obj) = effective.as_object_mut() {
        obj.insert("config".to_string(), Value::String(doc.to_string()));
    }
}

fn codex_restrict_backfill(mut live: Value, stored: &Value) -> Value {
    let Some(mut doc) = codex_config_doc(&live) else {
        return live;
    };
    let stored_doc = codex_config_doc(stored);
    let stored_root = stored_doc.as_ref().map(|d| d.as_table());

    let keys: Vec<String> = doc.as_table().iter().map(|(k, _)| k.to_string()).collect();
    for key in keys {
        if codex_top_level_owner(&key) != KeyOwner::User {
            continue;
        }
        if key == CODEX_PROJECTS {
            let stored_projects = stored_root
                .and_then(|root| root.get(CODEX_PROJECTS))
                .and_then(Item::as_table_like);
            let Some(projects) = doc
                .get_mut(CODEX_PROJECTS)
                .and_then(Item::as_table_like_mut)
            else {
                continue;
            };
            let paths: Vec<String> = projects.iter().map(|(k, _)| k.to_string()).collect();
            for path in paths {
                if !stored_projects.is_some_and(|s| s.contains_key(&path)) {
                    projects.remove(&path);
                }
            }
            if projects.is_empty() {
                doc.remove(CODEX_PROJECTS);
            }
        } else if !stored_root.is_some_and(|root| root.contains_key(&key)) {
            doc.remove(&key);
        }
    }
    if let Some(obj) = live.as_object_mut() {
        obj.insert("config".to_string(), Value::String(doc.to_string()));
    }
    live
}

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

/// User-owned entries of the current `live` settings that `previous` (the
/// effective settings cc-switch last wrote, `None` when unknown, e.g. the
/// first switch on a hand-written file) did not declare: what the user or
/// the client app added on its own. `None` when there is nothing to carry.
pub(crate) fn user_key_additions(
    app_type: &AppType,
    live: &Value,
    previous: Option<&Value>,
) -> Option<Value> {
    keys_of(app_type)?.user_additions(live, previous)
}

/// Adds `additions` to the settings about to be written, without overriding
/// anything the incoming provider declares itself.
pub(crate) fn overlay_user_keys(app_type: &AppType, effective: &mut Value, additions: &Value) {
    if let Some(keys) = keys_of(app_type) {
        keys.overlay(effective, additions);
    }
}

/// The part of the live settings that is backfilled into the outgoing
/// provider: provider-owned keys plus the user-owned keys the provider's
/// stored snapshot already declares (so edits to those still flow back).
pub(crate) fn restrict_backfill(app_type: &AppType, live: Value, stored: &Value) -> Value {
    match keys_of(app_type) {
        Some(keys) => keys.restrict_backfill(live, stored),
        None => live,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Golden classification tables (CCS-410). Changing a row is a behaviour
    // change for every user's live file: update deliberately.

    #[test]
    fn golden_claude_top_level_classification() {
        let table: &[(&str, KeyOwner)] = &[
            ("env", KeyOwner::User), // container; entries classified separately
            ("model", KeyOwner::Provider),
            ("apiKeyHelper", KeyOwner::Provider),
            ("awsAuthRefresh", KeyOwner::Provider),
            ("awsCredentialExport", KeyOwner::Provider),
            ("forceLoginMethod", KeyOwner::Provider),
            ("apiBaseUrl", KeyOwner::Provider),
            ("primaryModel", KeyOwner::Provider),
            ("smallFastModel", KeyOwner::Provider),
            ("apiKey", KeyOwner::Provider),
            ("enabledPlugins", KeyOwner::User),
            ("extraKnownMarketplaces", KeyOwner::User),
            ("permissions", KeyOwner::User),
            ("hooks", KeyOwner::User),
            ("statusLine", KeyOwner::User),
            ("outputStyle", KeyOwner::User),
            ("includeCoAuthoredBy", KeyOwner::User),
            ("alwaysThinkingEnabled", KeyOwner::User),
            ("theme", KeyOwner::User),
        ];
        for (key, owner) in table {
            assert_eq!(claude_top_level_owner(key), *owner, "{key}");
        }
    }

    #[test]
    fn golden_claude_env_classification() {
        let table: &[(&str, KeyOwner)] = &[
            ("ANTHROPIC_BASE_URL", KeyOwner::Provider),
            ("ANTHROPIC_AUTH_TOKEN", KeyOwner::Provider),
            ("ANTHROPIC_API_KEY", KeyOwner::Provider),
            ("ANTHROPIC_MODEL", KeyOwner::Provider),
            ("ANTHROPIC_DEFAULT_SONNET_MODEL", KeyOwner::Provider),
            ("ANTHROPIC_VERTEX_PROJECT_ID", KeyOwner::Provider),
            ("AWS_REGION", KeyOwner::Provider),
            ("AWS_SECRET_ACCESS_KEY", KeyOwner::Provider),
            ("CLOUD_ML_REGION", KeyOwner::Provider),
            ("OPENROUTER_API_KEY", KeyOwner::Provider),
            ("GOOGLE_API_KEY", KeyOwner::Provider),
            ("API_TIMEOUT_MS", KeyOwner::Provider),
            ("CLAUDE_CODE_USE_BEDROCK", KeyOwner::Provider),
            ("CLAUDE_CODE_SUBAGENT_MODEL", KeyOwner::Provider),
            ("CLAUDE_CODE_MAX_CONTEXT_TOKENS", KeyOwner::Provider),
            ("CLAUDE_CODE_AUTO_COMPACT_WINDOW", KeyOwner::Provider),
            ("CLAUDE_CODE_MAX_OUTPUT_TOKENS", KeyOwner::Provider),
            (
                "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
                KeyOwner::Provider,
            ),
            ("ENABLE_TOOL_SEARCH", KeyOwner::Provider),
            ("DISABLE_TELEMETRY", KeyOwner::User),
            ("DISABLE_AUTOUPDATER", KeyOwner::User),
            ("BASH_DEFAULT_TIMEOUT_MS", KeyOwner::User),
            ("CLAUDE_CODE_ENABLE_TELEMETRY", KeyOwner::User),
            ("HTTPS_PROXY", KeyOwner::User),
        ];
        for (key, owner) in table {
            assert_eq!(claude_env_owner(key), *owner, "{key}");
        }
    }

    #[test]
    fn golden_codex_top_level_classification() {
        let table: &[(&str, KeyOwner)] = &[
            ("model", KeyOwner::Provider),
            ("model_provider", KeyOwner::Provider),
            ("model_providers", KeyOwner::Provider),
            ("base_url", KeyOwner::Provider),
            ("wire_api", KeyOwner::Provider),
            ("experimental_bearer_token", KeyOwner::Provider),
            ("model_catalog_json", KeyOwner::Provider),
            ("model_reasoning_effort", KeyOwner::Provider),
            ("model_context_window", KeyOwner::Provider),
            ("model_auto_compact_token_limit", KeyOwner::Provider),
            ("disable_response_storage", KeyOwner::Provider),
            ("requires_openai_auth", KeyOwner::Provider),
            ("web_search", KeyOwner::Provider),
            ("mcp_servers", KeyOwner::Managed),
            ("mcp", KeyOwner::Managed),
            ("projects", KeyOwner::User), // container; entries user-owned
            ("approval_policy", KeyOwner::User),
            ("sandbox_mode", KeyOwner::User),
            ("profiles", KeyOwner::User),
            ("profile", KeyOwner::User),
            ("tui", KeyOwner::User),
            ("notice", KeyOwner::User),
            ("hide_full_access_warning", KeyOwner::User),
            ("personality", KeyOwner::User),
            ("sqlite_home", KeyOwner::User),
        ];
        for (key, owner) in table {
            assert_eq!(codex_top_level_owner(key), *owner, "{key}");
        }
    }

    #[test]
    fn claude_additions_overlay_and_backfill_golden() {
        let previous = json!({
            "env": {"ANTHROPIC_BASE_URL": "https://a", "ANTHROPIC_AUTH_TOKEN": "sk-a"},
            "permissions": {"allow": ["Bash(ls)"]}
        });
        let live = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://a",
                "ANTHROPIC_AUTH_TOKEN": "sk-a",
                "DISABLE_TELEMETRY": "1"
            },
            "permissions": {"allow": ["Bash(ls)", "Bash(git status)"]},
            "enabledPlugins": {"p@m": true},
            "hooks": {"Stop": []},
            "model": "custom-model"
        });

        let additions = user_key_additions(&AppType::Claude, &live, Some(&previous)).unwrap();
        assert_eq!(
            additions,
            json!({
                "env": {"DISABLE_TELEMETRY": "1"},
                "enabledPlugins": {"p@m": true},
                "hooks": {"Stop": []}
            })
        );

        let mut incoming = json!({
            "env": {"ANTHROPIC_BASE_URL": "https://b", "DISABLE_TELEMETRY": "0"},
            "hooks": {"PreToolUse": []}
        });
        overlay_user_keys(&AppType::Claude, &mut incoming, &additions);
        assert_eq!(
            incoming,
            json!({
                "env": {"ANTHROPIC_BASE_URL": "https://b", "DISABLE_TELEMETRY": "0"},
                "hooks": {"PreToolUse": []},
                "enabledPlugins": {"p@m": true}
            }),
            "incoming provider's own keys win"
        );

        let backfill = restrict_backfill(&AppType::Claude, live, &previous);
        assert_eq!(
            backfill,
            json!({
                "env": {"ANTHROPIC_BASE_URL": "https://a", "ANTHROPIC_AUTH_TOKEN": "sk-a"},
                "permissions": {"allow": ["Bash(ls)", "Bash(git status)"]},
                "model": "custom-model"
            })
        );
    }

    #[test]
    fn claude_first_switch_without_previous_keeps_all_user_keys() {
        let live = json!({
            "env": {"ANTHROPIC_AUTH_TOKEN": "sk-x", "DISABLE_TELEMETRY": "1"},
            "statusLine": {"type": "command", "command": "x"}
        });
        let additions = user_key_additions(&AppType::Claude, &live, None).unwrap();
        assert_eq!(
            additions,
            json!({
                "env": {"DISABLE_TELEMETRY": "1"},
                "statusLine": {"type": "command", "command": "x"}
            })
        );
    }

    #[test]
    fn codex_additions_overlay_and_backfill_golden() {
        let previous = json!({
            "auth": {"OPENAI_API_KEY": "sk-a"},
            "config": "model_provider = \"custom\"\nmodel = \"a\"\n\n[model_providers.custom]\nbase_url = \"https://a/v1\"\n"
        });
        let live = json!({
            "auth": {"OPENAI_API_KEY": "sk-a"},
            "config": concat!(
                "model_provider = \"custom\"\n",
                "model = \"a\"\n",
                "approval_policy = \"on-request\"\n",
                "\n",
                "[model_providers.custom]\n",
                "base_url = \"https://a/v1\"\n",
                "\n",
                "[mcp_servers.fs]\n",
                "command = \"npx\"\n",
                "\n",
                "[projects.\"/home/u/repo\"]\n",
                "trust_level = \"trusted\"\n",
            )
        });

        let additions = user_key_additions(&AppType::Codex, &live, Some(&previous)).unwrap();
        assert_eq!(
            additions["config"].as_str().unwrap(),
            "approval_policy = \"on-request\"\n\n[projects.\"/home/u/repo\"]\ntrust_level = \"trusted\"\n"
        );

        let mut incoming = json!({
            "auth": {"OPENAI_API_KEY": "sk-b"},
            "config": "# provider B\nmodel_provider = \"custom\"\nmodel = \"b\"\n\n[model_providers.custom]\nbase_url = \"https://b/v1\"\n"
        });
        overlay_user_keys(&AppType::Codex, &mut incoming, &additions);
        assert_eq!(
            incoming["config"].as_str().unwrap(),
            concat!(
                "# provider B\n",
                "model_provider = \"custom\"\n",
                "model = \"b\"\n",
                "approval_policy = \"on-request\"\n",
                "\n",
                "[model_providers.custom]\n",
                "base_url = \"https://b/v1\"\n",
                "\n",
                "[projects.\"/home/u/repo\"]\n",
                "trust_level = \"trusted\"\n",
            )
        );

        let backfill = restrict_backfill(&AppType::Codex, live, &previous);
        let text = backfill["config"].as_str().unwrap();
        assert!(!text.contains("approval_policy"), "{text}");
        assert!(!text.contains("projects"), "{text}");
        assert!(
            text.contains("[mcp_servers.fs]"),
            "managed keys are left to their own strip"
        );
        assert!(text.contains("model = \"a\""));
    }

    #[test]
    fn codex_overlay_never_overrides_incoming_project_entry() {
        let additions = json!({
            "config": "[projects.\"/r\"]\ntrust_level = \"trusted\"\n"
        });
        let mut incoming = json!({
            "config": "model = \"b\"\n\n[projects.\"/r\"]\ntrust_level = \"untrusted\"\n"
        });
        overlay_user_keys(&AppType::Codex, &mut incoming, &additions);
        assert!(incoming["config"]
            .as_str()
            .unwrap()
            .contains("trust_level = \"untrusted\""));
    }
}
