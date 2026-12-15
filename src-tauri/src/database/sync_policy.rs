//! 同步策略：哪些数据随 WebDAV/S3 同步、哪些只属于本机。
//!
//! 导出时跳过的表、导入时保留本机数据的表、以及触发自动上传的表都从这里的
//! 唯一一张策略表派生，避免几处列表各自维护、互相漂移。

/// 表级同步策略
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableSync {
    /// 随同步导出与导入，本地修改会触发自动上传
    Synced,
    /// 仅属于本机：同步导出时不导出数据行；`preserve` 为 true 时同步导入会用本机数据覆盖回去
    LocalOnly { preserve: bool },
}

/// 全部业务表的同步策略
pub(crate) const TABLE_SYNC_POLICY: &[(&str, TableSync)] = &[
    ("providers", TableSync::Synced),
    ("provider_endpoints", TableSync::Synced),
    ("mcp_servers", TableSync::Synced),
    ("prompts", TableSync::Synced),
    ("skills", TableSync::Synced),
    ("skill_repos", TableSync::Synced),
    ("settings", TableSync::Synced),
    ("proxy_config", TableSync::Synced),
    ("profiles", TableSync::Synced),
    ("model_pricing", TableSync::Synced),
    ("model_pricing_deleted_seeds", TableSync::Synced),
    (
        "proxy_request_logs",
        TableSync::LocalOnly { preserve: true },
    ),
    ("stream_check_logs", TableSync::LocalOnly { preserve: true }),
    // 运行期健康状态，可在运行时重建
    ("provider_health", TableSync::LocalOnly { preserve: false }),
    ("proxy_live_backup", TableSync::LocalOnly { preserve: true }),
    (
        "usage_daily_rollups",
        TableSync::LocalOnly { preserve: true },
    ),
    // 会话日志扫描进度（按本机绝对路径 + 行偏移）：被远端覆盖会导致重复导入与重复计费
    ("session_log_sync", TableSync::LocalOnly { preserve: true }),
];

fn table_policy(table: &str) -> Option<TableSync> {
    TABLE_SYNC_POLICY
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(table))
        .map(|(_, policy)| *policy)
}

/// 同步导出时跳过数据行的表
pub(crate) fn sync_skip_tables() -> Vec<&'static str> {
    TABLE_SYNC_POLICY
        .iter()
        .filter(|(_, p)| matches!(p, TableSync::LocalOnly { .. }))
        .map(|(name, _)| *name)
        .collect()
}

/// 同步导入时用本机数据覆盖回去的表
pub(crate) fn sync_preserve_tables() -> Vec<&'static str> {
    TABLE_SYNC_POLICY
        .iter()
        .filter(|(_, p)| matches!(p, TableSync::LocalOnly { preserve: true }))
        .map(|(name, _)| *name)
        .collect()
}

/// Tables whose rows describe this device's runtime state (e.g. the pre-takeover
/// live config snapshots). Restoring a `.db` backup keeps the current device's
/// rows instead of the backup's: stale `proxy_live_backup` rows would otherwise
/// be written over the live CLI configs by crash recovery on the next launch.
pub(crate) const BACKUP_RESTORE_PRESERVE_TABLES: &[&str] = &["proxy_live_backup"];

/// 表变更是否应触发自动同步上传
pub(crate) fn should_trigger_for_table(table: &str) -> bool {
    matches!(table_policy(table.trim()), Some(TableSync::Synced))
}

/// proxy_config 中属于本机运行状态的列：同步导入时保留本机值，其余调优列（超时、熔断等）照常同步
pub(crate) const PROXY_CONFIG_LOCAL_COLUMNS: &[&str] =
    &["enabled", "proxy_enabled", "listen_address", "listen_port"];

/// settings 表中键的同步策略
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingSync {
    /// 正常同步
    Synced,
    /// 本机状态：同步导出时不导出，同步导入时保留本机值（SQL 手动导入照常恢复）
    DeviceLocal,
    /// 本机凭据：任何导出都不包含，任何导入（同步或 SQL 手动导入）都保留本机值
    DeviceSecret,
}

/// 本机凭据类 settings 键
const DEVICE_SECRET_SETTING_KEYS: &[&str] = &[
    // 每安装唯一的代理调用方 token（CCS-023）
    "proxy_caller_token",
    // 每安装唯一的 Claude Desktop 网关 token：写进本机 Claude Desktop 配置，
    // 每次网关请求都会校验；换成别的设备的值会让网关请求 401（CCS-202）
    "claude_desktop_gateway_token",
    // 进行中的 Skill 存储迁移标记，描述的是本机文件系统状态；被别的设备导入后，
    // 启动恢复会回滚或完成一次本机从未开始的迁移（CCS-202）
    "skill_storage_migration_marker",
];

