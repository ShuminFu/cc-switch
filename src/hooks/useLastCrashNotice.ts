import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { settingsApi } from "@/lib/api";

/**
 * 上次运行崩溃时提示一次，并提供打开日志目录的入口（PLAT-07 / PLAT-F4）。
 * 自 App.tsx 拆出（REF-20）。
 */
export function useLastCrashNotice() {
  const { t } = useTranslation();
  useEffect(() => {
    let cancelled = false;
    settingsApi
      .takeLastCrash()
      .then((summary) => {
        if (cancelled || !summary) return;
        toast.warning(t("crash.lastRunTitle"), {
          description: summary.split("\n")[0],
          duration: 20000,
          closeButton: true,
          action: {
            label: t("crash.openLogFolder"),
            onClick: () => void settingsApi.openAppConfigFolder(),
          },
        });
      })
      .catch(() => {
        // 非 Tauri 环境或命令不可用：忽略
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- 启动时只检查一次
  }, []);
}
