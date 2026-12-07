import { useEffect } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useQueryClient } from "@tanstack/react-query";
import { invalidateUsageStats } from "@/lib/query/usage";

/** 两轮统计刷新之间的最小间隔（leading + trailing 节流）。 */
export const USAGE_EVENT_THROTTLE_MS = 1000;

/**
 * 监听后端 `usage-log-recorded` 事件，收到后 invalidate UsageDashboard 的统计
 * 查询（summary / trends / provider-stats / model-stats / logs），让用户无需等待
 * 轮询周期。价格表、请求详情与供应商用量脚本不受影响（见 `invalidateUsageStats`）。
 *
 * 后端在 `proxy_request_logs` 写入新行时会 emit 该事件（200ms 防抖合并），
 * 来源覆盖代理日志、Claude/Codex/Gemini 会话同步、启动归档。会话导入等突发写入
 * 每秒可达约 5 个事件，而每轮 invalidate 会重拉全部活跃统计查询，所以这里按
 * `USAGE_EVENT_THROTTLE_MS` 做 leading + trailing 节流：首个事件立即刷新，窗口内
 * 的后续事件合并为窗口结束时的一轮刷新。
 *
 * 该 hook 只挂在 UsageDashboard 上，避免在主界面其他位置无意义触发。
 */
export function useUsageEventBridge() {
  const queryClient = useQueryClient();

  useEffect(() => {
    let unlisten: UnlistenFn | undefined;
    let disposed = false;
    let lastRunAt = Number.NEGATIVE_INFINITY;
    let trailingTimer: ReturnType<typeof setTimeout> | undefined;

    const runInvalidation = () => {
      lastRunAt = Date.now();
      void invalidateUsageStats(queryClient);
    };

    const handleEvent = () => {
      if (disposed || trailingTimer !== undefined) return;
      const elapsed = Date.now() - lastRunAt;
      // elapsed < 0：系统时钟被回拨。按窗口已过处理，否则尾随定时器会被推迟
      // 回拨的整段时长，期间的事件全部被吞掉，实时刷新停摆。
      if (elapsed >= USAGE_EVENT_THROTTLE_MS || elapsed < 0) {
        runInvalidation();
        return;
      }
      trailingTimer = setTimeout(() => {
        trailingTimer = undefined;
        if (!disposed) runInvalidation();
      }, USAGE_EVENT_THROTTLE_MS - elapsed);
    };

    (async () => {
      const off = await listen("usage-log-recorded", handleEvent);

      if (disposed) {
        off();
      } else {
        unlisten = off;
      }
    })();

    return () => {
      disposed = true;
      if (trailingTimer !== undefined) {
        clearTimeout(trailingTimer);
        trailingTimer = undefined;
      }
      unlisten?.();
    };
  }, [queryClient]);
}
