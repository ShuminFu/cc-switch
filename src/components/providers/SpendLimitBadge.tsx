import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { useProviderLimits } from "@/lib/query/usage";

interface SpendLimitBadgeProps {
  providerId: string;
  appType: string;
  className?: string;
}

/**
 * FEAT-11: shown when a provider reached its daily or monthly spend limit
 * (the proxy then skips it, or refuses requests with a 429). Render it only
 * for providers that have a limit configured.
 */
export function SpendLimitBadge({
  providerId,
  appType,
  className,
}: SpendLimitBadgeProps) {
  const { t } = useTranslation();
  const { data } = useProviderLimits(providerId, appType);
  if (!data || (!data.dailyExceeded && !data.monthlyExceeded)) {
    return null;
  }
  const tooltip = data.dailyExceeded
    ? t("provider.spendLimit.dailyTooltip", {
        usage: Number(data.dailyUsage).toFixed(2),
        limit: data.dailyLimit,
      })
    : t("provider.spendLimit.monthlyTooltip", {
        usage: Number(data.monthlyUsage).toFixed(2),
        limit: data.monthlyLimit,
      });
  return (
    <span
      className={cn(
        "inline-flex items-center rounded-md bg-red-100 px-1.5 py-0.5 text-[11px] font-semibold text-red-700 dark:bg-red-900/40 dark:text-red-300",
        className,
      )}
      title={tooltip}
      role="status"
    >
      {t("provider.spendLimit.reached")}
    </span>
  );
}
