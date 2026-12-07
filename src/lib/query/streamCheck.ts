import { useQuery } from "@tanstack/react-query";
import {
  getLatestStreamChecks,
  type StreamCheckLogEntry,
} from "@/lib/api/connectivity-check";
import type { AppId } from "@/lib/api";

export const streamCheckKeys = {
  latest: (appId: AppId) => ["streamChecks", appId] as const,
};

/**
 * 每个供应商最近一次的连通性检查结果（卡片状态点）。
 *
 * 单个检查（useStreamCheck）与"全部检查"完成后会失效该 key，故无需轮询。
 */
export function useLatestStreamChecks(appId: AppId) {
  return useQuery<StreamCheckLogEntry[]>({
    queryKey: streamCheckKeys.latest(appId),
    queryFn: () => getLatestStreamChecks(appId),
    staleTime: Infinity,
    retry: false,
  });
}
