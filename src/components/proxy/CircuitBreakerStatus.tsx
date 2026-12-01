import type { AppId } from "@/lib/api/types";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { useCircuitBreakerStats } from "@/lib/query/failover";
import type { CircuitState } from "@/types/proxy";

interface CircuitBreakerStatusProps {
  providerId: string;
  appType: AppId;
  /** Live stats are only polled while the proxy is running. */
  proxyRunning: boolean;
}

const STATE_STYLES: Record<CircuitState, string> = {
  closed:
    "border-emerald-300/70 bg-emerald-50 text-emerald-700 dark:border-emerald-500/40 dark:bg-emerald-950/40 dark:text-emerald-300",
  open: "border-red-300/70 bg-red-50 text-red-700 dark:border-red-500/40 dark:bg-red-950/40 dark:text-red-300",
  half_open:
    "border-amber-300/70 bg-amber-50 text-amber-700 dark:border-amber-500/40 dark:bg-amber-950/40 dark:text-amber-300",
};

/** Seconds left until the next probe, counting down from the last poll. */
export function remainingRetrySeconds(
  nextRetryInSecs: number | undefined,
  fetchedAt: number,
  now: number,
): number | null {
  if (nextRetryInSecs === undefined || nextRetryInSecs === null) return null;
  return Math.max(0, Math.ceil(nextRetryInSecs - (now - fetchedAt) / 1000));
}

/**
 * Live circuit-breaker state for one provider (CCS-307): Closed / Open /
 * Half-open badge, why it opened (CCS-501), recent error rate, and a
 * "retry in Ns" countdown while the breaker is open.
 */
export function CircuitBreakerStatus({
  providerId,
  appType,
  proxyRunning,
}: CircuitBreakerStatusProps) {
  const { t } = useTranslation();
  const { data: stats, dataUpdatedAt } = useCircuitBreakerStats(
    providerId,
    appType,
    { enabled: proxyRunning },
  );
  const [now, setNow] = useState(() => Date.now());

  const counting =
    proxyRunning && stats?.state === "open" && stats.nextRetryInSecs != null;
  useEffect(() => {
    if (!counting) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [counting, dataUpdatedAt]);

  if (!proxyRunning || !stats) return null;

  const errorRate =
    typeof stats.windowErrorRate === "number"
      ? Math.round(stats.windowErrorRate * 100)
      : null;
  const retryIn = counting
    ? remainingRetrySeconds(stats.nextRetryInSecs, dataUpdatedAt, now)
    : null;

  return (
    <div
      className="flex shrink-0 items-center gap-2 text-xs"
      data-testid={`circuit-breaker-${providerId}`}
    >
      <span
        className={cn(
          "rounded-full border px-2 py-0.5 font-medium",
          STATE_STYLES[stats.state],
        )}
        title={t("proxy.circuitState.requests", {
          failed: stats.failedRequests,
          total: stats.totalRequests,
        })}
      >
        {t(`proxy.circuitState.${stats.state}`)}
      </span>
      {stats.state === "open" && stats.openReason && (
        <span
          className="text-muted-foreground"
          data-testid={`circuit-breaker-reason-${providerId}`}
          title={
            stats.openReason === "auth"
              ? t("proxy.circuitState.reasonAuthHint")
              : undefined
          }
        >
          {t(`proxy.circuitState.reason.${stats.openReason}`)}
        </span>
      )}
      {errorRate !== null && (
        <span className="text-muted-foreground">
          {t("proxy.circuitState.errorRate", { rate: errorRate })}
        </span>
      )}
      {retryIn !== null && (
        <span className="text-muted-foreground" aria-live="polite">
          {t("proxy.circuitState.retryIn", { seconds: retryIn })}
        </span>
      )}
    </div>
  );
}
