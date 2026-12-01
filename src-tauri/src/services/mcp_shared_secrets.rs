//! User-named shared secrets for MCP servers (MCP-F2).
//!
//! An MCP env value, header, argument or URL may contain `${secret:NAME}`
//! tokens, e.g. `"Authorization": "Bearer ${secret:GITHUB_TOKEN}"`. The value of
//! `NAME` lives in the OS keychain (account `cc-switch-shared/<NAME>`), so one
//! secret can be shared by several servers. The database, SQL exports and sync
//! snapshots keep the tokens as written; they are substituted only when a
//! server is written to an app's live config (`McpService`).
//!
//! The list of names (never values) is kept in the settings row
//! [`NAMES_KEY`], so the UI can show secrets that are referenced but not set
//! on this device (for example after a sync from another machine).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;

use crate::database::Database;
use crate::error::AppError;

/// Settings row with the JSON array of defined names.
pub(crate) const NAMES_KEY: &str = "mcp_shared_secret_names";
const TOKEN_OPEN: &str = "${secret:";
const ACCOUNT_PREFIX: &str = "cc-switch-shared/";
const MAX_NAME_LEN: usize = 64;
const MAX_VALUE_LEN: usize = 1024;

#[derive(Debug, Clone, Serialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpSharedSecretInfo {
    pub name: String,
    /// A value is stored in this device's keychain.
    pub has_value: bool,
    /// Ids of MCP servers whose spec references this name.
    pub used_by: Vec<String>,
}

/// `[A-Za-z0-9_][A-Za-z0-9_.-]{0,63}`
pub fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= MAX_NAME_LEN
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn validate_name(name: &str) -> Result<(), AppError> {
    if is_valid_name(name) {
        Ok(())
    } else {
        Err(AppError::localized(
            "mcp.shared_secret_invalid_name",
            format!("密钥名称无效: {name}（允许字母、数字、_ . -，最长 64）"),
            format!(
                "Invalid secret name: {name} (letters, digits, _ . - only, up to 64 characters)"
            ),
        ))
    }
}

fn account(name: &str) -> String {
    format!("{ACCOUNT_PREFIX}{name}")
}

/// Every `${secret:NAME}` token (with a valid name) in `s`, as
/// `(byte range, name)`.
fn tokens(s: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = s[from..].find(TOKEN_OPEN) {
        let start = from + rel;
        let name_start = start + TOKEN_OPEN.len();
        match s[name_start..].find('}') {
            Some(len) if is_valid_name(&s[name_start..name_start + len]) => {
                let end = name_start + len + 1;
                out.push((start..end, &s[name_start..name_start + len]));
                from = end;
            }
            _ => from = name_start,
        }
    }
    out
}

/// The string holds at least one `${secret:NAME}` token.
pub(crate) fn contains_reference(s: &str) -> bool {
    s.contains(TOKEN_OPEN) && !tokens(s).is_empty()
}

fn walk_strings(value: &mut Value, f: &mut impl FnMut(&mut String)) {
    match value {
        Value::String(s) => f(s),
        Value::Array(items) => items.iter_mut().for_each(|v| walk_strings(v, f)),
        Value::Object(map) => map.values_mut().for_each(|v| walk_strings(v, f)),
        _ => {}
    }
}

/// Names referenced anywhere in `value`.
pub fn referenced_names(value: &Value) -> BTreeSet<String> {
    let mut copy = value.clone();
    let mut names = BTreeSet::new();
    walk_strings(&mut copy, &mut |s| {
        for (_, name) in tokens(s) {
            names.insert(name.to_string());
        }
    });
    names
}

/// Substitute every token using `lookup`; names `lookup` cannot answer are
/// returned (and their tokens left in place).
fn substitute(
    value: &mut Value,
    lookup: &mut impl FnMut(&str) -> Option<String>,
) -> BTreeSet<String> {
    let mut missing = BTreeSet::new();
    walk_strings(value, &mut |s| {
        let found = tokens(s);
        if found.is_empty() {
            return;
        }
        let mut out = String::with_capacity(s.len());
        let mut last = 0;
        for (range, name) in found {
            out.push_str(&s[last..range.start]);
            match lookup(name) {
                Some(v) => out.push_str(&v),
                None => {
                    missing.insert(name.to_string());
                    out.push_str(&s[range.clone()]);
                }
            }
            last = range.end;
        }
        out.push_str(&s[last..]);
        *s = out;
    });
    missing
}

