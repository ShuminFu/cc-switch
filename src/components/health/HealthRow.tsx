/**
 * One row of the provider health dashboard (CCS-728) and its cells.
 * Countdowns are leaf components with their own timer (CCS-1036).
 */
import { memo, useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ArrowRightLeft, RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Meter } from "@/components/ui/meter";
import { TableCell, TableRow } from "@/components/ui/table";
import { intlLocale } from "@/i18n/languages";
import { cn } from "@/lib/utils";
import type { EndpointLatencyResult } from "@/lib/api/vscode";
import type {
  DashboardBreakerState,
  ProviderHealthRow,
  RowBudget,
} from "@/lib/api/health";
import type { BudgetUsage } from "@/types/routing";
import { HealthSparkline } from "./HealthSparkline";

const STATE_STYLES: Record<DashboardBreakerState, string> = {
  closed:
    "border-emerald-300/70 bg-emerald-50 text-emerald-700 dark:border-emerald-500/40 dark:bg-emerald-950/40 dark:text-emerald-300",
  open: "border-red-300/70 bg-red-50 text-red-700 dark:border-red-500/40 dark:bg-red-950/40 dark:text-red-300",
  half_open:
    "border-amber-300/70 bg-amber-50 text-amber-700 dark:border-amber-500/40 dark:bg-amber-950/40 dark:text-amber-300",
  unknown: "border-border bg-muted text-muted-foreground",
};

export function formatMs(value: number | null | undefined): string {
  if (value === null || value === undefined) return "—";
  return value >= 1000 ? `${(value / 1000).toFixed(1)} s` : `${value} ms`;
}

export function formatRate(value: number | null | undefined): string {
  if (value === null || value === undefined) return "—";
  return `${(value * 100).toFixed(value > 0 && value < 0.01 ? 1 : 0)}%`;
}

/** `45 s`, `4 m 05 s`, `2 h 10 m`. */
export function formatDuration(totalSecs: number): string {
  const secs = Math.max(0, Math.round(totalSecs));
  if (secs < 60) return `${secs} s`;
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  return h > 0
    ? `${h} h ${String(m).padStart(2, "0")} m`
    : `${m} m ${String(s).padStart(2, "0")} s`;
}

/** Reset time: the clock time today, date and time otherwise. */
export function formatResetTime(
  epochMs: number,
  now: number,
  locale?: string,
): string {
  const at = new Date(epochMs);
  const sameDay = at.toDateString() === new Date(now).toDateString();
  return sameDay
    ? at.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })
    : at.toLocaleString(locale, {
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      });
}

const formatUsd = (value: number) => `$${value.toFixed(2)}`;

const usageBarColor = (usage: BudgetUsage) =>
  usage.percent >= 100
    ? "bg-red-500"
    : usage.percent >= 80
      ? "bg-amber-500"
      : "bg-emerald-500";

/**
 * Re-renders itself (and nothing else) every second until `untilMs`
 * (CCS-1036); `children` gets the seconds left.
 */
