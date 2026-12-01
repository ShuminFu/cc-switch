// REF-04: generated, typed wrappers (src-tauri/src/ipc_bindings.rs).
import { commands } from "@/types/generated/commands";
import type { Settings, WebDavSyncSettings, S3SyncSettings } from "@/types";
import type { AppId } from "./types";
import type { OperationResult } from "@/types/generated/OperationResult";
import type { ToolVersion } from "@/types/generated/ToolVersion";
import type { SyncTransferResult } from "@/types/generated/SyncTransferResult";
import type { RemoteInfoResponse } from "@/types/generated/RemoteInfoResponse";
import type { ToolInstallationReport } from "@/types/generated/ToolInstallationReport";
import type { RectifierConfig } from "@/types/generated/RectifierConfig";
import type { OptimizerConfig } from "@/types/generated/OptimizerConfig";
import type { LogConfig } from "@/types/generated/LogConfig";
import type { BackupEntry } from "@/types/generated/BackupEntry";
import type { CodexUnifyHistoryRestoreResult } from "@/types/generated/CodexUnifyHistoryRestoreResult";
export type {
  ToolInstallationReport,
  RectifierConfig,
  OptimizerConfig,
  LogConfig,
  BackupEntry,
  CodexUnifyHistoryRestoreResult,
};
export type {
  OperationResult as ConfigTransferResult,
  OperationResult as WebDavTestResult,
  SyncTransferResult as WebDavSyncResult,
};

