import { useState, useEffect } from "react";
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

/** REF-26: state and handlers of `ProxyPanel`. */
export function useProxyPanelState() {
  const { t } = useTranslation();
  const { status, isRunning } = useProxyStatus();

  // 获取应用接管状态
  const { data: takeoverStatus } = useProxyTakeoverStatus();
  const setTakeoverForApp = useSetProxyTakeoverForApp();

  // 获取全局代理配置
  const { data: globalConfig } = useGlobalProxyConfig();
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
    if (globalConfig) {
      setListenAddress(globalConfig.listenAddress);
      setListenPort(String(globalConfig.listenPort));
    }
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

  const handleSaveBasicConfig = async () => {
    if (!globalConfig) return;

    // 校验地址格式（IPv4 / IPv6 字面量 / localhost）
    const addressTrimmed = listenAddress.trim();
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
    const normalizedAddress =
      addressTrimmed === "localhost" ? "127.0.0.1" : addressTrimmed;
    const isValidAddress =
      addressTrimmed === "localhost" ||
      addressTrimmed === "0.0.0.0" ||
      isValidIpv4(addressTrimmed) ||
      isValidIpv6(addressTrimmed);
    if (!isValidAddress) {
      toast.error(t("proxy.settings.invalidAddress"));
      return;
    }

    // 严格校验端口：必须是纯数字
    const portTrimmed = listenPort.trim();
    if (!/^\d+$/.test(portTrimmed)) {
      toast.error(t("proxy.settings.invalidPort"));
      return;
    }
    const port = parseInt(portTrimmed);
    if (isNaN(port) || port < 1024 || port > 65535) {
      toast.error(t("proxy.settings.invalidPort"));
      return;
    }
    const currentlyExposed = !isLoopbackAddress(globalConfig.listenAddress);
    if (!isLoopbackAddress(normalizedAddress) && !currentlyExposed) {
      setPendingExposedSave({ address: normalizedAddress, port });
      return;
    }
    await persistBasicConfig(normalizedAddress, port);
  };

  const persistBasicConfig = async (address: string, port: number) => {
    if (!globalConfig) return;
    try {
      await updateGlobalConfig.mutateAsync({
        ...globalConfig,
        listenAddress: address,
        listenPort: port,
      });
      toast.success(t("proxy.settings.configSaved"), { closeButton: true });
    } catch (error) {
      toast.error(t("proxy.settings.configSaveFailed"));
    }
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
    setPendingExposedSave,
    listenPort,
    setListenPort,
    queues,
    hasAnyQueue,
    handleTakeoverChange,
    handleLoggingChange,
    handleSaveBasicConfig,
    persistBasicConfig,
    formatUptime,
    formatAddressForUrl,
  };
}
