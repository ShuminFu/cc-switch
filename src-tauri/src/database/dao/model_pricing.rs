//! 模型定价数据访问对象
//!
//! 内置定价在每次启动/恢复时以 `INSERT OR IGNORE` 补种。用户删除的定价 ID
//! 记录在 `settings` 的墓碑列表里，补种时跳过，避免删掉的内置价格又被插回来。
//!
//! `model_id` 一律以查价层的归一化形式保存（见 `normalize_pricing_model_id`）。

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::usage_stats::{is_placeholder_pricing_model, normalize_pricing_model_id};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeSet, HashSet};

const DELETED_PRICING_KEY: &str = "model_pricing_deleted_builtin_ids";

/// 读取用户删除过的定价 ID 集合。
///
/// 设置缺失、`settings` 表尚不存在或 JSON 损坏时都返回空集：墓碑只用于
/// 跳过补种，绝不能让 seed 因此失败。
pub(crate) fn load_deleted_pricing_ids(conn: &Connection) -> HashSet<String> {
    let raw = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![DELETED_PRICING_KEY],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional();

    let raw = match raw {
        Ok(Some(Some(raw))) => raw,
        Ok(_) => return HashSet::new(),
        Err(e) => {
            log::warn!("读取已删除模型定价列表失败，按空列表处理: {e}");
            return HashSet::new();
        }
    };

    match serde_json::from_str::<Vec<String>>(&raw) {
        Ok(ids) => ids.into_iter().collect(),
        Err(e) => {
            log::warn!("已删除模型定价列表不是合法 JSON，按空列表处理: {e}");
            HashSet::new()
        }
    }
}

fn save_deleted_pricing_ids(conn: &Connection, ids: &HashSet<String>) -> Result<(), AppError> {
    if ids.is_empty() {
        conn.execute(
            "DELETE FROM settings WHERE key = ?1",
            params![DELETED_PRICING_KEY],
        )?;
        return Ok(());
    }

    // 排序后写入，保证同一集合序列化结果稳定（便于同步比对）。
    let sorted: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    let json = serde_json::to_string(&sorted)
        .map_err(|e| AppError::Database(format!("序列化已删除模型定价列表失败: {e}")))?;
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
        params![DELETED_PRICING_KEY, json],
    )?;
    Ok(())
}