export function Countdown({
  untilMs,
  children,
}: {
  untilMs: number;
  children: (secondsLeft: number, now: number) => ReactNode;
}) {
  const [now, setNow] = useState(() => Date.now());
  const left = Math.max(0, Math.ceil((untilMs - now) / 1000));
  const running = left > 0;
  useEffect(() => {
    setNow(Date.now());
    if (!running) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [untilMs, running]);
  return <>{children(left, now)}</>;
}

export function BudgetUsageLine({
  usage,
  owner,
}: {
  usage: BudgetUsage;
  /** Whose budget it is, for the meter's accessible name. */
  owner: string;
}) {
  const { t } = useTranslation();
  const period = t(`routing.budget.period.${usage.period}`);
  return (
    <div className="flex min-w-[8rem] flex-col gap-0.5">
      <div className="flex items-center justify-between gap-2 text-xs tabular-nums">
        <span className="text-muted-foreground">{period}</span>
        <span className={cn(usage.percent >= 100 && "text-destructive")}>
          {formatUsd(usage.spentUsd)}
          <span className="text-muted-foreground">
            {" / "}
            {formatUsd(usage.limitUsd)}
          </span>
        </span>
      </div>
      <Meter
        value={usage.percent}
        label={t("healthDashboard.budgetMeter", { period, name: owner })}
        indicatorClassName={usageBarColor(usage)}
      />
    </div>
  );
}

function BudgetCell({
  budget,
  owner,
}: {
  budget: RowBudget | null;
  owner: string;
}) {
  const { t } = useTranslation();
  if (!budget || budget.usage.length === 0) {
    return <span className="text-muted-foreground">—</span>;
  }
  const exhausted = budget.usage.some((u) => u.spentUsd >= u.limitUsd);
  return (
    <div className="flex flex-col gap-1">
      {budget.usage.map((usage) => (
        <BudgetUsageLine key={usage.period} usage={usage} owner={owner} />
      ))}
      {exhausted && (
        <span className="text-xs text-destructive">
          {t("healthDashboard.overBudget", {
            action: t(`routing.budget.action.${budget.action}`),
          })}
        </span>
      )}
    </div>
  );
}

export const rowKey = (row: ProviderHealthRow) =>
  `${row.appType}:${row.providerId}`;

/**
 * One table row. Memoized: a row re-renders only when its data, its probe
 * result or the fetch time changes, never on a countdown tick (CCS-1036).
 */
export const HealthRow = memo(function HealthRow({
  row,
  probe,
  fetchedAt,
  onReset,
  onUse,
  switching,
}: {
  row: ProviderHealthRow;
  probe: EndpointLatencyResult | undefined;
  /** When the dashboard was fetched; `nextRetryInSecs` counts from it. */
  fetchedAt: number;
  onReset: (row: ProviderHealthRow) => void;
  /** Switches the row's app to this provider (CCS-1319). */
  onUse: (row: ProviderHealthRow) => void;
  switching: boolean;
}) {
  const { t, i18n } = useTranslation();
  const appName = t(`apps.${row.appType}`);
  return (
    <TableRow data-testid={`health-row-${rowKey(row)}`}>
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
      <TableCell className="text-muted-foreground">{appName}</TableCell>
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
          {row.state === "open" && row.nextRetryInSecs !== null && (
            <Countdown untilMs={fetchedAt + row.nextRetryInSecs * 1000}>
              {(seconds) => (
                <span
                  className="text-muted-foreground"
                  data-testid={`health-retry-${rowKey(row)}`}
                >
                  {t("proxy.circuitState.retryIn", { seconds })}
                </span>
              )}
            </Countdown>
          )}
          {row.state !== "unknown" && row.state !== "closed" && (
            <Button
              variant="ghost"
              size="icon"
              className="h-6 w-6"
              title={t("healthDashboard.resetFor", {
                name: row.providerName,
                app: appName,
              })}
              aria-label={t("healthDashboard.resetFor", {
                name: row.providerName,
                app: appName,
              })}
              onClick={() => onReset(row)}
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </Button>
          )}
          {row.cooldown && (
            <Countdown untilMs={row.cooldown.untilEpochMs}>
              {(left) =>
                left > 0 &&
                row.cooldown && (
                  <span
                    className="rounded-full border border-orange-300/70 bg-orange-50 px-2 py-0.5 text-orange-700 dark:border-orange-500/40 dark:bg-orange-950/40 dark:text-orange-300"
                    title={t("healthDashboard.cooldownTitle", {
                      source: row.cooldown.source,
                    })}
                    data-testid={`health-cooldown-${rowKey(row)}`}
                  >
                    {t("healthDashboard.cooldown", {
                      remaining: formatDuration(left),
                    })}
                  </span>
                )
              }
            </Countdown>
          )}
          {row.quotaDemotion && (
            <Countdown untilMs={row.quotaDemotion.untilEpochMs}>
              {(left, now) =>
                left > 0 &&
                row.quotaDemotion && (
                  <span
                    className="rounded-full border border-violet-300/70 bg-violet-50 px-2 py-0.5 text-violet-700 dark:border-violet-500/40 dark:bg-violet-950/40 dark:text-violet-300"
                    title={t("healthDashboard.quotaDemotedTitle", {
                      source: row.quotaDemotion.source,
                    })}
                    data-testid={`health-quota-${rowKey(row)}`}
                  >
                    {t("healthDashboard.quotaDemoted", {
                      time: formatResetTime(
                        row.quotaDemotion.untilEpochMs,
                        now,
                        intlLocale(i18n.language),
                      ),
                    })}
                  </span>
                )
              }
            </Countdown>
          )}
          {!row.isCurrent && (
            <Button
              variant="ghost"
              size="icon"
              className="h-6 w-6"
              disabled={switching}
              title={t("healthDashboard.useProviderFor", {
                name: row.providerName,
                app: appName,
              })}
              aria-label={t("healthDashboard.useProviderFor", {
                name: row.providerName,
                app: appName,
              })}
              onClick={() => onUse(row)}
            >
              <ArrowRightLeft className="h-3.5 w-3.5" />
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
      <TableCell data-testid={`health-budget-${rowKey(row)}`}>
        <BudgetCell budget={row.budget} owner={row.providerName} />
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
          <span className="text-destructive" title={probe.error ?? undefined}>
            {t("healthDashboard.unreachable")}
          </span>
        )}
      </TableCell>
    </TableRow>
  );
});
