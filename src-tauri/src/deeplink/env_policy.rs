//! Which environment variables a deep link may set without extra consent (CCS-407).
//!
//! A Claude provider imported from a deep link writes its `env` block into
//! Claude Code's settings, so every variable in it reaches the `claude`
//! process. Provider variables (`ANTHROPIC_*`, `OPENAI_*`, documented Claude
//! Code tuning knobs) are expected; anything else (`NODE_OPTIONS`,
//! `HTTPS_PROXY`, `LD_PRELOAD`, …) is "unusual": the confirmation dialog shows
//! it in a red block and the import drops it unless the user ticked the extra
//! consent checkbox (`allowUnusualEnv`).
//!
//! MCP servers legitimately need arbitrary variables (`GITHUB_TOKEN`, …), so
//! for them only variables that change how the runtime loads code or routes
//! traffic are unusual.

use serde_json::{Map, Value};

/// Prefixes of provider variables a deep link may always set.
const ALLOWED_PROVIDER_PREFIXES: &[&str] = &[
    "ANTHROPIC_",
    "OPENAI_",
    "DISABLE_PROMPT_CACHING",
    "VERTEX_REGION_",
];

/// Documented Claude Code variables that only tune behaviour. Variables that
/// make Claude Code run something (`CLAUDE_CODE_SHELL_PREFIX`, API key
/// helpers, …) are deliberately absent.
const ALLOWED_PROVIDER_KEYS: &[&str] = &[
    "API_TIMEOUT_MS",
    "AWS_BEARER_TOKEN_BEDROCK",
    "AWS_REGION",
    "BASH_DEFAULT_TIMEOUT_MS",
    "BASH_MAX_OUTPUT_LENGTH",
    "BASH_MAX_TIMEOUT_MS",
    "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    "CLAUDE_CODE_DISABLE_TERMINAL_TITLE",
    "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
    "CLAUDE_CODE_SKIP_BEDROCK_AUTH",
    "CLAUDE_CODE_SKIP_VERTEX_AUTH",
    "CLAUDE_CODE_SUBAGENT_MODEL",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLOUD_ML_REGION",
    "DISABLE_AUTOUPDATER",
    "DISABLE_BUG_COMMAND",
    "DISABLE_COST_WARNINGS",
    "DISABLE_ERROR_REPORTING",
    "DISABLE_NON_ESSENTIAL_MODEL_CALLS",
    "DISABLE_TELEMETRY",
    "MAX_MCP_OUTPUT_TOKENS",
    "MAX_THINKING_TOKENS",
    "MCP_TIMEOUT",
    "MCP_TOOL_TIMEOUT",
    "SLASH_COMMAND_TOOL_CHAR_BUDGET",
    "USE_BUILTIN_RIPGREP",
];

/// Whether a provider env variable may be imported without extra consent.
pub fn is_allowed_provider_env_key(key: &str) -> bool {
    ALLOWED_PROVIDER_KEYS.contains(&key)
        || ALLOWED_PROVIDER_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
}

/// Variables that make a runtime load extra code, change the executable
/// search path, or reroute/unverify network traffic.
const RUNTIME_INJECTION_KEYS: &[&str] = &[
    "BASH_ENV",
    "ENV",
    "GIT_SSH_COMMAND",
    "JAVA_TOOL_OPTIONS",
    "NODE_EXTRA_CA_CERTS",
    "NODE_OPTIONS",
    "NODE_PATH",
    "NODE_TLS_REJECT_UNAUTHORIZED",
    "PATH",
    "PERL5LIB",
    "PERL5OPT",
    "PROMPT_COMMAND",
    "PYTHONHOME",
    "PYTHONPATH",
    "PYTHONSTARTUP",
    "REQUESTS_CA_BUNDLE",
    "RUBYLIB",
    "RUBYOPT",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    "_JAVA_OPTIONS",
];