/// 把早期原样保存的定价 ID 改成归一化形式（幂等，启动/恢复时随补种执行）。
///
/// 这类行从未被查价命中过，改名只会让成本归因变好。归一化 ID 已被占用
/// （或归一化后是占位符）时保留原行不动，只记一条警告：两行价格可能不同，
/// 不能替用户决定保留哪一个。这里不触发成本回填：调用方处于 SAVEPOINT 内，
/// 而回填会开启自己的顶层事务；启动和导入流程之后都会执行全量回填。
pub(crate) fn normalize_stored_pricing_ids_on_conn(conn: &Connection) -> Result<(), AppError> {
    let ids = {
        let mut stmt = conn
            .prepare("SELECT model_id FROM model_pricing ORDER BY model_id")
            .map_err(|e| AppError::Database(format!("读取模型定价 ID 失败: {e}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(format!("读取模型定价 ID 失败: {e}")))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(format!("读取模型定价 ID 失败: {e}")))?
    };

    let mut taken: HashSet<String> = ids.iter().cloned().collect();
    let mut renamed = 0usize;
    let mut kept = Vec::new();
    for raw in ids {
        let normalized = normalize_pricing_model_id(&raw);
        if normalized == raw {
            continue;
        }
        if is_placeholder_pricing_model(&normalized) || taken.contains(&normalized) {
            kept.push(raw);
            continue;
        }

        conn.execute(
            "UPDATE model_pricing SET model_id = ?1 WHERE model_id = ?2",
            params![normalized, raw],
        )
        .map_err(|e| AppError::Database(format!("归一化模型定价 ID {raw} 失败: {e}")))?;
        taken.remove(&raw);
        taken.insert(normalized);
        renamed += 1;
    }

    if renamed > 0 {
        log::info!("已将 {renamed} 条模型定价 ID 归一化");
    }
    if !kept.is_empty() {
        log::warn!(
            "以下模型定价 ID 未归一化（归一化后的 ID 已存在或无效），保留原行: {}",
            kept.join(", ")
        );
    }
    Ok(())
}

impl Database {
    /// 删除模型定价，并记入墓碑使内置定价不会在下次补种时恢复。
    pub fn delete_model_pricing(&self, model_id: &str) -> Result<(), AppError> {
        let trimmed = model_id.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput("模型 ID 不能为空".to_string()));
        }

        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(format!("启动删除模型定价事务失败: {e}")))?;

        // 同时匹配原样 ID：早期版本保存定价时未 trim，这类行也要能删掉。
        tx.execute(
            "DELETE FROM model_pricing WHERE model_id IN (?1, ?2)",
            params![model_id, trimmed],
        )
        .map_err(|e| AppError::Database(format!("删除模型定价失败: {e}")))?;

        let mut deleted = load_deleted_pricing_ids(&tx);
        if deleted.insert(trimmed.to_string()) {
            save_deleted_pricing_ids(&tx, &deleted)?;
        }

        tx.commit()
            .map_err(|e| AppError::Database(format!("提交删除模型定价事务失败: {e}")))?;
        Ok(())
    }

    /// 新增或覆盖模型定价，返回实际入库的（归一化后的）ID。
    ///
    /// ID 按查价层的规则归一化后保存（见 [`normalize_pricing_model_id`]），否则
    /// 用户照抄的 `GPT-5.5-Custom`、`openrouter/qwen/qwen3-max:free` 之类永远
    /// 匹配不上用量行。编辑早期原样保存的行时，同一事务里删除原样 ID 的旧行，
    /// 避免留下重复。若归一化 ID 曾被删除，同时清除其墓碑。
    pub fn upsert_model_pricing(
        &self,
        model_id: &str,
        display_name: &str,
        input_cost_per_million: &str,
        output_cost_per_million: &str,
        cache_read_cost_per_million: &str,
        cache_creation_cost_per_million: &str,
    ) -> Result<String, AppError> {
        let trimmed = model_id.trim();
        let normalized = normalize_pricing_model_id(trimmed);
        if is_placeholder_pricing_model(&normalized) {
            return Err(AppError::localized(
                "usage.modelIdRequired",
                format!("模型 ID 无效: {model_id}"),
                format!("Model ID is invalid: {model_id}"),
            ));
        }

        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(format!("启动更新模型定价事务失败: {e}")))?;

        tx.execute(
            "DELETE FROM model_pricing WHERE model_id IN (?1, ?2) AND model_id <> ?3",
            params![model_id, trimmed, normalized],
        )
        .map_err(|e| AppError::Database(format!("迁移原样保存的模型定价失败: {e}")))?;

        tx.execute(
            "INSERT OR REPLACE INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                normalized,
                display_name,
                input_cost_per_million,
                output_cost_per_million,
                cache_read_cost_per_million,
                cache_creation_cost_per_million
            ],
        )
        .map_err(|e| AppError::Database(format!("更新模型定价失败: {e}")))?;

        let mut deleted = load_deleted_pricing_ids(&tx);
        if deleted.remove(&normalized) {
            save_deleted_pricing_ids(&tx, &deleted)?;
        }

        tx.commit()
            .map_err(|e| AppError::Database(format!("提交更新模型定价事务失败: {e}")))?;
        Ok(normalized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert_raw_pricing(db: &Database, model_id: &str, input: &str) {
        let conn = db.conn.lock().expect("lock conn");
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES (?1, ?1, ?2, '1')",
            params![model_id, input],
        )
        .expect("insert raw pricing row");
    }

    fn pricing_input(db: &Database, model_id: &str) -> Option<String> {
        let conn = db.conn.lock().expect("lock conn");
        conn.query_row(
            "SELECT input_cost_per_million FROM model_pricing WHERE model_id = ?1",
            params![model_id],
            |row| row.get(0),
        )
        .optional()
        .expect("query pricing row")
    }

    fn pricing_ids(db: &Database) -> Vec<String> {
        let conn = db.conn.lock().expect("lock conn");
        let mut stmt = conn
            .prepare("SELECT model_id FROM model_pricing ORDER BY model_id")
            .expect("prepare pricing ids");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query pricing ids");
        rows.collect::<Result<Vec<_>, _>>()
            .expect("collect pricing ids")
    }

    fn tombstones(db: &Database) -> HashSet<String> {
        let conn = db.conn.lock().expect("lock conn");
        load_deleted_pricing_ids(&conn)
    }

    #[test]
    fn upsert_normalizes_and_clears_normalized_tombstone() {
        let db = Database::memory().expect("create memory db");
        db.delete_model_pricing("gpt-5.5")
            .expect("delete built-in price");
        assert!(tombstones(&db).contains("gpt-5.5"));

        let stored = db
            .upsert_model_pricing("OpenAI/GPT-5.5", "GPT-5.5", "6", "31", "0.6", "0")
            .expect("upsert price");
        assert_eq!(stored, "gpt-5.5");
        assert_eq!(pricing_input(&db, "gpt-5.5").as_deref(), Some("6"));
        assert_eq!(pricing_input(&db, "OpenAI/GPT-5.5"), None);
        assert!(!tombstones(&db).contains("gpt-5.5"));

        for (raw, expected) in [
            ("GPT-5.5-Custom", "gpt-5.5-custom"),
            ("  openrouter/qwen/qwen3-max:free ", "qwen3-max"),
            ("claude-sonnet-5@20260101", "claude-sonnet-5-20260101"),
            ("MiniMax-M2", "minimax-m2"),
        ] {
            let stored = db
                .upsert_model_pricing(raw, raw, "2", "3", "0", "0")
                .expect("upsert price");
            assert_eq!(stored, expected, "{raw}");
            assert_eq!(pricing_input(&db, expected).as_deref(), Some("2"), "{raw}");
            assert_eq!(pricing_input(&db, raw.trim()), None, "{raw}");
        }
    }

    #[test]
    fn upsert_rejects_placeholder_ids() {
        let db = Database::memory().expect("create memory db");
        let before = pricing_ids(&db);

        for raw in ["unknown", "/", "  ", "openrouter/", "None", "model/:free"] {
            let err = db
                .upsert_model_pricing(raw, "Name", "1", "1", "0", "0")
                .expect_err("placeholder id must be rejected");
            assert!(
                matches!(
                    err,
                    AppError::Localized {
                        key: "usage.modelIdRequired",
                        ..
                    }
                ),
                "{raw}: {err:?}"
            );
        }

        assert_eq!(pricing_ids(&db), before);
    }

    #[test]
    fn upsert_migrates_raw_row() {
        let db = Database::memory().expect("create memory db");
        insert_raw_pricing(&db, "Foo/Bar-X", "1");
        insert_raw_pricing(&db, " Baz-Y ", "1");

        let stored = db
            .upsert_model_pricing("Foo/Bar-X", "Bar X", "4", "5", "0", "0")
            .expect("edit raw row");
        assert_eq!(stored, "bar-x");
        assert_eq!(pricing_input(&db, "bar-x").as_deref(), Some("4"));
        assert_eq!(pricing_input(&db, "Foo/Bar-X"), None);

        // 早期未 trim 的行：传入原样 ID 时同样迁移，不留重复
        let stored = db
            .upsert_model_pricing(" Baz-Y ", "Baz Y", "7", "5", "0", "0")
            .expect("edit untrimmed raw row");
        assert_eq!(stored, "baz-y");
        assert_eq!(pricing_input(&db, "baz-y").as_deref(), Some("7"));
        assert_eq!(pricing_input(&db, " Baz-Y "), None);
    }

    #[test]
    fn delete_raw_row_keeps_normalized_row() {
        let db = Database::memory().expect("create memory db");
        db.upsert_model_pricing("bar-x", "Bar X", "4", "5", "0", "0")
            .expect("add normalized row");
        insert_raw_pricing(&db, "Foo/Bar-X", "1");

        db.delete_model_pricing("Foo/Bar-X")
            .expect("delete raw duplicate");

        assert_eq!(pricing_input(&db, "Foo/Bar-X"), None);
        assert_eq!(pricing_input(&db, "bar-x").as_deref(), Some("4"));
        assert!(!tombstones(&db).contains("bar-x"));
    }

    #[test]
    fn repair_renames_raw_ids_and_is_idempotent() {
        let db = Database::memory().expect("create memory db");
        let seeded = pricing_ids(&db);
        assert!(
            seeded
                .iter()
                .all(|id| normalize_pricing_model_id(id) == *id),
            "built-in pricing ids must already be normalized"
        );

        insert_raw_pricing(&db, "Foo/Bar-X", "1");
        insert_raw_pricing(&db, "Custom-Model:free", "2");

        db.ensure_model_pricing_seeded()
            .expect("repair pricing ids");
        assert_eq!(pricing_input(&db, "bar-x").as_deref(), Some("1"));
        assert_eq!(pricing_input(&db, "custom-model").as_deref(), Some("2"));
        assert_eq!(pricing_input(&db, "Foo/Bar-X"), None);
        assert_eq!(pricing_input(&db, "Custom-Model:free"), None);

        let after_first = pricing_ids(&db);
        assert_eq!(after_first.len(), seeded.len() + 2);

        db.ensure_model_pricing_seeded().expect("repeat repair");
        assert_eq!(pricing_ids(&db), after_first);

        // 外层事务里（导入暂存库的路径）同样可以执行，不会触发嵌套事务错误
        let conn = db.conn.lock().expect("lock conn");
        conn.execute_batch("BEGIN")
            .expect("begin outer transaction");
        Database::ensure_model_pricing_seeded_on_conn(&conn).expect("repair inside transaction");
        conn.execute_batch("COMMIT")
            .expect("commit outer transaction");
    }

    #[test]
    fn repair_keeps_raw_row_on_conflict() {
        let db = Database::memory().expect("create memory db");
        insert_raw_pricing(&db, "bar-x", "9");
        insert_raw_pricing(&db, "Foo/Bar-X", "1");
        // 两个原样 ID 归一化到同一个空闲 ID：只改名第一个（按 ID 排序），另一个保留
        insert_raw_pricing(&db, "BAZ-Y", "2");
        insert_raw_pricing(&db, "Foo/Baz-Y", "3");
        insert_raw_pricing(&db, "Unknown", "4");

        db.ensure_model_pricing_seeded()
            .expect("repair pricing ids");

        assert_eq!(pricing_input(&db, "bar-x").as_deref(), Some("9"));
        assert_eq!(pricing_input(&db, "Foo/Bar-X").as_deref(), Some("1"));
        assert_eq!(pricing_input(&db, "baz-y").as_deref(), Some("2"));
        assert_eq!(pricing_input(&db, "BAZ-Y"), None);
        assert_eq!(pricing_input(&db, "Foo/Baz-Y").as_deref(), Some("3"));
        assert_eq!(pricing_input(&db, "Unknown").as_deref(), Some("4"));
    }
}
