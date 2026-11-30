import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { checkAllEnvConflicts, checkEnvConflicts } from "@/lib/api/env";
import { settingsApi } from "@/lib/api/settings";
import { queryKeys } from "@/lib/query/keys";
import type { AppId } from "@/lib/api/types";
import type { EnvConflict } from "@/types/env";
import { logger } from "@/lib/log";

/**
 * Environment-variable conflict detection for the warning banner (REF-14,
 * extracted from App.tsx): checks every app on startup and the active app on
 * each switch, merging newly found conflicts.
 */
export function useEnvConflicts(activeApp: AppId) {
  const [envConflicts, setEnvConflicts] = useState<EnvConflict[]>([]);
  const [showEnvBanner, setShowEnvBanner] = useState(false);

  useEffect(() => {
    const checkEnvOnStartup = async () => {
      try {
        const allConflicts = await checkAllEnvConflicts();
        const flatConflicts = Object.values(allConflicts).flat();

        if (flatConflicts.length > 0) {
          setEnvConflicts(flatConflicts);
          const dismissed = sessionStorage.getItem("env_banner_dismissed");
          if (!dismissed) {
            setShowEnvBanner(true);
          }
        }
      } catch (error) {
        logger.error(
          "[App] Failed to check environment conflicts on startup:",
          error,
        );
      }
    };

    void checkEnvOnStartup();
  }, []);

  useEffect(() => {
    const checkEnvOnSwitch = async () => {
      try {
        const conflicts = await checkEnvConflicts(activeApp);

        if (conflicts.length > 0) {
          setEnvConflicts((prev) => {
            const existingKeys = new Set(
              prev.map((c) => `${c.varName}:${c.sourcePath}`),
            );
            const newConflicts = conflicts.filter(
              (c) => !existingKeys.has(`${c.varName}:${c.sourcePath}`),
            );
            return [...prev, ...newConflicts];
          });
          const dismissed = sessionStorage.getItem("env_banner_dismissed");
          if (!dismissed) {
            setShowEnvBanner(true);
          }
        }
      } catch (error) {
        logger.error(
          "[App] Failed to check environment conflicts on app switch:",
          error,
        );
      }
    };

    void checkEnvOnSwitch();
  }, [activeApp]);

  /** Hide the banner for the rest of this session. */
  const dismissEnvBanner = () => {
    setShowEnvBanner(false);
    sessionStorage.setItem("env_banner_dismissed", "true");
  };

  /** Re-scan after the user deleted conflicting variables. */
  const recheckEnvConflicts = async () => {
    try {
      const allConflicts = await checkAllEnvConflicts();
      const flatConflicts = Object.values(allConflicts).flat();
      setEnvConflicts(flatConflicts);
      if (flatConflicts.length === 0) {
        setShowEnvBanner(false);
      }
    } catch (error) {
      logger.error("[App] Failed to re-check conflicts after deletion:", error);
    }
  };

  return {
    envConflicts,
    setEnvConflicts,
    showEnvBanner,
    setShowEnvBanner,
    dismissEnvBanner,
    recheckEnvConflicts,
  };
}

/**
 * One-off startup notices for completed data migrations (REF-14).
 */
export function useStartupMigrationNotices() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  useEffect(() => {
    const checkMigration = async () => {
      try {
        const migrated = await settingsApi.getMigrationResult();
        if (migrated) {
          toast.success(t("migration.success"), { closeButton: true });
        }
      } catch (error) {
        logger.error("[App] Failed to check migration result:", error);
      }
    };

    void checkMigration();
  }, [t]);

  useEffect(() => {
    const checkSkillsMigration = async () => {
      try {
        const result = await settingsApi.getSkillsMigrationResult();
        if (result?.error) {
          toast.error(t("migration.skillsFailed"), {
            description: t("migration.skillsFailedDescription"),
            closeButton: true,
          });
          logger.error("[App] Skills SSOT migration failed:", result.error);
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
        logger.error("[App] Failed to check skills migration result:", error);
      }
    };

    void checkSkillsMigration();
  }, [t, queryClient]);
}
