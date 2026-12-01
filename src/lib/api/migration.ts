import { typedInvoke } from "./commands";
import type {
  SettingsRecoveryNotice,
  SkillsMigrationResult,
} from "@/types/generated/ipc";
export type {
  SettingsRecoveryNotice,
  SkillsMigrationResult,
} from "@/types/generated/ipc";

export const migrationApi = {
  /** Whether the legacy config was migrated on this launch. */
  async getMigrationResult(): Promise<boolean> {
    return typedInvoke("get_migration_result");
  },

  /** Result of the skills SSOT migration on this launch, if any. */
  async getSkillsMigrationResult(): Promise<SkillsMigrationResult | null> {
    return typedInvoke("get_skills_migration_result");
  },

  /** Set when a corrupt settings.json was preserved and reset to defaults. */
  async getSettingsRecoveryNotice(): Promise<SettingsRecoveryNotice | null> {
    return typedInvoke("get_settings_recovery_notice");
  },
};
