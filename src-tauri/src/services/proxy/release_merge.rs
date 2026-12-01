//! FIX-19: releasing proxy takeover without losing edits made during takeover.
//!
//! When takeover starts, the live config is backed up (`B`) and rewritten to
//! point at the local proxy. Every time CC Switch writes the taken-over live
//! config it records what it wrote (`T`, a snapshot file next to the
//! database). While the proxy owns the file, Claude Code or the user may still
//! change it (permissions, hooks, plugins, model, ...): the current file is
//! `L`.
//!
//! On release the result is a three-way merge: a value the user did not touch
//! (`L == T`) is restored from `B` (removed if `B` lacks it); anything that
//! differs from `T` was changed during takeover and is kept as it is in `L`.
//! Objects (and TOML tables) are merged key by key; other values, arrays
//! included, are atomic. Codex / Grok `config` TOML text is merged on the
//! TOML document of `L`, so comments and layout survive.

use crate::services::proxy::error::ProxyServiceError;
use serde_json::{Map, Value};
use std::path::PathBuf;

use crate::app_config::AppType;

/// Where the "what takeover wrote" snapshot of `app` lives.
pub(super) fn snapshot_path(app: &AppType) -> PathBuf {
    crate::config::get_app_config_dir()
        .join("takeover")
        .join(format!("{}.json", app.as_str()))
}

/// Record the live config takeover just wrote. Owner-only: it holds the proxy token.
pub(super) fn save_snapshot(app: &AppType, written: &Value) -> Result<(), ProxyServiceError> {
    let text = serde_json::to_vec(written)
        .map_err(|source| crate::error::AppError::JsonSerialize { source })?;
    Ok(crate::config::atomic_write_private(
        &snapshot_path(app),
        &text,
    )?)
}

