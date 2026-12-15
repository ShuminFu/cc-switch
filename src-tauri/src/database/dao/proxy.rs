//! 代理功能数据访问层
//!
//! 处理代理配置、Provider健康状态和使用统计的数据库操作

use std::str::FromStr;

use crate::error::AppError;
use crate::proxy::types::*;
use crate::secrets::provider_vault;
use rust_decimal::Decimal;
use serde_json::Value;

use super::super::{lock_conn, Database};

pub(crate) const PRICING_SOURCE_RESPONSE: &str = "response";
pub(crate) const PRICING_SOURCE_REQUEST: &str = "request";

/// Settings key holding the per-install access token for the local proxy listener.
pub(crate) const PROXY_ACCESS_TOKEN_SETTING_KEY: &str = "proxy_access_token";

/// Device-local switch: local (loopback) clients need the access token too
/// (CCS-048). Off by default.
pub(crate) const PROXY_REQUIRE_LOCAL_TOKEN_SETTING_KEY: &str = "proxy_require_local_token";

/// Settings key the cray branch used for its proxy client token. Read once so a
/// token a client was already configured with keeps working after the guards
/// are unified (CCS-029); never written by this tree.
pub(crate) const LEGACY_PROXY_CLIENT_TOKEN_SETTING_KEY: &str = "proxy_client_token";

/// Generate a fresh random proxy access token (~244 bits of entropy).
fn generate_proxy_access_token() -> String {
    format!(
        "ccsp-{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

pub(crate) fn validate_cost_multiplier(value: &str) -> Result<Decimal, AppError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(AppError::localized(
            "error.multiplierEmpty",
            "倍率不能为空",
            "Multiplier cannot be empty",
        ));
    }
    let parsed = Decimal::from_str(trimmed).map_err(|e| {
        AppError::localized(
            "error.invalidMultiplier",
            format!("无效倍率: {value} - {e}"),
            format!("Invalid multiplier: {value} - {e}"),
        )
    })?;
    if parsed < Decimal::ZERO {
        return Err(AppError::localized(
            "error.invalidMultiplier",
            format!("无效倍率: {value} - 倍率不能为负数"),
            format!("Invalid multiplier: {value} - multiplier cannot be negative"),
        ));
    }
    Ok(parsed)
}

pub(crate) fn validate_pricing_source(value: &str) -> Result<&str, AppError> {
    let trimmed = value.trim();
    if trimmed == PRICING_SOURCE_RESPONSE || trimmed == PRICING_SOURCE_REQUEST {
        Ok(trimmed)
    } else {
        Err(AppError::localized(
            "error.invalidPricingMode",
            format!("无效计费模式: {value}"),
            format!("Invalid pricing mode: {value}"),
        ))
    }
}

impl Database {
    // ==================== Proxy Access Token ====================

    /// Return the persisted proxy access token, creating and storing a random one on first use.
    ///
    /// The token is required by the proxy listener for requests that do not come from the
    /// local machine (non-loopback binds) or that carry a non-local `Host` header.
    /// `INSERT OR IGNORE` + re-read keeps concurrent first calls converging on one token.
    pub fn get_or_create_proxy_access_token(&self) -> Result<String, AppError> {
        if let Some(token) = self.get_setting(PROXY_ACCESS_TOKEN_SETTING_KEY)? {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }

        // Adopt a token from the legacy cray key before minting a new one, so
        // clients configured with it keep working (CCS-029).
        let candidate = self
            .get_setting(LEGACY_PROXY_CLIENT_TOKEN_SETTING_KEY)?
            .map(|legacy| legacy.trim().to_string())
            .filter(|legacy| !legacy.is_empty())
            .unwrap_or_else(generate_proxy_access_token);
        {
            let conn = lock_conn!(self.conn);
            // Replace an empty/whitespace value, keep any non-empty token written concurrently.
            conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value
                 WHERE trim(settings.value) = ''",
                rusqlite::params![PROXY_ACCESS_TOKEN_SETTING_KEY, candidate],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }

        match self.get_setting(PROXY_ACCESS_TOKEN_SETTING_KEY)? {
            Some(token) if !token.trim().is_empty() => Ok(token.trim().to_string()),
            _ => Err(AppError::Database(
                "failed to persist proxy access token".to_string(),
            )),
        }
    }

    /// Replace the proxy access token with a fresh random one and return it
    /// (P2-03). The running listener must be told separately
    /// (`ProxyService::regenerate_access_token` does both).
    pub fn regenerate_proxy_access_token(&self) -> Result<String, AppError> {
        let token = generate_proxy_access_token();
        self.set_setting(PROXY_ACCESS_TOKEN_SETTING_KEY, &token)?;
        Ok(token)
    }

    /// Strict mode: local clients need the access token too (CCS-048).
    pub fn get_proxy_require_local_token(&self) -> Result<bool, AppError> {
        Ok(self
            .get_setting(PROXY_REQUIRE_LOCAL_TOKEN_SETTING_KEY)?
            .is_some_and(|value| value.trim() == "true"))
    }

    pub fn set_proxy_require_local_token(&self, required: bool) -> Result<(), AppError> {
        self.set_setting(
            PROXY_REQUIRE_LOCAL_TOKEN_SETTING_KEY,
            if required { "true" } else { "false" },
        )
    }

    // ==================== Global Proxy Config ====================

    /// 获取全局代理配置（统一字段）
    ///
    /// 从 claude 行读取（三行镜像一致）
    pub async fn get_global_proxy_config(&self) -> Result<GlobalProxyConfig, AppError> {
        // 使用 block 限制 conn 的作用域，避免跨 await 持有锁
        let result = {
            let conn = lock_conn!(self.conn);
            conn.query_row(
                "SELECT proxy_enabled, listen_address, listen_port, enable_logging
                 FROM proxy_config WHERE app_type = 'claude'",
                [],
                |row| {
                    Ok(GlobalProxyConfig {
                        proxy_enabled: row.get::<_, i32>(0)? != 0,
                        listen_address: row.get(1)?,
                        listen_port: row.get::<_, i32>(2)? as u16,
                        enable_logging: row.get::<_, i32>(3)? != 0,
                        access_token: None,
                        require_local_token: false,
                    })
                },
            )
        };
        // conn 已在 block 结束时释放

        let mut config = match result {
            Ok(config) => config,
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                // 如果不存在，创建默认配置
                self.init_proxy_config_rows().await?;
                GlobalProxyConfig {
                    proxy_enabled: false,
                    listen_address: "127.0.0.1".to_string(),
                    listen_port: 15721,
                    enable_logging: true,
                    access_token: None,
                    require_local_token: false,
                }
            }
            Err(e) => return Err(AppError::Database(e.to_string())),
        };

