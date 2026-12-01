/**
 * Skills and skill repositories.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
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
} from "../skills";
import type { AppId } from "../types";

export interface SkillsCommands {
  add_skill_repo: {
    args: { repo: SkillRepo };
    result: boolean;
  };
  check_skill_updates: {
    args: void;
    result: SkillUpdateInfo[];
  };
  delete_skill_backup: {
    args: { backupId: string };
    result: boolean;
  };
  diff_skill_update: {
    args: { id: string };
    result: SkillFileDiff[];
  };
  discover_available_skills: {
    args: void;
    result: DiscoverableSkill[];
  };
  get_installed_skills: {
    args: void;
    result: InstalledSkill[];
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
  migrate_skill_storage: {
    args: { target: "cc_switch" | "unified" };
    result: MigrationResult;
  };
  remove_skill_repo: {
    args: { owner: string; name: string };
    result: boolean;
  };
  restore_skill_backup: {
    args: { backupId: string; currentApp: AppId };
    result: InstalledSkill;
  };
  scan_unmanaged_skills: {
    args: void;
    result: UnmanagedSkill[];
  };
  search_skills_sh: {
    args: { query: string; limit: number; offset: number };
    result: SkillsShSearchResult;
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
  update_skill: {
    args: { id: string; overwriteLocalChanges?: boolean };
    result: InstalledSkill;
  };
}
