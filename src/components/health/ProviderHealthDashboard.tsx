/**
 * Provider health dashboard (CCS-728): providers × apps table with breaker
 * state and open reason, rate-limit cooldown (CCS-704) and quota demotion
 * (CCS-714), p50/p95 latency, time to first token, error rate, budget spend
 * vs. limit (CCS-701), a 24 h sparkline and a bulk endpoint speed test.
 * CCS-1319: sortable latency / TTFT / error-rate columns (`aria-sort`,
 * remembered per device), state filter chips, "use this provider" through
 * the switch preview gate, and "Copy as CSV".
 *
 * The whole table is one query (`useProviderHealthDashboard`, one IPC call)
 * refreshed by the app-wide `provider-health-changed` /
 * `proxy-state-changed` / `budget-alert` subscription; rows never fetch or
 * poll on their own. Countdowns (cooldown, quota demotion, breaker retry)
 * are leaf components with their own timer counting to an absolute end, so
 * a tick re-renders one chip, never the table (CCS-1036).
 */
import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  ClipboardCopy,
  Gauge,
  Loader2,
} from "lucide-react";
import { toast } from "sonner";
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
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { cn } from "@/lib/utils";
import { logError } from "@/lib/log";
import { useProviderHealthDashboard } from "@/lib/query/health";
import { useResetCircuitBreaker } from "@/lib/query/failover";
import { useSettingsQuery } from "@/lib/query/queries";
import { queryKeys } from "@/lib/query/keys";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { providersApi, type AppId } from "@/lib/api";
import { systemApi } from "@/lib/api/system";
import { vscodeApi, type EndpointLatencyResult } from "@/lib/api/vscode";
import type { ProviderHealthRow } from "@/lib/api/health";
import { confirmSwitch } from "@/lib/switchPreviewGate";
import { extractErrorMessage } from "@/utils/errorUtils";
import { BudgetUsageLine, HealthRow, rowKey } from "./HealthRow";
import {
  HEALTH_STATE_FILTERS,
  filterByState,
  healthRowsToCsv,
  loadHealthSort,
  nextSort,
  saveHealthSort,
  sortHealthRows,
  type HealthSort,
  type HealthSortKey,
  type HealthStateFilter,
} from "./healthDashboardModel";

const ALL = "all";

function SortableHead({
  sortKey,
  label,
  sort,
  onSort,
}: {
  sortKey: HealthSortKey;
  label: string;
  sort: HealthSort | null;
  onSort: (key: HealthSortKey) => void;
}) {
  const active = sort?.key === sortKey;
  const Icon = !active
    ? ArrowUpDown
    : sort.dir === "ascending"
      ? ArrowUp
      : ArrowDown;
  return (
    <TableHead
      className="text-right"
      aria-sort={active ? sort.dir : "none"}
      data-testid={`health-sort-${sortKey}`}
    >
      <button
        type="button"
        className="inline-flex items-center gap-1 hover:text-foreground"
        onClick={() => onSort(sortKey)}
      >
        {label}
        <Icon className={cn("h-3 w-3", !active && "opacity-40")} aria-hidden />
      </button>
    </TableHead>
  );
}