/// Replace every `${secret:NAME}` in `value` with the stored secret. Fails,
/// naming the missing secrets, if any of them has no value on this device, so
/// a literal token never reaches a live config.
pub fn resolve(db: &Database, value: &mut Value) -> Result<(), AppError> {
    if referenced_names(value).is_empty() {
        return Ok(());
    }
    let mut errors = Vec::new();
    let missing = substitute(
        value,
        &mut |name| match db.secrets.get_raw(&account(name)) {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("{name}: {e}"));
                None
            }
        },
    );
    if missing.is_empty() {
        return Ok(());
    }
    let list = missing.into_iter().collect::<Vec<_>>().join(", ");
    let detail = if errors.is_empty() {
        String::new()
    } else {
        format!(" ({})", errors.join("; "))
    };
    Err(AppError::localized(
        "mcp.shared_secret_missing",
        format!("共享密钥未设置: {list}{detail}"),
        format!("Shared secret not set on this device: {list}{detail}"),
    ))
}

fn stored_names(db: &Database) -> Result<BTreeSet<String>, AppError> {
    Ok(db
        .get_setting(NAMES_KEY)?
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|n| is_valid_name(n))
        .collect())
}

fn save_names(db: &Database, names: &BTreeSet<String>) -> Result<(), AppError> {
    let list: Vec<&String> = names.iter().collect();
    db.set_setting(
        NAMES_KEY,
        &serde_json::to_string(&list).map_err(|e| AppError::Config(e.to_string()))?,
    )
}

/// Defined names plus every name referenced by a saved MCP server.
pub fn list(db: &Database) -> Result<Vec<McpSharedSecretInfo>, AppError> {
    let mut by_name: BTreeMap<String, Vec<String>> = stored_names(db)?
        .into_iter()
        .map(|n| (n, Vec::new()))
        .collect();
    for (id, server) in db.get_all_mcp_servers()? {
        for name in referenced_names(&server.server) {
            by_name.entry(name).or_default().push(id.clone());
        }
    }
    Ok(by_name
        .into_iter()
        .map(|(name, used_by)| McpSharedSecretInfo {
            has_value: db.secrets.get_raw(&account(&name)).ok().flatten().is_some(),
            name,
            used_by,
        })
        .collect())
}

/// Create or replace a secret's value in the keychain.
pub fn set(db: &Database, name: &str, value: &str) -> Result<(), AppError> {
    validate_name(name)?;
    if value.is_empty() || value.len() > MAX_VALUE_LEN {
        return Err(AppError::localized(
            "mcp.shared_secret_invalid_value",
            "密钥值不能为空且不超过 1024 字节",
            "The secret value must be non-empty and at most 1024 bytes",
        ));
    }
    db.secrets
        .put_raw(&account(name), value)
        .map_err(|e| keychain_error(&e))?;
    let mut names = stored_names(db)?;
    if names.insert(name.to_string()) {
        save_names(db, &names)?;
    }
    Ok(())
}

/// Delete a secret. Refused while a saved MCP server still references it.
pub fn delete(db: &Database, name: &str) -> Result<(), AppError> {
    validate_name(name)?;
    let users: Vec<String> = db
        .get_all_mcp_servers()?
        .into_iter()
        .filter(|(_, s)| referenced_names(&s.server).contains(name))
        .map(|(id, _)| id)
        .collect();
    if !users.is_empty() {
        let list = users.join(", ");
        return Err(AppError::localized(
            "mcp.shared_secret_in_use",
            format!("密钥 {name} 仍被这些 MCP 服务器使用: {list}"),
            format!("Secret {name} is still used by these MCP servers: {list}"),
        ));
    }
    db.secrets
        .delete_raw(&account(name))
        .map_err(|e| keychain_error(&e))?;
    let mut names = stored_names(db)?;
    if names.remove(name) {
        save_names(db, &names)?;
    }
    Ok(())
}

