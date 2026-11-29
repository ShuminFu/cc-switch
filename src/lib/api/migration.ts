import { invoke } from "@tauri-apps/api/core";

export interface SkillsMigrationResult {
  count: number;
  error?: string;
}

export interface SettingsRecoveryNotice {
  error: string;
  preservedPath?: string;
}

export const migrationApi = {
  /** Whether the legacy config was migrated on this launch. */
  async getMigrationResult(): Promise<boolean> {
    return invoke<boolean>("get_migration_result");
  },

  /** Result of the skills SSOT migration on this launch, if any. */
  async getSkillsMigrationResult(): Promise<SkillsMigrationResult | null> {
    return invoke<SkillsMigrationResult | null>("get_skills_migration_result");
  },

  /** Set when a corrupt settings.json was preserved and reset to defaults. */
  async getSettingsRecoveryNotice(): Promise<SettingsRecoveryNotice | null> {
    return invoke<SettingsRecoveryNotice | null>(
      "get_settings_recovery_notice",
    );
  },
};
