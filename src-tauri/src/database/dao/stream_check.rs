//! 流式健康检查日志 DAO

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::stream_check::StreamCheckConfig;

impl Database {
    /// 获取流式检查配置（缺字段用默认值补齐，越界值夹到安全范围）
    pub fn get_stream_check_config(&self) -> Result<StreamCheckConfig, AppError> {
        match self.get_setting("stream_check_config")? {
            Some(json) => serde_json::from_str::<StreamCheckConfig>(&json)
                .map(|config| config.sanitized())
                .map_err(|e| AppError::Message(format!("解析配置失败: {e}"))),
            None => Ok(StreamCheckConfig::default()),
        }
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

    /// 保存流式检查配置
    pub fn save_stream_check_config(&self, config: &StreamCheckConfig) -> Result<(), AppError> {
        let json = serde_json::to_string(&config.sanitized())
            .map_err(|e| AppError::Message(format!("序列化配置失败: {e}")))?;
        self.set_setting("stream_check_config", &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load_clamp_out_of_range_values() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.save_stream_check_config(&StreamCheckConfig {
            timeout_secs: 0,
            max_retries: 50,
            degraded_threshold_ms: 0,
        })?;
        let loaded = db.get_stream_check_config()?;
        assert_eq!(loaded.timeout_secs, 2);
        assert_eq!(loaded.max_retries, 5);
        assert_eq!(loaded.degraded_threshold_ms, 1000);

        // Legacy/hand-edited JSON: out of range and missing fields.
        db.set_setting("stream_check_config", r#"{"timeoutSecs": 0}"#)?;
        let loaded = db.get_stream_check_config()?;
        assert_eq!(loaded.timeout_secs, 2);
        assert_eq!(loaded.max_retries, StreamCheckConfig::default().max_retries);
        Ok(())
    }
}
