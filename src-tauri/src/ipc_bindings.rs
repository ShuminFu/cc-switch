//! Generated, typed command wrappers for the frontend (REF-04).
//!
//! `cargo test` writes `src/types/generated/commands.ts` from the table below,
//! using ts-rs names for the DTOs; CI fails when the committed file drifts.
//! Add a command here when its argument and return types derive `ts_rs::TS`.

#[cfg(test)]
mod generate {
    mod object_commands;
    mod tests;

    use crate::database::integrity::{IntegrityReport, ReadableExport};
    use crate::database::PromptVersion;
    use crate::palette_hotkey::PaletteHotkeyStatus;
    use crate::provider::Provider;
    use crate::proxy::hooks::{HookTestResult, ProviderHook};
    use crate::proxy::inspector::{CaptureSettings, CapturedBodies, LiveRequestLog};
    use crate::proxy::metrics::MetricsSettings;
    use crate::proxy::passthrough::{PassthroughEntry, PassthroughSettings};
    use crate::proxy::response_cache::ResponseCacheSettings;
    use crate::proxy::route_plan::{RoutingSimulationInput, RoutingSimulationResult};
    use crate::proxy::routing::RoutingRule;
    use crate::proxy::secret_scan::SecretScanSettings;
    use crate::proxy::side_request::{ReplayResult, ShadowComparisonRow, ShadowSettings};
    use crate::proxy::types::{
        GlobalProxyConfig, ProxyConfig, ProxyServerInfo, ProxyStatus, ProxyTakeoverStatus,
    };
    use crate::services::crash_report::CrashReportPreview;
    use crate::services::declarative_apps::plugins::PluginInfo;
    use crate::services::declarative_apps::{
        DeclarativeAppInfo, DeclarativeAppState, DeclarativeProvider,
    };
    use crate::services::git_export::{GitExportResult, GitExportSettings, GitImportResult};
    use crate::services::home_overview::HomeOverview;
    use crate::services::importers::{DetectedCli, ImportApplyResult, ImportCandidate};
    use crate::services::key_rotation::{KeyRotationResult, KeyUsage};
    use crate::services::live_watch::LiveDrift;
    use crate::services::local_models::{LocalRuntime, LocalServer};
    use crate::services::mcp_health::McpHealthResult;
    use crate::services::mcp_registry::McpRegistryInfo;
    use crate::services::provider::{BulkDeleteResult, BulkFailure, LiveChangePreview};
    use crate::services::provider_status::ProviderRuntimeStatus;
    use crate::services::resource_tags::ResourceTags;
    use crate::services::rollback::RollbackInfo;
    use crate::services::scheduled_backup::{ScheduledBackupEntry, ScheduledBackupSettings};
    use crate::services::session_cost::SessionCost;
    use crate::services::sync_local::SyncPreferences;
    use crate::services::sync_merge::{ConflictSide, SyncDevice, SyncOutcome};
    use crate::services::team_bundle::{BundleApplyResult, BundlePreview, TeamSubscription};
    use crate::services::usage_controls::{
        anomaly::AnomalySettings,
        budget::{Budget, BudgetStatus},
        digest::DigestSettings,
        export::{ExportDataset, ExportFilter, ExportFormat},
        forecast::CostForecast,
        projects::ProjectStats,
        quota::{ProviderQuota, ProviderQuotaStatus},
        retention::{RetentionSettings, StorageInfo},
        webhook::{WebhookSettings, WebhookTestResult, WebhookUpdate},
    };
    use crate::services::usage_stats::insights::{
        CacheSavingsReport, LatencyReport, UnpricedUsage,
    };
    use crate::session_manager::search::{SessionSearchResult, SessionSearchStatus};
    use crate::settings::AppSettings;
    use ts_rs::TS;

    pub(super) struct Cmd {
        pub(super) name: &'static str,
        /// (camelCase arg name, TS type)
        pub(super) args: Vec<(&'static str, String)>,
        ret: String,
        /// generated type files to import
        imports: Vec<String>,
        /// Emit the DTO types as defaulted type parameters (`<T = Dto>`), for
        /// APIs whose frontend types refine the generated ones.
        generic: bool,
    }

    fn ty<T: TS>() -> String {
        T::name()
    }

    /// `(startDate?, endDate?, appType?)` of the usage queries.
    fn range_args() -> Vec<(&'static str, String)> {
        vec![
            ("startDate?", "number".to_string()),
            ("endDate?", "number".to_string()),
            ("appType?", ty::<String>()),
        ]
    }

