/**
 * Typed Tauri command map (CCS-214).
 *
 * Every command the frontend calls is listed here with its argument object
 * and result type; `typedInvoke` is the only way src/lib/api calls the
 * backend. tests/lib/commands.test.ts checks the names against the
 * `generate_handler!` list in src-tauri/src/lib.rs.
 *
 * Argument and result types come from src/types/generated/ipc.ts, generated
 * from the Rust serde types (CCS-616), through the feature type modules.
 *
 * Commands without arguments use `args: void`.
 */
import { invoke } from "@tauri-apps/api/core";
import { recordIpcCall } from "@/lib/diagnostics";
import type {
  DiagnosticsExport,
  ProviderKeyMigration,
  ProviderKeyStorageStatus,
} from "@/types/generated/ipc";
import type { AppType as ConfigAppType } from "./config";
import type {
  ManagedAuthAccount,
  ManagedAuthDeviceCodeResponse,
  ManagedAuthProvider,
  ManagedAuthStatus,
} from "./auth";
import type { ProviderHealthDashboard } from "./health";
import type { QuickSwitchApp } from "./quickSwitch";
import type {
  StreamCheckConfig,
  StreamCheckResult,
} from "./connectivity-check";
import type {
  CopilotAuthStatus,
  CopilotDeviceCodeResponse,
  CopilotModel,
  CopilotUsageResponse,
  GitHubAccount,
} from "./copilot";
import type { DeepLinkImportRequest, ImportResult } from "./deeplink";
import type {
  DetectedProxy,
  ProxyTestResult,
  UpstreamProxyStatus,
} from "./globalProxy";
import type {
  SettingsRecoveryNotice,
  SkillsMigrationResult,
} from "./migration";
import type { ManagedOverview } from "./managedSettings";
import type { BackupScheduleStatus } from "./backupSchedule";
import type {
  FullExportSummary,
  FullRestoreReport,
  UnresolvedKeyRef,
} from "./fullBackup";
import type {
  OutdatedPackScript,
  PackPreset,
  PackScriptUpdateReport,
  PackSummary,
} from "./packs";
import type { SessionExportFormat, SessionTrashEntry } from "./sessionTrash";
import type { FetchedModel } from "./model-fetch";
import type { Profile, ProfileScope, ProfilesResponse } from "./profiles";
import type { Prompt } from "./prompts";
import type { McpHealth } from "./mcp";
import type {
  BundleSelection,
  SigningKeyInfo,
  TeamBundleImportResult,
  TeamBundlePreview,
} from "./teamBundles";
import type { TrustedSigningKey, TrustPurpose } from "./trust";
import type {
  ClaudeDesktopDefaultRoute,
  ClaudeDesktopStatus,
  ProviderSortUpdate,
  SwitchResult,
  SwitchPreview,
  OperationPreview,
  PreviewOp,
  SwitchHistoryEntry,
  SwitchHistoryFileDiff,
  SwitchRevertResult,
  SwitchRevertTarget,
  ProjectBinding,
  ProjectBindingMode,
} from "./providers";
import type { DeleteSessionOptions, DeleteSessionResult } from "./sessions";
import type {
  BackupEntry,
  CodexUnifyHistoryRestoreResult,
  ConfigTransferResult,
  GeminiSettingsDiagnosis,
  LogConfig,
  OptimizerConfig,
  RectifierConfig,
  RemoteSnapshotHistoryEntry,
  SyncEncryptionStatus,
  SyncTarget,
  ToolInstallationReport,
  WebDavSyncResult,
  WebDavTestResult,
} from "./settings";
import type {
  DiscoverableSkill,
  ImportSkillSelection,
  InstalledSkill,
  MigrationResult,
  Skill,
  SkillBackupEntry,
  SkillFileDiff,
  SkillRepo,
  SkillUninstallResult,
  SkillUpdateInfo,
  SkillsShSearchResult,
  UnmanagedSkill,
} from "./skills";
import type { InitErrorPayload } from "./system";
import type { AppId } from "./types";
import type { EndpointLatencyResult } from "./vscode";
import type { AppUpdateInfo } from "@/lib/updater";
import type { DailyMemoryFileInfo, DailyMemorySearchResult } from "./workspace";
import type { TemplateType } from "@/config/constants";
import type {
  CustomEndpoint,
  HermesMemoryKind,
  HermesMemoryLimits,
  HermesModelConfig,
  McpConfigResponse,
  McpServer,
  McpServerSpec,
  McpServersMap,
  McpStatus,
  OpenClawAgentsDefaults,
  OpenClawDefaultModel,
  OpenClawEnvConfig,
  OpenClawHealthWarning,
  OpenClawModelCatalogEntry,
  OpenClawToolsConfig,
  OpenClawWriteOutcome,
  Provider,
  RemoteSnapshotInfo,
  S3SyncSettings,
  SessionManagerConfig,
  SessionManagerSettings,
  SessionMessage,
  SessionMessagePage,
  SessionMeta,
  SessionProviderScanStatus,
  SessionSearchHit,
  Settings,
  UniversalProvider,
  UniversalProvidersMap,
  UsageResult,
  WebDavSyncSettings,
} from "@/types";
import type { BackupInfo, EnvConflict } from "@/types/env";
import type { OmoLocalFileData } from "@/types/omo";
import type {
  AppProxyConfig,
  CircuitBreakerConfig,
  CircuitBreakerStats,
  FailoverQueueItem,
  GlobalProxyConfig,
  ProviderHealth,
  ProxyConfig,
  ProxyServerInfo,
  ProxyStatus,
  ProxyTakeoverStatus,
  ProxyMetricsSnapshot,
  InspectorSummary,
  InspectorEntry,
  CreatedInboundKey,
  InboundKeyInput,
  InboundKeyView,
} from "@/types/proxy";
import type {
  AppPolicy,
  BudgetStatus,
  CooldownView,
  LimitUsage,
  RateLimitSnapshot,
  ShadowCandidateReport,
  RoutingJournalEntry,
  RoutingPolicy,
  RoutingPreview,
  RoutingPreviewRequest,
} from "@/types/routing";
import type { SubscriptionQuota } from "@/types/subscription";
import type {
  DailyStats,
  DataSourceSummary,
  InboundKeyStats,
  LogFilters,
  UsageExportFormat,
  UsageExportKind,
  UsageExportResult,
  ModelPricing,
  ModelStats,
  PaginatedLogs,
  ProviderLimitStatus,
  ProviderStats,
  RequestLog,
  SessionSyncResult,
  UsageSummary,
  UsageSummaryByApp,
} from "@/types/usage";

/** Where OAuth tokens and sync passwords are stored (CCS-304). */
export type SecretStorageBackend = "keychain" | "file";

/** Provider API key storage state and keychain migration result (CCS-304). */
export type {
  ProviderKeyMigration,
  ProviderKeyStorageStatus,
} from "@/types/generated/ipc";

