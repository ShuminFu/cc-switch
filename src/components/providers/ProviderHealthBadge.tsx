import { cn } from "@/lib/utils";
import { ProviderHealthStatus, type CircuitState } from "@/types/proxy";
import { useTranslation } from "react-i18next";

interface ProviderHealthBadgeProps {
  consecutiveFailures: number;
  isHealthy?: boolean;
  /** Live breaker state (from the running proxy); takes precedence when set. */
  circuitState?: CircuitState;
  /** While open: seconds until the next probe. */
  secondsUntilHalfOpen?: number | null;
  /** While open: the timeout elapsed and the next request will probe. */
  probeOnNextRequest?: boolean;
  className?: string;
}

/**
 * 供应商健康状态徽章
 * 根据连续失败次数显示不同颜色的状态指示器
 */
export function ProviderHealthBadge({
  consecutiveFailures,
  isHealthy,
  circuitState,
  secondsUntilHalfOpen,
  probeOnNextRequest,
  className,
}: ProviderHealthBadgeProps) {
  const { t } = useTranslation();

  // 根据熔断器实时状态（优先）或失败次数计算状态
  const getStatus = () => {
    if (circuitState === "half_open") {
      return {
        labelKey: "health.halfOpen",
        labelFallback: "探测中",
        status: ProviderHealthStatus.Degraded,
        color: "bg-yellow-500",
        bgColor: "bg-yellow-500/10",
        textColor: "text-yellow-600 dark:text-yellow-400",
      };
    }
    if (circuitState !== "open" && consecutiveFailures === 0) {
      return {
        labelKey: "health.operational",
        labelFallback: "正常",
        status: ProviderHealthStatus.Healthy,
        color: "bg-green-500",
        // 使用更深/柔和的背景色，去除可能的白色内容感
        bgColor: "bg-green-500/10",
        textColor: "text-green-600 dark:text-green-400",
      };
    } else if (circuitState !== "open" && isHealthy !== false) {
      return {
        labelKey: "health.degraded",
        labelFallback: "降级",
        status: ProviderHealthStatus.Degraded,
        color: "bg-yellow-500",
        bgColor: "bg-yellow-500/10",
        textColor: "text-yellow-600 dark:text-yellow-400",
      };
    } else {
      return {
        labelKey: "health.circuitOpen",
        labelFallback: "熔断",
        status: ProviderHealthStatus.Failed,
        color: "bg-red-500",
        bgColor: "bg-red-500/10",
        textColor: "text-red-600 dark:text-red-400",
      };
    }
  };

  const statusConfig = getStatus();
  const baseLabel = t(statusConfig.labelKey, {
    defaultValue: statusConfig.labelFallback,
  });
  let label = baseLabel;
  if (circuitState === "open" && probeOnNextRequest) {
    label = `${baseLabel} · ${t("health.probeOnNextRequest", {
      defaultValue: "下次请求时探测",
    })}`;
  } else if (
    circuitState === "open" &&
    typeof secondsUntilHalfOpen === "number"
  ) {
    label = `${baseLabel} · ${t("health.nextProbeIn", {
      seconds: secondsUntilHalfOpen,
      defaultValue: `${secondsUntilHalfOpen}s 后探测`,
    })}`;
  }

  return (
    <div
      className={cn(
        "inline-flex items-center gap-1.5 px-2 py-1 rounded-full text-xs font-medium",
        statusConfig.bgColor,
        statusConfig.textColor,
        className,
      )}
      title={t("health.consecutiveFailures", {
        count: consecutiveFailures,
        defaultValue: `连续失败 ${consecutiveFailures} 次`,
      })}
    >
      <div className={cn("w-2 h-2 rounded-full", statusConfig.color)} />
      <span>{label}</span>
    </div>
  );
}
