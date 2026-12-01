import type { AppId } from "@/lib/api/types";
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { failoverApi } from "@/lib/api/failover";
import { proxyApi } from "@/lib/api/proxy";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";
import { SILENT_MUTATION } from "./mutationErrors";

// ========== 熔断器 Hooks ==========

/** Fallback poll while the window is visible; events drive normal updates (CCS-527). */
export const HEALTH_FALLBACK_POLL_MS = 30_000;

/**
 * Whether the proxy is running, read from the shared proxy-status cache entry
 * (fetched by `useProxyStatus` in App). This observer never fetches itself.
 */
export function useProxyRunningFromCache(): boolean {
  const { data } = useQuery({
    queryKey: queryKeys.proxy.status,
    queryFn: () => proxyApi.getProxyStatus(),
    enabled: false,
  });
  return data?.running === true;
}

/**
 * Health of every provider of one app in a single IPC call (CCS-527).
 * Disabled while the proxy is off; refreshed by `provider-health-changed`
 * events, with a 30 s fallback poll only while the window is visible.
 */
export function useAllProviderHealth(appType: AppId, enabled = true) {
  return useQuery({
    queryKey: queryKeys.providerHealth.list(appType),
    queryFn: () => failoverApi.getAllProviderHealth(appType),
    enabled: enabled && !!appType,
    refetchInterval: HEALTH_FALLBACK_POLL_MS,
    refetchIntervalInBackground: false,
    retry: false,
  });
}

/**
 * 获取供应商健康状态（从批量查询中选取；代理未运行时不发起任何请求）
 */
export function useProviderHealth(providerId: string, appType: AppId) {
  const isProxyRunning = useProxyRunningFromCache();
  const query = useAllProviderHealth(appType, isProxyRunning && !!providerId);
  return {
    ...query,
    data: query.data?.find((h) => h.provider_id === providerId),
  };
}

/**
 * 重置熔断器
 *
 * 重置后后端会检查是否应该切回优先级更高的供应商，
 * 因此需要同时刷新供应商列表和代理状态。
 */
export function useResetCircuitBreaker() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({
      providerId,
      appType,
    }: {
      providerId: string;
      appType: AppId;
    }) => failoverApi.resetCircuitBreaker(providerId, appType),
    onSuccess: (_, variables) => {
      // 刷新健康状态
      queryClient.invalidateQueries({
        queryKey: queryKeys.providerHealth.list(variables.appType),
      });
      // 刷新供应商列表（因为可能发生了自动恢复切换）
      queryClient.invalidateQueries({
        queryKey: queryKeys.providers.list(variables.appType),
      });
      // 刷新代理状态（更新 active_targets）
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.status,
      });
    },
  });
}

/**
 * 获取熔断器配置
 */
export function useCircuitBreakerConfig() {
  return useQuery({
    queryKey: queryKeys.circuitBreaker.config,
    queryFn: () => failoverApi.getCircuitBreakerConfig(),
  });
}

/**
 * 更新熔断器配置
 */
export function useUpdateCircuitBreakerConfig() {
  const queryClient = useQueryClient();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: failoverApi.updateCircuitBreakerConfig,
    onSuccess: () => {
      queryClient.invalidateQueries({
        queryKey: queryKeys.circuitBreaker.config,
      });
    },
  });
}

/**
 * 获取熔断器统计信息
 */
export function useCircuitBreakerStats(
  providerId: string,
  appType: AppId,
  { enabled = true }: { enabled?: boolean } = {},
) {
  return useQuery({
    queryKey: queryKeys.circuitBreaker.stats(providerId, appType),
    queryFn: () => failoverApi.getCircuitBreakerStats(providerId, appType),
    enabled: enabled && !!providerId && !!appType,
    // 仅在启用（代理运行中）时轮询；关闭时 enabled=false 也会停止轮询
    refetchInterval: enabled ? 3000 : false,
  });
}

// ========== 故障转移队列 Hooks（新） ==========

/**
 * 获取故障转移队列
 */
export function useFailoverQueue(appType: AppId) {
  return useQuery({
    queryKey: queryKeys.failover.queue(appType),
    queryFn: () => failoverApi.getFailoverQueue(appType),
    enabled: !!appType,
  });
}

