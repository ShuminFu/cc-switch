//! Tags for skills and prompts (UX-06).
//!
//! Providers keep their tags in `meta.tags` and MCP servers in the existing
//! `mcp_servers.tags` column. Skills and prompts have no tag column, so their
//! tags live in one JSON document in the `settings` key/value table — no
//! schema change needed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::database::Database;
use crate::error::AppError;
use crate::services::provider::normalize_tags;

const KEY: &str = "resource_tags";

/// `kind -> item id -> tags`. Kinds: `skill`, `prompt` (prompt ids are
/// `<app>/<id>`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ResourceTags(pub BTreeMap<String, BTreeMap<String, Vec<String>>>);

const KINDS: [&str; 2] = ["skill", "prompt"];

pub fn load(db: &Database) -> Result<ResourceTags, AppError> {
    Ok(db
        .get_setting(KEY)?
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default())
}

pub fn set(db: &Database, kind: &str, id: &str, tags: &[String]) -> Result<ResourceTags, AppError> {
    if !KINDS.contains(&kind) {
        return Err(AppError::InvalidInput(format!("unknown tag kind: {kind}")));
    }
    if id.trim().is_empty() {
        return Err(AppError::InvalidInput("empty id".into()));
    }
    let mut all = load(db)?;
    let tags = normalize_tags(tags);
    let per_kind = all.0.entry(kind.to_string()).or_default();
    if tags.is_empty() {
        per_kind.remove(id);
    } else {
        per_kind.insert(id.to_string(), tags);
    }
    let raw = serde_json::to_string(&all)
        .map_err(|e| AppError::Message(format!("serialize tags: {e}")))?;
    db.set_setting(KEY, &raw)?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_load_and_clear() {
        let db = Database::memory().unwrap();
        assert_eq!(load(&db).unwrap(), ResourceTags::default());
        set(
            &db,
            "skill",
            "owner/repo:dir",
            &["Docs".into(), "docs".into()],
        )
        .unwrap();
        set(&db, "prompt", "claude/p1", &["work".into()]).unwrap();
        let tags = load(&db).unwrap();
        assert_eq!(tags.0["skill"]["owner/repo:dir"], vec!["Docs".to_string()]);
        assert_eq!(tags.0["prompt"]["claude/p1"], vec!["work".to_string()]);
        set(&db, "skill", "owner/repo:dir", &[]).unwrap();
        assert!(load(&db).unwrap().0["skill"].is_empty());
        assert!(set(&db, "provider", "x", &[]).is_err());
    }
}
