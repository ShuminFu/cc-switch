import { commands } from "@/types/generated/commands";

import type { AppId } from "@/lib/api/types";
import type { SkillApps as GeneratedSkillApps } from "@/types/generated/SkillApps";
import type { InstalledSkill as GeneratedInstalledSkill } from "@/types/generated/InstalledSkill";
import type { SkillsShDiscoverableSkill } from "@/types/generated/SkillsShDiscoverableSkill";
import type { SkillUninstallResult } from "@/types/generated/SkillUninstallResult";
import type { SkillBackupEntry } from "@/types/generated/SkillBackupEntry";
import type { DiscoverableSkill } from "@/types/generated/DiscoverableSkill";
import type { UnmanagedSkill } from "@/types/generated/UnmanagedSkill";
import type { Skill } from "@/types/generated/Skill";
import type { SkillUpdateInfo } from "@/types/generated/SkillUpdateInfo";
import type { MigrationResult } from "@/types/generated/MigrationResult";
import type { SkillsShSearchResult } from "@/types/generated/SkillsShSearchResult";
import type { SkillRepo } from "@/types/generated/SkillRepo";
export type {
  SkillsShDiscoverableSkill,
  SkillUninstallResult,
  SkillBackupEntry,
  DiscoverableSkill,
  UnmanagedSkill,
  Skill,
  SkillUpdateInfo,
  MigrationResult,
  SkillsShSearchResult,
  SkillRepo,
};

/**
 * Per-app enable flags. The backend stores the apps skills support; the UI
 * indexes the map by any `AppId`, so the other apps read as `undefined`.
 */
export type SkillApps = GeneratedSkillApps & {
  "claude-desktop"?: boolean;
  openclaw?: boolean;
};

/** 已安装的 Skill（v3.10.0+ 统一结构） */
export type InstalledSkill = Omit<GeneratedInstalledSkill, "apps"> & {
  apps: SkillApps;
};

export type AppType =
  | "claude"
  | "claude-desktop"
  | "codex"
  | "gemini"
  | "grokbuild"
  | "opencode"
  | "openclaw"
  | "hermes";

/** 导入已有 Skill 时提交的应用启用状态 */
export interface ImportSkillSelection {
  directory: string;
  apps: SkillApps;
}

/** skills.sh 可发现的技能 */

// ========== API ==========

