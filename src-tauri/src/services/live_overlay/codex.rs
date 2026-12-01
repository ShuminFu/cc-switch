//! Managed parts of Codex `config.toml`: preset keys (`approval_policy`,
//! `sandbox_mode`) carry a `# cc-switch:preset` comment (with the value they
//! replaced), and exposed providers become `[profiles.<name>]` +
//! `[model_providers.<name>]` tables named in the overlay state.

use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Table, Value};

use super::OverlayState;

pub const CODEX_PRESET_MARKER: &str = "cc-switch:preset";
pub const PRESET_KEYS: [&str; 2] = ["approval_policy", "sandbox_mode"];
const PROFILE_HEADER: &str = "# Managed by CC Switch: edit the provider in CC Switch instead.\n";

/// The replaced value, kept in the marker comment for an exact restore.
#[derive(Serialize, Deserialize)]
struct Was {
    p: String,
    s: String,
    v: String,
}

fn parse(text: &str) -> Option<DocumentMut> {
    match text.parse::<DocumentMut>() {
        Ok(doc) => Some(doc),
        Err(e) => {
            log::warn!("Codex config.toml is not valid TOML, overlay skipped: {e}");
            None
        }
    }
}

fn decor_str(raw: Option<&toml_edit::RawString>) -> String {
    raw.and_then(|r| r.as_str()).unwrap_or_default().to_string()
}

fn marker_of(value: &Value) -> Option<String> {
    let suffix = decor_str(value.decor().suffix());
    suffix.contains(CODEX_PRESET_MARKER).then_some(suffix)
}

fn set_preset_key(root: &mut Table, key: &str, wanted: &str) {
    let mut value = Value::from(wanted);
    let suffix = match root.get(key).and_then(Item::as_value) {
        Some(existing) if marker_of(existing).is_some() => {
            // Already ours (idempotent apply): keep the recorded original.
            marker_of(existing).unwrap_or_default()
        }
        Some(existing) => {
            let mut bare = existing.clone();
            bare.decor_mut().clear();
            let was = Was {
                p: decor_str(existing.decor().prefix()),
                s: decor_str(existing.decor().suffix()),
                v: bare.to_string(),
            };
            let encoded = serde_json::to_string(&was).unwrap_or_default();
            format!(" # {CODEX_PRESET_MARKER} was={encoded}")
        }
        None => format!(" # {CODEX_PRESET_MARKER}"),
    };
    value.decor_mut().set_prefix(" ");
    value.decor_mut().set_suffix(suffix);
    match root.get_mut(key) {
        Some(item) => *item = Item::Value(value),
        None => {
            root.insert(key, Item::Value(value));
        }
    }
}

fn restore_preset_key(root: &mut Table, key: &str) {
    let Some(suffix) = root.get(key).and_then(Item::as_value).and_then(marker_of) else {
        return;
    };
    let was = suffix
        .split_once("was=")
        .and_then(|(_, json)| serde_json::from_str::<Was>(json.trim()).ok());
    match was.and_then(|w| w.v.parse::<Value>().ok().map(|v| (w.p, w.s, v))) {
        Some((prefix, suffix, mut value)) => {
            value.decor_mut().set_prefix(prefix);
            value.decor_mut().set_suffix(suffix);
            if let Some(item) = root.get_mut(key) {
                *item = Item::Value(value);
            }
        }
        None => {
            root.remove(key);
        }
    }
}

fn parse_table(body: &str) -> Option<Table> {
    let doc = body.parse::<DocumentMut>().ok()?;
    let mut table = doc.as_table().clone();
    table.set_implicit(false);
    table.decor_mut().clear();
    Some(table)
}

fn subtable_mut<'a>(root: &'a mut Table, key: &str) -> Option<&'a mut Table> {
    if !root.contains_key(key) {
        let mut t = Table::new();
        t.set_implicit(true);
        root.insert(key, Item::Table(t));
    }
    root.get_mut(key).and_then(Item::as_table_mut)
}

fn remove_subtable(root: &mut Table, parent: &str, name: &str) {
    let Some(table) = root.get_mut(parent).and_then(Item::as_table_mut) else {
        return;
    };
    table.remove(name);
    if table.is_empty() && table.is_implicit() {
        root.remove(parent);
    }
}

/// Add the preset keys and the exposed provider profiles.
pub fn apply_codex(text: &str, state: &OverlayState) -> String {
    if state.codex_preset.is_none() && state.codex_profiles.is_empty() {
        return text.to_string();
    }
    let Some(mut doc) = parse(text) else {
        return text.to_string();
    };
    let root = doc.as_table_mut();
    if let Some(preset) = &state.codex_preset {
        set_preset_key(root, "approval_policy", &preset.approval_policy);
        set_preset_key(root, "sandbox_mode", &preset.sandbox_mode);
    }
    for profile in &state.codex_profiles {
        if let Some(body) = profile.provider_toml.as_deref().and_then(parse_table) {
            if let Some(providers) = subtable_mut(root, "model_providers") {
                let mut body = body;
                body.decor_mut().set_prefix(format!("\n{PROFILE_HEADER}"));
                providers.insert(&profile.name, Item::Table(body));
            }
        }
        if let Some(body) = parse_table(&profile.profile_toml) {
            if let Some(profiles) = subtable_mut(root, "profiles") {
                let mut body = body;
                body.decor_mut().set_prefix(format!("\n{PROFILE_HEADER}"));
                profiles.insert(&profile.name, Item::Table(body));
            }
        }
    }
    doc.to_string()
}

/// Remove preset keys (restoring replaced values) and the profiles named in
/// `state`. User-written profiles are never touched.
pub fn strip_codex(text: &str, state: &OverlayState) -> String {
    let has_marker = text.contains(CODEX_PRESET_MARKER);
    if !has_marker && state.codex_profiles.is_empty() {
        return text.to_string();
    }
    let Some(mut doc) = parse(text) else {
        return text.to_string();
    };
    let root = doc.as_table_mut();
    if has_marker {
        for key in PRESET_KEYS {
            restore_preset_key(root, key);
        }
    }
    for profile in &state.codex_profiles {
        remove_subtable(root, "profiles", &profile.name);
        remove_subtable(root, "model_providers", &profile.name);
    }
    doc.to_string()
}
