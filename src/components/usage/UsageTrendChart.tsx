import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AreaChart,
  Area,
  XAxis,
  YAxis,
  CartesianGrid,
  Tooltip,
  ResponsiveContainer,
  Legend,
} from "recharts";
import { useUsageTrends } from "@/lib/query/usage";
import { BarChart3, Loader2, Table2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  fmtInt,
  fmtUsd,
  fmtUsdTick,
  getLocaleFromLanguage,
  parseFiniteNumber,
} from "./format";
import { resolveUsageRange } from "@/lib/usageRange";
import type { UsageRangeSelection } from "@/types/usage";
import { QueryError, hasBlockingError } from "@/components/common/QueryState";

// Subset of the props recharts injects into a custom `<Tooltip content>`.
interface TrendTooltipEntry {
  color?: string;
  name?: string | number;
  dataKey?: string | number;
  value?: unknown;
}

interface TrendTooltipProps {
  active?: boolean;
  payload?: TrendTooltipEntry[];
  label?: string | number;
}

interface TrendPoint {
  rawDate: string;
  label: string;
  inputTokens: number;
  outputTokens: number;
  cacheCreationTokens: number;
  cacheReadTokens: number;
  cost: number | null;
}

// Declared at module level (A11Y-04): a component defined inside render is a
// new type every render, so recharts remounts the tooltip on each update.
function TrendTooltip({
  active,
  payload,
  label,
  locale,
}: TrendTooltipProps & { locale: string }) {
  if (!active || !payload || payload.length === 0) return null;
  return (
    <div className="rounded-lg border bg-background/95 p-3 shadow-lg backdrop-blur-md">
      <p className="mb-2 font-medium">{label}</p>
      {payload.map((entry, index) => (
        <div
          key={index}
          className="flex items-center gap-2 text-sm"
          style={{ color: entry.color }}
        >
          <div
            className="h-2 w-2 rounded-full"
            style={{ backgroundColor: entry.color }}
          />
          <span className="font-medium">{entry.name}:</span>
          <span>
            {entry.dataKey === "cost"
              ? fmtUsd(entry.value, 6)
              : fmtInt(entry.value, locale)}
          </span>
        </div>
      ))}
    </div>
  );
}

