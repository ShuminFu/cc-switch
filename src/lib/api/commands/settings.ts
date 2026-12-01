/**
 * Settings, config files and dialogs, environment conflicts, deep
 * links, diagnostics, updates and the window/tray.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { AppType as ConfigAppType } from "../config";
import type { DeepLinkImportRequest, ImportResult } from "../deeplink";
import type { ManagedOverview } from "../managedSettings";
import type {
  SettingsRecoveryNotice,
  SkillsMigrationResult,
} from "../migration";
import type {
  CodexUnifyHistoryRestoreResult,
  GeminiSettingsDiagnosis,
  LogConfig,
  OptimizerConfig,
  RectifierConfig,
  ToolInstallationReport,
} from "../settings";
import type { InitErrorPayload } from "../system";
import type { AppId } from "../types";
import type { AppUpdateInfo } from "@/lib/updater";
import type { Settings } from "@/types";
import type { BackupInfo, EnvConflict } from "@/types/env";
import type {
  ConfigStatus,
  CopilotOptimizerConfig,
  DiagnosticsExport,
  ProviderKeyMigration,
  ProviderKeyStorageStatus,
} from "@/types/generated/ipc";

/** Where OAuth tokens and sync passwords are stored (CCS-304). */
export type SecretStorageBackend = "keychain" | "file";

export interface SettingsCommands {
  check_app_update: {
    args: { timeoutMs?: number };
    result: AppUpdateInfo | null;
  };
  check_app_update_available: {
    args: void;
    result: string | null;
  };
  check_env_conflicts: {
    args: { app: AppId };
    result: EnvConflict[];
  };
  check_for_updates: {
    args: void;
    result: boolean;
  };
  copy_text_to_clipboard: {
    args: { text: string };
    result: boolean;
  };
  delete_env_vars: {
    args: { conflicts: EnvConflict[] };
    result: BackupInfo;
  };
  diagnose_gemini_settings: {
    args: void;
    result: GeminiSettingsDiagnosis;
  };
  enter_lightweight_mode: {
    args: void;
    result: void;
  };
  exit_lightweight_mode: {
    args: void;
    result: void;
  };
  export_diagnostics: {
    args: void;
    result: DiagnosticsExport | null;
  };
  extract_common_config_snippet: {
    args: { appType: AppId; settingsConfig?: string };
    result: string;
  };
  get_app_config_dir_override: {
    args: void;
    result: string | null;
  };
  get_app_config_path: {
    args: void;
    result: string;
  };
  get_auto_launch_status: {
    args: void;
    result: boolean;
  };
  get_claude_code_config_path: {
    args: void;
    result: string;
  };
  get_claude_common_config_snippet: {
    args: void;
    result: string | null;
  };
  get_claude_config_status: {
    args: void;
    result: ConfigStatus;
  };
  get_common_config_snippet: {
    args: { appType: ConfigAppType };
    result: string | null;
  };
  get_config_dir: {
    args: { app: AppId };
    result: string;
  };
  get_config_status: {
    args: { app: AppId };
    result: ConfigStatus;
  };
  get_copilot_optimizer_config: {
    args: void;
    result: CopilotOptimizerConfig;
  };
  get_init_error: {
    args: void;
    result: InitErrorPayload | null;
  };
  get_log_config: {
    args: void;
    result: LogConfig;
  };
  get_managed_settings_overview: {
    args: { app: string };
    result: ManagedOverview;
  };
  get_migration_result: {
    args: void;
    result: boolean;
  };
  get_optimizer_config: {
    args: void;
    result: OptimizerConfig;
  };
  get_provider_key_storage: {
    args: void;
    result: ProviderKeyStorageStatus;
  };
  get_rectifier_config: {
    args: void;
    result: RectifierConfig;
  };
  get_secret_storage_backend: {
    args: void;
    result: SecretStorageBackend;
  };
  get_settings: {
    args: void;
    result: Settings;
  };
  get_settings_recovery_notice: {
    args: void;
    result: SettingsRecoveryNotice | null;
  };
  get_skills_migration_result: {
    args: void;
    result: SkillsMigrationResult | null;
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
  has_codex_unify_history_backup: {
    args: void;
    result: boolean;
  };
  import_from_deeplink: {
    args: { request: DeepLinkImportRequest };
    result: string;
  };
  import_from_deeplink_unified: {
    args: { request: DeepLinkImportRequest };
    result: ImportResult;
  };
  install_update_and_restart: {
    args: void;
    result: boolean;
  };
  is_lightweight_mode: {
    args: void;
    result: boolean;
  };
  is_portable_mode: {
    args: void;
    result: boolean;
  };
  merge_deeplink_config: {
    args: { request: DeepLinkImportRequest };
    result: DeepLinkImportRequest;
  };
  open_app_config_folder: {
    args: void;
    result: boolean;
  };
  open_config_folder: {
    args: { app: AppId };
    result: boolean;
  };
  open_external: {
    args: { url: string };
    result: boolean;
  };
  open_provider_terminal: {
    args: { providerId: string; app: AppId; cwd: string | undefined };
    result: boolean;
  };
  parse_deeplink: {
    args: { url: string };
    result: DeepLinkImportRequest;
  };
  patch_settings: {
    args: { patch: Partial<Settings> };
    result: boolean;
  };
  pick_directory: {
    args: { defaultPath: string | undefined };
    result: string | null;
  };
  probe_tool_installations: {
    args: { tools: string[] };
    result: ToolInstallationReport[];
  };
  reset_gemini_settings: {
    args: void;
    result: string | null;
  };
  restart_app: {
    args: void;
    result: boolean;
  };
  restore_codex_unified_history: {
    args: void;
    result: CodexUnifyHistoryRestoreResult;
  };
  restore_env_backup: {
    args: { backupPath: string };
    result: void;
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
    result: void;
  };
  save_settings: {
    args: { settings: Settings };
    result: boolean;
  };
  set_app_config_dir_override: {
    args: { path: string | null };
    result: boolean;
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
  set_copilot_optimizer_config: {
    args: { config: CopilotOptimizerConfig };
    result: boolean;
  };
  set_log_config: {
    args: { config: LogConfig };
    result: boolean;
  };
  set_optimizer_config: {
    args: { config: OptimizerConfig };
    result: boolean;
  };
  set_provider_key_storage: {
    args: { enabled: boolean };
    result: ProviderKeyMigration;
  };
  set_rectifier_config: {
    args: { config: RectifierConfig };
    result: boolean;
  };
  set_window_theme: {
    args: { theme: string };
    result: void;
  };
  update_toml_common_config_snippet: {
    args: { configToml: string; snippetToml: string; enabled: boolean };
    result: string;
  };
  update_tray_menu: {
    args: void;
    result: boolean;
  };
}
