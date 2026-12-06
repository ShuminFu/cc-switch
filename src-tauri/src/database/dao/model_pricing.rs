//! 模型定价数据访问对象
//!
//! 用户对 `model_pricing` 的增删改。删除时会记录墓碑
//! （`settings` 表中的 [`MODEL_PRICING_TOMBSTONES_KEY`]），
//! 使内置定价的重新播种不会把用户删除的条目“复活”。

use crate::database::schema::MODEL_PRICING_TOMBSTONES_KEY;
use crate::database::{lock_conn, to_json_string, Database};
use crate::error::AppError;
use rusqlite::{params, Connection};
use std::collections::HashSet;

impl Database {
    /// 删除模型定价，并记录墓碑，防止内置定价在下次播种时被重新插入。
    ///
    /// 对用户自定义的模型同样记录墓碑：内置列表中不存在该 ID，因此没有可见影响。
    pub fn delete_model_pricing(&self, model_id: &str) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;

        tx.execute(
            "DELETE FROM model_pricing WHERE model_id = ?1",
            params![model_id],
        )
        .map_err(|e| AppError::Database(format!("删除模型定价失败: {e}")))?;

        let mut tombstones = Self::load_pricing_tombstones(&tx);
        tombstones.insert(model_id.to_string());
        Self::save_pricing_tombstones(&tx, &tombstones)?;

