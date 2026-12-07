import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import type { StreamCheckLogEntry } from "@/lib/api/connectivity-check";

const DOT_COLORS: Record<string, string> = {
  operational: "bg-emerald-500",
  degraded: "bg-amber-500",
  failed: "bg-red-500",
};

/**
 * Small status dot showing a provider's last stored connectivity-check result.
 *
 * Deliberately a dot with a tooltip, not a pill, so it reads differently from
 * the circuit-breaker ProviderHealthBadge (which only shows while the proxy
 * runs).
 */
export function ProviderLastCheckDot({
  entry,
}: {
  entry: StreamCheckLogEntry;
}) {
  const { t, i18n } = useTranslation();
  const time = new Date(entry.testedAt * 1000).toLocaleString(
    i18n?.language || undefined,
  );
  const responseTimeMs = entry.responseTimeMs ?? "-";

  const label =
    entry.status === "operational"
      ? t("streamCheck.lastCheckReachable", {
          responseTimeMs,
          time,
          defaultValue: "Reachable · {{responseTimeMs}} ms · {{time}}",
        })
      : entry.status === "degraded"
        ? t("streamCheck.lastCheckSlow", {
            responseTimeMs,
            time,
            defaultValue: "Slow · {{responseTimeMs}} ms · {{time}}",
          })
        : t("streamCheck.lastCheckFailed", {
            message: entry.message,
            time,
            defaultValue: "Unreachable · {{message}} · {{time}}",
          });

  return (
    <span
      role="img"
      aria-label={label}
      title={label}
      data-testid="provider-last-check-dot"
      data-status={entry.status}
      className={cn(
        "inline-block h-2 w-2 flex-shrink-0 rounded-full",
        DOT_COLORS[entry.status] ?? DOT_COLORS.failed,
      )}
    />
  );
}
