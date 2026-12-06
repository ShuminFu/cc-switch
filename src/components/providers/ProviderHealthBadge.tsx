import { cn } from "@/lib/utils";
import {
  ProviderHealthStatus,
  type CircuitBreakerStats,
  type CircuitState,
} from "@/types/proxy";
import { useTranslation } from "react-i18next";

interface ProviderHealthBadgeProps {
  consecutiveFailures: number;
  isHealthy?: boolean;
  /** 运行中代理的熔断器实时统计；存在时在提示中追加熔断器状态与失败请求数 */
  stats?: CircuitBreakerStats | null;
  className?: string;
}

const BREAKER_STATE_LABELS: Record<
  CircuitState,
  { key: string; fallback: string }
> = {
  closed: { key: "health.breakerState.closed", fallback: "熔断器：关闭" },
  open: { key: "health.breakerState.open", fallback: "熔断器：打开" },
  half_open: {
    key: "health.breakerState.halfOpen",
    fallback: "熔断器：半开（探测中）",
  },
};

/**
 * 供应商健康状态徽章
 * 根据连续失败次数显示不同颜色的状态指示器
 */
export function ProviderHealthBadge({
  consecutiveFailures,
  isHealthy,
  stats,
  className,
}: ProviderHealthBadgeProps) {
  const { t } = useTranslation();

  // 根据失败次数计算状态
  const getStatus = () => {
    if (consecutiveFailures === 0) {
      return {
        labelKey: "health.operational",
        labelFallback: "正常",
        status: ProviderHealthStatus.Healthy,
        color: "bg-green-500",
        // 使用更深/柔和的背景色，去除可能的白色内容感
        bgColor: "bg-green-500/10",
        textColor: "text-green-600 dark:text-green-400",
      };
    } else if (isHealthy !== false) {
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
  const label = t(statusConfig.labelKey, {
    defaultValue: statusConfig.labelFallback,
  });

  const titleLines = [
    t("health.consecutiveFailures", {
      count: consecutiveFailures,
      defaultValue: `连续失败 ${consecutiveFailures} 次`,
    }),
  ];
  if (stats) {
    const breakerLabel = BREAKER_STATE_LABELS[stats.state];
    if (breakerLabel) {
      titleLines.push(
        t(breakerLabel.key, { defaultValue: breakerLabel.fallback }),
      );
    }
    titleLines.push(
      t("health.requestsFailed", {
        failed: stats.failedRequests,
        total: stats.totalRequests,
        defaultValue: `失败请求：${stats.failedRequests}/${stats.totalRequests}`,
      }),
    );
  }

  return (
    <div
      className={cn(
        "inline-flex items-center gap-1.5 px-2 py-1 rounded-full text-xs font-medium",
        statusConfig.bgColor,
        statusConfig.textColor,
        className,
      )}
      title={titleLines.join("\n")}
    >
      <div className={cn("w-2 h-2 rounded-full", statusConfig.color)} />
      <span>{label}</span>
    </div>
  );
}
