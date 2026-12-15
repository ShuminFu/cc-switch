//! Secret redaction shared by the history, audit and share-bundle features.
//!
//! Secrets are found by field name ([`is_secret_key`]) and,
//! inside embedded config text (Codex `config` TOML), by common token shapes
//! ([`crate::session_manager::index::redact_secrets`]). Two strategies:
//!
//! * [`mask`] replaces a secret with `<redacted:xxxxxxxx>` (a short SHA-256
//!   prefix), so a diff still shows *that* a key changed without revealing it;
//! * [`strip`] blanks it, for bundles that leave the machine.
//!
//! [`fill_masked`] restores masked positions from another value (the current
//! provider), which is how a history rollback keeps today's key.

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::secrets::provider_vault;

pub const MASK_PREFIX: &str = "<redacted:";

/// Field names whose string value is free-form config text that can embed
/// credentials (Codex stores its whole `config.toml` in `config`).
const EMBEDDED_TEXT_FIELDS: &[&str] = &["config"];

/// Field names whose string values are secrets: the vault's list plus the
/// names MCP server specs use for credentials (`GITHUB_TOKEN`,
/// `Authorization` headers, `*_PASSWORD`). camelCase names are split first,
/// so `accessToken` counts as `access_token`.
pub fn is_secret_key(name: &str) -> bool {
    let n = provider_vault::normalize_field_name(name);
    provider_vault::is_secret_field(name)
        || n.ends_with("_token")
        || n.ends_with("_password")
        || n == "authorization"
        || n == "proxy_authorization"
        || n == "cookie"
}

/// [`is_secret_key`] plus typed paths whose name alone is too generic: the
/// `key` of a key-pool entry (`meta.apiKeyPool[*].key`).
fn is_secret_in(parent: Option<&str>, key: &str) -> bool {
    is_secret_key(key) || (key == "key" && parent == Some("apiKeyPool"))
}

/// Query parameters that carry credentials in URLs (`?key=`, `?token=`).
const SECRET_QUERY_PARAMS: &[&str] = &[
    "token",
    "key",
    "secret",
    "sig",
    "signature",
    "auth",
    "access_token",
    "api_key",
    "apikey",
    "password",
];

fn is_secret_query_param(name: &str) -> bool {
    let n = provider_vault::normalize_field_name(name);
    SECRET_QUERY_PARAMS.contains(&n.as_str()) || is_secret_key(name)
}

/// A command-line flag that takes a secret as its value (`--api-key`,
/// `-token`, `--client-secret`, `--db-password`).
fn is_secret_flag(flag: &str) -> bool {
    let name = flag
        .strip_prefix("--")
        .or_else(|| flag.strip_prefix('-'))
        .unwrap_or("");
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && ["key", "token", "secret", "password"]
            .iter()
            .any(|s| name.to_ascii_lowercase().ends_with(s))
}

