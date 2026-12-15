//! 统一供应商 (Universal Provider) DAO
//!
//! 提供统一供应商的 CRUD 操作。

use crate::database::{lock_conn, to_json_string, Database};
use crate::error::AppError;
use crate::provider::UniversalProvider;
use indexmap::IndexMap;
use rusqlite::{Connection, OptionalExtension};

/// 统一供应商的 Settings Key
const UNIVERSAL_PROVIDERS_KEY: &str = "universal_providers";

/// Display order (CCS-231): `sort_index` (unset last), then `created_at`
/// (unset first), then id.
fn sort_universal_providers(providers: &mut IndexMap<String, UniversalProvider>) {
    providers.sort_by(|id_a, a, id_b, b| {
        a.sort_index
            .unwrap_or(usize::MAX)
            .cmp(&b.sort_index.unwrap_or(usize::MAX))
            .then_with(|| a.created_at.unwrap_or(0).cmp(&b.created_at.unwrap_or(0)))
            .then_with(|| id_a.cmp(id_b))
    });
}

/// Read the stored list. Only a missing row means "no providers"; any other
/// database or decoding error is returned, so a save never overwrites a list
/// it could not read.
fn read_universal_providers(
    conn: &Connection,
) -> Result<IndexMap<String, UniversalProvider>, AppError> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?",
            [UNIVERSAL_PROVIDERS_KEY],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))?;

    let mut providers: IndexMap<String, UniversalProvider> = match stored {
        Some(json) => serde_json::from_str(&json)
            .map_err(|e| AppError::Database(format!("解析统一供应商数据失败: {e}")))?,
        None => IndexMap::new(),
    };
    sort_universal_providers(&mut providers);
    Ok(providers)
}

fn write_universal_providers(
    conn: &Connection,
    providers: &IndexMap<String, UniversalProvider>,
) -> Result<(), AppError> {
    let json = to_json_string(providers)?;
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES (?, ?)",
        [UNIVERSAL_PROVIDERS_KEY, &json],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

impl Database {
    /// 获取所有统一供应商（按 sort_index、created_at、id 排序）
    pub fn get_all_universal_providers(
        &self,
    ) -> Result<IndexMap<String, UniversalProvider>, AppError> {
        let conn = lock_conn!(self.conn);
        read_universal_providers(&conn)
    }

    /// 获取单个统一供应商
    pub fn get_universal_provider(&self, id: &str) -> Result<Option<UniversalProvider>, AppError> {
        let providers = self.get_all_universal_providers()?;
        Ok(providers.get(id).cloned())
    }

    /// 保存统一供应商（添加或更新）。读改写在同一把连接锁内完成。
    pub fn save_universal_provider(&self, provider: &UniversalProvider) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let mut providers = read_universal_providers(&conn)?;
        providers.insert(provider.id.clone(), provider.clone());
        sort_universal_providers(&mut providers);
        write_universal_providers(&conn, &providers)
    }

    /// 删除统一供应商。读改写在同一把连接锁内完成。
    pub fn delete_universal_provider(&self, id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let mut providers = read_universal_providers(&conn)?;
        let existed = providers.shift_remove(id).is_some();
        if existed {
            write_universal_providers(&conn, &providers)?;
        }
        Ok(existed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn provider(id: &str, sort_index: Option<usize>, created_at: Option<i64>) -> UniversalProvider {
        let mut provider = UniversalProvider::new(
            id.to_string(),
            format!("Provider {id}"),
            "custom".to_string(),
            "https://example.com".to_string(),
            "sk-test".to_string(),
        );
        provider.sort_index = sort_index;
        provider.created_at = created_at;
        provider
    }

    fn ids(db: &Database) -> Vec<String> {
        db.get_all_universal_providers()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    }

    #[test]
    fn providers_come_back_in_sort_index_then_created_at_order() {
        let db = Database::memory().unwrap();
        for p in [
            provider("late-unsorted", None, Some(30)),
            provider("second", Some(1), Some(50)),
            provider("early-unsorted", None, Some(10)),
            provider("first", Some(0), Some(90)),
            provider("tie-b", None, Some(20)),
            provider("tie-a", None, Some(20)),
            provider("no-time", None, None),
        ] {
            db.save_universal_provider(&p).unwrap();
        }

        let expected = [
            "first",
            "second",
            "no-time",
            "early-unsorted",
            "tie-a",
            "tie-b",
            "late-unsorted",
        ];
        for _ in 0..5 {
            assert_eq!(ids(&db), expected);
        }
        assert!(db.delete_universal_provider("tie-a").unwrap());
        assert_eq!(
            ids(&db),
            [
                "first",
                "second",
                "no-time",
                "early-unsorted",
                "tie-b",
                "late-unsorted"
            ]
        );
    }

    #[test]
    fn an_unreadable_stored_list_makes_save_and_delete_fail_without_overwriting_it() {
        let db = Database::memory().unwrap();
        let stored = || -> rusqlite::types::Value {
            db.conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT value FROM settings WHERE key = ?",
                    [UNIVERSAL_PROVIDERS_KEY],
                    |row| row.get(0),
                )
                .unwrap()
        };

        for bad in ["X'00FF'", "'not json'"] {
            db.conn
                .lock()
                .unwrap()
                .execute(
                    &format!(
                        "INSERT OR REPLACE INTO settings (key, value) VALUES ('{UNIVERSAL_PROVIDERS_KEY}', {bad})"
                    ),
                    [],
                )
                .unwrap();
            let before = stored();

            assert!(db.get_all_universal_providers().is_err(), "{bad}");
            assert!(
                db.save_universal_provider(&provider("new", None, Some(1)))
                    .is_err(),
                "{bad}"
            );
            assert!(db.delete_universal_provider("new").is_err(), "{bad}");
            assert_eq!(stored(), before, "{bad}: the stored list was overwritten");
        }
    }

    #[test]
    fn concurrent_saves_keep_every_provider() {
        let db = Arc::new(Database::memory().unwrap());
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let db = db.clone();
                std::thread::spawn(move || {
                    db.save_universal_provider(&provider(&format!("p{i}"), Some(i), Some(1)))
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap().unwrap();
        }
        assert_eq!(
            ids(&db),
            (0..8).map(|i| format!("p{i}")).collect::<Vec<_>>()
        );
    }
}