export function ProviderHealthDashboard() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data, isLoading, error, dataUpdatedAt, refetch, isRefetching } =
    useProviderHealthDashboard();
  const { data: settings } = useSettingsQuery();
  const resetBreaker = useResetCircuitBreaker();
  const [appFilter, setAppFilter] = useState<string>(ALL);
  const [stateFilters, setStateFilters] = useState<Set<HealthStateFilter>>(
    () => new Set(),
  );
  const [sort, setSortState] = useState<HealthSort | null>(loadHealthSort);
  const [speed, setSpeed] = useState<Record<string, EndpointLatencyResult>>({});
  const [testing, setTesting] = useState(false);

  const setSort = (key: HealthSortKey) => {
    const next = nextSort(sort, key);
    setSortState(next);
    saveHealthSort(next);
  };

  const appRows = useMemo(() => {
    const visible = settings?.visibleApps;
    return (data?.rows ?? []).filter(
      (row) =>
        (!visible || visible[row.appType as AppId] !== false) &&
        (appFilter === ALL || row.appType === appFilter),
    );
  }, [data, settings, appFilter]);

  const visibleRows = useMemo(
    () =>
      sortHealthRows(
        filterByState(appRows, stateFilters, dataUpdatedAt || Date.now()),
        sort,
      ),
    [appRows, stateFilters, dataUpdatedAt, sort],
  );

  const apps = useMemo(
    () => Array.from(new Set((data?.rows ?? []).map((r) => r.appType))),
    [data],
  );

  const sharedBudgets = useMemo(() => {
    const visible = settings?.visibleApps;
    return (data?.sharedBudgets ?? []).filter(
      (usage) =>
        usage.scope.kind !== "app" ||
        ((!visible || visible[usage.scope.app as AppId] !== false) &&
          (appFilter === ALL || usage.scope.app === appFilter)),
    );
  }, [data, settings, appFilter]);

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

  const copyCsv = useAppMutation({
    mutationFn: () =>
      systemApi.copyTextToClipboard(healthRowsToCsv(visibleRows)),
    onSuccess: () =>
      toast.success(
        t("healthDashboard.csvCopied", { count: visibleRows.length }),
      ),
    onError: (e) =>
      toast.error(
        t("healthDashboard.csvCopyFailed", { error: extractErrorMessage(e) }),
      ),
  });

  // CCS-1319: through the switch preview gate, like any other switch.
  const switchTo = useAppMutation({
    mutationFn: async (row: ProviderHealthRow) => {
      const app = row.appType as AppId;
      const proceed = await confirmSwitch(
        settings?.switchPreviewMode,
        app,
        row.providerId,
        row.providerName,
      );
      if (!proceed) return false;
      await providersApi.switch(row.providerId, app);
      return true;
    },
    onSuccess: async (switched, row) => {
      if (!switched) return;
      toast.success(
        t("healthDashboard.switched", {
          name: row.providerName,
          app: t(`apps.${row.appType}`),
        }),
      );
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.list(row.appType),
      });
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providerHealth.dashboard,
      });
    },
    onError: (e) =>
      toast.error(
        t("healthDashboard.switchFailed", { error: extractErrorMessage(e) }),
      ),
  });
  const { mutate: switchMutate, isPending: switching } = switchTo;

  const { mutate: resetMutate } = resetBreaker;
  const reset = useCallback(
    (row: ProviderHealthRow) =>
      resetMutate(
        { providerId: row.providerId, appType: row.appType },
        {
          onSuccess: () =>
            void queryClient.invalidateQueries({
              queryKey: queryKeys.providerHealth.dashboard,
            }),
        },
      ),
    [resetMutate, queryClient],
  );

  const toggleStateFilter = (filter: HealthStateFilter) =>
    setStateFilters((prev) => {
      const next = new Set(prev);
      if (next.has(filter)) next.delete(filter);
      else next.add(filter);
      return next;
    });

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
            onClick={() => copyCsv.mutate()}
            disabled={visibleRows.length === 0 || copyCsv.isPending}
          >
            <ClipboardCopy className="mr-1 h-4 w-4" />
            {t("healthDashboard.copyCsv")}
          </Button>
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

      <div
        role="group"
        aria-label={t("healthDashboard.filterState")}
        className="flex flex-wrap items-center gap-1.5"
      >
        {HEALTH_STATE_FILTERS.map((filter) => (
          <Button
            key={filter}
            size="sm"
            variant={stateFilters.has(filter) ? "secondary" : "ghost"}
            className="h-7 rounded-full px-3 text-xs"
            aria-pressed={stateFilters.has(filter)}
            onClick={() => toggleStateFilter(filter)}
          >
            {t(`healthDashboard.stateFilter.${filter}`)}
          </Button>
        ))}
      </div>

      {sharedBudgets.length > 0 && (
        <div
          role="group"
          aria-label={t("healthDashboard.sharedBudgets")}
          className="flex flex-wrap items-start gap-x-6 gap-y-2 rounded-lg border px-3 py-2"
          data-testid="health-shared-budgets"
        >
          <span className="text-xs font-medium" aria-hidden>
            {t("healthDashboard.sharedBudgets")}
          </span>
          {sharedBudgets.map((usage) => {
            const owner =
              usage.scope.kind === "app"
                ? t(`apps.${usage.scope.app}`)
                : t("routing.budget.global");
            return (
              <div
                key={`${usage.scope.kind === "app" ? usage.scope.app : usage.scope.kind}:${usage.period}`}
                className="flex flex-col gap-0.5"
              >
                <span className="text-xs text-muted-foreground">{owner}</span>
                <BudgetUsageLine usage={usage} owner={owner} />
              </div>
            );
          })}
        </div>
      )}

      {error ? (
        <div className="flex items-center gap-3" role="alert">
          <p className="text-sm text-destructive">
            {t("healthDashboard.loadFailed")}
          </p>
          <Button
            size="sm"
            variant="outline"
            disabled={isRefetching}
            onClick={() => void refetch()}
          >
            {t("healthDashboard.retry")}
          </Button>
        </div>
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
                <SortableHead
                  sortKey="latency"
                  label={t("healthDashboard.colLatency")}
                  sort={sort}
                  onSort={setSort}
                />
                <SortableHead
                  sortKey="ttft"
                  label={t("healthDashboard.colTtft")}
                  sort={sort}
                  onSort={setSort}
                />
                <SortableHead
                  sortKey="errorRate"
                  label={t("healthDashboard.colErrorRate")}
                  sort={sort}
                  onSort={setSort}
                />
                <TableHead>{t("healthDashboard.colBudget")}</TableHead>
                <TableHead>{t("healthDashboard.colTrend")}</TableHead>
                <TableHead className="text-right">
                  {t("healthDashboard.colEndpoint")}
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {visibleRows.map((row) => (
                <HealthRow
                  key={rowKey(row)}
                  row={row}
                  probe={row.baseUrl ? speed[row.baseUrl] : undefined}
                  fetchedAt={dataUpdatedAt}
                  onReset={reset}
                  onUse={switchMutate}
                  switching={switching}
                />
              ))}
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
