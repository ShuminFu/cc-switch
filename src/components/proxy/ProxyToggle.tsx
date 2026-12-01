/**
 * 代理模式切换开关组件
 *
 * 放置在主界面头部，用于一键启用/关闭代理模式
 * 启用时自动接管 Live 配置，关闭时恢复原始配置
 */
import { getAppLabel, isPerProviderRoutingApp } from "@/config/appConfig";

import { Radio, Loader2, AlertTriangle } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { cn } from "@/lib/utils";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";

interface ProxyToggleProps {
  className?: string;
  activeApp: AppId;
}

export function ProxyToggle({ className, activeApp }: ProxyToggleProps) {
  const { t } = useTranslation();
  const {
    isRunning,
    takeoverStatus,
    setTakeoverForApp,
    isPending,
    status,
    startProxyServer,
  } = useProxyStatus();

  const handleToggle = async (checked: boolean) => {
    try {
      await setTakeoverForApp({ appType: activeApp, enabled: checked });
    } catch (error) {
      console.error("[ProxyToggle] Toggle takeover failed:", error);
    }
  };

  const takeoverEnabled = takeoverStatus?.[activeApp] || false;
  // 已接管但代理未运行：该应用的请求会全部失败，必须一眼可见（UX-04）
  const isBroken = takeoverEnabled && !isRunning;

  const appLabel = getAppLabel(activeApp);

  const tooltipText = takeoverEnabled
    ? isRunning
      ? isPerProviderRoutingApp(activeApp)
        ? t("proxy.takeover.tooltip.activePerProvider", {
            appLabel,
            address: status?.address,
            port: status?.port,
            defaultValue: `${appLabel} 已接管 - ${status?.address}:${status?.port}\n每个供应商单独经本地代理转发（无故障转移）`,
          })
        : t("proxy.takeover.tooltip.active", {
            appLabel,
            address: status?.address,
            port: status?.port,
            defaultValue: `${appLabel} 已接管 - ${status?.address}:${status?.port}\n切换该应用供应商为热切换`,
          })
      : t("proxy.takeover.tooltip.broken", {
          appLabel,
          defaultValue: `${appLabel} 已接管，但代理服务未运行`,
        })
    : t("proxy.takeover.tooltip.inactive", {
        appLabel,
        defaultValue: `接管 ${appLabel} 的 Live 配置，让该应用请求走本地代理`,
      });

  return (
    <div
      className={cn(
        "flex items-center gap-1 px-1.5 h-8 rounded-lg bg-muted/50 transition-all",
        className,
      )}
      title={tooltipText}
    >
      {isPending ? (
        <Loader2 className="h-4 w-4 animate-spin text-muted-foreground" />
      ) : isBroken ? (
        <button
          type="button"
          className="inline-flex items-center rounded p-0.5 text-amber-500 hover:bg-amber-500/10"
          aria-label={t("proxy.takeover.startProxy")}
          title={`${t("proxy.takeover.brokenBadge")} — ${t("proxy.takeover.startProxy")}`}
          onClick={() => {
            void startProxyServer().catch((error: unknown) => {
              console.error("[ProxyToggle] Start proxy failed:", error);
            });
          }}
        >
          <AlertTriangle className="h-4 w-4" aria-hidden />
        </button>
      ) : (
        <Radio
          className={cn(
            "h-4 w-4 transition-colors",
            takeoverEnabled
              ? "text-emerald-500 animate-pulse"
              : "text-muted-foreground",
          )}
        />
      )}
      <Switch
        checked={takeoverEnabled}
        onCheckedChange={handleToggle}
        disabled={isPending}
      />
    </div>
  );
}
