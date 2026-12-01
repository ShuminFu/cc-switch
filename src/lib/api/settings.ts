import { commands as configCommands } from "./bindings/config";
import { commands as importexportCommands } from "./bindings/import_export";
import { commands as miscCommands } from "./bindings/misc";
import { commands as pluginCommands } from "./bindings/plugin";
import { commands as ssyncCommands } from "./bindings/s3_sync";
import { commands as syncRemoteCommands } from "./bindings/sync_remote";
import { commands as settingsCommands } from "./bindings/settings";
import { commands as webdavsyncCommands } from "./bindings/webdav_sync";
import { unwrap } from "@/lib/api/invoke";
import type { Settings, WebDavSyncSettings, S3SyncSettings } from "@/types";
import type { AppId } from "./types";

/** 由 Rust 生成（REF-02） */
export type ConfigTransferResult =
  import("./bindings/import_export").ConfigTransferResult;

/** 由 Rust 生成（REF-02） */
export type WebDavTestResult = import("./bindings/webdav_sync").SyncTestResult;

/** 由 Rust 生成（REF-02）；`skippedReason` 存在时不应报成功 */
export type CodexUnifyHistoryRestoreResult =
  import("./bindings/settings").CodexUnifyHistoryRestoreResult;

/** 由 Rust 生成（REF-02） */
export type WebDavSyncResult =
  import("./bindings/webdav_sync").SyncTransferResult;

/** 由 Rust 生成（DB-02） */
export type CodexMigrationBackup =
  import("./bindings/import_export").CodexMigrationBackup;

/** 由 Rust 生成（DB-05 / DB-F2） */
export type StorageStats = import("./bindings/import_export").StorageStats;

/** 由 Rust 生成（DB-F2） */
export type MaintenanceReport =
  import("./bindings/import_export").MaintenanceReport;

/** 由 Rust 生成（FEAT-12） */
export type SecretStorageStatus =
  import("./bindings/import_export").SecretStorageStatus;

/** 由 Rust 生成（FEAT-12） */
export type SecretMigrationReport =
  import("./bindings/import_export").SecretMigrationReport;
export type BackupScrubReport =
  import("./bindings/import_export").BackupScrubReport;

