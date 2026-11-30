//! Which keys the common-config snippet injected into a provider's live
//! settings (CCS-519).
//!
//! Switching away used to strip the common config from the backfilled live
//! settings *by value*: a provider that set the same value as the snippet
//! itself lost it. Now every live write that merges the snippet records,
//! per app and provider, the key paths the merge added (the provider did not
//! have them, or had a different value) and the provider's own values it
//! replaced. The backfill strips exactly those paths and puts the replaced
//! values back. Without a record (written by an older version) the old
//! value-based strip is used.
//!
//! Records live in `<app config dir>/common-config-injections.json`; they are
//! device-local bookkeeping of what was written to this device's live files.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use toml_edit::{DocumentMut, Item, Table, TableLike};

use crate::app_config::AppType;
use crate::error::AppError;

use super::adapters::CommonConfigFormat;
use super::live::{json_deep_merge, merge_toml_table_like, toml_value_is_subset};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommonConfigInjection {
    /// Key paths the snippet added or overrode. For Claude / Gemini the
    /// paths address the settings JSON; for Codex the `config.toml` document.
    pub paths: Vec<Vec<String>>,
    /// The provider's own values the snippet replaced (Claude / Gemini).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_json: Option<Value>,
    /// The provider's own values the snippet replaced, as a TOML document (Codex).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_toml: Option<String>,
}

/// Apps whose live writes merge a common-config snippet.
pub(crate) fn tracks_injections(app_type: &AppType) -> bool {
    format_of(app_type).is_some()
}

fn format_of(app_type: &AppType) -> Option<CommonConfigFormat> {
    super::adapters::adapter_for(app_type).common_config_format()
}

// ---------------------------------------------------------------------------
// Computing a record (mirrors apply_common_config_to_settings)
// ---------------------------------------------------------------------------

fn set_json_path(root: &mut Value, path: &[String], value: Value) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut node = root;
    for key in parents {
        if !node.is_object() {
            *node = Value::Object(Map::new());
        }
        node = node
            .as_object_mut()
            .expect("object ensured above")
            .entry(key.clone())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    if !node.is_object() {
        *node = Value::Object(Map::new());
    }
    node.as_object_mut()
        .expect("object ensured above")
        .insert(last.clone(), value);
}

/// Walks the same way `json_deep_merge` merges `source` into `target`.
fn walk_json(
    target: Option<&Value>,
    source: &Value,
    path: &mut Vec<String>,
    paths: &mut Vec<Vec<String>>,
    replaced: &mut Value,
) {
    match (target, source) {
        (Some(Value::Object(target_map)), Value::Object(source_map)) => {
            for (key, source_value) in source_map {
                path.push(key.clone());
                walk_json(target_map.get(key), source_value, path, paths, replaced);
                path.pop();
            }
        }
        (None, _) => paths.push(path.clone()),
        (Some(target_value), source_value) if target_value == source_value => {}
        (Some(target_value), _) => {
            paths.push(path.clone());
            set_json_path(replaced, path, target_value.clone());
        }
    }
}

fn json_injection(
    provider_settings: &Value,
    snippet: &Value,
    prefix: &[&str],
) -> CommonConfigInjection {
    let mut target = Some(provider_settings);
    for key in prefix {
        target = target.and_then(|t| t.get(*key));
    }
    let mut path: Vec<String> = prefix.iter().map(|k| k.to_string()).collect();
    let mut paths = Vec::new();
    let mut replaced = Value::Object(Map::new());
    if target.is_none() && !prefix.is_empty() {
        // The whole container (e.g. Gemini `env`) is created by the merge.
        paths.push(path);
    } else {
        walk_json(target, snippet, &mut path, &mut paths, &mut replaced);
    }
    let has_replaced = replaced.as_object().is_some_and(|m| !m.is_empty());
    CommonConfigInjection {
        paths,
        replaced_json: has_replaced.then_some(replaced),
        replaced_toml: None,
    }
}

fn toml_items_equal(a: &Item, b: &Item) -> bool {
    match (a.as_value(), b.as_value()) {
        (Some(a), Some(b)) => toml_value_is_subset(a, b) && toml_value_is_subset(b, a),
        _ => false,
    }
}

fn insert_toml_path(doc: &mut DocumentMut, path: &[String], item: Item) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut table: &mut dyn TableLike = doc.as_table_mut();
    for key in parents {
        if !table.contains_key(key) {
            let mut child = Table::new();
            child.set_implicit(true);
            table.insert(key, Item::Table(child));
        }
        let Some(next) = table.get_mut(key).and_then(Item::as_table_like_mut) else {
            return;
        };
        table = next;
    }
    table.insert(last, item);
}

