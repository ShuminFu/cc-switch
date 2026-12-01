//! 统一供应商 (Universal Provider) DAO
//!
//! 提供统一供应商的 CRUD 操作。
//!
//! FEAT-12：开启系统钥匙串存储后，`apiKey` 以 `secret://universal/<id>/apiKey`
//! 引用保存，读取时在这里解析。

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::provider::UniversalProvider;
use crate::services::secret_store::{ref_base, KIND_UNIVERSAL};
use std::collections::HashMap;

/// 统一供应商的 Settings Key
const UNIVERSAL_PROVIDERS_KEY: &str = "universal_providers";

impl Database {
    /// 获取所有统一供应商
    pub fn get_all_universal_providers(
        &self,
    ) -> Result<HashMap<String, UniversalProvider>, AppError> {
        let conn = lock_conn!(self.conn);

        let mut stmt = conn
            .prepare("SELECT value FROM settings WHERE key = ?")
            .map_err(|e| AppError::Database(e.to_string()))?;

        let result: Option<String> = stmt
            .query_row([UNIVERSAL_PROVIDERS_KEY], |row| row.get(0))
            .ok();

        drop(stmt);
        drop(conn);

        match result {
            Some(json) => {
                let mut value: serde_json::Value = serde_json::from_str(&json)
                    .map_err(|e| AppError::Database(format!("解析统一供应商数据失败: {e}")))?;
                // 释放数据库锁后再解析钥匙串引用（FEAT-12）
                self.secrets.resolve_value(&mut value);
                serde_json::from_value(value)
                    .map_err(|e| AppError::Database(format!("解析统一供应商数据失败: {e}")))
            }
            None => Ok(HashMap::new()),
        }
    }

    /// 获取单个统一供应商
    pub fn get_universal_provider(&self, id: &str) -> Result<Option<UniversalProvider>, AppError> {
        let providers = self.get_all_universal_providers()?;
        Ok(providers.get(id).cloned())
    }

    /// 保存统一供应商（添加或更新）
    pub fn save_universal_provider(&self, provider: &UniversalProvider) -> Result<(), AppError> {
        let mut providers = self.get_all_universal_providers()?;
        providers.insert(provider.id.clone(), provider.clone());
        self.save_all_universal_providers(&providers)
    }

    /// 删除统一供应商
    pub fn delete_universal_provider(&self, id: &str) -> Result<bool, AppError> {
        let mut providers = self.get_all_universal_providers()?;
        let existed = providers.remove(id).is_some();
        if existed {
            self.save_all_universal_providers(&providers)?;
        }
        Ok(existed)
    }

    /// 保存所有统一供应商（内部方法）
    fn save_all_universal_providers(
        &self,
        providers: &HashMap<String, UniversalProvider>,
    ) -> Result<(), AppError> {
        let value = serde_json::to_value(providers)
            .map_err(|e| AppError::Config(format!("JSON serialization failed: {e}")))?;
        // 开启钥匙串存储时先把密钥写入钥匙串（在拿数据库锁之前，FEAT-12）
        let base = ref_base(KIND_UNIVERSAL, &[]);
        let json = self.encode_secret_json(&base, &value)?;

        let conn = lock_conn!(self.conn);
        let old: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                [UNIVERSAL_PROVIDERS_KEY],
                |row| row.get(0),
            )
            .ok()
            .flatten();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?, ?)",
            [UNIVERSAL_PROVIDERS_KEY, &json],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        drop(conn);
        // 被删除的统一供应商不再引用的钥匙串条目一并清理
        self.forget_dropped_secrets(&base, old.as_deref(), Some(&json));

        Ok(())
    }
}
