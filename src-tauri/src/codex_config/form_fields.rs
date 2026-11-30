//! REF-17: format-preserving reads and edits of the Codex `config.toml`
//! fields the provider form edits (base_url, wire_api, model, the
//! experimental bearer token, Goal mode, integer metadata), built on
//! `toml_edit` so comments, ordering and quoting elsewhere survive.
//!
//! These back the `codex_toml_inspect` / `codex_toml_edit` commands and
//! replace the frontend's regex line editors. Invalid TOML is reported as
//! an error so the caller can keep the user's text unchanged.

use super::*;
use ::toml_edit::{Item, Table, Value as TomlValue};

/// The form-relevant fields of a Codex config.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexTomlFields {
    pub wire_api: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub experimental_bearer_token: Option<String>,
    pub goal_mode: bool,
    pub remote_compaction: bool,
    pub model_context_window: Option<i64>,
    pub model_auto_compact_token_limit: Option<i64>,
}

/// One edit; a batch is applied in order to the same document.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum CodexTomlEdit {
    /// Empty removes the field.
    #[serde(rename_all = "camelCase")]
    SetBaseUrl { value: String },
    #[serde(rename_all = "camelCase")]
    SetWireApi { value: String },
    #[serde(rename_all = "camelCase")]
    SetModel { value: String },
    /// Only updates a config that already uses the bearer token; empty removes it.
    #[serde(rename_all = "camelCase")]
    SetBearerToken { value: String },
    #[serde(rename_all = "camelCase")]
    SetGoalMode { enabled: bool },
    /// Remote compaction: names the active custom provider "OpenAI" when
    /// enabled; when disabled, restores `fallback_name` (else the provider
    /// id, else "custom"). Reserved built-in providers are left alone.
    #[serde(rename_all = "camelCase")]
    SetRemoteCompaction {
        enabled: bool,
        #[serde(default)]
        fallback_name: Option<String>,
    },
    /// `None` removes the field.
    #[serde(rename_all = "camelCase")]
    SetTopLevelInt { field: String, value: Option<i64> },
    #[serde(rename_all = "camelCase")]
    RemoveTopLevelField { field: String },
}

fn parse(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>()
        .map_err(|e| format!("TOML parse error: {e}"))
}

/// Active `model_provider` when it names a custom `[model_providers.<id>]`.
fn custom_provider_id(doc: &DocumentMut) -> Option<String> {
    active_codex_model_provider_id(doc).filter(|id| is_custom_codex_model_provider_id(id))
}

fn trimmed_str(item: Option<&Item>) -> Option<String> {
    item.and_then(Item::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn provider_table<'a>(doc: &'a DocumentMut, id: &str) -> Option<&'a Table> {
    doc.get("model_providers")?.as_table()?.get(id)?.as_table()
}

/// Dotted paths of every table that may hold a misplaced provider field:
/// anything except `[model_providers.*]` and `[mcp_servers.*]`.
fn recoverable_tables(doc: &DocumentMut) -> Vec<Vec<String>> {
    fn walk(table: &Table, path: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
        for (key, item) in table.iter() {
            if let Some(child) = item.as_table() {
                path.push(key.to_string());
                let excluded = matches!(path[0].as_str(), "model_providers" | "mcp_servers");
                if !excluded {
                    out.push(path.clone());
                    walk(child, path, out);
                }
                path.pop();
            }
        }
    }
    let mut out = Vec::new();
    walk(doc.as_table(), &mut Vec::new(), &mut out);
    out
}

fn table_at<'a>(doc: &'a DocumentMut, path: &[String]) -> Option<&'a Table> {
    let mut table = doc.as_table();
    for key in path {
        table = table.get(key)?.as_table()?;
    }
    Some(table)
}

fn table_at_mut<'a>(doc: &'a mut DocumentMut, path: &[String]) -> Option<&'a mut Table> {
    let mut table = doc.as_table_mut();
    for key in path {
        table = table.get_mut(key)?.as_table_mut()?;
    }
    Some(table)
}

