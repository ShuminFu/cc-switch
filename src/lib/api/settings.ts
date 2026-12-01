import { invoke } from "@tauri-apps/api/core";
import type {
  Settings,
  WebDavSyncSettings,
  S3SyncSettings,
  RemoteSnapshotInfo,
} from "@/types";
import type { AppId } from "./types";

export interface ConfigTransferResult {
  success: boolean;
  message: string;
  filePath?: string;
  backupId?: string;
  /** SEC-12: the export is encrypted and no passphrase was given. */
  passphraseRequired?: boolean;
  /** SEC-12: the given passphrase does not decrypt the export. */
  wrongPassphrase?: boolean;
  /** SEC-12: the export was written encrypted. */
  encrypted?: boolean;
}

export interface WebDavTestResult {
  success: boolean;
  message?: string;
}

export interface CodexUnifyHistoryRestoreResult {
  restoredJsonlFiles: number;
  restoredStateRows: number;
  /** 还原被跳过的原因（如当前目录没有账本）；存在时不应报成功 */
  skippedReason?: string;
}

/** SEC-02: a provider whose endpoint hosts a downloaded snapshot changed */
export interface SyncEndpointChange {
  appType: string;
  providerId: string;
  providerName: string;
  before: string[];
  after: string[];
  /** SEC-07: `changed` (also from no host) or `added` (new provider) */
  kind?: "changed" | "added" | string;
  /** SEC-07: the provider is current in the snapshot (written to live config) */
  isCurrent?: boolean;
}

/** SEC-07: an MCP server a downloaded snapshot adds or whose command changes */
export interface SyncMcpChange {
  id: string;
  name: string;
  kind: "added" | "changed" | "enabled" | string;
  command?: string | null;
  args: string[];
  env: Record<string, string>;
  url?: string | null;
  apps: string[];
}

/** FIX-24: the remote snapshot an upload refused to overwrite */
export interface SyncConflictRemote {
  deviceName?: string;
  createdAt?: string;
  snapshotId?: string;
}

/** FIX-24: how an upload may treat the remote snapshot */
export interface SyncUploadOptions {
  /** "Keep local": overwrite whatever the remote holds */
  force?: boolean;
  /** The remote snapshot the user confirmed overwriting */
  expectedSnapshotId?: string;
}

export interface WebDavSyncResult {
  /** `confirmation_required`: nothing was applied; the snapshot would change
   * the endpoints / MCP commands listed (SEC-02, SEC-07). Re-run the download
   * with `fingerprint` to approve exactly that set.
   * `conflict` (FIX-24): nothing was uploaded; `remote` changed elsewhere. */
  status:
    | "uploaded"
    | "downloaded"
    | "confirmation_required"
    | "conflict"
    | string;
  endpointChanges?: SyncEndpointChange[];
  mcpChanges?: SyncMcpChange[];
  fingerprint?: string;
  remote?: SyncConflictRemote;
}

/** SEC-11: the exact installer command shown before it runs */
export interface ToolLifecyclePreview {
  command: string;
  sources: string[];
}

/** Mirrors `CopilotOptimizerConfig` in src-tauri/src/proxy/types.rs */
export interface CopilotOptimizerConfig {
  enabled: boolean;
  requestClassification: boolean;
  toolResultMerging: boolean;
  compactDetection: boolean;
  deterministicRequestId: boolean;
  subagentDetection: boolean;
  warmupDowngrade: boolean;
  warmupModel: string;
  stripThinking: boolean;
}

/** UX-04: where provider secrets are kept (see `commands/secret_status.rs`). */
export interface SecretVaultStatus {
  mode: "keychain" | "database" | "keyUnavailable";
  references: number;
  unresolvedReferences: number;
}

