import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { failoverApi } from "@/lib/api/failover";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";
import type { ProviderHealth } from "@/types/proxy";

// ========== 熔断器 Hooks ==========

/**
 * 获取供应商健康状态
 */
export function useProviderHealth(providerId: string, appType: string) {
  return useQuery({
    queryKey: queryKeys.failover.providerHealth(providerId, appType),
    queryFn: () => failoverApi.getProviderHealth(providerId, appType),
    enabled: !!providerId && !!appType,
    refetchInterval: 5000, // 每 5 秒刷新一次
    retry: false,
  });
}

/**
 * PERF-11: breaker health of every provider of an app, as one query polled
 * every 5 s — only while `enabled` (proxy running and the app taken over);
 * otherwise no health IPC at all. Returns health by provider id; providers
 * without a record are healthy. Structural sharing keeps unchanged entries
 * referentially stable, so memoized cards skip re-rendering on each poll.
 */
export function useAppProvidersHealth(appType: string, enabled: boolean) {
  return useQuery({
    queryKey: queryKeys.failover.appHealth(appType),
    queryFn: () => failoverApi.getProvidersHealth(appType),
    enabled: enabled && !!appType,
    refetchInterval: enabled ? 5000 : false,
    retry: false,
    meta: { silentBackgroundError: true },
    select: (rows: ProviderHealth[]) =>
      Object.fromEntries(rows.map((row) => [row.provider_id, row])) as Record<
        string,
        ProviderHealth
      >,
  });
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
      appType: string;
    }) => failoverApi.resetCircuitBreaker(providerId, appType),
    onSuccess: (_, variables) => {
      // 刷新健康状态
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.providerHealth(
          variables.providerId,
          variables.appType,
        ),
      });
      // 刷新供应商列表（因为可能发生了自动恢复切换）
      void queryClient.invalidateQueries({
        queryKey: queryKeys.providers.byApp(variables.appType),
      });
      // 刷新代理状态（更新 active_targets）
      void queryClient.invalidateQueries({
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
    queryKey: queryKeys.proxy.circuitBreakerConfig,
    queryFn: () => failoverApi.getCircuitBreakerConfig(),
  });
}

/**
 * 更新熔断器配置
 */
export function useUpdateCircuitBreakerConfig() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: failoverApi.updateCircuitBreakerConfig,
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.circuitBreakerConfig,
      });
    },
  });
}

/**
 * 获取熔断器统计信息
 */
export function useCircuitBreakerStats(providerId: string, appType: string) {
  return useQuery({
    queryKey: queryKeys.failover.circuitBreakerStats(providerId, appType),
    queryFn: () => failoverApi.getCircuitBreakerStats(providerId, appType),
    enabled: !!providerId && !!appType,
    refetchInterval: 5000, // 每 5 秒刷新一次
  });
}

// ========== 故障转移队列 Hooks（新） ==========

/**
 * 获取故障转移队列
 */
export function useFailoverQueue(appType: string) {
  return useQuery({
    queryKey: queryKeys.failover.queue(appType),
    queryFn: () => failoverApi.getFailoverQueue(appType),
    enabled: !!appType,
  });
}

/**
 * 获取可添加到队列的供应商
 */
export function useAvailableProvidersForFailover(appType: string) {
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
    mutationFn: ({
      appType,
      providerId,
    }: {
      appType: string;
      providerId: string;
    }) => failoverApi.addToFailoverQueue(appType, providerId),
    onSuccess: (_, variables) => {
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.queue(variables.appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.availableProviders(variables.appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.providers.byApp(variables.appType),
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
    mutationFn: ({
      appType,
      providerId,
    }: {
      appType: string;
      providerId: string;
    }) => failoverApi.removeFromFailoverQueue(appType, providerId),
    onSuccess: (_, variables) => {
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.queue(variables.appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.availableProviders(variables.appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.providers.byApp(variables.appType),
      });
      // 清除该供应商的健康状态缓存（退出队列后不再需要健康监控）
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.providerHealth(
          variables.providerId,
          variables.appType,
        ),
      });
      // 清除该供应商的熔断器统计缓存
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.circuitBreakerStats(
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
export function useAutoFailoverEnabled(appType: string) {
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
    mutationFn: ({ appType, enabled }: { appType: string; enabled: boolean }) =>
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
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.autoEnabled(variables.appType),
      });
      // 启用/关闭故障转移可能触发：
      // - 立即切到队列 P1（当前供应商变化）
      // - 队列为空时自动把当前供应商加入队列（队列内容变化）
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.queue(variables.appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.availableProviders(variables.appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.providers.byApp(variables.appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.status,
      });
    },
  });
}
