/**
 * Provider health dashboard (CCS-728): providers × apps table with breaker
 * state and open reason, p50/p95 latency, time to first token, error rate,
 * a 24 h sparkline and a bulk endpoint speed test.
 *
 * The whole table is one query (`useProviderHealthDashboard`, one IPC call)
 * refreshed by the app-wide `provider-health-changed` /
 * `proxy-state-changed` subscription; rows never fetch or poll on their own.
 */
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Gauge, Loader2, RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { toast } from "sonner";
import { cn } from "@/lib/utils";
import { logError } from "@/lib/log";
import { useProviderHealthDashboard } from "@/lib/query/health";
import { useResetCircuitBreaker } from "@/lib/query/failover";
import { useSettingsQuery } from "@/lib/query/queries";
import { queryKeys } from "@/lib/query/keys";
import { vscodeApi, type EndpointLatencyResult } from "@/lib/api/vscode";
import type {
  DashboardBreakerState,
  ProviderHealthRow,
} from "@/lib/api/health";
import type { AppId } from "@/lib/api";
import { HealthSparkline } from "./HealthSparkline";

const STATE_STYLES: Record<DashboardBreakerState, string> = {
  closed:
    "border-emerald-300/70 bg-emerald-50 text-emerald-700 dark:border-emerald-500/40 dark:bg-emerald-950/40 dark:text-emerald-300",
  open: "border-red-300/70 bg-red-50 text-red-700 dark:border-red-500/40 dark:bg-red-950/40 dark:text-red-300",
  half_open:
    "border-amber-300/70 bg-amber-50 text-amber-700 dark:border-amber-500/40 dark:bg-amber-950/40 dark:text-amber-300",
  unknown: "border-border bg-muted text-muted-foreground",
};

const ALL = "all";

export function formatMs(value: number | null | undefined): string {
  if (value === null || value === undefined) return "—";
  return value >= 1000 ? `${(value / 1000).toFixed(1)} s` : `${value} ms`;
}

export function formatRate(value: number | null | undefined): string {
  if (value === null || value === undefined) return "—";
  return `${(value * 100).toFixed(value > 0 && value < 0.01 ? 1 : 0)}%`;
}

const rowKey = (row: ProviderHealthRow) => `${row.appType}:${row.providerId}`;

