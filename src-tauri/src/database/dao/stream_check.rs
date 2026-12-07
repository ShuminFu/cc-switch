//! 流式健康检查日志 DAO

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::stream_check::{StreamCheckConfig, StreamCheckLogEntry, StreamCheckResult};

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

    /// 每个供应商最近一次的连通性检查记录（限定 `app_type`）。
    ///
    /// 同一 `tested_at` 的并列按自增 id 取最新；走
    /// `idx_stream_check_logs_provider (app_type, provider_id, tested_at DESC)` 索引。
    pub fn get_latest_stream_checks(
        &self,
        app_type: &str,
    ) -> Result<Vec<StreamCheckLogEntry>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT l.provider_id, l.status, l.success, l.message,
                        l.response_time_ms, l.http_status, l.tested_at
                 FROM stream_check_logs l
                 WHERE l.app_type = ?1
                   AND l.id = (
                     SELECT s.id FROM stream_check_logs s
                     WHERE s.app_type = l.app_type AND s.provider_id = l.provider_id
                     ORDER BY s.tested_at DESC, s.id DESC
                     LIMIT 1
                   )
                 ORDER BY l.provider_id",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        let rows = stmt
            .query_map([app_type], |row| {
                let response_time_ms: Option<i64> = row.get(4)?;
                let http_status: Option<i64> = row.get(5)?;
                Ok(StreamCheckLogEntry {
                    provider_id: row.get(0)?,
                    status: row.get(1)?,
                    success: row.get(2)?,
                    message: row.get(3)?,
                    response_time_ms: response_time_ms.and_then(|v| u64::try_from(v).ok()),
                    http_status: http_status.and_then(|v| u16::try_from(v).ok()),
                    tested_at: row.get(6)?,
                })
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))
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
    use crate::services::stream_check::{HealthStatus, StreamCheckConfig, StreamCheckResult};

    fn check_result(status: HealthStatus, tested_at: i64, message: &str) -> StreamCheckResult {
        let success = status != HealthStatus::Failed;
        StreamCheckResult {
            status,
            success,
            message: message.to_string(),
            response_time_ms: if success { Some(230) } else { None },
            http_status: if success { Some(200) } else { None },
            model_used: String::new(),
            tested_at,
            retry_count: 0,
            error_category: None,
        }
    }

    #[test]
    fn latest_stream_checks_returns_newest_row_per_provider() -> Result<(), AppError> {
        let db = Database::memory()?;
        // p1: an older row, then two rows with the same tested_at (tie broken by id)
        db.save_stream_check_log(
            "p1",
            "One",
            "claude",
            &check_result(HealthStatus::Operational, 100, "Reachable"),
        )?;
        db.save_stream_check_log(
            "p1",
            "One",
            "claude",
            &check_result(HealthStatus::Degraded, 200, "Reachable"),
        )?;
        db.save_stream_check_log(
            "p1",
            "One",
            "claude",
            &check_result(HealthStatus::Failed, 200, "Request timeout"),
        )?;
        db.save_stream_check_log(
            "p2",
            "Two",
            "claude",
            &check_result(HealthStatus::Operational, 150, "Reachable"),
        )?;

        let latest = db.get_latest_stream_checks("claude")?;
        assert_eq!(latest.len(), 2);

        let p1 = &latest[0];
        assert_eq!(p1.provider_id, "p1");
        assert_eq!(p1.status, "failed");
        assert!(!p1.success);
        assert_eq!(p1.message, "Request timeout");
        assert_eq!(p1.response_time_ms, None);
        assert_eq!(p1.http_status, None);
        assert_eq!(p1.tested_at, 200);

        let p2 = &latest[1];
        assert_eq!(p2.provider_id, "p2");
        assert_eq!(p2.status, "operational");
        assert!(p2.success);
        assert_eq!(p2.response_time_ms, Some(230));
        assert_eq!(p2.http_status, Some(200));
        assert_eq!(p2.tested_at, 150);
        Ok(())
    }

    #[test]
    fn latest_stream_checks_is_scoped_by_app_type() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.save_stream_check_log(
            "shared",
            "Shared",
            "claude",
            &check_result(HealthStatus::Operational, 100, "Reachable"),
        )?;
        // A newer row for the same provider id under another app must not leak in.
        db.save_stream_check_log(
            "shared",
            "Shared",
            "codex",
            &check_result(HealthStatus::Failed, 300, "Connection failed"),
        )?;

        let claude = db.get_latest_stream_checks("claude")?;
        assert_eq!(claude.len(), 1);
        assert_eq!(claude[0].status, "operational");
        assert_eq!(claude[0].tested_at, 100);

        let codex = db.get_latest_stream_checks("codex")?;
        assert_eq!(codex.len(), 1);
        assert_eq!(codex[0].status, "failed");

        assert!(db.get_latest_stream_checks("gemini")?.is_empty());
        Ok(())
    }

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
