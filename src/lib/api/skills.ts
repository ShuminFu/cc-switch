import { commands as importexportCommands } from "./bindings/import_export";
import { commands as skillCommands } from "./bindings/skill";
import { unwrap, trustArg } from "@/lib/api/invoke";

import type { AppId } from "@/lib/api/types";

export type AppType =
  | "claude"
  | "claude-desktop"
  | "codex"
  | "gemini"
  | "grokbuild"
  | "opencode"
  | "openclaw"
  | "hermes";

export type SkillApps = import("./bindings/skill").SkillApps;

export type InstalledSkill = import("./bindings/skill").InstalledSkill;

export type SkillUninstallResult =
  import("./bindings/skill").SkillUninstallResult;

export type SkillBackupEntry = import("./bindings/skill").SkillBackupEntry;

export type DiscoverableSkill = import("./bindings/skill").DiscoverableSkill;

export type UnmanagedSkill = import("./bindings/skill").UnmanagedSkill;

export type ImportSkillSelection =
  import("./bindings/skill").ImportSkillSelection;

export type Skill = import("./bindings/skill").Skill;

export type SkillUpdateInfo = import("./bindings/skill").SkillUpdateInfo;

export type MigrationResult = import("./bindings/skill").MigrationResult;

export type SkillsShDiscoverableSkill =
  import("./bindings/skill").SkillsShDiscoverableSkill;

export type SkillsShSearchResult =
  import("./bindings/skill").SkillsShSearchResult;

export type SkillRepo = import("./bindings/skill").SkillRepo;

export type SkillChangelog = import("./bindings/skill").SkillChangelog;

export type SkillFileChange = import("./bindings/skill").SkillFileChange;

export type SkillTokenStatus = import("./bindings/skill").SkillTokenStatus;

// ========== API ==========

