//! Stripping secrets from unencrypted sync uploads (FEAT-12).
//!
//! Without a sync passphrase, uploads go to WebDAV / S3 in plain text. Before
//! dumping, secret-looking string fields in provider settings, MCP server
//! configs and universal providers are replaced by [`MARKER`] in an in-memory
//! copy of the database. On import, every marker is filled from this device's
//! own copy of the same row (same provider / server / universal provider), or
//! cleared when the device has none, so markers never reach live configs.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

/// Placeholder written instead of a secret in stripped uploads.
pub(crate) const MARKER: &str = "__cc_switch_secret_stripped__";

/// JSON columns that may contain secrets, with the columns that identify a row.
struct Target {
    table: &'static str,
    key_cols: &'static [&'static str],
    json_col: &'static str,
    /// Extra row filter (the `universal_providers` settings row).
    filter: Option<&'static str>,
}

const TARGETS: &[Target] = &[
    Target {
        table: "providers",
        key_cols: &["id", "app_type"],
        json_col: "settings_config",
        filter: None,
    },
    Target {
        table: "mcp_servers",
        key_cols: &["id"],
        json_col: "server_config",
        filter: None,
    },
    Target {
        table: "settings",
        key_cols: &["key"],
        json_col: "value",
        // the GitHub token for private skill repos is stripped too (SKILL-F2)
        filter: Some("key IN ('universal_providers', 'skill_github_auth')"),
    },
];

/// Field names treated as secrets (compared case-insensitively, ignoring `-`/`_`).
pub(crate) fn is_secret_key(name: &str) -> bool {
    let n: String = name
        .chars()
        .filter(|c| *c != '_' && *c != '-')
        .collect::<String>()
        .to_ascii_lowercase();
    n.contains("apikey")
        || n.contains("authtoken")
        || n.contains("accesstoken")
        || n.contains("secret")
        || n.contains("password")
        || n.contains("bearer")
        || n == "authorization"
        // GITHUB_TOKEN, HF_TOKEN, …; but not counts such as max_token / max_tokens
        || (n.ends_with("token") && !n.starts_with("max"))
}

/// Replace secret string values with the marker; returns how many were replaced.
///
/// Strings that hold a whole config file (Codex / Grok `config.toml`, …) have
/// each embedded secret replaced by `MARKER:<key path>`, so the importer can
/// look the same key up in its own copy of that text.
pub(crate) fn redact_value(value: &mut Value) -> usize {
    match value {
        Value::Object(map) => {
            let mut n = 0;
            for (k, v) in map.iter_mut() {
                match v {
                    // `${secret:NAME}` references carry no secret and must
                    // reach other devices unchanged (MCP-F2).
                    Value::String(s) if is_secret_key(k) && !s.is_empty() && !is_shared_ref(s) => {
                        *s = MARKER.to_string();
                        n += 1;
                    }
                    Value::Array(items) if k == "args" => n += redact_args(items),
                    _ => n += redact_value(v),
                }
            }
            n
        }
        Value::Array(items) => items.iter_mut().map(redact_value).sum(),
        Value::String(text) => redact_embedded(text),
        _ => 0,
    }
}

fn is_shared_ref(s: &str) -> bool {
    crate::services::mcp_shared_secrets::contains_reference(s)
}

/// Command-line flags whose value is a secret (`--api-key sk-…`, `--token=…`).
fn is_secret_flag(arg: &str) -> bool {
    let name = arg.trim_start_matches('-');
    arg.starts_with('-') && !name.is_empty() && is_secret_key(name)
}

/// Strip secrets passed as command-line arguments of an MCP server.
fn redact_args(items: &mut [Value]) -> usize {
    let mut n = 0;
    let mut next_is_secret = false;
    for item in items.iter_mut() {
        let Value::String(arg) = item else {
            next_is_secret = false;
            continue;
        };
        if is_shared_ref(arg) {
            next_is_secret = false;
            continue;
        }
        if next_is_secret && !arg.is_empty() && !arg.starts_with('-') {
            *arg = MARKER.to_string();
            n += 1;
            next_is_secret = false;
            continue;
        }
        next_is_secret = false;
        if let Some((flag, value)) = arg.split_once('=') {
            if is_secret_flag(flag) && !value.is_empty() {
                *arg = format!("{flag}={MARKER}");
                n += 1;
            }
        } else if is_secret_flag(arg) {
            next_is_secret = true;
        }
    }
    n
}

