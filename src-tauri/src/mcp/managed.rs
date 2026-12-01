//! Which MCP entries CC Switch wrote into apps whose config is shared with
//! entries the user maintains by hand (EX-03: Claude Desktop, OpenClaw).
//!
//! The ids live in `<data dir>/mcp-managed.json` (`{"<app>": ["id", ...]}`),
//! not in the app's own file, so the app never sees an unknown key. Removing
//! a server from such an app only touches ids recorded here: an entry the
//! user added under the same name is left alone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::error::AppError;

fn path() -> PathBuf {
    crate::config::cc_switch_data_dir().join("mcp-managed.json")
}

fn load() -> BTreeMap<String, BTreeSet<String>> {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(map: &BTreeMap<String, BTreeSet<String>>) -> Result<(), AppError> {
    let text =
        serde_json::to_string_pretty(map).map_err(|source| AppError::JsonSerialize { source })?;
    crate::config::write_text_file(&path(), &text)
}

/// Whether CC Switch wrote server `id` into `app`'s config.
pub fn is_managed(app: &str, id: &str) -> bool {
    load().get(app).is_some_and(|ids| ids.contains(id))
}

/// Record (`true`) or forget (`false`) that CC Switch manages `id` in `app`.
pub fn set_managed(app: &str, id: &str, managed: bool) -> Result<(), AppError> {
    let mut map = load();
    let ids = map.entry(app.to_string()).or_default();
    let changed = if managed {
        ids.insert(id.to_string())
    } else {
        ids.remove(id)
    };
    if changed {
        save(&map)?;
    }
    Ok(())
}
