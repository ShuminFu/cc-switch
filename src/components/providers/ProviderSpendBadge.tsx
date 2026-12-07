import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import type { ProviderSpendStatus } from "@/types/usage";
import {
  fmtUsd,
  getLocaleFromLanguage,
  getResolvedLang,
  parseFiniteNumber,
} from "@/components/usage/format";

/** 用量达到任一限额的该比例时提前用琥珀色提醒。 */
const WARNING_RATIO = 0.8;

type SpendLevel = "plain" | "warning" | "exceeded";

const LEVEL_CLASSES: Record<SpendLevel, string> = {
  plain: "bg-muted text-muted-foreground",
  warning: "bg-amber-500/10 text-amber-600 dark:text-amber-400",
  exceeded: "bg-red-500/10 text-red-600 dark:text-red-400",
};

interface ProviderSpendBadgeProps {
  spend?: ProviderSpendStatus;
  className?: string;
}

/**
 * 供应商卡片上的本地花费：今日 / 本月成本（来自代理请求日志），设置了限额时
 * 显示「已用 / 限额」，接近限额变琥珀色，达到限额变红色。
 */
export function ProviderSpendBadge({
  spend,
  className,
}: ProviderSpendBadgeProps) {
  const { t, i18n } = useTranslation();
  if (!spend) return null;

  const today = parseFiniteNumber(spend.todayUsd) ?? 0;
  const month = parseFiniteNumber(spend.monthUsd) ?? 0;
  const dailyLimit = parseFiniteNumber(spend.dailyLimitUsd);
  const monthlyLimit = parseFiniteNumber(spend.monthlyLimitUsd);
  if (month === 0 && dailyLimit == null && monthlyLimit == null) return null;

  const formatPart = (used: number, limit: number | null) =>
    limit == null
      ? fmtUsd(used, 2)
      : t("provider.spend.ofLimit", {
          used: fmtUsd(used, 2),
          limit: fmtUsd(limit, 2),
        });

  const nearLimit = (used: number, limit: number | null) =>
    limit != null && used >= limit * WARNING_RATIO;

  const level: SpendLevel =
    spend.dailyExceeded || spend.monthlyExceeded
      ? "exceeded"
      : nearLimit(today, dailyLimit) || nearLimit(month, monthlyLimit)
        ? "warning"
        : "plain";

  const locale = getLocaleFromLanguage(getResolvedLang(i18n));
  const lastUsed = spend.lastUsedAt
    ? new Date(spend.lastUsedAt * 1000).toLocaleString(locale)
    : "—";
  const titleLines = [
    t("provider.spend.tooltip", { count: spend.todayRequests, lastUsed }),
  ];
  if (level === "exceeded") {
    titleLines.unshift(t("provider.spend.exceeded"));
  }

  return (
    <span
      data-level={level}
      className={cn(
        "inline-flex items-center rounded-full px-2 py-1 text-xs font-medium tabular-nums whitespace-nowrap",
        LEVEL_CLASSES[level],
        className,
      )}
      title={titleLines.join("\n")}
    >
      {t("provider.spend.today", { amount: formatPart(today, dailyLimit) })}
      {" · "}
      {t("provider.spend.month", { amount: formatPart(month, monthlyLimit) })}
    </span>
  );
}