/// Strip secrets embedded in a config-file text; returns how many were replaced.
fn redact_embedded(text: &mut String) -> usize {
    let found = crate::services::secret_store::embedded_secrets_with_paths(text);
    if found.is_empty() {
        return 0;
    }
    let pairs: Vec<(String, String)> = found
        .iter()
        .map(|(path, secret)| {
            (
                secret.clone(),
                format!(
                    "{MARKER}:{}",
                    crate::services::secret_store::encode_path(path)
                ),
            )
        })
        .collect();
    *text = crate::services::secret_store::substitute_embedded(text, &pairs);
    found.len()
}

/// Characters a marker token's encoded path can contain.
fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '%' | '/')
}

/// Replace `MARKER:<path>` tokens in a text with the value at that path in the
/// local copy of the text, or with "" when the local copy has none.
fn restore_embedded(text: &str, local_text: Option<&str>) -> String {
    let prefix = format!("{MARKER}:");
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(&prefix) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + prefix.len()..];
        let end = after
            .char_indices()
            .find(|(_, c)| !is_token_char(*c))
            .map(|(i, _)| i)
            .unwrap_or(after.len());
        let path = crate::services::secret_store::decode_path(&after[..end]);
        let local = local_text
            .and_then(|t| crate::services::secret_store::embedded_secret_at(t, &path))
            .unwrap_or_default();
        out.push_str(&local);
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// Replace markers with the value at the same path in `local`, or "" if absent.
pub(crate) fn restore_value(remote: &mut Value, local: Option<&Value>) {
    match remote {
        Value::String(s) if s == MARKER => {
            *s = local
                .and_then(Value::as_str)
                .filter(|v| *v != MARKER)
                .unwrap_or("")
                .to_string();
        }
        Value::String(s) if s.contains(&format!("{MARKER}:")) => {
            *s = restore_embedded(s, local.and_then(Value::as_str));
        }
        Value::String(s) if s.ends_with(&format!("={MARKER}")) => {
            // `--api-key=<marker>` from command-line args: take this device's value
            // for the same flag at the same position, else leave the flag empty
            let flag = &s[..s.len() - MARKER.len()];
            *s = local
                .and_then(Value::as_str)
                .filter(|l| l.starts_with(flag) && !l.ends_with(MARKER))
                .unwrap_or(flag)
                .to_string();
        }
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                restore_value(v, local.and_then(|l| l.get(k)));
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                restore_value(v, local.and_then(|l| l.get(i)));
            }
        }
        _ => {}
    }
}

fn table_has(conn: &Connection, t: &Target) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![t.table],
        |r| r.get::<_, i64>(0),
    )
    .map(|c| c > 0)
}

fn select_sql(t: &Target, extra_where: Option<&str>) -> String {
    let keys = t.key_cols.join(", ");
    let mut conds: Vec<String> = Vec::new();
    if let Some(f) = t.filter {
        conds.push(f.to_string());
    }
    if let Some(e) = extra_where {
        conds.push(e.to_string());
    }
    let where_clause = if conds.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conds.join(" AND "))
    };
    format!(
        "SELECT {keys}, {} FROM {}{where_clause}",
        t.json_col, t.table
    )
}

fn update_sql(t: &Target) -> String {
    let conds: Vec<String> = t
        .key_cols
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{c} = ?{}", i + 2))
        .collect();
    format!(
        "UPDATE {} SET {} = ?1 WHERE {}",
        t.table,
        t.json_col,
        conds.join(" AND ")
    )
}

type Row = (Vec<String>, String);

