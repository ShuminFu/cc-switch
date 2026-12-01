//! Subagent and slash-command libraries (AG-06, AG-07, schema v28).
//!
//! Both are Markdown documents stored verbatim (`content`), so a file that
//! was imported and never edited is written back byte for byte. Per-app
//! enablement lives in `resource_app_enablement` (`agent` / `command`), the
//! edit history in `library_versions`.

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::enablement;
use crate::app_config::AppType;
use crate::database::{lock_conn, Database};
use crate::error::AppError;

/// Older versions beyond this count are pruned on insert.
pub const MAX_LIBRARY_VERSIONS: i64 = 50;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryKind {
    /// Subagents: Claude Code `~/.claude/agents`, OpenCode `agents/`.
    Agent,
    /// Slash commands: Claude Code commands, Codex prompts, Gemini commands.
    Command,
}

impl LibraryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            LibraryKind::Agent => "agent",
            LibraryKind::Command => "command",
        }
    }

    pub fn table(self) -> &'static str {
        match self {
            LibraryKind::Agent => "subagents",
            LibraryKind::Command => "slash_commands",
        }
    }

    /// Apps an item of this kind can be enabled for.
    pub fn apps(self) -> &'static [AppType] {
        match self {
            LibraryKind::Agent => &[AppType::Claude, AppType::OpenCode],
            LibraryKind::Command => &[AppType::Claude, AppType::Codex, AppType::Gemini],
        }
    }

    pub fn parse(s: &str) -> Result<Self, AppError> {
        match s {
            "agent" => Ok(LibraryKind::Agent),
            "command" => Ok(LibraryKind::Command),
            other => Err(AppError::InvalidInput(format!(
                "unknown library kind {other}"
            ))),
        }
    }
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub id: String,
    /// File stem (`reviewer` → `reviewer.md`).
    pub name: String,
    /// The Markdown file, front matter included.
    pub content: String,
    /// App ids the item is written to.
    #[serde(default)]
    pub apps: Vec<String>,
    #[cfg_attr(test, ts(optional, type = "number"))]
    #[serde(default)]
    pub created_at: Option<i64>,
    #[cfg_attr(test, ts(optional, type = "number"))]
    #[serde(default)]
    pub updated_at: Option<i64>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryVersion {
    #[cfg_attr(test, ts(type = "number"))]
    pub id: i64,
    pub content: String,
    /// `create`, `import`, `edit` or `restore`.
    pub source: String,
    /// Unix milliseconds.
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(e.to_string())
}

impl Database {
    pub fn list_library_items(&self, kind: LibraryKind) -> Result<Vec<LibraryItem>, AppError> {
        let conn = lock_conn!(self.conn);
        let apps: HashMap<String, Vec<String>> = enablement::load(&conn, kind.as_str())?;
        let mut stmt = conn
            .prepare(&format!(
                "SELECT id, name, content, created_at, updated_at FROM {} ORDER BY name",
                kind.table()
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(LibraryItem {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    content: r.get(2)?,
                    apps: Vec::new(),
                    created_at: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            })
            .map_err(db_err)?;
        let mut items = rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?;
        for item in &mut items {
            item.apps = apps.get(&item.id).cloned().unwrap_or_default();
        }
        Ok(items)
    }

    pub fn get_library_item(
        &self,
        kind: LibraryKind,
        id: &str,
    ) -> Result<Option<LibraryItem>, AppError> {
        Ok(self
            .list_library_items(kind)?
            .into_iter()
            .find(|i| i.id == id))
    }

    /// Insert or replace the row and its enablement rows.
    pub fn save_library_item(&self, kind: LibraryKind, item: &LibraryItem) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            &format!(
                "INSERT INTO {} (id, name, content, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name,
                   content = excluded.content, updated_at = excluded.updated_at",
                kind.table()
            ),
            params![
                item.id,
                item.name,
                item.content,
                item.created_at,
                item.updated_at
            ],
        )
        .map_err(db_err)?;
        enablement::store(&conn, kind.as_str(), &item.id, |app| {
            item.apps.iter().any(|a| a == app.as_str())
        })
    }

    pub fn delete_library_item(&self, kind: LibraryKind, id: &str) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            &format!("DELETE FROM {} WHERE id = ?1", kind.table()),
            params![id],
        )
        .map_err(db_err)?;
        enablement::delete(&conn, kind.as_str(), id)?;
        conn.execute(
            "DELETE FROM library_versions WHERE kind = ?1 AND item_id = ?2",
            params![kind.as_str(), id],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Append a version unless it equals the newest one.
    pub fn add_library_version(
        &self,
        kind: LibraryKind,
        item_id: &str,
        content: &str,
        source: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let latest: Option<String> = conn
            .query_row(
                "SELECT content FROM library_versions WHERE kind = ?1 AND item_id = ?2
                 ORDER BY id DESC LIMIT 1",
                params![kind.as_str(), item_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        if latest.as_deref() == Some(content) {
            return Ok(());
        }
        conn.execute(
            "INSERT INTO library_versions (kind, item_id, content, source, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                kind.as_str(),
                item_id,
                content,
                source,
                chrono::Utc::now().timestamp_millis()
            ],
        )
        .map_err(db_err)?;
        conn.execute(
            "DELETE FROM library_versions WHERE kind = ?1 AND item_id = ?2 AND id NOT IN (
                SELECT id FROM library_versions WHERE kind = ?1 AND item_id = ?2
                ORDER BY id DESC LIMIT ?3)",
            params![kind.as_str(), item_id, MAX_LIBRARY_VERSIONS],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Versions of an item, newest first.
    pub fn list_library_versions(
        &self,
        kind: LibraryKind,
        item_id: &str,
    ) -> Result<Vec<LibraryVersion>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, content, source, created_at FROM library_versions
                 WHERE kind = ?1 AND item_id = ?2 ORDER BY id DESC",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![kind.as_str(), item_id], |r| {
                Ok(LibraryVersion {
                    id: r.get(0)?,
                    content: r.get(1)?,
                    source: r.get(2)?,
                    created_at: r.get(3)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }
}