/// 本机状态类 settings 键（精确匹配）
const DEVICE_LOCAL_SETTING_KEYS: &[&str] = &["proxy_allow_unauthenticated_callers"];

/// 本机状态类 settings 键（前缀匹配）
const DEVICE_LOCAL_SETTING_PREFIXES: &[&str] = &[
    // 各分组当前项目：每台设备的 live 状态不同
    "current_profile_id_",
];

pub(crate) fn setting_policy(key: &str) -> SettingSync {
    if DEVICE_SECRET_SETTING_KEYS.contains(&key) {
        SettingSync::DeviceSecret
    } else if DEVICE_LOCAL_SETTING_KEYS.contains(&key)
        || DEVICE_LOCAL_SETTING_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
    {
        SettingSync::DeviceLocal
    } else {
        SettingSync::Synced
    }
}

/// 导出/导入的用途
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransferKind {
    /// 手动 SQL 备份导出/导入
    Backup,
    /// WebDAV/S3 同步
    Sync,
}

/// 该 settings 键在给定用途下是否属于本机（导出时排除、导入时保留本机值）
pub(crate) fn is_device_local_setting(key: &str, kind: TransferKind) -> bool {
    match setting_policy(key) {
        SettingSync::Synced => false,
        SettingSync::DeviceSecret => true,
        SettingSync::DeviceLocal => kind == TransferKind::Sync,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_export_and_preserve_lists_come_from_one_policy() {
        for (table, policy) in TABLE_SYNC_POLICY {
            let skipped = sync_skip_tables().contains(table);
            let preserved = sync_preserve_tables().contains(table);
            match policy {
                TableSync::Synced => {
                    assert!(should_trigger_for_table(table), "{table}");
                    assert!(!skipped && !preserved, "{table}");
                }
                TableSync::LocalOnly { preserve } => {
                    assert!(!should_trigger_for_table(table), "{table}");
                    assert!(skipped, "{table}");
                    assert_eq!(preserved, *preserve, "{table}");
                }
            }
        }
        assert!(should_trigger_for_table("profiles"));
        assert!(should_trigger_for_table("model_pricing"));
        assert!(should_trigger_for_table(" Providers "));
        assert!(!should_trigger_for_table("session_log_sync"));
        assert!(!should_trigger_for_table("unknown_table"));
        assert!(sync_preserve_tables().contains(&"session_log_sync"));
        for table in BACKUP_RESTORE_PRESERVE_TABLES {
            assert_eq!(
                table_policy(table),
                Some(TableSync::LocalOnly { preserve: true }),
                "{table}"
            );
        }
        assert!(!sync_preserve_tables().contains(&"provider_health"));
    }

    #[test]
    fn every_schema_table_has_a_sync_policy() {
        let conn = rusqlite::Connection::open_in_memory().expect("db");
        crate::database::Database::create_tables_on_conn(&conn).expect("schema");
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            )
            .expect("prepare");
        let tables: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows");
        for table in tables {
            assert!(
                table_policy(&table).is_some(),
                "table {table} has no sync policy; add it to TABLE_SYNC_POLICY"
            );
        }
    }

    #[test]
    fn setting_policies() {
        assert_eq!(
            setting_policy("proxy_caller_token"),
            SettingSync::DeviceSecret
        );
        assert_eq!(
            setting_policy("current_profile_id_claude"),
            SettingSync::DeviceLocal
        );
        assert_eq!(setting_policy("global_proxy_url"), SettingSync::Synced);
        assert!(is_device_local_setting(
            "proxy_caller_token",
            TransferKind::Backup
        ));
        assert!(!is_device_local_setting(
            "current_profile_id_claude",
            TransferKind::Backup
        ));
        assert!(is_device_local_setting(
            "current_profile_id_claude",
            TransferKind::Sync
        ));
    }

    /// CCS-202: per-device keys owned by other modules must stay classified
    /// even if their constants are renamed.
    #[test]
    fn device_specific_keys_of_other_modules_are_device_secrets() {
        for key in [
            crate::claude_desktop_config::GATEWAY_TOKEN_SETTING_KEY,
            crate::services::skill::STORAGE_MIGRATION_MARKER_KEY,
        ] {
            assert_eq!(setting_policy(key), SettingSync::DeviceSecret, "{key}");
            for kind in [TransferKind::Backup, TransferKind::Sync] {
                assert!(is_device_local_setting(key, kind), "{key} {kind:?}");
            }
        }
    }
}