        tx.commit()
            .map_err(|e| AppError::Database(format!("提交模型定价删除失败: {e}")))?;
        Ok(())
    }

    /// 新增或覆盖模型定价，并清除该 ID 的墓碑（重新添加被删除的内置模型）。
    pub fn upsert_model_pricing(
        &self,
        model_id: &str,
        display_name: &str,
        input_cost: &str,
        output_cost: &str,
        cache_read_cost: &str,
        cache_creation_cost: &str,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;

        tx.execute(
            "INSERT OR REPLACE INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                model_id,
                display_name,
                input_cost,
                output_cost,
                cache_read_cost,
                cache_creation_cost
            ],
        )
        .map_err(|e| AppError::Database(format!("更新模型定价失败: {e}")))?;

        let mut tombstones = Self::load_pricing_tombstones(&tx);
        if tombstones.remove(model_id) {
            Self::save_pricing_tombstones(&tx, &tombstones)?;
        }

        tx.commit()
            .map_err(|e| AppError::Database(format!("提交模型定价更新失败: {e}")))?;
        Ok(())
    }

    /// 写入墓碑集合（排序后的 JSON 数组）；集合为空时删除该键。
    fn save_pricing_tombstones(
        conn: &Connection,
        tombstones: &HashSet<String>,
    ) -> Result<(), AppError> {
        if tombstones.is_empty() {
            conn.execute(
                "DELETE FROM settings WHERE key = ?1",
                params![MODEL_PRICING_TOMBSTONES_KEY],
            )
            .map_err(|e| AppError::Database(format!("清除模型定价墓碑失败: {e}")))?;
            return Ok(());
        }

        let mut ids: Vec<&String> = tombstones.iter().collect();
        ids.sort();
        let value = to_json_string(&ids)?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![MODEL_PRICING_TOMBSTONES_KEY, value],
        )
        .map_err(|e| AppError::Database(format!("保存模型定价墓碑失败: {e}")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::database::schema::MODEL_PRICING_TOMBSTONES_KEY;
    use crate::database::{lock_conn, Database};
    use crate::error::AppError;
    use serial_test::serial;
    use std::ffi::OsString;

    /// Points `CC_SWITCH_TEST_HOME` at a fresh temp dir and restores it on drop.
    /// Use with `#[serial]`.
    struct TestHome {
        _dir: tempfile::TempDir,
        old: Option<OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            let dir = tempfile::tempdir().expect("create test home");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { _dir: dir, old }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            match self.old.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn pricing_exists(db: &Database, model_id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(db.conn);
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM model_pricing WHERE model_id = ?1",
            [model_id],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    fn tombstones(db: &Database) -> Result<Vec<String>, AppError> {
        let conn = lock_conn!(db.conn);
        let mut ids: Vec<String> = Database::load_pricing_tombstones(&conn)
            .into_iter()
            .collect();
        ids.sort();
        Ok(ids)
    }

    #[test]
    fn deleted_builtin_pricing_stays_deleted_after_reseed() -> Result<(), AppError> {
        let db = Database::memory()?;
        assert!(pricing_exists(&db, "gpt-5-mini")?, "built-in is seeded");

        db.delete_model_pricing("gpt-5-mini")?;
        assert!(!pricing_exists(&db, "gpt-5-mini")?);

        db.ensure_model_pricing_seeded()?;
        assert!(
            !pricing_exists(&db, "gpt-5-mini")?,
            "re-seeding must not resurrect a deleted built-in price"
        );
        // Other built-ins are still seeded.
        assert!(pricing_exists(&db, "gpt-5-nano")?);
        assert_eq!(tombstones(&db)?, vec!["gpt-5-mini".to_string()]);
        Ok(())
    }

    #[test]
    #[serial]
    fn deleted_builtin_pricing_stays_deleted_after_database_reinit() -> Result<(), AppError> {
        let _home = TestHome::new();
        {
            let db = Database::init()?;
            assert!(pricing_exists(&db, "gpt-5-mini")?);
            db.delete_model_pricing("gpt-5-mini")?;
        }

        let db = Database::init()?;
        assert!(
            !pricing_exists(&db, "gpt-5-mini")?,
            "Database::init must not resurrect a deleted built-in price"
        );
        Ok(())
    }

    #[test]
    fn upserting_tombstoned_model_clears_tombstone() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.delete_model_pricing("gpt-5-mini")?;
        db.delete_model_pricing("gpt-5-nano")?;

        db.upsert_model_pricing("gpt-5-mini", "GPT-5 Mini", "1", "2", "0.1", "0")?;
        assert_eq!(tombstones(&db)?, vec!["gpt-5-nano".to_string()]);

        db.ensure_model_pricing_seeded()?;
        let conn = lock_conn!(db.conn);
        let input: String = conn.query_row(
            "SELECT input_cost_per_million FROM model_pricing WHERE model_id = 'gpt-5-mini'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(input, "1", "re-added price keeps the user's values");
        Ok(())
    }

    #[test]
    fn upserting_last_tombstoned_model_removes_the_setting() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.delete_model_pricing("gpt-5-mini")?;
        db.upsert_model_pricing("gpt-5-mini", "GPT-5 Mini", "1", "2", "0.1", "0")?;
        assert_eq!(db.get_setting(MODEL_PRICING_TOMBSTONES_KEY)?, None);
        Ok(())
    }

    #[test]
    fn deleting_user_added_pricing_is_harmless() -> Result<(), AppError> {
        let db = Database::memory()?;
        let count_before: i64 = {
            let conn = lock_conn!(db.conn);
            conn.query_row("SELECT COUNT(*) FROM model_pricing", [], |row| row.get(0))?
        };

        db.upsert_model_pricing("my-custom-model", "My Model", "1", "2", "0", "0")?;
        assert!(pricing_exists(&db, "my-custom-model")?);
        db.delete_model_pricing("my-custom-model")?;
        assert!(!pricing_exists(&db, "my-custom-model")?);

        db.ensure_model_pricing_seeded()?;
        let count_after: i64 = {
            let conn = lock_conn!(db.conn);
            conn.query_row("SELECT COUNT(*) FROM model_pricing", [], |row| row.get(0))?
        };
        assert_eq!(count_after, count_before, "built-ins are unaffected");

        // The same id can be added again afterwards.
        db.upsert_model_pricing("my-custom-model", "My Model", "3", "4", "0", "0")?;
        assert!(pricing_exists(&db, "my-custom-model")?);
        assert!(tombstones(&db)?.is_empty());
        Ok(())
    }

    #[test]
    fn seed_tolerates_corrupt_tombstone_json() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "DELETE FROM model_pricing WHERE model_id = 'gpt-5-mini'",
                [],
            )?;
        }
        db.set_setting(MODEL_PRICING_TOMBSTONES_KEY, "{not json")?;

        db.ensure_model_pricing_seeded()?;
        assert!(
            pricing_exists(&db, "gpt-5-mini")?,
            "corrupt tombstones are treated as empty"
        );

        // Deleting afterwards replaces the corrupt value with a valid set.
        db.delete_model_pricing("gpt-5-mini")?;
        assert_eq!(tombstones(&db)?, vec!["gpt-5-mini".to_string()]);
        Ok(())
    }

    #[test]
    #[serial]
    fn pricing_tombstones_survive_export_import() -> Result<(), AppError> {
        let _home = TestHome::new();
        let source = Database::memory()?;
        {
            let conn = lock_conn!(source.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p1', 'claude', 'Provider', '{}', '{}')",
                [],
            )?;
        }
        source.delete_model_pricing("gpt-5-mini")?;
        let sql = source.export_sql_string()?;

        let target = Database::memory()?;
        assert!(pricing_exists(&target, "gpt-5-mini")?);
        target.import_sql_string(&sql)?;
        // `get_model_pricing` re-seeds after an import; the tombstone must hold.
        target.ensure_model_pricing_seeded()?;

        assert!(!pricing_exists(&target, "gpt-5-mini")?);
        assert_eq!(tombstones(&target)?, vec!["gpt-5-mini".to_string()]);
        Ok(())
    }
}
