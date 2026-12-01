import { useQueryClient } from "@tanstack/react-query";
import { usageKeys } from "@/lib/query/usage";
import { useTauriEvent } from "@/hooks/useTauriEvent";

/**
 * 监听后端 `usage-log-recorded` 事件，收到后立刻 invalidate 所有
 * UsageDashboard 相关查询，让用户无需等待 30s 轮询周期。
 *
 * 后端在 `proxy_request_logs` 写入新行时会 emit 该事件（200ms 防抖合并），
 * 来源覆盖代理日志、Claude/Codex/Gemini 会话同步、启动归档。
 *
 * 该 hook 只挂在 UsageDashboard 上，避免在主界面其他位置无意义触发。
 * A failed subscription is logged, never left unhandled (CCS-1030).
 */
export function useUsageEventBridge() {
  const queryClient = useQueryClient();

  useTauriEvent("usage-log-recorded", () => {
    // The whole usage namespace: summary, trends, provider and model
    // stats and logs all refetch.
    void queryClient.invalidateQueries({ queryKey: usageKeys.all });
  });
}