export const settingsApi = {
  /** Whether this launch migrated the legacy config.json into SQLite */
  async getMigrationResult(): Promise<boolean> {
    return await invoke("get_migration_result");
  },

  /** Result of the one-off skills SSOT migration (null when it did not run) */
  async getSkillsMigrationResult(): Promise<{
    count: number;
    error?: string;
  } | null> {
    return await invoke("get_skills_migration_result");
  },

  /** Sync the native title bar colour with the app theme */
  async setWindowTheme(theme: string): Promise<void> {
    await invoke("set_window_theme", { theme });
  },

  async getCopilotOptimizerConfig(): Promise<CopilotOptimizerConfig> {
    return await invoke("get_copilot_optimizer_config");
  },

  async setCopilotOptimizerConfig(
    config: CopilotOptimizerConfig,
  ): Promise<boolean> {
    return await invoke("set_copilot_optimizer_config", { config });
  },

  /** FEAT-06: hide the window and keep only the tray running */
  async enterLightweightMode(): Promise<void> {
    await invoke("enter_lightweight_mode");
  },

  /** FEAT-06: reopen the main window from lightweight mode */
  async exitLightweightMode(): Promise<void> {
    await invoke("exit_lightweight_mode");
  },

  async isLightweightMode(): Promise<boolean> {
    return await invoke("is_lightweight_mode");
  },

  async get(): Promise<Settings> {
    return await invoke("get_settings");
  },

  /** FEAT-02: whether sync snapshots are end-to-end encrypted */
  /** FEAT-01: whether provider credentials are kept in the keychain vault. */
  async getProviderSecretsVaultStatus(): Promise<{
    enabled: boolean;
    active: boolean;
  }> {
    return await invoke("get_provider_secrets_vault_status");
  },

  /** UX-04: vault mode and how many stored references cannot be resolved. */
  async getSecretVaultStatus(): Promise<SecretVaultStatus> {
    return await invoke("get_secret_vault_status");
  },

  /** UX-04: unresolvable vault references in a backup (warn before restore). */
  async checkBackupSecretReferences(filename: string): Promise<number> {
    return await invoke("check_backup_secret_references", { filename });
  },

  /** FEAT-01: turn the vault on/off; returns how many values were moved. */
  async setProviderSecretsInKeychain(enabled: boolean): Promise<number> {
    return await invoke("set_provider_secrets_in_keychain", { enabled });
  },

  async getSyncEncryptionEnabled(): Promise<boolean> {
    return await invoke("get_sync_encryption_enabled");
  },

  /** FEAT-02: set (or clear with null) the sync encryption passphrase */
  async setSyncEncryptionPassphrase(
    passphrase: string | null,
  ): Promise<boolean> {
    return await invoke("set_sync_encryption_passphrase", { passphrase });
  },

  async save(settings: Settings): Promise<boolean> {
    return await invoke("save_settings", { settings });
  },

  /**
   * 只更新部分字段（不会把查询缓存中可能过期的整份设置写回）。
   * 同步凭据等敏感字段不能通过此接口修改。
   */
  async patch(
    patch: Partial<
      Omit<Settings, "webdavSync" | "s3Sync" | "unifyCodexSessionHistory">
    >,
  ): Promise<boolean> {
    return await invoke("patch_settings", { patch });
  },

  /** 是否存在统一 Codex 会话历史的迁移备份（关闭弹窗据此显示"恢复备份"勾选） */
  async hasCodexUnifyHistoryBackup(): Promise<boolean> {
    return await invoke("has_codex_unify_history_backup");
  },

  /** 按迁移备份账本把当时迁入共享桶的官方会话还原回 openai 桶（幂等） */
  async restoreCodexUnifiedHistory(): Promise<CodexUnifyHistoryRestoreResult> {
    return await invoke("restore_codex_unified_history");
  },

  async restart(): Promise<boolean> {
    return await invoke("restart_app");
  },

  async installUpdateAndRestart(): Promise<boolean> {
    return await invoke("install_update_and_restart");
  },

  async checkUpdates(): Promise<void> {
    await invoke("check_for_updates");
  },

  async isPortable(): Promise<boolean> {
    return await invoke("is_portable_mode");
  },

  async getConfigDir(appId: AppId): Promise<string> {
    return await invoke("get_config_dir", { app: appId });
  },

  async openConfigFolder(appId: AppId): Promise<void> {
    await invoke("open_config_folder", { app: appId });
  },

  async pickDirectory(defaultPath?: string): Promise<string | null> {
    return await invoke("pick_directory", { defaultPath });
  },

  async selectConfigDirectory(defaultPath?: string): Promise<string | null> {
    return await invoke("pick_directory", { defaultPath });
  },

  async getClaudeCodeConfigPath(): Promise<string> {
    return await invoke("get_claude_code_config_path");
  },

  async getAppConfigPath(): Promise<string> {
    return await invoke("get_app_config_path");
  },

  async openAppConfigFolder(): Promise<void> {
    await invoke("open_app_config_folder");
  },

  async getAppConfigDirOverride(): Promise<string | null> {
    return await invoke("get_app_config_dir_override");
  },

  async setAppConfigDirOverride(path: string | null): Promise<boolean> {
    return await invoke("set_app_config_dir_override", { path });
  },

  async applyClaudePluginConfig(options: {
    official: boolean;
  }): Promise<boolean> {
    const { official } = options;
    return await invoke("apply_claude_plugin_config", { official });
  },

  async applyClaudeOnboardingSkip(): Promise<boolean> {
    return await invoke("apply_claude_onboarding_skip");
  },

  async clearClaudeOnboardingSkip(): Promise<boolean> {
    return await invoke("clear_claude_onboarding_skip");
  },

  async saveFileDialog(defaultName: string): Promise<string | null> {
    return await invoke("save_file_dialog", { defaultName });
  },

  async openFileDialog(): Promise<string | null> {
    return await invoke("open_file_dialog");
  },

  /** SEC-12: a non-empty `passphrase` encrypts the export. */
  async exportConfigToFile(
    filePath: string,
    passphrase?: string,
  ): Promise<ConfigTransferResult> {
    return await invoke("export_config_to_file", {
      filePath,
      passphrase: passphrase || null,
    });
  },

  /** SEC-12: `passphrase` decrypts an encrypted export. */
  async importConfigFromFile(
    filePath: string,
    passphrase?: string,
  ): Promise<ConfigTransferResult> {
    return await invoke("import_config_from_file", {
      filePath,
      passphrase: passphrase || null,
    });
  },

  // ─── WebDAV sync ──────────────────────────────────────────

  async webdavTestConnection(
    settings: WebDavSyncSettings,
    preserveEmptyPassword = true,
  ): Promise<WebDavTestResult> {
    return await invoke("webdav_test_connection", {
      settings,
      preserveEmptyPassword,
    });
  },

  async webdavSyncUpload(
    options: SyncUploadOptions = {},
  ): Promise<WebDavSyncResult> {
    return await invoke("webdav_sync_upload", {
      force: options.force ?? null,
      expectedSnapshotId: options.expectedSnapshotId ?? null,
    });
  },

  async webdavSyncDownload(
    confirmedFingerprint?: string,
  ): Promise<WebDavSyncResult> {
    return await invoke("webdav_sync_download", {
      confirmedFingerprint: confirmedFingerprint ?? null,
    });
  },

  async webdavSyncSaveSettings(
    settings: WebDavSyncSettings,
    passwordTouched = false,
  ): Promise<{ success: boolean }> {
    return await invoke("webdav_sync_save_settings", {
      settings,
      passwordTouched,
    });
  },

  async webdavSyncFetchRemoteInfo(): Promise<
    RemoteSnapshotInfo | { empty: true }
  > {
    return await invoke("webdav_sync_fetch_remote_info");
  },

  // ===== S3 Sync API =====

  async s3TestConnection(
    settings: S3SyncSettings,
    preserveEmptyPassword = true,
  ): Promise<WebDavTestResult> {
    return await invoke("s3_test_connection", {
      settings,
      preserveEmptyPassword,
    });
  },

  async s3SyncUpload(
    options: SyncUploadOptions = {},
  ): Promise<WebDavSyncResult> {
    return await invoke("s3_sync_upload", {
      force: options.force ?? null,
      expectedSnapshotId: options.expectedSnapshotId ?? null,
    });
  },

  async s3SyncDownload(
    confirmedFingerprint?: string,
  ): Promise<WebDavSyncResult> {
    return await invoke("s3_sync_download", {
      confirmedFingerprint: confirmedFingerprint ?? null,
    });
  },

  async s3SyncSaveSettings(
    settings: S3SyncSettings,
    passwordTouched: boolean,
  ): Promise<{ success: boolean }> {
    return await invoke("s3_sync_save_settings", {
      settings,
      passwordTouched,
    });
  },

  async s3SyncFetchRemoteInfo(): Promise<RemoteSnapshotInfo | { empty: true }> {
    return await invoke("s3_sync_fetch_remote_info");
  },

  async syncCurrentProvidersLive(): Promise<void> {
    const result = (await invoke("sync_current_providers_live")) as {
      success?: boolean;
      message?: string;
    };
    if (!result?.success) {
      throw new Error(result?.message || "Sync current providers failed");
    }
  },

  async openExternal(url: string): Promise<void> {
    try {
      const u = new URL(url);
      const scheme = u.protocol.replace(":", "").toLowerCase();
      if (scheme !== "http" && scheme !== "https") {
        throw new Error("Unsupported URL scheme");
      }
    } catch {
      throw new Error("Invalid URL");
    }
    await invoke("open_external", { url });
  },

  async setAutoLaunch(enabled: boolean): Promise<boolean> {
    return await invoke("set_auto_launch", { enabled });
  },

  async getAutoLaunchStatus(): Promise<boolean> {
    return await invoke("get_auto_launch_status");
  },

  async getToolVersions(
    tools?: string[],
    wslShellByTool?: Record<
      string,
      { wslShell?: string | null; wslShellFlag?: string | null }
    >,
  ): Promise<
    Array<{
      name: string;
      version: string | null;
      latest_version: string | null;
      error: string | null;
      installed_but_broken: boolean;
      env_type: "windows" | "wsl" | "macos" | "linux" | "unknown";
      wsl_distro: string | null;
    }>
  > {
    return await invoke("get_tool_versions", { tools, wslShellByTool });
  },

  async runToolLifecycleAction(
    tools: string[],
    action: "install" | "update",
    wslShellByTool?: Record<
      string,
      { wslShell?: string | null; wslShellFlag?: string | null }
    >,
  ): Promise<void> {
    await invoke("run_tool_lifecycle_action", {
      tools,
      action,
      wslShellByTool,
    });
  },

  /** SEC-11: the command `runToolLifecycleAction` would run, for review */
  async previewToolLifecycleCommand(
    tools: string[],
    action: "install" | "update",
    wslShellByTool?: Record<
      string,
      { wslShell?: string | null; wslShellFlag?: string | null }
    >,
  ): Promise<ToolLifecyclePreview> {
    return await invoke("preview_tool_lifecycle_command", {
      tools,
      action,
      wslShellByTool,
    });
  },

  /** 探测各工具安装分布：枚举所有安装、标记冲突、生成锚定升级命令。
   *  诊断按钮、升级前确认、升级后补诊共用此命令，各取所需字段。 */
  /** REF-16: copyable install commands for every CLI, built by the backend. */
  async getOneClickInstallCommands(): Promise<string> {
    return await invoke("get_one_click_install_commands");
  },

  async probeToolInstallations(
    tools: string[],
  ): Promise<ToolInstallationReport[]> {
    return await invoke("probe_tool_installations", { tools });
  },

  async getRectifierConfig(): Promise<RectifierConfig> {
    return await invoke("get_rectifier_config");
  },

  async setRectifierConfig(config: RectifierConfig): Promise<boolean> {
    return await invoke("set_rectifier_config", { config });
  },

  async getOptimizerConfig(): Promise<OptimizerConfig> {
    return await invoke("get_optimizer_config");
  },

  async setOptimizerConfig(config: OptimizerConfig): Promise<boolean> {
    return await invoke("set_optimizer_config", { config });
  },

  async getLogConfig(): Promise<LogConfig> {
    return await invoke("get_log_config");
  },

  async setLogConfig(config: LogConfig): Promise<boolean> {
    return await invoke("set_log_config", { config });
  },
};

