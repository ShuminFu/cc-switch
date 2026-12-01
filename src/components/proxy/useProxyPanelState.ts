import { useState, useEffect, useRef } from "react";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { toast } from "sonner";
import { failoverQueueQueryOptions } from "@/lib/query/failover";
import {
  useProxyTakeoverStatus,
  useSetProxyTakeoverForApp,
  useGlobalProxyConfig,
  useUpdateGlobalProxyConfig,
} from "@/lib/query/proxy";
import { useTranslation } from "react-i18next";
import { extractErrorMessage } from "@/utils/errorUtils";
import { useQueries } from "@tanstack/react-query";
import { PROXY_TAKEOVER_APP_IDS } from "@/config/appLabels";
import { SKIP_SAVE, useAutoSave } from "@/hooks/useAutoSave";

/** 判断监听地址是否只对本机开放 */
/** Apps the proxy can take over (REF-01/REF-27: from the app registry). */
export const TAKEOVER_APPS = PROXY_TAKEOVER_APP_IDS;

export function isLoopbackAddress(address: string): boolean {
  const a = address
    .trim()
    .replace(/^\[|\]$/g, "")
    .toLowerCase();
  if (a === "localhost" || a === "::1") return true;
  return /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(a);
}

const ipv4Regex = /^(\d{1,3}\.){3}\d{1,3}$/;
const isValidIpv4 = (addr: string): boolean =>
  ipv4Regex.test(addr) &&
  addr.split(".").every((n) => {
    const num = parseInt(n, 10);
    return num >= 0 && num <= 255;
  });
// IPv6 字面量校验：必须含 `:` 且能在 [..] 包装后被 URL 解析器接受。
// 后端 (services/proxy.rs) 会把 `::` 改写成 `::1`，所以这里也接受 `::`。
const isValidIpv6 = (addr: string): boolean => {
  if (!addr.includes(":")) return false;
  try {
    new URL(`http://[${addr}]/`);
    return true;
  } catch {
    return false;
  }
};

/**
 * Validates the listen address (IPv4 / IPv6 literal / localhost) and port
 * (digits only, 1024-65535). `address` is normalised (`localhost` →
 * 127.0.0.1); a null field is invalid.
 */
export function parseListenConfig(
  listenAddress: string,
  listenPort: string,
): { address: string | null; port: number | null } {
  const addressTrimmed = listenAddress.trim();
  const isValidAddress =
    addressTrimmed === "localhost" ||
    addressTrimmed === "0.0.0.0" ||
    isValidIpv4(addressTrimmed) ||
    isValidIpv6(addressTrimmed);
  const address = !isValidAddress
    ? null
    : addressTrimmed === "localhost"
      ? "127.0.0.1"
      : addressTrimmed;
  const portTrimmed = listenPort.trim();
  const portNum = /^\d+$/.test(portTrimmed) ? parseInt(portTrimmed, 10) : NaN;
  const port = portNum >= 1024 && portNum <= 65535 ? portNum : null;
  return { address, port };
}

