import { useTranslation } from "react-i18next";
import { RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  useCircuitBreakerStats,
  useResetCircuitBreaker,
} from "@/lib/query/failover";
import { cn } from "@/lib/utils";

/**
 * Live circuit-breaker state of one provider (FEAT-01). Renders nothing while
 * the proxy is stopped or the provider has not served a request yet.
 */
export function CircuitBreakerBadge({
  providerId,
  appType,
}: {
  providerId: string;
  appType: string;
}) {
  const { t } = useTranslation();
  const { data: stats } = useCircuitBreakerStats(providerId, appType);
  const reset = useResetCircuitBreaker();

  if (!stats) return null;

  // PX-01: provider parked after a 429/503 with a reset time.
  const rateLimitedUntil =
    stats.rateLimitedUntil != null && stats.rateLimitedUntil > Date.now()
      ? new Date(stats.rateLimitedUntil).toLocaleTimeString([], {
          hour: "2-digit",
          minute: "2-digit",
        })
      : null;

  const label = t(`proxy.circuitBreaker.state.${stats.state}`);
  const tooltip = [
    t("proxy.circuitBreaker.errorRate", {
      rate: Math.round(stats.errorRate * 100),
      failed: stats.failedRequests,
      total: stats.totalRequests,
    }),
    stats.secondsUntilProbe != null
      ? t("proxy.circuitBreaker.nextProbe", {
          seconds: stats.secondsUntilProbe,
        })
      : null,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div className="flex items-center gap-1">
      {rateLimitedUntil && (
        <span
          data-testid="rate-limited-until"
          className="px-2 py-0.5 text-xs rounded-full whitespace-nowrap bg-amber-500/15 text-amber-600 dark:text-amber-400"
        >
          {t("proxy.circuitBreaker.rateLimitedUntil", {
            time: rateLimitedUntil,
          })}
        </span>
      )}
      <span
        title={tooltip}
        className={cn(
          "px-2 py-0.5 text-xs rounded-full whitespace-nowrap",
          stats.state === "closed" &&
            "bg-emerald-500/15 text-emerald-600 dark:text-emerald-400",
          stats.state === "half_open" &&
            "bg-amber-500/15 text-amber-600 dark:text-amber-400",
          stats.state === "open" &&
            "bg-red-500/15 text-red-600 dark:text-red-400",
        )}
      >
        {label}
      </span>
      {(stats.state !== "closed" || rateLimitedUntil) && (
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-6 w-6"
          aria-label={t("proxy.circuitBreaker.reset")}
          title={t("proxy.circuitBreaker.reset")}
          disabled={reset.isPending}
          onClick={() => reset.mutate({ providerId, appType })}
        >
          <RotateCcw className="h-3 w-3" />
        </Button>
      )}
    </div>
  );
}
