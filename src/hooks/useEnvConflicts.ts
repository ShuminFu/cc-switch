import { useCallback, useEffect, useState } from "react";
import { checkAllEnvConflicts, checkEnvConflicts } from "@/lib/api/env";
import type { EnvConflict } from "@/types/env";

const DISMISSED_KEY = "env_banner_dismissed";

const conflictKey = (c: EnvConflict) => `${c.varName}:${c.sourcePath}`;

const isDismissed = () => {
  try {
    return Boolean(sessionStorage.getItem(DISMISSED_KEY));
  } catch {
    return false;
  }
};

/**
 * 环境变量冲突检测：启动时检查所有应用，切换应用时补充该应用的冲突；
 * 用户关闭横幅后本次会话内不再弹出。自 App.tsx 拆出（REF-20）。
 */
export function useEnvConflicts(activeApp: string) {
  const [envConflicts, setEnvConflicts] = useState<EnvConflict[]>([]);
  const [showEnvBanner, setShowEnvBanner] = useState(false);

  useEffect(() => {
    void (async () => {
      try {
        const flat = Object.values(await checkAllEnvConflicts()).flat();
        if (flat.length > 0) {
          setEnvConflicts(flat);
          if (!isDismissed()) setShowEnvBanner(true);
        }
      } catch (error) {
        console.error(
          "[App] Failed to check environment conflicts on startup:",
          error,
        );
      }
    })();
  }, []);

  useEffect(() => {
    void (async () => {
      try {
        const conflicts = await checkEnvConflicts(activeApp);
        if (conflicts.length > 0) {
          setEnvConflicts((prev) => {
            const existing = new Set(prev.map(conflictKey));
            return [
              ...prev,
              ...conflicts.filter((c) => !existing.has(conflictKey(c))),
            ];
          });
          if (!isDismissed()) setShowEnvBanner(true);
        }
      } catch (error) {
        console.error(
          "[App] Failed to check environment conflicts on app switch:",
          error,
        );
      }
    })();
  }, [activeApp]);

  const dismissEnvBanner = useCallback(() => {
    setShowEnvBanner(false);
    try {
      sessionStorage.setItem(DISMISSED_KEY, "true");
    } catch {
      // 存储不可用时只在本次渲染周期内隐藏
    }
  }, []);

  const recheckEnvConflicts = useCallback(async () => {
    try {
      const flat = Object.values(await checkAllEnvConflicts()).flat();
      setEnvConflicts(flat);
      if (flat.length === 0) setShowEnvBanner(false);
    } catch (error) {
      console.error(
        "[App] Failed to re-check conflicts after deletion:",
        error,
      );
    }
  }, []);

  return { envConflicts, showEnvBanner, dismissEnvBanner, recheckEnvConflicts };
}
