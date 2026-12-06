//! 模型定价数据访问对象
//!
//! 内置定价在每次启动/恢复时以 `INSERT OR IGNORE` 补种。用户删除的定价 ID
//! 记录在 `settings` 的墓碑列表里，补种时跳过，避免删掉的内置价格又被插回来。

use crate::database::{lock_conn, Database};
use crate::error::AppError;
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

    /// 新增或覆盖模型定价；若该 ID 曾被删除，同时清除其墓碑。
    pub fn upsert_model_pricing(
        &self,
        model_id: &str,
        display_name: &str,
        input_cost_per_million: &str,
        output_cost_per_million: &str,
        cache_read_cost_per_million: &str,
        cache_creation_cost_per_million: &str,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(format!("启动更新模型定价事务失败: {e}")))?;

        tx.execute(
            "INSERT OR REPLACE INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                model_id,
                display_name,
                input_cost_per_million,
                output_cost_per_million,
                cache_read_cost_per_million,
                cache_creation_cost_per_million
            ],
        )
        .map_err(|e| AppError::Database(format!("更新模型定价失败: {e}")))?;

        let mut deleted = load_deleted_pricing_ids(&tx);
        if deleted.remove(model_id) {
            save_deleted_pricing_ids(&tx, &deleted)?;
        }

        tx.commit()
            .map_err(|e| AppError::Database(format!("提交更新模型定价事务失败: {e}")))?;
        Ok(())
    }
}