        // Expose the access token to the app UI so it can be shown next to the
        // non-loopback warning. A failure here must not break the proxy settings page.
        match self.get_or_create_proxy_access_token() {
            Ok(token) => config.access_token = Some(token),
            Err(e) => log::warn!("failed to load proxy access token: {e}"),
        }
        config.require_local_token = self.get_proxy_require_local_token()?;
        Ok(config)
    }

    /// 更新全局代理配置（镜像写三行）
    pub async fn update_global_proxy_config(
        &self,
        config: GlobalProxyConfig,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);

        conn.execute(
            "UPDATE proxy_config SET
                proxy_enabled = ?1,
                listen_address = ?2,
                listen_port = ?3,
                enable_logging = ?4,
                updated_at = datetime('now')",
            rusqlite::params![
                if config.proxy_enabled { 1 } else { 0 },
                config.listen_address,
                config.listen_port as i32,
                if config.enable_logging { 1 } else { 0 },
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }

    /// 获取默认成本倍率
    pub(crate) fn get_default_cost_multiplier_blocking(
        &self,
        app_type: &str,
    ) -> Result<String, AppError> {
        let result = {
            let conn = lock_conn!(self.conn);
            conn.query_row(
                "SELECT default_cost_multiplier FROM proxy_config WHERE app_type = ?1",
                [app_type],
                |row| row.get(0),
            )
        };

        match result {
            Ok(value) => Ok(value),
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                self.init_proxy_config_rows_blocking()?;
                Ok("1".to_string())
            }
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 获取默认成本倍率
    pub async fn get_default_cost_multiplier(&self, app_type: &str) -> Result<String, AppError> {
        self.get_default_cost_multiplier_blocking(app_type)
    }

    /// 设置默认成本倍率
    pub async fn set_default_cost_multiplier(
        &self,
        app_type: &str,
        value: &str,
    ) -> Result<(), AppError> {
        validate_cost_multiplier(value)?;
        let trimmed = value.trim();

        // 确保行存在
        self.ensure_proxy_config_row_exists(app_type)?;

        let conn = lock_conn!(self.conn);
        conn.execute(
            "UPDATE proxy_config SET
                default_cost_multiplier = ?2,
                updated_at = datetime('now')
             WHERE app_type = ?1",
            rusqlite::params![app_type, trimmed],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }

    /// 获取计费模式来源
    pub(crate) fn get_pricing_model_source_blocking(
        &self,
        app_type: &str,
    ) -> Result<String, AppError> {
        let result = {
            let conn = lock_conn!(self.conn);
            conn.query_row(
                "SELECT pricing_model_source FROM proxy_config WHERE app_type = ?1",
                [app_type],
                |row| row.get(0),
            )
        };

        match result {
            Ok(value) => Ok(value),
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                self.init_proxy_config_rows_blocking()?;
                Ok(PRICING_SOURCE_RESPONSE.to_string())
            }
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 获取计费模式来源
    pub async fn get_pricing_model_source(&self, app_type: &str) -> Result<String, AppError> {
        self.get_pricing_model_source_blocking(app_type)
    }

    /// 设置计费模式来源
    pub async fn set_pricing_model_source(
        &self,
        app_type: &str,
        value: &str,
    ) -> Result<(), AppError> {
        let trimmed = validate_pricing_source(value)?;

        // 确保行存在
        self.ensure_proxy_config_row_exists(app_type)?;

        let conn = lock_conn!(self.conn);
        conn.execute(
            "UPDATE proxy_config SET
                pricing_model_source = ?2,
                updated_at = datetime('now')
             WHERE app_type = ?1",
            rusqlite::params![app_type, trimmed],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }

    /// 获取应用级代理配置
    pub(crate) fn get_proxy_config_for_app_blocking(
        &self,
        app_type: &str,
    ) -> Result<AppProxyConfig, AppError> {
        // 使用 block 限制 conn 的作用域，避免跨 await 持有锁
        let app_type_owned = app_type.to_string();
        let result = {
            let conn = lock_conn!(self.conn);
            // PERF-31: cached statement (no re-parse/plan per call).
            let mut stmt = conn
                .prepare_cached(
                    "SELECT app_type, enabled, auto_failover_enabled,
                        max_retries, streaming_first_byte_timeout, streaming_idle_timeout, non_streaming_timeout,
                        circuit_failure_threshold, circuit_success_threshold, circuit_timeout_seconds,
                        circuit_error_rate_threshold, circuit_min_requests
                 FROM proxy_config WHERE app_type = ?1",
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            stmt.query_row([app_type], |row| {
                Ok(AppProxyConfig {
                    app_type: row.get(0)?,
                    enabled: row.get::<_, i32>(1)? != 0,
                    auto_failover_enabled: row.get::<_, i32>(2)? != 0,
                    max_retries: row.get::<_, i32>(3)? as u32,
                    streaming_first_byte_timeout: row.get::<_, i32>(4)? as u32,
                    streaming_idle_timeout: row.get::<_, i32>(5)? as u32,
                    non_streaming_timeout: row.get::<_, i32>(6)? as u32,
                    circuit_failure_threshold: row.get::<_, i32>(7)? as u32,
                    circuit_success_threshold: row.get::<_, i32>(8)? as u32,
                    circuit_timeout_seconds: row.get::<_, i32>(9)? as u32,
                    circuit_error_rate_threshold: row.get(10)?,
                    circuit_min_requests: row.get::<_, i32>(11)? as u32,
                })
            })
        };
        // conn 已在 block 结束时释放

        match result {
            Ok(config) => Ok(config),
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                // 如果不存在，创建默认配置（DB-18: 与 seed 相同的按应用默认值）
                self.init_proxy_config_rows_blocking()?;
                let (
                    retries,
                    first_byte,
                    idle,
                    non_streaming,
                    cb_fail,
                    cb_ok,
                    cb_timeout,
                    cb_rate,
                    cb_min,
                ) = crate::database::schema::proxy_config_defaults(&app_type_owned);
                Ok(AppProxyConfig {
                    app_type: app_type_owned,
                    enabled: false,
                    auto_failover_enabled: false,
                    max_retries: retries as u32,
                    streaming_first_byte_timeout: first_byte as u32,
                    streaming_idle_timeout: idle as u32,
                    non_streaming_timeout: non_streaming as u32,
                    circuit_failure_threshold: cb_fail as u32,
                    circuit_success_threshold: cb_ok as u32,
                    circuit_timeout_seconds: cb_timeout as u32,
                    circuit_error_rate_threshold: cb_rate,
                    circuit_min_requests: cb_min as u32,
                })
            }
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 获取应用级代理配置
    pub async fn get_proxy_config_for_app(
        &self,
        app_type: &str,
    ) -> Result<AppProxyConfig, AppError> {
        self.get_proxy_config_for_app_blocking(app_type)
    }

    /// 更新应用级代理配置
    pub async fn update_proxy_config_for_app(
        &self,
        config: AppProxyConfig,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);

        conn.execute(
            "UPDATE proxy_config SET
                enabled = ?2,
                auto_failover_enabled = ?3,
                max_retries = ?4,
                streaming_first_byte_timeout = ?5,
                streaming_idle_timeout = ?6,
                non_streaming_timeout = ?7,
                circuit_failure_threshold = ?8,
                circuit_success_threshold = ?9,
                circuit_timeout_seconds = ?10,
                circuit_error_rate_threshold = ?11,
                circuit_min_requests = ?12,
                updated_at = datetime('now')
             WHERE app_type = ?1",
            rusqlite::params![
                config.app_type,
                if config.enabled { 1 } else { 0 },
                if config.auto_failover_enabled { 1 } else { 0 },
                config.max_retries as i32,
                config.streaming_first_byte_timeout as i32,
                config.streaming_idle_timeout as i32,
                config.non_streaming_timeout as i32,
                config.circuit_failure_threshold as i32,
                config.circuit_success_threshold as i32,
                config.circuit_timeout_seconds as i32,
                config.circuit_error_rate_threshold,
                config.circuit_min_requests as i32,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }

    /// Set only the takeover flag (`enabled`) of one app (CCS-053/CCS-072).
    /// A single-column UPDATE, so a concurrent tunables or failover write is
    /// never undone by a stale whole-row copy.
    pub async fn set_app_takeover_flag(
        &self,
        app_type: &str,
        enabled: bool,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "UPDATE proxy_config SET enabled = ?2, updated_at = datetime('now') WHERE app_type = ?1",
            rusqlite::params![app_type, if enabled { 1 } else { 0 }],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// Set only the auto-failover flag of one app (CCS-072): the failover
    /// toggle no longer writes back a whole row read before an awaited switch.
    pub async fn set_auto_failover_flag(
        &self,
        app_type: &str,
        enabled: bool,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "UPDATE proxy_config SET auto_failover_enabled = ?2, updated_at = datetime('now') WHERE app_type = ?1",
            rusqlite::params![app_type, if enabled { 1 } else { 0 }],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// Save an app's tunables (retries, timeouts, circuit breaker) without
    /// touching `enabled` or `auto_failover_enabled` (B1-13 / CCS-072). Those
    /// flags have their own commands; a settings form carries a possibly stale
    /// copy of them.
    pub async fn update_proxy_tunables_for_app(
        &self,
        config: &AppProxyConfig,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "UPDATE proxy_config SET
                max_retries = ?2,
                streaming_first_byte_timeout = ?3,
                streaming_idle_timeout = ?4,
                non_streaming_timeout = ?5,
                circuit_failure_threshold = ?6,
                circuit_success_threshold = ?7,
                circuit_timeout_seconds = ?8,
                circuit_error_rate_threshold = ?9,
                circuit_min_requests = ?10,
                updated_at = datetime('now')
             WHERE app_type = ?1",
            rusqlite::params![
                config.app_type,
                config.max_retries as i32,
                config.streaming_first_byte_timeout as i32,
                config.streaming_idle_timeout as i32,
                config.non_streaming_timeout as i32,
                config.circuit_failure_threshold as i32,
                config.circuit_success_threshold as i32,
                config.circuit_timeout_seconds as i32,
                config.circuit_error_rate_threshold,
                config.circuit_min_requests as i32,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 确保指定 app_type 的 proxy_config 行存在（同步版本，用于 set_* 函数）
    ///
    /// 使用与 schema.rs seed 相同的 per-app 默认值
    fn ensure_proxy_config_row_exists(&self, app_type: &str) -> Result<(), AppError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::Lock(e.to_string()))?;
        // DB-18: same per-app defaults as the schema seeder, for any app type.
        Database::ensure_proxy_config_row_on_conn(&conn, app_type)
    }

    /// 初始化 proxy_config 表的默认行（与 schema.rs seed 共用同一份默认值）
    fn init_proxy_config_rows_blocking(&self) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        Database::seed_default_proxy_config_rows(&conn)
    }

    async fn init_proxy_config_rows(&self) -> Result<(), AppError> {
        self.init_proxy_config_rows_blocking()
    }

    // ==================== Legacy Proxy Config (兼容旧代码) ====================

    /// 获取代理配置（兼容旧接口，返回 claude 行的配置）
    pub async fn get_proxy_config(&self) -> Result<ProxyConfig, AppError> {
        // 使用 block 限制 conn 的作用域，避免跨 await 持有锁
        let result = {
            let conn = lock_conn!(self.conn);
            conn.query_row(
                "SELECT listen_address, listen_port, enable_logging
                 FROM proxy_config WHERE app_type = 'claude'",
                [],
                |row| {
                    Ok(ProxyConfig {
                        listen_address: row.get(0)?,
                        listen_port: row.get::<_, i32>(1)? as u16,
                        enable_logging: row.get::<_, i32>(2)? != 0,
                        live_takeover_active: false, // 废弃字段
                    })
                },
            )
        };
        // conn 已在 block 结束时释放

        match result {
            Ok(config) => Ok(config),
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                // 如果不存在，初始化默认配置
                self.init_proxy_config_rows().await?;
                Ok(ProxyConfig::default())
            }
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 更新代理配置（兼容旧接口）。
    ///
    /// DB-37 / PROXY-29: only the truly global mirror columns
    /// (`listen_address`, `listen_port`, `enable_logging`) are written to every
    /// app row. Retries and timeouts are per-app (`update_proxy_config_for_app`)
    /// and are never touched by a global save.
    pub async fn update_proxy_config(&self, config: ProxyConfig) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;

        tx.execute(
            "UPDATE proxy_config SET
                listen_address = ?1,
                listen_port = ?2,
                enable_logging = ?3,
                updated_at = datetime('now')",
            rusqlite::params![
                config.listen_address,
                config.listen_port as i32,
                if config.enable_logging { 1 } else { 0 },
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }

    /// 设置 Live 接管状态（兼容旧版本，更新 enabled 字段）
    pub async fn set_live_takeover_active(&self, _active: bool) -> Result<(), AppError> {
        // 不再使用此字段，由 enabled 字段替代
        // 保留空实现以兼容旧代码
        Ok(())
    }

    /// 检查是否处于 Live 接管模式
    ///
    /// 检查是否有任一 app 的 enabled = true
    pub async fn is_live_takeover_active(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM proxy_config WHERE enabled = 1",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(count > 0)
    }

    /// 同步版本：检查是否有任一 app 的 enabled = true
    ///
    /// 用于 `ProfileService::apply` 等 sync 路径判断是否需要停止代理服务。
    pub fn is_live_takeover_active_sync(&self) -> bool {
        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => return false,
        };
        conn.query_row(
            "SELECT COUNT(*) FROM proxy_config WHERE enabled = 1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap_or(0)
            > 0
    }

    // ==================== Provider Health ====================

    /// 获取Provider健康状态
    pub async fn get_provider_health(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<ProviderHealth, AppError> {
        let result = {
            let conn = lock_conn!(self.conn);

            conn.query_row(
                "SELECT provider_id, app_type, is_healthy, consecutive_failures,
                        last_success_at, last_failure_at, last_error, updated_at
                 FROM provider_health
                 WHERE provider_id = ?1 AND app_type = ?2",
                rusqlite::params![provider_id, app_type],
                |row| {
                    Ok(ProviderHealth {
                        provider_id: row.get(0)?,
                        app_type: row.get(1)?,
                        is_healthy: row.get::<_, i64>(2)? != 0,
                        consecutive_failures: row.get::<_, i64>(3)? as u32,
                        last_success_at: row.get(4)?,
                        last_failure_at: row.get(5)?,
                        last_error: row.get(6)?,
                        updated_at: row.get(7)?,
                    })
                },
            )
        };

        match result {
            Ok(health) => Ok(health),
            // 缺少记录时视为健康（关闭后清空状态，再次打开时默认正常）
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(ProviderHealth {
                provider_id: provider_id.to_string(),
                app_type: app_type.to_string(),
                is_healthy: true,
                consecutive_failures: 0,
                last_success_at: None,
                last_failure_at: None,
                last_error: None,
                updated_at: chrono::Utc::now().to_rfc3339(),
            }),
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 更新Provider健康状态
    ///
    /// 使用默认阈值（5）判断是否健康，建议使用 `update_provider_health_with_threshold` 传入配置的阈值
    pub async fn update_provider_health(
        &self,
        provider_id: &str,
        app_type: &str,
        success: bool,
        error_msg: Option<String>,
    ) -> Result<(), AppError> {
        // 默认阈值与 CircuitBreakerConfig::default() 保持一致
        self.update_provider_health_with_threshold(provider_id, app_type, success, error_msg, 5)
            .await
    }

    /// 更新Provider健康状态（带阈值参数）
    ///
    /// # Arguments
    /// * `failure_threshold` - 连续失败多少次后标记为不健康
    pub async fn update_provider_health_with_threshold(
        &self,
        provider_id: &str,
        app_type: &str,
        success: bool,
        error_msg: Option<String>,
        failure_threshold: u32,
    ) -> Result<(), AppError> {
        self.update_provider_health_with_threshold_blocking(
            provider_id,
            app_type,
            success,
            error_msg,
            failure_threshold,
        )
    }

    /// 同步版本：供 `spawn_blocking` 调用，避免在 Tokio worker 上持有 std 互斥锁。
    pub(crate) fn update_provider_health_with_threshold_blocking(
        &self,
        provider_id: &str,
        app_type: &str,
        success: bool,
        error_msg: Option<String>,
        failure_threshold: u32,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let now = chrono::Utc::now().to_rfc3339();

        // DB-31: one atomic statement (no read-then-REPLACE): the failure count
        // is incremented in SQL, and the unhealthy flag follows the threshold.
        let result = conn.execute(
            "INSERT INTO provider_health
                (provider_id, app_type, is_healthy, consecutive_failures,
                 last_success_at, last_failure_at, last_error, updated_at)
             VALUES (?1, ?2,
                     CASE WHEN ?3 THEN 1 WHEN 1 >= ?5 THEN 0 ELSE 1 END,
                     CASE WHEN ?3 THEN 0 ELSE 1 END,
                     CASE WHEN ?3 THEN ?6 END,
                     CASE WHEN ?3 THEN NULL ELSE ?6 END,
                     ?4, ?6)
             ON CONFLICT(provider_id, app_type) DO UPDATE SET
                consecutive_failures = CASE WHEN ?3 THEN 0
                                            ELSE provider_health.consecutive_failures + 1 END,
                is_healthy = CASE WHEN ?3 THEN 1
                                  WHEN provider_health.consecutive_failures + 1 >= ?5 THEN 0
                                  ELSE 1 END,
                last_success_at = CASE WHEN ?3 THEN ?6 ELSE provider_health.last_success_at END,
                last_failure_at = CASE WHEN ?3 THEN provider_health.last_failure_at ELSE ?6 END,
                last_error = ?4,
                updated_at = ?6",
            rusqlite::params![
                provider_id,
                app_type,
                success,
                error_msg,
                failure_threshold as i64,
                &now,
            ],
        );
        match result {
            Ok(_) => Ok(()),
            // The provider was deleted while a request was in flight: there is
            // nothing to record health for.
            Err(rusqlite::Error::SqliteFailure(err, _))
                if err.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY =>
            {
                log::debug!(
                    "provider {provider_id} ({app_type}) no longer exists; health update skipped"
                );
                Ok(())
            }
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 重置Provider健康状态
    pub async fn reset_provider_health(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);

        conn.execute(
            "DELETE FROM provider_health WHERE provider_id = ?1 AND app_type = ?2",
            rusqlite::params![provider_id, app_type],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        log::debug!("Reset health status for provider {provider_id} (app: {app_type})");

        Ok(())
    }

    /// 清空指定应用的健康状态（关闭单个代理时使用）
    pub async fn clear_provider_health_for_app(&self, app_type: &str) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);

        conn.execute(
            "DELETE FROM provider_health WHERE app_type = ?1",
            [app_type],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        log::debug!("Cleared provider health records for app {app_type}");
        Ok(())
    }

    /// 清空所有Provider健康状态（代理停止时调用）
    pub async fn clear_all_provider_health(&self) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);

        conn.execute("DELETE FROM provider_health", [])
            .map_err(|e| AppError::Database(e.to_string()))?;

        log::debug!("Cleared all provider health records");
        Ok(())
    }

    // ==================== Circuit Breaker Config (Legacy Compatibility) ====================

    /// 获取熔断器配置（兼容旧接口，从 claude 行读取）
    ///
    /// 熔断器配置已合并到 proxy_config 表，每 app 独立
    /// 此方法保留用于兼容旧代码，建议使用 get_proxy_config_for_app
    pub async fn get_circuit_breaker_config(
        &self,
    ) -> Result<crate::proxy::circuit_breaker::CircuitBreakerConfig, AppError> {
        // 使用 block 限制 conn 的作用域，避免跨 await 持有锁
        let result = {
            let conn = lock_conn!(self.conn);
            conn.query_row(
                "SELECT circuit_failure_threshold, circuit_success_threshold, circuit_timeout_seconds,
                        circuit_error_rate_threshold, circuit_min_requests
                 FROM proxy_config WHERE app_type = 'claude'",
                [],
                |row| {
                    Ok(crate::proxy::circuit_breaker::CircuitBreakerConfig {
                        failure_threshold: row.get::<_, i32>(0)? as u32,
                        success_threshold: row.get::<_, i32>(1)? as u32,
                        timeout_seconds: row.get::<_, i64>(2)? as u64,
                        error_rate_threshold: row.get(3)?,
                        min_requests: row.get::<_, i32>(4)? as u32,
                    })
                },
            )
        };
        // conn 已在 block 结束时释放

        match result {
            Ok(config) => Ok(config),
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                // 如果不存在，初始化默认配置
                self.init_proxy_config_rows().await?;
                Ok(crate::proxy::circuit_breaker::CircuitBreakerConfig::default())
            }
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 更新熔断器配置（兼容旧接口，更新所有三行）
    ///
    /// 熔断器配置已合并到 proxy_config 表
    /// 此方法保留用于兼容旧代码，建议使用 update_proxy_config_for_app
    ///
    /// Still backs the global `update_circuit_breaker_config` command, which
    /// intentionally applies one breaker config to every app row.
    pub async fn update_circuit_breaker_config(
        &self,
        config: &crate::proxy::circuit_breaker::CircuitBreakerConfig,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);

        // 更新所有三行的熔断器配置
        conn.execute(
            "UPDATE proxy_config SET
                circuit_failure_threshold = ?1,
                circuit_success_threshold = ?2,
                circuit_timeout_seconds = ?3,
                circuit_error_rate_threshold = ?4,
                circuit_min_requests = ?5,
                updated_at = datetime('now')",
            rusqlite::params![
                config.failure_threshold as i32,
                config.success_threshold as i32,
                config.timeout_seconds as i64,
                config.error_rate_threshold,
                config.min_requests as i32,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }

    // ==================== Live Backup ====================

    /// Vault owner of a live-config backup (CCS-039): the secrets of the
    /// `app_type` backup are stored under `live-backup/<app_type>/…`.
    const LIVE_BACKUP_VAULT_APP: &'static str = "live-backup";

    /// The backup text as stored: with the vault on, the tokens of a JSON
    /// backup are moved to the keychain and replaced by placeholders
    /// (CCS-039). Non-JSON text and backups without secrets are kept as is;
    /// a keychain failure keeps the inline values with a warning.
    fn live_backup_for_storage(
        &self,
        app_type: &str,
        config_json: &str,
    ) -> (String, Option<Value>) {
        let Ok(value) = serde_json::from_str::<Value>(config_json) else {
            return (config_json.to_string(), None);
        };
        // Review B09: the Codex backup carries config.toml as one string; its
        // bearer tokens are lifted into JSON fields so the vault sees them.
        let lifted = if provider_vault::enabled() && app_type == "codex" {
            lift_codex_toml_tokens(&value)
        } else {
            None
        };
        let input = lifted.as_ref().unwrap_or(&value);
        let stored = provider_vault::vault_inline_secrets(
            &self.vault_backend(),
            Self::LIVE_BACKUP_VAULT_APP,
            app_type,
            input,
        );
        if stored == value || (lifted.is_some() && provider_vault::inline_secret_count(&stored) > 0)
        {
            // Nothing vaulted, or the keychain failed: keep the text as is.
            return (config_json.to_string(), Some(value));
        }
        match serde_json::to_string(&stored) {
            Ok(text) => (text, Some(stored)),
            Err(_) => (config_json.to_string(), Some(value)),
        }
    }

    /// Delete the keychain entries of a stored backup that `next` (the text
    /// replacing it, `None` when the row is deleted) no longer references.
    fn forget_live_backup_secrets(&self, app_type: &str, previous: &str, next: Option<&Value>) {
        let backend = &self.vault_backend();
        if !previous.contains(provider_vault::PLACEHOLDER_PREFIX) {
            return;
        }
        if let Ok(previous) = serde_json::from_str::<Value>(previous) {
            provider_vault::forget_stale_with(
                backend,
                Self::LIVE_BACKUP_VAULT_APP,
                app_type,
                &previous,
                next,
            );
        }
    }

    /// 保存 Live 配置备份
    pub async fn save_live_backup(
        &self,
        app_type: &str,
        config_json: &str,
    ) -> Result<(), AppError> {
        self.save_live_backup_sync(app_type, config_json)
    }

    pub(crate) fn save_live_backup_sync(
        &self,
        app_type: &str,
        config_json: &str,
    ) -> Result<(), AppError> {
        // Keychain work happens outside the DB lock.
        let _vault_guard = self.lock_vault_admin();
        let (stored, stored_value) = self.live_backup_for_storage(app_type, config_json);
        let now = chrono::Utc::now().to_rfc3339();
        let previous: Option<String> = {
            let conn = lock_conn!(self.conn);
            let previous = conn
                .query_row(
                    "SELECT original_config FROM proxy_live_backup WHERE app_type = ?1",
                    rusqlite::params![app_type],
                    |row| row.get(0),
                )
                .ok();
            conn.execute(
                "INSERT OR REPLACE INTO proxy_live_backup (app_type, original_config, backed_up_at)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![app_type, stored, now],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
            previous
        };
        if let Some(previous) = previous {
            self.forget_live_backup_secrets(app_type, &previous, stored_value.as_ref());
        }

        log::info!("已备份 {app_type} Live 配置");
        Ok(())
    }

    /// 检查是否存在任意 Live 配置备份
    pub async fn has_any_live_backup(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM proxy_live_backup", [], |row| {
                row.get(0)
            })
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(count > 0)
    }

    /// 获取 Live 配置备份
    ///
    /// Placeholders are resolved from the keychain (CCS-039), outside the DB
    /// lock. One that cannot be resolved is kept, so the live-write guard
    /// refuses to write it into a live file.
    pub async fn get_live_backup(&self, app_type: &str) -> Result<Option<LiveBackup>, AppError> {
        self.get_live_backup_sync(app_type)
    }

    pub(crate) fn get_live_backup_sync(
        &self,
        app_type: &str,
    ) -> Result<Option<LiveBackup>, AppError> {
        let result = {
            let conn = lock_conn!(self.conn);
            conn.query_row(
                "SELECT app_type, original_config, backed_up_at FROM proxy_live_backup WHERE app_type = ?1",
                rusqlite::params![app_type],
                |row| {
                    Ok(LiveBackup {
                        app_type: row.get(0)?,
                        original_config: row.get(1)?,
                        backed_up_at: row.get(2)?,
                    })
                },
            )
        };

        match result {
            Ok(mut backup) => {
                if backup
                    .original_config
                    .contains(provider_vault::PLACEHOLDER_PREFIX)
                {
                    if let Ok(value) = serde_json::from_str::<Value>(&backup.original_config) {
                        let mut resolved = provider_vault::resolve_owned(
                            &self.vault_backend(),
                            Self::LIVE_BACKUP_VAULT_APP,
                            app_type,
                            value,
                        );
                        lower_codex_toml_tokens(&mut resolved);
                        if let Ok(text) = serde_json::to_string(&resolved) {
                            backup.original_config = text;
                        }
                    }
                }
                Ok(Some(backup))
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// Re-store every live backup under the current vault setting
    /// (CCS-039): switching the vault on moves their tokens to the keychain,
    /// switching it off inlines them again. Returns the rows rewritten.
    pub(crate) fn restore_live_backups_for_vault(&self) -> Result<usize, AppError> {
        let app_types: Vec<String> = {
            let conn = lock_conn!(self.conn);
            let mut stmt = conn
                .prepare("SELECT app_type FROM proxy_live_backup")
                .map_err(|e| AppError::Database(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| row.get(0))
                .map_err(|e| AppError::Database(e.to_string()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AppError::Database(e.to_string()))?;
            rows
        };
        let mut rewritten = 0;
        for app_type in app_types {
            let Some(backup) = self.get_live_backup_sync(&app_type)? else {
                continue;
            };
            let conn_text: Option<String> = {
                let conn = lock_conn!(self.conn);
                conn.query_row(
                    "SELECT original_config FROM proxy_live_backup WHERE app_type = ?1",
                    rusqlite::params![app_type],
                    |row| row.get(0),
                )
                .ok()
            };
            let (stored, _) = self.live_backup_for_storage(&app_type, &backup.original_config);
            if conn_text.as_deref() == Some(stored.as_str()) {
                continue;
            }
            // Keep the original backup time: the row still describes the
            // same live config.
            self.save_live_backup_sync(&app_type, &backup.original_config)?;
            let conn = lock_conn!(self.conn);
            conn.execute(
                "UPDATE proxy_live_backup SET backed_up_at = ?2 WHERE app_type = ?1",
                rusqlite::params![app_type, backup.backed_up_at],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
            rewritten += 1;
        }
        Ok(rewritten)
    }

    /// Vault references held by the stored live backups (CCS-046 namespace
    /// migration).
    pub(crate) fn live_backup_secret_refs(&self) -> Result<Vec<String>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare("SELECT original_config FROM proxy_live_backup")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let texts = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(texts
            .iter()
            .filter_map(|t| serde_json::from_str::<Value>(t).ok())
            .flat_map(|v| provider_vault::placeholder_refs(&v))
            .collect())
    }

    /// 删除 Live 配置备份
    pub async fn delete_live_backup(&self, app_type: &str) -> Result<(), AppError> {
        let previous: Option<String> = {
            let conn = lock_conn!(self.conn);
            let previous = conn
                .query_row(
                    "SELECT original_config FROM proxy_live_backup WHERE app_type = ?1",
                    rusqlite::params![app_type],
                    |row| row.get(0),
                )
                .ok();
            conn.execute(
                "DELETE FROM proxy_live_backup WHERE app_type = ?1",
                rusqlite::params![app_type],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
            previous
        };
        if let Some(previous) = previous {
            self.forget_live_backup_secrets(app_type, &previous, None);
        }

        log::info!("已删除 {app_type} Live 配置备份");
        Ok(())
    }

    /// 删除所有 Live 配置备份
    pub async fn delete_all_live_backups(&self) -> Result<(), AppError> {
        let previous: Vec<(String, String)> = {
            let conn = lock_conn!(self.conn);
            let previous = conn
                .prepare("SELECT app_type, original_config FROM proxy_live_backup")
                .and_then(|mut stmt| {
                    stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                        .collect::<Result<Vec<_>, _>>()
                })
                .unwrap_or_default();
            conn.execute("DELETE FROM proxy_live_backup", [])
                .map_err(|e| AppError::Database(e.to_string()))?;
            previous
        };
        for (app_type, config) in previous {
            self.forget_live_backup_secrets(&app_type, &config, None);
        }

        log::info!("已删除所有 Live 配置备份");
        Ok(())
    }

    // ==================== Sync Methods for Tray Menu ====================

    /// 同步获取应用的 proxy 启用状态和自动故障转移状态
    ///
    /// 用于托盘菜单构建等同步场景
    /// 返回 (enabled, auto_failover_enabled)
    pub fn get_proxy_flags_sync(&self, app_type: &str) -> (bool, bool) {
        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => return (false, false),
        };

        conn.query_row(
            "SELECT enabled, auto_failover_enabled FROM proxy_config WHERE app_type = ?1",
            [app_type],
            |row| Ok((row.get::<_, i32>(0)? != 0, row.get::<_, i32>(1)? != 0)),
        )
        .unwrap_or((false, false))
    }

    /// 同步设置应用的 proxy 启用状态和自动故障转移状态
    ///
    /// 用于托盘菜单点击等同步场景
    pub fn set_proxy_flags_sync(
        &self,
        app_type: &str,
        enabled: bool,
        auto_failover_enabled: bool,
    ) -> Result<(), AppError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::Database(format!("Mutex lock failed: {e}")))?;

        conn.execute(
            "UPDATE proxy_config SET enabled = ?2, auto_failover_enabled = ?3, updated_at = datetime('now') WHERE app_type = ?1",
            rusqlite::params![
                app_type,
                if enabled { 1 } else { 0 },
                if auto_failover_enabled { 1 } else { 0 },
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }
}

/// JSON field of a stored Codex live backup that holds the bearer tokens
/// lifted out of its `config` (config.toml) string (review B09), so the vault
/// can move them to the keychain like any other JSON secret.
const LIFTED_TOML_SECRETS_KEY: &str = "ccSwitchTomlSecrets";

/// What a lifted token is replaced with inside the TOML. It carries the
/// placeholder prefix, so if the text ever reached a live file unlowered,
/// the live-write guard would refuse it.
fn lifted_toml_marker() -> String {
    format!("{}lifted", provider_vault::PLACEHOLDER_PREFIX)
}

/// Move the top-level and per-provider `experimental_bearer_token` values of
/// a Codex backup's `config` TOML into [`LIFTED_TOML_SECRETS_KEY`]. `None`
/// when there is nothing to lift or the TOML does not parse.
fn lift_codex_toml_tokens(value: &Value) -> Option<Value> {
    const FIELD: &str = "experimental_bearer_token";
    let text = value.get("config")?.as_str()?;
    if !text.contains(FIELD) {
        return None;
    }
    let mut doc = text.parse::<toml_edit::DocumentMut>().ok()?;
    let marker = lifted_toml_marker();
    let take = |item: Option<&mut toml_edit::Item>| -> Option<String> {
        let item = item?;
        let token = item.as_str()?.to_string();
        if token.trim().is_empty() || token.starts_with(provider_vault::PLACEHOLDER_PREFIX) {
            return None;
        }
        if let Some(v) = item.as_value_mut() {
            let decor = v.decor().clone();
            *v = toml_edit::Value::from(marker.as_str());
            *v.decor_mut() = decor;
        }
        Some(token)
    };
    let mut lifted = Vec::new();
    if let Some(token) = take(doc.get_mut(FIELD)) {
        lifted.push(serde_json::json!({ "provider": Value::Null, FIELD: token }));
    }
    if let Some(providers) = doc
        .get_mut("model_providers")
        .and_then(|item| item.as_table_like_mut())
    {
        for (id, entry) in providers.iter_mut() {
            let id = id.get().to_string();
            let token = entry
                .as_table_like_mut()
                .and_then(|table| take(table.get_mut(FIELD)));
            if let Some(token) = token {
                lifted.push(serde_json::json!({ "provider": id, FIELD: token }));
            }
        }
    }
    if lifted.is_empty() {
        return None;
    }
    let mut out = value.clone();
    let map = out.as_object_mut()?;
    map.insert("config".to_string(), Value::String(doc.to_string()));
    map.insert(LIFTED_TOML_SECRETS_KEY.to_string(), Value::Array(lifted));
    Some(out)
}

/// Inverse of [`lift_codex_toml_tokens`]: put the (resolved, or still
/// placeholder) tokens back into the TOML and drop the lifted field.
fn lower_codex_toml_tokens(value: &mut Value) {
    const FIELD: &str = "experimental_bearer_token";
    let Some(map) = value.as_object_mut() else {
        return;
    };
    let Some(Value::Array(lifted)) = map.get(LIFTED_TOML_SECRETS_KEY).cloned() else {
        return;
    };
    let Some(Ok(mut doc)) = map
        .get("config")
        .and_then(Value::as_str)
        .map(|t| t.parse::<toml_edit::DocumentMut>())
    else {
        return;
    };
    let put = |item: Option<&mut toml_edit::Item>, token: &str| {
        if let Some(v) = item.and_then(|item| item.as_value_mut()) {
            let decor = v.decor().clone();
            *v = toml_edit::Value::from(token);
            *v.decor_mut() = decor;
        }
    };
    for entry in &lifted {
        let Some(token) = entry.get(FIELD).and_then(Value::as_str) else {
            continue;
        };
        match entry.get("provider").and_then(Value::as_str) {
            None => put(doc.get_mut(FIELD), token),
            Some(id) => put(
                doc.get_mut("model_providers")
                    .and_then(|item| item.as_table_like_mut())
                    .and_then(|table| table.get_mut(id))
                    .and_then(|item| item.as_table_like_mut())
                    .and_then(|table| table.get_mut(FIELD)),
                token,
            ),
        }
    }
    map.insert("config".to_string(), Value::String(doc.to_string()));
    map.remove(LIFTED_TOML_SECRETS_KEY);
}

#[cfg(test)]
mod tests {
    use crate::database::Database;
    use crate::error::AppError;

    /// Review B09: the bearer tokens inside a Codex backup's config.toml are
    /// vaulted like the JSON ones, and read back byte-exactly.
    #[test]
    fn codex_backup_toml_bearer_tokens_are_vaulted() -> Result<(), AppError> {
        use crate::secrets::provider_vault;
        provider_vault::set_enabled_for_test(Some(true));
        let db = Database::memory()?;
        let toml = "model_provider = \"acme\"\n# keep me\nexperimental_bearer_token = \"sk-top-level-b09\" # trailing\n\n[model_providers.acme]\nbase_url = \"https://acme.example/v1\"\nexperimental_bearer_token = \"sk-provider-b09\"\n\n[model_providers.other]\nbase_url = \"https://other.example\"\n";
        let original = serde_json::json!({
            "auth": { "OPENAI_API_KEY": "sk-auth-b09" },
            "config": toml,
        })
        .to_string();
        db.save_live_backup_sync("codex", &original)?;

        let raw: String = {
            let conn = crate::database::lock_conn!(db.conn);
            conn.query_row(
                "SELECT original_config FROM proxy_live_backup WHERE app_type = 'codex'",
                [],
                |row| row.get(0),
            )?
        };
        for secret in ["sk-top-level-b09", "sk-provider-b09", "sk-auth-b09"] {
            assert!(!raw.contains(secret), "{secret} stored in plaintext: {raw}");
        }
        assert_eq!(db.live_backup_secret_refs()?.len(), 3);

        let read = db.get_live_backup_sync("codex")?.expect("backup");
        assert_eq!(read.original_config, original);

        // Switching the vault off inlines the TOML tokens again.
        provider_vault::set_enabled_for_test(Some(false));
        db.restore_live_backups_for_vault()?;
        let read = db.get_live_backup_sync("codex")?.expect("backup");
        assert_eq!(read.original_config, original);
        assert!(db.live_backup_secret_refs()?.is_empty());
        provider_vault::set_enabled_for_test(None);
        Ok(())
    }

    /// DB-31: failures count up atomically, success resets, and a deleted
    /// provider is not an error.
    #[test]
    fn provider_health_upsert_counts_failures_and_ignores_deleted_providers() -> Result<(), AppError>
    {
        let db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p', 'claude', 'p', '{}')",
                [],
            )?;
        }
        let read = |db: &Database| -> (i64, i64) {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT is_healthy, consecutive_failures FROM provider_health WHERE provider_id = 'p'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
        };
        db.update_provider_health_with_threshold_blocking(
            "p",
            "claude",
            false,
            Some("e".into()),
            2,
        )?;
        assert_eq!(read(&db), (1, 1));
        db.update_provider_health_with_threshold_blocking(
            "p",
            "claude",
            false,
            Some("e".into()),
            2,
        )?;
        assert_eq!(read(&db), (0, 2));
        db.update_provider_health_with_threshold_blocking("p", "claude", true, None, 2)?;
        assert_eq!(read(&db), (1, 0));

        db.update_provider_health_with_threshold_blocking("ghost", "claude", false, None, 2)?;
        Ok(())
    }

    /// DB-18: any app type gets a proxy_config row with the shared defaults (no
    /// CHECK constraint, no migration per new app).
    #[tokio::test]
    async fn new_app_types_get_a_proxy_config_row() -> Result<(), AppError> {
        let db = Database::memory()?;
        let cfg = db.get_proxy_config_for_app("openclaw").await?;
        assert_eq!(cfg.max_retries, 3);
        db.ensure_proxy_config_row_exists("openclaw")?;
        let stored = db.get_proxy_config_for_app("openclaw").await?;
        assert_eq!(stored.app_type, "openclaw");
        let claude = db.get_proxy_config_for_app("claude").await?;
        let (retries, ..) = crate::database::schema::proxy_config_defaults("claude");
        assert_eq!(claude.max_retries as i64, retries);
        Ok(())
    }

    /// PERF-31: cached statements stay valid across schema changes (SQLite
    /// re-prepares them) and keep returning the current rows.
    #[tokio::test]
    async fn cached_statements_follow_schema_and_data_changes() -> Result<(), AppError> {
        let db = Database::memory()?;
        assert_eq!(
            db.get_proxy_config_for_app("claude").await?.app_type,
            "claude"
        );
        db.set_setting("rectifier_config", "{}")?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute_batch(
                "ALTER TABLE proxy_config ADD COLUMN perf31_probe INTEGER;
                 ALTER TABLE settings ADD COLUMN perf31_probe INTEGER;
                 UPDATE proxy_config SET max_retries = 7 WHERE app_type = 'claude';",
            )?;
        }
        assert_eq!(db.get_proxy_config_for_app("claude").await?.max_retries, 7);
        db.set_setting("rectifier_config", r#"{"a":1}"#)?;
        assert_eq!(
            db.get_setting("rectifier_config")?.as_deref(),
            Some(r#"{"a":1}"#)
        );
        Ok(())
    }

    /// PERF-31 micro-bench: `cargo test --lib bench_cached_proxy_config -- --ignored --nocapture`.
    #[test]
    #[ignore = "timing benchmark, run manually"]
    fn bench_cached_proxy_config_lookup() -> Result<(), AppError> {
        let db = Database::memory()?;
        let sql = "SELECT app_type, enabled, auto_failover_enabled,
                        max_retries, streaming_first_byte_timeout, streaming_idle_timeout, non_streaming_timeout,
                        circuit_failure_threshold, circuit_success_threshold, circuit_timeout_seconds,
                        circuit_error_rate_threshold, circuit_min_requests
                 FROM proxy_config WHERE app_type = ?1";
        let started = std::time::Instant::now();
        for _ in 0..10_000 {
            let conn = crate::database::lock_conn!(db.conn);
            let mut stmt = conn.prepare(sql)?;
            let _: String = stmt.query_row(["claude"], |row| row.get(0))?;
        }
        let uncached = started.elapsed();
        let started = std::time::Instant::now();
        for _ in 0..10_000 {
            db.get_proxy_config_for_app_blocking("claude")?;
        }
        let cached = started.elapsed();
        println!("10k get_proxy_config_for_app: uncached {uncached:?}, cached {cached:?}");
        Ok(())
    }

    /// DB-37: a global (legacy) proxy-config save must not overwrite the other
    /// apps' per-app retries/timeouts.
    #[tokio::test]
    async fn legacy_update_keeps_other_apps_failover_tuning() -> Result<(), AppError> {
        let db = Database::memory()?;
        let mut codex = db.get_proxy_config_for_app("codex").await?;
        codex.max_retries = 9;
        codex.streaming_idle_timeout = 300;
        db.update_proxy_config_for_app(codex).await?;

        let claude_before = db.get_proxy_config_for_app("claude").await?;
        let mut global = db.get_proxy_config().await?;
        global.listen_port = 16_123;
        db.update_proxy_config(global).await?;

        let codex = db.get_proxy_config_for_app("codex").await?;
        assert_eq!(codex.max_retries, 9);
        assert_eq!(codex.streaming_idle_timeout, 300);
        let claude = db.get_proxy_config_for_app("claude").await?;
        assert_eq!(claude.max_retries, claude_before.max_retries);
        assert_eq!(
            claude.streaming_idle_timeout,
            claude_before.streaming_idle_timeout
        );
        assert_eq!(db.get_proxy_config().await?.listen_port, 16_123);
        Ok(())
    }

    #[test]
    fn proxy_access_token_is_created_once_and_persisted() -> Result<(), AppError> {
        let db = Database::memory()?;
        let first = db.get_or_create_proxy_access_token()?;
        assert!(first.starts_with("ccsp-"));
        assert!(first.len() >= 64, "token should be long: {first}");
        let second = db.get_or_create_proxy_access_token()?;
        assert_eq!(first, second);
        assert_eq!(
            db.get_setting(super::PROXY_ACCESS_TOKEN_SETTING_KEY)?
                .as_deref(),
            Some(first.as_str())
        );
        Ok(())
    }

    #[test]
    fn proxy_access_token_adopts_the_legacy_client_token() -> Result<(), AppError> {
        // A DB that only has cray's proxy_client_token keeps the same value.
        let db = Database::memory()?;
        db.set_setting(
            super::LEGACY_PROXY_CLIENT_TOKEN_SETTING_KEY,
            " cray-client-token-0123456789 ",
        )?;
        let token = db.get_or_create_proxy_access_token()?;
        assert_eq!(token, "cray-client-token-0123456789");
        assert_eq!(
            db.get_setting(super::PROXY_ACCESS_TOKEN_SETTING_KEY)?
                .as_deref(),
            Some("cray-client-token-0123456789")
        );
        // An existing proxy_access_token always wins over the legacy key.
        db.set_setting(super::LEGACY_PROXY_CLIENT_TOKEN_SETTING_KEY, "other")?;
        assert_eq!(db.get_or_create_proxy_access_token()?, token);
        Ok(())
    }

    #[test]
    fn proxy_access_token_replaces_blank_value() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.set_setting(super::PROXY_ACCESS_TOKEN_SETTING_KEY, "   ")?;
        let token = db.get_or_create_proxy_access_token()?;
        assert!(token.starts_with("ccsp-"));
        Ok(())
    }

    /// CCS-048 / P2-03: regenerate replaces the persisted token.
    #[test]
    fn proxy_access_token_can_be_regenerated() -> Result<(), AppError> {
        let db = Database::memory()?;
        let first = db.get_or_create_proxy_access_token()?;
        let fresh = db.regenerate_proxy_access_token()?;
        assert_ne!(first, fresh);
        assert!(fresh.starts_with("ccsp-"));
        assert_eq!(db.get_or_create_proxy_access_token()?, fresh);
        Ok(())
    }

    /// CCS-048: strict mode is off by default and round-trips.
    #[tokio::test]
    async fn require_local_token_defaults_off_and_round_trips() -> Result<(), AppError> {
        let db = Database::memory()?;
        assert!(!db.get_proxy_require_local_token()?);
        assert!(!db.get_global_proxy_config().await?.require_local_token);
        db.set_proxy_require_local_token(true)?;
        assert!(db.get_global_proxy_config().await?.require_local_token);
        db.set_proxy_require_local_token(false)?;
        assert!(!db.get_proxy_require_local_token()?);
        Ok(())
    }

    #[tokio::test]
    async fn global_proxy_config_exposes_access_token() -> Result<(), AppError> {
        let db = Database::memory()?;
        let config = db.get_global_proxy_config().await?;
        let token = db.get_or_create_proxy_access_token()?;
        assert_eq!(config.access_token.as_deref(), Some(token.as_str()));
        Ok(())
    }

    #[tokio::test]
    async fn test_default_cost_multiplier_round_trip() -> Result<(), AppError> {
        let db = Database::memory()?;

        let default = db.get_default_cost_multiplier("claude").await?;
        assert_eq!(default, "1");

        db.set_default_cost_multiplier("claude", "1.5").await?;
        let updated = db.get_default_cost_multiplier("claude").await?;
        assert_eq!(updated, "1.5");

        Ok(())
    }

    #[tokio::test]
    async fn test_default_cost_multiplier_validation() -> Result<(), AppError> {
        let db = Database::memory()?;

        let err = db
            .set_default_cost_multiplier("claude", "not-a-number")
            .await
            .unwrap_err();
        // AppError::localized returns AppError::Localized variant
        assert!(matches!(
            err,
            AppError::Localized {
                key: "error.invalidMultiplier",
                ..
            }
        ));

        Ok(())
    }

    #[tokio::test]
    async fn test_pricing_model_source_round_trip_and_validation() -> Result<(), AppError> {
        let db = Database::memory()?;

        let default = db.get_pricing_model_source("claude").await?;
        assert_eq!(default, "response");

        db.set_pricing_model_source("claude", "request").await?;
        let updated = db.get_pricing_model_source("claude").await?;
        assert_eq!(updated, "request");

        let err = db
            .set_pricing_model_source("claude", "invalid")
            .await
            .unwrap_err();
        // AppError::localized returns AppError::Localized variant
        assert!(matches!(
            err,
            AppError::Localized {
                key: "error.invalidPricingMode",
                ..
            }
        ));

        let err = db
            .set_default_cost_multiplier("claude", "-0.5")
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            AppError::Localized {
                key: "error.invalidMultiplier",
                ..
            }
        ));

        Ok(())
    }
}