/// Provider-scoped field (`base_url`, `wire_api`): the active custom
/// provider's table, then the top level, then a single misplaced copy.
fn provider_field(doc: &DocumentMut, field: &str) -> Option<String> {
    if let Some(id) = custom_provider_id(doc) {
        if let Some(v) = provider_table(doc, &id).and_then(|t| trimmed_str(t.get(field))) {
            return Some(v);
        }
    }
    if let Some(v) = trimmed_str(doc.get(field)) {
        return Some(v);
    }
    let misplaced: Vec<String> = recoverable_tables(doc)
        .iter()
        .filter_map(|path| table_at(doc, path).and_then(|t| trimmed_str(t.get(field))))
        .collect();
    match misplaced.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// A TOML basic (double-quoted) string, with every control character escaped.
pub(crate) fn basic_string(value: &str) -> TomlValue {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out.parse::<TomlValue>()
        .unwrap_or_else(|_| TomlValue::from(value))
}

/// Set `key` in `table`, keeping the old value's surrounding whitespace and
/// trailing comment when it already existed.
fn set_keep_decor(table: &mut Table, key: &str, mut value: TomlValue) {
    if let Some(existing) = table.get(key).and_then(Item::as_value) {
        *value.decor_mut() = existing.decor().clone();
    }
    table.insert(key, Item::Value(value));
}

/// Every table's document position and path (header tables only).
fn table_positions(doc: &DocumentMut) -> Vec<(usize, Vec<String>)> {
    fn walk(table: &Table, path: &mut Vec<String>, out: &mut Vec<(usize, Vec<String>)>) {
        for (key, item) in table.iter() {
            if let Some(child) = item.as_table() {
                path.push(key.to_string());
                if let Some(pos) = child.position().filter(|_| !child.is_implicit()) {
                    out.push((pos, path.clone()));
                }
                walk(child, path, out);
                path.pop();
            }
        }
    }
    let mut out = Vec::new();
    walk(doc.as_table(), &mut Vec::new(), &mut out);
    out
}

/// Remove `key`, moving comment lines above it onto the next key, else the
/// next table's header, else the end of the document, so user notes survive.
/// Returns whether comments were kept (the table should then stay).
fn remove_keep_comments(doc: &mut DocumentMut, path: &[String], key: &str) -> bool {
    let own_position = table_at(doc, path).and_then(Table::position);
    let next_table = own_position.and_then(|own| {
        table_positions(doc)
            .into_iter()
            .filter(|(pos, _)| *pos > own)
            .min_by_key(|(pos, _)| *pos)
            .map(|(_, p)| p)
    });
    let Some(table) = table_at_mut(doc, path) else {
        return false;
    };
    let prefix = table
        .key(key)
        .and_then(|k| k.leaf_decor().prefix())
        .and_then(|p| p.as_str())
        .map(str::to_string)
        .unwrap_or_default();
    let keys: Vec<String> = table.iter().map(|(k, _)| k.to_string()).collect();
    let next = keys
        .iter()
        .position(|k| k == key)
        .and_then(|i| keys.get(i + 1))
        .cloned();
    table.remove(key);
    let comments: String = prefix
        .lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .map(|l| format!("{l}\n"))
        .collect();
    if comments.is_empty() {
        return false;
    }
    if let Some(next) = next {
        if let Some(mut k) = table.key_mut(&next) {
            let old = k
                .leaf_decor()
                .prefix()
                .and_then(|p| p.as_str())
                .unwrap_or("")
                .to_string();
            k.leaf_decor_mut().set_prefix(format!("{comments}{old}"));
        }
        return true;
    }
    // No key left in this table to carry the comment.
    if let Some(next) = next_table.and_then(|p| table_at_mut(doc, &p)) {
        let old = next
            .decor()
            .prefix()
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_string();
        next.decor_mut().set_prefix(format!("{comments}{old}"));
    } else {
        let old = doc.trailing().as_str().unwrap_or("").to_string();
        doc.set_trailing(format!("{comments}{old}"));
    }
    true
}

fn set_provider_field(doc: &mut DocumentMut, field: &str, value: &str) {
    let value = value.trim();
    let custom = custom_provider_id(doc);
    // Drop misplaced copies so exactly one assignment remains.
    for path in recoverable_tables(doc) {
        if table_at(doc, &path).is_some_and(|t| t.contains_key(field)) {
            remove_keep_comments(doc, &path, field);
        }
    }
    let Some(id) = custom else {
        if value.is_empty() {
            remove_keep_comments(doc, &[], field);
        } else {
            set_keep_decor(doc.as_table_mut(), field, basic_string(value));
        }
        return;
    };
    if doc.as_table().contains_key(field) {
        remove_keep_comments(doc, &[], field);
    }
    if value.is_empty() {
        remove_keep_comments(doc, &["model_providers".to_string(), id], field);
        return;
    }
    let providers = doc
        .as_table_mut()
        .entry("model_providers")
        .or_insert_with(|| {
            let mut t = Table::new();
            t.set_implicit(true);
            Item::Table(t)
        });
    let Some(providers) = providers.as_table_mut() else {
        return;
    };
    let table = providers
        .entry(&id)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut();
    if let Some(table) = table {
        set_keep_decor(table, field, basic_string(value));
    }
}

fn set_top_level(doc: &mut DocumentMut, field: &str, value: Option<TomlValue>) {
    match value {
        Some(v) => set_keep_decor(doc.as_table_mut(), field, v),
        None => {
            remove_keep_comments(doc, &[], field);
        }
    }
}

fn set_goal_mode(doc: &mut DocumentMut, enabled: bool) {
    let features_path = ["features".to_string()];
    if enabled {
        if !doc.as_table().contains_key("features") {
            // A new [features] table goes before every other table (matching
            // where the form always put it): shift the others down by one.
            let positions = table_positions(doc);
            let first = positions.iter().map(|(pos, _)| *pos).min();
            for (pos, path) in positions {
                if let Some(t) = table_at_mut(doc, &path) {
                    t.set_position(pos + 1);
                }
            }
            let mut t = Table::new();
            if let Some(first) = first {
                t.set_position(first);
            }
            doc.as_table_mut().insert("features", Item::Table(t));
        }
        let features = doc
            .as_table_mut()
            .entry("features")
            .or_insert_with(|| Item::Table(Table::new()));
        if let Some(features) = features.as_table_mut() {
            set_keep_decor(features, "goals", TomlValue::from(true));
        }
        return;
    }
    if table_at(doc, &features_path).is_none_or(|t| !t.contains_key("goals")) {
        return;
    }
    let kept_comments = remove_keep_comments(doc, &features_path, "goals");
    let drop_table = !kept_comments && table_at(doc, &features_path).is_some_and(Table::is_empty);
    if drop_table {
        doc.as_table_mut().remove("features");
    }
}

fn set_bearer_token(doc: &mut DocumentMut, value: &str) {
    let value = value.trim();
    let custom = custom_provider_id(doc);
    let provider_path = custom
        .clone()
        .map(|id| vec!["model_providers".to_string(), id]);
    let in_provider = provider_path
        .as_ref()
        .and_then(|p| table_at(doc, p))
        .is_some_and(|t| t.contains_key("experimental_bearer_token"));
    let path: Vec<String> = if in_provider {
        provider_path.unwrap_or_default()
    } else if doc.as_table().contains_key("experimental_bearer_token") {
        Vec::new()
    } else {
        // P3: never add a token to a config that does not use one.
        return;
    };
    if value.is_empty() {
        remove_keep_comments(doc, &path, "experimental_bearer_token");
    } else if let Some(table) = table_at_mut(doc, &path) {
        set_keep_decor(table, "experimental_bearer_token", basic_string(value));
    }
}

fn set_remote_compaction(doc: &mut DocumentMut, enabled: bool, fallback_name: Option<&str>) {
    let Some(id) = custom_provider_id(doc) else {
        return;
    };
    let name = if enabled {
        "OpenAI".to_string()
    } else {
        fallback_name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| id.clone())
    };
    let exists = provider_table(doc, &id).is_some();
    if !exists && !enabled {
        return;
    }
    let providers = doc
        .as_table_mut()
        .entry("model_providers")
        .or_insert_with(|| {
            let mut t = Table::new();
            t.set_implicit(true);
            Item::Table(t)
        });
    let Some(providers) = providers.as_table_mut() else {
        return;
    };
    if let Some(table) = providers
        .entry(&id)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
    {
        set_keep_decor(table, "name", basic_string(&name));
    }
}

