import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import type { AppId } from "@/lib/api";
import { checkAllEnvConflicts, checkEnvConflicts } from "@/lib/api/env";
import { migrationApi } from "@/lib/api/migration";
import { queryKeys } from "@/lib/query/keys";
import type { EnvConflict } from "@/types/env";

const ENV_BANNER_DISMISSED_KEY = "env_banner_dismissed";

/**
 * One-off checks run when the app starts (extracted from App.tsx, CCS-213):
 * - environment-variable conflicts (on startup and on every app switch,
 *   kept per app so the banner only shows the active app's conflicts)
 * - legacy config migration result toast
 * - skills SSOT migration result toast
 */
export function useStartupChecks(activeApp: AppId) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const [envConflictsByApp, setEnvConflictsByApp] = useState<
    Record<string, EnvConflict[]>
  >({});
  const [showEnvBanner, setShowEnvBanner] = useState(false);
  const envConflicts = envConflictsByApp[activeApp] ?? [];

  const revealEnvBanner = useCallback(() => {
    if (!sessionStorage.getItem(ENV_BANNER_DISMISSED_KEY)) {
      setShowEnvBanner(true);
    }
  }, []);

  useEffect(() => {
    const checkEnvOnStartup = async () => {
      try {
        const allConflicts = await checkAllEnvConflicts();
        const flatConflicts = Object.values(allConflicts).flat();
        setEnvConflictsByApp(allConflicts);

        if (flatConflicts.length > 0) {
          revealEnvBanner();
        }
      } catch (error) {
        console.error(
          "[App] Failed to check environment conflicts on startup:",
          error,
        );
      }
    };

    checkEnvOnStartup();
  }, [revealEnvBanner]);

  useEffect(() => {
    const checkMigration = async () => {
      try {
        const migrated = await migrationApi.getMigrationResult();
        if (migrated) {
          toast.success(t("migration.success"), { closeButton: true });
        }
      } catch (error) {
        console.error("[App] Failed to check migration result:", error);
      }
    };

    checkMigration();
  }, [t]);

  useEffect(() => {
    const checkSkillsMigration = async () => {
      try {
        const result = await migrationApi.getSkillsMigrationResult();
        if (result?.error) {
          toast.error(t("migration.skillsFailed"), {
            description: t("migration.skillsFailedDescription"),
            closeButton: true,
          });
          console.error("[App] Skills SSOT migration failed:", result.error);
          return;
        }
        if (result && result.count > 0) {
          toast.success(t("migration.skillsSuccess", { count: result.count }), {
            closeButton: true,
          });
          await queryClient.invalidateQueries({
            queryKey: queryKeys.skills.all,
          });
        }
      } catch (error) {
        console.error("[App] Failed to check skills migration result:", error);
      }
    };

    checkSkillsMigration();
  }, [t, queryClient]);

  useEffect(() => {
    const checkSettingsRecovery = async () => {
      try {
        const notice = await migrationApi.getSettingsRecoveryNotice();
        if (notice) {
          toast.error(t("settings.recoveredFromCorruption"), {
            description: notice.preservedPath
              ? t("settings.recoveredFromCorruptionPreserved", {
                  path: notice.preservedPath,
                })
              : notice.error,
            closeButton: true,
            duration: Infinity,
          });
        }
      } catch (error) {
        console.error("[App] Failed to check settings recovery:", error);
      }
    };

    checkSettingsRecovery();
  }, [t]);

  useEffect(() => {
    const checkEnvOnSwitch = async () => {
      try {
        const conflicts = await checkEnvConflicts(activeApp);
        // 替换（而非累加）当前应用的冲突列表，已解决的冲突会被清除
        setEnvConflictsByApp((prev) => ({ ...prev, [activeApp]: conflicts }));

        if (conflicts.length > 0) {
          revealEnvBanner();
        }
      } catch (error) {
        console.error(
          "[App] Failed to check environment conflicts on app switch:",
          error,
        );
      }
    };

    checkEnvOnSwitch();
  }, [activeApp, revealEnvBanner]);

  const dismissEnvBanner = useCallback(() => {
    setShowEnvBanner(false);
    sessionStorage.setItem(ENV_BANNER_DISMISSED_KEY, "true");
  }, []);

  /** Re-check after the user deleted conflicting variables. */
  const recheckEnvConflicts = useCallback(async () => {
    try {
      const allConflicts = await checkAllEnvConflicts();
      setEnvConflictsByApp(allConflicts);
      if ((allConflicts[activeApp] ?? []).length === 0) {
        setShowEnvBanner(false);
      }
    } catch (error) {
      console.error(
        "[App] Failed to re-check conflicts after deletion:",
        error,
      );
    }
  }, [activeApp]);

  return {
    envConflicts,
    showEnvBanner,
    dismissEnvBanner,
    recheckEnvConflicts,
  };
}
