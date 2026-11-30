import {
  typedInvoke,
  type ProviderKeyMigration,
  type ProviderKeyStorageStatus,
  type SecretStorageBackend,
} from "./commands";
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
}

/** `~/.gemini/settings.json` state (backend: gemini_config.rs, CCS-411). */
export interface GeminiSettingsDiagnosis {
  path: string;
  exists: boolean;
  valid: boolean;
  message: string | null;
  /** One-based position of the parse error, when known. */
  line: number | null;
  column: number | null;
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

export interface WebDavSyncResult {
  status: string;
}

export const settingsApi = {
  /**
   * Active secret storage backend: the OS keychain, or the file fallback
   * used when no keychain is available (CCS-304).
   */
  async getSecretStorageBackend(): Promise<SecretStorageBackend> {
    return await typedInvoke("get_secret_storage_backend");
  },

  /** Whether provider API keys are kept in the OS keychain (CCS-304). */
  async getProviderKeyStorage(): Promise<ProviderKeyStorageStatus> {
    return await typedInvoke("get_provider_key_storage");
  },

  /**
   * Move provider API keys into (`true`) or out of (`false`) the OS
   * keychain; the setting is saved only when the migration succeeded.
   */
  async setProviderKeyStorage(enabled: boolean): Promise<ProviderKeyMigration> {
    return await typedInvoke("set_provider_key_storage", { enabled });
  },

  async get(): Promise<Settings> {
    return await typedInvoke("get_settings");
  },

  async save(settings: Settings): Promise<boolean> {
    return await typedInvoke("save_settings", { settings });
  },

  /**
   * Key-level patch under the backend settings lock (CCS-528): only the given
   * keys change, everything else keeps its current backend value.
   */
  async patch(patch: Partial<Settings>): Promise<boolean> {
    return await typedInvoke("patch_settings", { patch });
  },

  /** 是否存在统一 Codex 会话历史的迁移备份（关闭弹窗据此显示"恢复备份"勾选） */
  async hasCodexUnifyHistoryBackup(): Promise<boolean> {
    return await typedInvoke("has_codex_unify_history_backup");
  },

  /** 按迁移备份账本把当时迁入共享桶的官方会话还原回 openai 桶（幂等） */
  async restoreCodexUnifiedHistory(): Promise<CodexUnifyHistoryRestoreResult> {
    return await typedInvoke("restore_codex_unified_history");
  },

  async restart(): Promise<boolean> {
    return await typedInvoke("restart_app");
  },

  async installUpdateAndRestart(): Promise<boolean> {
    return await typedInvoke("install_update_and_restart");
  },

  async checkUpdates(): Promise<void> {
    await typedInvoke("check_for_updates");
  },

  async isPortable(): Promise<boolean> {
    return await typedInvoke("is_portable_mode");
  },

  async getConfigDir(appId: AppId): Promise<string> {
    return await typedInvoke("get_config_dir", { app: appId });
  },

  async openConfigFolder(appId: AppId): Promise<void> {
    await typedInvoke("open_config_folder", { app: appId });
  },

  /** State of ~/.gemini/settings.json for the fix-or-reset dialog (CCS-411). */
  async diagnoseGeminiSettings(): Promise<GeminiSettingsDiagnosis> {
    return await typedInvoke("diagnose_gemini_settings");
  },

  /** Backs up ~/.gemini/settings.json, then resets it to `{}`; returns the backup path. */
  async resetGeminiSettings(): Promise<string | null> {
    return await typedInvoke("reset_gemini_settings");
  },

  async pickDirectory(defaultPath?: string): Promise<string | null> {
    return await typedInvoke("pick_directory", { defaultPath });
  },

  async selectConfigDirectory(defaultPath?: string): Promise<string | null> {
    return await typedInvoke("pick_directory", { defaultPath });
  },

  async getClaudeCodeConfigPath(): Promise<string> {
    return await typedInvoke("get_claude_code_config_path");
  },

  async getAppConfigPath(): Promise<string> {
    return await typedInvoke("get_app_config_path");
  },

  async openAppConfigFolder(): Promise<void> {
    await typedInvoke("open_app_config_folder");
  },

  async getAppConfigDirOverride(): Promise<string | null> {
    return await typedInvoke("get_app_config_dir_override");
  },

  async setAppConfigDirOverride(path: string | null): Promise<boolean> {
    return await typedInvoke("set_app_config_dir_override", { path });
  },

  async applyClaudePluginConfig(options: {
    official: boolean;
  }): Promise<boolean> {
    const { official } = options;
    return await typedInvoke("apply_claude_plugin_config", { official });
  },

  async applyClaudeOnboardingSkip(): Promise<boolean> {
    return await typedInvoke("apply_claude_onboarding_skip");
  },

  async clearClaudeOnboardingSkip(): Promise<boolean> {
    return await typedInvoke("clear_claude_onboarding_skip");
  },

  async saveFileDialog(defaultName: string): Promise<string | null> {
    return await typedInvoke("save_file_dialog", { defaultName });
  },

  async openFileDialog(): Promise<string | null> {
    return await typedInvoke("open_file_dialog");
  },

  async exportConfigToFile(filePath: string): Promise<ConfigTransferResult> {
    return await typedInvoke("export_config_to_file", { filePath });
  },

  async importConfigFromFile(filePath: string): Promise<ConfigTransferResult> {
    return await typedInvoke("import_config_from_file", { filePath });
  },

  // ─── WebDAV sync ──────────────────────────────────────────

  async webdavTestConnection(
    settings: WebDavSyncSettings,
    preserveEmptyPassword = true,
  ): Promise<WebDavTestResult> {
    return await typedInvoke("webdav_test_connection", {
      settings,
      preserveEmptyPassword,
    });
  },

  /**
   * Upload the local snapshot. The backend refuses (error containing
   * `[SYNC_CONFLICT]`) when the remote changed on another device; pass
   * `force: true` to overwrite it anyway. `reinitialize: true` is the
   * explicit "re-initialise remote" (CCS-404): it re-keys the remote with
   * this device's passphrase and drops its snapshot history.
   */
  async webdavSyncUpload(
    force = false,
    reinitialize = false,
  ): Promise<WebDavSyncResult> {
    return await typedInvoke(
      "webdav_sync_upload",
      reinitialize ? { force, reinitialize } : { force },
    );
  },

  async webdavSyncDownload(): Promise<WebDavSyncResult> {
    return await typedInvoke("webdav_sync_download");
  },

  async webdavSyncSaveSettings(
    settings: WebDavSyncSettings,
    passwordTouched = false,
  ): Promise<{ success: boolean }> {
    return await typedInvoke("webdav_sync_save_settings", {
      settings,
      passwordTouched,
    });
  },

  async webdavSyncFetchRemoteInfo(): Promise<
    RemoteSnapshotInfo | { empty: true }
  > {
    return await typedInvoke("webdav_sync_fetch_remote_info");
  },

  // ===== S3 Sync API =====

  async s3TestConnection(
    settings: S3SyncSettings,
    preserveEmptyPassword = true,
  ): Promise<WebDavTestResult> {
    return await typedInvoke("s3_test_connection", {
      settings,
      preserveEmptyPassword,
    });
  },

  /** See {@link settingsApi.webdavSyncUpload} for conflict handling. */
  async s3SyncUpload(
    force = false,
    reinitialize = false,
  ): Promise<WebDavSyncResult> {
    return await typedInvoke(
      "s3_sync_upload",
      reinitialize ? { force, reinitialize } : { force },
    );
  },

  async s3SyncDownload(): Promise<WebDavSyncResult> {
    return await typedInvoke("s3_sync_download");
  },

  async s3SyncSaveSettings(
    settings: S3SyncSettings,
    passwordTouched: boolean,
  ): Promise<{ success: boolean }> {
    return await typedInvoke("s3_sync_save_settings", {
      settings,
      passwordTouched,
    });
  },

  async s3SyncFetchRemoteInfo(): Promise<RemoteSnapshotInfo | { empty: true }> {
    return await typedInvoke("s3_sync_fetch_remote_info");
  },

  /** End-to-end sync encryption (CCS-301): passphrase status. */
  async getSyncEncryptionStatus(): Promise<SyncEncryptionStatus> {
    return await typedInvoke("get_sync_encryption_status");
  },

  /** Set the sync passphrase (>= 8 chars); next upload encrypts the remote. */
  async setSyncPassphrase(passphrase: string): Promise<SyncEncryptionStatus> {
    return await typedInvoke("set_sync_passphrase", { passphrase });
  },

  /** Remove the sync passphrase; later uploads are plaintext again. */
  async clearSyncPassphrase(): Promise<SyncEncryptionStatus> {
    return await typedInvoke("clear_sync_passphrase");
  },

  /** Remote snapshot history (last 5, newest first) — CCS-302. */
  async listRemoteSnapshots(
    target: SyncTarget,
  ): Promise<RemoteSnapshotHistoryEntry[]> {
    return await typedInvoke("list_remote_snapshots", { target });
  },

  /** Download and apply a snapshot from the remote history. */
  async restoreRemoteSnapshot(
    target: SyncTarget,
    snapshotId: string,
  ): Promise<WebDavSyncResult> {
    return await typedInvoke("restore_remote_snapshot", { target, snapshotId });
  },

  async syncCurrentProvidersLive(): Promise<void> {
    const result = (await typedInvoke("sync_current_providers_live")) as {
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
    await typedInvoke("open_external", { url });
  },

  async setAutoLaunch(enabled: boolean): Promise<boolean> {
    return await typedInvoke("set_auto_launch", { enabled });
  },

  async getAutoLaunchStatus(): Promise<boolean> {
    return await typedInvoke("get_auto_launch_status");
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
    return await typedInvoke("get_tool_versions", { tools, wslShellByTool });
  },

  async runToolLifecycleAction(
    tools: string[],
    action: "install" | "update",
    wslShellByTool?: Record<
      string,
      { wslShell?: string | null; wslShellFlag?: string | null }
    >,
  ): Promise<void> {
    await typedInvoke("run_tool_lifecycle_action", {
      tools,
      action,
      wslShellByTool,
    });
  },

  /** 探测各工具安装分布：枚举所有安装、标记冲突、生成锚定升级命令。
   *  诊断按钮、升级前确认、升级后补诊共用此命令，各取所需字段。 */
  async probeToolInstallations(
    tools: string[],
  ): Promise<ToolInstallationReport[]> {
    return await typedInvoke("probe_tool_installations", { tools });
  },

  async getRectifierConfig(): Promise<RectifierConfig> {
    return await typedInvoke("get_rectifier_config");
  },

  async setRectifierConfig(config: RectifierConfig): Promise<boolean> {
    return await typedInvoke("set_rectifier_config", { config });
  },

  async getOptimizerConfig(): Promise<OptimizerConfig> {
    return await typedInvoke("get_optimizer_config");
  },

  async setOptimizerConfig(config: OptimizerConfig): Promise<boolean> {
    return await typedInvoke("set_optimizer_config", { config });
  },

  async getLogConfig(): Promise<LogConfig> {
    return await typedInvoke("get_log_config");
  },

  async setLogConfig(config: LogConfig): Promise<boolean> {
    return await typedInvoke("set_log_config", { config });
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

/**
 * Sync encryption status (CCS-301). Sync commands report encrypted-remote
 * problems with the error keys `sync.wrong_passphrase`,
 * `sync.passphrase_required`, `sync.decrypt_failed` and
 * `sync.passphrase_too_short` (see `sync_crypto.rs`).
 */
export interface SyncEncryptionStatus {
  /** A passphrase is configured: uploads are end-to-end encrypted. */
  enabled: boolean;
  /** Where the passphrase is stored. */
  backend: "keychain" | "file";
}

export type SyncTarget = "webdav" | "s3";

/** One entry of the remote `history.json` (CCS-302). */
export interface RemoteSnapshotHistoryEntry {
  snapshotId: string;
  createdAt: string;
  deviceName: string;
  encrypted: boolean;
}

export interface LogConfig {
  enabled: boolean;
  level: "error" | "warn" | "info" | "debug" | "trace";
}

export interface BackupEntry {
  filename: string;
  sizeBytes: number;
  createdAt: string;
  /** Renamed ("keep this") backups are excluded from automatic cleanup. */
  pinned?: boolean;
}

export const backupsApi = {
  async createDbBackup(): Promise<string> {
    return await typedInvoke("create_db_backup");
  },

  async listDbBackups(): Promise<BackupEntry[]> {
    return await typedInvoke("list_db_backups");
  },

  async restoreDbBackup(filename: string): Promise<string> {
    return await typedInvoke("restore_db_backup", { filename });
  },

  async renameDbBackup(oldFilename: string, newName: string): Promise<string> {
    return await typedInvoke("rename_db_backup", { oldFilename, newName });
  },

  async deleteDbBackup(filename: string): Promise<void> {
    await typedInvoke("delete_db_backup", { filename });
  },
};
