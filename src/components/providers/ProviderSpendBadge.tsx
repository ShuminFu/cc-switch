import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { cn } from "@/lib/utils";
import { useProviderLimits } from "@/lib/query/usage";
import {
  formatSpendUsd,
  parseSpendLimit,
  summarizeSpendLimit,
  type SpendLimitLevel,
} from "@/utils/spendLimit";

const LEVEL_CLASSES: Record<SpendLimitLevel, string> = {
  ok: "bg-slate-100 text-slate-700 dark:bg-slate-800/60 dark:text-slate-300",
  warn: "bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300",
  exceeded: "bg-red-100 text-red-700 dark:bg-red-900/40 dark:text-red-300",
};

interface ProviderSpendBadgeProps {
  provider: Provider;
  appId: AppId;
  isProxyRunning: boolean;
}

/**
 * Spend against the provider's daily/monthly limits (informational only).
 *
 * Render it only for providers that have a limit: it queries
 * `check_provider_limits`, refreshing every 60 s while the proxy runs.
 */
export function ProviderSpendBadge({
  provider,
  appId,
  isProxyRunning,
}: ProviderSpendBadgeProps) {
  const { t } = useTranslation();
  const meta = provider.meta ?? {};
  const { data: status, refetch } = useProviderLimits(provider.id, appId, {
    refetchInterval: isProxyRunning ? 60_000 : false,
  });

  // The exceeded flags are computed by the backend against the stored limits.
  // Re-check when the limits are edited, or the colour would keep the old
  // verdict until the next refresh (never, while the proxy is stopped).
  const limitsSignature = `${meta.limitDailyUsd ?? ""}\n${meta.limitMonthlyUsd ?? ""}`;
  const checkedSignature = useRef(limitsSignature);
  useEffect(() => {
    if (checkedSignature.current === limitsSignature) return;
    checkedSignature.current = limitsSignature;
    void refetch();
  }, [limitsSignature, refetch]);

  if (!status) return null;
  const summary = summarizeSpendLimit(status, meta);
  if (!summary) return null;

  const used = formatSpendUsd(summary.used);
  const text =
    summary.period === "day"
      ? t("providerAdvanced.spendBadgeDay", {
          used,
          limit: summary.limitText,
          defaultValue: "${{used}} / ${{limit}} today",
        })
      : t("providerAdvanced.spendBadgeMonth", {
          used,
          limit: summary.limitText,
          defaultValue: "${{used}} / ${{limit}} this month",
        });

  const periodLine = (
    period: "day" | "month",
    usage: string,
    limitValue: string | undefined,
  ) => {
    const periodUsed = formatSpendUsd(Number(usage) || 0);
    const hasLimit = parseSpendLimit(limitValue) !== null;
    if (period === "day") {
      return hasLimit
        ? t("providerAdvanced.spendTitleDay", {
            used: periodUsed,
            limit: limitValue?.trim(),
            defaultValue: "Today: ${{used}} / ${{limit}}",
          })
        : t("providerAdvanced.spendTitleDayNoLimit", {
            used: periodUsed,
            defaultValue: "Today: ${{used}} (no limit)",
          });
    }
    return hasLimit
      ? t("providerAdvanced.spendTitleMonth", {
          used: periodUsed,
          limit: limitValue?.trim(),
          defaultValue: "This month: ${{used}} / ${{limit}}",
        })
      : t("providerAdvanced.spendTitleMonthNoLimit", {
          used: periodUsed,
          defaultValue: "This month: ${{used}} (no limit)",
        });
  };

  const title = [
    periodLine("day", status.dailyUsage, meta.limitDailyUsd),
    periodLine("month", status.monthlyUsage, meta.limitMonthlyUsd),
    t("providerAdvanced.spendLimitsScope", {
      defaultValue:
        "Informational only: counts requests routed through the local proxy on this device. Requests are not blocked.",
    }),
  ].join("\n");

  return (
    <span
      data-testid="provider-spend-badge"
      data-level={summary.level}
      title={title}
      className={cn(
        "inline-flex items-center rounded-md px-1.5 py-0.5 text-[10px] font-semibold tabular-nums",
        LEVEL_CLASSES[summary.level],
      )}
    >
      {text}
    </span>
  );
}