/** REF-26: state and handlers of `ProxyPanel`. */
export function useProxyPanelState() {
  const { t } = useTranslation();
  const { status, isRunning } = useProxyStatus();

  // 获取应用接管状态
  const { data: takeoverStatus } = useProxyTakeoverStatus();
  const setTakeoverForApp = useSetProxyTakeoverForApp();

  // 获取全局代理配置
  const { data: globalConfig } = useGlobalProxyConfig();
  // Values last loaded from the backend: a refetch only overwrites fields
  // the user has not edited since.
  const syncedRef = useRef<{ address: string; port: string } | null>(null);
  const updateGlobalConfig = useUpdateGlobalProxyConfig();

  // 监听地址/端口的本地状态（端口用字符串以支持完全清空）
  const [listenAddress, setListenAddress] = useState("127.0.0.1");
  // SEC-03：保存非回环监听地址前需显式确认
  const [pendingExposedSave, setPendingExposedSave] = useState<{
    address: string;
    port: number;
  } | null>(null);
  const [listenPort, setListenPort] = useState("15721");

  // 同步全局配置到本地状态
  useEffect(() => {
    if (!globalConfig) return;
    const prev = syncedRef.current;
    const next = {
      address: globalConfig.listenAddress,
      port: String(globalConfig.listenPort),
    };
    syncedRef.current = next;
    setListenAddress((cur) =>
      !prev || cur === prev.address ? next.address : cur,
    );
    setListenPort((cur) => (!prev || cur === prev.port ? next.port : cur));
  }, [globalConfig]);

  // 获取所有三个应用类型的故障转移队列
  // 启用自动故障转移后，将按队列优先级（P1→P2→...）选择供应商
  const queues = useQueries({
    queries: TAKEOVER_APPS.map((appType) => failoverQueueQueryOptions(appType)),
  }).map((result, i) => ({
    appType: TAKEOVER_APPS[i],
    items: result.data ?? [],
  }));
  const hasAnyQueue = queues.some((queue) => queue.items.length > 0);

  const handleTakeoverChange = async (appType: string, enabled: boolean) => {
    try {
      await setTakeoverForApp.mutateAsync({ appType, enabled });
      toast.success(
        enabled
          ? t("proxy.takeover.enabled", {
              app: appType,
            })
          : t("proxy.takeover.disabled", {
              app: appType,
            }),
        { closeButton: true },
      );
    } catch (error) {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("proxy.takeover.failed", {
          detail,
        }),
      );
    }
  };

  const handleLoggingChange = async (enabled: boolean) => {
    if (!globalConfig) return;
    try {
      await updateGlobalConfig.mutateAsync({
        ...globalConfig,
        enableLogging: enabled,
      });
      toast.success(
        enabled ? t("proxy.logging.enabled") : t("proxy.logging.disabled"),
        { closeButton: true },
      );
    } catch (error) {
      toast.error(t("proxy.logging.failed"));
    }
  };

  const listen = parseListenConfig(listenAddress, listenPort);
  const addressError =
    listen.address === null ? t("proxy.settings.invalidAddress") : undefined;
  const portError =
    listen.port === null ? t("proxy.settings.invalidPort") : undefined;

  // What the last save wrote (the refetched config may lag behind it).
  const lastCommitted = useRef<string | null>(null);
  const persistBasicConfig = async (address: string, port: number) => {
    if (!globalConfig) return;
    await updateGlobalConfig.mutateAsync({
      ...globalConfig,
      listenAddress: address,
      listenPort: port,
    });
    lastCommitted.current = `${address}|${port}`;
  };

  /**
   * UX-08: address / port are committed on blur or Enter (never mid-typing —
   * a new port means a new listener), and on unmount. Invalid or unchanged
   * values are not saved; exposing the proxy beyond this machine asks first
   * (SEC-03), and is never done silently on unmount.
   */
  const exposureConfirmedFor = useRef<string | null>(null);
  const commitBasicConfig = async (onUnmount = false) => {
    if (!globalConfig) return SKIP_SAVE;
    const { address, port } = parseListenConfig(listenAddress, listenPort);
    if (address === null || port === null) return SKIP_SAVE;
    const unchanged =
      lastCommitted.current !== null
        ? lastCommitted.current === `${address}|${port}`
        : address === globalConfig.listenAddress &&
          port === globalConfig.listenPort;
    if (unchanged) return SKIP_SAVE;
    const currentlyExposed = !isLoopbackAddress(globalConfig.listenAddress);
    const confirmed = exposureConfirmedFor.current === address;
    exposureConfirmedFor.current = null;
    if (!isLoopbackAddress(address) && !currentlyExposed && !confirmed) {
      if (!onUnmount) setPendingExposedSave({ address, port });
      return SKIP_SAVE;
    }
    await persistBasicConfig(address, port);
  };
  const basicAutoSave = useAutoSave(() => commitBasicConfig());
  const commitOnUnmount = useRef(commitBasicConfig);
  commitOnUnmount.current = commitBasicConfig;
  useEffect(
    () => () => {
      void commitOnUnmount.current(true).catch(() => undefined);
    },
    [],
  );

  const confirmExposedSave = () => {
    const pending = pendingExposedSave;
    setPendingExposedSave(null);
    if (!pending) return;
    exposureConfirmedFor.current = pending.address;
    // run through the auto-save status line
    void basicAutoSave.commit();
  };
  const cancelExposedSave = () => {
    setPendingExposedSave(null);
    // keep the field showing what is actually saved
    if (globalConfig) setListenAddress(globalConfig.listenAddress);
  };

  const formatUptime = (seconds: number): string => {
    const hours = Math.floor(seconds / 3600);
    const minutes = Math.floor((seconds % 3600) / 60);
    const secs = seconds % 60;

    if (hours > 0) {
      return `${hours}h ${minutes}m ${secs}s`;
    } else if (minutes > 0) {
      return `${minutes}m ${secs}s`;
    } else {
      return `${secs}s`;
    }
  };

  // 格式化地址用于 URL（IPv6 需要方括号）
  const formatAddressForUrl = (address: string, port: number): string => {
    const isIPv6 = address.includes(":");
    const host = isIPv6 ? `[${address}]` : address;
    return `http://${host}:${port}`;
  };

  return {
    status,
    isRunning,
    takeoverStatus,
    setTakeoverForApp,
    globalConfig,
    updateGlobalConfig,
    listenAddress,
    setListenAddress,
    pendingExposedSave,

    listenPort,
    setListenPort,
    queues,
    hasAnyQueue,
    handleTakeoverChange,
    handleLoggingChange,
    addressError,
    portError,
    basicAutoSave,
    confirmExposedSave,
    cancelExposedSave,
    formatUptime,
    formatAddressForUrl,
  };
}
