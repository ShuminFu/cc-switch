//! 流式健康检查日志 DAO

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::stream_check::{StreamCheckConfig, StreamCheckResult};

impl Database {
    /// 保存流式检查日志
    pub fn save_stream_check_log(
        &self,
        provider_id: &str,
        provider_name: &str,
        app_type: &str,
        result: &StreamCheckResult,
    ) -> Result<i64, AppError> {
        let conn = lock_conn!(self.conn);

        conn.execute(
            "INSERT INTO stream_check_logs 
             (provider_id, provider_name, app_type, status, success, message, 
              response_time_ms, http_status, model_used, retry_count, tested_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            rusqlite::params![
                provider_id,
                provider_name,
                app_type,
                format!("{:?}", result.status).to_lowercase(),
                result.success,
                result.message,
                result.response_time_ms.map(|t| t as i64),
                result.http_status.map(|s| s as i64),
                result.model_used,
                result.retry_count as i64,
                result.tested_at,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(conn.last_insert_rowid())
    }

    /// 获取流式检查配置
    ///
    /// 唯一读取口：返回值总是夹到允许范围内（兼容旧版本存下的越界值）；
    /// 存储的 JSON 损坏时记录警告并回退默认值，而不是让检查命令整体失败。
    pub fn get_stream_check_config(&self) -> Result<StreamCheckConfig, AppError> {
        let config = match self.get_setting("stream_check_config")? {
            Some(json) => match serde_json::from_str::<StreamCheckConfig>(&json) {
                Ok(config) => config,
                Err(e) => {
                    log::warn!("Invalid stored stream_check_config, falling back to defaults: {e}");
                    StreamCheckConfig::default()
                }
            },
            None => StreamCheckConfig::default(),
        };
        Ok(config.sanitized())
    }

    /// Delete stream check logs older than `retain_days` days.
    /// Returns the number of deleted rows.
    pub fn cleanup_old_stream_check_logs(&self, retain_days: i64) -> Result<u64, AppError> {
        let cutoff = chrono::Utc::now().timestamp() - retain_days * 86400;
        let conn = lock_conn!(self.conn);
        let deleted = conn
            .execute(
                "DELETE FROM stream_check_logs WHERE tested_at < ?1",
                [cutoff],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if deleted > 0 {
            log::info!("Cleaned up {deleted} stream_check_logs older than {retain_days} days");
        }
        Ok(deleted as u64)
    }

    /// 保存流式检查配置（持久化前先夹到允许范围内）
    pub fn save_stream_check_config(&self, config: &StreamCheckConfig) -> Result<(), AppError> {
        let json = serde_json::to_string(&config.clone().sanitized())
            .map_err(|e| AppError::Message(format!("序列化配置失败: {e}")))?;
        self.set_setting("stream_check_config", &json)
    }
}

#[cfg(test)]
mod tests {
    use crate::database::Database;
    use crate::error::AppError;
    use crate::services::stream_check::StreamCheckConfig;

    #[test]
    fn dao_get_returns_default_on_corrupt_json() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.set_setting("stream_check_config", "{")?;
        assert_eq!(db.get_stream_check_config()?, StreamCheckConfig::default());
        Ok(())
    }

    #[test]
    fn dao_get_sanitizes_stored_values() -> Result<(), AppError> {
        let db = Database::memory()?;
        // 旧版本未校验就写入的越界值
        db.set_setting(
            "stream_check_config",
            r#"{"timeoutSecs":0,"maxRetries":1000,"degradedThresholdMs":0}"#,
        )?;
        let config = db.get_stream_check_config()?;
        assert_eq!(config.timeout_secs, 2);
        assert_eq!(config.max_retries, 5);
        assert_eq!(config.degraded_threshold_ms, 1000);
        Ok(())
    }

    #[test]
    fn dao_get_defaults_when_missing() -> Result<(), AppError> {
        let db = Database::memory()?;
        assert_eq!(db.get_stream_check_config()?, StreamCheckConfig::default());
        Ok(())
    }

    #[test]
    fn dao_save_persists_clamped_values() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.save_stream_check_config(&StreamCheckConfig {
            timeout_secs: 0,
            max_retries: 1000,
            degraded_threshold_ms: 0,
        })?;

        let raw = db
            .get_setting("stream_check_config")?
            .expect("config persisted");
        let stored: serde_json::Value = serde_json::from_str(&raw).expect("valid json");
        assert_eq!(
            stored,
            serde_json::json!({
                "timeoutSecs": 2,
                "maxRetries": 5,
                "degradedThresholdMs": 1000,
            })
        );
        Ok(())
    }

    #[test]
    fn dao_save_keeps_in_range_values() -> Result<(), AppError> {
        let db = Database::memory()?;
        let config = StreamCheckConfig {
            timeout_secs: 15,
            max_retries: 2,
            degraded_threshold_ms: 4000,
        };
        db.save_stream_check_config(&config)?;
        assert_eq!(db.get_stream_check_config()?, config);
        Ok(())
    }
}