export function ProviderHealthDashboard() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data, isLoading, error } = useProviderHealthDashboard();
  const { data: settings } = useSettingsQuery();
  const resetBreaker = useResetCircuitBreaker();
  const [appFilter, setAppFilter] = useState<string>(ALL);
  const [speed, setSpeed] = useState<Record<string, EndpointLatencyResult>>({});
  const [testing, setTesting] = useState(false);

  const visibleRows = useMemo(() => {
    const visible = settings?.visibleApps;
    return (data?.rows ?? []).filter(
      (row) =>
        (!visible || visible[row.appType as AppId] !== false) &&
        (appFilter === ALL || row.appType === appFilter),
    );
  }, [data, settings, appFilter]);

  const apps = useMemo(
    () => Array.from(new Set((data?.rows ?? []).map((r) => r.appType))),
    [data],
  );

  const testAll = async () => {
    const urls = Array.from(
      new Set(
        visibleRows
          .map((row) => row.baseUrl)
          .filter((url): url is string => !!url),
      ),
    );
    if (urls.length === 0) return;
    setTesting(true);
    try {
      // One batched call for every endpoint in the table.
      const results = await vscodeApi.testApiEndpoints(urls);
      setSpeed((prev) => {
        const next = { ...prev };
        for (const result of results) next[result.url] = result;
        return next;
      });
    } catch (e) {
      logError("Endpoint speed test failed", e);
      toast.error(t("healthDashboard.speedTestFailed"));
    } finally {
      setTesting(false);
    }
  };

  const reset = (row: ProviderHealthRow) =>
    resetBreaker.mutate(
      { providerId: row.providerId, appType: row.appType },
      {
        onSuccess: () =>
          void queryClient.invalidateQueries({
            queryKey: queryKeys.providerHealth.dashboard,
          }),
      },
    );

  return (
    <div className="flex flex-col gap-4 px-6 pb-6 compact:px-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-muted-foreground">
          {data && !data.proxyRunning
            ? t("healthDashboard.proxyOff")
            : t("healthDashboard.subtitle")}
        </p>
        <div className="flex items-center gap-2">
          <Select value={appFilter} onValueChange={setAppFilter}>
            <SelectTrigger
              className="h-8 w-40"
              aria-label={t("healthDashboard.filterApp")}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL}>
                {t("healthDashboard.allApps")}
              </SelectItem>
              {apps.map((app) => (
                <SelectItem key={app} value={app}>
                  {t(`apps.${app}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Button
            size="sm"
            variant="outline"
            onClick={() => void testAll()}
            disabled={testing || visibleRows.every((r) => !r.baseUrl)}
          >
            {testing ? (
              <Loader2 className="mr-1 h-4 w-4 animate-spin" />
            ) : (
              <Gauge className="mr-1 h-4 w-4" />
            )}
            {t("healthDashboard.testAll")}
          </Button>
        </div>
      </div>

      {error ? (
        <p className="text-sm text-destructive">
          {t("healthDashboard.loadFailed")}
        </p>
      ) : isLoading ? (
        <div className="flex items-center gap-2 text-sm text-muted-foreground">
          <Loader2 className="h-4 w-4 animate-spin" />
          {t("common.loading")}
        </div>
      ) : visibleRows.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t("healthDashboard.empty")}
        </p>
      ) : (
        <div className="overflow-x-auto rounded-lg border">
          <Table data-testid="provider-health-table">
            <TableHeader>
              <TableRow>
                <TableHead>{t("healthDashboard.colProvider")}</TableHead>
                <TableHead>{t("healthDashboard.colApp")}</TableHead>
                <TableHead>{t("healthDashboard.colState")}</TableHead>
                <TableHead className="text-right">
                  {t("healthDashboard.colLatency")}
                </TableHead>
                <TableHead className="text-right">
                  {t("healthDashboard.colTtft")}
                </TableHead>
                <TableHead className="text-right">
                  {t("healthDashboard.colErrorRate")}
                </TableHead>
                <TableHead>{t("healthDashboard.colTrend")}</TableHead>
                <TableHead className="text-right">
                  {t("healthDashboard.colEndpoint")}
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {visibleRows.map((row) => {
                const probe = row.baseUrl ? speed[row.baseUrl] : undefined;
                return (
                  <TableRow
                    key={rowKey(row)}
                    data-testid={`health-row-${rowKey(row)}`}
                  >
                    <TableCell className="font-medium">
                      <span className="flex items-center gap-2">
                        {row.providerName}
                        {row.isCurrent && (
                          <span className="rounded bg-primary/10 px-1.5 py-0.5 text-[10px] text-primary">
                            {t("healthDashboard.current")}
                          </span>
                        )}
                      </span>
                    </TableCell>
                    <TableCell className="text-muted-foreground">
                      {t(`apps.${row.appType}`)}
                    </TableCell>
                    <TableCell>
                      <div className="flex flex-wrap items-center gap-1.5 text-xs">
                        <span
                          className={cn(
                            "rounded-full border px-2 py-0.5 font-medium",
                            STATE_STYLES[row.state],
                          )}
                        >
                          {row.state === "unknown"
                            ? t("healthDashboard.stateUnknown")
                            : t(`proxy.circuitState.${row.state}`)}
                        </span>
                        {row.state === "open" && row.openReason && (
                          <span
                            className="text-muted-foreground"
                            data-testid={`health-reason-${rowKey(row)}`}
                          >
                            {t(`proxy.circuitState.reason.${row.openReason}`)}
                          </span>
                        )}
                        {row.state === "open" &&
                          row.nextRetryInSecs !== null && (
                            <span className="text-muted-foreground">
                              {t("proxy.circuitState.retryIn", {
                                seconds: row.nextRetryInSecs,
                              })}
                            </span>
                          )}
                        {row.state !== "unknown" && row.state !== "closed" && (
                          <Button
                            variant="ghost"
                            size="icon"
                            className="h-6 w-6"
                            title={t("healthDashboard.reset")}
                            aria-label={t("healthDashboard.reset")}
                            onClick={() => reset(row)}
                          >
                            <RotateCcw className="h-3.5 w-3.5" />
                          </Button>
                        )}
                        {row.state === "unknown" && !row.isHealthy && (
                          <span
                            className="text-muted-foreground"
                            title={row.lastError ?? undefined}
                          >
                            {t("health.consecutiveFailures", {
                              count: row.consecutiveFailures,
                            })}
                          </span>
                        )}
                      </div>
                    </TableCell>
                    <TableCell className="whitespace-nowrap text-right tabular-nums">
                      {formatMs(row.stats.p50LatencyMs)}
                      <span className="text-muted-foreground">
                        {" / "}
                        {formatMs(row.stats.p95LatencyMs)}
                      </span>
                    </TableCell>
                    <TableCell className="whitespace-nowrap text-right tabular-nums">
                      {formatMs(row.stats.ttftP50Ms)}
                    </TableCell>
                    <TableCell
                      className="whitespace-nowrap text-right tabular-nums"
                      title={t("proxy.circuitState.requests", {
                        failed: row.stats.errors,
                        total: row.stats.requests,
                      })}
                    >
                      {formatRate(row.stats.errorRate)}
                    </TableCell>
                    <TableCell>
                      <HealthSparkline buckets={row.stats.sparkline} />
                    </TableCell>
                    <TableCell className="whitespace-nowrap text-right tabular-nums">
                      {!row.baseUrl ? (
                        "—"
                      ) : !probe ? (
                        ""
                      ) : probe.latency !== null ? (
                        formatMs(probe.latency)
                      ) : (
                        <span className="text-destructive" title={probe.error}>
                          {t("healthDashboard.unreachable")}
                        </span>
                      )}
                    </TableCell>
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>
        </div>
      )}
      <p className="text-xs text-muted-foreground">
        {t("healthDashboard.footnote")}
      </p>
    </div>
  );
}

export default ProviderHealthDashboard;
