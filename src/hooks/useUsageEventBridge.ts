import { useEffect, useRef } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { invalidateUsageDashboard } from "@/lib/query/usage";
import { useTauriEvent } from "./useTauriEvent";

/** 同一窗口内的多次事件只触发一次刷新 */
const USAGE_EVENT_THROTTLE_MS = 1000;

/**
 * 监听后端 `usage-log-recorded` 事件，刷新 UsageDashboard 相关查询，
 * 让用户无需等待 30s 轮询周期。
 *
 * 后端在 `proxy_request_logs` 写入新行时会 emit 该事件（仅 200ms 防抖合并），
 * 来源覆盖代理日志、Claude/Codex/Gemini 会话同步、启动归档。持续有代理流量时
 * 事件很密集，因此这里再做一次窗口节流：窗口内首个事件起算 1s 后刷新一次，
 * 期间的后续事件合并进同一次刷新。
 *
 * 该 hook 只挂在 UsageDashboard 上，避免在主界面其他位置无意义触发。
 */
export function useUsageEventBridge() {
  const queryClient = useQueryClient();
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(
    () => () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    },
    [],
  );

  useTauriEvent("usage-log-recorded", () => {
    if (timerRef.current !== null) return;
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      void invalidateUsageDashboard(queryClient);
    }, USAGE_EVENT_THROTTLE_MS);
  });
}