fn keychain_error(e: &str) -> AppError {
    AppError::localized(
        "secrets.keychain_unavailable",
        format!("系统钥匙串不可用: {e}"),
        format!("The system keychain is not available: {e}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::McpServer;
    use crate::services::secret_store::MemoryStore;
    use serde_json::json;
    use std::sync::Arc;

    fn db() -> Database {
        Database::memory_with_secret_store(Arc::new(MemoryStore::default())).unwrap()
    }

    fn server(id: &str, spec: Value) -> McpServer {
        McpServer {
            id: id.into(),
            name: id.into(),
            server: spec,
            apps: Default::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        }
    }

    #[test]
    fn names_are_validated() {
        assert!(is_valid_name("GITHUB_TOKEN"));
        assert!(is_valid_name("team.api-key_2"));
        assert!(!is_valid_name(""));
        assert!(!is_valid_name("-x"));
        assert!(!is_valid_name("has space"));
        assert!(!is_valid_name(&"a".repeat(65)));
    }

    #[test]
    fn tokens_inside_text_are_found_and_invalid_ones_ignored() {
        assert!(contains_reference("Bearer ${secret:GH}"));
        assert!(!contains_reference("${secret:bad name}"));
        assert!(!contains_reference("${secret:GH"));
        assert!(!contains_reference("plain"));
        let names = referenced_names(&json!({
            "env": {"A": "${secret:ONE}", "B": "x-${secret:TWO}-${secret:ONE}"},
            "args": ["--key", "${secret:THREE}"]
        }));
        assert_eq!(
            names.into_iter().collect::<Vec<_>>(),
            vec!["ONE", "THREE", "TWO"]
        );
    }

    #[test]
    fn shared_secret_resolves_in_several_servers_and_is_listed() {
        let db = db();
        set(&db, "GH", "ghp_shared").unwrap();
        let a = server(
            "a",
            json!({"type": "http", "url": "https://a", "headers": {"Authorization": "Bearer ${secret:GH}"}}),
        );
        let b = server(
            "b",
            json!({"command": "x", "env": {"GITHUB_TOKEN": "${secret:GH}", "OTHER": "${secret:MISSING}"}}),
        );
        db.save_mcp_server(&a).unwrap();
        db.save_mcp_server(&b).unwrap();

        let mut spec = a.server.clone();
        resolve(&db, &mut spec).unwrap();
        assert_eq!(spec["headers"]["Authorization"], "Bearer ghp_shared");

        let mut spec = b.server.clone();
        let err = resolve(&db, &mut spec).unwrap_err().to_string();
        assert!(err.contains("MISSING"), "{err}");

        let listed = list(&db).unwrap();
        assert_eq!(
            listed,
            vec![
                McpSharedSecretInfo {
                    name: "GH".into(),
                    has_value: true,
                    used_by: vec!["a".into(), "b".into()],
                },
                McpSharedSecretInfo {
                    name: "MISSING".into(),
                    has_value: false,
                    used_by: vec!["b".into()],
                },
            ]
        );

        // The database keeps the token, not the value.
        let stored = db.get_all_mcp_servers().unwrap();
        assert_eq!(
            stored["a"].server["headers"]["Authorization"],
            "Bearer ${secret:GH}"
        );

        // In use → refused; once unused → deleted from keychain and index.
        assert!(delete(&db, "GH").is_err());
        db.delete_mcp_server("a").unwrap();
        db.delete_mcp_server("b").unwrap();
        delete(&db, "GH").unwrap();
        assert!(list(&db).unwrap().is_empty());
        let mut spec = a.server.clone();
        assert!(resolve(&db, &mut spec).is_err());
    }

    #[test]
    fn keychain_mode_keeps_shared_tokens_in_the_database() {
        let db = db();
        db.set_setting(
            crate::services::secret_store::SECRETS_IN_KEYCHAIN_KEY,
            "true",
        )
        .unwrap();
        let s = server(
            "s",
            json!({"command": "x", "env": {"API_KEY": "${secret:K}", "TOKEN": "sk-real"}}),
        );
        db.save_mcp_server(&s).unwrap();
        let conn = db.conn.lock().unwrap();
        let raw: String = conn
            .query_row(
                "SELECT server_config FROM mcp_servers WHERE id = 's'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(raw.contains("${secret:K}"), "{raw}");
        assert!(!raw.contains("sk-real"), "{raw}");
    }

    #[test]
    fn sync_stripping_keeps_shared_tokens() {
        let mut v = json!({
            "env": {"API_KEY": "${secret:K}", "TOKEN": "sk-real"},
            "args": ["--api-key", "${secret:K}", "--token", "abc"]
        });
        crate::services::sync_secrets::redact_value(&mut v);
        assert_eq!(v["env"]["API_KEY"], "${secret:K}");
        assert_ne!(v["env"]["TOKEN"], "sk-real");
        assert_eq!(v["args"][1], "${secret:K}");
        assert_ne!(v["args"][3], "abc");
    }
}