/// Walks the same way `merge_toml_item` merges `source` into `target`.
fn walk_toml(
    target: Option<&Item>,
    source: &Item,
    path: &mut Vec<String>,
    paths: &mut Vec<Vec<String>>,
    replaced: &mut DocumentMut,
    replaced_any: &mut bool,
) {
    if let (Some(source_table), Some(target_table)) =
        (source.as_table_like(), target.and_then(Item::as_table_like))
    {
        for (key, source_item) in source_table.iter() {
            path.push(key.to_string());
            walk_toml(
                target_table.get(key),
                source_item,
                path,
                paths,
                replaced,
                replaced_any,
            );
            path.pop();
        }
        return;
    }
    match target {
        None => paths.push(path.clone()),
        Some(target_item) if toml_items_equal(target_item, source) => {}
        Some(target_item) => {
            paths.push(path.clone());
            insert_toml_path(replaced, path, target_item.clone());
            *replaced_any = true;
        }
    }
}

fn codex_injection(provider_settings: &Value, snippet: &str) -> Option<CommonConfigInjection> {
    let config = provider_settings
        .get("config")
        .and_then(Value::as_str)
        .unwrap_or("");
    let target_doc = if config.trim().is_empty() {
        DocumentMut::new()
    } else {
        config.parse::<DocumentMut>().ok()?
    };
    let source_doc = snippet.trim().parse::<DocumentMut>().ok()?;
    let mut paths = Vec::new();
    let mut replaced = DocumentMut::new();
    let mut replaced_any = false;
    for (key, source_item) in source_doc.as_table().iter() {
        let mut path = vec![key.to_string()];
        walk_toml(
            target_doc.as_table().get(key),
            source_item,
            &mut path,
            &mut paths,
            &mut replaced,
            &mut replaced_any,
        );
    }
    Some(CommonConfigInjection {
        paths,
        replaced_json: None,
        replaced_toml: replaced_any.then(|| replaced.to_string()),
    })
}

/// What merging `snippet` into `provider_settings` injects. `None` when the
/// snippet does not parse (the merge itself fails then as well).
pub(crate) fn compute_injection(
    app_type: &AppType,
    provider_settings: &Value,
    snippet: &str,
) -> Option<CommonConfigInjection> {
    match format_of(app_type)? {
        CommonConfigFormat::JsonRoot => {
            let source = serde_json::from_str::<Value>(snippet.trim()).ok()?;
            Some(json_injection(provider_settings, &source, &[]))
        }
        CommonConfigFormat::JsonEnv => {
            let source = serde_json::from_str::<Value>(snippet.trim()).ok()?;
            Some(json_injection(provider_settings, &source, &["env"]))
        }
        CommonConfigFormat::CodexToml => codex_injection(provider_settings, snippet),
    }
}

// ---------------------------------------------------------------------------
// Stripping by record
// ---------------------------------------------------------------------------

fn remove_json_path(root: &mut Value, path: &[String]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut node = root;
    for key in parents {
        match node.get_mut(key) {
            Some(next) => node = next,
            None => return,
        }
    }
    if let Some(map) = node.as_object_mut() {
        map.remove(last);
    }
}

fn remove_toml_path(doc: &mut DocumentMut, path: &[String]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut table: &mut dyn TableLike = doc.as_table_mut();
    for key in parents {
        let Some(next) = table.get_mut(key).and_then(Item::as_table_like_mut) else {
            return;
        };
        table = next;
    }
    table.remove(last);
}

/// Removes exactly what `record` says the snippet injected and restores the
/// provider values it replaced.
pub(crate) fn strip_recorded_injection(
    app_type: &AppType,
    settings: &mut Value,
    record: &CommonConfigInjection,
) -> Result<(), AppError> {
    match format_of(app_type) {
        Some(CommonConfigFormat::JsonRoot | CommonConfigFormat::JsonEnv) => {
            for path in &record.paths {
                remove_json_path(settings, path);
            }
            if let Some(replaced) = &record.replaced_json {
                json_deep_merge(settings, replaced);
            }
        }
        Some(CommonConfigFormat::CodexToml) => {
            let config = settings
                .get("config")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut doc = config.parse::<DocumentMut>().map_err(|e| {
                AppError::Message(format!(
                    "Invalid Codex config.toml while removing common config: {e}"
                ))
            })?;
            for path in &record.paths {
                remove_toml_path(&mut doc, path);
            }
            if let Some(replaced) = &record.replaced_toml {
                let replaced_doc = replaced.parse::<DocumentMut>().map_err(|e| {
                    AppError::Message(format!("Invalid recorded Codex common config: {e}"))
                })?;
                merge_toml_table_like(doc.as_table_mut(), replaced_doc.as_table());
            }
            if let Some(obj) = settings.as_object_mut() {
                obj.insert("config".to_string(), Value::String(doc.to_string()));
            }
        }
        None => {}
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Persistence
// ---------------------------------------------------------------------------

type InjectionStore = BTreeMap<String, BTreeMap<String, CommonConfigInjection>>;

static STORE_LOCK: Mutex<()> = Mutex::new(());

fn store_path() -> PathBuf {
    crate::config::get_app_config_dir().join("common-config-injections.json")
}

fn read_store() -> InjectionStore {
    let path = store_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
            log::warn!(
                "Ignoring unreadable common-config injection records {}: {err}",
                path.display()
            );
            InjectionStore::new()
        }),
        Err(_) => InjectionStore::new(),
    }
}