/** Text alternative to the chart: the same points as a table (A11Y-04). */
function TrendTable({ data, locale }: { data: TrendPoint[]; locale: string }) {
  const { t } = useTranslation();
  return (
    <div className="max-h-[350px] overflow-auto">
      <table className="w-full text-sm">
        <caption className="sr-only">{t("usage.trends")}</caption>
        <thead className="sticky top-0 bg-card text-left text-xs text-muted-foreground">
          <tr>
            <th scope="col" className="py-2 pr-3 font-medium">
              {t("usage.time")}
            </th>
            <th scope="col" className="py-2 pr-3 text-right font-medium">
              {t("usage.inputTokens")}
            </th>
            <th scope="col" className="py-2 pr-3 text-right font-medium">
              {t("usage.outputTokens")}
            </th>
            <th scope="col" className="py-2 pr-3 text-right font-medium">
              {t("usage.cacheCreationTokens")}
            </th>
            <th scope="col" className="py-2 pr-3 text-right font-medium">
              {t("usage.cacheReadTokens")}
            </th>
            <th scope="col" className="py-2 text-right font-medium">
              {t("usage.cost")}
            </th>
          </tr>
        </thead>
        <tbody>
          {data.map((point) => (
            <tr key={point.rawDate} className="border-t border-border/50">
              <th scope="row" className="py-1.5 pr-3 text-left font-normal">
                {point.label}
              </th>
              <td className="py-1.5 pr-3 text-right tabular-nums">
                {fmtInt(point.inputTokens, locale)}
              </td>
              <td className="py-1.5 pr-3 text-right tabular-nums">
                {fmtInt(point.outputTokens, locale)}
              </td>
              <td className="py-1.5 pr-3 text-right tabular-nums">
                {fmtInt(point.cacheCreationTokens, locale)}
              </td>
              <td className="py-1.5 pr-3 text-right tabular-nums">
                {fmtInt(point.cacheReadTokens, locale)}
              </td>
              <td className="py-1.5 text-right tabular-nums">
                {fmtUsd(point.cost, 4)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

interface UsageTrendChartProps {
  range: UsageRangeSelection;
  rangeLabel: string;
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
}

export function UsageTrendChart({
  range,
  rangeLabel,
  appType,
  providerName,
  model,
  refreshIntervalMs,
}: UsageTrendChartProps) {
  const { t, i18n } = useTranslation();
  const [asTable, setAsTable] = useState(false);
  const { startDate, endDate } = resolveUsageRange(range);
  const trendsQuery = useUsageTrends(
    range,
    { appType, providerName, model },
    {
      refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
    },
  );
  const { data: trends, isLoading } = trendsQuery;

  if (hasBlockingError(trendsQuery)) {
    return (
      <div className="flex h-[350px] items-center justify-center rounded-xl bg-card/40 border border-border/50">
        <QueryError error={trendsQuery.error} onRetry={trendsQuery.refetch} />
      </div>
    );
  }

  if (isLoading) {
    return (
      <div className="flex h-[350px] items-center justify-center rounded-xl bg-card/40 border border-border/50">
        <Loader2 className="h-8 w-8 animate-spin text-muted-foreground/70" />
      </div>
    );
  }

  const durationSeconds = Math.max(endDate - startDate, 0);
  const isHourly = durationSeconds <= 24 * 60 * 60;
  const language = i18n.resolvedLanguage || i18n.language || "en";
  const dateLocale = getLocaleFromLanguage(language);
  const chartData: TrendPoint[] =
    trends?.map((stat) => {
      const pointDate = new Date(stat.date);
      const cost = parseFiniteNumber(stat.totalCost);
      return {
        rawDate: stat.date,
        label: isHourly
          ? pointDate.toLocaleString(dateLocale, {
              month: "2-digit",
              day: "2-digit",
              hour: "2-digit",
              minute: "2-digit",
            })
          : pointDate.toLocaleDateString(dateLocale, {
              month: "2-digit",
              day: "2-digit",
            }),
        inputTokens: stat.totalInputTokens,
        outputTokens: stat.totalOutputTokens,
        cacheCreationTokens: stat.totalCacheCreationTokens,
        cacheReadTokens: stat.totalCacheReadTokens,
        cost: cost ?? null,
      };
    }) || [];

  const displayData = chartData;

  return (
    <div className="rounded-xl border border-border/50 bg-card/40 p-6 backdrop-blur-xs">
      <div className="mb-6 flex items-center justify-between">
        <h3 className="text-lg font-semibold">{t("usage.trends")}</h3>
        <div className="flex items-center gap-3">
          <p className="text-sm text-muted-foreground">{rangeLabel}</p>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-7 gap-1 text-xs"
            aria-pressed={asTable}
            onClick={() => setAsTable((v) => !v)}
          >
            {asTable ? (
              <BarChart3 className="h-3.5 w-3.5" />
            ) : (
              <Table2 className="h-3.5 w-3.5" />
            )}
            {asTable ? t("usage.viewAsChart") : t("usage.viewAsTable")}
          </Button>
        </div>
      </div>

      {asTable ? (
        <TrendTable data={displayData} locale={dateLocale} />
      ) : (
        <div
          className="h-[350px] w-full"
          role="img"
          aria-label={t("usage.trendsChartSummary", {
            count: displayData.length,
            range: rangeLabel,
          })}
        >
          <ResponsiveContainer width="100%" height="100%">
            <AreaChart
              data={displayData}
              margin={{ top: 10, right: 10, left: 0, bottom: 0 }}
            >
              <defs>
                <linearGradient id="colorInput" x1="0" y1="0" x2="0" y2="1">
                  <stop offset="5%" stopColor="#3b82f6" stopOpacity={0.2} />
                  <stop offset="95%" stopColor="#3b82f6" stopOpacity={0} />
                </linearGradient>
                <linearGradient id="colorOutput" x1="0" y1="0" x2="0" y2="1">
                  <stop offset="5%" stopColor="#22c55e" stopOpacity={0.2} />
                  <stop offset="95%" stopColor="#22c55e" stopOpacity={0} />
                </linearGradient>
                <linearGradient
                  id="colorCacheCreation"
                  x1="0"
                  y1="0"
                  x2="0"
                  y2="1"
                >
                  <stop offset="5%" stopColor="#f97316" stopOpacity={0.2} />
                  <stop offset="95%" stopColor="#f97316" stopOpacity={0} />
                </linearGradient>
                <linearGradient id="colorCacheRead" x1="0" y1="0" x2="0" y2="1">
                  <stop offset="5%" stopColor="#a855f7" stopOpacity={0.2} />
                  <stop offset="95%" stopColor="#a855f7" stopOpacity={0} />
                </linearGradient>
              </defs>
              <CartesianGrid
                strokeDasharray="3 3"
                vertical={false}
                stroke="hsl(var(--border))"
                opacity={0.4}
              />
              <XAxis
                dataKey="label"
                axisLine={false}
                tickLine={false}
                tick={{ fill: "hsl(var(--muted-foreground))", fontSize: 12 }}
                dy={10}
              />
              <YAxis
                yAxisId="tokens"
                axisLine={false}
                tickLine={false}
                tick={{ fill: "hsl(var(--muted-foreground))", fontSize: 12 }}
                tickFormatter={(value) => `${(value / 1000).toFixed(0)}k`}
              />
              <YAxis
                yAxisId="cost"
                orientation="right"
                axisLine={false}
                tickLine={false}
                tick={{ fill: "hsl(var(--muted-foreground))", fontSize: 12 }}
                tickFormatter={(value: number) => fmtUsdTick(value, dateLocale)}
              />
              <Tooltip content={<TrendTooltip locale={dateLocale} />} />
              <Legend />
              <Area
                yAxisId="tokens"
                type="monotone"
                dataKey="inputTokens"
                name={t("usage.inputTokens")}
                stroke="#3b82f6"
                fillOpacity={1}
                fill="url(#colorInput)"
                strokeWidth={2}
              />
              <Area
                yAxisId="tokens"
                type="monotone"
                dataKey="outputTokens"
                name={t("usage.outputTokens")}
                stroke="#22c55e"
                fillOpacity={1}
                fill="url(#colorOutput)"
                strokeWidth={2}
              />
              <Area
                yAxisId="tokens"
                type="monotone"
                dataKey="cacheCreationTokens"
                name={t("usage.cacheCreationTokens")}
                stroke="#f97316"
                fillOpacity={1}
                fill="url(#colorCacheCreation)"
                strokeWidth={2}
              />
              <Area
                yAxisId="tokens"
                type="monotone"
                dataKey="cacheReadTokens"
                name={t("usage.cacheReadTokens")}
                stroke="#a855f7"
                fillOpacity={1}
                fill="url(#colorCacheRead)"
                strokeWidth={2}
              />
              <Area
                yAxisId="cost"
                type="monotone"
                dataKey="cost"
                name={t("usage.cost")}
                stroke="#f43f5e"
                fill="none"
                strokeWidth={2}
                strokeDasharray="4 4"
              />
            </AreaChart>
          </ResponsiveContainer>
        </div>
      )}
    </div>
  );
}
