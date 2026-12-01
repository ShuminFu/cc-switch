/**
 * 代理服务状态管理 Hook
 */

import type { AppId } from "@/lib/api/types";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { proxyApi } from "@/lib/api/proxy";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";
import { SILENT_MUTATION } from "@/lib/query/mutationErrors";

/**
 * 代理服务状态管理
 */
export function useProxyStatus() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  // 查询状态（自动轮询）
  const { data: status, isLoading } = useQuery({
    queryKey: queryKeys.proxy.status,
    queryFn: () => proxyApi.getProxyStatus(),
    // 仅在服务运行时轮询
    refetchInterval: (query) => (query.state.data?.running ? 2000 : false),
    // 保持之前的数据，避免闪烁
    placeholderData: (previousData) => previousData,
  });

  // 查询各应用接管状态
  const { data: takeoverStatus } = useQuery({
    queryKey: queryKeys.proxy.takeoverStatus,
    queryFn: () => proxyApi.getProxyTakeoverStatus(),
    placeholderData: (previousData) => previousData,
  });

  // 启动服务器（总开关：仅启动服务，不接管）
  const startProxyServerMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: () => proxyApi.startProxyServer(),
    onSuccess: (info) => {
      toast.success(
        t("proxy.server.started", {
          address: info.address,
          port: info.port,
        }),
        { closeButton: true },
      );
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("proxy.server.startFailed", {
          detail,
        }),
      );
    },
  });

  // 停止服务器（仅停止服务，不改写/恢复其它应用接管状态）
  const stopProxyServerMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: () => proxyApi.stopProxyServer(),
    onSuccess: () => {
      toast.success(t("proxy.server.stopped"), { closeButton: true });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("proxy.server.stopFailed", {
          detail,
        }),
      );
    },
  });

  // 停止服务器（总开关关闭：强制恢复所有已接管的 Live 配置）
  const stopWithRestoreMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: () => proxyApi.stopProxyWithRestore(),
    onSuccess: () => {
      toast.success(t("proxy.stoppedWithRestore"), { closeButton: true });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.takeoverStatus,
      });
      // 彻底删除所有供应商健康状态缓存（后端已清空数据库记录）
      queryClient.removeQueries({ queryKey: queryKeys.providerHealth.all });
      // 彻底删除所有熔断器统计缓存（代理停止后熔断器状态已重置）
      queryClient.removeQueries({
        queryKey: queryKeys.circuitBreaker.statsAll,
      });
      // 注意：故障转移队列和开关状态会保留，不需要刷新
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("proxy.stopWithRestoreFailed", {
          detail,
        }),
      );
    },
  });

  // 按应用开启/关闭接管
  const setTakeoverForAppMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: ({ appType, enabled }: { appType: AppId; enabled: boolean }) =>
      proxyApi.setProxyTakeoverForApp(appType, enabled),
    onSuccess: (_data, variables) => {
      const appLabel =
        variables.appType === "claude"
          ? "Claude"
          : variables.appType === "codex"
            ? "Codex"
            : variables.appType === "gemini"
              ? "Gemini"
              : variables.appType === "grokbuild"
                ? "Grok Build"
                : "OpenCode";

      toast.success(
        variables.enabled
          ? t("proxy.takeover.enabled", {
              app: appLabel,
            })
          : t("proxy.takeover.disabled", {
              app: appLabel,
            }),
        { closeButton: true },
      );

      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.takeoverStatus,
      });
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("proxy.takeover.failed", {
          detail,
        }),
      );
    },
  });

  // 代理模式切换供应商（热切换）
  const switchProxyProviderMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: ({
      appType,
      providerId,
    }: {
      appType: AppId;
      providerId: string;
    }) => proxyApi.switchProxyProvider(appType, providerId),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("proxy.switchFailed", {
          error: detail,
        }),
      );
    },
  });

  // 检查是否运行中
  const checkRunning = async () => {
    try {
      return await proxyApi.isProxyRunning();
    } catch {
      return false;
    }
  };

  // 检查接管状态
  const checkTakeoverActive = async () => {
    try {
      return await proxyApi.isLiveTakeoverActive();
    } catch {
      return false;
    }
  };

  return {
    status,
    isLoading,
    isRunning: status?.running || false,
    takeoverStatus,
    isTakeoverActive:
      takeoverStatus?.claude ||
      takeoverStatus?.codex ||
      takeoverStatus?.gemini ||
      takeoverStatus?.grokbuild ||
      false,

    // 启动/停止（总开关）
    startProxyServer: startProxyServerMutation.mutateAsync,
    stopProxyServer: stopProxyServerMutation.mutateAsync,
    stopWithRestore: stopWithRestoreMutation.mutateAsync,

    // 按应用接管开关
    setTakeoverForApp: setTakeoverForAppMutation.mutateAsync,

    // 代理模式下切换供应商
    switchProxyProvider: switchProxyProviderMutation.mutateAsync,

    // 状态检查
    checkRunning,
    checkTakeoverActive,

    // 加载状态
    isStarting: startProxyServerMutation.isPending,
    isStoppingServer: stopProxyServerMutation.isPending,
    isStopping: stopWithRestoreMutation.isPending,
    isPending:
      startProxyServerMutation.isPending ||
      stopProxyServerMutation.isPending ||
      stopWithRestoreMutation.isPending ||
      setTakeoverForAppMutation.isPending,
  };
}