/**
 * 获取可添加到队列的供应商
 */
export function useAvailableProvidersForFailover(appType: AppId) {
  return useQuery({
    queryKey: queryKeys.failover.availableProviders(appType),
    queryFn: () => failoverApi.getAvailableProvidersForFailover(appType),
    enabled: !!appType,
  });
}

/**
 * 添加供应商到故障转移队列
 */
export function useAddToFailoverQueue() {
  const queryClient = useQueryClient();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: ({
      appType,
      providerId,
    }: {
      appType: AppId;
      providerId: string;
    }) => failoverApi.addToFailoverQueue(appType, providerId),
    onSuccess: (_, variables) => {
      queryClient.invalidateQueries({
        queryKey: queryKeys.failover.queue(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.failover.availableProviders(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.providers.list(variables.appType),
      });
    },
  });
}

/**
 * 从故障转移队列移除供应商
 */
export function useRemoveFromFailoverQueue() {
  const queryClient = useQueryClient();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: ({
      appType,
      providerId,
    }: {
      appType: AppId;
      providerId: string;
    }) => failoverApi.removeFromFailoverQueue(appType, providerId),
    onSuccess: (_, variables) => {
      queryClient.invalidateQueries({
        queryKey: queryKeys.failover.queue(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.failover.availableProviders(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.providers.list(variables.appType),
      });
      // 清除该供应商的健康状态缓存（退出队列后不再需要健康监控）
      queryClient.invalidateQueries({
        queryKey: queryKeys.providerHealth.list(variables.appType),
      });
      // 清除该供应商的熔断器统计缓存
      queryClient.invalidateQueries({
        queryKey: queryKeys.circuitBreaker.stats(
          variables.providerId,
          variables.appType,
        ),
      });
    },
  });
}

// ========== 自动故障转移开关 Hooks ==========

/**
 * 获取指定应用的自动故障转移开关状态
 */
export function useAutoFailoverEnabled(appType: AppId) {
  return useQuery({
    queryKey: queryKeys.failover.autoEnabled(appType),
    queryFn: () => failoverApi.getAutoFailoverEnabled(appType),
    // 默认值为 false（与后端保持一致）
    placeholderData: false,
  });
}

/**
 * 设置指定应用的自动故障转移开关状态
 */
export function useSetAutoFailoverEnabled() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: ({ appType, enabled }: { appType: AppId; enabled: boolean }) =>
      failoverApi.setAutoFailoverEnabled(appType, enabled),

    // 乐观更新
    onMutate: async ({ appType, enabled }) => {
      await queryClient.cancelQueries({
        queryKey: queryKeys.failover.autoEnabled(appType),
      });
      const previousValue = queryClient.getQueryData<boolean>(
        queryKeys.failover.autoEnabled(appType),
      );

      queryClient.setQueryData(
        queryKeys.failover.autoEnabled(appType),
        enabled,
      );

      return { previousValue, appType };
    },

    onSuccess: (_data, variables) => {
      const appLabel =
        variables.appType === "claude"
          ? "Claude"
          : variables.appType === "codex"
            ? "Codex"
            : variables.appType === "grokbuild"
              ? "Grok Build"
              : "Gemini";

      toast.success(
        variables.enabled
          ? t("failover.enabled", {
              app: appLabel,
            })
          : t("failover.disabled", {
              app: appLabel,
            }),
        { closeButton: true },
      );
    },

    // 错误时回滚
    onError: (error: Error, _variables, context) => {
      if (context?.previousValue !== undefined) {
        queryClient.setQueryData(
          queryKeys.failover.autoEnabled(context.appType),
          context.previousValue,
        );
      }

      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("failover.toggleFailed", {
          detail,
        }),
      );
    },

    // 无论成功失败，都重新获取
    onSettled: (_, __, variables) => {
      queryClient.invalidateQueries({
        queryKey: queryKeys.failover.autoEnabled(variables.appType),
      });
      // 启用/关闭故障转移可能触发：
      // - 立即切到队列 P1（当前供应商变化）
      // - 队列为空时自动把当前供应商加入队列（队列内容变化）
      queryClient.invalidateQueries({
        queryKey: queryKeys.failover.queue(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.failover.availableProviders(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.providers.list(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.status,
      });
    },
  });
}
