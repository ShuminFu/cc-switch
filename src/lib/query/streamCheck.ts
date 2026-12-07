import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import {
  getLatestStreamChecks,
  streamCheckAllProviders,
  type StreamCheckLogEntry,
  type StreamCheckResult,
} from "@/lib/api/connectivity-check";
import type { AppId } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";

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

/** 按状态统计批量检查结果 */
export function summarizeStreamChecks(
  results: Array<[string, StreamCheckResult]>,
): { ok: number; slow: number; failed: number } {
  const summary = { ok: 0, slow: 0, failed: 0 };
  for (const [, result] of results) {
    if (result.status === "operational") summary.ok += 1;
    else if (result.status === "degraded") summary.slow += 1;
    else summary.failed += 1;
  }
  return summary;
}

/**
 * "全部检查"：一次调用批量命令（后端最多 4 个并发探测），只弹一个汇总 toast，
 * 并刷新卡片状态点。与单个检查一样，不触碰熔断器 / 故障转移队列。
 */
export function useCheckAllProviders(appId: AppId) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => streamCheckAllProviders(appId, false),
    onSuccess: (results) => {
      const summary = summarizeStreamChecks(results);
      const message = t("streamCheck.allSummary", {
        ...summary,
        defaultValue: "{{ok}} reachable, {{slow}} slow, {{failed}} unreachable",
      });
      if (summary.failed > 0 || summary.slow > 0) {
        toast.warning(message, { closeButton: true });
      } else {
        toast.success(message, { closeButton: true });
      }
    },
    onError: (error) => {
      toast.error(
        t("streamCheck.checkAllFailed", {
          error: extractErrorMessage(error) || String(error),
          defaultValue: "Check all failed: {{error}}",
        }),
      );
    },
    onSettled: () => {
      void queryClient.invalidateQueries({
        queryKey: streamCheckKeys.latest(appId),
      });
    },
  });
}