export const skillsApi = {
  // ========== 统一管理 API (v3.10.0+) ==========

  /** 获取所有已安装的 Skills */
  async getInstalled(): Promise<InstalledSkill[]> {
    return await unwrap(skillCommands.getInstalledSkills());
  },

  /** 获取可恢复的 Skill 备份列表 */
  async getBackups(): Promise<SkillBackupEntry[]> {
    return await unwrap(skillCommands.getSkillBackups());
  },

  /** 删除 Skill 备份 */
  async deleteBackup(backupId: string): Promise<boolean> {
    return await unwrap(skillCommands.deleteSkillBackup(backupId));
  },

  /** 安装 Skill（统一安装） */
  async installUnified(
    skill: DiscoverableSkill,
    currentApp: AppId,
  ): Promise<InstalledSkill> {
    return await unwrap(
      skillCommands.installSkillUnified(trustArg(skill), currentApp),
    );
  },

  /** 卸载 Skill（统一卸载） */
  async uninstallUnified(id: string): Promise<SkillUninstallResult> {
    return await unwrap(skillCommands.uninstallSkillUnified(id));
  },

  /** 从备份恢复 Skill */
  async restoreBackup(
    backupId: string,
    currentApp: AppId,
  ): Promise<InstalledSkill> {
    return await unwrap(skillCommands.restoreSkillBackup(backupId, currentApp));
  },

  /** 切换 Skill 的应用启用状态 */
  async toggleApp(id: string, app: AppId, enabled: boolean): Promise<boolean> {
    return await unwrap(skillCommands.toggleSkillApp(id, app, enabled));
  },

  /** 扫描未管理的 Skills */
  async scanUnmanaged(): Promise<UnmanagedSkill[]> {
    return await unwrap(skillCommands.scanUnmanagedSkills());
  },

  /** 从应用目录导入 Skills */
  async importFromApps(
    imports: ImportSkillSelection[],
  ): Promise<InstalledSkill[]> {
    return await unwrap(skillCommands.importSkillsFromApps(imports));
  },

  /** 发现可安装的 Skills（从仓库获取） */
  async discoverAvailable(): Promise<DiscoverableSkill[]> {
    return await unwrap(skillCommands.discoverAvailableSkills());
  },

  /** 检查 Skills 更新 */
  async checkUpdates(): Promise<SkillUpdateInfo[]> {
    return await unwrap(skillCommands.checkSkillUpdates());
  },

  /** 更新单个 Skill */
  async updateSkill(id: string): Promise<InstalledSkill> {
    return await unwrap(skillCommands.updateSkill(id));
  },

  /** 固定到 tag / 提交 SHA；传 null 取消固定（SKILL-F1） */
  async setPin(id: string, gitRef: string | null): Promise<InstalledSkill> {
    return await unwrap(skillCommands.setSkillPin(id, gitRef));
  },

  /** 已安装提交之后触及该 Skill 的提交（SKILL-F1） */
  async getChangelog(id: string): Promise<SkillChangelog> {
    return await unwrap(skillCommands.getSkillChangelog(id));
  },

  /** 是否定时检查 Skill 更新（SKILL-F1） */
  async getAutoCheckUpdates(): Promise<boolean> {
    return await unwrap(skillCommands.getSkillAutoCheckUpdates());
  },

  async setAutoCheckUpdates(enabled: boolean): Promise<void> {
    await unwrap(skillCommands.setSkillAutoCheckUpdates(enabled));
  },

  /** GitHub 令牌状态（不含令牌本身，SKILL-F2） */
  async getGithubTokenStatus(): Promise<SkillTokenStatus> {
    return await unwrap(skillCommands.getSkillGithubTokenStatus());
  },

  /** 保存 / 清除（null）私有仓库用的 GitHub 令牌（SKILL-F2） */
  async setGithubToken(token: string | null): Promise<void> {
    await unwrap(skillCommands.setSkillGithubToken(token));
  },

  /** 迁移 Skill 存储位置 */
  async migrateStorage(
    target: "cc_switch" | "unified",
  ): Promise<MigrationResult> {
    return await unwrap(skillCommands.migrateSkillStorage(target));
  },

  /** 搜索 skills.sh 公共目录 */
  async searchSkillsSh(
    query: string,
    limit: number,
    offset: number,
  ): Promise<SkillsShSearchResult> {
    return await unwrap(skillCommands.searchSkillsSh(query, limit, offset));
  },

  // ========== 兼容旧 API ==========

  /** 获取技能列表（兼容旧 API） */
  async getAll(app: AppId = "claude"): Promise<Skill[]> {
    if (app === "claude") {
      return await unwrap(skillCommands.getSkills());
    }
    return await unwrap(skillCommands.getSkillsForApp(app));
  },

  /** 安装技能（兼容旧 API） */
  async install(directory: string, app: AppId = "claude"): Promise<boolean> {
    if (app === "claude") {
      return await unwrap(skillCommands.installSkill(directory));
    }
    return await unwrap(skillCommands.installSkillForApp(app, directory));
  },

  /** 卸载技能（兼容旧 API） */
  async uninstall(
    directory: string,
    app: AppId = "claude",
  ): Promise<SkillUninstallResult> {
    if (app === "claude") {
      return await unwrap(skillCommands.uninstallSkill(directory));
    }
    return await unwrap(skillCommands.uninstallSkillForApp(app, directory));
  },

  // ========== 仓库管理 ==========

  /** 获取仓库列表 */
  async getRepos(): Promise<SkillRepo[]> {
    return await unwrap(skillCommands.getSkillRepos());
  },

  /** 添加仓库 */
  async addRepo(repo: SkillRepo): Promise<boolean> {
    return await unwrap(skillCommands.addSkillRepo(repo));
  },

  /** 删除仓库 */
  async removeRepo(owner: string, name: string): Promise<boolean> {
    return await unwrap(skillCommands.removeSkillRepo(owner, name));
  },

  // ========== ZIP 安装 ==========

  /** 打开 ZIP 文件选择对话框 */
  async openZipFileDialog(): Promise<string | null> {
    return await unwrap(importexportCommands.openZipFileDialog());
  },

  /** 从 ZIP 文件安装 Skills */
  async installFromZip(
    filePath: string,
    currentApp: AppId,
  ): Promise<InstalledSkill[]> {
    return await unwrap(
      skillCommands.installSkillsFromZip(filePath, currentApp),
    );
  },
};
