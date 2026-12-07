/**
 * 代理模式切换开关组件
 *
 * 放置在主界面头部，用于一键启用/关闭代理模式
 * 启用时自动接管 Live 配置，关闭时恢复原始配置
 */

import { Radio, Loader2, RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useTakeoverHealth } from "@/hooks/useTakeoverHealth";
import { cn } from "@/lib/utils";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import { getAppLabel } from "@/utils/appLabel";

interface ProxyToggleProps {
  className?: string;
  activeApp: AppId;
}

export function ProxyToggle({ className, activeApp }: ProxyToggleProps) {
  const { t } = useTranslation();
  const { isRunning, takeoverStatus, setTakeoverForApp, isPending, status } =
    useProxyStatus();
  const { data: takeoverHealth } = useTakeoverHealth(isRunning);

  const handleToggle = async (checked: boolean) => {
    try {
      await setTakeoverForApp({ appType: activeApp, enabled: checked });
    } catch (error) {
      console.error("[ProxyToggle] Toggle takeover failed:", error);
    }
  };

  // 重新接管：从保存的原始备份恢复 Live 后再次指向本地路由
  const handleReapply = async () => {
    try {
      await setTakeoverForApp({ appType: activeApp, enabled: true });
    } catch (error) {
      console.error("[ProxyToggle] Re-apply takeover failed:", error);
    }
  };

  const takeoverEnabled = takeoverStatus?.[activeApp] || false;

  // Live 配置被外部改写、不再指向代理
  const drifted =
    takeoverEnabled &&
    isRunning &&
    (takeoverHealth?.find((entry) => entry.appType === activeApp)?.drifted ??
      false);

  const appLabel = getAppLabel(activeApp, t);

  const tooltipText = takeoverEnabled
    ? isRunning
      ? drifted
        ? t("proxy.takeover.tooltip.drifted", { appLabel })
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
      ) : (
        <Radio
          className={cn(
            "h-4 w-4 transition-colors",
            drifted
              ? "text-amber-500"
              : takeoverEnabled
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
      {drifted && (
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-6 w-6 p-1"
          onClick={handleReapply}
          disabled={isPending}
          aria-label={t("proxy.takeover.reapply")}
          title={t("proxy.takeover.reapply")}
        >
          <RotateCcw className="h-3.5 w-3.5" />
        </Button>
      )}
    </div>
  );
}
