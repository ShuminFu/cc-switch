import { useTranslation } from "react-i18next";
import { TrendingUp } from "lucide-react";
import { useMonthForecast } from "@/lib/query/usageInsights";
import { useMoneyFormatter } from "./useMoneyFormatter";

interface MonthForecastProps {
  appType?: string;
  providerName?: string;
  model?: string;
  refreshIntervalMs: number;
}

/**
 * Month-to-date spend next to the month-end projection (USE-F3). Independent
 * of the dashboard range: it always covers the current calendar month.
 */
export function MonthForecastStat({
  appType,
  providerName,
  model,
  refreshIntervalMs,
}: MonthForecastProps) {
  const { t } = useTranslation();
  const money = useMoneyFormatter();
  const { data } = useMonthForecast(
    { appType, providerName, model },
    { refetchInterval: refreshIntervalMs > 0 ? refreshIntervalMs : false },
  );
  if (!data) return null;

  const basis =
    data.basisDays > 0
      ? t("usageInsights.forecast.basis", {
          days: data.basisDays,
          rate: money(data.dailyRunRateUsd, 2),
        })
      : t("usageInsights.forecast.basisToday");
  const tooltip = [
    basis,
    data.weekdayAdjusted ? t("usageInsights.forecast.weekdayAdjusted") : null,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div className="flex flex-col" title={tooltip} data-testid="month-forecast">
      <span className="text-[10px] text-muted-foreground uppercase tracking-wider font-medium">
        {t("usageInsights.forecast.monthToDate")}
      </span>
      <span className="font-semibold text-sm tabular-nums">
        {money(data.monthToDateUsd, 2)}
      </span>
      <span className="flex items-center gap-1 text-[10px] text-muted-foreground tabular-nums">
        <TrendingUp className="h-3 w-3 text-sky-500" />
        {t("usageInsights.forecast.projected", {
          amount: money(data.forecastUsd, 2),
        })}
      </span>
    </div>
  );
}
