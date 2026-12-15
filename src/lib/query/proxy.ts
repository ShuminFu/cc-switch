import { useSyncExternalStore } from "react";
import {
  useQuery,
  useMutation,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { proxyApi } from "@/lib/api/proxy";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { useTauriEvent } from "@/lib/useTauriEvent";
import type {
  GlobalProxyConfig,
  AppProxyConfig,
  ProxyStatus,
  ProxyTakeoverStatus,
  RoutingConfig,
} from "@/types/proxy";
import { queryKeys } from "./keys";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Proxy query keys; the single source is the registry in `./keys` (FE-ARCH-04). */
export const proxyKeys = queryKeys.proxy;

// ========== 代理服务器状态 Hooks ==========
//
// The single proxy-status poller is `useProxyStatusQuery` below (key
// proxyKeys.status, polled only while the server runs), consumed through
// `@/hooks/useProxyStatus` and the proxy panel. The former duplicate
// 5 s `useProxyStatus` and the unused 2 s `useIsProxyRunning` /
// `useIsLiveTakeoverActive` pollers were removed (PERF-13).

type ProxyOverview = Awaited<ReturnType<typeof proxyApi.getProxyOverview>>;

const inflightOverview = new WeakMap<QueryClient, Promise<ProxyOverview>>();

/**
 * One `get_proxy_overview` round trip for both proxy caches: the status and
 * takeover queries share it, concurrent fetches reuse the call in flight, and
 * each result refreshes both keys so the two always describe the same moment.
 */
export function fetchProxyOverview(
  queryClient: QueryClient,
): Promise<ProxyOverview> {
  const pending = inflightOverview.get(queryClient);
  if (pending) return pending;
  const request = proxyApi
    .getProxyOverview()
    .then((overview) => {
      queryClient.setQueryData(queryKeys.proxy.status, overview.status);
      queryClient.setQueryData(
        queryKeys.proxy.takeoverStatus,
        overview.takeover,
      );
      return overview;
    })
    .finally(() => inflightOverview.delete(queryClient));
  inflightOverview.set(queryClient, request);
  return request;
}

/** Fallback refresh for takeover state changed outside this window. */
const TAKEOVER_FALLBACK_REFETCH_MS = 30_000;

/**
 * Whether the cached ["proxyStatus"] says the proxy server is running.
 *
 * Reads the cache only (never fetches), so components can gate their own
 * polling on proxy state without adding another `get_proxy_status` poller.
 */
export function useCachedProxyRunning(): boolean {
  const queryClient = useQueryClient();
  const queryCache = queryClient.getQueryCache();
  return useSyncExternalStore(
    (onChange) => queryCache.subscribe(onChange),
    () =>
      queryClient.getQueryData<ProxyStatus>(proxyKeys.status)?.running === true,
  );
}

/**
 * 获取代理服务器状态（唯一的 get_proxy_status 轮询者）
 */
export function useProxyStatusQuery() {
  const queryClient = useQueryClient();
  return useQuery({
    queryKey: proxyKeys.status,
    queryFn: async () => (await fetchProxyOverview(queryClient)).status,
    // 仅在服务运行时轮询，窗口隐藏时暂停
    refetchInterval: (query) => (query.state.data?.running ? 2000 : false),
    refetchIntervalInBackground: false,
    // 保持之前的数据，避免闪烁
    placeholderData: (previousData) => previousData,
  });
}

/**
 * 获取各应用接管状态
 *
 * Takeover changes made from this window go through mutations that invalidate
 * this key; changes made from the tray emit `proxy-flags-changed`. A slow
 * fallback poll covers anything else, and pauses while the window is hidden.
 */
export function useProxyTakeoverStatus(poll = true) {
  const queryClient = useQueryClient();

  useTauriEvent("proxy-flags-changed", () => {
    void queryClient.invalidateQueries({ queryKey: proxyKeys.takeoverStatus });
  });

  return useQuery({
    queryKey: proxyKeys.takeoverStatus,
    queryFn: async () => (await fetchProxyOverview(queryClient)).takeover,
    refetchInterval: poll ? TAKEOVER_FALLBACK_REFETCH_MS : false,
    refetchIntervalInBackground: false,
    ...(poll
      ? {}
      : {
          placeholderData: (previousData: ProxyTakeoverStatus | undefined) =>
            previousData,
        }),
  });
}

// ========== 代理服务器控制 Hooks ==========

/**
 * 设置应用接管状态
 */
export function useSetProxyTakeoverForApp() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ appType, enabled }: { appType: string; enabled: boolean }) =>
      proxyApi.setProxyTakeoverForApp(appType, enabled),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: proxyKeys.takeoverStatus });
    },
  });
}