export interface Commands {
  add_custom_endpoint: {
    args: { app: AppId; providerId: string; url: string };
    result: unknown;
  };
  add_provider: {
    args: { provider: Provider; app: AppId; addToLive: boolean | undefined };
    result: boolean;
  };
  add_skill_repo: {
    args: { repo: SkillRepo };
    result: boolean;
  };
  add_to_failover_queue: {
    args: { appType: string; providerId: string };
    result: void;
  };
  apply_claude_onboarding_skip: {
    args: void;
    result: boolean;
  };
  apply_claude_plugin_config: {
    args: { official: boolean };
    result: boolean;
  };
  apply_profile: {
    args: { id: string; scope: ProfileScope };
    result: string[];
  };
  auth_get_status: {
    args: { authProvider: ManagedAuthProvider };
    result: ManagedAuthStatus;
  };
  auth_list_accounts: {
    args: { authProvider: ManagedAuthProvider };
    result: ManagedAuthAccount[];
  };
  auth_logout: {
    args: { authProvider: ManagedAuthProvider };
    result: void;
  };
  auth_poll_for_account: {
    args: {
      authProvider: ManagedAuthProvider;
      deviceCode: string;
      githubDomain: string | null;
    };
    result: ManagedAuthAccount | null;
  };
  auth_remove_account: {
    args: { authProvider: ManagedAuthProvider; accountId: string };
    result: void;
  };
  auth_set_default_account: {
    args: { authProvider: ManagedAuthProvider; accountId: string };
    result: void;
  };
  auth_start_login: {
    args: { authProvider: ManagedAuthProvider; githubDomain: string | null };
    result: ManagedAuthDeviceCodeResponse;
  };
  check_app_update: {
    args: { timeoutMs?: number };
    result: AppUpdateInfo | null;
  };
  check_app_update_available: {
    args: void;
    result: string | null;
  };
  check_env_conflicts: {
    args: { app: string };
    result: EnvConflict[];
  };
  check_for_updates: {
    args: void;
    result: unknown;
  };
  check_provider_limits: {
    args: { providerId: string; appType: string };
    result: ProviderLimitStatus;
  };
  check_skill_updates: {
    args: void;
    result: SkillUpdateInfo[];
  };
  clear_claude_onboarding_skip: {
    args: void;
    result: boolean;
  };
  clear_current_profile: {
    args: { scope: ProfileScope };
    result: void;
  };
  copilot_get_auth_status: {
    args: void;
    result: CopilotAuthStatus;
  };
  copilot_get_models: {
    args: void;
    result: CopilotModel[];
  };
  copilot_get_models_for_account: {
    args: { accountId: string };
    result: CopilotModel[];
  };
  copilot_get_usage: {
    args: void;
    result: CopilotUsageResponse;
  };
  copilot_get_usage_for_account: {
    args: { accountId: string };
    result: CopilotUsageResponse;
  };
  copilot_is_authenticated: {
    args: void;
    result: boolean;
  };
  copilot_list_accounts: {
    args: void;
    result: GitHubAccount[];
  };
  copilot_logout: {
    args: void;
    result: void;
  };
  copilot_poll_for_account: {
    args: { deviceCode: string };
    result: GitHubAccount | null;
  };
  copilot_poll_for_auth: {
    args: { deviceCode: string };
    result: boolean;
  };
  copilot_remove_account: {
    args: { accountId: string };
    result: void;
  };
  copilot_set_default_account: {
    args: { accountId: string };
    result: void;
  };
  copilot_start_device_flow: {
    args: void;
    result: CopilotDeviceCodeResponse;
  };
  copy_text_to_clipboard: {
    args: { text: string };
    result: unknown;
  };
  create_db_backup: {
    args: void;
    result: string;
  };
  create_profile: {
    args: { name: string; scope: ProfileScope };
    result: Profile;
  };
  delete_claude_mcp_server: {
    args: { id: string };
    result: boolean;
  };
  delete_daily_memory_file: {
    args: { filename: string };
    result: void;
  };
  delete_db_backup: {
    args: { filename: string };
    result: unknown;
  };
  delete_env_vars: {
    args: { conflicts: EnvConflict[] };
    result: BackupInfo;
  };
  delete_mcp_server: {
    args: { id: string };
    result: boolean;
  };
  delete_mcp_server_in_config: {
    args: { syncOtherSide?: boolean | undefined; app: AppId; id: string };
    result: boolean;
  };
  delete_model_pricing: {
    args: { modelId: string };
    result: void;
  };
  delete_profile: {
    args: { id: string };
    result: void;
  };
  delete_prompt: {
    args: { app: AppId; id: string };
    result: void;
  };
  delete_provider: {
    args: { id: string; app: AppId };
    result: boolean;
  };
  delete_session: {
    args: {
      providerId: string;
      sessionId: string;
      sourcePath: string;
      /** Skip the trash (CCS-722). */
      permanent?: boolean;
    };
    result: boolean;
  };
  delete_sessions: {
    args: { items: DeleteSessionOptions[] };
    result: DeleteSessionResult[];
  };
  delete_skill_backup: {
    args: { backupId: string };
    result: boolean;
  };
  delete_universal_provider: {
    args: { id: string };
    result: boolean;
  };
  disable_current_omo: {
    args: void;
    result: void;
  };
  disable_current_omo_slim: {
    args: void;
    result: void;
  };
  discover_available_skills: {
    args: void;
    result: DiscoverableSkill[];
  };
  enable_prompt: {
    args: { app: AppId; id: string };
    result: void;
  };
  ensure_claude_desktop_official_provider: {
    args: void;
    result: boolean;
  };
  ensure_codex_official_provider: {
    args: void;
    result: boolean;
  };
  export_diagnostics: {
    args: void;
    result: DiagnosticsExport | null;
  };
  export_config_to_file: {
    args: { filePath: string };
    result: ConfigTransferResult;
  };
  extract_common_config_snippet: {
    args: Record<string, unknown>;
    result: string;
  };
  fetch_models_for_config: {
    args: {
      baseUrl: string;
      apiKey: string;
      isFullUrl: boolean | undefined;
      modelsUrl: string | undefined;
      customUserAgent: string | undefined;
      apiFormat: "openai" | "anthropic" | "gemini" | undefined;
      providerId?: string;
    };
    result: FetchedModel[];
  };
  get_app_config_dir_override: {
    args: void;
    result: string | null;
  };
  get_app_config_path: {
    args: void;
    result: string;
  };
  get_auto_failover_enabled: {
    args: { appType: string };
    result: boolean;
  };
  get_auto_launch_status: {
    args: void;
    result: boolean;
  };
  get_available_providers_for_failover: {
    args: { appType: string };
    result: Provider[];
  };
  get_balance: {
    args: { baseUrl: string; apiKey: string };
    result: import("@/types").UsageResult;
  };
  get_circuit_breaker_config: {
    args: void;
    result: CircuitBreakerConfig;
  };
  get_circuit_breaker_stats: {
    args: { providerId: string; appType: string };
    result: CircuitBreakerStats | null;
  };
  get_claude_code_config_path: {
    args: void;
    result: string;
  };
  get_claude_common_config_snippet: {
    args: void;
    result: string | null;
  };
  get_claude_desktop_default_routes: {
    args: void;
    result: ClaudeDesktopDefaultRoute[];
  };
  get_claude_desktop_status: {
    args: void;
    result: ClaudeDesktopStatus;
  };
  get_claude_mcp_status: {
    args: void;
    result: McpStatus;
  };
  get_codex_oauth_models: {
    args: { accountId: string | null };
    result: FetchedModel[];
  };
  get_codex_oauth_quota: {
    args: { accountId: string | null };
    result: SubscriptionQuota;
  };
  get_coding_plan_quota: {
    args: {
      baseUrl: string;
      apiKey: string;
      accessKeyId: string | undefined;
      secretAccessKey: string | undefined;
      codingPlanProvider: string | undefined;
      teamOrganizationId: string | undefined;
      teamProjectId: string | undefined;
    };
    result: SubscriptionQuota;
  };
  get_common_config_snippet: {
    args: { appType: ConfigAppType };
    result: string | null;
  };
  get_config_dir: {
    args: { app: AppId };
    result: string;
  };
  get_current_omo_provider_id: {
    args: void;
    result: string;
  };
  get_current_omo_slim_provider_id: {
    args: void;
    result: string;
  };
  get_current_prompt_file_content: {
    args: { app: AppId };
    result: string | null;
  };
  get_current_provider: {
    args: { app: AppId };
    result: string;
  };
  get_custom_endpoints: {
    args: { app: AppId; providerId: string };
    result: CustomEndpoint[];
  };
  get_default_cost_multiplier: {
    args: { appType: string };
    result: string;
  };
  get_failover_queue: {
    args: { appType: string };
    result: FailoverQueueItem[];
  };
  get_global_proxy_config: {
    args: void;
    result: GlobalProxyConfig;
  };
  get_global_proxy_url: {
    args: void;
    result: string | null;
  };
  get_hermes_live_provider_ids: {
    args: void;
    result: string[];
  };
  get_hermes_memory: {
    args: { kind: HermesMemoryKind };
    result: string;
  };
  get_hermes_memory_limits: {
    args: void;
    result: HermesMemoryLimits;
  };
  get_hermes_model_config: {
    args: void;
    result: HermesModelConfig | null;
  };
  get_init_error: {
    args: void;
    result: InitErrorPayload | null;
  };
  get_installed_skills: {
    args: void;
    result: InstalledSkill[];
  };
  get_log_config: {
    args: void;
    result: LogConfig;
  };
  get_managed_settings_overview: {
    args: { app: string };
    result: ManagedOverview;
  };
  get_backup_schedule_status: {
    args: void;
    result: BackupScheduleStatus;
  };
  run_scheduled_backup_now: {
    args: void;
    result: BackupScheduleStatus;
  };
  import_encrypted_backup: {
    args: { filePath?: string };
    result: string | null;
  };
  export_full_backup: {
    args: { passphrase: string; filePath?: string };
    result: FullExportSummary | null;
  };
  restore_full_backup: {
    args: { passphrase?: string; filePath?: string };
    result: FullRestoreReport | null;
  };
  list_unresolved_key_refs: {
    args: void;
    result: UnresolvedKeyRef[];
  };
  reenter_provider_key: {
    args: { app: string; providerId: string; refId: string; key: string };
    result: void;
  };
  list_session_trash: {
    args: void;
    result: SessionTrashEntry[];
  };
  restore_session_from_trash: {
    args: { id: string };
    result: SessionTrashEntry;
  };
  purge_session_trash: {
    args: { id?: string };
    result: number;
  };
  list_packs: {
    args: void;
    result: PackSummary[];
  };
  get_pack_presets: {
    args: void;
    result: PackPreset[];
  };
  preview_pack_url: {
    args: { url: string };
    result: PackSummary;
  };
  preview_pack_file: {
    args: void;
    result: PackSummary | null;
  };
  install_staged_pack: {
    args: { sha256: string; allowDowngrade?: boolean };
    result: PackSummary;
  };
  list_outdated_pack_scripts: {
    args: void;
    result: OutdatedPackScript[];
  };
  update_pack_attached_scripts: {
    args: { packId?: string };
    result: PackScriptUpdateReport;
  };
  uninstall_pack: {
    args: { id: string };
    result: void;
  };
  apply_pack_usage_script: {
    args: { packId: string; scriptId: string; app: string; providerId: string };
    result: void;
  };
  export_session: {
    args: {
      providerId: string;
      sessionId: string;
      sourcePath: string;
      format: SessionExportFormat;
      title?: string;
      projectDir?: string;
    };
    result: string | null;
  };
  get_mcp_config: {
    args: { app: AppId };
    result: McpConfigResponse;
  };
  get_mcp_servers: {
    args: void;
    result: McpServersMap;
  };
  get_migration_result: {
    args: void;
    result: boolean;
  };
  get_model_pricing: {
    args: void;
    result: ModelPricing[];
  };
  get_inbound_key_stats: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
    };
    result: InboundKeyStats[];
  };
  get_model_stats: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: ModelStats[];
  };
  get_openclaw_agents_defaults: {
    args: void;
    result: OpenClawAgentsDefaults | null;
  };
  get_openclaw_default_model: {
    args: void;
    result: OpenClawDefaultModel | null;
  };
  get_openclaw_env: {
    args: void;
    result: OpenClawEnvConfig;
  };
  get_openclaw_live_provider: {
    args: { providerId: string };
    result: Record<string, unknown> | null;
  };
  get_openclaw_live_provider_ids: {
    args: void;
    result: string[];
  };
  get_openclaw_model_catalog: {
    args: void;
    result: Record<string, OpenClawModelCatalogEntry> | null;
  };
  get_openclaw_tools: {
    args: void;
    result: OpenClawToolsConfig;
  };
  get_opencode_live_provider_ids: {
    args: void;
    result: string[];
  };
  get_optimizer_config: {
    args: void;
    result: OptimizerConfig;
  };
  get_pricing_model_source: {
    args: { appType: string };
    result: string;
  };
  get_prompts: {
    args: { app: AppId };
    result: Record<string, Prompt>;
  };
  get_provider_health: {
    args: { providerId: string; appType: string };
    result: ProviderHealth;
  };
  get_all_provider_health: {
    args: { appType: string };
    result: ProviderHealth[];
  };
  get_provider_health_dashboard: {
    args: void;
    result: ProviderHealthDashboard;
  };
  get_quick_switch_entries: {
    args: void;
    result: QuickSwitchApp[];
  };
  quick_switch_provider: {
    args: { app: AppId; providerId: string };
    result: void;
  };
  set_provider_pinned: {
    args: { app: AppId; providerId: string; pinned: boolean };
    result: string[];
  };
  apply_profile_to_all_apps: {
    args: { profileId: string };
    result: string[];
  };
  set_mini_switcher_hotkey: {
    args: { hotkey: string | null };
    result: string | null;
  };
  show_mini_switcher: {
    args: void;
    result: void;
  };
  hide_mini_switcher: {
    args: void;
    result: void;
  };
  get_provider_stats: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: ProviderStats[];
  };
  get_providers: {
    args: { app: AppId };
    result: Record<string, Provider>;
  };
  get_proxy_config: {
    args: void;
    result: ProxyConfig;
  };
  get_proxy_config_for_app: {
    args: { appType: string };
    result: AppProxyConfig;
  };
  get_provider_cooldowns: {
    args: { appType: string };
    result: CooldownView[];
  };
  clear_provider_cooldown: {
    args: { appType: string; providerId: string };
    result: void;
  };
  get_routing_journal: {
    args: {
      appType: string | null;
      traceId: string | null;
      limit: number | null;
    };
    result: RoutingJournalEntry[];
  };
  get_routing_policy: {
    args: void;
    result: RoutingPolicy;
  };
  set_routing_policy: {
    args: { policy: RoutingPolicy };
    result: void;
  };
  set_app_routing_policy: {
    args: { appType: string; policy: AppPolicy };
    result: void;
  };
  get_budget_status: {
    args: { appType: string };
    result: BudgetStatus;
  };
  preview_routing: {
    args: { appType: string; request: RoutingPreviewRequest };
    result: RoutingPreview;
  };
  get_rate_limit_headers: {
    args: { appType: string };
    result: RateLimitSnapshot[];
  };
  get_provider_limit_usage: {
    args: { appType: string };
    result: LimitUsage[];
  };
  get_shadow_report: {
    args: { appType: string };
    result: ShadowCandidateReport[];
  };
  clear_shadow_report: {
    args: { appType: string };
    result: void;
  };
  export_shadow_samples: {
    args: { appType: string };
    result: string | null;
  };
  get_proxy_metrics: {
    args: void;
    result: ProxyMetricsSnapshot;
  };
  list_inbound_keys: {
    args: void;
    result: InboundKeyView[];
  };
  create_inbound_key: {
    args: { input: InboundKeyInput };
    result: CreatedInboundKey;
  };
  update_inbound_key: {
    args: { id: string; input: InboundKeyInput };
    result: InboundKeyView;
  };
  delete_inbound_key: {
    args: { id: string };
    result: boolean;
  };
  rotate_inbound_key: {
    args: { id: string; graceMinutes: number };
    result: CreatedInboundKey;
  };
  rotate_claude_desktop_gateway_token: {
    args: void;
    result: boolean;
  };
  set_request_inspector_enabled: {
    args: { enabled: boolean };
    result: boolean;
  };
  get_request_inspector_enabled: {
    args: void;
    result: boolean;
  };
  list_inspected_requests: {
    args: void;
    result: InspectorSummary[];
  };
  get_inspected_request: {
    args: { traceId: string };
    result: InspectorEntry | null;
  };
  clear_inspected_requests: {
    args: void;
    result: void;
  };
  export_inspected_requests: {
    args: void;
    /** Redacted JSON bundle for bug reports. */
    result: unknown;
  };
  get_proxy_status: {
    args: void;
    result: ProxyStatus;
  };
  get_proxy_takeover_status: {
    args: void;
    result: ProxyTakeoverStatus;
  };
  get_rectifier_config: {
    args: void;
    result: RectifierConfig;
  };
  get_request_detail: {
    args: { requestId: string };
    result: RequestLog | null;
  };
  get_request_logs: {
    args: { filters: LogFilters; page: number; pageSize: number };
    result: PaginatedLogs;
  };
  export_usage: {
    args: {
      kind: UsageExportKind;
      format: UsageExportFormat;
      filters: LogFilters;
    };
    result: UsageExportResult | null;
  };
  get_session_messages: {
    args: { providerId: string; sourcePath: string };
    result: SessionMessage[];
  };
  get_session_messages_page: {
    args: {
      providerId: string;
      sourcePath: string;
      offset: number;
      limit: number;
    };
    result: SessionMessagePage;
  };
  get_session_scan_status: {
    args: void;
    result: SessionProviderScanStatus[];
  };
  get_session_manager_settings: {
    args: void;
    result: SessionManagerConfig;
  };
  save_session_manager_settings: {
    args: { settings: SessionManagerSettings };
    result: boolean;
  };
  search_sessions: {
    args: { query: string; providerId?: string; limit?: number };
    result: SessionSearchHit[];
  };
  get_secret_storage_backend: {
    args: void;
    result: SecretStorageBackend;
  };
  get_provider_key_storage: {
    args: void;
    result: ProviderKeyStorageStatus;
  };
  set_provider_key_storage: {
    args: { enabled: boolean };
    result: ProviderKeyMigration;
  };
  get_settings: {
    args: void;
    result: Settings;
  };
  get_settings_recovery_notice: {
    args: void;
    result: SettingsRecoveryNotice | null;
  };
  get_skill_backups: {
    args: void;
    result: SkillBackupEntry[];
  };
  get_skill_repos: {
    args: void;
    result: SkillRepo[];
  };
  get_skills: {
    args: void;
    result: Skill[];
  };
  get_skills_for_app: {
    args: {
      app:
        | "claude-desktop"
        | "codex"
        | "gemini"
        | "grokbuild"
        | "opencode"
        | "openclaw"
        | "hermes";
    };
    result: Skill[];
  };
  get_skills_migration_result: {
    args: void;
    result: SkillsMigrationResult | null;
  };
  get_stream_check_config: {
    args: void;
    result: StreamCheckConfig;
  };
  get_subscription_quota: {
    args: { tool: string };
    result: SubscriptionQuota;
  };
  get_tool_versions: {
    args: {
      tools: string[] | undefined;
      wslShellByTool:
        | Record<
            string,
            { wslShell?: string | null; wslShellFlag?: string | null }
          >
        | undefined;
    };
    result: {
      name: string;
      version: string | null;
      latest_version: string | null;
      error: string | null;
      installed_but_broken: boolean;
      env_type: "windows" | "wsl" | "macos" | "linux" | "unknown";
      wsl_distro: string | null;
    }[];
  };
  get_universal_provider: {
    args: { id: string };
    result: UniversalProvider | null;
  };
  get_universal_providers: {
    args: void;
    result: UniversalProvidersMap;
  };
  get_upstream_proxy_status: {
    args: void;
    result: UpstreamProxyStatus;
  };
  get_usage_data_sources: {
    args: void;
    result: DataSourceSummary[];
  };
  get_usage_summary: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: UsageSummary;
  };
  get_usage_summary_by_app: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: UsageSummaryByApp[];
  };
  get_usage_trends: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: DailyStats[];
  };
  has_codex_unify_history_backup: {
    args: void;
    result: boolean;
  };
  import_claude_desktop_providers_from_claude: {
    args: void;
    result: number;
  };
  import_config_from_file: {
    args: { filePath: string };
    result: ConfigTransferResult;
  };
  import_default_config: {
    args: { app: AppId };
    result: boolean;
  };
  import_from_deeplink_unified: {
    args: { request: DeepLinkImportRequest };
    result: ImportResult;
  };
  import_hermes_providers_from_live: {
    args: void;
    result: number;
  };
  import_mcp_from_apps: {
    args: void;
    result: number;
  };
  import_openclaw_providers_from_live: {
    args: void;
    result: number;
  };
  import_opencode_providers_from_live: {
    args: void;
    result: number;
  };
  import_prompt_from_file: {
    args: { app: AppId };
    result: string;
  };
  import_skills_from_apps: {
    args: { imports: ImportSkillSelection[] };
    result: InstalledSkill[];
  };
  install_skill: {
    args: { directory: string };
    result: boolean;
  };
  install_skill_for_app: {
    args: {
      app:
        | "claude-desktop"
        | "codex"
        | "gemini"
        | "grokbuild"
        | "opencode"
        | "openclaw"
        | "hermes";
      directory: string;
    };
    result: boolean;
  };
  install_skill_unified: {
    args: { skill: DiscoverableSkill; currentApp: AppId };
    result: InstalledSkill;
  };
  install_skills_from_zip: {
    args: { filePath: string; currentApp: AppId };
    result: InstalledSkill[];
  };
  install_update_and_restart: {
    args: void;
    result: boolean;
  };
  is_live_takeover_active: {
    args: void;
    result: boolean;
  };
  is_portable_mode: {
    args: void;
    result: boolean;
  };
  is_proxy_running: {
    args: void;
    result: boolean;
  };
  launch_hermes_dashboard: {
    args: void;
    result: unknown;
  };
  launch_session_terminal: {
    args: {
      providerId: string;
      sessionId: string;
      cwd: string | null | undefined;
      customConfig: string | null | undefined;
    };
    result: boolean;
  };
  list_daily_memory_files: {
    args: void;
    result: DailyMemoryFileInfo[];
  };
  list_db_backups: {
    args: void;
    result: BackupEntry[];
  };
  list_profiles: {
    args: void;
    result: ProfilesResponse;
  };
  list_sessions: {
    args: void;
    result: SessionMeta[];
  };
  merge_deeplink_config: {
    args: { request: DeepLinkImportRequest };
    result: DeepLinkImportRequest;
  };
  migrate_skill_storage: {
    args: { target: "cc_switch" | "unified" };
    result: MigrationResult;
  };
  open_app_config_folder: {
    args: void;
    result: unknown;
  };
  open_config_folder: {
    args: { app: AppId };
    result: unknown;
  };
  diagnose_gemini_settings: {
    args: void;
    result: GeminiSettingsDiagnosis;
  };
  reset_gemini_settings: {
    args: void;
    result: string | null;
  };
  open_external: {
    args: { url: string };
    result: unknown;
  };
  open_file_dialog: {
    args: void;
    result: string | null;
  };
  open_hermes_web_ui: {
    args: { path: string | null };
    result: unknown;
  };
  open_provider_terminal: {
    args: { providerId: string; app: AppId; cwd: string | undefined };
    result: boolean;
  };
  open_workspace_directory: {
    args: { subdir: "workspace" | "memory" };
    result: unknown;
  };
  open_zip_file_dialog: {
    args: void;
    result: string | null;
  };
  parse_deeplink: {
    args: { url: string };
    result: DeepLinkImportRequest;
  };
  pick_directory: {
    args: { defaultPath: string | undefined };
    result: string | null;
  };
  probe_tool_installations: {
    args: { tools: string[] };
    result: ToolInstallationReport[];
  };
  queryProviderUsage: {
    args: { providerId: string; app: AppId };
    result: UsageResult;
  };
  read_claude_mcp_config: {
    args: void;
    result: string | null;
  };
  read_daily_memory_file: {
    args: { filename: string };
    result: string | null;
  };
  read_live_provider_settings: {
    args: { app: AppId };
    result: unknown;
  };
  read_omo_local_file: {
    args: void;
    result: OmoLocalFileData;
  };
  read_omo_slim_local_file: {
    args: void;
    result: OmoLocalFileData;
  };
  read_workspace_file: {
    args: { filename: string };
    result: string | null;
  };
  remove_custom_endpoint: {
    args: { app: AppId; providerId: string; url: string };
    result: unknown;
  };
  remove_from_failover_queue: {
    args: { appType: string; providerId: string };
    result: void;
  };
  remove_provider_from_live_config: {
    args: { id: string; app: AppId };
    result: boolean;
  };
  remove_skill_repo: {
    args: { owner: string; name: string };
    result: boolean;
  };
  rename_db_backup: {
    args: { oldFilename: string; newName: string };
    result: string;
  };
  reset_circuit_breaker: {
    args: { providerId: string; appType: string };
    result: void;
  };
  restart_app: {
    args: void;
    result: boolean;
  };
  restore_codex_unified_history: {
    args: void;
    result: CodexUnifyHistoryRestoreResult;
  };
  restore_db_backup: {
    args: { filename: string };
    result: string;
  };
  restore_env_backup: {
    args: { backupPath: string };
    result: void;
  };
  restore_skill_backup: {
    args: { backupId: string; currentApp: AppId };
    result: InstalledSkill;
  };
  run_tool_lifecycle_action: {
    args: {
      tools: string[];
      action: "install" | "update";
      wslShellByTool:
        | Record<
            string,
            { wslShell?: string | null; wslShellFlag?: string | null }
          >
        | undefined;
    };
    result: unknown;
  };
  s3_sync_download: {
    args: void;
    result: WebDavSyncResult;
  };
  s3_sync_fetch_remote_info: {
    args: void;
    result: RemoteSnapshotInfo | { empty: true };
  };
  get_sync_encryption_status: {
    args: void;
    result: SyncEncryptionStatus;
  };
  set_sync_passphrase: {
    args: { passphrase: string };
    result: SyncEncryptionStatus;
  };
  clear_sync_passphrase: {
    args: void;
    result: SyncEncryptionStatus;
  };
  list_remote_snapshots: {
    args: { target: SyncTarget };
    result: RemoteSnapshotHistoryEntry[];
  };
  restore_remote_snapshot: {
    args: { target: SyncTarget; snapshotId: string };
    result: WebDavSyncResult;
  };
  s3_sync_save_settings: {
    args: {
      settings: S3SyncSettings;
      passwordTouched: boolean;
      plaintextOptOut?: boolean;
    };
    result: { success: boolean };
  };
  s3_sync_upload: {
    args: { force?: boolean; reinitialize?: boolean };
    result: WebDavSyncResult;
  };
  s3_test_connection: {
    args: { settings: S3SyncSettings; preserveEmptyPassword: boolean };
    result: WebDavTestResult;
  };
  save_file_dialog: {
    args: { defaultName: string };
    result: string | null;
  };
  save_settings: {
    args: { settings: Settings };
    result: boolean;
  };
  patch_settings: {
    args: { patch: Partial<Settings> };
    result: boolean;
  };
  save_stream_check_config: {
    args: { config: StreamCheckConfig };
    result: void;
  };
  scan_local_proxies: {
    args: void;
    result: DetectedProxy[];
  };
  scan_openclaw_config_health: {
    args: void;
    result: OpenClawHealthWarning[];
  };
  scan_unmanaged_skills: {
    args: void;
    result: UnmanagedSkill[];
  };
  search_daily_memory_files: {
    args: { query: string };
    result: DailyMemorySearchResult[];
  };
  search_skills_sh: {
    args: { query: string; limit: number; offset: number };
    result: SkillsShSearchResult;
  };
  set_app_config_dir_override: {
    args: { path: string | null };
    result: boolean;
  };
  set_auto_failover_enabled: {
    args: { appType: string; enabled: boolean };
    result: void;
  };
  set_auto_launch: {
    args: { enabled: boolean };
    result: boolean;
  };
  set_claude_common_config_snippet: {
    args: { snippet: string };
    result: void;
  };
  set_common_config_snippet: {
    args: { appType: ConfigAppType; snippet: string };
    result: void;
  };
  set_default_cost_multiplier: {
    args: { appType: string; value: string };
    result: void;
  };
  set_global_proxy_url: {
    args: { url: string };
    result: void;
  };
  set_hermes_memory: {
    args: { kind: HermesMemoryKind; content: string };
    result: unknown;
  };
  set_hermes_memory_enabled: {
    args: { kind: HermesMemoryKind; enabled: boolean };
    result: unknown;
  };
  set_log_config: {
    args: { config: LogConfig };
    result: boolean;
  };
  set_mcp_enabled: {
    args: { app: AppId; id: string; enabled: boolean };
    result: boolean;
  };
  set_openclaw_agents_defaults: {
    args: { defaults: OpenClawAgentsDefaults };
    result: OpenClawWriteOutcome;
  };
  set_openclaw_default_model: {
    args: { model: OpenClawDefaultModel };
    result: OpenClawWriteOutcome;
  };
  set_openclaw_env: {
    args: { env: OpenClawEnvConfig };
    result: OpenClawWriteOutcome;
  };
  set_openclaw_model_catalog: {
    args: { catalog: Record<string, OpenClawModelCatalogEntry> };
    result: OpenClawWriteOutcome;
  };
  set_openclaw_tools: {
    args: { tools: OpenClawToolsConfig };
    result: OpenClawWriteOutcome;
  };
  set_optimizer_config: {
    args: { config: OptimizerConfig };
    result: boolean;
  };
  set_pricing_model_source: {
    args: { appType: string; value: string };
    result: void;
  };
  set_proxy_takeover_for_app: {
    args: { appType: string; enabled: boolean };
    result: void;
  };
  set_rectifier_config: {
    args: { config: RectifierConfig };
    result: boolean;
  };
  set_window_theme: {
    args: { theme: string };
    result: unknown;
  };
  start_proxy_server: {
    args: void;
    result: ProxyServerInfo;
  };
  stop_proxy_server: {
    args: void;
    result: void;
  };
  stop_proxy_with_restore: {
    args: void;
    result: void;
  };
  stream_check_all_providers: {
    args: { appType: AppId; proxyTargetsOnly: boolean };
    result: [string, StreamCheckResult][];
  };
  stream_check_provider: {
    args: { appType: AppId; providerId: string };
    result: StreamCheckResult;
  };
  switch_provider: {
    args: { id: string; app: AppId };
    result: SwitchResult;
  };
  preview_switch: {
    args: { id: string; app: AppId; reveal?: boolean };
    result: SwitchPreview;
  };
  preview_operation: {
    args: { op: PreviewOp; reveal?: boolean };
    result: OperationPreview;
  };
  list_switch_history: {
    args: { app?: AppId };
    result: SwitchHistoryEntry[];
  };
  get_switch_history_diff: {
    args: { id: string; reveal?: boolean };
    result: SwitchHistoryFileDiff[];
  };
  get_mcp_health: {
    args: void;
    result: Record<string, McpHealth>;
  };
  check_mcp_server_health: {
    args: { id: string };
    result: McpHealth;
  };
  check_all_mcp_health: {
    args: void;
    result: McpHealth[];
  };
  approve_mcp_server: {
    args: { id: string };
    result: boolean;
  };
  get_bundle_signing_key: {
    args: void;
    result: SigningKeyInfo | null;
  };
  generate_bundle_signing_key: {
    args: void;
    result: SigningKeyInfo;
  };
  list_trusted_keys: {
    args: void;
    result: TrustedSigningKey[];
  };
  add_trusted_key: {
    args: { name: string; publicKey: string; purpose: TrustPurpose };
    result: TrustedSigningKey[];
  };
  remove_trusted_key: {
    args: { keyId: string };
    result: boolean;
  };
  export_team_bundle: {
    args: {
      path: string;
      name: string;
      selection: BundleSelection;
      includeSecrets: boolean;
      passphrase?: string;
    };
    result: SigningKeyInfo;
  };
  preview_team_bundle: {
    args: { path: string; passphrase?: string };
    result: TeamBundlePreview;
  };
  import_team_bundle: {
    args: {
      path: string;
      selection: BundleSelection;
      trustSigner: boolean;
      allowUnusualEnv: boolean;
      passphrase?: string;
    };
    result: TeamBundleImportResult;
  };
  list_project_bindings: {
    args: void;
    result: ProjectBinding[];
  };
  bind_project_provider: {
    args: {
      path: string;
      app: AppId;
      providerId: string;
      mode: ProjectBindingMode;
      excludeFromGit?: boolean;
    };
    result: ProjectBinding;
  };
  unbind_project_provider: {
    args: { path: string; app: AppId };
    result: boolean;
  };
  revert_switch_history: {
    args: { id: string; target: SwitchRevertTarget };
    result: SwitchRevertResult;
  };
  revert_switch_history_group: {
    args: { groupId: string; target: SwitchRevertTarget };
    result: SwitchRevertResult;
  };
  switch_proxy_provider: {
    args: { appType: string; providerId: string };
    result: void;
  };
  sync_current_providers_live: {
    args: void;
    result: { success?: boolean; message?: string };
  };
  sync_session_usage: {
    args: void;
    result: SessionSyncResult;
  };
  sync_universal_provider: {
    args: { id: string };
    result: boolean;
  };
  test_api_endpoints: {
    args: { urls: string[]; timeoutSecs: number | undefined };
    result: EndpointLatencyResult[];
  };
  test_proxy_url: {
    args: { url: string };
    result: ProxyTestResult;
  };
  testUsageScript: {
    args: {
      providerId: string;
      app: AppId;
      scriptCode: string;
      timeout: number | undefined;
      apiKey: string | undefined;
      baseUrl: string | undefined;
      accessToken: string | undefined;
      userId: string | undefined;
      templateType: TemplateType | undefined;
    };
    result: UsageResult;
  };
  toggle_mcp_app: {
    args: { serverId: string; app: AppId; enabled: boolean };
    result: void;
  };
  toggle_skill_app: {
    args: { id: string; app: AppId; enabled: boolean };
    result: boolean;
  };
  uninstall_skill: {
    args: { directory: string };
    result: SkillUninstallResult;
  };
  uninstall_skill_for_app: {
    args: {
      app:
        | "claude-desktop"
        | "codex"
        | "gemini"
        | "grokbuild"
        | "opencode"
        | "openclaw"
        | "hermes";
      directory: string;
    };
    result: SkillUninstallResult;
  };
  uninstall_skill_unified: {
    args: { id: string };
    result: SkillUninstallResult;
  };
  update_circuit_breaker_config: {
    args: { config: CircuitBreakerConfig };
    result: void;
  };
  update_endpoint_last_used: {
    args: { app: AppId; providerId: string; url: string };
    result: unknown;
  };
  update_global_proxy_config: {
    args: { config: GlobalProxyConfig };
    result: void;
  };
  update_model_pricing: {
    args: {
      modelId: string;
      displayName: string;
      inputCost: string;
      outputCost: string;
      cacheReadCost: string;
      cacheCreationCost: string;
    };
    result: void;
  };
  update_profile: {
    args: {
      id: string;
      name: string | undefined;
      resnapshot: boolean | undefined;
      scope: ProfileScope | undefined;
    };
    result: Profile;
  };
  update_provider: {
    args: { provider: Provider; app: AppId; originalId: string | undefined };
    result: boolean;
  };
  update_providers_sort_order: {
    args: { updates: ProviderSortUpdate[]; app: AppId };
    result: boolean;
  };
  update_proxy_config: {
    args: { config: ProxyConfig };
    result: void;
  };
  update_proxy_config_for_app: {
    args: { config: AppProxyConfig };
    result: void;
  };
  update_skill: {
    args: { id: string; overwriteLocalChanges?: boolean };
    result: InstalledSkill;
  };
  diff_skill_update: {
    args: { id: string };
    result: SkillFileDiff[];
  };
  update_toml_common_config_snippet: {
    args: { configToml: string; snippetToml: string; enabled: boolean };
    result: string;
  };
  update_tray_menu: {
    args: void;
    result: boolean;
  };
  upsert_claude_mcp_server: {
    args: { id: string; spec: McpServerSpec | Record<string, unknown> };
    result: boolean;
  };
  upsert_mcp_server: {
    args: { server: McpServer };
    result: void;
  };
  upsert_mcp_server_in_config: {
    args: {
      syncOtherSide?: boolean | undefined;
      app: AppId;
      id: string;
      spec: McpServer;
    };
    result: boolean;
  };
  upsert_prompt: {
    args: { app: AppId; id: string; prompt: Prompt };
    result: void;
  };
  upsert_universal_provider: {
    args: { provider: UniversalProvider };
    result: boolean;
  };
  validate_mcp_command: {
    args: { cmd: string };
    result: boolean;
  };
  webdav_sync_download: {
    args: void;
    result: WebDavSyncResult;
  };
  webdav_sync_fetch_remote_info: {
    args: void;
    result: RemoteSnapshotInfo | { empty: true };
  };
  webdav_sync_save_settings: {
    args: {
      settings: WebDavSyncSettings;
      passwordTouched: boolean;
      plaintextOptOut?: boolean;
    };
    result: { success: boolean };
  };
  webdav_sync_upload: {
    args: { force?: boolean; reinitialize?: boolean };
    result: WebDavSyncResult;
  };
  webdav_test_connection: {
    args: { settings: WebDavSyncSettings; preserveEmptyPassword: boolean };
    result: WebDavTestResult;
  };
  write_daily_memory_file: {
    args: { filename: string; content: string };
    result: void;
  };
  write_workspace_file: {
    args: { filename: string; content: string };
    result: void;
  };
}