export const settingsApi = {
  async get(): Promise<Settings> {
    return await unwrap(settingsCommands.getSettings());
  },

  async save(settings: Settings): Promise<boolean> {
    return await unwrap(settingsCommands.saveSettings(settings));
  },

  /**
   * 只更新给定字段（UX-13）：后端以当前设置为基准合并，避免整份快照覆盖
   * 其他组件刚保存的修改。同步凭据与统一会话开关不能经此修改。
   */
  async patch(patch: Partial<Settings>): Promise<boolean> {
    return await unwrap(settingsCommands.patchSettings(patch));
  },

  /** 是否存在统一 Codex 会话历史的迁移备份（关闭弹窗据此显示"恢复备份"勾选） */
  async hasCodexUnifyHistoryBackup(): Promise<boolean> {
    return await unwrap(settingsCommands.hasCodexUnifyHistoryBackup());
  },

  /** 按迁移备份账本把当时迁入共享桶的官方会话还原回 openai 桶（幂等） */
  async restoreCodexUnifiedHistory(): Promise<CodexUnifyHistoryRestoreResult> {
    return await unwrap(settingsCommands.restoreCodexUnifiedHistory());
  },

  async restart(): Promise<boolean> {
    return await unwrap(settingsCommands.restartApp());
  },

  /** 按当前更新通道检查更新（FEAT-14）；无更新时为 null */
  async checkForUpdate(): Promise<{
    version: string;
    notes?: string | null;
    date?: string | null;
  } | null> {
    return await unwrap(settingsCommands.checkForUpdate());
  },

  async installUpdateAndRestart(): Promise<boolean> {
    return await unwrap(settingsCommands.installUpdateAndRestart());
  },

  async checkUpdates(): Promise<void> {
    await unwrap(miscCommands.checkForUpdates());
  },

  async isPortable(): Promise<boolean> {
    return await unwrap(miscCommands.isPortableMode());
  },

  async getConfigDir(appId: AppId): Promise<string> {
    return await unwrap(configCommands.getConfigDir(appId));
  },

  async openConfigFolder(appId: AppId): Promise<void> {
    await unwrap(configCommands.openConfigFolder(appId));
  },

  async pickDirectory(defaultPath?: string): Promise<string | null> {
    return await unwrap(configCommands.pickDirectory(defaultPath ?? null));
  },

  async selectConfigDirectory(defaultPath?: string): Promise<string | null> {
    return await unwrap(configCommands.pickDirectory(defaultPath ?? null));
  },

  async getClaudeCodeConfigPath(): Promise<string> {
    return await unwrap(configCommands.getClaudeCodeConfigPath());
  },

  async getAppConfigPath(): Promise<string> {
    return await unwrap(configCommands.getAppConfigPath());
  },

  /** 数据库升级页：检查是否有可安装的新版本（返回版本号或 null） */
  async checkAppUpdateAvailable(): Promise<string | null> {
    return await unwrap(settingsCommands.checkAppUpdateAvailable());
  },

  /** 启动时 config.json → SQLite 迁移是否刚完成 */
  async getMigrationResult(): Promise<boolean> {
    return await unwrap(miscCommands.getMigrationResult());
  },

  /** 启动时 Skills 存储迁移结果 */
  async getSkillsMigrationResult(): Promise<
    import("./bindings/misc").SkillsMigrationPayload | null
  > {
    return await unwrap(miscCommands.getSkillsMigrationResult());
  },

  /** 设置原生窗口主题（标题栏等） */
  async setWindowTheme(theme: string): Promise<void> {
    await unwrap(miscCommands.setWindowTheme(theme));
  },

  /** 通过后端写入系统剪贴板 */
  async copyTextToClipboard(text: string): Promise<void> {
    await unwrap(miscCommands.copyTextToClipboard(text));
  },

  /** 数据库与备份占用（DB-05） */
  async getStorageStats(): Promise<StorageStats> {
    return await unwrap(importexportCommands.getStorageStats());
  },

  /** VACUUM 数据库并截断 WAL，返回压缩后的占用（DB-05） */
  async compactDatabase(): Promise<StorageStats> {
    return await unwrap(importexportCommands.compactDatabase());
  },

  /** 立即按保留期设置清理日志与汇总（DB-F2） */
  async runStorageMaintenance(): Promise<MaintenanceReport> {
    return await unwrap(importexportCommands.runStorageMaintenance());
  },

  /** 供应商密钥存放位置：系统钥匙串 / 数据库（FEAT-12） */
  async getSecretStorageStatus(): Promise<SecretStorageStatus> {
    return await unwrap(importexportCommands.getSecretStorageStatus());
  },

  /** 把供应商密钥移入系统钥匙串；钥匙串不可用时报错且不做任何改动（FEAT-12） */
  async migrateSecretsToKeychain(): Promise<SecretMigrationReport> {
    return await unwrap(importexportCommands.migrateSecretsToKeychain());
  },

  /** 把供应商密钥从系统钥匙串移回数据库（FEAT-12） */
  async restoreSecretsFromKeychain(): Promise<SecretMigrationReport> {
    return await unwrap(importexportCommands.restoreSecretsFromKeychain());
  },

  /** 把旧备份 / config.json.migrated 中的明文密钥替换为钥匙串引用（仅钥匙串模式，FEAT-12） */
  async scrubBackupSecrets(): Promise<BackupScrubReport> {
    return await unwrap(importexportCommands.scrubBackupSecrets());
  },

  /** 上次运行崩溃时返回摘要并清除标记（只提示一次，PLAT-07） */
  async takeLastCrash(): Promise<string | null> {
    return await unwrap(miscCommands.takeLastCrash());
  },

  async openAppConfigFolder(): Promise<void> {
    await unwrap(configCommands.openAppConfigFolder());
  },

  async getAppConfigDirOverride(): Promise<string | null> {
    return await unwrap(settingsCommands.getAppConfigDirOverride());
  },

  /** 把当前数据（数据库 + Skills）复制到新的配置目录（SET-02） */
  async copyAppDataToDir(path: string): Promise<string[]> {
    return await unwrap(settingsCommands.copyAppDataToDir(path));
  },

  async setAppConfigDirOverride(path: string | null): Promise<boolean> {
    return await unwrap(settingsCommands.setAppConfigDirOverride(path ?? null));
  },

  async applyClaudePluginConfig(options: {
    official: boolean;
  }): Promise<boolean> {
    const { official } = options;
    return await unwrap(pluginCommands.applyClaudePluginConfig(official));
  },

  async applyClaudeOnboardingSkip(): Promise<boolean> {
    return await unwrap(pluginCommands.applyClaudeOnboardingSkip());
  },

  async clearClaudeOnboardingSkip(): Promise<boolean> {
    return await unwrap(pluginCommands.clearClaudeOnboardingSkip());
  },

  /** 保存文件对话框；不传 filter 时为 SQL（数据库导出） */
  async saveFileDialog(
    defaultName: string,
    filter?: { name: string; extensions: string[] },
  ): Promise<string | null> {
    return await unwrap(
      importexportCommands.saveFileDialog(
        defaultName,
        filter?.name ?? null,
        filter?.extensions ?? null,
      ),
    );
  },

  async openFileDialog(filter?: {
    name: string;
    extensions: string[];
  }): Promise<string | null> {
    return await unwrap(
      importexportCommands.openFileDialog(
        filter?.name ?? null,
        filter?.extensions ?? null,
      ),
    );
  },

  async exportConfigToFile(filePath: string): Promise<ConfigTransferResult> {
    return await unwrap(importexportCommands.exportConfigToFile(filePath));
  },

  async importConfigFromFile(filePath: string): Promise<ConfigTransferResult> {
    return await unwrap(importexportCommands.importConfigFromFile(filePath));
  },

  // ─── WebDAV sync ──────────────────────────────────────────

  async webdavTestConnection(
    settings: WebDavSyncSettings,
    preserveEmptyPassword = true,
  ): Promise<WebDavTestResult> {
    return await unwrap(
      webdavsyncCommands.webdavTestConnection(
        settings,
        preserveEmptyPassword ?? null,
      ),
    );
  },

  async webdavSyncUpload(): Promise<WebDavSyncResult> {
    return await unwrap(webdavsyncCommands.webdavSyncUpload());
  },

  async webdavSyncDownload(): Promise<WebDavSyncResult> {
    return await unwrap(webdavsyncCommands.webdavSyncDownload());
  },

  async webdavSyncSaveSettings(
    settings: WebDavSyncSettings,
    passwordTouched = false,
  ): Promise<{ success: boolean }> {
    return await unwrap(
      webdavsyncCommands.webdavSyncSaveSettings(
        settings,
        passwordTouched ?? null,
      ),
    );
  },

  async webdavSyncFetchRemoteInfo(): Promise<
    import("./bindings/webdav_sync").RemoteSnapshotResult
  > {
    return await unwrap(webdavsyncCommands.webdavSyncFetchRemoteInfo());
  },

  // ===== S3 Sync API =====

  async s3TestConnection(
    settings: S3SyncSettings,
    preserveEmptyPassword = true,
  ): Promise<WebDavTestResult> {
    return await unwrap(
      ssyncCommands.s3TestConnection(settings, preserveEmptyPassword ?? null),
    );
  },

  async s3SyncUpload(): Promise<WebDavSyncResult> {
    return await unwrap(ssyncCommands.s3SyncUpload());
  },

  async s3SyncDownload(): Promise<WebDavSyncResult> {
    return await unwrap(ssyncCommands.s3SyncDownload());
  },

  async s3SyncSaveSettings(
    settings: S3SyncSettings,
    passwordTouched: boolean,
  ): Promise<{ success: boolean }> {
    return await unwrap(
      ssyncCommands.s3SyncSaveSettings(settings, passwordTouched ?? null),
    );
  },

  /** 远端当前快照与历史还原点（SYNC-F3） */
  async syncListRemoteSnapshots(
    transport: import("./bindings/sync_remote").SyncTransport,
  ): Promise<import("./bindings/sync_remote").RemoteSnapshotEntry[]> {
    return await unwrap(syncRemoteCommands.syncListRemoteSnapshots(transport));
  },

  /** 从远端历史快照还原，返回安全备份 ID（SYNC-F3） */
  async syncRestoreRemoteSnapshot(
    transport: import("./bindings/sync_remote").SyncTransport,
    manifestPath: string,
  ): Promise<string> {
    return await unwrap(
      syncRemoteCommands.syncRestoreRemoteSnapshot(transport, manifestPath),
    );
  },

  /** 上传前比较本机与远端（SYNC-F1） */
  async syncCheckConflict(
    transport: import("./bindings/sync_remote").SyncTransport,
  ): Promise<import("./bindings/sync_remote").SyncConflictInfo> {
    return await unwrap(syncRemoteCommands.syncCheckConflict(transport));
  },

  async s3SyncFetchRemoteInfo(): Promise<
    import("./bindings/webdav_sync").RemoteSnapshotResult
  > {
    return await unwrap(ssyncCommands.s3SyncFetchRemoteInfo());
  },

  async syncCurrentProvidersLive(): Promise<void> {
    const result = (await unwrap(
      importexportCommands.syncCurrentProvidersLive(),
    )) as {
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
    await unwrap(miscCommands.openExternal(url));
  },

  async setAutoLaunch(enabled: boolean): Promise<boolean> {
    return await unwrap(settingsCommands.setAutoLaunch(enabled));
  },

  async getAutoLaunchStatus(): Promise<boolean> {
    return await unwrap(settingsCommands.getAutoLaunchStatus());
  },

  async getToolVersions(
    tools?: string[],
    wslShellByTool?: Record<
      string,
      { wslShell?: string | null; wslShellFlag?: string | null }
    >,
  ): Promise<import("./bindings/misc").ToolVersion[]> {
    return await unwrap(
      miscCommands.getToolVersions(tools ?? null, wslShellByTool ?? null),
    );
  },

  async runToolLifecycleAction(
    tools: string[],
    action: "install" | "update",
    wslShellByTool?: Record<
      string,
      { wslShell?: string | null; wslShellFlag?: string | null }
    >,
  ): Promise<void> {
    await unwrap(
      miscCommands.runToolLifecycleAction(
        tools,
        action,
        wslShellByTool ?? null,
      ),
    );
  },

  /** 取消正在进行的安装 / 升级（PLAT-10） */
  async cancelToolLifecycleAction(): Promise<void> {
    await unwrap(miscCommands.cancelToolLifecycleAction());
  },

  /** 探测各工具安装分布：枚举所有安装、标记冲突、生成锚定升级命令。
   *  诊断按钮、升级前确认、升级后补诊共用此命令，各取所需字段。 */
  async probeToolInstallations(
    tools: string[],
  ): Promise<ToolInstallationReport[]> {
    return await unwrap(miscCommands.probeToolInstallations(tools));
  },

  async getRectifierConfig(): Promise<RectifierConfig> {
    return await unwrap(settingsCommands.getRectifierConfig());
  },

  async setRectifierConfig(config: RectifierConfig): Promise<boolean> {
    return await unwrap(settingsCommands.setRectifierConfig(config));
  },

  async getOptimizerConfig(): Promise<OptimizerConfig> {
    return await unwrap(settingsCommands.getOptimizerConfig());
  },

  async setOptimizerConfig(config: OptimizerConfig): Promise<boolean> {
    return await unwrap(settingsCommands.setOptimizerConfig(config));
  },

  async getLogConfig(): Promise<LogConfig> {
    return await unwrap(settingsCommands.getLogConfig());
  },

  async setLogConfig(config: LogConfig): Promise<boolean> {
    return await unwrap(settingsCommands.setLogConfig(config));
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

// 由 Rust 生成（REF-02）
export type RectifierConfig = import("./bindings/settings").RectifierConfig;
export type OptimizerConfig = import("./bindings/settings").OptimizerConfig;
export type LogLevel = import("./bindings/settings").LogLevel;
export type LogConfig = import("./bindings/settings").LogConfig;

/** 由 Rust 生成（DB-F1：含固定、备注、schema 版本、日志标记与数量） */
export type BackupEntry = import("./bindings/import_export").BackupEntry;
export type ContentSummary = import("./bindings/import_export").ContentSummary;

export const backupsApi = {
  async createDbBackup(): Promise<string> {
    return await unwrap(importexportCommands.createDbBackup());
  },

  async listDbBackups(): Promise<BackupEntry[]> {
    return await unwrap(importexportCommands.listDbBackups());
  },

  async restoreDbBackup(filename: string): Promise<string> {
    return await unwrap(importexportCommands.restoreDbBackup(filename));
  },

  async renameDbBackup(oldFilename: string, newName: string): Promise<string> {
    return await unwrap(
      importexportCommands.renameDbBackup(oldFilename, newName),
    );
  },

  async deleteDbBackup(filename: string): Promise<void> {
    await unwrap(importexportCommands.deleteDbBackup(filename));
  },

  /** Codex 会话迁移留下的备份目录（DB-02） */
  async listCodexMigrationBackups(): Promise<CodexMigrationBackup[]> {
    return await unwrap(importexportCommands.listCodexMigrationBackups());
  },

  async deleteCodexMigrationBackup(
    migration: string,
    name: string,
  ): Promise<void> {
    await unwrap(
      importexportCommands.deleteCodexMigrationBackup(migration, name),
    );
  },

  /** 固定备份（不参与轮转）/ 设置备注（DB-F1） */
  async setDbBackupMeta(
    filename: string,
    pinned: boolean,
    note: string | null,
  ): Promise<void> {
    await unwrap(importexportCommands.setDbBackupMeta(filename, pinned, note));
  },

  /** 当前数据库的供应商 / MCP 等数量，用于恢复前对比（DB-F1） */
  async getContentSummary(): Promise<ContentSummary> {
    return await unwrap(importexportCommands.getContentSummary());
  },
};