// ========== v3+ 全局/应用级配置 Hooks ==========

/**
 * 获取全局代理配置
 */
export function useGlobalProxyConfig() {
  return useQuery({
    queryKey: proxyKeys.globalConfig,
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
    mutationFn: (config: GlobalProxyConfig) =>
      proxyApi.updateGlobalProxyConfig(config),
    onSuccess: () => {
      toast.success(t("proxy.settings.toast.saved"), { closeButton: true });
      queryClient.invalidateQueries({ queryKey: proxyKeys.globalConfig });
      queryClient.invalidateQueries({ queryKey: proxyKeys.status });
    },
    onError: (error: unknown) => {
      toast.error(
        t("proxy.settings.toast.saveFailed", {
          error: extractErrorMessage(error),
        }),
      );
    },
  });
}

/** Regenerate the proxy access token (P2-03 / CCS-048). */
export function useRegenerateProxyAccessToken() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    mutationFn: () => proxyApi.regenerateProxyAccessToken(),
    onSuccess: () => {
      toast.success(t("proxy.settings.access.regenerated"), {
        closeButton: true,
      });
      queryClient.invalidateQueries({ queryKey: proxyKeys.globalConfig });
    },
    onError: (error: unknown) => {
      toast.error(
        t("proxy.settings.toast.saveFailed", {
          error: extractErrorMessage(error),
        }),
      );
    },
  });
}

/** Turn proxy strict mode on or off (CCS-048). */
export function useSetProxyRequireLocalToken() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    mutationFn: (enabled: boolean) =>
      proxyApi.setProxyRequireLocalToken(enabled),
    onSuccess: () => {
      toast.success(t("proxy.settings.toast.saved"), { closeButton: true });
      queryClient.invalidateQueries({ queryKey: proxyKeys.globalConfig });
    },
    onError: (error: unknown) => {
      toast.error(
        t("proxy.settings.toast.saveFailed", {
          error: extractErrorMessage(error),
        }),
      );
    },
  });
}

/**
 * 获取指定应用的代理配置
 */
export function useAppProxyConfig(appType: string) {
  return useQuery({
    queryKey: proxyKeys.appConfig(appType),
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
    mutationFn: (config: AppProxyConfig) =>
      proxyApi.updateProxyConfigForApp(config),
    onSuccess: (_, variables) => {
      toast.success(t("proxy.settings.toast.saved"), { closeButton: true });
      queryClient.invalidateQueries({
        queryKey: proxyKeys.appConfig(variables.appType),
      });
      queryClient.invalidateQueries({
        queryKey: ["autoFailoverEnabled", variables.appType],
      });
      queryClient.invalidateQueries({ queryKey: ["circuitBreakerConfig"] });
      queryClient.invalidateQueries({ queryKey: proxyKeys.status });
    },
    onError: (error: unknown) => {
      toast.error(
        t("proxy.settings.toast.saveFailed", {
          error: extractErrorMessage(error),
        }),
      );
    },
  });
}

// ========== Routing (PROXY-19) and flight recorder (PROXY-21) ==========

/** One app's routing settings (strategy, sticky sessions, concurrency). */
export function useRoutingConfig(appType: string) {
  return useQuery({
    queryKey: queryKeys.proxy.routing(appType),
    queryFn: () => proxyApi.getRoutingConfig(appType),
    enabled: !!appType,
  });
}

export function useSetRoutingConfig(appType: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (config: RoutingConfig) =>
      proxyApi.setRoutingConfig(appType, config),
    onSuccess: (_, config) => {
      queryClient.setQueryData(queryKeys.proxy.routing(appType), config);
    },
  });
}

/** Refresh cadence of the flight recorder while the proxy runs. */
const FLIGHT_RECORDER_REFETCH_MS = 5000;

/** The proxy's last requests with every provider attempt (in memory). */
export function useRecentProxyRequests(running: boolean, enabled = true) {
  return useQuery({
    queryKey: queryKeys.proxy.flightRecorder,
    queryFn: () => proxyApi.listRecentRequests(),
    enabled,
    staleTime: 0,
    refetchInterval: running ? FLIGHT_RECORDER_REFETCH_MS : false,
    refetchIntervalInBackground: false,
  });
}
