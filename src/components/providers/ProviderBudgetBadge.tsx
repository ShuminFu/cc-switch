import { useTranslation } from "react-i18next";
import { Wallet } from "lucide-react";
import { useProviderLimits } from "@/lib/query/usage";
import { cn } from "@/lib/utils";

/**
 * Spend vs. limit badge for providers that have a daily/monthly budget (FEAT-01).
 * Renders nothing when no limit is configured.
 */
export function ProviderBudgetBadge({
  providerId,
  appId,
}: {
  providerId: string;
  appId: string;
}) {
  const { t } = useTranslation();
  const { data } = useProviderLimits(providerId, appId);
  if (!data || (!data.dailyLimit && !data.monthlyLimit)) return null;

  const useDaily = !!data.dailyLimit;
  const usage = Number(useDaily ? data.dailyUsage : data.monthlyUsage) || 0;
  const limit = Number(useDaily ? data.dailyLimit : data.monthlyLimit) || 0;
  const exceeded = useDaily ? data.dailyExceeded : data.monthlyExceeded;
  const ratio = limit > 0 ? usage / limit : 0;
  const period = useDaily
    ? t("providerAdvanced.budget.today")
    : t("providerAdvanced.budget.thisMonth");

  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-xs",
        exceeded
          ? "bg-red-500/10 text-red-600 dark:text-red-400"
          : ratio >= 0.8
            ? "bg-amber-500/10 text-amber-600 dark:text-amber-400"
            : "bg-muted text-muted-foreground",
      )}
      title={t("providerAdvanced.budget.badgeTitle", {
        usage: usage.toFixed(2),
        limit: limit.toFixed(2),
        period,
      })}
    >
      <Wallet className="h-3 w-3" aria-hidden />${usage.toFixed(2)} / $
      {limit.toFixed(2)}
    </span>
  );
}
