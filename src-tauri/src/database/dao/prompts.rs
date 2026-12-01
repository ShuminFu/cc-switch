//! 提示词数据访问对象
//!
//! 提供提示词（Prompt）的 CRUD 操作。

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::prompt::Prompt;
use indexmap::IndexMap;
use rusqlite::params;

/// `target_apps` column: JSON array, `NULL` when the prompt is not shared.
fn encode_targets(targets: Option<&[String]>) -> Option<String> {
    targets
        .filter(|t| !t.is_empty())
        .and_then(|t| serde_json::to_string(t).ok())
}

fn decode_targets(raw: Option<&str>) -> Option<Vec<String>> {
    raw.and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .filter(|t| !t.is_empty())
}

impl Database {
    /// AG-13/AG-14/CA-13 (v26): ordering, shared targets and templating.
    pub(crate) fn migrate_v25_to_v26(conn: &rusqlite::Connection) -> Result<(), AppError> {
        if !Self::table_exists(conn, "prompts")? {
            return Ok(());
        }
        Self::add_column_if_missing(conn, "prompts", "sort_index", "INTEGER")?;
        Self::add_column_if_missing(conn, "prompts", "target_apps", "TEXT")?;
        Self::add_column_if_missing(conn, "prompts", "templated", "BOOLEAN NOT NULL DEFAULT 0")?;
        Ok(())
    }

    /// 获取指定应用类型的所有提示词
    pub fn get_prompts(&self, app_type: &str) -> Result<IndexMap<String, Prompt>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, name, content, description, enabled, created_at, updated_at,
                    sort_index, target_apps, templated
             FROM prompts WHERE app_type = ?1
             ORDER BY created_at ASC, id ASC",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        let prompt_iter = stmt
            .query_map(params![app_type], |row| {
                let id: String = row.get(0)?;
                let name: String = row.get(1)?;
                let content: String = row.get(2)?;
                let description: Option<String> = row.get(3)?;
                let enabled: bool = row.get(4)?;
                let created_at: Option<i64> = row.get(5)?;
                let updated_at: Option<i64> = row.get(6)?;
                let sort_index: Option<i64> = row.get(7)?;
                let target_apps: Option<String> = row.get(8)?;
                let templated: bool = row.get(9)?;

                Ok((
                    id.clone(),
                    Prompt {
                        id,
                        name,
                        content,
                        description,
                        enabled,
                        created_at,
                        updated_at,
                        sort_index,
                        target_apps: decode_targets(target_apps.as_deref()),
                        templated,
                        owner_app: None,
                    },
                ))
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut prompts = IndexMap::new();
        for prompt_res in prompt_iter {
            let (id, prompt) = prompt_res.map_err(|e| AppError::Database(e.to_string()))?;
            prompts.insert(id, prompt);
        }
        Ok(prompts)
    }

    /// 保存提示词
    pub fn save_prompt(&self, app_type: &str, prompt: &Prompt) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT OR REPLACE INTO prompts (
                id, app_type, name, content, description, enabled, created_at, updated_at,
                sort_index, target_apps, templated
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                prompt.id,
                app_type,
                prompt.name,
                prompt.content,
                prompt.description,
                prompt.enabled,
                prompt.created_at,
                prompt.updated_at,
                prompt.sort_index,
                encode_targets(prompt.target_apps.as_deref()),
                prompt.templated,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 删除提示词
    pub fn delete_prompt(&self, app_type: &str, id: &str) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "DELETE FROM prompts WHERE id = ?1 AND app_type = ?2",
            params![id, app_type],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }
}