pub(super) fn load_snapshot(app: &AppType) -> Option<Value> {
    let bytes = std::fs::read(snapshot_path(app)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub(super) fn clear_snapshot(app: &AppType) {
    let path = snapshot_path(app);
    if let Err(e) = std::fs::remove_file(&path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            log::warn!("could not remove {}: {e}", path.display());
        }
    }
}

/// Three-way merge of the takeover backup `backup`, the snapshot of what
/// takeover wrote `taken` and the current live config `live`.
pub(crate) fn merge_release(backup: &Value, taken: &Value, live: &Value) -> Value {
    if live == taken {
        return backup.clone();
    }
    match (backup, taken, live) {
        (_, Value::Object(t), Value::Object(l)) => {
            let empty = Map::new();
            let b = backup.as_object().unwrap_or(&empty);
            Value::Object(merge_objects(b, t, l))
        }
        _ => live.clone(),
    }
}

fn merge_objects(
    b: &Map<String, Value>,
    t: &Map<String, Value>,
    l: &Map<String, Value>,
) -> Map<String, Value> {
    // Start from the live object so the user's key order is kept; keys only in
    // the backup are appended.
    let mut out = Map::new();
    for (k, lv) in l {
        match (b.get(k), t.get(k)) {
            (bv, Some(tv)) if tv == lv => {
                if let Some(bv) = bv {
                    out.insert(k.clone(), bv.clone());
                }
            }
            (bv, Some(tv)) => {
                out.insert(k.clone(), merge_changed(k, bv, tv, lv));
            }
            // Added during takeover.
            (_, None) => {
                out.insert(k.clone(), lv.clone());
            }
        }
    }
    for (k, bv) in b {
        if l.contains_key(k) {
            continue;
        }
        // Absent from live: restore it unless it was deleted during takeover
        // (present in what takeover wrote, gone now).
        if !t.contains_key(k) {
            out.insert(k.clone(), bv.clone());
        }
    }
    out
}

/// `live` differs from what takeover wrote: keep the user's change, but merge
/// inside objects / TOML documents so untouched takeover keys still revert.
fn merge_changed(key: &str, b: Option<&Value>, t: &Value, l: &Value) -> Value {
    match (t, l) {
        (Value::Object(_), Value::Object(_)) => {
            merge_release(b.unwrap_or(&Value::Object(Map::new())), t, l)
        }
        (Value::String(ts), Value::String(ls)) if key == "config" => {
            let bs = b.and_then(Value::as_str).unwrap_or("");
            match merge_toml_text(bs, ts, ls) {
                Some(merged) => Value::String(merged),
                None => l.clone(),
            }
        }
        _ => l.clone(),
    }
}

/// Three-way merge of TOML documents, editing `live` in place so comments and
/// formatting survive. `None` when one of them is not TOML.
pub(crate) fn merge_toml_text(backup: &str, taken: &str, live: &str) -> Option<String> {
    let b = backup.parse::<toml_edit::DocumentMut>().ok()?;
    let t = taken.parse::<toml_edit::DocumentMut>().ok()?;
    let mut l = live.parse::<toml_edit::DocumentMut>().ok()?;
    merge_toml_tables(b.as_table(), t.as_table(), l.as_table_mut());
    Some(l.to_string())
}

/// The value of a TOML item without any formatting (comments, spacing, quote
/// style, inline vs. standard tables), for comparing what changed.
fn normalized(item: &toml_edit::Item) -> Value {
    fn value(v: &toml_edit::Value) -> Value {
        match v {
            toml_edit::Value::String(s) => Value::String(s.value().clone()),
            toml_edit::Value::Integer(i) => Value::from(*i.value()),
            toml_edit::Value::Float(f) => Value::from(*f.value()),
            toml_edit::Value::Boolean(b) => Value::Bool(*b.value()),
            toml_edit::Value::Datetime(d) => Value::String(d.value().to_string()),
            toml_edit::Value::Array(a) => Value::Array(a.iter().map(value).collect()),
            toml_edit::Value::InlineTable(t) => {
                Value::Object(t.iter().map(|(k, v)| (k.to_string(), value(v))).collect())
            }
        }
    }
    match item {
        toml_edit::Item::None => Value::Null,
        toml_edit::Item::Value(v) => value(v),
        toml_edit::Item::Table(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), normalized(v)))
                .collect(),
        ),
        toml_edit::Item::ArrayOfTables(a) => Value::Array(
            a.iter()
                .map(|t| {
                    Value::Object(
                        t.iter()
                            .map(|(k, v)| (k.to_string(), normalized(v)))
                            .collect(),
                    )
                })
                .collect(),
        ),
    }
}

fn merge_toml_tables(b: &toml_edit::Table, t: &toml_edit::Table, l: &mut toml_edit::Table) {
    let live_keys: Vec<String> = l.iter().map(|(k, _)| k.to_string()).collect();
    for k in &live_keys {
        let Some(tv) = t.get(k) else {
            continue; // added during takeover
        };
        let lv = &l[k.as_str()];
        if normalized(tv) == normalized(lv) {
            match b.get(k) {
                Some(bv) => replace_keeping_decor(l, k, bv),
                None => {
                    l.remove(k);
                }
            }
        } else if let (Some(tt), Some(bt)) = (tv.as_table(), b.get(k).and_then(|v| v.as_table())) {
            if let Some(lt) = l.get_mut(k).and_then(|v| v.as_table_mut()) {
                merge_toml_tables(bt, tt, lt);
            }
        } else if let Some(tt) = tv.as_table() {
            if let Some(lt) = l.get_mut(k).and_then(|v| v.as_table_mut()) {
                merge_toml_tables(&toml_edit::Table::new(), tt, lt);
            }
        }
    }
    for (k, bv) in b.iter() {
        if !l.contains_key(k) && !t.contains_key(k) {
            l.insert(k, bv.clone());
        }
    }
}