/// Read the form fields. Errors on invalid TOML.
pub fn inspect_codex_toml(text: &str) -> Result<CodexTomlFields, String> {
    let doc = parse(text)?;
    let int = |field: &str| doc.get(field).and_then(Item::as_integer);
    let remote_compaction = custom_provider_id(&doc)
        .and_then(|id| provider_table(&doc, &id).and_then(|t| trimmed_str(t.get("name"))))
        .is_some_and(|name| name == "OpenAI");
    Ok(CodexTomlFields {
        wire_api: provider_field(&doc, "wire_api"),
        base_url: provider_field(&doc, "base_url"),
        model: trimmed_str(doc.get("model")),
        experimental_bearer_token: extract_codex_experimental_bearer_token(text),
        goal_mode: doc
            .get("features")
            .and_then(|f| f.get("goals"))
            .and_then(Item::as_bool)
            .unwrap_or(false),
        remote_compaction,
        model_context_window: int("model_context_window"),
        model_auto_compact_token_limit: int("model_auto_compact_token_limit"),
    })
}

/// Apply `edits` in order and return the new text. Errors on invalid TOML
/// or an unsupported top-level field.
pub fn apply_codex_toml_edits(text: &str, edits: &[CodexTomlEdit]) -> Result<String, String> {
    const INT_FIELDS: &[&str] = &["model_context_window", "model_auto_compact_token_limit"];
    let mut doc = parse(text)?;
    for edit in edits {
        match edit {
            CodexTomlEdit::SetBaseUrl { value } => set_provider_field(&mut doc, "base_url", value),
            CodexTomlEdit::SetWireApi { value } => set_provider_field(&mut doc, "wire_api", value),
            CodexTomlEdit::SetModel { value } => {
                let v = value.trim();
                set_top_level(&mut doc, "model", (!v.is_empty()).then(|| basic_string(v)));
            }
            CodexTomlEdit::SetBearerToken { value } => set_bearer_token(&mut doc, value),
            CodexTomlEdit::SetGoalMode { enabled } => set_goal_mode(&mut doc, *enabled),
            CodexTomlEdit::SetRemoteCompaction {
                enabled,
                fallback_name,
            } => set_remote_compaction(&mut doc, *enabled, fallback_name.as_deref()),
            CodexTomlEdit::SetTopLevelInt { field, value } => {
                if !INT_FIELDS.contains(&field.as_str()) {
                    return Err(format!("unsupported field: {field}"));
                }
                set_top_level(&mut doc, field, value.map(TomlValue::from));
            }
            CodexTomlEdit::RemoveTopLevelField { field } => {
                if !INT_FIELDS.contains(&field.as_str()) && field != "model" {
                    return Err(format!("unsupported field: {field}"));
                }
                set_top_level(&mut doc, field, None);
            }
        }
    }
    Ok(doc.to_string())
}

#[cfg(test)]
#[path = "form_fields_tests.rs"]
mod tests;
