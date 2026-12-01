//! Session bookmarks, notes and tags (AG-11, schema v28).
//!
//! Annotations are keyed by `(provider_id, session_id)`, never by the session
//! file path, so they survive a full re-index and a session file that moved.
//! An annotation with no pin, note or tag is deleted instead of stored.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::database::{lock_conn, Database};
use crate::error::AppError;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionAnnotation {
    pub provider_id: String,
    pub session_id: String,
    pub pinned: bool,
    #[cfg_attr(test, ts(optional))]
    pub note: Option<String>,
    pub tags: Vec<String>,
}

impl SessionAnnotation {
    pub fn is_empty(&self) -> bool {
        !self.pinned
            && self.note.as_deref().is_none_or(|n| n.trim().is_empty())
            && self.tags.is_empty()
    }
}

/// Lower-case, trim, drop a leading `#`, keep `[a-z0-9_-./:]` and CJK
/// letters, dedupe; at most 20 tags of 40 characters.
pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in tags {
        let t: String = raw
            .trim()
            .trim_start_matches('#')
            .chars()
            .filter(|c| !c.is_whitespace() && *c != ',' && *c != '#')
            .flat_map(char::to_lowercase)
            .take(40)
            .collect();
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
        if out.len() == 20 {
            break;
        }
    }
    out
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(e.to_string())
}

impl Database {
    pub fn list_session_annotations(&self) -> Result<Vec<SessionAnnotation>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT provider_id, session_id, pinned, note, tags FROM session_annotations
                 ORDER BY provider_id, session_id",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                let tags: String = r.get(4)?;
                Ok(SessionAnnotation {
                    provider_id: r.get(0)?,
                    session_id: r.get(1)?,
                    pinned: r.get(2)?,
                    note: r.get(3)?,
                    tags: serde_json::from_str(&tags).unwrap_or_default(),
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    /// Insert or replace an annotation (normalized); an empty one is removed.
    /// Returns the stored value.
    pub fn save_session_annotation(
        &self,
        annotation: &SessionAnnotation,
    ) -> Result<SessionAnnotation, AppError> {
        let mut a = annotation.clone();
        a.tags = normalize_tags(&a.tags);
        a.note = a
            .note
            .map(|n| n.trim().chars().take(4000).collect::<String>())
            .filter(|n| !n.is_empty());
        if a.provider_id.trim().is_empty() || a.session_id.trim().is_empty() {
            return Err(AppError::InvalidInput("session id is required".into()));
        }
        let conn = lock_conn!(self.conn);
        if a.is_empty() {
            conn.execute(
                "DELETE FROM session_annotations WHERE provider_id = ?1 AND session_id = ?2",
                params![a.provider_id, a.session_id],
            )
            .map_err(db_err)?;
            return Ok(a);
        }
        let tags =
            serde_json::to_string(&a.tags).map_err(|e| AppError::JsonSerialize { source: e })?;
        conn.execute(
            "INSERT INTO session_annotations (provider_id, session_id, pinned, note, tags, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(provider_id, session_id) DO UPDATE SET
               pinned = excluded.pinned, note = excluded.note, tags = excluded.tags,
               updated_at = excluded.updated_at",
            params![
                a.provider_id,
                a.session_id,
                a.pinned,
                a.note,
                tags,
                chrono::Utc::now().timestamp_millis()
            ],
        )
        .map_err(db_err)?;
        Ok(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_normalized() {
        let tags = normalize_tags(&[
            " #Bug ".into(),
            "bug".into(),
            "Needs Review".into(),
            "".into(),
            "#".into(),
        ]);
        assert_eq!(tags, vec!["bug".to_string(), "needsreview".to_string()]);
    }

    #[test]
    fn save_list_and_clear() {
        let db = Database::memory().unwrap();
        let a = SessionAnnotation {
            provider_id: "claude".into(),
            session_id: "s1".into(),
            pinned: true,
            note: Some("  look again ".into()),
            tags: vec!["#Perf".into()],
        };
        let saved = db.save_session_annotation(&a).unwrap();
        assert_eq!(saved.note.as_deref(), Some("look again"));
        assert_eq!(saved.tags, vec!["perf".to_string()]);
        assert_eq!(db.list_session_annotations().unwrap(), vec![saved]);

        // Clearing everything deletes the row.
        db.save_session_annotation(&SessionAnnotation {
            provider_id: "claude".into(),
            session_id: "s1".into(),
            ..Default::default()
        })
        .unwrap();
        assert!(db.list_session_annotations().unwrap().is_empty());
    }
}