export const settingsApi = {
  async get(): Promise<Settings> {
    return await commands.getSettings<Settings>();
  },

  async save(settings: Settings): Promise<boolean> {
    return await commands.saveSettings(settings);
  },

  /** 是否存在统一 Codex 会话历史的迁移备份（关闭弹窗据此显示"恢复备份"勾选） */
  async hasCodexUnifyHistoryBackup(): Promise<boolean> {
    return await commands.hasCodexUnifyHistoryBackup();
  },

  /** 按迁移备份账本把当时迁入共享桶的官方会话还原回 openai 桶（幂等） */
  async restoreCodexUnifiedHistory(): Promise<CodexUnifyHistoryRestoreResult> {
    return await commands.restoreCodexUnifiedHistory();
  },

  async restart(): Promise<boolean> {
    return await commands.restartApp();
  },

  async installUpdateAndRestart(): Promise<boolean> {
    return await commands.installUpdateAndRestart();
  },

  async checkUpdates(): Promise<void> {
    await commands.checkForUpdates();
  },

  async isPortable(): Promise<boolean> {
    return await commands.isPortableMode();
  },

  async getConfigDir(appId: AppId): Promise<string> {
    return await commands.getConfigDir({ app: appId });
  },

  async openConfigFolder(appId: AppId): Promise<void> {
    await commands.openConfigFolder({ app: appId });
  },

  async pickDirectory(defaultPath?: string): Promise<string | null> {
    return await commands.pickDirectory({ defaultPath });
  },

  async selectConfigDirectory(defaultPath?: string): Promise<string | null> {
    return await commands.pickDirectory({ defaultPath });
  },

  async getClaudeCodeConfigPath(): Promise<string> {
    return await commands.getClaudeCodeConfigPath();
  },

  async getAppConfigPath(): Promise<string> {
    return await commands.getAppConfigPath();
  },

  async openAppConfigFolder(): Promise<void> {
    await commands.openAppConfigFolder();
  },

  async getAppConfigDirOverride(): Promise<string | null> {
    return await commands.getAppConfigDirOverride();
  },

  async setAppConfigDirOverride(path: string | null): Promise<boolean> {
    return await commands.setAppConfigDirOverride({ path });
  },

  async applyClaudePluginConfig(options: {
    official: boolean;
  }): Promise<boolean> {
    const { official } = options;
    return await commands.applyClaudePluginConfig({ official });
  },

  async applyClaudeOnboardingSkip(): Promise<boolean> {
    return await commands.applyClaudeOnboardingSkip();
  },

  async clearClaudeOnboardingSkip(): Promise<boolean> {
    return await commands.clearClaudeOnboardingSkip();
  },

  async saveFileDialog(defaultName: string): Promise<string | null> {
    return await commands.saveFileDialog({ defaultName });
  },

  async openFileDialog(): Promise<string | null> {
    return await commands.openFileDialog();
  },

  async exportConfigToFile(
    filePath: string,
    includeSecrets = true,
  ): Promise<OperationResult> {
    return await commands.exportConfigToFile({ filePath, includeSecrets });
  },

  async importConfigFromFile(filePath: string): Promise<OperationResult> {
    return await commands.importConfigFromFile({ filePath });
  },

  // ─── WebDAV sync ──────────────────────────────────────────

  async webdavTestConnection(
    settings: WebDavSyncSettings,
    preserveEmptyPassword = true,
  ): Promise<OperationResult> {
    return await commands.webdavTestConnection({
      settings,
      preserveEmptyPassword,
    });
  },

  async webdavSyncUpload(): Promise<SyncTransferResult> {
    return await commands.webdavSyncUpload();
  },

  async webdavSyncDownload(): Promise<SyncTransferResult> {
    return await commands.webdavSyncDownload();
  },

  async webdavSyncSaveSettings(
    settings: WebDavSyncSettings,
    passwordTouched = false,
  ): Promise<OperationResult> {
    return await commands.webdavSyncSaveSettings({
      settings,
      passwordTouched,
    });
  },

  async webdavSyncFetchRemoteInfo(): Promise<RemoteInfoResponse> {
    return await commands.webdavSyncFetchRemoteInfo();
  },

  // ===== S3 Sync API =====

  async s3TestConnection(
    settings: S3SyncSettings,
    preserveEmptyPassword = true,
  ): Promise<OperationResult> {
    return await commands.s3TestConnection({
      settings,
      preserveEmptyPassword,
    });
  },

  async s3SyncUpload(): Promise<SyncTransferResult> {
    return await commands.s3SyncUpload();
  },

  async s3SyncDownload(): Promise<SyncTransferResult> {
    return await commands.s3SyncDownload();
  },

  async s3SyncSaveSettings(
    settings: S3SyncSettings,
    passwordTouched: boolean,
  ): Promise<OperationResult> {
    return await commands.s3SyncSaveSettings({
      settings,
      passwordTouched,
    });
  },

  async s3SyncFetchRemoteInfo(): Promise<RemoteInfoResponse> {
    return await commands.s3SyncFetchRemoteInfo();
  },

  async syncCurrentProvidersLive(): Promise<void> {
    const result = await commands.syncCurrentProvidersLive();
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
    await commands.openExternal({ url });
  },

  async setAutoLaunch(enabled: boolean): Promise<boolean> {
    return await commands.setAutoLaunch({ enabled });
  },

  async getAutoLaunchStatus(): Promise<boolean> {
    return await commands.getAutoLaunchStatus();
  },

  async getToolVersions(
    tools?: string[],
    wslShellByTool?: Record<
      string,
      { wslShell?: string | null; wslShellFlag?: string | null }
    >,
  ): Promise<ToolVersion[]> {
    return await commands.getToolVersions({ tools, wslShellByTool });
  },

  async runToolLifecycleAction(
    tools: string[],
    action: "install" | "update",
    wslShellByTool?: Record<
      string,
      { wslShell?: string | null; wslShellFlag?: string | null }
    >,
  ): Promise<void> {
    await commands.runToolLifecycleAction({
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
    return await commands.probeToolInstallations({ tools });
  },

  async getRectifierConfig(): Promise<RectifierConfig> {
    return await commands.getRectifierConfig();
  },

  async setRectifierConfig(config: RectifierConfig): Promise<boolean> {
    return await commands.setRectifierConfig({ config });
  },

  async getOptimizerConfig(): Promise<OptimizerConfig> {
    return await commands.getOptimizerConfig();
  },

  async setOptimizerConfig(config: OptimizerConfig): Promise<boolean> {
    return await commands.setOptimizerConfig({ config });
  },

  async getLogConfig(): Promise<LogConfig> {
    return await commands.getLogConfig();
  },

  async setLogConfig(config: LogConfig): Promise<boolean> {
    return await commands.setLogConfig({ config });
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

export const backupsApi = {
  async createDbBackup(): Promise<string> {
    return await commands.createDbBackup();
  },

  async listDbBackups(): Promise<BackupEntry[]> {
    return await commands.listDbBackups();
  },

  async restoreDbBackup(filename: string): Promise<string> {
    return await commands.restoreDbBackup({ filename });
  },

  async renameDbBackup(oldFilename: string, newName: string): Promise<string> {
    return await commands.renameDbBackup({ oldFilename, newName });
  },

  async deleteDbBackup(filename: string): Promise<void> {
    await commands.deleteDbBackup({ filename });
  },
};
