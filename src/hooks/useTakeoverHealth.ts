/**
 * 接管漂移检测 Hook
 */

import { useQuery } from "@tanstack/react-query";
import { proxyApi } from "@/lib/api/proxy";

/**
 * 各应用接管健康状况：检测已接管应用的 Live 配置是否被外部改写而不再走本地路由。
 *
 * 仅在代理运行时查询（停止时不存在漂移），每 30 秒轮询一次，窗口重新聚焦时立即刷新。
 * 接管开关变化后由对应 mutation 及托盘 `proxy-flags-changed` 桥接失效 `["proxyTakeoverHealth"]`。
 */
export function useTakeoverHealth(isRunning: boolean) {
  return useQuery({
    queryKey: ["proxyTakeoverHealth"] as const,
    queryFn: () => proxyApi.getTakeoverHealth(),
    enabled: isRunning,
    refetchInterval: 30_000,
    refetchOnWindowFocus: true,
  });
}
