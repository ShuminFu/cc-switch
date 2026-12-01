import { typedInvoke } from "./commands";

import type { AppId } from "@/lib/api/types";
import type * as G from "@/types/generated/ipc";
import type { Refine } from "@/types/refine";
import type {
  DiscoverableSkill,
  MigrationResult,
  Skill,
  SkillFileDiff,
  SkillRepo,
  SkillUninstallResult,
  SkillUpdateInfo,
  SkillsShSearchResult,
  UnmanagedSkill,
} from "@/types/generated/ipc";
export type {
  AppType,
  DiscoverableSkill,
  MigrationResult,
  Skill,
  SkillFileDiff,
  SkillRepo,
  SkillUninstallResult,
  SkillUpdateInfo,
  SkillsShDiscoverableSkill,
  SkillsShSearchResult,
  UnmanagedSkill,
} from "@/types/generated/ipc";

/**
 * Apps a skill is enabled for. The backend stores the apps it manages; other
 * app ids (`claude-desktop`, `openclaw`) are absent and read as `undefined`.
 */
export type SkillApps = G.SkillApps & Partial<Record<AppId, boolean>>;

export type InstalledSkill = Refine<G.InstalledSkill, { apps: SkillApps }>;

export type ImportSkillSelection = Refine<
  G.ImportSkillSelection,
  { apps: SkillApps }
>;

export type SkillBackupEntry = Refine<
  G.SkillBackupEntry,
  { skill: InstalledSkill }
>;

// ========== API ==========

export const skillsApi = {
  // ========== 统一管理 API (v3.10.0+) ==========

  /** 获取所有已安装的 Skills */
  async getInstalled(): Promise<InstalledSkill[]> {
    return await typedInvoke("get_installed_skills");
  },

  /** 获取可恢复的 Skill 备份列表 */
  async getBackups(): Promise<SkillBackupEntry[]> {
    return await typedInvoke("get_skill_backups");
  },

  /** 删除 Skill 备份 */
  async deleteBackup(backupId: string): Promise<boolean> {
    return await typedInvoke("delete_skill_backup", { backupId });
  },

  /** 安装 Skill（统一安装） */
  async installUnified(
    skill: DiscoverableSkill,
    currentApp: AppId,
  ): Promise<InstalledSkill> {
    return await typedInvoke("install_skill_unified", { skill, currentApp });
  },

  /** 卸载 Skill（统一卸载） */
  async uninstallUnified(id: string): Promise<SkillUninstallResult> {
    return await typedInvoke("uninstall_skill_unified", { id });
  },

  /** 从备份恢复 Skill */
  async restoreBackup(
    backupId: string,
    currentApp: AppId,
  ): Promise<InstalledSkill> {
    return await typedInvoke("restore_skill_backup", { backupId, currentApp });
  },

  /** 切换 Skill 的应用启用状态 */
  async toggleApp(id: string, app: AppId, enabled: boolean): Promise<boolean> {
    return await typedInvoke("toggle_skill_app", { id, app, enabled });
  },

  /** 扫描未管理的 Skills */
  async scanUnmanaged(): Promise<UnmanagedSkill[]> {
    return await typedInvoke("scan_unmanaged_skills");
  },

  /** 从应用目录导入 Skills */
  async importFromApps(
    imports: ImportSkillSelection[],
  ): Promise<InstalledSkill[]> {
    return await typedInvoke("import_skills_from_apps", { imports });
  },

  /** 发现可安装的 Skills（从仓库获取） */
  async discoverAvailable(): Promise<DiscoverableSkill[]> {
    return await typedInvoke("discover_available_skills");
  },

  /** 检查 Skills 更新 */
  async checkUpdates(): Promise<SkillUpdateInfo[]> {
    return await typedInvoke("check_skill_updates");
  },

  /** 更新单个 Skill */
  async updateSkill(
    id: string,
    overwriteLocalChanges = false,
  ): Promise<InstalledSkill> {
    return await typedInvoke("update_skill", { id, overwriteLocalChanges });
  },

  /** Read-only per-file diff between the installed copy and the update (CCS-412). */
  async diffSkillUpdate(id: string): Promise<SkillFileDiff[]> {
    return await typedInvoke("diff_skill_update", { id });
  },

  /** 迁移 Skill 存储位置 */
  async migrateStorage(
    target: "cc_switch" | "unified",
  ): Promise<MigrationResult> {
    return await typedInvoke("migrate_skill_storage", { target });
  },

  /** 搜索 skills.sh 公共目录 */
  async searchSkillsSh(
    query: string,
    limit: number,
    offset: number,
  ): Promise<SkillsShSearchResult> {
    return await typedInvoke("search_skills_sh", { query, limit, offset });
  },

  // ========== 兼容旧 API ==========

  /** 获取技能列表（兼容旧 API） */
  async getAll(app: AppId = "claude"): Promise<Skill[]> {
    if (app === "claude") {
      return await typedInvoke("get_skills");
    }
    return await typedInvoke("get_skills_for_app", { app });
  },

  /** 安装技能（兼容旧 API） */
  async install(directory: string, app: AppId = "claude"): Promise<boolean> {
    if (app === "claude") {
      return await typedInvoke("install_skill", { directory });
    }
    return await typedInvoke("install_skill_for_app", { app, directory });
  },

  /** 卸载技能（兼容旧 API） */
  async uninstall(
    directory: string,
    app: AppId = "claude",
  ): Promise<SkillUninstallResult> {
    if (app === "claude") {
      return await typedInvoke("uninstall_skill", { directory });
    }
    return await typedInvoke("uninstall_skill_for_app", { app, directory });
  },

  // ========== 仓库管理 ==========

  /** 获取仓库列表 */
  async getRepos(): Promise<SkillRepo[]> {
    return await typedInvoke("get_skill_repos");
  },

  /** 添加仓库 */
  async addRepo(repo: SkillRepo): Promise<boolean> {
    return await typedInvoke("add_skill_repo", { repo });
  },

  /** 删除仓库 */
  async removeRepo(owner: string, name: string): Promise<boolean> {
    return await typedInvoke("remove_skill_repo", { owner, name });
  },

  // ========== ZIP 安装 ==========

  /** 打开 ZIP 文件选择对话框 */
  async openZipFileDialog(): Promise<string | null> {
    return await typedInvoke("open_zip_file_dialog");
  },

  /** 从 ZIP 文件安装 Skills */
  async installFromZip(
    filePath: string,
    currentApp: AppId,
  ): Promise<InstalledSkill[]> {
    return await typedInvoke("install_skills_from_zip", {
      filePath,
      currentApp,
    });
  },
};
