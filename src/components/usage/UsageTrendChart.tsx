import { useTranslation } from "react-i18next";
import { QueryState } from "@/components/common/QueryState";
import {
  AreaChart,
  Area,
  XAxis,
  YAxis,
  CartesianGrid,
  Tooltip,
  ResponsiveContainer,
  Legend,
  ReferenceArea,
} from "recharts";
import { useUsageTrends } from "@/lib/query/usage";
import { fmtInt, getLocaleFromLanguage, parseFiniteNumber } from "./format";
import { resolveUsageRange } from "@/lib/usageRange";
import { useDisplayCurrency, useMoneyFormatter } from "./useMoneyFormatter";
import { useQuotaWindows } from "@/lib/query/usageInsights";
import { quotaBandsForChart } from "./quotaBands";
import type { UsageRangeSelection } from "@/types/usage";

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
  const money = useMoneyFormatter();
  const displayCurrency = useDisplayCurrency();
  const { startDate, endDate } = resolveUsageRange(range);
  const {
    data: trends,
    isLoading,
    isError,
    error,
    refetch,
  } = useUsageTrends(
    range,
    { appType, providerName, model },
    {
      refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
    },
  );

  // 套餐额度窗口叠加（USE-F7）：只读应用已缓存的额度快照，不触发供应商请求
  const { data: quotaWindows } = useQuotaWindows(appType, {
    refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false,
  });

  if (isLoading || isError) {
    return (
      <QueryState
        isLoading={isLoading}
        isError={isError}
        error={error}
        onRetry={() => void refetch()}
        className="h-[350px]"
      >
        {null}
      </QueryState>
    );
  }

  const durationSeconds = Math.max(endDate - startDate, 0);
  const isHourly = durationSeconds <= 24 * 60 * 60;
  const language = i18n.resolvedLanguage || i18n.language || "en";
  const dateLocale = getLocaleFromLanguage(language);
  const chartData =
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
        hour: pointDate.getHours(),
        ts: Math.floor(pointDate.getTime() / 1000),
        inputTokens: stat.totalInputTokens,
        outputTokens: stat.totalOutputTokens,
        cacheCreationTokens: stat.totalCacheCreationTokens,
        cacheReadTokens: stat.totalCacheReadTokens,
        // 换算为显示货币（USE-F5），坐标轴刻度与提示都以该货币为单位
        cost: cost == null ? null : displayCurrency.convert(cost),
      };
    }) || [];

  const displayData = chartData;
  const quotaBands = quotaBandsForChart(
    chartData,
    quotaWindows ?? [],
    isHourly ? 60 * 60 : 24 * 60 * 60,
  );
  const quotaLabel = (tier: string) =>
    t(`usageInsights.quota.tiers.${tier}`, tier.replace(/_/g, " "));

  const CustomTooltip = ({
    active,
    payload,
    label,
  }: {
    active?: boolean;
    payload?: Array<{
      color?: string;
      name?: string;
      dataKey?: string | number;
      value?: number;
    }>;
    label?: string;
  }) => {
    if (active && payload && payload.length) {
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
                  ? typeof entry.value === "number"
                    ? displayCurrency.format(entry.value, 6)
                    : "--"
                  : fmtInt(entry.value, dateLocale)}
              </span>
            </div>
          ))}
        </div>
      );
    }
    return null;
  };

  return (
    <div className="rounded-xl border border-border/50 bg-card/40 p-6 backdrop-blur-sm">
      <div className="mb-6 flex items-center justify-between">
        <h3 className="text-lg font-semibold">
          {t("usage.trends", "使用趋势")}
        </h3>
        <p className="text-sm text-muted-foreground">{rangeLabel}</p>
      </div>

      <div className="h-[350px] w-full">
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
              tickFormatter={(value: number) =>
                displayCurrency.format(value, Number.isInteger(value) ? 0 : 2)
              }
            />
            {quotaBands.map((band) => (
              <ReferenceArea
                key={band.key}
                yAxisId="tokens"
                x1={band.x1}
                x2={band.x2}
                fill={band.window.current ? "#0ea5e9" : "#94a3b8"}
                fillOpacity={band.window.current ? 0.12 : 0.06}
                strokeOpacity={0}
                ifOverflow="extendDomain"
                label={
                  band.window.current
                    ? {
                        value: `${quotaLabel(band.window.tier)} ${Math.round(
                          band.window.utilization ?? 0,
                        )}%`,
                        position: "insideTopLeft",
                        fontSize: 10,
                        fill: "hsl(var(--muted-foreground))",
                      }
                    : undefined
                }
              />
            ))}
            <Tooltip content={<CustomTooltip />} />
            <Legend />
            <Area
              yAxisId="tokens"
              type="monotone"
              dataKey="inputTokens"
              name={t("usage.inputTokens", "输入 Tokens")}
              stroke="#3b82f6"
              fillOpacity={1}
              fill="url(#colorInput)"
              strokeWidth={2}
            />
            <Area
              yAxisId="tokens"
              type="monotone"
              dataKey="outputTokens"
              name={t("usage.outputTokens", "输出 Tokens")}
              stroke="#22c55e"
              fillOpacity={1}
              fill="url(#colorOutput)"
              strokeWidth={2}
            />
            <Area
              yAxisId="tokens"
              type="monotone"
              dataKey="cacheCreationTokens"
              name={t("usage.cacheCreationTokens", "缓存创建")}
              stroke="#f97316"
              fillOpacity={1}
              fill="url(#colorCacheCreation)"
              strokeWidth={2}
            />
            <Area
              yAxisId="tokens"
              type="monotone"
              dataKey="cacheReadTokens"
              name={t("usage.cacheReadTokens", "缓存命中")}
              stroke="#a855f7"
              fillOpacity={1}
              fill="url(#colorCacheRead)"
              strokeWidth={2}
            />
            <Area
              yAxisId="cost"
              type="monotone"
              dataKey="cost"
              name={t("usage.cost", "成本")}
              stroke="#f43f5e"
              fill="none"
              strokeWidth={2}
              strokeDasharray="4 4"
            />
          </AreaChart>
        </ResponsiveContainer>
      </div>
      {quotaBands.some((b) => b.window.current) && (
        <div
          className="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-muted-foreground"
          data-testid="quota-overlay-legend"
        >
          {quotaBands
            .filter((b) => b.window.current)
            .map((b) => (
              <span key={b.key} className="flex items-center gap-1.5">
                <span className="inline-block h-2 w-3 rounded-sm bg-sky-500/30" />
                {t("usageInsights.quota.legend", {
                  app: t(
                    `usage.appFilter.${b.window.appType}`,
                    b.window.appType,
                  ),
                  tier: quotaLabel(b.window.tier),
                  percent: Math.round(b.window.utilization ?? 0),
                  spend: money(b.window.spendUsd, 2),
                })}
              </span>
            ))}
        </div>
      )}
    </div>
  );
}
