import type { AppId } from "@/lib/api/types";
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { proxyApi } from "@/lib/api/proxy";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import type { GlobalProxyConfig, AppProxyConfig } from "@/types/proxy";
import { queryKeys } from "@/lib/query/keys";
import { SILENT_MUTATION } from "./mutationErrors";

// ========== 代理服务器状态 Hooks ==========

// 代理服务器状态查询统一由 `@/hooks/useProxyStatus` 提供（CCS-121），
// 避免同一个 query key 注册两套不同的轮询策略。

/**
 * 检查代理服务器是否运行
 */
export function useIsProxyRunning() {
  return useQuery({
    queryKey: queryKeys.proxy.running,
    queryFn: () => proxyApi.isProxyRunning(),
    // Event-driven (proxy-state-changed, CCS-527); 30 s fallback while visible.
    refetchInterval: 30_000,
  });
}

/**
 * 检查是否处于接管模式
 */
export function useIsLiveTakeoverActive() {
  return useQuery({
    queryKey: queryKeys.proxy.liveTakeoverActive,
    queryFn: () => proxyApi.isLiveTakeoverActive(),
    // Event-driven (proxy-state-changed, CCS-527); 30 s fallback while visible.
    refetchInterval: 30_000,
  });
}

/**
 * 获取各应用接管状态
 */
export function useProxyTakeoverStatus() {
  return useQuery({
    queryKey: queryKeys.proxy.takeoverStatus,
    queryFn: () => proxyApi.getProxyTakeoverStatus(),
    // Event-driven (proxy-state-changed, CCS-527); 30 s fallback while visible.
    refetchInterval: 30_000,
  });
}

// ========== 代理服务器控制 Hooks ==========

/**
 * 启动代理服务器
 */
export function useStartProxyServer() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => proxyApi.startProxyServer(),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.running });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.liveTakeoverActive,
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.takeoverStatus,
      });
    },
  });
}

/**
 * 停止代理服务器
 */
export function useStopProxyServer() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => proxyApi.stopProxyWithRestore(),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.running });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.liveTakeoverActive,
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.takeoverStatus,
      });
    },
  });
}

/**
 * 设置应用接管状态
 */
export function useSetProxyTakeoverForApp() {
  const queryClient = useQueryClient();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: ({ appType, enabled }: { appType: AppId; enabled: boolean }) =>
      proxyApi.setProxyTakeoverForApp(appType, enabled),
    onSuccess: () => {
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.takeoverStatus,
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.liveTakeoverActive,
      });
    },
  });
}

/**
 * 代理模式下切换供应商
 */
export function useSwitchProxyProvider() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: ({
      appType,
      providerId,
    }: {
      appType: AppId;
      providerId: string;
    }) => proxyApi.switchProxyProvider(appType, providerId),
    onSuccess: (_, variables) => {
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
      queryClient.invalidateQueries({
        queryKey: queryKeys.providers.list(variables.appType),
      });
    },
    onError: (error: Error) => {
      toast.error(t("proxy.switchFailed", { error: error.message }));
    },
  });
}

// ========== Legacy 代理配置 Hooks (兼容) ==========

/**
 * 获取代理配置（旧版）
 */
export function useProxyConfig() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  const { data: config, isLoading } = useQuery({
    queryKey: queryKeys.proxy.config,
    queryFn: () => proxyApi.getProxyConfig(),
  });

  const updateMutation = useMutation({
    meta: SILENT_MUTATION,
    mutationFn: proxyApi.updateProxyConfig,
    onSuccess: () => {
      toast.success(t("proxy.settings.toast.saved"), { closeButton: true });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.config });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    },
    onError: (error: Error) => {
      toast.error(
        t("proxy.settings.toast.saveFailed", { error: error.message }),
      );
    },
  });

  return {
    config,
    isLoading,
    updateConfig: updateMutation.mutateAsync,
    isUpdating: updateMutation.isPending,
  };
}

// ========== v3+ 全局/应用级配置 Hooks ==========

/**
 * 获取全局代理配置
 */
export function useGlobalProxyConfig() {
  return useQuery({
    queryKey: queryKeys.proxy.globalConfig,
    queryFn: () => proxyApi.getGlobalProxyConfig(),
  });
}

/**
 * 更新全局代理配置
 */
export function useUpdateGlobalProxyConfig() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: (config: GlobalProxyConfig) =>
      proxyApi.updateGlobalProxyConfig(config),
    onSuccess: () => {
      toast.success(t("proxy.settings.toast.saved"), { closeButton: true });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.globalConfig });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.config });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    },
    onError: (error: Error) => {
      toast.error(
        t("proxy.settings.toast.saveFailed", { error: error.message }),
      );
    },
  });
}

/**
 * 获取指定应用的代理配置
 */
export function useAppProxyConfig(appType: AppId) {
  return useQuery({
    queryKey: queryKeys.proxy.appConfig(appType),
    queryFn: () => proxyApi.getProxyConfigForApp(appType),
    enabled: !!appType,
  });
}

/**
 * 更新指定应用的代理配置
 */
export function useUpdateAppProxyConfig() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: (config: AppProxyConfig) =>
      proxyApi.updateProxyConfigForApp(config),
    onSuccess: (_, variables) => {
      toast.success(t("proxy.settings.toast.saved"), { closeButton: true });
      queryClient.invalidateQueries({
        queryKey: queryKeys.proxy.appConfig(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: queryKeys.failover.autoEnabled(variables.appType),
      });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.config });
      queryClient.invalidateQueries({
        queryKey: queryKeys.circuitBreaker.config,
      });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    },
    onError: (error: Error) => {
      toast.error(
        t("proxy.settings.toast.saveFailed", { error: error.message }),
      );
    },
  });
}
