import { useCallback, useEffect, useState } from "react";
import type { EnvConflict } from "@/types/env";
import { checkAllEnvConflicts, checkEnvConflicts } from "@/lib/api/env";

/** sessionStorage flag set when the user dismisses the env warning banner. */
export const ENV_BANNER_DISMISSED_KEY = "env_banner_dismissed";

/** Identity of a conflict in the banner list and its selection. */
export const envConflictKey = (conflict: EnvConflict): string =>
  `${conflict.varName}:${conflict.sourcePath}`;

const isBannerDismissed = (): boolean =>
  Boolean(sessionStorage.getItem(ENV_BANNER_DISMISSED_KEY));

export interface UseEnvConflictsResult {
  conflicts: EnvConflict[];
  showBanner: boolean;
  /**
   * Re-check all apps, replace the list and derive the banner visibility from
   * it (shown again when non-empty, unless dismissed this session). Never
   * rejects.
   */
  refresh: () => Promise<void>;
  /** Hide the banner for the rest of the session. */
  dismiss: () => void;
}

/**
 * Environment variable conflicts shown in the warning banner: checked for all
 * apps at startup, merged in for the active app on every app switch, and
 * re-checked on demand by `refresh` (e.g. after a delete).
 */
export function useEnvConflicts(activeApp: string): UseEnvConflictsResult {
  const [conflicts, setConflicts] = useState<EnvConflict[]>([]);
  const [showBanner, setShowBanner] = useState(false);

  useEffect(() => {
    const checkEnvOnStartup = async () => {
      try {
        const allConflicts = await checkAllEnvConflicts();
        const flatConflicts = Object.values(allConflicts).flat();

        if (flatConflicts.length > 0) {
          setConflicts(flatConflicts);
          if (!isBannerDismissed()) {
            setShowBanner(true);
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
    const checkEnvOnSwitch = async () => {
      try {
        const appConflicts = await checkEnvConflicts(activeApp);

        if (appConflicts.length > 0) {
          setConflicts((prev) => {
            const existingKeys = new Set(prev.map(envConflictKey));
            const newConflicts = appConflicts.filter(
              (c) => !existingKeys.has(envConflictKey(c)),
            );
            return [...prev, ...newConflicts];
          });
          if (!isBannerDismissed()) {
            setShowBanner(true);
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

  const refresh = useCallback(async () => {
    try {
      const allConflicts = await checkAllEnvConflicts();
      const flatConflicts = Object.values(allConflicts).flat();
      setConflicts(flatConflicts);
      setShowBanner(flatConflicts.length > 0 && !isBannerDismissed());
    } catch (error) {
      console.error("[App] Failed to re-check environment conflicts:", error);
    }
  }, []);

  const dismiss = useCallback(() => {
    setShowBanner(false);
    sessionStorage.setItem(ENV_BANNER_DISMISSED_KEY, "true");
  }, []);

  return { conflicts, showBanner, refresh, dismiss };
}
