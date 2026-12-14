import { useEffect } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useQueryClient, type Query } from "@tanstack/react-query";
import { usageKeys } from "@/lib/query/keys";

/**
 * Usage query segments (second key element) that a new request log can
 * change. Pricing, limits and usage scripts are deliberately excluded so a
 * stream of logs does not refetch them too.
 */
export const USAGE_DASHBOARD_SEGMENTS: ReadonlySet<string> = new Set([
  "summary",
  "summary-by-app",
  "trends",
  "provider-stats",
  "model-stats",
  "logs",
]);

export function isUsageDashboardQuery(query: Pick<Query, "queryKey">) {
  const [root, segment] = query.queryKey;
  return (
    root === usageKeys.all[0] &&
    typeof segment === "string" &&
    USAGE_DASHBOARD_SEGMENTS.has(segment)
  );
}

/**
 * 监听后端 `usage-log-recorded` 事件，收到后 invalidate UsageDashboard
 * 的统计与日志查询，让用户无需等待 30s 轮询周期。
 *
 * 后端在 `proxy_request_logs` 写入新行时会 emit 该事件（至少 1s 的节流窗口），
 * 来源覆盖代理日志、Claude/Codex/Gemini 会话同步、启动归档。
 *
 * 该 hook 只挂在 UsageDashboard 上，避免在主界面其他位置无意义触发。
 */
export function useUsageEventBridge() {
  const queryClient = useQueryClient();

  useEffect(() => {
    let unlisten: UnlistenFn | undefined;
    let disposed = false;

    (async () => {
      const off = await listen("usage-log-recorded", () => {
        queryClient.invalidateQueries({ predicate: isUsageDashboardQuery });
      });

      if (disposed) {
        off();
      } else {
        unlisten = off;
      }
    })();

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [queryClient]);
}