fn write_store(store: &InjectionStore) -> Result<(), AppError> {
    let bytes =
        serde_json::to_vec_pretty(store).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write(&store_path(), &bytes)
}

/// Records (or, with `None`, forgets) what the last live write for
/// `provider_id` injected.
pub(crate) fn save_record(
    app_type: &AppType,
    provider_id: &str,
    record: Option<CommonConfigInjection>,
) -> Result<(), AppError> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut store = read_store();
    let app_records = store.entry(app_type.as_str().to_string()).or_default();
    let changed = match record {
        Some(record) => app_records.insert(provider_id.to_string(), record.clone()) != Some(record),
        None => app_records.remove(provider_id).is_some(),
    };
    if app_records.is_empty() {
        store.remove(app_type.as_str());
    }
    if changed {
        write_store(&store)?;
    }
    Ok(())
}

pub(crate) fn load_record(app_type: &AppType, provider_id: &str) -> Option<CommonConfigInjection> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    read_store()
        .get(app_type.as_str())
        .and_then(|records| records.get(provider_id))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_record_skips_values_the_provider_already_had() {
        let provider = json!({
            "includeCoAuthoredBy": false,
            "permissions": {"allow": ["Bash(ls)"]},
            "env": {"ANTHROPIC_AUTH_TOKEN": "sk"}
        });
        let snippet = r#"{
            "includeCoAuthoredBy": false,
            "permissions": {"allow": ["Bash(git status)"], "deny": ["Read(.env)"]},
            "env": {"DISABLE_TELEMETRY": "1"},
            "theme": "dark"
        }"#;
        let record = compute_injection(&AppType::Claude, &provider, snippet).unwrap();
        assert_eq!(
            record.paths,
            vec![
                vec!["permissions".to_string(), "allow".to_string()],
                vec!["permissions".to_string(), "deny".to_string()],
                vec!["env".to_string(), "DISABLE_TELEMETRY".to_string()],
                vec!["theme".to_string()],
            ]
        );
        assert_eq!(
            record.replaced_json,
            Some(json!({"permissions": {"allow": ["Bash(ls)"]}}))
        );

        // Live = provider merged with the snippet.
        let mut live = provider.clone();
        json_deep_merge(&mut live, &serde_json::from_str(snippet).unwrap());
        strip_recorded_injection(&AppType::Claude, &mut live, &record).unwrap();
        assert_eq!(
            live, provider,
            "strip restores exactly the provider settings"
        );
    }

    #[test]
    fn gemini_record_covers_created_env_container() {
        let record =
            compute_injection(&AppType::Gemini, &json!({"config": {}}), r#"{"A": "1"}"#).unwrap();
        assert_eq!(record.paths, vec![vec!["env".to_string()]]);
    }

    #[test]
    fn codex_record_round_trips_through_strip() {
        let provider = json!({
            "config": "model = \"m\"\napproval_policy = \"never\"\n\n[tui]\nnotifications = true\n"
        });
        let snippet = "approval_policy = \"never\"\nsandbox_mode = \"workspace-write\"\n\n[tui]\nnotifications = false\ntheme = \"dark\"\n";
        let record = compute_injection(&AppType::Codex, &provider, snippet).unwrap();
        assert_eq!(
            record.paths,
            vec![
                vec!["sandbox_mode".to_string()],
                vec!["tui".to_string(), "notifications".to_string()],
                vec!["tui".to_string(), "theme".to_string()],
            ]
        );
        assert!(record
            .replaced_toml
            .as_deref()
            .unwrap()
            .contains("notifications = true"));

        let mut doc = provider["config"]
            .as_str()
            .unwrap()
            .parse::<DocumentMut>()
            .unwrap();
        merge_toml_table_like(
            doc.as_table_mut(),
            snippet.parse::<DocumentMut>().unwrap().as_table(),
        );
        let mut live = json!({"config": doc.to_string()});
        strip_recorded_injection(&AppType::Codex, &mut live, &record).unwrap();
        let stripped = live["config"].as_str().unwrap();
        assert!(
            stripped.contains("approval_policy = \"never\""),
            "{stripped}"
        );
        assert!(stripped.contains("notifications = true"), "{stripped}");
        assert!(!stripped.contains("sandbox_mode"), "{stripped}");
        assert!(!stripped.contains("theme"), "{stripped}");
    }
}