/** 单处工具安装的诊断信息（多处安装冲突检测）。字段对应后端 ToolInstallation。 */
export interface ToolInstallation {
  path: string;
  version: string | null;
  runnable: boolean;
  error: string | null;
  source: string;
  is_path_default: boolean;
}

/** 一次"探测工具安装分布"的结果。字段对应后端 ToolInstallationReport。 */
export interface ToolInstallationReport {
  tool: string;
  installs: ToolInstallation[];
  is_conflict: boolean;
  needs_confirmation: boolean;
  command: string;
  anchored: boolean;
}

export interface RectifierConfig {
  enabled: boolean;
  requestThinkingSignature: boolean;
  requestThinkingBudget: boolean;
  requestMediaFallback: boolean;
  requestMediaHeuristic: boolean;
}

export interface OptimizerConfig {
  enabled: boolean;
  thinkingOptimizer: boolean;
  cacheInjection: boolean;
}

export interface LogConfig {
  enabled: boolean;
  level: "error" | "warn" | "info" | "debug" | "trace";
}

export interface BackupEntry {
  filename: string;
  sizeBytes: number;
  createdAt: string;
}

export const backupsApi = {
  async createDbBackup(): Promise<string> {
    return await invoke("create_db_backup");
  },

  async listDbBackups(): Promise<BackupEntry[]> {
    return await invoke("list_db_backups");
  },

  async restoreDbBackup(filename: string): Promise<string> {
    return await invoke("restore_db_backup", { filename });
  },

  async renameDbBackup(oldFilename: string, newName: string): Promise<string> {
    return await invoke("rename_db_backup", { oldFilename, newName });
  },

  async deleteDbBackup(filename: string): Promise<void> {
    await invoke("delete_db_backup", { filename });
  },
};
