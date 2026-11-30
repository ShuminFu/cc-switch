//! 会话注解 DAO（FEAT-04）
//!
//! 置顶 / 标签只保存在 CC Switch 数据库中，不修改任何 CLI 的会话文件。

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::params;
use serde::{Deserialize, Serialize};

/// 单个标签最长字符数，以及每个会话最多标签数
const MAX_TAG_CHARS: usize = 32;
const MAX_TAGS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionAnnotation {
    pub provider_id: String,
    pub source_path: String,
    pub pinned: bool,
    pub tags: Vec<String>,
    pub updated_at: i64,
}

/// 规范化标签：去空白、去重（大小写不敏感）、截断长度与数量
pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let trimmed: String = tag.trim().chars().take(MAX_TAG_CHARS).collect();
        let trimmed = trimmed.trim().to_string();
        if trimmed.is_empty() {
            continue;
        }
        if out.iter().any(|t| t.eq_ignore_ascii_case(&trimmed)) {
            continue;
        }
        out.push(trimmed);
        if out.len() >= MAX_TAGS {
            break;
        }
    }
    out
}

impl Database {
    pub fn list_session_annotations(&self) -> Result<Vec<SessionAnnotation>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT provider_id, source_path, pinned, tags, updated_at
                 FROM session_annotations",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| {
                let tags: String = row.get(3)?;
                Ok(SessionAnnotation {
                    provider_id: row.get(0)?,
                    source_path: row.get(1)?,
                    pinned: row.get::<_, i64>(2)? != 0,
                    tags: serde_json::from_str(&tags).unwrap_or_default(),
                    updated_at: row.get(4)?,
                })
            })
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))
    }

    /// 写入（或清除）注解。置顶为 false 且无标签时删除该行，避免表无限增长。
    pub fn set_session_annotation(
        &self,
        provider_id: &str,
        source_path: &str,
        pinned: bool,
        tags: &[String],
    ) -> Result<Option<SessionAnnotation>, AppError> {
        let tags = normalize_tags(tags);
        let conn = lock_conn!(self.conn);
        if !pinned && tags.is_empty() {
            conn.execute(
                "DELETE FROM session_annotations WHERE provider_id = ?1 AND source_path = ?2",
                params![provider_id, source_path],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
            return Ok(None);
        }
        let now = chrono::Utc::now().timestamp_millis();
        let tags_json =
            serde_json::to_string(&tags).map_err(|e| AppError::Database(e.to_string()))?;
        conn.execute(
            "INSERT INTO session_annotations (provider_id, source_path, pinned, tags, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(provider_id, source_path) DO UPDATE SET
                pinned = excluded.pinned, tags = excluded.tags, updated_at = excluded.updated_at",
            params![provider_id, source_path, pinned as i64, tags_json, now],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(Some(SessionAnnotation {
            provider_id: provider_id.to_string(),
            source_path: source_path.to_string(),
            pinned,
            tags,
            updated_at: now,
        }))
    }

    /// 会话文件被删除后清理其注解
    pub fn delete_session_annotation(
        &self,
        provider_id: &str,
        source_path: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "DELETE FROM session_annotations WHERE provider_id = ?1 AND source_path = ?2",
            params![provider_id, source_path],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_tags_trims_dedups_and_caps() {
        let long = "x".repeat(50);
        let input: Vec<String> = [" work ", "Work", "", long.as_str(), "b"]
            .into_iter()
            .map(String::from)
            .collect();
        let out = normalize_tags(&input);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], "work");
        assert_eq!(out[1].chars().count(), MAX_TAG_CHARS);
        assert_eq!(out[2], "b");
    }

    #[test]
    fn annotation_round_trip_and_cleanup() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.set_session_annotation("claude", "/a.jsonl", true, &["x".into()])?;
        let all = db.list_session_annotations()?;
        assert_eq!(all.len(), 1);
        assert!(all[0].pinned);
        assert_eq!(all[0].tags, vec!["x".to_string()]);
        // 取消置顶且无标签 → 删除行
        assert!(db
            .set_session_annotation("claude", "/a.jsonl", false, &[])?
            .is_none());
        assert!(db.list_session_annotations()?.is_empty());
        Ok(())
    }
}
