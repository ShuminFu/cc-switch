import { useTranslation } from "react-i18next";
import { TrendingUp } from "lucide-react";
import { useForecast } from "@/lib/query/usageControls";
import { cn } from "@/lib/utils";
import { fmtUsd } from "./format";

/** CO-02: month-end projection; hidden with fewer than 3 days of data. */
export function ForecastCard({ appType }: { appType?: string }) {
  const { t } = useTranslation();
  const { data: forecast } = useForecast(appType);
  if (!forecast) return null;

  const projected = forecast.weightedUsd;
  const budget = forecast.budgetUsd;
  const over = budget != null && projected > budget;

  return (
    <div
      className="rounded-xl border border-border/50 bg-card/40 p-4 space-y-2"
      data-testid="usage-forecast"
    >
      <div className="flex items-center gap-2 text-sm font-semibold">
        <TrendingUp className="h-4 w-4 text-blue-500" />
        {t("usage.forecast.title")}
      </div>
      <div className="flex flex-wrap gap-x-6 gap-y-1 text-sm">
        <span>
          {t("usage.forecast.spent", {
            amount: fmtUsd(forecast.spentUsd, 2),
            day: forecast.dayOfMonth,
            days: forecast.daysInMonth,
          })}
        </span>
        <span className="font-medium">
          {t("usage.forecast.weighted", { amount: fmtUsd(projected, 2) })}
        </span>
        <span className="text-muted-foreground">
          {t("usage.forecast.linear", {
            amount: fmtUsd(forecast.linearUsd, 2),
          })}
        </span>
      </div>
      {budget != null && (
        <div
          className={cn(
            "text-xs",
            over ? "text-red-500" : "text-emerald-600 dark:text-emerald-400",
          )}
        >
          {over
            ? t("usage.forecast.overBudget", {
                budget: fmtUsd(budget, 2),
                amount: fmtUsd(projected - budget, 2),
              })
            : t("usage.forecast.underBudget", {
                budget: fmtUsd(budget, 2),
                amount: fmtUsd(budget - projected, 2),
              })}
        </div>
      )}
    </div>
  );
}
