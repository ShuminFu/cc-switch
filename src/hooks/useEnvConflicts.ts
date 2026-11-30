import { useCallback, useEffect, useState } from "react";
import type { AppId } from "@/lib/api";
import type { EnvConflict } from "@/types/env";
import { checkAllEnvConflicts, checkEnvConflicts } from "@/lib/api/env";

const DISMISSED_KEY = "env_banner_dismissed";

const isBannerDismissed = () => Boolean(sessionStorage.getItem(DISMISSED_KEY));

const conflictKey = (c: EnvConflict) => `${c.varName}:${c.sourcePath}`;

/**
 * Environment-variable conflict state for the warning banner: checks every
 * app on startup and the active app on each switch. Dismissal lasts for the
 * session.
 */
export function useEnvConflicts(activeApp: AppId) {
  const [conflicts, setConflicts] = useState<EnvConflict[]>([]);
  const [showBanner, setShowBanner] = useState(false);

  useEffect(() => {
    const checkEnvOnStartup = async () => {
      try {
        const allConflicts = await checkAllEnvConflicts();
        const flatConflicts = Object.values(allConflicts).flat();

        if (flatConflicts.length > 0) {
          setConflicts(flatConflicts);
          if (!isBannerDismissed()) setShowBanner(true);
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
            const existingKeys = new Set(prev.map(conflictKey));
            const newConflicts = appConflicts.filter(
              (c) => !existingKeys.has(conflictKey(c)),
            );
            return [...prev, ...newConflicts];
          });
          if (!isBannerDismissed()) setShowBanner(true);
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

  const dismiss = useCallback(() => {
    setShowBanner(false);
    sessionStorage.setItem(DISMISSED_KEY, "true");
  }, []);

  /** Re-checks all apps, e.g. after the user deleted conflicting variables. */
  const recheck = useCallback(async () => {
    try {
      const allConflicts = await checkAllEnvConflicts();
      const flatConflicts = Object.values(allConflicts).flat();
      setConflicts(flatConflicts);
      if (flatConflicts.length === 0) {
        setShowBanner(false);
      }
    } catch (error) {
      console.error(
        "[App] Failed to re-check conflicts after deletion:",
        error,
      );
    }
  }, []);

  return {
    conflicts,
    showBanner: showBanner && conflicts.length > 0,
    dismiss,
    recheck,
  };
}