fn rows(conn: &Connection, t: &Target, extra_where: Option<&str>) -> rusqlite::Result<Vec<Row>> {
    let mut stmt = conn.prepare(&select_sql(t, extra_where))?;
    let n = t.key_cols.len();
    let out = stmt
        .query_map([], |r| {
            let mut keys = Vec::with_capacity(n);
            for i in 0..n {
                keys.push(r.get::<_, String>(i)?);
            }
            Ok((keys, r.get::<_, String>(n)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(out)
}

fn write_back(conn: &Connection, t: &Target, keys: &[String], json: &str) -> rusqlite::Result<()> {
    let mut values: Vec<&dyn rusqlite::ToSql> = vec![&json];
    for k in keys {
        values.push(k);
    }
    conn.execute(&update_sql(t), values.as_slice())?;
    Ok(())
}

/// Strip secrets in place (call on a throwaway copy). Returns the number replaced.
pub(crate) fn strip_secrets(conn: &Connection) -> rusqlite::Result<usize> {
    let mut total = 0;
    for t in TARGETS {
        if !table_has(conn, t)? {
            continue;
        }
        for (keys, raw) in rows(conn, t, None)? {
            let Ok(mut value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let n = redact_value(&mut value);
            if n > 0 {
                write_back(conn, t, &keys, &value.to_string())?;
                total += n;
            }
        }
    }
    Ok(total)
}

/// Fill markers in `imported` from the matching rows of `local` (this device's
/// data before the import). Rows without a local counterpart get empty values.
pub(crate) fn restore_secrets(imported: &Connection, local: &Connection) -> rusqlite::Result<()> {
    let marker_filter = format!("instr({{col}}, '{MARKER}') > 0");
    for t in TARGETS {
        if !table_has(imported, t)? {
            continue;
        }
        let filter = marker_filter.replace("{col}", t.json_col);
        for (keys, raw) in rows(imported, t, Some(&filter))? {
            let Ok(mut value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let local_value = if table_has(local, t)? {
                let conds: Vec<String> = t
                    .key_cols
                    .iter()
                    .enumerate()
                    .map(|(i, c)| format!("{c} = ?{}", i + 1))
                    .collect();
                let sql = format!(
                    "SELECT {} FROM {} WHERE {}",
                    t.json_col,
                    t.table,
                    conds.join(" AND ")
                );
                let params: Vec<&dyn rusqlite::ToSql> =
                    keys.iter().map(|k| k as &dyn rusqlite::ToSql).collect();
                local
                    .query_row(&sql, params.as_slice(), |r| r.get::<_, String>(0))
                    .optional()?
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            } else {
                None
            };
            restore_value(&mut value, local_value.as_ref());
            write_back(imported, t, &keys, &value.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secret_key_detection() {
        for k in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENAI_API_KEY",
            "GEMINI_API_KEY",
            "apiKey",
            "api_key",
            "x-api-key",
            "Authorization",
            "AWS_SECRET_ACCESS_KEY",
            "password",
            "token",
            "GITHUB_TOKEN",
            "HF_TOKEN",
        ] {
            assert!(is_secret_key(k), "{k}");
        }
        for k in [
            "ANTHROPIC_BASE_URL",
            "model",
            "max_tokens",
            "input_tokens",
            "max_token",
            "providerKey",
            "name",
            "baseURL",
        ] {
            assert!(!is_secret_key(k), "{k}");
        }
    }

    #[test]
    fn redact_then_restore_round_trips_by_path() {
        let original = json!({
            "env": {"ANTHROPIC_AUTH_TOKEN": "sk-123", "ANTHROPIC_BASE_URL": "https://x"},
            "headers": [{"Authorization": "Bearer abc"}],
            "secretsEnabled": true,
            "apiKey": ""
        });
        let mut v = original.clone();
        assert_eq!(redact_value(&mut v), 2);
        assert!(!v.to_string().contains("sk-123"));
        assert_eq!(v["apiKey"], "", "empty values are left alone");
        assert_eq!(v["secretsEnabled"], true, "non-strings are left alone");
        restore_value(&mut v, Some(&original));
        assert_eq!(v, original);

        let mut orphan = json!({"apiKey": MARKER});
        restore_value(&mut orphan, None);
        assert_eq!(
            orphan["apiKey"], "",
            "no local copy: cleared, never the marker"
        );
    }

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE providers (id TEXT, app_type TEXT, settings_config TEXT);
             CREATE TABLE mcp_servers (id TEXT, server_config TEXT);
             CREATE TABLE settings (key TEXT, value TEXT);",
        )
        .unwrap();
        c
    }

    #[test]
    fn strip_and_restore_across_tables() {
        let local = db();
        local
            .execute_batch(&format!(
                "INSERT INTO providers VALUES ('p1','claude','{}');
                 INSERT INTO mcp_servers VALUES ('m1','{}');
                 INSERT INTO settings VALUES ('universal_providers','{}');
                 INSERT INTO settings VALUES ('other','{{\"password\":\"keep-as-is\"}}');",
                json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-local"}}),
                json!({"env": {"GITHUB_TOKEN": "ghp"}, "command": "npx"}),
                json!({"u1": {"apiKey": "uk"}}),
            ))
            .unwrap();

        // the "upload" copy: same rows as the local database
        let upload = db();
        for (table, cols) in [("providers", 3), ("mcp_servers", 2), ("settings", 2)] {
            let sql = format!("SELECT * FROM {table}");
            let mut stmt = local.prepare(&sql).unwrap();
            let rows: Vec<Vec<String>> = stmt
                .query_map([], |r| (0..cols).map(|i| r.get::<_, String>(i)).collect())
                .unwrap()
                .map(Result::unwrap)
                .collect();
            let marks = vec!["?"; cols].join(",");
            for row in rows {
                upload
                    .execute(
                        &format!("INSERT INTO {table} VALUES ({marks})"),
                        rusqlite::params_from_iter(row.iter()),
                    )
                    .unwrap();
            }
        }
        // a provider that only exists remotely
        upload
            .execute(
                "INSERT INTO providers VALUES ('p2','codex','{\"auth\":{\"OPENAI_API_KEY\":\"sk-remote\"}}')",
                [],
            )
            .unwrap();

        assert_eq!(strip_secrets(&upload).unwrap(), 4);
        let dump: String = upload
            .query_row(
                "SELECT group_concat(settings_config) FROM providers",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!dump.contains("sk-"));
        let other: String = upload
            .query_row("SELECT value FROM settings WHERE key='other'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(
            other.contains("keep-as-is"),
            "only targeted rows are touched"
        );

        restore_secrets(&upload, &local).unwrap();
        let p1: String = upload
            .query_row(
                "SELECT settings_config FROM providers WHERE id='p1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(p1.contains("sk-local"));
        let p2: String = upload
            .query_row(
                "SELECT settings_config FROM providers WHERE id='p2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!p2.contains(MARKER) && p2.contains("\"OPENAI_API_KEY\":\"\""));
        let mc: String = upload
            .query_row("SELECT server_config FROM mcp_servers", [], |r| r.get(0))
            .unwrap();
        assert!(mc.contains("ghp"));
        let uv: String = upload
            .query_row(
                "SELECT value FROM settings WHERE key='universal_providers'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(uv.contains("uk"));
    }

    #[test]
    fn secrets_inside_config_text_are_stripped_and_restored_by_key_path() {
        let toml_text = |key: &str| {
            format!(
                "model_provider = \"gw\"\n\n[model_providers.gw]\nbase_url = \"https://gw.example/v1\"\nexperimental_bearer_token = \"{key}\"\n"
            )
        };
        let remote = json!({ "auth": {}, "config": toml_text("sk-remote-embedded") });
        let mut v = remote.clone();
        assert_eq!(redact_value(&mut v), 1);
        let stripped = v["config"].as_str().unwrap();
        assert!(!stripped.contains("sk-remote-embedded"));
        assert!(
            stripped.contains("https://gw.example/v1"),
            "non-secret text kept"
        );
        assert!(stripped.contains(&format!(
            "{MARKER}:model_providers/gw/experimental_bearer_token"
        )));

        // this device has the same provider with its own key: keep the local key
        let local = json!({ "auth": {}, "config": toml_text("sk-local-embedded") });
        let mut restored = v.clone();
        restore_value(&mut restored, Some(&local));
        assert_eq!(restored["config"], local["config"]);

        // no local copy: the token is emptied, never left as a marker
        let mut orphan = v.clone();
        restore_value(&mut orphan, None);
        let text = orphan["config"].as_str().unwrap();
        assert!(!text.contains(MARKER));
        assert!(text.contains("experimental_bearer_token = \"\""));
    }

    #[test]
    fn single_line_and_plain_strings_are_not_treated_as_config_text() {
        let mut v = json!({ "notes": "api_key = sk-not-a-config", "name": "Acme" });
        assert_eq!(redact_value(&mut v), 0);
        assert_eq!(v["notes"], "api_key = sk-not-a-config");
    }

    #[test]
    fn secrets_in_mcp_args_are_stripped_and_restored_by_position() {
        let local = json!({ "command": "npx", "args": ["-y", "server", "--api-key", "sk-local", "--token=tok-local", "--verbose"] });
        let mut v = json!({ "command": "npx", "args": ["-y", "server", "--api-key", "sk-remote", "--token=tok-remote", "--verbose"] });
        assert_eq!(redact_value(&mut v), 2);
        assert!(!v.to_string().contains("remote"));
        assert_eq!(v["args"][0], "-y", "non-secret args untouched");
        assert_eq!(v["args"][5], "--verbose");

        let mut restored = v.clone();
        restore_value(&mut restored, Some(&local));
        assert_eq!(restored, local);

        let mut orphan = v.clone();
        restore_value(&mut orphan, None);
        assert_eq!(orphan["args"][3], "");
        assert_eq!(orphan["args"][4], "--token=");
    }
}
