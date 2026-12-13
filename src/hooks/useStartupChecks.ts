import { useCallback, useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { invoke } from "@/lib/api/invoke";
import type { AppId } from "@/lib/api";
import type { EnvConflict } from "@/types/env";
import { checkAllEnvConflicts, checkEnvConflicts } from "@/lib/api/env";
import { settingsKeys, skillKeys } from "@/lib/query/keys";

const ENV_BANNER_DISMISSED_KEY = "env_banner_dismissed";

/**
 * One-shot startup notices (config and skills migration results) and the
 * environment-variable conflict banner, which is re-checked on app switch.
 */
export function useStartupChecks(activeApp: AppId) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [envConflicts, setEnvConflicts] = useState<EnvConflict[]>([]);
  const [showEnvBanner, setShowEnvBanner] = useState(false);

  useEffect(() => {
    const checkEnvOnStartup = async () => {
      try {
        const allConflicts = await checkAllEnvConflicts();
        const flatConflicts = Object.values(allConflicts).flat();

        if (flatConflicts.length > 0) {
          setEnvConflicts(flatConflicts);
          const dismissed = sessionStorage.getItem(ENV_BANNER_DISMISSED_KEY);
          if (!dismissed) {
            setShowEnvBanner(true);
          }
        }
      } catch (error) {
        console.error(
          "[App] Failed to check environment conflicts on startup:",
          error,
        );
      }
    };

    void checkEnvOnStartup();
  }, []);

  useEffect(() => {
    const checkMigration = async () => {
      try {
        const migrated = await invoke<boolean>("get_migration_result");
        if (migrated) {
          toast.success(
            t("migration.success", { defaultValue: "配置迁移成功" }),
            { closeButton: true },
          );
        }
      } catch (error) {
        console.error("[App] Failed to check migration result:", error);
      }
    };

    void checkMigration();
  }, [t]);

  useEffect(() => {
    const checkSkillsMigration = async () => {
      try {
        const result = await invoke<{ count: number; error?: string } | null>(
          "get_skills_migration_result",
        );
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
          await queryClient.invalidateQueries({ queryKey: skillKeys.all });
        }
      } catch (error) {
        console.error("[App] Failed to check skills migration result:", error);
      }
    };

    void checkSkillsMigration();
  }, [t, queryClient]);

  useEffect(() => {
    const checkAppConfigDirFallback = async () => {
      try {
        const fallback = await invoke<{
          configured: string;
          effective: string;
        } | null>("get_app_config_dir_fallback");
        if (!fallback) return;
        toast.warning(t("migration.configDirMissingTitle"), {
          description: t("migration.configDirMissingDescription", {
            configured: fallback.configured,
            effective: fallback.effective,
          }),
          duration: Infinity,
          closeButton: true,
          action: {
            label: t("migration.configDirMissingRetry"),
            onClick: () => {
              invoke("restart_app").catch((error: unknown) => {
                console.error("[App] Failed to restart app:", error);
              });
            },
          },
        });
      } catch (error) {
        console.error("[App] Failed to check app config dir status:", error);
      }
    };

    void checkAppConfigDirFallback();
  }, [t]);

  useEffect(() => {
    const checkSettingsLoadFailure = async () => {
      try {
        const failure = await invoke<{
          path: string;
          backupPath?: string;
          error: string;
        } | null>("get_settings_load_failure");
        if (!failure) return;
        console.error("[App] settings.json failed to load:", failure.error);
        toast.error(t("migration.settingsLoadFailedTitle"), {
          description: failure.backupPath
            ? t("migration.settingsLoadFailedDescription", {
                backup: failure.backupPath,
              })
            : t("migration.settingsLoadFailedNoBackup", {
                path: failure.path,
              }),
          duration: Infinity,
          closeButton: true,
          action: {
            label: t("migration.settingsLoadFailedReset"),
            onClick: () => {
              invoke("reset_settings_after_load_failure")
                .then(async () => {
                  toast.success(t("migration.settingsResetSuccess"));
                  await queryClient.invalidateQueries({
                    queryKey: settingsKeys.all,
                  });
                })
                .catch((error: unknown) => {
                  console.error("[App] Failed to reset settings:", error);
                  toast.error(t("migration.settingsResetFailed"), {
                    description: String(error),
                  });
                });
            },
          },
        });
      } catch (error) {
        console.error("[App] Failed to check settings load status:", error);
      }
    };

    void checkSettingsLoadFailure();
  }, [t, queryClient]);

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
          const dismissed = sessionStorage.getItem(ENV_BANNER_DISMISSED_KEY);
          if (!dismissed) {
            setShowEnvBanner(true);
          }
        }
      } catch (error) {
        console.error(
          "[App] Failed to check environment conflicts on app switch:",
          error,
        );
      }
    };

    void checkEnvOnSwitch();
  }, [activeApp]);

  const dismissEnvBanner = useCallback(() => {
    setShowEnvBanner(false);
    sessionStorage.setItem(ENV_BANNER_DISMISSED_KEY, "true");
  }, []);

  const recheckEnvConflicts = useCallback(async () => {
    try {
      const allConflicts = await checkAllEnvConflicts();
      const flatConflicts = Object.values(allConflicts).flat();
      setEnvConflicts(flatConflicts);
      if (flatConflicts.length === 0) {
        setShowEnvBanner(false);
      }
    } catch (error) {
      console.error(
        "[App] Failed to re-check conflicts after deletion:",
        error,
      );
    }
  }, []);

  return {
    envConflicts,
    showEnvBanner: showEnvBanner && envConflicts.length > 0,
    dismissEnvBanner,
    recheckEnvConflicts,
  };
}