export const skillsApi = {
  // ========== 统一管理 API (v3.10.0+) ==========

  /** 获取所有已安装的 Skills */
  async getInstalled(): Promise<InstalledSkill[]> {
    return await commands.getInstalledSkills();
  },

  /** 获取可恢复的 Skill 备份列表 */
  async getBackups(): Promise<SkillBackupEntry[]> {
    return await commands.getSkillBackups();
  },

  /** 删除 Skill 备份 */
  async deleteBackup(backupId: string): Promise<boolean> {
    return await commands.deleteSkillBackup({ backupId });
  },

  /** 安装 Skill（统一安装） */
  async installUnified(
    skill: DiscoverableSkill,
    currentApp: AppId,
  ): Promise<InstalledSkill> {
    return await commands.installSkillUnified({ skill, currentApp });
  },

  /** 卸载 Skill（统一卸载） */
  async uninstallUnified(id: string): Promise<SkillUninstallResult> {
    return await commands.uninstallSkillUnified({ id });
  },

  /** 从备份恢复 Skill */
  async restoreBackup(
    backupId: string,
    currentApp: AppId,
  ): Promise<InstalledSkill> {
    return await commands.restoreSkillBackup({ backupId, currentApp });
  },

  /** 切换 Skill 的应用启用状态 */
  async toggleApp(id: string, app: AppId, enabled: boolean): Promise<boolean> {
    return await commands.toggleSkillApp({ id, app, enabled });
  },

  /** 扫描未管理的 Skills */
  async scanUnmanaged(): Promise<UnmanagedSkill[]> {
    return await commands.scanUnmanagedSkills();
  },

  /** 从应用目录导入 Skills */
  async importFromApps(
    imports: ImportSkillSelection[],
  ): Promise<InstalledSkill[]> {
    return await commands.importSkillsFromApps({ imports });
  },

  /** 发现可安装的 Skills（从仓库获取） */
  async discoverAvailable(): Promise<DiscoverableSkill[]> {
    return await commands.discoverAvailableSkills();
  },

  /** 检查 Skills 更新 */
  async checkUpdates(): Promise<SkillUpdateInfo[]> {
    return await commands.checkSkillUpdates();
  },

  /** PL-13: updates found by the last background or manual check (no network). */
  async getCachedUpdates(): Promise<SkillUpdateInfo[]> {
    return await commands.getCachedSkillUpdates();
  },

  /** 更新单个 Skill */
  async updateSkill(id: string): Promise<InstalledSkill> {
    return await commands.updateSkill({ id });
  },

  /** 迁移 Skill 存储位置 */
  async migrateStorage(
    target: "cc_switch" | "unified",
  ): Promise<MigrationResult> {
    return await commands.migrateSkillStorage({ target });
  },

  /** 搜索 skills.sh 公共目录 */
  async searchSkillsSh(
    query: string,
    limit: number,
    offset: number,
  ): Promise<SkillsShSearchResult> {
    return await commands.searchSkillsSh({ query, limit, offset });
  },

  // ========== 兼容旧 API ==========

  /** 获取技能列表（兼容旧 API） */
  async getAll(app: AppId = "claude"): Promise<Skill[]> {
    if (app === "claude") {
      return await commands.getSkills();
    }
    return await commands.getSkillsForApp({ app });
  },

  /** 安装技能（兼容旧 API） */
  async install(directory: string, app: AppId = "claude"): Promise<boolean> {
    if (app === "claude") {
      return await commands.installSkill({ directory });
    }
    return await commands.installSkillForApp({ app, directory });
  },

  /** 卸载技能（兼容旧 API） */
  async uninstall(
    directory: string,
    app: AppId = "claude",
  ): Promise<SkillUninstallResult> {
    if (app === "claude") {
      return await commands.uninstallSkill({ directory });
    }
    return await commands.uninstallSkillForApp({ app, directory });
  },

  // ========== 仓库管理 ==========

  /** 获取仓库列表 */
  async getRepos(): Promise<SkillRepo[]> {
    return await commands.getSkillRepos();
  },

  /** 添加仓库 */
  async addRepo(repo: SkillRepo): Promise<boolean> {
    return await commands.addSkillRepo({ repo });
  },

  /** 删除仓库 */
  async removeRepo(owner: string, name: string): Promise<boolean> {
    return await commands.removeSkillRepo({ owner, name });
  },

  // ========== ZIP 安装 ==========

  /** 打开 ZIP 文件选择对话框 */
  async openZipFileDialog(): Promise<string | null> {
    return await commands.openZipFileDialog();
  },

  /** 从 ZIP 文件安装 Skills */
  async installFromZip(
    filePath: string,
    currentApp: AppId,
  ): Promise<InstalledSkill[]> {
    return await commands.installSkillsFromZip({ filePath, currentApp });
  },

  // ========== EX-09: editor and project skills ==========

  /** Check SKILL.md front matter (errors are i18n keys). */
  validateSkillMd: (content: string) => commands.validateSkillMd({ content }),

  /** Create a skill from SKILL.md text, enabled for `apps`. */
  createSkill: (content: string, apps: AppId[]) =>
    commands.createSkill({ content, apps }),

  getSkillContent: (id: string) => commands.getSkillContent({ id }),

  updateSkillContent: (id: string, content: string) =>
    commands.updateSkillContent({ id, content }),

  /** Write a zip that "Install from ZIP" accepts. */
  exportSkillZip: (id: string, filePath: string) =>
    commands.exportSkillZip({ id, filePath }),

  /** Copy a skill into a project; returns the folder written. */
  installToProject: (
    id: string,
    projectDir: string,
    app: AppId,
    overwrite: boolean,
  ) => commands.installSkillToProject({ id, projectDir, app, overwrite }),
};