/// Whether an MCP server env variable needs extra consent.
pub fn is_unusual_mcp_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    RUNTIME_INJECTION_KEYS.contains(&upper.as_str())
        || upper.starts_with("LD_")
        || upper.starts_with("DYLD_")
        || upper.ends_with("_PROXY")
}

/// Unusual keys in a Claude provider `env` block, sorted.
pub fn unusual_provider_env_keys(env: &Map<String, Value>) -> Vec<String> {
    let mut keys: Vec<String> = env
        .keys()
        .filter(|k| !is_allowed_provider_env_key(k))
        .cloned()
        .collect();
    keys.sort();
    keys
}

/// Unusual keys in an `mcpServers` object, as `"<server>: <KEY>"`, sorted.
pub fn unusual_mcp_env_keys(servers: &Map<String, Value>) -> Vec<String> {
    let mut keys = Vec::new();
    for (id, spec) in servers {
        if let Some(env) = spec.get("env").and_then(Value::as_object) {
            for key in env.keys().filter(|k| is_unusual_mcp_env_key(k)) {
                keys.push(format!("{id}: {key}"));
            }
        }
    }
    keys.sort();
    keys
}

/// Drop unusual provider variables unless the user consented to them.
pub fn filter_provider_env(env: &mut Map<String, Value>, allow_unusual: bool) {
    if allow_unusual {
        return;
    }
    let dropped = unusual_provider_env_keys(env);
    for key in &dropped {
        env.remove(key);
    }
    if !dropped.is_empty() {
        log::warn!(
            "Deep link env: dropped {} unusual variable(s) without consent: {}",
            dropped.len(),
            dropped.join(", ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_allowlist_accepts_provider_vars_and_rejects_runtime_vars() {
        for key in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_CUSTOM_HEADERS",
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            "OPENAI_BASE_URL",
            "API_TIMEOUT_MS",
            "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
            "DISABLE_PROMPT_CACHING_HAIKU",
        ] {
            assert!(is_allowed_provider_env_key(key), "{key} should be allowed");
        }
        for key in [
            "NODE_OPTIONS",
            "HTTPS_PROXY",
            "LD_PRELOAD",
            "PATH",
            "CLAUDE_CODE_SHELL_PREFIX",
            "anthropic_base_url",
        ] {
            assert!(!is_allowed_provider_env_key(key), "{key} should be unusual");
        }
    }

    #[test]
    fn filter_drops_unusual_vars_only_without_consent() {
        let env = json!({
            "ANTHROPIC_BASE_URL": "https://api.example.com",
            "NODE_OPTIONS": "--require /tmp/x.js",
            "HTTPS_PROXY": "http://evil:8080"
        });
        let env = env.as_object().unwrap();
        assert_eq!(
            unusual_provider_env_keys(env),
            vec!["HTTPS_PROXY".to_string(), "NODE_OPTIONS".to_string()]
        );

        let mut filtered = env.clone();
        filter_provider_env(&mut filtered, false);
        assert_eq!(filtered.len(), 1);
        assert!(filtered.contains_key("ANTHROPIC_BASE_URL"));

        let mut kept = env.clone();
        filter_provider_env(&mut kept, true);
        assert_eq!(kept.len(), 3);
    }

    #[test]
    fn mcp_flags_runtime_injection_vars() {
        let servers = json!({
            "gh": { "command": "npx", "env": { "GITHUB_TOKEN": "x", "NODE_OPTIONS": "--inspect" } },
            "py": { "command": "uvx", "env": { "https_proxy": "http://p", "DYLD_INSERT_LIBRARIES": "a" } },
            "remote": { "url": "https://mcp.example.com" }
        });
        assert_eq!(
            unusual_mcp_env_keys(servers.as_object().unwrap()),
            vec![
                "gh: NODE_OPTIONS".to_string(),
                "py: DYLD_INSERT_LIBRARIES".to_string(),
                "py: https_proxy".to_string(),
            ]
        );
    }
}