export type CommandName = keyof Commands;
export type CommandArgs<K extends CommandName> = Commands[K]["args"];
export type CommandResult<K extends CommandName> = Commands[K]["result"];

/** Names of every command in {@link Commands} (for tests and tooling). */
export const COMMAND_NAMES = [
  "add_custom_endpoint",
  "add_provider",
  "add_skill_repo",
  "add_to_failover_queue",
  "apply_claude_onboarding_skip",
  "apply_claude_plugin_config",
  "apply_profile",
  "auth_get_status",
  "auth_list_accounts",
  "auth_logout",
  "auth_poll_for_account",
  "auth_remove_account",
  "auth_set_default_account",
  "auth_start_login",
  "check_app_update",
  "check_app_update_available",
  "check_env_conflicts",
  "check_for_updates",
  "check_provider_limits",
  "check_skill_updates",
  "clear_claude_onboarding_skip",
  "clear_current_profile",
  "copilot_get_auth_status",
  "copilot_get_models",
  "copilot_get_models_for_account",
  "copilot_get_usage",
  "copilot_get_usage_for_account",
  "copilot_is_authenticated",
  "copilot_list_accounts",
  "copilot_logout",
  "copilot_poll_for_account",
  "copilot_poll_for_auth",
  "copilot_remove_account",
  "copilot_set_default_account",
  "copilot_start_device_flow",
  "copy_text_to_clipboard",
  "create_db_backup",
  "create_profile",
  "delete_claude_mcp_server",
  "delete_daily_memory_file",
  "delete_db_backup",
  "delete_env_vars",
  "delete_mcp_server",
  "delete_mcp_server_in_config",
  "delete_model_pricing",
  "delete_profile",
  "delete_prompt",
  "delete_provider",
  "delete_session",
  "delete_sessions",
  "delete_skill_backup",
  "delete_universal_provider",
  "disable_current_omo",
  "disable_current_omo_slim",
  "discover_available_skills",
  "enable_prompt",
  "ensure_claude_desktop_official_provider",
  "ensure_codex_official_provider",
  "export_config_to_file",
  "export_diagnostics",
  "extract_common_config_snippet",
  "fetch_models_for_config",
  "get_app_config_dir_override",
  "get_app_config_path",
  "get_auto_failover_enabled",
  "get_auto_launch_status",
  "get_available_providers_for_failover",
  "get_balance",
  "get_circuit_breaker_config",
  "get_circuit_breaker_stats",
  "get_claude_code_config_path",
  "get_claude_common_config_snippet",
  "get_claude_desktop_default_routes",
  "get_claude_desktop_status",
  "get_claude_mcp_status",
  "get_codex_oauth_models",
  "get_codex_oauth_quota",
  "get_coding_plan_quota",
  "get_common_config_snippet",
  "get_config_dir",
  "get_current_omo_provider_id",
  "get_current_omo_slim_provider_id",
  "get_current_prompt_file_content",
  "get_current_provider",
  "get_custom_endpoints",
  "get_default_cost_multiplier",
  "get_failover_queue",
  "get_global_proxy_config",
  "get_global_proxy_url",
  "get_hermes_live_provider_ids",
  "get_hermes_memory",
  "get_hermes_memory_limits",
  "get_hermes_model_config",
  "get_init_error",
  "get_installed_skills",
  "get_log_config",
  "get_managed_settings_overview",
  "get_backup_schedule_status",
  "run_scheduled_backup_now",
  "import_encrypted_backup",
  "export_full_backup",
  "restore_full_backup",
  "list_unresolved_key_refs",
  "reenter_provider_key",
  "list_session_trash",
  "restore_session_from_trash",
  "purge_session_trash",
  "export_session",
  "list_packs",
  "get_pack_presets",
  "preview_pack_url",
  "preview_pack_file",
  "install_staged_pack",
  "list_outdated_pack_scripts",
  "update_pack_attached_scripts",
  "uninstall_pack",
  "apply_pack_usage_script",
  "get_mcp_config",
  "get_mcp_servers",
  "get_migration_result",
  "get_model_pricing",
  "get_model_stats",
  "get_inbound_key_stats",
  "get_openclaw_agents_defaults",
  "get_openclaw_default_model",
  "get_openclaw_env",
  "get_openclaw_live_provider",
  "get_openclaw_live_provider_ids",
  "get_openclaw_model_catalog",
  "get_openclaw_tools",
  "get_opencode_live_provider_ids",
  "get_optimizer_config",
  "get_pricing_model_source",
  "get_prompts",
  "get_provider_health",
  "get_all_provider_health",
  "get_provider_health_dashboard",
  "get_quick_switch_entries",
  "quick_switch_provider",
  "set_provider_pinned",
  "apply_profile_to_all_apps",
  "set_mini_switcher_hotkey",
  "show_mini_switcher",
  "hide_mini_switcher",
  "get_provider_stats",
  "get_providers",
  "get_proxy_config",
  "get_proxy_config_for_app",
  "get_proxy_metrics",
  "list_inbound_keys",
  "create_inbound_key",
  "update_inbound_key",
  "delete_inbound_key",
  "rotate_inbound_key",
  "rotate_claude_desktop_gateway_token",
  "get_rate_limit_headers",
  "get_provider_limit_usage",
  "get_shadow_report",
  "clear_shadow_report",
  "export_shadow_samples",
  "preview_routing",
  "get_routing_policy",
  "set_routing_policy",
  "set_app_routing_policy",
  "get_budget_status",
  "get_provider_cooldowns",
  "clear_provider_cooldown",
  "get_routing_journal",
  "set_request_inspector_enabled",
  "get_request_inspector_enabled",
  "list_inspected_requests",
  "get_inspected_request",
  "clear_inspected_requests",
  "export_inspected_requests",
  "get_proxy_status",
  "get_proxy_takeover_status",
  "get_rectifier_config",
  "get_request_detail",
  "get_request_logs",
  "export_usage",
  "get_session_messages",
  "get_session_messages_page",
  "get_session_scan_status",
  "get_session_manager_settings",
  "save_session_manager_settings",
  "search_sessions",
  "get_secret_storage_backend",
  "get_provider_key_storage",
  "set_provider_key_storage",
  "get_settings",
  "get_settings_recovery_notice",
  "get_skill_backups",
  "get_skill_repos",
  "get_skills",
  "get_skills_for_app",
  "get_skills_migration_result",
  "get_stream_check_config",
  "get_subscription_quota",
  "get_tool_versions",
  "get_universal_provider",
  "get_universal_providers",
  "get_upstream_proxy_status",
  "get_usage_data_sources",
  "get_usage_summary",
  "get_usage_summary_by_app",
  "get_usage_trends",
  "has_codex_unify_history_backup",
  "import_claude_desktop_providers_from_claude",
  "import_config_from_file",
  "import_default_config",
  "import_from_deeplink_unified",
  "import_hermes_providers_from_live",
  "import_mcp_from_apps",
  "import_openclaw_providers_from_live",
  "import_opencode_providers_from_live",
  "import_prompt_from_file",
  "import_skills_from_apps",
  "install_skill",
  "install_skill_for_app",
  "install_skill_unified",
  "install_skills_from_zip",
  "install_update_and_restart",
  "is_live_takeover_active",
  "is_portable_mode",
  "is_proxy_running",
  "launch_hermes_dashboard",
  "launch_session_terminal",
  "list_daily_memory_files",
  "list_db_backups",
  "list_profiles",
  "list_sessions",
  "merge_deeplink_config",
  "migrate_skill_storage",
  "open_app_config_folder",
  "open_config_folder",
  "diagnose_gemini_settings",
  "reset_gemini_settings",
  "open_external",
  "open_file_dialog",
  "open_hermes_web_ui",
  "open_provider_terminal",
  "open_workspace_directory",
  "open_zip_file_dialog",
  "parse_deeplink",
  "pick_directory",
  "probe_tool_installations",
  "queryProviderUsage",
  "read_claude_mcp_config",
  "read_daily_memory_file",
  "read_live_provider_settings",
  "read_omo_local_file",
  "read_omo_slim_local_file",
  "read_workspace_file",
  "remove_custom_endpoint",
  "remove_from_failover_queue",
  "remove_provider_from_live_config",
  "remove_skill_repo",
  "rename_db_backup",
  "reset_circuit_breaker",
  "restart_app",
  "restore_codex_unified_history",
  "restore_db_backup",
  "restore_env_backup",
  "restore_skill_backup",
  "run_tool_lifecycle_action",
  "s3_sync_download",
  "s3_sync_fetch_remote_info",
  "get_sync_encryption_status",
  "set_sync_passphrase",
  "clear_sync_passphrase",
  "list_remote_snapshots",
  "restore_remote_snapshot",
  "s3_sync_save_settings",
  "s3_sync_upload",
  "s3_test_connection",
  "save_file_dialog",
  "save_settings",
  "patch_settings",
  "save_stream_check_config",
  "scan_local_proxies",
  "scan_openclaw_config_health",
  "scan_unmanaged_skills",
  "search_daily_memory_files",
  "search_skills_sh",
  "set_app_config_dir_override",
  "set_auto_failover_enabled",
  "set_auto_launch",
  "set_claude_common_config_snippet",
  "set_common_config_snippet",
  "set_default_cost_multiplier",
  "set_global_proxy_url",
  "set_hermes_memory",
  "set_hermes_memory_enabled",
  "set_log_config",
  "set_mcp_enabled",
  "set_openclaw_agents_defaults",
  "set_openclaw_default_model",
  "set_openclaw_env",
  "set_openclaw_model_catalog",
  "set_openclaw_tools",
  "set_optimizer_config",
  "set_pricing_model_source",
  "set_proxy_takeover_for_app",
  "set_rectifier_config",
  "set_window_theme",
  "start_proxy_server",
  "stop_proxy_server",
  "stop_proxy_with_restore",
  "stream_check_all_providers",
  "stream_check_provider",
  "switch_provider",
  "preview_switch",
  "preview_operation",
  "list_switch_history",
  "get_switch_history_diff",
  "revert_switch_history",
  "list_project_bindings",
  "get_bundle_signing_key",
  "generate_bundle_signing_key",
  "list_trusted_keys",
  "add_trusted_key",
  "remove_trusted_key",
  "export_team_bundle",
  "preview_team_bundle",
  "import_team_bundle",
  "get_mcp_health",
  "check_mcp_server_health",
  "check_all_mcp_health",
  "approve_mcp_server",
  "bind_project_provider",
  "unbind_project_provider",
  "switch_proxy_provider",
  "sync_current_providers_live",
  "sync_session_usage",
  "sync_universal_provider",
  "test_api_endpoints",
  "test_proxy_url",
  "testUsageScript",
  "toggle_mcp_app",
  "toggle_skill_app",
  "uninstall_skill",
  "uninstall_skill_for_app",
  "uninstall_skill_unified",
  "update_circuit_breaker_config",
  "update_endpoint_last_used",
  "update_global_proxy_config",
  "update_model_pricing",
  "update_profile",
  "update_provider",
  "update_providers_sort_order",
  "update_proxy_config",
  "update_proxy_config_for_app",
  "update_skill",
  "diff_skill_update",
  "update_toml_common_config_snippet",
  "update_tray_menu",
  "upsert_claude_mcp_server",
  "upsert_mcp_server",
  "upsert_mcp_server_in_config",
  "upsert_prompt",
  "upsert_universal_provider",
  "validate_mcp_command",
  "webdav_sync_download",
  "webdav_sync_fetch_remote_info",
  "webdav_sync_save_settings",
  "webdav_sync_upload",
  "webdav_test_connection",
  "write_daily_memory_file",
  "write_workspace_file",
] as const satisfies readonly CommandName[];

/** Type-checked wrapper around Tauri's `invoke`. */
export function typedInvoke<K extends CommandName>(
  command: K,
  ...args: CommandArgs<K> extends void ? [] : [CommandArgs<K>]
): Promise<CommandResult<K>> {
  const started = performance.now();
  // Only the command name and outcome are recorded (crash diagnostics, CCS-526).
  return invoke<CommandResult<K>>(
    command,
    args[0] as Record<string, unknown> | undefined,
  ).then(
    (result) => {
      recordIpcCall(command, true, performance.now() - started);
      return result;
    },
    (error: unknown) => {
      recordIpcCall(command, false, performance.now() - started);
      throw error;
    },
  );
}