fn short_hash(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    digest[..4].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn mask_secret(secret: &str) -> String {
    format!("{MASK_PREFIX}{}>", short_hash(secret))
}

pub fn is_masked(value: &str) -> bool {
    value.starts_with(MASK_PREFIX) && value.ends_with('>')
}

/// A string with a mask marker anywhere in it (`--api-key=<redacted:…>`,
/// `https://h/?token=<redacted:…>`).
fn contains_mask(value: &str) -> bool {
    value.contains(MASK_PREFIX)
}

/// Replace one secret part of a larger string; empty, masked and vault
/// placeholder values are kept.
fn replace_part(part: &str, replace: &dyn Fn(&str) -> String, count: &mut usize) -> String {
    if part.is_empty() || is_masked(part) || provider_vault::placeholder_ref(part).is_some() {
        return part.to_string();
    }
    *count += 1;
    replace(part)
}

/// Redact the password of `scheme://user:pass@host` and the values of
/// credential query parameters. Returns `None` when `s` is not a URL or
/// nothing changed.
fn redact_url(s: &str, replace: &dyn Fn(&str) -> String, count: &mut usize) -> Option<String> {
    let scheme_end = s.find("://")?;
    if scheme_end == 0
        || s.chars().any(char::is_whitespace)
        || !s[..scheme_end]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    let before = *count;
    let rest_start = scheme_end + 3;
    let rest = &s[rest_start..];
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    let mut out = String::with_capacity(s.len());
    out.push_str(&s[..rest_start]);
    match authority.rfind('@') {
        Some(at) => {
            let userinfo = &authority[..at];
            match userinfo.split_once(':') {
                Some((user, pass)) => {
                    out.push_str(user);
                    out.push(':');
                    out.push_str(&replace_part(pass, replace, count));
                }
                None => out.push_str(userinfo),
            }
            out.push_str(&authority[at..]);
        }
        None => out.push_str(authority),
    }
    let tail = &rest[auth_end..];
    let (before_frag, frag) = match tail.find('#') {
        Some(i) => (&tail[..i], &tail[i..]),
        None => (tail, ""),
    };
    match before_frag.split_once('?') {
        Some((path, query)) => {
            out.push_str(path);
            out.push('?');
            let params: Vec<String> = query
                .split('&')
                .map(|pair| match pair.split_once('=') {
                    Some((name, value)) if is_secret_query_param(name) => {
                        format!("{name}={}", replace_part(value, replace, count))
                    }
                    _ => pair.to_string(),
                })
                .collect();
            out.push_str(&params.join("&"));
        }
        None => out.push_str(before_frag),
    }
    out.push_str(frag);
    (*count != before).then_some(out)
}

/// Redact secrets inside one command-line argument list (MCP `args`):
/// the value after a secret flag, `--flag=VALUE`, `NAME=VALUE` with a secret
/// `NAME`, credentials in URLs and known token shapes.
fn redact_args(items: &mut [Value], replace: &dyn Fn(&str) -> String, count: &mut usize) {
    let mut value_is_secret = false;
    for item in items.iter_mut() {
        let Value::String(s) = item else {
            value_is_secret = false;
            continue;
        };
        if std::mem::take(&mut value_is_secret) && !s.starts_with('-') {
            *s = replace_part(s, replace, count);
            continue;
        }
        if is_secret_flag(s) {
            value_is_secret = true;
            continue;
        }
        if let Some((name, value)) = s.split_once('=') {
            if is_secret_flag(name) || (!name.starts_with('-') && is_secret_key(name)) {
                *s = format!("{name}={}", replace_part(value, replace, count));
                continue;
            }
        }
        if let Some(cleaned) = redact_url(s, replace, count) {
            *s = cleaned;
            continue;
        }
        if !contains_mask(s) && crate::session_manager::index::redact_secrets(s) != *s {
            *s = replace_part(s, replace, count);
        }
    }
}

fn walk(
    value: &mut Value,
    parent: Option<&str>,
    replace: &dyn Fn(&str) -> String,
    count: &mut usize,
) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                match child {
                    Value::String(s) if !s.is_empty() && is_secret_in(parent, key) => {
                        if !is_masked(s) && provider_vault::placeholder_ref(s).is_none() {
                            *s = replace(s);
                            *count += 1;
                        }
                    }
                    Value::String(s) if EMBEDDED_TEXT_FIELDS.contains(&key.as_str()) => {
                        let cleaned = crate::session_manager::index::redact_secrets(s);
                        if cleaned != *s {
                            *s = cleaned;
                            *count += 1;
                        }
                    }
                    Value::String(s) => {
                        if let Some(cleaned) = redact_url(s, replace, count) {
                            *s = cleaned;
                        }
                    }
                    Value::Array(items) if key == "args" => redact_args(items, replace, count),
                    _ => walk(child, Some(key), replace, count),
                }
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|v| walk(v, parent, replace, count)),
        _ => {}
    }
}

/// Replace every secret with a short, non-reversible marker. Returns the
/// masked value and the number of secrets found.
pub fn mask(value: &Value) -> (Value, usize) {
    let mut out = value.clone();
    let mut count = 0;
    walk(&mut out, None, &mask_secret, &mut count);
    (out, count)
}

