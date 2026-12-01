/**
 * 熔断器与冷却实时面板（PRX-F4）
 *
 * 展示每个供应商的熔断状态、滑动窗口错误率、HalfOpen 探测名额占用、
 * 429 冷却剩余时间，并提供手动重置。
 */
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { RotateCcw, Loader2, Timer, Radar } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";
import { notifyError } from "@/lib/errors/notify";
import { failoverApi } from "@/lib/api/failover";
import {
  proxyFeaturesApi,
  type BreakerDashboardEntry,
} from "@/lib/api/proxyFeatures";
import { queryKeys } from "@/lib/query/keys";

export const breakerDashboardKey = (appType: string) =>
  ["breakerDashboard", appType] as const;

const STATE_STYLE: Record<string, string> = {
  closed: "bg-emerald-500/15 text-emerald-600 dark:text-emerald-400",
  half_open: "bg-amber-500/15 text-amber-600 dark:text-amber-400",
  open: "bg-red-500/15 text-red-600 dark:text-red-400",
};

function percent(value: number): string {
  return `${Math.round(value * 100)}%`;
}

export function BreakerDashboard({ appType }: { appType: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const { data, isLoading } = useQuery({
    queryKey: breakerDashboardKey(appType),
    queryFn: () => proxyFeaturesApi.getBreakerDashboard(appType),
    refetchInterval: (query) => (query.state.data?.running ? 3000 : false),
  });

  const reset = useMutation({
    mutationFn: async (entry: BreakerDashboardEntry) => {
      await failoverApi.resetCircuitBreaker(entry.providerId, appType);
      await proxyFeaturesApi.clearRateLimitCooldown(appType, entry.providerId);
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: breakerDashboardKey(appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.providerHealthAll,
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.rateLimitCooldowns(appType),
      });
    },
    onError: (error) =>
      notifyError(t("proxyFeatures.breaker.resetFailed"), error),
  });

  const probe = useMutation({
    mutationFn: (entry: BreakerDashboardEntry) =>
      proxyFeaturesApi.probeProviderNow(appType, entry.providerId),
    onSuccess: (record) => {
      toast.info(
        t("proxyFeatures.breaker.probeResult", {
          name: record.providerName,
          outcome: t(`proxyFeatures.probe.outcomes.${record.outcome}`),
        }),
        { closeButton: true },
      );
      void queryClient.invalidateQueries({
        queryKey: breakerDashboardKey(appType),
      });
      void queryClient.invalidateQueries({
        queryKey: queryKeys.healthProbeHistory,
      });
    },
    onError: (error) =>
      notifyError(t("proxyFeatures.breaker.probeFailed"), error),
  });

  if (isLoading) {
    return (
      <div className="flex justify-center py-4">
        <Loader2 className="h-4 w-4 animate-spin text-muted-foreground" />
      </div>
    );
  }

  const entries = data?.entries ?? [];

  return (
    <div className="space-y-3" data-testid="breaker-dashboard">
      <div>
        <h4 className="text-sm font-semibold">
          {t("proxyFeatures.breaker.title")}
        </h4>
        <p className="text-xs text-muted-foreground">
          {t("proxyFeatures.breaker.description")}
        </p>
      </div>
      {!data?.running && (
        <p className="text-xs text-muted-foreground">
          {t("proxyFeatures.breaker.notRunning")}
        </p>
      )}
      {entries.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          {t("proxyFeatures.breaker.empty")}
        </p>
      ) : (
        <div className="overflow-x-auto rounded-lg border border-border/50">
          <table className="w-full text-xs">
            <thead className="bg-muted/40 text-muted-foreground">
              <tr>
                <th className="px-3 py-2 text-left font-medium">
                  {t("proxyFeatures.breaker.provider")}
                </th>
                <th className="px-3 py-2 text-left font-medium">
                  {t("proxyFeatures.breaker.state")}
                </th>
                <th className="px-3 py-2 text-left font-medium">
                  {t("proxyFeatures.breaker.errorRate")}
                </th>
                <th className="px-3 py-2 text-left font-medium">
                  {t("proxyFeatures.breaker.halfOpen")}
                </th>
                <th className="px-3 py-2 text-left font-medium">
                  {t("proxyFeatures.breaker.cooldown")}
                </th>
                <th className="px-3 py-2" />
              </tr>
            </thead>
            <tbody>
              {entries.map((entry) => {
                const b = entry.breaker;
                const state = b?.state ?? "closed";
                const tripped =
                  (b && b.state !== "closed") || entry.cooldownSecs != null;
                return (
                  <tr
                    key={entry.providerId}
                    className="border-t border-border/40"
                    data-testid={`breaker-row-${entry.providerId}`}
                  >
                    <td className="px-3 py-2">
                      <span className="font-medium">{entry.providerName}</span>
                      {!entry.inFailoverQueue && (
                        <span className="ml-1 text-muted-foreground">
                          ({t("proxyFeatures.breaker.notInQueue")})
                        </span>
                      )}
                    </td>
                    <td className="px-3 py-2">
                      {b ? (
                        <Badge
                          variant="secondary"
                          className={cn("font-normal", STATE_STYLE[state])}
                        >
                          {t(`proxyFeatures.breaker.states.${state}`)}
                          {b.openRemainingSecs != null &&
                            ` · ${b.openRemainingSecs}s`}
                        </Badge>
                      ) : (
                        <span className="text-muted-foreground">
                          {t("proxyFeatures.breaker.noTraffic")}
                        </span>
                      )}
                    </td>
                    <td className="px-3 py-2 tabular-nums">
                      {b ? (
                        <span
                          className={cn(
                            b.windowTotal >= b.minRequests &&
                              b.windowErrorRate >= b.errorRateThreshold &&
                              "text-red-500",
                          )}
                          title={t("proxyFeatures.breaker.windowHint", {
                            failed: b.windowFailed,
                            total: b.windowTotal,
                            threshold: percent(b.errorRateThreshold),
                          })}
                        >
                          {percent(b.windowErrorRate)} ({b.windowFailed}/
                          {b.windowTotal})
                        </span>
                      ) : (
                        "—"
                      )}
                    </td>
                    <td className="px-3 py-2 tabular-nums">
                      {b ? `${b.halfOpenInFlight}/${b.halfOpenMax}` : "—"}
                    </td>
                    <td className="px-3 py-2">
                      {entry.cooldownSecs != null ? (
                        <span className="inline-flex items-center gap-1 text-amber-600 dark:text-amber-400">
                          <Timer className="h-3 w-3" />
                          {entry.cooldownSecs}s
                        </span>
                      ) : (
                        "—"
                      )}
                    </td>
                    <td className="px-3 py-2 text-right whitespace-nowrap">
                      <Button
                        size="sm"
                        variant="ghost"
                        className="h-7 px-2"
                        disabled={!data?.running || probe.isPending}
                        onClick={() => probe.mutate(entry)}
                        title={t("proxyFeatures.breaker.probeHint")}
                        aria-label={t("proxyFeatures.breaker.probeNow")}
                      >
                        <Radar className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        className="h-7 px-2"
                        disabled={!data?.running || !tripped || reset.isPending}
                        onClick={() => reset.mutate(entry)}
                        aria-label={t("proxyFeatures.breaker.reset")}
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                        <span className="ml-1">
                          {t("proxyFeatures.breaker.reset")}
                        </span>
                      </Button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