    pub(super) fn commands() -> Vec<Cmd> {
        let void = || "void".to_string();
        vec![
            Cmd {
                name: "start_proxy_server",
                args: vec![],
                ret: ty::<ProxyServerInfo>(),
                imports: vec![ty::<ProxyServerInfo>()],
                generic: false,
            },
            Cmd {
                name: "stop_proxy_with_restore",
                args: vec![],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "get_proxy_status",
                args: vec![],
                ret: ty::<ProxyStatus>(),
                imports: vec![ty::<ProxyStatus>()],
                generic: false,
            },
            Cmd {
                name: "is_proxy_running",
                args: vec![],
                ret: ty::<bool>(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "is_live_takeover_active",
                args: vec![],
                ret: ty::<bool>(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "get_proxy_takeover_status",
                args: vec![],
                ret: ty::<ProxyTakeoverStatus>(),
                imports: vec![ty::<ProxyTakeoverStatus>()],
                generic: false,
            },
            Cmd {
                name: "set_proxy_takeover_for_app",
                args: vec![("appType", ty::<String>()), ("enabled", ty::<bool>())],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "get_proxy_config",
                args: vec![],
                ret: ty::<ProxyConfig>(),
                imports: vec![ty::<ProxyConfig>()],
                generic: false,
            },
            Cmd {
                name: "update_proxy_config",
                args: vec![("config", ty::<ProxyConfig>())],
                ret: void(),
                imports: vec![ty::<ProxyConfig>()],
                generic: false,
            },
            Cmd {
                name: "get_global_proxy_config",
                args: vec![],
                ret: ty::<GlobalProxyConfig>(),
                imports: vec![ty::<GlobalProxyConfig>()],
                generic: false,
            },
            Cmd {
                name: "update_global_proxy_config",
                args: vec![("config", ty::<GlobalProxyConfig>())],
                ret: void(),
                imports: vec![ty::<GlobalProxyConfig>()],
                generic: false,
            },
            // Providers (REF-04): frontend `Provider` refines the generated type.
            Cmd {
                name: "get_providers",
                args: vec![("app", ty::<String>())],
                ret: format!("Record<string, {}>", ty::<Provider>()),
                imports: vec![ty::<Provider>()],
                generic: true,
            },
            Cmd {
                name: "get_current_provider",
                args: vec![("app", ty::<String>())],
                ret: ty::<String>(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "add_provider",
                args: vec![
                    ("provider", ty::<Provider>()),
                    ("app", ty::<String>()),
                    ("addToLive?", ty::<bool>()),
                ],
                ret: ty::<bool>(),
                imports: vec![ty::<Provider>()],
                generic: true,
            },
            Cmd {
                name: "update_provider",
                args: vec![
                    ("provider", ty::<Provider>()),
                    ("app", ty::<String>()),
                    ("originalId?", ty::<String>()),
                ],
                ret: ty::<bool>(),
                imports: vec![ty::<Provider>()],
                generic: true,
            },
            Cmd {
                name: "delete_provider",
                args: vec![("id", ty::<String>()), ("app", ty::<String>())],
                ret: ty::<bool>(),
                imports: vec![],
                generic: false,
            },
            // Settings (REF-04): frontend `Settings` refines the generated `AppSettings`.
            Cmd {
                name: "get_settings",
                args: vec![],
                ret: ty::<AppSettings>(),
                imports: vec![ty::<AppSettings>()],
                generic: true,
            },
            Cmd {
                name: "save_settings",
                args: vec![("settings", ty::<AppSettings>())],
                ret: ty::<bool>(),
                imports: vec![ty::<AppSettings>()],
                generic: true,
            },
            // Cost controls (CO-01..CO-10)
            Cmd {
                name: "get_budgets",
                args: vec![],
                ret: format!("{}[]", ty::<BudgetStatus>()),
                imports: vec![ty::<BudgetStatus>()],
                generic: false,
            },
            Cmd {
                name: "save_budgets",
                args: vec![("budgets", format!("{}[]", ty::<Budget>()))],
                ret: format!("{}[]", ty::<BudgetStatus>()),
                imports: vec![ty::<Budget>(), ty::<BudgetStatus>()],
                generic: false,
            },
            Cmd {
                name: "get_usage_forecast",
                args: vec![("appType?", ty::<String>())],
                ret: format!("{} | null", ty::<CostForecast>()),
                imports: vec![ty::<CostForecast>()],
                generic: false,
            },
            Cmd {
                name: "export_usage",
                args: vec![
                    ("dataset", ty::<ExportDataset>()),
                    ("format", ty::<ExportFormat>()),
                    ("filter", ty::<ExportFilter>()),
                ],
                ret: "string | null".to_string(),
                imports: vec![
                    ty::<ExportDataset>(),
                    ty::<ExportFormat>(),
                    ty::<ExportFilter>(),
                ],
                generic: false,
            },
            Cmd {
                name: "get_project_stats",
                args: vec![
                    ("startDate?", "number".to_string()),
                    ("endDate?", "number".to_string()),
                    ("appType?", ty::<String>()),
                ],
                ret: format!("{}[]", ty::<ProjectStats>()),
                imports: vec![ty::<ProjectStats>()],
                generic: false,
            },
            // AX-05
            Cmd {
                name: "get_home_overview",
                args: vec![],
                ret: ty::<HomeOverview>(),
                imports: vec![ty::<HomeOverview>()],
                generic: false,
            },
            // AX-03
            Cmd {
                name: "get_palette_hotkey_status",
                args: vec![],
                ret: ty::<PaletteHotkeyStatus>(),
                imports: vec![ty::<PaletteHotkeyStatus>()],
                generic: false,
            },
            Cmd {
                name: "set_palette_hotkey",
                args: vec![("shortcut", format!("{} | null", ty::<String>()))],
                ret: ty::<PaletteHotkeyStatus>(),
                imports: vec![ty::<PaletteHotkeyStatus>()],
                generic: false,
            },
            // OB-04 / OB-05 / OB-06
            Cmd {
                name: "get_latency_report",
                args: range_args(),
                ret: ty::<LatencyReport>(),
                imports: vec![ty::<LatencyReport>()],
                generic: false,
            },
            Cmd {
                name: "get_cache_savings",
                args: range_args(),
                ret: ty::<CacheSavingsReport>(),
                imports: vec![ty::<CacheSavingsReport>()],
                generic: false,
            },
            Cmd {
                name: "get_unpriced_usage",
                args: range_args(),
                ret: ty::<UnpricedUsage>(),
                imports: vec![ty::<UnpricedUsage>()],
                generic: false,
            },
            Cmd {
                name: "get_usage_quotas",
                args: vec![],
                ret: format!("{}[]", ty::<ProviderQuota>()),
                imports: vec![ty::<ProviderQuota>()],
                generic: false,
            },
            Cmd {
                name: "save_usage_quotas",
                args: vec![("quotas", format!("{}[]", ty::<ProviderQuota>()))],
                ret: void(),
                imports: vec![ty::<ProviderQuota>()],
                generic: false,
            },
            Cmd {
                name: "get_quota_status",
                args: vec![],
                ret: format!("{}[]", ty::<ProviderQuotaStatus>()),
                imports: vec![ty::<ProviderQuotaStatus>()],
                generic: false,
            },
            Cmd {
                name: "get_usage_webhook",
                args: vec![],
                ret: ty::<WebhookSettings>(),
                imports: vec![ty::<WebhookSettings>()],
                generic: false,
            },
            Cmd {
                name: "save_usage_webhook",
                args: vec![("update", ty::<WebhookUpdate>())],
                ret: ty::<WebhookSettings>(),
                imports: vec![ty::<WebhookUpdate>(), ty::<WebhookSettings>()],
                generic: false,
            },
            Cmd {
                name: "test_usage_webhook",
                args: vec![],
                ret: ty::<WebhookTestResult>(),
                imports: vec![ty::<WebhookTestResult>()],
                generic: false,
            },
            Cmd {
                name: "get_usage_digest",
                args: vec![],
                ret: ty::<DigestSettings>(),
                imports: vec![ty::<DigestSettings>()],
                generic: false,
            },
            Cmd {
                name: "save_usage_digest",
                args: vec![("settings", ty::<DigestSettings>())],
                ret: void(),
                imports: vec![ty::<DigestSettings>()],
                generic: false,
            },
            Cmd {
                name: "get_anomaly_settings",
                args: vec![],
                ret: ty::<AnomalySettings>(),
                imports: vec![ty::<AnomalySettings>()],
                generic: false,
            },
            Cmd {
                name: "save_anomaly_settings",
                args: vec![("settings", ty::<AnomalySettings>())],
                ret: void(),
                imports: vec![ty::<AnomalySettings>()],
                generic: false,
            },
            Cmd {
                name: "get_retention_settings",
                args: vec![],
                ret: ty::<RetentionSettings>(),
                imports: vec![ty::<RetentionSettings>()],
                generic: false,
            },
            Cmd {
                name: "save_retention_settings",
                args: vec![("settings", ty::<RetentionSettings>())],
                ret: "number".to_string(),
                imports: vec![ty::<RetentionSettings>()],
                generic: false,
            },
            Cmd {
                name: "get_storage_info",
                args: vec![],
                ret: ty::<StorageInfo>(),
                imports: vec![ty::<StorageInfo>()],
                generic: false,
            },
            Cmd {
                name: "vacuum_database",
                args: vec![],
                ret: "number".to_string(),
                imports: vec![],
                generic: false,
            },
            // Proxy traffic tools (PX-02..PX-12).
            Cmd {
                name: "get_routing_rules",
                args: vec![("appType", ty::<String>())],
                ret: format!("{}[]", ty::<RoutingRule>()),
                imports: vec![ty::<RoutingRule>()],
                generic: false,
            },
            Cmd {
                name: "save_routing_rules",
                args: vec![
                    ("appType", ty::<String>()),
                    ("rules", format!("{}[]", ty::<RoutingRule>())),
                ],
                ret: format!("{}[]", ty::<RoutingRule>()),
                imports: vec![ty::<RoutingRule>()],
                generic: false,
            },
            Cmd {
                name: "simulate_routing",
                args: vec![
                    ("appType", ty::<String>()),
                    ("input", ty::<RoutingSimulationInput>()),
                ],
                ret: ty::<RoutingSimulationResult>(),
                imports: vec![
                    ty::<RoutingSimulationInput>(),
                    ty::<RoutingSimulationResult>(),
                ],
                generic: false,
            },
            Cmd {
                name: "get_live_request_logs",
                args: vec![
                    ("appType?", ty::<String>()),
                    ("limit?", "number".to_string()),
                ],
                ret: format!("{}[]", ty::<LiveRequestLog>()),
                imports: vec![ty::<LiveRequestLog>()],
                generic: false,
            },
            Cmd {
                name: "get_captured_bodies",
                args: vec![("captureId", ty::<String>())],
                ret: format!("{} | null", ty::<CapturedBodies>()),
                imports: vec![ty::<CapturedBodies>()],
                generic: false,
            },
            Cmd {
                name: "get_capture_settings",
                args: vec![],
                ret: ty::<CaptureSettings>(),
                imports: vec![ty::<CaptureSettings>()],
                generic: false,
            },
            Cmd {
                name: "save_capture_settings",
                args: vec![("settings", ty::<CaptureSettings>())],
                ret: ty::<CaptureSettings>(),
                imports: vec![ty::<CaptureSettings>()],
                generic: false,
            },
            Cmd {
                name: "replay_request",
                args: vec![
                    ("captureId", ty::<String>()),
                    ("providerId", ty::<String>()),
                ],
                ret: ty::<ReplayResult>(),
                imports: vec![ty::<ReplayResult>()],
                generic: false,
            },
            Cmd {
                name: "get_secret_scan_settings",
                args: vec![("appType", ty::<String>())],
                ret: ty::<SecretScanSettings>(),
                imports: vec![ty::<SecretScanSettings>()],
                generic: false,
            },
            Cmd {
                name: "save_secret_scan_settings",
                args: vec![
                    ("appType", ty::<String>()),
                    ("settings", ty::<SecretScanSettings>()),
                ],
                ret: ty::<SecretScanSettings>(),
                imports: vec![ty::<SecretScanSettings>()],
                generic: false,
            },
            Cmd {
                name: "get_shadow_settings",
                args: vec![("appType", ty::<String>())],
                ret: ty::<ShadowSettings>(),
                imports: vec![ty::<ShadowSettings>()],
                generic: false,
            },
            Cmd {
                name: "save_shadow_settings",
                args: vec![
                    ("appType", ty::<String>()),
                    ("settings", ty::<ShadowSettings>()),
                ],
                ret: ty::<ShadowSettings>(),
                imports: vec![ty::<ShadowSettings>()],
                generic: false,
            },
            Cmd {
                name: "get_shadow_comparison",
                args: vec![
                    ("appType", ty::<String>()),
                    ("since?", "number".to_string()),
                ],
                ret: format!("{}[]", ty::<ShadowComparisonRow>()),
                imports: vec![ty::<ShadowComparisonRow>()],
                generic: false,
            },
            Cmd {
                name: "get_response_cache_settings",
                args: vec![("appType", ty::<String>())],
                ret: ty::<ResponseCacheSettings>(),
                imports: vec![ty::<ResponseCacheSettings>()],
                generic: false,
            },
            Cmd {
                name: "save_response_cache_settings",
                args: vec![
                    ("appType", ty::<String>()),
                    ("settings", ty::<ResponseCacheSettings>()),
                ],
                ret: ty::<ResponseCacheSettings>(),
                imports: vec![ty::<ResponseCacheSettings>()],
                generic: false,
            },
            Cmd {
                name: "get_provider_hooks",
                args: vec![("appType", ty::<String>())],
                ret: format!("{}[]", ty::<ProviderHook>()),
                imports: vec![ty::<ProviderHook>()],
                generic: false,
            },
            Cmd {
                name: "save_provider_hook",
                args: vec![("hook", ty::<ProviderHook>())],
                ret: format!("{}[]", ty::<ProviderHook>()),
                imports: vec![ty::<ProviderHook>()],
                generic: false,
            },
            Cmd {
                name: "test_provider_hook",
                args: vec![
                    ("script", ty::<String>()),
                    ("request", "unknown".to_string()),
                    ("response?", "unknown".to_string()),
                ],
                ret: ty::<HookTestResult>(),
                imports: vec![ty::<HookTestResult>()],
                generic: false,
            },
            Cmd {
                name: "get_metrics_settings",
                args: vec![],
                ret: ty::<MetricsSettings>(),
                imports: vec![ty::<MetricsSettings>()],
                generic: false,
            },
            Cmd {
                name: "save_metrics_settings",
                args: vec![("settings", ty::<MetricsSettings>())],
                ret: ty::<MetricsSettings>(),
                imports: vec![ty::<MetricsSettings>()],
                generic: false,
            },
            // N5 UX tickets (UX-02/04/05/06/07/08).
            Cmd {
                name: "preview_provider_switch",
                args: vec![("app", ty::<String>()), ("id", ty::<String>())],
                ret: ty::<LiveChangePreview>(),
                imports: vec![ty::<LiveChangePreview>()],
                generic: false,
            },
            Cmd {
                name: "delete_providers_bulk",
                args: vec![("app", ty::<String>()), ("ids", "string[]".to_string())],
                ret: ty::<BulkDeleteResult>(),
                imports: vec![ty::<BulkDeleteResult>()],
                generic: false,
            },
            Cmd {
                name: "restore_trash_items",
                args: vec![("ids", "string[]".to_string())],
                ret: format!("{}[]", ty::<BulkFailure>()),
                imports: vec![ty::<BulkFailure>()],
                generic: false,
            },
            Cmd {
                name: "set_providers_failover",
                args: vec![
                    ("app", ty::<String>()),
                    ("ids", "string[]".to_string()),
                    ("inQueue", ty::<bool>()),
                ],
                ret: format!("{}[]", ty::<BulkFailure>()),
                imports: vec![ty::<BulkFailure>()],
                generic: false,
            },
            Cmd {
                name: "export_providers",
                args: vec![("app", ty::<String>()), ("ids", "string[]".to_string())],
                ret: "string | null".to_string(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "update_provider_tags",
                args: vec![
                    ("app", ty::<String>()),
                    ("ids", "string[]".to_string()),
                    ("add", "string[]".to_string()),
                    ("remove", "string[]".to_string()),
                ],
                ret: format!("{}[]", ty::<BulkFailure>()),
                imports: vec![ty::<BulkFailure>()],
                generic: false,
            },
            Cmd {
                name: "get_resource_tags",
                args: vec![],
                ret: ty::<ResourceTags>(),
                imports: vec![ty::<ResourceTags>()],
                generic: false,
            },
            Cmd {
                name: "set_resource_tags",
                args: vec![
                    ("kind", ty::<String>()),
                    ("id", ty::<String>()),
                    ("tags", "string[]".to_string()),
                ],
                ret: ty::<ResourceTags>(),
                imports: vec![ty::<ResourceTags>()],
                generic: false,
            },
            Cmd {
                name: "get_provider_statuses",
                args: vec![("appType", ty::<String>())],
                ret: format!("{}[]", ty::<ProviderRuntimeStatus>()),
                imports: vec![ty::<ProviderRuntimeStatus>()],
                generic: false,
            },
            Cmd {
                name: "scan_import_candidates",
                args: vec![("envFiles?", "string[]".to_string())],
                ret: format!("{}[]", ty::<ImportCandidate>()),
                imports: vec![ty::<ImportCandidate>()],
                generic: false,
            },
            Cmd {
                name: "apply_import_candidates",
                args: vec![
                    ("keys", "string[]".to_string()),
                    ("envFiles?", "string[]".to_string()),
                ],
                ret: ty::<ImportApplyResult>(),
                imports: vec![ty::<ImportApplyResult>()],
                generic: false,
            },
            Cmd {
                name: "detect_installed_clis",
                args: vec![],
                ret: format!("{}[]", ty::<DetectedCli>()),
                imports: vec![ty::<DetectedCli>()],
                generic: false,
            },
            Cmd {
                name: "get_sync_preferences",
                args: vec![],
                ret: ty::<SyncPreferences>(),
                imports: vec![ty::<SyncPreferences>()],
                generic: false,
            },
            Cmd {
                name: "set_sync_preferences",
                args: vec![("prefs", ty::<SyncPreferences>())],
                ret: ty::<SyncPreferences>(),
                imports: vec![ty::<SyncPreferences>()],
                generic: false,
            },
            Cmd {
                name: "sync_now",
                args: vec![(
                    "resolutions?",
                    format!("Record<string, {}>", ty::<ConflictSide>()),
                )],
                ret: ty::<SyncOutcome>(),
                imports: vec![ty::<SyncOutcome>(), ty::<ConflictSide>()],
                generic: false,
            },
            Cmd {
                name: "get_unsynced_change_count",
                args: vec![],
                ret: "number".to_string(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "list_sync_devices",
                args: vec![],
                ret: format!("{}[]", ty::<SyncDevice>()),
                imports: vec![ty::<SyncDevice>()],
                generic: false,
            },
            Cmd {
                name: "rotate_sync_passphrase",
                args: vec![("newPassphrase", ty::<String>())],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "accept_sync_passphrase",
                args: vec![("passphrase", ty::<String>())],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "list_team_subscriptions",
                args: vec![],
                ret: format!("{}[]", ty::<TeamSubscription>()),
                imports: vec![ty::<TeamSubscription>()],
                generic: false,
            },
            Cmd {
                name: "subscribe_team_bundle",
                args: vec![
                    ("name", ty::<String>()),
                    ("url", ty::<String>()),
                    ("publicKey", ty::<String>()),
                ],
                ret: ty::<TeamSubscription>(),
                imports: vec![ty::<TeamSubscription>()],
                generic: false,
            },
            Cmd {
                name: "unsubscribe_team_bundle",
                args: vec![("id", ty::<String>())],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "preview_team_bundle",
                args: vec![("id", ty::<String>())],
                ret: ty::<BundlePreview>(),
                imports: vec![ty::<BundlePreview>()],
                generic: false,
            },
            Cmd {
                name: "apply_team_bundle",
                args: vec![
                    ("id", ty::<String>()),
                    ("bundleVersion", "number".to_string()),
                    ("selected", "string[]".to_string()),
                    (
                        "secrets?",
                        "Record<string, Record<string, string>>".to_string(),
                    ),
                    ("overrides?", "string[]".to_string()),
                ],
                ret: ty::<BundleApplyResult>(),
                imports: vec![ty::<BundleApplyResult>()],
                generic: false,
            },
            Cmd {
                name: "export_team_bundle",
                args: vec![
                    ("team", ty::<String>()),
                    ("bundleVersion", "number".to_string()),
                    ("path", ty::<String>()),
                ],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "get_git_export_settings",
                args: vec![],
                ret: ty::<GitExportSettings>(),
                imports: vec![ty::<GitExportSettings>()],
                generic: false,
            },
            Cmd {
                name: "set_git_export_settings",
                args: vec![("enabled", ty::<bool>()), ("repoPath", ty::<String>())],
                ret: ty::<GitExportSettings>(),
                imports: vec![ty::<GitExportSettings>()],
                generic: false,
            },
            Cmd {
                name: "run_git_export",
                args: vec![],
                ret: ty::<GitExportResult>(),
                imports: vec![ty::<GitExportResult>()],
                generic: false,
            },
            Cmd {
                name: "import_git_config",
                args: vec![("path?", ty::<String>())],
                ret: ty::<GitImportResult>(),
                imports: vec![ty::<GitImportResult>()],
                generic: false,
            },
            Cmd {
                name: "get_scheduled_backup_settings",
                args: vec![],
                ret: ty::<ScheduledBackupSettings>(),
                imports: vec![ty::<ScheduledBackupSettings>()],
                generic: false,
            },
            Cmd {
                name: "set_scheduled_backup_settings",
                args: vec![
                    ("enabled", ty::<bool>()),
                    ("folder", ty::<String>()),
                    ("intervalHours", "number".to_string()),
                    ("retain", "number".to_string()),
                    ("passphrase?", ty::<String>()),
                ],
                ret: ty::<ScheduledBackupSettings>(),
                imports: vec![ty::<ScheduledBackupSettings>()],
                generic: false,
            },
            Cmd {
                name: "run_scheduled_backup",
                args: vec![],
                ret: ty::<ScheduledBackupEntry>(),
                imports: vec![ty::<ScheduledBackupEntry>()],
                generic: false,
            },
            Cmd {
                name: "list_scheduled_backups",
                args: vec![],
                ret: format!("{}[]", ty::<ScheduledBackupEntry>()),
                imports: vec![ty::<ScheduledBackupEntry>()],
                generic: false,
            },
            Cmd {
                name: "restore_scheduled_backup",
                args: vec![("fileName", ty::<String>())],
                ret: ty::<String>(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "list_api_key_usages",
                args: vec![],
                ret: format!("{}[]", ty::<KeyUsage>()),
                imports: vec![ty::<KeyUsage>()],
                generic: false,
            },
            Cmd {
                name: "rotate_api_key",
                args: vec![
                    ("keyHash", ty::<String>()),
                    ("newKey", ty::<String>()),
                    ("dryRun", ty::<bool>()),
                ],
                ret: ty::<KeyRotationResult>(),
                imports: vec![ty::<KeyRotationResult>()],
                generic: false,
            },
            Cmd {
                name: "list_prompt_versions",
                args: vec![("app", ty::<String>()), ("promptId", ty::<String>())],
                ret: format!("{}[]", ty::<PromptVersion>()),
                imports: vec![ty::<PromptVersion>()],
                generic: false,
            },
            Cmd {
                name: "get_mcp_registry",
                args: vec![("refresh", ty::<bool>())],
                ret: ty::<McpRegistryInfo>(),
                imports: vec![ty::<McpRegistryInfo>()],
                generic: false,
            },
            Cmd {
                name: "get_mcp_registry_url",
                args: vec![],
                ret: "string | null".into(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "set_mcp_registry_url",
                args: vec![("url", "string | null".into())],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "test_mcp_server",
                args: vec![("id", ty::<String>())],
                ret: ty::<McpHealthResult>(),
                imports: vec![ty::<McpHealthResult>()],
                generic: false,
            },
            Cmd {
                name: "get_mcp_health",
                args: vec![],
                ret: format!("Record<string, {}>", ty::<McpHealthResult>()),
                imports: vec![ty::<McpHealthResult>()],
                generic: false,
            },
            Cmd {
                name: "list_declarative_apps",
                args: vec![],
                ret: format!("{}[]", ty::<DeclarativeAppInfo>()),
                imports: vec![ty::<DeclarativeAppInfo>()],
                generic: false,
            },
            Cmd {
                name: "save_declarative_provider",
                args: vec![
                    ("appId", ty::<String>()),
                    ("provider", ty::<DeclarativeProvider>()),
                ],
                ret: ty::<DeclarativeAppState>(),
                imports: vec![ty::<DeclarativeAppState>(), ty::<DeclarativeProvider>()],
                generic: false,
            },
            Cmd {
                name: "delete_declarative_provider",
                args: vec![("appId", ty::<String>()), ("providerId", ty::<String>())],
                ret: ty::<DeclarativeAppState>(),
                imports: vec![ty::<DeclarativeAppState>()],
                generic: false,
            },
            Cmd {
                name: "switch_declarative_provider",
                args: vec![("appId", ty::<String>()), ("providerId", ty::<String>())],
                ret: ty::<DeclarativeAppState>(),
                imports: vec![ty::<DeclarativeAppState>()],
                generic: false,
            },
            Cmd {
                name: "set_declarative_mcp_servers",
                args: vec![("appId", ty::<String>()), ("serverIds", "string[]".into())],
                ret: ty::<DeclarativeAppState>(),
                imports: vec![ty::<DeclarativeAppState>()],
                generic: false,
            },
            Cmd {
                name: "import_declarative_mcp",
                args: vec![("appId", ty::<String>())],
                ret: "number".into(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "get_proxy_passthrough",
                args: vec![("app", ty::<String>())],
                ret: ty::<PassthroughSettings>(),
                imports: vec![ty::<PassthroughSettings>()],
                generic: false,
            },
            Cmd {
                name: "set_proxy_passthrough_provider",
                args: vec![
                    ("app", ty::<String>()),
                    ("providerId", ty::<String>()),
                    ("entry", ty::<PassthroughEntry>()),
                ],
                ret: ty::<PassthroughSettings>(),
                imports: vec![ty::<PassthroughSettings>(), ty::<PassthroughEntry>()],
                generic: false,
            },
            Cmd {
                name: "set_declarative_proxy_passthrough",
                args: vec![("app", ty::<String>()), ("enabled", ty::<bool>())],
                ret: ty::<PassthroughSettings>(),
                imports: vec![ty::<PassthroughSettings>()],
                generic: false,
            },
            Cmd {
                name: "list_plugins",
                args: vec![],
                ret: format!("{}[]", ty::<PluginInfo>()),
                imports: vec![ty::<PluginInfo>()],
                generic: false,
            },
            Cmd {
                name: "set_plugin_enabled",
                args: vec![("id", ty::<String>()), ("enabled", ty::<bool>())],
                ret: format!("{}[]", ty::<PluginInfo>()),
                imports: vec![ty::<PluginInfo>()],
                generic: false,
            },
            Cmd {
                name: "get_plugins_dir",
                args: vec![],
                ret: ty::<String>(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "get_rollback_info",
                args: vec![],
                ret: format!("{} | null", ty::<RollbackInfo>()),
                imports: vec![ty::<RollbackInfo>()],
                generic: false,
            },
            Cmd {
                name: "rollback_to_previous_version",
                args: vec![],
                ret: ty::<bool>(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "discover_local_models",
                args: vec![],
                ret: format!("{}[]", ty::<LocalServer>()),
                imports: vec![ty::<LocalServer>()],
                generic: false,
            },
            Cmd {
                name: "probe_local_model_server",
                args: vec![
                    ("runtime", ty::<LocalRuntime>()),
                    ("baseUrl", ty::<String>()),
                ],
                ret: format!("{} | null", ty::<LocalServer>()),
                imports: vec![ty::<LocalServer>(), ty::<LocalRuntime>()],
                generic: false,
            },
            Cmd {
                name: "add_local_model_provider",
                args: vec![
                    ("app", ty::<String>()),
                    ("runtime", ty::<LocalRuntime>()),
                    ("baseUrl", ty::<String>()),
                    ("model", ty::<String>()),
                ],
                ret: ty::<Provider>(),
                imports: vec![ty::<Provider>(), ty::<LocalRuntime>()],
                generic: false,
            },
            Cmd {
                name: "get_live_config_drift",
                args: vec![],
                ret: format!("{}[]", ty::<LiveDrift>()),
                imports: vec![ty::<LiveDrift>()],
                generic: false,
            },
            Cmd {
                name: "resolve_live_config_drift",
                args: vec![("app", ty::<String>()), ("action", ty::<String>())],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            // SR-04: crash reporting.
            Cmd {
                name: "get_crash_report_preview",
                args: vec![],
                ret: ty::<CrashReportPreview>(),
                imports: vec![ty::<CrashReportPreview>()],
                generic: false,
            },
            Cmd {
                name: "send_crash_report",
                args: vec![("payload", ty::<String>())],
                ret: void(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "get_crash_diagnostics",
                args: vec![],
                ret: ty::<String>(),
                imports: vec![],
                generic: false,
            },
            // SR-05: database integrity / recovery.
            Cmd {
                name: "get_db_integrity_status",
                args: vec![],
                ret: format!("{} | null", ty::<IntegrityReport>()),
                imports: vec![ty::<IntegrityReport>()],
                generic: false,
            },
            Cmd {
                name: "check_db_integrity",
                args: vec![],
                ret: ty::<IntegrityReport>(),
                imports: vec![ty::<IntegrityReport>()],
                generic: false,
            },
            Cmd {
                name: "recover_db_from_backup",
                args: vec![],
                ret: ty::<String>(),
                imports: vec![],
                generic: false,
            },
            Cmd {
                name: "export_readable_db",
                args: vec![("path", ty::<String>())],
                ret: ty::<ReadableExport>(),
                imports: vec![ty::<ReadableExport>()],
                generic: false,
            },
            Cmd {
                name: "recover_db_start_fresh",
                args: vec![],
                ret: "string | null".to_string(),
                imports: vec![],
                generic: false,
            },
            // UX-11: session full-text search.
            Cmd {
                name: "search_sessions",
                args: vec![("query", ty::<String>()), ("limit?", "number".to_string())],
                ret: ty::<SessionSearchResult>(),
                imports: vec![ty::<SessionSearchResult>()],
                generic: false,
            },
            Cmd {
                name: "get_session_search_status",
                args: vec![],
                ret: ty::<SessionSearchStatus>(),
                imports: vec![ty::<SessionSearchStatus>()],
                generic: false,
            },
            // UX-13: cost per session.
            Cmd {
                name: "get_session_costs",
                args: vec![],
                ret: format!("{}[]", ty::<SessionCost>()),
                imports: vec![ty::<SessionCost>()],
                generic: false,
            },
            Cmd {
                name: "set_session_search_enabled",
                args: vec![("enabled", ty::<bool>())],
                ret: ty::<SessionSearchStatus>(),
                imports: vec![ty::<SessionSearchStatus>()],
                generic: false,
            },
        ]
    }

    fn camel(snake: &str) -> String {
        let mut out = String::new();
        let mut up = false;
        for c in snake.chars() {
            if c == '_' {
                up = true;
            } else if up {
                out.extend(c.to_uppercase());
                up = false;
            } else {
                out.push(c);
            }
        }
        out
    }

    pub(super) fn render() -> String {
        let cmds = commands();
        let obj_cmds = object_commands::object_commands();
        let mut imports: Vec<String> = cmds.iter().flat_map(|c| c.imports.clone()).collect();
        imports.extend(obj_cmds.iter().flat_map(object_commands::referenced_types));
        imports.sort();
        imports.dedup();
        let mut out = String::from(
            "// This file was generated by src-tauri/src/ipc_bindings.rs (REF-04). Do not edit manually.\n\nimport { invoke } from \"@/lib/tauri\";\n",
        );
        for i in &imports {
            out.push_str(&format!("import type {{ {i} }} from \"./{i}\";\n"));
        }
        out.push_str("\n/** Typed wrappers for backend commands. */\nexport const commands = {\n");
        for c in &cmds {
            // Generic commands: each imported DTO becomes a defaulted type
            // parameter (`T0 = Provider`) used in place of the DTO name, so
            // frontend types that refine the generated ones can be passed.
            let mut tparams: Vec<String> = Vec::new();
            let mut subst = |t: &str| -> String {
                let mut t = t.to_string();
                if c.generic {
                    for (i, dto) in c.imports.iter().enumerate() {
                        if t.contains(dto.as_str()) {
                            let p = format!("T{i}");
                            let decl = format!("{p} = {dto}");
                            if !tparams.contains(&decl) {
                                tparams.push(decl);
                            }
                            t = t.replace(dto.as_str(), &p);
                        }
                    }
                }
                t
            };
            let params = c
                .args
                .iter()
                .map(|(n, t)| format!("{n}: {}", subst(t)))
                .collect::<Vec<_>>()
                .join(", ");
            let ret = subst(&c.ret);
            let payload = if c.args.is_empty() {
                String::new()
            } else {
                format!(
                    ", {{ {} }}",
                    c.args
                        .iter()
                        .map(|(n, _)| n.trim_end_matches('?'))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let generics = if tparams.is_empty() {
                String::new()
            } else {
                format!("<{}>", tparams.join(", "))
            };
            out.push_str(&format!(
                "  {}: {generics}({params}) => invoke<{ret}>(\"{}\"{payload}),\n",
                camel(c.name),
                c.name
            ));
        }
        // NX-05: object-argument wrappers for the rest of the UI's commands.
        for c in &obj_cmds {
            out.push_str(&object_commands::render(c, &camel(c.name)));
        }
        out.push_str("};\n");
        out
    }

    #[test]
    fn export_command_bindings() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/types/generated/commands.ts");
        let rendered = render();
        if std::fs::read_to_string(&path).ok().as_deref() != Some(rendered.as_str()) {
            std::fs::write(&path, rendered).expect("write commands.ts");
        }
        let json_path = path.with_file_name("JsonValue.ts");
        let json_ts = object_commands::JSON_VALUE_TS;
        if std::fs::read_to_string(&json_path).ok().as_deref() != Some(json_ts) {
            std::fs::write(&json_path, json_ts).expect("write JsonValue.ts");
        }
    }

    /// Every registered command name, from `generate_handler!` in lib.rs
    /// (QA-06: lets the MSW test mocks be generated and checked for drift).
    pub(super) fn registered_commands() -> Vec<String> {
        let src = include_str!("lib.rs");
        let start = src
            .find("generate_handler![")
            .expect("generate_handler! in lib.rs");
        let end = start + src[start..].find(']').expect("end of generate_handler!");
        // Drop `// …` comments first: they may contain `,` or `::`. Names are
        // any Rust identifier (NX-05: `queryProviderUsage` and
        // `testUsageScript` are camelCase and used to be dropped).
        let list: String = src[start + "generate_handler![".len()..end]
            .lines()
            .map(|line| line.split("//").next().unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n");
        let mut names: Vec<String> = list
            .split(',')
            .filter_map(|item| {
                let name = item.trim().rsplit("::").next()?.trim();
                let ident = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                ident.then(|| name.to_string())
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    #[test]
    fn export_command_names() {
        let names = registered_commands();
        assert!(names.len() > 200, "parsed {} commands", names.len());
        let mut out = String::from(
            "// This file was generated by src-tauri/src/ipc_bindings.rs (QA-06). Do not edit manually.\n\n/** Every command registered with `tauri::generate_handler!`. */\nexport const COMMAND_NAMES = [\n",
        );
        for n in &names {
            out.push_str(&format!("  \"{n}\",\n"));
        }
        out.push_str("] as const;\n\nexport type CommandName = (typeof COMMAND_NAMES)[number];\n");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/types/generated/commandNames.ts");
        if std::fs::read_to_string(&path).ok().as_deref() != Some(out.as_str()) {
            std::fs::write(&path, out).expect("write commandNames.ts");
        }
    }
}