/// Blank every secret (vault placeholders are blanked too: they mean nothing
/// on another device). Returns the stripped value and the number of secrets.
pub fn strip(value: &Value) -> (Value, usize) {
    let mut out = value.clone();
    let mut count = 0;
    strip_placeholders(&mut out, &mut count);
    walk(&mut out, None, &|_| String::new(), &mut count);
    (out, count)
}

fn strip_placeholders(value: &mut Value, count: &mut usize) {
    match value {
        Value::String(s) if provider_vault::placeholder_ref(s).is_some() => {
            s.clear();
            *count += 1;
        }
        Value::Object(map) => map.values_mut().for_each(|v| strip_placeholders(v, count)),
        Value::Array(items) => items.iter_mut().for_each(|v| strip_placeholders(v, count)),
        _ => {}
    }
}

/// JSON pointers of blank secret fields (what a recipient must fill in).
pub fn missing_secret_pointers(value: &Value) -> Vec<String> {
    fn go(value: &Value, parent: Option<&str>, pointer: &str, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    let child = format!("{pointer}/{}", k.replace('~', "~0").replace('/', "~1"));
                    match v {
                        Value::String(s) if s.is_empty() && is_secret_in(parent, k) => {
                            out.push(child)
                        }
                        _ => go(v, Some(k), &child, out),
                    }
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter().enumerate() {
                    go(v, parent, &format!("{pointer}/{i}"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    go(value, None, "", &mut out);
    out
}

/// Replace masked markers in `target` with the value at the same position of
/// `source`; markers without a counterpart become empty strings. Returns the
/// pointers that could not be filled.
pub fn fill_masked(target: &mut Value, source: Option<&Value>) -> Vec<String> {
    fn go(target: &mut Value, source: Option<&Value>, pointer: &str, missing: &mut Vec<String>) {
        match target {
            Value::String(s) if contains_mask(s) => {
                match source.and_then(|src| src.pointer(pointer)) {
                    Some(Value::String(v)) if !v.is_empty() => *s = v.clone(),
                    _ => {
                        s.clear();
                        missing.push(pointer.to_string());
                    }
                }
            }
            Value::Object(map) => {
                for (k, v) in map.iter_mut() {
                    let child = format!("{pointer}/{}", k.replace('~', "~0").replace('/', "~1"));
                    go(v, source, &child, missing);
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter_mut().enumerate() {
                    go(v, source, &format!("{pointer}/{i}"), missing);
                }
            }
            _ => {}
        }
    }
    let mut missing = Vec::new();
    go(target, source, "", &mut missing);
    missing
}

/// SHA-256 of a value with object keys sorted, so equal documents hash equal
/// regardless of key order.
pub fn canonical_hash(value: &Value) -> String {
    fn canonical(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                let mut out = serde_json::Map::new();
                for k in keys {
                    out.insert(k.clone(), canonical(&map[k]));
                }
                Value::Object(out)
            }
            Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
            other => other.clone(),
        }
    }
    let text = serde_json::to_string(&canonical(value)).unwrap_or_default();
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-ant-very-secret-123456",
                "ANTHROPIC_BASE_URL": "https://relay.example.com"
            },
            "auth": { "OPENAI_API_KEY": "sk-openai-abcdef" },
            "config": "model = \"gpt\"\nexperimental_bearer_token = \"sk-proj-abcdefghijklmnopqrstuvwx\"\n"
        })
    }

    #[test]
    fn mask_hides_secrets_but_keeps_other_fields() {
        let (masked, n) = mask(&sample());
        let text = masked.to_string();
        assert!(n >= 2);
        assert!(!text.contains("sk-ant-very-secret"));
        assert!(!text.contains("sk-openai-abcdef"));
        assert!(text.contains("relay.example.com"));
        assert!(is_masked(
            masked["env"]["ANTHROPIC_AUTH_TOKEN"].as_str().unwrap()
        ));
        // Same secret, same marker: diffs stay stable.
        assert_eq!(mask(&sample()).0, masked);
    }

    #[test]
    fn strip_blanks_secrets_and_reports_them_missing() {
        let (stripped, _) = strip(&sample());
        assert_eq!(stripped["env"]["ANTHROPIC_AUTH_TOKEN"], "");
        assert_eq!(
            stripped["env"]["ANTHROPIC_BASE_URL"],
            "https://relay.example.com"
        );
        let missing = missing_secret_pointers(&stripped);
        assert!(missing.contains(&"/env/ANTHROPIC_AUTH_TOKEN".to_string()));
        assert!(missing.contains(&"/auth/OPENAI_API_KEY".to_string()));
    }

    #[test]
    fn fill_masked_takes_current_values() {
        let (mut masked, _) = mask(&sample());
        let current = json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-new" } });
        let missing = fill_masked(&mut masked, Some(&current));
        assert_eq!(masked["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-new");
        assert_eq!(masked["auth"]["OPENAI_API_KEY"], "");
        assert_eq!(missing, vec!["/auth/OPENAI_API_KEY".to_string()]);
    }

    #[test]
    fn mcp_credentials_are_secrets() {
        for k in ["GITHUB_TOKEN", "Authorization", "DB_PASSWORD", "apiKey"] {
            assert!(is_secret_key(k), "{k}");
        }
        for k in ["max_tokens", "command", "url", "token_limit"] {
            assert!(!is_secret_key(k), "{k}");
        }
    }

    #[test]
    fn camel_case_names_are_split_before_matching() {
        for k in [
            "accessToken",
            "secretAccessKey",
            "refreshToken",
            "clientSecret",
            "dbPassword",
            "OpenAIApiKey",
        ] {
            assert!(is_secret_key(k), "{k}");
        }
        for k in [
            "maxOutputTokens",
            "promptCacheKey",
            "apiKeyField",
            "accessKeyId",
            "partnerPromotionKey",
            "key",
        ] {
            assert!(!is_secret_key(k), "{k}");
        }
    }

    #[test]
    fn mcp_args_secrets_are_redacted() {
        let spec = json!({
            "command": "npx",
            "args": [
                "-y", "pkg", "--api-key", "arg-secret-1", "--token=arg-secret-2",
                "GITHUB_TOKEN=arg-secret-3", "--verbose", "--max-tokens", "100",
                "--header", "Authorization: Bearer abcdefghijklmnopqrstuvwxyz",
                "https://u:arg-secret-4@h.example/x?key=arg-secret-5&lang=en"
            ]
        });
        let (stripped, n) = strip(&spec);
        let text = stripped.to_string();
        for i in 1..=5 {
            assert!(!text.contains(&format!("arg-secret-{i}")), "{i}: {text}");
        }
        assert!(!text.contains("abcdefghijklmnopqrstuvwxyz"));
        assert_eq!(n, 6);
        let args = stripped["args"].as_array().unwrap();
        assert_eq!(args[2], "--api-key");
        assert_eq!(args[3], "");
        assert_eq!(args[4], "--token=");
        assert_eq!(args[5], "GITHUB_TOKEN=");
        assert_eq!(args[8], "100");
        assert_eq!(args[11], "https://u:@h.example/x?key=&lang=en");

        // Masking keeps the shape and is stable, and a rollback refills the
        // embedded markers from the current value.
        let (masked, _) = mask(&spec);
        assert_eq!(mask(&spec).0, masked);
        assert!(masked["args"][4]
            .as_str()
            .unwrap()
            .starts_with("--token=<redacted:"));
        let mut restored = masked.clone();
        assert!(fill_masked(&mut restored, Some(&spec)).is_empty());
        assert_eq!(restored, spec);
    }

    #[test]
    fn url_tokens_are_redacted_but_plain_urls_and_code_are_kept() {
        let v = json!({
            "url": "https://mcp.example.com/sse?token=url-secret#top",
            "baseUrl": "https://relay.example.com/v1?apiKey=url-secret-2&model=x",
            "homepage": "https://example.com/docs?page=2",
            "code": "fetch(\"https://x/api?key=\" + key)"
        });
        let (stripped, _) = strip(&v);
        assert_eq!(stripped["url"], "https://mcp.example.com/sse?token=#top");
        assert_eq!(
            stripped["baseUrl"],
            "https://relay.example.com/v1?apiKey=&model=x"
        );
        assert_eq!(stripped["homepage"], v["homepage"]);
        assert_eq!(stripped["code"], v["code"]);
    }

    /// Golden test: a secret in every secret-bearing field of Provider,
    /// ProviderMeta and McpServer is gone after strip and after mask.
    #[test]
    fn strip_and_mask_remove_every_planted_secret() {
        use crate::app_config::McpServer;
        use crate::provider::{ApiKeyPoolEntry, Provider, ProviderMeta, UsageScript};

        let mut provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": "planted-env-token",
                    "ANTHROPIC_BASE_URL": "https://relay.example.com/v1?key=planted-base-url"
                },
                "auth": { "OPENAI_API_KEY": "planted-auth-key" },
                "config": "model = \"m\"\nexperimental_bearer_token = \"planted-toml\"\n"
            }),
            None,
        );
        let usage: UsageScript = serde_json::from_value(json!({
            "enabled": true,
            "language": "javascript",
            "code": "return 1",
            "apiKey": "planted-usage-key",
            "accessToken": "planted-usage-access",
            "secretAccessKey": "planted-usage-aws",
            "accessKeyId": "AKID-not-secret",
            "baseUrl": "https://usage.example.com"
        }))
        .unwrap();
        provider.meta = Some(ProviderMeta {
            api_key_pool: vec![
                ApiKeyPoolEntry {
                    label: "backup".into(),
                    key: "planted-pool-1".into(),
                },
                ApiKeyPoolEntry {
                    label: "spare".into(),
                    key: "planted-pool-2".into(),
                },
            ],
            usage_script: Some(usage),
            ..Default::default()
        });
        let server: McpServer = serde_json::from_value(json!({
            "id": "m",
            "name": "M",
            "server": {
                "type": "stdio",
                "command": "npx",
                "args": ["pkg", "--api-key", "planted-arg-flag", "API_TOKEN=planted-arg-kv"],
                "env": { "GITHUB_TOKEN": "planted-mcp-env" },
                "headers": { "Authorization": "Bearer planted-mcp-header" },
                "url": "https://mcp.example.com/sse?token=planted-mcp-url"
            },
            "apps": {}
        }))
        .unwrap();
        let planted = [
            "planted-env-token",
            "planted-base-url",
            "planted-auth-key",
            "planted-toml",
            "planted-usage-key",
            "planted-usage-access",
            "planted-usage-aws",
            "planted-pool-1",
            "planted-pool-2",
            "planted-arg-flag",
            "planted-arg-kv",
            "planted-mcp-env",
            "planted-mcp-header",
            "planted-mcp-url",
        ];
        let doc = json!({
            "provider": serde_json::to_value(&provider).unwrap(),
            "mcp": serde_json::to_value(&server).unwrap(),
        });
        assert!(planted.iter().all(|p| doc.to_string().contains(p)));
        for (name, out) in [("strip", strip(&doc).0), ("mask", mask(&doc).0)] {
            let text = out.to_string();
            for p in planted {
                assert!(!text.contains(p), "{name} left {p}");
            }
            assert!(text.contains("AKID-not-secret"), "{name}");
            assert!(text.contains("backup"), "{name}");
        }
        let missing = missing_secret_pointers(&strip(&doc).0);
        assert!(missing.contains(&"/provider/meta/apiKeyPool/1/key".to_string()));
        assert!(missing.contains(&"/provider/meta/usage_script/accessToken".to_string()));
    }

    #[test]
    fn canonical_hash_ignores_key_order() {
        let a = json!({"a": 1, "b": {"c": 2, "d": 3}});
        let b = json!({"b": {"d": 3, "c": 2}, "a": 1});
        assert_eq!(canonical_hash(&a), canonical_hash(&b));
        assert_ne!(canonical_hash(&a), canonical_hash(&json!({"a": 2})));
    }
}