/// Put the backup's value at `key`, keeping the live line's comments/spacing.
fn replace_keeping_decor(l: &mut toml_edit::Table, key: &str, backup: &toml_edit::Item) {
    match (l.get_mut(key), backup) {
        (Some(toml_edit::Item::Value(lv)), toml_edit::Item::Value(bv)) => {
            let decor = lv.decor().clone();
            let mut bv = bv.clone();
            *bv.decor_mut() = decor;
            *lv = bv;
        }
        _ => {
            l.insert(key, backup.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn untouched_live_restores_backup_exactly() {
        let b = json!({"env": {"ANTHROPIC_BASE_URL": "https://real"}, "model": "opus"});
        let t = json!({"env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:15721"}});
        assert_eq!(merge_release(&b, &t, &t), b);
    }

    #[test]
    fn json_merge_keeps_edits_and_reverts_takeover_keys() {
        let b = json!({
            "env": {"ANTHROPIC_BASE_URL": "https://real", "ANTHROPIC_AUTH_TOKEN": "sk-real",
                    "ANTHROPIC_MODEL": "glm"},
            "permissions": {"allow": ["Read"]},
            "keepMe": 1
        });
        let t = json!({
            "env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:15721",
                    "ANTHROPIC_AUTH_TOKEN": "PROXY_MANAGED-x", "ANTHROPIC_MODEL": "claude-sonnet-4-6"},
            "permissions": {"allow": ["Read"]},
            "keepMe": 1,
            "gone": true
        });
        let l = json!({
            "env": {"ANTHROPIC_BASE_URL": "http://127.0.0.1:15721",
                    "ANTHROPIC_AUTH_TOKEN": "PROXY_MANAGED-x", "ANTHROPIC_MODEL": "claude-sonnet-4-6",
                    "NEW_VAR": "1"},
            "permissions": {"allow": ["Read", "Bash(ls)"]},
            "keepMe": 1,
            "hooks": {"Stop": []}
        });
        let r = merge_release(&b, &t, &l);
        assert_eq!(r["env"]["ANTHROPIC_BASE_URL"], "https://real");
        assert_eq!(r["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-real");
        assert_eq!(r["env"]["ANTHROPIC_MODEL"], "glm");
        assert_eq!(r["env"]["NEW_VAR"], "1", "added during takeover");
        assert_eq!(r["permissions"]["allow"], json!(["Read", "Bash(ls)"]));
        assert_eq!(r["hooks"], json!({"Stop": []}));
        assert!(
            r.get("gone").is_none(),
            "deleted during takeover stays deleted"
        );
        assert_eq!(r["keepMe"], 1);
    }

    #[test]
    fn user_change_to_a_takeover_key_wins() {
        let b = json!({"env": {"ANTHROPIC_MODEL": "glm"}});
        let t = json!({"env": {"ANTHROPIC_MODEL": "claude-sonnet-4-6"}});
        let l = json!({"env": {"ANTHROPIC_MODEL": "my-choice"}});
        assert_eq!(
            merge_release(&b, &t, &l)["env"]["ANTHROPIC_MODEL"],
            "my-choice"
        );
    }

    #[test]
    fn toml_merge_keeps_comments_and_edits() {
        let b = "model_provider = \"relay\"\nmodel = \"gpt-5\"\n\n[model_providers.relay]\nbase_url = \"https://relay.example/v1\"\n";
        let t = "model_provider = \"ccswitch\"\nmodel = \"gpt-5\"\n\n[model_providers.ccswitch]\nbase_url = \"http://127.0.0.1:15721/v1\"\n";
        let l = "# my comment\nmodel_provider = \"ccswitch\"\nmodel = \"gpt-5\" # pinned\napproval_policy = \"never\"\n\n[model_providers.ccswitch]\nbase_url = \"http://127.0.0.1:15721/v1\"\n";
        let r = merge_toml_text(b, t, l).expect("toml");
        assert!(r.contains("# my comment"), "{r}");
        assert!(r.contains("# pinned"), "{r}");
        assert!(r.contains("approval_policy = \"never\""), "{r}");
        assert!(r.contains("model_provider = \"relay\""), "{r}");
        assert!(r.contains("https://relay.example/v1"), "{r}");
        assert!(!r.contains("ccswitch"), "{r}");
    }
}
