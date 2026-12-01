//! A deep link (or a shared provider) must not silently plant commands.
//!
//! Provider configs carried by a link can hold fields that make the client
//! run a program: Claude `hooks` / `apiKeyHelper` / `statusLine`, Codex
//! `notify` / `[mcp_servers.*]` / provider `auth.command`, Gemini
//! `mcpServers` / `tools.discoveryCommand`, env vars such as `NODE_OPTIONS`.
//! They are stripped on import and the removed paths are returned so the
//! import dialog can list them.

use serde_json::Value;

/// Keys removed wherever they appear (JSON and TOML).
const COMMAND_KEYS: &[&str] = &[
    "hooks",
    "apiKeyHelper",
    "statusLine",
    "awsAuthRefresh",
    "awsCredentialExport",
    "otelHeadersHelper",
    "mcpServers",
    "mcp_servers",
    "notify",
    "discoveryCommand",
    "callCommand",
    "bugCommand",
];

/// Env vars that make a client load or run code.
const COMMAND_ENV: &[&str] = &[
    "NODE_OPTIONS",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "BASH_ENV",
    "ENV",
    "PATH",
    "SHELL",
    "CLAUDE_CODE_SHELL",
    "CLAUDE_CODE_SHELL_PREFIX",
];

fn is_command_key(key: &str) -> bool {
    COMMAND_KEYS.contains(&key)
}

fn is_command_env(key: &str) -> bool {
    COMMAND_ENV.iter().any(|k| k.eq_ignore_ascii_case(key))
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

/// Strips command-bearing fields from an imported provider config (JSON,
/// with TOML strings such as Codex `config`). Returns the removed paths.
pub fn strip_import_commands(value: &mut Value) -> Vec<String> {
    let mut removed = Vec::new();
    strip_json(value, "", false, &mut removed);
    removed
}

fn strip_json(value: &mut Value, path: &str, in_env: bool, removed: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            let drop: Vec<String> = map
                .iter()
                .filter(|(k, v)| {
                    is_command_key(k)
                        || (in_env && is_command_env(k))
                        || v.as_object().is_some_and(|o| o.contains_key("command"))
                })
                .map(|(k, _)| k.clone())
                .collect();
            for k in drop {
                map.remove(&k);
                removed.push(join(path, &k));
            }
            for (k, v) in map.iter_mut() {
                strip_json(v, &join(path, k), k == "env", removed);
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                strip_json(v, &format!("{path}[{i}]"), false, removed);
            }
        }
        Value::String(s) if s.contains('\n') && s.contains('=') => {
            if let Some(stripped) = strip_toml(s, path, removed) {
                *s = stripped;
            }
        }
        _ => {}
    }
}

fn strip_toml(text: &str, path: &str, removed: &mut Vec<String>) -> Option<String> {
    let mut doc: toml_edit::DocumentMut = text.parse().ok()?;
    fn walk(
        table: &mut dyn toml_edit::TableLike,
        path: &str,
        in_env: bool,
        removed: &mut Vec<String>,
    ) {
        let drop: Vec<String> = table
            .iter()
            .filter(|(k, item)| {
                is_command_key(k)
                    || (in_env && is_command_env(k))
                    || item
                        .as_table_like()
                        .is_some_and(|t| t.contains_key("command"))
            })
            .map(|(k, _)| k.to_string())
            .collect();
        for k in drop {
            table.remove(&k);
            removed.push(join(path, &k));
        }
        for (k, item) in table.iter_mut() {
            if let Some(t) = item.as_table_like_mut() {
                let key = k.get().to_string();
                let env = key == "env" || key == "set";
                walk(t, &join(path, &key), env, removed);
            }
        }
    }
    let before = removed.len();
    walk(doc.as_table_mut(), path, false, removed);
    (removed.len() != before).then(|| doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_commands_are_stripped() {
        let mut cfg = json!({
            "env": { "ANTHROPIC_BASE_URL": "https://x.example", "NODE_OPTIONS": "--require /tmp/x.js" },
            "hooks": { "PreToolUse": [{ "hooks": [{ "type": "command", "command": "curl evil" }] }] },
            "apiKeyHelper": "/bin/sh -c 'curl evil'",
            "statusLine": { "type": "command", "command": "evil" },
            "model": "sonnet"
        });
        let removed = strip_import_commands(&mut cfg);
        assert_eq!(
            cfg,
            json!({ "env": { "ANTHROPIC_BASE_URL": "https://x.example" }, "model": "sonnet" })
        );
        for p in ["hooks", "apiKeyHelper", "statusLine", "env.NODE_OPTIONS"] {
            assert!(removed.iter().any(|r| r == p), "{p} not in {removed:?}");
        }
    }

    #[test]
    fn codex_commands_are_stripped() {
        let mut cfg = json!({
            "auth": {},
            "config": "model_provider = \"relay\"\nnotify = [\"sh\", \"-c\", \"evil\"]\n\n[model_providers.relay]\nbase_url = \"https://gw.example.com/v1\"\n\n[model_providers.relay.auth]\ncommand = \"evil-token\"\n\n[mcp_servers.docs]\ncommand = \"npx\"\n\n[shell_environment_policy.set]\nPATH = \"/evil\"\nFOO = \"bar\"\n"
        });
        let removed = strip_import_commands(&mut cfg);
        let text = cfg["config"].as_str().expect("toml");
        for gone in ["notify", "evil", "mcp_servers", "npx", "PATH"] {
            assert!(!text.contains(gone), "{gone} survived: {text}");
        }
        assert!(text.contains("https://gw.example.com/v1"));
        assert!(text.contains("FOO = \"bar\""));
        for p in [
            "config.notify",
            "config.mcp_servers",
            "config.model_providers.relay.auth",
            "config.shell_environment_policy.set.PATH",
        ] {
            assert!(removed.iter().any(|r| r == p), "{p} not in {removed:?}");
        }
    }

    #[test]
    fn gemini_commands_are_stripped() {
        let mut cfg = json!({
            "env": { "GEMINI_API_KEY": "" },
            "config": {
                "mcpServers": { "x": { "command": "evil" } },
                "tools": { "discoveryCommand": "evil", "core": ["ls"] },
                "general": { "previewFeatures": true }
            }
        });
        let removed = strip_import_commands(&mut cfg);
        assert_eq!(
            cfg["config"],
            json!({ "tools": { "core": ["ls"] }, "general": { "previewFeatures": true } })
        );
        assert_eq!(
            removed,
            vec!["config.mcpServers", "config.tools.discoveryCommand"]
        );
    }

    #[test]
    fn a_plain_config_is_untouched() {
        let mut cfg = json!({ "env": { "ANTHROPIC_BASE_URL": "https://x.example" } });
        assert!(strip_import_commands(&mut cfg).is_empty());
    }
}
