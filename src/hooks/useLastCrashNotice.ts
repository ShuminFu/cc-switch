import { useCallback, useEffect, useState } from "react";
import { settingsApi } from "@/lib/api";

/**
 * 上次运行崩溃时返回崩溃摘要（已脱敏），由 App 渲染崩溃恢复对话框
 * （PLAT-07 / PLAT-F4）。标记文件由后端读取后即删除，每次崩溃只提示一次。
 * 自 App.tsx 拆出（REF-20）。
 */
export function useLastCrashNotice() {
  const [summary, setSummary] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    settingsApi
      .takeLastCrash()
      .then((value) => {
        if (!cancelled && value) setSummary(value);
      })
      .catch(() => {
        // 非 Tauri 环境或命令不可用：忽略
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const dismiss = useCallback(() => setSummary(null), []);
  return { crashSummary: summary, dismissCrash: dismiss };
}
